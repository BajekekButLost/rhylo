use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CapturePreviewCompletedHandler, CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler, NewWindowRequestedEventHandler,
    ProcessFailedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice2, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
    WM_APP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, HRESULT, HSTRING, Interface, PWSTR, Result, w};

use super::{Inbound, Method, Outbound, PointerKind, emit, server};

const WIDTH: i32 = 320;
const HEIGHT: i32 = 86;
const WM_DRAIN: u32 = WM_APP + 1;
const FRAME_TIMER: usize = 1;
const PARK_TIMER: usize = 2;
const FINISH_TIMER: usize = 3;
const FRAME_MS: u32 = 50;
const PARK_MS: u32 = 5_000;
const FLUSH_MS: u32 = 1_500;
const MAX_FRAME: u64 = 8 * 1024 * 1024;
const NO_RUNTIME: &str = "Spicy Lyrics needs the Microsoft Edge WebView2 Runtime, get it from https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const NO_VIEW: &str = "Couldn't create the Spicy Lyrics web view";

static INBOX: Mutex<VecDeque<Option<String>>> = Mutex::new(VecDeque::new());

struct View {
    controller: ICoreWebView2Controller,
    composition: ICoreWebView2CompositionController,
    page: ICoreWebView2,
}

struct Stage {
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
}

struct State {
    window: HWND,
    stage: Stage,
    data: PathBuf,
    uri: HSTRING,
    view: Option<View>,
    opening: bool,
    challenged: bool,
    capturing: bool,
    last_frame: Option<u64>,
    pressed: bool,
    ready: bool,
    announced: bool,
    pending: Vec<(u64, Method, Value)>,
    inflight: usize,
    exit: Option<i32>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn fatal(message: &str) -> i32 {
    emit(&Outbound::Fatal { message: message.into() });
    1
}

pub fn run(key: String, data_dir: String, _embed: bool) -> i32 {
    let base = Path::new(&data_dir);
    if !base.is_absolute() || std::fs::create_dir_all(base).is_err() {
        return fatal("Couldn't create the Spicy Lyrics data folder");
    }
    let Some(listener) = server::bind() else {
        return fatal("Every Spicy Lyrics bridge port (47815-47824) is busy");
    };
    let Ok(addr) = listener.local_addr() else {
        return fatal("Couldn't start the Spicy Lyrics page server");
    };
    server::serve(listener, server::page(&key));
    let stage = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        host_window().and_then(|window| Ok((window, compose(window)?)))
    };
    let Ok((window, stage)) = stage else { return fatal(NO_VIEW) };
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(State {
            window,
            stage,
            data: base.to_path_buf(),
            uri: HSTRING::from(format!("http://127.0.0.1:{}/?embed=1", addr.port())),
            view: None,
            opening: false,
            challenged: false,
            capturing: false,
            last_frame: None,
            pressed: false,
            ready: false,
            announced: false,
            pending: Vec::new(),
            inflight: 0,
            exit: None,
        })
    });
    open_view();
    read_stdin(window);
    pump();
    with(|s| s.exit).flatten().unwrap_or(0)
}

unsafe fn host_window() -> Result<HWND> {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("rhylo-spicy-bridge"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("Spicy Lyrics verification · Rhylo"),
            WS_POPUP,
            0,
            0,
            WIDTH,
            HEIGHT,
            None,
            None,
            None,
            None,
        )
    }
}

unsafe fn compose(window: HWND) -> Result<Stage> {
    unsafe {
        let device: IDCompositionDevice = DCompositionCreateDevice2(None)?;
        let target = device.CreateTargetForHwnd(window, true)?;
        let visual = device.CreateVisual()?;
        target.SetRoot(&visual)?;
        device.Commit()?;
        Ok(Stage {
            _device: device,
            _target: target,
            visual,
        })
    }
}

fn pump() {
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn read_stdin(window: HWND) {
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let mut lines = std::io::stdin().lock().lines();
        loop {
            let line = lines.next().and_then(|l| l.ok());
            let end = line.is_none();
            INBOX.lock().unwrap_or_else(|e| e.into_inner()).push_back(line);
            let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), WM_DRAIN, WPARAM(0), LPARAM(0)) };
            if end {
                break;
            }
        }
    });
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_DRAIN => drain(),
        WM_TIMER => match wparam.0 {
            FRAME_TIMER => capture(),
            PARK_TIMER => park(),
            FINISH_TIMER => quit(0),
            _ => {}
        },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn start_timer(id: usize, ms: u32) {
    if let Some(window) = with(|s| s.window) {
        unsafe { SetTimer(Some(window), id, ms, None) };
    }
}

