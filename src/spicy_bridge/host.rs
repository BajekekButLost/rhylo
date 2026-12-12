use super::ffi::{
    self, Api, Callback, GTK_WIN_POS_CENTER, GTK_WINDOW_TOPLEVEL, Ptr,
    WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER,
};
use super::{Inbound, Method, Outbound, PointerKind, emit, server};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_int};
use std::hash::{Hash, Hasher};
use std::io::BufRead;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::time::Instant;

const WIDTH: c_int = 420;
const HEIGHT: c_int = 220;
const EMBED_WIDTH: c_int = 320;
const EMBED_HEIGHT: c_int = 86;
const FRAME_MS: std::ffi::c_uint = 50;
const GDK_WINDOW_TYPE_HINT_DIALOG: c_int = 1;
const FLUSH_MS: std::ffi::c_uint = 1500;
const WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE: c_int = 1;
const WEBKIT_COOKIE_POLICY_ACCEPT_ALWAYS: c_int = 0;
const WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER: c_int = 0;
const PARK_MS: std::ffi::c_uint = 5_000;
const RECLAIM_MS: std::ffi::c_uint = 2_000;
const TITLE: &std::ffi::CStr = c"Spicy Lyrics verification · Rhylo";

static INBOX: Mutex<VecDeque<Option<String>>> = Mutex::new(VecDeque::new());