fn stop_timer(id: usize) {
    if let Some(window) = with(|s| s.window) {
        let _ = unsafe { KillTimer(Some(window), id) };
    }
}

fn open_view() {
    let Some((window, data)) = with(|s| {
        if s.opening || s.view.is_some() || s.exit.is_some() {
            return None;
        }
        s.opening = true;
        s.ready = false;
        Some((s.window, HSTRING::from(s.data.as_path())))
    })
    .flatten() else {
        return;
    };
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe { options.set_additional_browser_arguments("--disable-features=CalculateNativeWinOcclusion".into()) };
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let created = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment: Option<ICoreWebView2Environment>| {
        let environment = match (result, environment) {
            (Ok(()), Some(e)) => e,
            _ => return give_up(NO_VIEW),
        };
        let Ok(environment) = environment.cast::<ICoreWebView2Environment3>() else { return give_up(NO_RUNTIME) };
        let attached = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, controller: Option<ICoreWebView2CompositionController>| {
            let shown = result.and_then(|()| match controller {
                Some(c) => unsafe { show(c) },
                None => Err(windows::core::Error::empty()),
            });
            if shown.is_err() { give_up(NO_VIEW) } else { Ok(()) }
        }));
        match unsafe { environment.CreateCoreWebView2CompositionController(window, &attached) } {
            Ok(()) => Ok(()),
            Err(_) => give_up(NO_VIEW),
        }
    }));
    if let Err(e) = unsafe { CreateCoreWebView2EnvironmentWithOptions(None, &data, &options, &created) } {
        let missing = e.code() == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0);
        let _ = give_up(if missing { NO_RUNTIME } else { NO_VIEW });
    }
}

fn give_up(message: &str) -> Result<()> {
    if !finished() {
        fatal(message);
        quit(1);
    }
    Ok(())
}

unsafe fn show(composition: ICoreWebView2CompositionController) -> Result<()> {
    unsafe {
        let controller: ICoreWebView2Controller = composition.cast()?;
        let Some((visual, uri)) = with(|s| s.exit.is_none().then(|| (s.stage.visual.clone(), s.uri.clone()))).flatten() else {
            return controller.Close();
        };
        composition.SetRootVisualTarget(&visual)?;
        if let Ok(scaled) = controller.cast::<ICoreWebView2Controller3>() {
            scaled.SetShouldDetectMonitorScaleChanges(false)?;
            scaled.SetRasterizationScale(1.0)?;
        }
        controller.SetBounds(RECT {
            left: 0,
            top: 0,
            right: WIDTH,
            bottom: HEIGHT,
        })?;
        controller.SetIsVisible(true)?;
        let page = controller.CoreWebView2()?;
        let settings = page.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        let mut token = 0;
        page.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(on_message)), &mut token)?;
        page.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(on_new_window)), &mut token)?;
        page.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(on_loaded)), &mut token)?;
        page.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(on_failed)), &mut token)?;
        with(|s| {
            s.opening = false;
            s.view = Some(View {
                controller,
                composition,
                page: page.clone(),
            });
        });
        page.Navigate(&uri)
    }
}

fn on_message(_: Option<ICoreWebView2>, args: Option<ICoreWebView2WebMessageReceivedEventArgs>) -> Result<()> {
    let Some(args) = args.filter(|_| !finished()) else { return Ok(()) };
    let mut raw = PWSTR::null();
    unsafe { args.TryGetWebMessageAsString(&mut raw)? };
    if let Ok(message) = serde_json::from_str::<Value>(&take_pwstr(raw)) {
        page_message(&message);
    }
    Ok(())
}

fn on_new_window(_: Option<ICoreWebView2>, args: Option<ICoreWebView2NewWindowRequestedEventArgs>) -> Result<()> {
    let Some(args) = args else { return Ok(()) };
    let mut raw = PWSTR::null();
    unsafe {
        args.SetHandled(true)?;
        args.Uri(&mut raw)?;
    }
    let uri = take_pwstr(raw);
    if uri.starts_with("https://") {
        crate::win::open(&uri);
    }
    Ok(())
}

fn on_loaded(_: Option<ICoreWebView2>, args: Option<ICoreWebView2NavigationCompletedEventArgs>) -> Result<()> {
    let mut ok = BOOL(1);
    if let Some(args) = args {
        unsafe { args.IsSuccess(&mut ok)? };
    }
    if ok.as_bool() { Ok(()) } else { give_up("Couldn't open the Spicy Lyrics page") }
}

fn on_failed(_: Option<ICoreWebView2>, args: Option<ICoreWebView2ProcessFailedEventArgs>) -> Result<()> {
    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
    if let Some(args) = args {
        unsafe { args.ProcessFailedKind(&mut kind)? };
    }
    let lost = [
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED,
    ];
    if lost.contains(&kind) { give_up("The Spicy Lyrics page stopped unexpectedly") } else { Ok(()) }
}

fn drain() {
    loop {
        let next = INBOX.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
        match next {
            None => break,
            Some(None) => wind_down(),
            Some(Some(line)) => handle_line(line.trim()),
        }
    }
}

fn handle_line(line: &str) {
    if line.is_empty() {
        return;
    }
    match serde_json::from_str::<Inbound>(line) {
        Ok(Inbound::Call { id, method, arg }) => call(id, method, arg),
        Ok(Inbound::Init { .. }) => {}
        Ok(Inbound::Pointer { kind, x, y }) => pointer(kind, x, y),
        Ok(Inbound::Dismiss) => {
            if with(|s| s.challenged).unwrap_or(false) {
                challenge(false, true);
            }
        }
        Err(e) => {
            let id = serde_json::from_str::<Value>(line).ok().and_then(|v| v.get("id").and_then(Value::as_u64));
            if let Some(id) = id {
                emit(&Outbound::Err {
                    id,
                    code: "invalid_argument".into(),
                    message: format!("Rhylo sent a call the bridge couldn't read: {e}"),
                    status: 0,
                    retryable: false,
                });
            }
        }
    }
}

fn call(id: u64, method: Method, arg: Value) {
    let now = with(|s| {
        if s.exit.is_some() {
            return None;
        }
        s.inflight += 1;
        if s.ready && s.view.is_some() {
            return Some((id, method, arg));
        }
        s.pending.push((id, method, arg));
        None
    })
    .flatten();
    stop_timer(PARK_TIMER);
    match now {
        Some((id, method, arg)) => evaluate(id, method, &arg),
        None => open_view(),
    }
}

fn evaluate(id: u64, method: Method, arg: &Value) {
    let method = serde_json::to_string(&method).unwrap_or_default();
    let arg = serde_json::to_string(arg).unwrap_or_else(|_| "null".into());
    let script = HSTRING::from(format!("rhyloCall({id},{method},{arg});undefined"));
    if let Some(page) = with(|s| s.view.as_ref().map(|v| v.page.clone())).flatten() {
        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { page.ExecuteScript(&script, &done) };
    }
}

fn settled() {
    let idle = with(|s| {
        s.inflight = s.inflight.saturating_sub(1);
        s.inflight == 0
    });
    if idle == Some(true) {
        start_timer(PARK_TIMER, PARK_MS);
    }
}

fn park() {
    stop_timer(PARK_TIMER);
    let view = with(|s| {
        if s.inflight > 0 || s.challenged || s.exit.is_some() {
            return None;
        }
        s.ready = false;
        s.view.take()
    })
    .flatten();
    if let Some(view) = view {
        let _ = unsafe { view.controller.Close() };
    }
}

fn wind_down() {
    let view = with(|s| {
        if s.exit.is_some() {
            return None;
        }
        s.exit = Some(0);
        Some(s.view.take())
    })
    .flatten();
    let Some(view) = view else { return };
    match view {
        Some(view) => {
            let _ = unsafe { view.controller.Close() };
            start_timer(FINISH_TIMER, FLUSH_MS);
        }
        None => quit(0),
    }
}

fn quit(code: i32) {
    with(|s| {
        if s.exit.is_none() {
            s.exit = Some(code);
        }
    });
    unsafe { PostQuitMessage(code) };
}

fn finished() -> bool {
    with(|s| s.exit.is_some()).unwrap_or(true)
}