struct State {
    api: &'static Api,
    context: Ptr,
    content: Ptr,
    uri: CString,
    view: Ptr,
    offscreen: Ptr,
    window: Ptr,
    embed: bool,
    challenged: bool,
    frame_gen: usize,
    last_frame: Option<u64>,
    inside: bool,
    pressed: bool,
    clock: Instant,
    ready: bool,
    announced: bool,
    pending: Vec<(u64, Method, Value)>,
    inflight: usize,
    park_gen: usize,
    exit: Option<i32>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn fatal(message: &str) -> i32 {
    emit(&Outbound::Fatal {
        message: message.into(),
    });
    1
}

pub fn run(key: String, data_dir: String, embed: bool) -> i32 {
    let Some(api) = ffi::api() else {
        return fatal("Spicy Lyrics needs WebKitGTK 4.1 (webkit2gtk-4.1)");
    };
    if unsafe { (api.gtk_init_check)(null_mut(), null_mut()) } == 0 {
        return fatal("Spicy Lyrics verification needs a desktop session");
    }
    let base = Path::new(&data_dir);
    let data = base.join("data");
    let cache = base.join("cache");
    if !base.is_absolute()
        || std::fs::create_dir_all(&data).is_err()
        || std::fs::create_dir_all(&cache).is_err()
    {
        return fatal("Couldn't create the Spicy Lyrics data folder");
    }
    let cookies = data.join("cookies.sqlite");
    let (Some(data), Some(cache), Some(cookies)) = (cstring(&data), cstring(&cache), cstring(&cookies)) else {
        return fatal("The Spicy Lyrics data folder path isn't usable");
    };
    let Some(listener) = server::bind() else {
        return fatal("Every Spicy Lyrics bridge port (47815-47824) is busy");
    };
    let Ok(addr) = listener.local_addr() else {
        return fatal("Couldn't start the Spicy Lyrics page server");
    };
    server::serve(listener, server::page(&key));
    let query = if embed { "?embed=1" } else { "" };
    let Ok(uri) = CString::new(format!("http://127.0.0.1:{}/{query}", addr.port())) else {
        return fatal("Couldn't start the Spicy Lyrics page server");
    };

    let Some((context, content)) = (unsafe { build_context(api, &data, &cache, &cookies) }) else {
        return fatal("Couldn't create the Spicy Lyrics web view");
    };
    let (offscreen, window) = unsafe { build_windows(api) };

    STATE.with(|cell| {
        *cell.borrow_mut() = Some(State {
            api,
            context,
            content,
            uri,
            view: null_mut(),
            offscreen,
            window,
            embed,
            challenged: false,
            frame_gen: 0,
            last_frame: None,
            inside: false,
            pressed: false,
            clock: Instant::now(),
            ready: false,
            announced: false,
            pending: Vec::new(),
            inflight: 0,
            park_gen: 0,
            exit: None,
        })
    });

    if !open_view() {
        return fatal("Couldn't create the Spicy Lyrics web view");
    }
    spawn_stdin(api);
    unsafe { (api.gtk_main)() };
    with(|s| s.exit.unwrap_or(0)).unwrap_or(0)
}

fn cstring(path: &Path) -> Option<CString> {
    CString::new(path.to_str()?).ok()
}

unsafe fn build_context(api: &Api, data: &CString, cache: &CString, cookies: &CString) -> Option<(Ptr, Ptr)> {
    unsafe {
        let manager = (api.g_object_new)(
            (api.webkit_website_data_manager_get_type)(),
            c"base-data-directory".as_ptr(),
            data.as_ptr(),
            c"base-cache-directory".as_ptr(),
            cache.as_ptr(),
            std::ptr::null::<c_char>(),
        );
        if manager.is_null() {
            return None;
        }
        let jar = (api.webkit_website_data_manager_get_cookie_manager)(manager);
        if !jar.is_null() {
            (api.webkit_cookie_manager_set_persistent_storage)(jar, cookies.as_ptr(), WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE);
            (api.webkit_cookie_manager_set_accept_policy)(jar, WEBKIT_COOKIE_POLICY_ACCEPT_ALWAYS);
        }
        let context = (api.webkit_web_context_new_with_website_data_manager)(manager);
        (api.g_object_unref)(manager);
        let content = (api.webkit_user_content_manager_new)();
        if context.is_null() || content.is_null() {
            return None;
        }
        (api.webkit_web_context_set_cache_model)(context, WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER);
        ffi::signal(
            api,
            content,
            c"script-message-received::rhylo",
            std::mem::transmute::<unsafe extern "C" fn(Ptr, Ptr, Ptr), Callback>(on_message),
        );
        if (api.webkit_user_content_manager_register_script_message_handler)(
            content,
            c"rhylo".as_ptr(),
        ) == 0
        {
            return None;
        }
        Some((context, content))
    }
}

fn open_view() -> bool {
    let Some((api, context, content, offscreen, embed)) =
        with(|s| (s.api, s.context, s.content, s.offscreen, s.embed))
    else {
        return false;
    };
    let size = if embed { (EMBED_WIDTH, EMBED_HEIGHT) } else { (WIDTH, HEIGHT) };
    let view = unsafe { new_view(api, context, content, size) };
    if view.is_null() {
        return false;
    }
    let uri = with(|s| {
        s.view = view;
        s.ready = false;
        s.uri.clone()
    });
    unsafe {
        (api.gtk_container_add)(offscreen, view);
        (api.gtk_widget_show_all)(offscreen);
        if let Some(uri) = uri {
            (api.webkit_web_view_load_uri)(view, uri.as_ptr());
        }
    }
    true
}

unsafe fn new_view(api: &Api, context: Ptr, content: Ptr, (width, height): (c_int, c_int)) -> Ptr {
    unsafe {
        let view = (api.g_object_new)(
            (api.webkit_web_view_get_type)(),
            c"web-context".as_ptr(),
            context,
            c"user-content-manager".as_ptr(),
            content,
            std::ptr::null::<c_char>(),
        );
        if view.is_null() {
            return null_mut();
        }
        let settings = (api.webkit_web_view_get_settings)(view);
        if !settings.is_null() {
            (api.webkit_settings_set_hardware_acceleration_policy)(
                settings,
                WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER,
            );
            if std::env::var_os("RHYLO_SPICY_DEBUG").is_some_and(|v| !v.is_empty()) {
                (api.webkit_settings_set_enable_write_console_messages_to_stdout)(settings, 1);
            }
        }
        ffi::signal(
            api,
            view,
            c"load-failed",
            std::mem::transmute::<
                unsafe extern "C" fn(Ptr, c_int, *const c_char, Ptr, Ptr) -> c_int,
                Callback,
            >(on_load_failed),
        );
        ffi::signal(
            api,
            view,
            c"web-process-terminated",
            std::mem::transmute::<unsafe extern "C" fn(Ptr, c_int, Ptr), Callback>(
                on_terminated,
            ),
        );
        (api.gtk_widget_set_size_request)(view, width, height);
        view
    }
}

unsafe fn build_windows(api: &Api) -> (Ptr, Ptr) {
    unsafe {
        let offscreen = (api.gtk_offscreen_window_new)();
        (api.gtk_widget_show_all)(offscreen);
        let window = (api.gtk_window_new)(GTK_WINDOW_TOPLEVEL);
        (api.gtk_window_set_title)(window, TITLE.as_ptr());
        (api.gtk_window_set_default_size)(window, WIDTH, HEIGHT);
        (api.gtk_window_set_position)(window, GTK_WIN_POS_CENTER);
        (api.gtk_window_set_type_hint)(window, GDK_WINDOW_TYPE_HINT_DIALOG);
        (api.gtk_window_set_resizable)(window, 0);
        (api.gtk_window_set_keep_above)(window, 1);
        ffi::signal(
            api,
            window,
            c"delete-event",
            std::mem::transmute::<unsafe extern "C" fn(Ptr, Ptr, Ptr) -> c_int, Callback>(
                on_delete,
            ),
        );
        (offscreen, window)
    }
}

fn spawn_stdin(api: &'static Api) {
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut lines = stdin.lock().lines();
        loop {
            let line = match lines.next() {
                Some(Ok(line)) => Some(line),
                _ => None,
            };
            let end = line.is_none();
            INBOX
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(line);
            unsafe { (api.g_idle_add)(drain, null_mut()) };
            if end {
                break;
            }
        }
    });
}

unsafe extern "C" fn drain(_: Ptr) -> c_int {
    loop {
        let next = INBOX.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
        match next {
            None => break,
            Some(None) => wind_down(),
            Some(Some(line)) => handle_line(&line),
        }
    }
    0
}

fn handle_line(line: &str) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    match serde_json::from_str::<Inbound>(line) {
        Ok(Inbound::Call { id, method, arg }) => call(id, method, arg),
        Ok(Inbound::Init { .. }) => eprintln!("spicy-bridge: ignoring a second init"),
        Ok(Inbound::Pointer { kind, x, y }) => pointer(kind, x, y),
        Ok(Inbound::Dismiss) => {
            if with(|s| s.challenged).unwrap_or(false) {
                challenge(false, true);
            }
        }
        Err(e) => {
            let id = serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|v| v.get("id").and_then(Value::as_u64));
            match id {
                Some(id) => emit(&Outbound::Err {
                    id,
                    code: "invalid_argument".into(),
                    message: format!("Rhylo sent a call the bridge couldn't read: {e}"),
                    status: 0,
                    retryable: false,
                }),
                None => eprintln!("spicy-bridge: unreadable line: {e}"),
            }
        }
    }
}

fn call(id: u64, method: Method, arg: Value) {
    let mut reopen = false;
    let target = with(|s| {
        if s.exit.is_some() {
            return None;
        }
        s.inflight += 1;
        s.park_gen += 1;
        if s.ready && !s.view.is_null() {
            Some((s.api, s.view, arg))
        } else {
            reopen = s.view.is_null();
            s.pending.push((id, method, arg));
            None
        }
    })
    .flatten();
    if let Some((api, view, arg)) = target {
        evaluate(api, view, id, method, &arg);
    }
    if reopen && !open_view() {
        fatal("Couldn't create the Spicy Lyrics web view");
        quit(1);
    }
}

fn settled() {
    let Some((api, stamp)) = with(|s| {
        s.inflight = s.inflight.saturating_sub(1);
        s.park_gen += 1;
        (s.inflight == 0).then_some((s.api, s.park_gen))
    })
    .flatten() else {
        return;
    };
    schedule_park(api, stamp);
}