fn page_message(message: &Value) {
    let id = message.get("id").and_then(Value::as_u64);
    let text = |name: &str| message.get(name).and_then(Value::as_str);
    match (text("t"), id) {
        (Some("ready"), _) => ready(),
        (Some("challenge"), _) => challenge(message.get("active").and_then(Value::as_bool).unwrap_or(false), false),
        (Some("ok"), Some(id)) => {
            emit(&Outbound::Ok {
                id,
                body: message.get("body").cloned().unwrap_or(Value::Null),
            });
            settled();
        }
        (Some("err"), Some(id)) => {
            emit(&Outbound::Err {
                id,
                code: text("code").filter(|c| !c.is_empty()).unwrap_or("internal_error").into(),
                message: text("message").unwrap_or_default().into(),
                status: message.get("status").and_then(Value::as_u64).and_then(|s| u16::try_from(s).ok()).unwrap_or(0),
                retryable: message.get("retryable").and_then(Value::as_bool).unwrap_or(false),
            });
            settled();
        }
        (Some("fatal"), _) => {
            let _ = give_up(text("message").unwrap_or("The Spicy Lyrics page failed"));
        }
        _ => {}
    }
}

fn ready() {
    let Some((pending, first, idle)) = with(|s| {
        if s.ready || s.view.is_none() {
            return None;
        }
        s.ready = true;
        let first = !std::mem::replace(&mut s.announced, true);
        Some((std::mem::take(&mut s.pending), first, s.inflight == 0))
    })
    .flatten() else {
        return;
    };
    if first {
        emit(&Outbound::Ready);
    }
    for (id, method, arg) in pending {
        evaluate(id, method, &arg);
    }
    if idle {
        start_timer(PARK_TIMER, PARK_MS);
    }
}

fn challenge(active: bool, dismissed: bool) {
    let Some(idle) = with(|s| {
        s.challenged = active;
        s.last_frame = None;
        s.pressed = false;
        s.inflight == 0
    }) else {
        return;
    };
    emit(&Outbound::Challenge { active, dismissed });
    if active {
        stop_timer(PARK_TIMER);
        start_timer(FRAME_TIMER, FRAME_MS);
    } else {
        stop_timer(FRAME_TIMER);
        if idle {
            start_timer(PARK_TIMER, PARK_MS);
        }
    }
}

fn capture() {
    let Some(page) = with(|s| {
        if s.capturing || !s.challenged || s.exit.is_some() {
            return None;
        }
        let page = s.view.as_ref()?.page.clone();
        s.capturing = true;
        Some(page)
    })
    .flatten() else {
        return;
    };
    let started = unsafe { SHCreateMemStream(None) }.is_some_and(|stream| {
        let filled = stream.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            with(|s| s.capturing = false);
            if result.is_ok()
                && let Ok(png) = unsafe { read_all(&filled) }
            {
                send_frame(&png);
            }
            Ok(())
        }));
        unsafe { page.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done) }.is_ok()
    });
    if !started {
        with(|s| s.capturing = false);
    }
}

unsafe fn read_all(stream: &IStream) -> Result<Vec<u8>> {
    unsafe {
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0u8; stat.cbSize.min(MAX_FRAME) as usize];
        let mut read = 0;
        stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut read)).ok()?;
        bytes.truncate(read as usize);
        Ok(bytes)
    }
}

fn send_frame(png: &[u8]) {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    let hash = hasher.finish();
    let fresh = with(|s| s.challenged && s.last_frame.replace(hash) != Some(hash)).unwrap_or(false);
    if fresh {
        emit(&Outbound::Frame {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            png: STANDARD.encode(png),
        });
    }
}

fn pointer(kind: PointerKind, x: f64, y: f64) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let Some((composition, pressed)) = with(|s| {
        let view = s.view.as_ref().filter(|_| s.challenged && s.exit.is_none())?;
        let composition = view.composition.clone();
        let held = s.pressed;
        match kind {
            PointerKind::Down => s.pressed = true,
            PointerKind::Up => s.pressed = false,
            PointerKind::Move | PointerKind::Leave => {}
        }
        Some((composition, held))
    })
    .flatten() else {
        return;
    };
    let (event, down) = match kind {
        PointerKind::Move => (COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, pressed),
        PointerKind::Down if !pressed => (COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, true),
        PointerKind::Up if pressed => (COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP, false),
        PointerKind::Leave => (COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, false),
        PointerKind::Down | PointerKind::Up => return,
    };
    let keys = if down { COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON } else { COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE };
    let point = if kind == PointerKind::Leave { POINT::default() } else { POINT { x: x as i32, y: y as i32 } };
    let _ = unsafe { composition.SendMouseInput(event, keys, 0, point) };
}