fn schedule_park(api: &Api, stamp: usize) {
    unsafe { (api.g_timeout_add)(PARK_MS, park, stamp as Ptr) };
}

unsafe extern "C" fn park(data: Ptr) -> c_int {
    let stamp = data as usize;
    let target = with(|s| {
        if s.park_gen != stamp || s.inflight > 0 || s.challenged || s.view.is_null() || s.exit.is_some() {
            return None;
        }
        let view = std::mem::replace(&mut s.view, null_mut());
        s.ready = false;
        Some((s.api, view, s.offscreen))
    })
    .flatten();
    if let Some((api, view, offscreen)) = target {
        unsafe {
            (api.gtk_container_remove)(offscreen, view);
            (api.g_timeout_add)(RECLAIM_MS, shrink, stamp as Ptr);
        }
    }
    0
}

unsafe extern "C" fn shrink(data: Ptr) -> c_int {
    let stamp = data as usize;
    if with(|s| s.park_gen == stamp && s.view.is_null() && s.exit.is_none()).unwrap_or(false) {
        super::reclaim::spawn();
    }
    0
}

fn evaluate(api: &Api, view: Ptr, id: u64, method: Method, arg: &Value) {
    let method = serde_json::to_string(&method).unwrap_or_default();
    let arg = serde_json::to_string(arg).unwrap_or_else(|_| "null".into());
    let Ok(script) = CString::new(format!("rhyloCall({id},{method},{arg});undefined")) else {
        emit(&Outbound::Err {
            id,
            code: "invalid_argument".into(),
            message: "The call argument isn't usable".into(),
            status: 0,
            retryable: false,
        });
        return;
    };
    unsafe {
        (api.webkit_web_view_evaluate_javascript)(
            view,
            script.as_ptr(),
            -1,
            std::ptr::null(),
            std::ptr::null(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
    }
}

fn wind_down() {
    let target = with(|s| {
        if s.exit.is_some() {
            return None;
        }
        s.exit = Some(0);
        Some((s.api, s.view))
    })
    .flatten();
    let Some((api, view)) = target else { return };
    unsafe {
        if !view.is_null() {
            (api.webkit_web_view_load_uri)(view, c"about:blank".as_ptr());
        }
        (api.g_timeout_add)(FLUSH_MS, finish, null_mut());
    }
}

unsafe extern "C" fn finish(_: Ptr) -> c_int {
    quit(0);
    0
}

fn quit(code: i32) {
    let api = with(|s| {
        if s.exit.is_none() {
            s.exit = Some(code);
        }
        s.api
    });
    if let Some(api) = api {
        unsafe { (api.gtk_main_quit)() };
    }
}

fn finished() -> bool {
    with(|s| s.exit.is_some()).unwrap_or(true)
}

unsafe extern "C" fn on_message(_: Ptr, result: Ptr, _: Ptr) {
    let Some(api) = with(|s| s.api) else { return };
    if result.is_null() || finished() {
        return;
    }
    let text = unsafe {
        let value = (api.webkit_javascript_result_get_js_value)(result);
        if value.is_null() {
            return;
        }
        ffi::take_string(api, (api.jsc_value_to_string)(value))
    };
    let Some(message) = text.and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return;
    };
    page_message(&message);
}

fn page_message(message: &Value) {
    let id = message.get("id").and_then(Value::as_u64);
    match (message.get("t").and_then(Value::as_str), id) {
        (Some("ready"), _) => ready(),
        (Some("challenge"), _) => {
            let active = message.get("active").and_then(Value::as_bool).unwrap_or(false);
            challenge(active, false);
        }
        (Some("ok"), Some(id)) => {
            emit(&Outbound::Ok {
                id,
                body: message.get("body").cloned().unwrap_or(Value::Null),
            });
            settled();
        }
        (Some("err"), Some(id)) => {
            settled();
            let text = |name: &str| message.get(name).and_then(Value::as_str);
            emit(&Outbound::Err {
                id,
                code: text("code")
                    .filter(|c| !c.is_empty())
                    .unwrap_or("internal_error")
                    .into(),
                message: text("message").unwrap_or_default().into(),
                status: message
                    .get("status")
                    .and_then(Value::as_u64)
                    .and_then(|s| u16::try_from(s).ok())
                    .unwrap_or(0),
                retryable: message
                    .get("retryable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        (Some("fatal"), _) => {
            let text = message
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("The Spicy Lyrics page failed");
            fatal(text);
            quit(1);
        }
        _ => eprintln!("spicy-bridge: unexpected page message"),
    }
}

fn ready() {
    let Some((api, view, pending, first)) = with(|s| {
        if s.ready || s.view.is_null() {
            return None;
        }
        s.ready = true;
        let first = !std::mem::replace(&mut s.announced, true);
        Some((s.api, s.view, std::mem::take(&mut s.pending), first))
    })
    .flatten() else {
        return;
    };
    if first {
        emit(&Outbound::Ready);
    }
    for (id, method, arg) in pending {
        evaluate(api, view, id, method, &arg);
    }
    if let Some(stamp) = with(|s| (s.inflight == 0).then_some(s.park_gen)).flatten() {
        schedule_park(api, stamp);
    }
}

fn challenge(active: bool, dismissed: bool) {
    let Some((api, view, offscreen, window, was, embed)) =
        with(|s| (s.api, s.view, s.offscreen, s.window, s.challenged, s.embed))
    else {
        return;
    };
    if view.is_null() {
        return;
    }
    if !embed {
        unsafe {
            if active {
                if !was {
                    reparent(api, view, offscreen, window);
                    (api.gtk_widget_show_all)(window);
                }
                (api.gtk_window_present)(window);
            } else if was {
                (api.gtk_widget_hide)(window);
                reparent(api, view, window, offscreen);
            }
        }
    }
    let (idle, stream) = with(|s| {
        s.challenged = active;
        s.park_gen += 1;
        let stream = (embed && active && !was).then(|| {
            s.frame_gen += 1;
            s.last_frame = None;
            s.frame_gen
        });
        if !active {
            s.frame_gen += 1;
            s.last_frame = None;
            s.inside = false;
            s.pressed = false;
        }
        ((!active && s.inflight == 0).then_some(s.park_gen), stream)
    })
    .unwrap_or((None, None));
    emit(&Outbound::Challenge { active, dismissed });
    if let Some(stamp) = stream {
        unsafe {
            focus(api, view, offscreen);
            (api.g_timeout_add)(FRAME_MS, frame_tick, stamp as Ptr);
        }
    }
    if let Some(stamp) = idle {
        schedule_park(api, stamp);
    }
}

unsafe fn focus(api: &Api, view: Ptr, offscreen: Ptr) {
    unsafe {
        (api.gtk_widget_grab_focus)(view);
        let window = (api.gtk_widget_get_window)(offscreen);
        if window.is_null() {
            return;
        }
        let event = (api.gdk_event_new)(ffi::GDK_FOCUS_CHANGE);
        if event.is_null() {
            return;
        }
        (api.g_object_ref)(window);
        let e = &mut *event.cast::<ffi::EventFocus>();
        e.window = window;
        e.send_event = 0;
        e.focus_in = 1;
        let keyboard = seat_device(api, api.gdk_seat_get_keyboard);
        if !keyboard.is_null() {
            (api.gdk_event_set_device)(event, keyboard);
            (api.gdk_event_set_source_device)(event, keyboard);
        }
        (api.gtk_main_do_event)(event);
        (api.gdk_event_free)(event);
    }
}

unsafe extern "C" fn frame_tick(data: Ptr) -> c_int {
    let stamp = data as usize;
    let Some((api, offscreen, last)) = with(|s| {
        (s.frame_gen == stamp && s.challenged && !s.view.is_null() && s.exit.is_none())
            .then_some((s.api, s.offscreen, s.last_frame))
    })
    .flatten() else {
        return 0;
    };
    let Some((width, height, pixels, alpha)) = (unsafe { capture(api, offscreen) }) else {
        return 1;
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (width, height, alpha).hash(&mut hasher);
    pixels.hash(&mut hasher);
    let hash = hasher.finish();
    if last == Some(hash) {
        return 1;
    }
    let color = if alpha {
        image::ExtendedColorType::Rgba8
    } else {
        image::ExtendedColorType::Rgb8
    };
    let mut png = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    if encoder.write_image(&pixels, width, height, color).is_err() {
        return 1;
    }
    with(|s| s.last_frame = Some(hash));
    emit(&Outbound::Frame {
        width,
        height,
        png: STANDARD.encode(&png),
    });
    1
}

unsafe fn capture(api: &Api, offscreen: Ptr) -> Option<(u32, u32, Vec<u8>, bool)> {
    unsafe {
        let pixbuf = (api.gtk_offscreen_window_get_pixbuf)(offscreen);
        if pixbuf.is_null() {
            return None;
        }
        let width = (api.gdk_pixbuf_get_width)(pixbuf);
        let height = (api.gdk_pixbuf_get_height)(pixbuf);
        let stride = (api.gdk_pixbuf_get_rowstride)(pixbuf);
        let channels = (api.gdk_pixbuf_get_n_channels)(pixbuf);
        let alpha = (api.gdk_pixbuf_get_has_alpha)(pixbuf) != 0;
        let base = (api.gdk_pixbuf_get_pixels)(pixbuf);
        let expected = if alpha { 4 } else { 3 };
        let result = (width > 0 && height > 0 && channels == expected && !base.is_null())
            .then(|| {
                let (width, height, stride, channels) =
                    (width as usize, height as usize, stride as usize, channels as usize);
                let row = width * channels;
                (stride >= row).then(|| {
                    let source = std::slice::from_raw_parts(base, stride * (height - 1) + row);
                    let mut pixels = Vec::with_capacity(row * height);
                    for y in 0..height {
                        pixels.extend_from_slice(&source[y * stride..y * stride + row]);
                    }
                    (width as u32, height as u32, pixels, alpha)
                })
            })
            .flatten();
        (api.g_object_unref)(pixbuf);
        result
    }
}

fn pointer(kind: PointerKind, x: f64, y: f64) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let Some((api, view, inside, pressed, time)) = with(|s| {
        if !s.embed || !s.challenged || s.view.is_null() || s.exit.is_some() {
            return None;
        }
        let time = u32::try_from(s.clock.elapsed().as_millis()).unwrap_or(u32::MAX).saturating_add(1);
        Some((s.api, s.view, s.inside, s.pressed, time))
    })
    .flatten() else {
        return;
    };
    let window = unsafe { (api.gtk_widget_get_window)(view) };
    if window.is_null() {
        return;
    }
    let held = if pressed { ffi::GDK_BUTTON1_MASK } else { 0 };
    let target = Target { api, window, x, y, time };
    let (inside, pressed) = unsafe {
        match kind {
            PointerKind::Move | PointerKind::Down => {
                if !inside {
                    target.crossing(ffi::GDK_ENTER_NOTIFY, held);
                }
                if kind == PointerKind::Move {
                    target.motion(held);
                    (true, pressed)
                } else {
                    if !pressed {
                        target.button(ffi::GDK_BUTTON_PRESS, 0);
                    }
                    (true, true)
                }
            }
            PointerKind::Up => {
                if pressed {
                    target.button(ffi::GDK_BUTTON_RELEASE, held);
                }
                (inside, false)
            }
            PointerKind::Leave => {
                if inside {
                    target.crossing(ffi::GDK_LEAVE_NOTIFY, held);
                }
                (false, pressed)
            }
        }
    };
    with(|s| {
        if s.view == view {
            s.inside = inside;
            s.pressed = pressed;
        }
    });
}

struct Target {
    api: &'static Api,
    window: Ptr,
    x: f64,
    y: f64,
    time: u32,
}

impl Target {
    unsafe fn event(&self, kind: c_int, fill: impl FnOnce(Ptr, Ptr)) {
        unsafe {
            let api = self.api;
            let event = (api.gdk_event_new)(kind);
            if event.is_null() {
                return;
            }
            (api.g_object_ref)(self.window);
            let device = seat_device(api, api.gdk_seat_get_pointer);
            fill(event, device);
            if !device.is_null() {
                (api.gdk_event_set_device)(event, device);
                (api.gdk_event_set_source_device)(event, device);
            }
            (api.gtk_main_do_event)(event);
            (api.gdk_event_free)(event);
        }
    }

    unsafe fn motion(&self, state: std::ffi::c_uint) {
        unsafe {
            self.event(ffi::GDK_MOTION_NOTIFY, |event, device| {
                let e = &mut *event.cast::<ffi::EventMotion>();
                e.window = self.window;
                e.send_event = 0;
                e.time = self.time;
                e.x = self.x;
                e.y = self.y;
                e.axes = null_mut();
                e.state = state;
                e.is_hint = 0;
                e.device = device;
                e.x_root = self.x;
                e.y_root = self.y;
            });
        }
    }

    unsafe fn button(&self, kind: c_int, state: std::ffi::c_uint) {
        unsafe {
            self.event(kind, |event, device| {
                let e = &mut *event.cast::<ffi::EventButton>();
                e.window = self.window;
                e.send_event = 0;
                e.time = self.time;
                e.x = self.x;
                e.y = self.y;
                e.axes = null_mut();
                e.state = state;
                e.button = 1;
                e.device = device;
                e.x_root = self.x;
                e.y_root = self.y;
            });
        }
    }

    unsafe fn crossing(&self, kind: c_int, state: std::ffi::c_uint) {
        unsafe {
            self.event(kind, |event, _| {
                let e = &mut *event.cast::<ffi::EventCrossing>();
                e.window = self.window;
                e.send_event = 0;
                e.subwindow = null_mut();
                e.time = self.time;
                e.x = self.x;
                e.y = self.y;
                e.x_root = self.x;
                e.y_root = self.y;
                e.mode = ffi::GDK_CROSSING_NORMAL;
                e.detail = ffi::GDK_NOTIFY_NONLINEAR;
                e.focus = 0;
                e.state = state;
            });
        }
    }
}

unsafe fn seat_device(api: &Api, get: unsafe extern "C" fn(Ptr) -> Ptr) -> Ptr {
    unsafe {
        let display = (api.gdk_display_get_default)();
        if display.is_null() {
            return null_mut();
        }
        let seat = (api.gdk_display_get_default_seat)(display);
        if seat.is_null() {
            return null_mut();
        }
        get(seat)
    }
}

unsafe fn reparent(api: &Api, view: Ptr, from: Ptr, to: Ptr) {
    unsafe {
        (api.g_object_ref)(view);
        (api.gtk_container_remove)(from, view);
        (api.gtk_container_add)(to, view);
        (api.g_object_unref)(view);
    }
}

unsafe extern "C" fn on_delete(_: Ptr, _: Ptr, _: Ptr) -> c_int {
    if with(|s| s.challenged && !s.embed).unwrap_or(false) {
        challenge(false, true);
    }
    1
}

unsafe extern "C" fn on_load_failed(_: Ptr, _: c_int, _: *const c_char, _: Ptr, _: Ptr) -> c_int {
    if !with(|s| s.ready).unwrap_or(true) && !finished() {
        fatal("Couldn't open the Spicy Lyrics page");
        quit(1);
    }
    0
}

unsafe extern "C" fn on_terminated(_: Ptr, _: c_int, _: Ptr) {
    if !finished() {
        fatal("The Spicy Lyrics page stopped unexpectedly");
        quit(1);
    }
}
