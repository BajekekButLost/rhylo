use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::OnceLock;

pub type Ptr = *mut c_void;
pub type GType = usize;
pub type Callback = unsafe extern "C" fn();
pub type SourceFunc = unsafe extern "C" fn(Ptr) -> c_int;

pub const GTK_WINDOW_TOPLEVEL: c_int = 0;
pub const GTK_WIN_POS_CENTER: c_int = 1;
pub const WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER: c_int = 2;
pub const GDK_MOTION_NOTIFY: c_int = 3;
pub const GDK_BUTTON_PRESS: c_int = 4;
pub const GDK_BUTTON_RELEASE: c_int = 7;
pub const GDK_ENTER_NOTIFY: c_int = 10;
pub const GDK_LEAVE_NOTIFY: c_int = 11;
pub const GDK_FOCUS_CHANGE: c_int = 12;
pub const GDK_CROSSING_NORMAL: c_int = 0;
pub const GDK_NOTIFY_NONLINEAR: c_int = 3;
pub const GDK_BUTTON1_MASK: c_uint = 1 << 8;

#[repr(C)]
pub struct EventMotion {
    pub kind: c_int,
    pub window: Ptr,
    pub send_event: i8,
    pub time: u32,
    pub x: f64,
    pub y: f64,
    pub axes: *mut f64,
    pub state: c_uint,
    pub is_hint: i16,
    pub device: Ptr,
    pub x_root: f64,
    pub y_root: f64,
}

#[repr(C)]
pub struct EventButton {
    pub kind: c_int,
    pub window: Ptr,
    pub send_event: i8,
    pub time: u32,
    pub x: f64,
    pub y: f64,
    pub axes: *mut f64,
    pub state: c_uint,
    pub button: c_uint,
    pub device: Ptr,
    pub x_root: f64,
    pub y_root: f64,
}

#[repr(C)]
pub struct EventCrossing {
    pub kind: c_int,
    pub window: Ptr,
    pub send_event: i8,
    pub subwindow: Ptr,
    pub time: u32,
    pub x: f64,
    pub y: f64,
    pub x_root: f64,
    pub y_root: f64,
    pub mode: c_int,
    pub detail: c_int,
    pub focus: c_int,
    pub state: c_uint,
}

#[repr(C)]
pub struct EventFocus {
    pub kind: c_int,
    pub window: Ptr,
    pub send_event: i8,
    pub focus_in: i16,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::offset_of!(EventFocus, focus_in) == 18);
    assert!(std::mem::offset_of!(EventMotion, device) == 56);
    assert!(std::mem::size_of::<EventMotion>() == 80);
    assert!(std::mem::offset_of!(EventButton, button) == 52);
    assert!(std::mem::size_of::<EventButton>() == 80);
    assert!(std::mem::offset_of!(EventCrossing, time) == 32);
    assert!(std::mem::offset_of!(EventCrossing, state) == 84);
    assert!(std::mem::size_of::<EventCrossing>() == 88);
};

pub struct Api {
    pub gtk_init_check: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) -> c_int,
    pub gtk_main: unsafe extern "C" fn(),
    pub gtk_main_quit: unsafe extern "C" fn(),
    pub gtk_offscreen_window_new: unsafe extern "C" fn() -> Ptr,
    pub gtk_window_new: unsafe extern "C" fn(c_int) -> Ptr,
    pub gtk_window_set_title: unsafe extern "C" fn(Ptr, *const c_char),
    pub gtk_window_set_default_size: unsafe extern "C" fn(Ptr, c_int, c_int),
    pub gtk_window_set_position: unsafe extern "C" fn(Ptr, c_int),
    pub gtk_window_present: unsafe extern "C" fn(Ptr),
    pub gtk_window_set_resizable: unsafe extern "C" fn(Ptr, c_int),
    pub gtk_window_set_type_hint: unsafe extern "C" fn(Ptr, c_int),
    pub gtk_window_set_keep_above: unsafe extern "C" fn(Ptr, c_int),
    pub gtk_container_add: unsafe extern "C" fn(Ptr, Ptr),
    pub gtk_container_remove: unsafe extern "C" fn(Ptr, Ptr),
    pub gtk_widget_show_all: unsafe extern "C" fn(Ptr),
    pub gtk_widget_hide: unsafe extern "C" fn(Ptr),
    pub gtk_widget_set_size_request: unsafe extern "C" fn(Ptr, c_int, c_int),
    pub gtk_widget_get_window: unsafe extern "C" fn(Ptr) -> Ptr,
    pub gtk_widget_grab_focus: unsafe extern "C" fn(Ptr),
    pub gtk_main_do_event: unsafe extern "C" fn(Ptr),
    pub gtk_offscreen_window_get_pixbuf: unsafe extern "C" fn(Ptr) -> Ptr,
    pub gdk_pixbuf_get_pixels: unsafe extern "C" fn(Ptr) -> *mut u8,
    pub gdk_pixbuf_get_width: unsafe extern "C" fn(Ptr) -> c_int,
    pub gdk_pixbuf_get_height: unsafe extern "C" fn(Ptr) -> c_int,
    pub gdk_pixbuf_get_rowstride: unsafe extern "C" fn(Ptr) -> c_int,
    pub gdk_pixbuf_get_n_channels: unsafe extern "C" fn(Ptr) -> c_int,
    pub gdk_pixbuf_get_has_alpha: unsafe extern "C" fn(Ptr) -> c_int,
    pub gdk_event_new: unsafe extern "C" fn(c_int) -> Ptr,
    pub gdk_event_free: unsafe extern "C" fn(Ptr),
    pub gdk_event_set_device: unsafe extern "C" fn(Ptr, Ptr),
    pub gdk_event_set_source_device: unsafe extern "C" fn(Ptr, Ptr),
    pub gdk_display_get_default: unsafe extern "C" fn() -> Ptr,
    pub gdk_display_get_default_seat: unsafe extern "C" fn(Ptr) -> Ptr,
    pub gdk_seat_get_pointer: unsafe extern "C" fn(Ptr) -> Ptr,
    pub gdk_seat_get_keyboard: unsafe extern "C" fn(Ptr) -> Ptr,
    pub g_object_new: unsafe extern "C" fn(GType, *const c_char, ...) -> Ptr,
    pub g_object_ref: unsafe extern "C" fn(Ptr) -> Ptr,
    pub g_object_unref: unsafe extern "C" fn(Ptr),
    pub g_signal_connect_data:
        unsafe extern "C" fn(Ptr, *const c_char, Callback, Ptr, Ptr, c_int) -> c_ulong,
    pub g_idle_add: unsafe extern "C" fn(SourceFunc, Ptr) -> c_uint,
    pub g_timeout_add: unsafe extern "C" fn(c_uint, SourceFunc, Ptr) -> c_uint,
    pub g_free: unsafe extern "C" fn(Ptr),
    pub webkit_website_data_manager_get_type: unsafe extern "C" fn() -> GType,
    pub webkit_web_context_new_with_website_data_manager: unsafe extern "C" fn(Ptr) -> Ptr,
    pub webkit_web_context_set_cache_model: unsafe extern "C" fn(Ptr, c_int),
    pub webkit_website_data_manager_get_cookie_manager: unsafe extern "C" fn(Ptr) -> Ptr,
    pub webkit_cookie_manager_set_persistent_storage: unsafe extern "C" fn(Ptr, *const c_char, c_int),
    pub webkit_cookie_manager_set_accept_policy: unsafe extern "C" fn(Ptr, c_int),
    pub webkit_user_content_manager_new: unsafe extern "C" fn() -> Ptr,
    pub webkit_user_content_manager_register_script_message_handler:
        unsafe extern "C" fn(Ptr, *const c_char) -> c_int,
    pub webkit_web_view_get_type: unsafe extern "C" fn() -> GType,
    pub webkit_web_view_load_uri: unsafe extern "C" fn(Ptr, *const c_char),
    pub webkit_web_view_get_settings: unsafe extern "C" fn(Ptr) -> Ptr,
    pub webkit_settings_set_enable_write_console_messages_to_stdout:
        unsafe extern "C" fn(Ptr, c_int),
    pub webkit_settings_set_hardware_acceleration_policy: unsafe extern "C" fn(Ptr, c_int),
    pub webkit_web_view_evaluate_javascript: unsafe extern "C" fn(
        Ptr,
        *const c_char,
        isize,
        *const c_char,
        *const c_char,
        Ptr,
        Ptr,
        Ptr,
    ),
    pub webkit_javascript_result_get_js_value: unsafe extern "C" fn(Ptr) -> Ptr,
    pub jsc_value_to_string: unsafe extern "C" fn(Ptr) -> *mut c_char,
    _libs: Vec<usize>,
}

unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Option<Api>> = OnceLock::new();

pub fn api() -> Option<&'static Api> {
    API.get_or_init(load).as_ref()
}

fn open(name: &CStr) -> Option<Ptr> {
    let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    (!handle.is_null()).then_some(handle)
}

fn find(libs: &[Ptr], name: &CStr) -> Option<Ptr> {
    libs.iter().find_map(|&lib| {
        let sym = unsafe { libc::dlsym(lib, name.as_ptr()) };
        (!sym.is_null()).then_some(sym)
    })
}

unsafe fn cast<F: Copy>(sym: Ptr) -> F {
    const { assert!(std::mem::size_of::<F>() == std::mem::size_of::<Ptr>()) };
    unsafe { std::mem::transmute_copy::<Ptr, F>(&sym) }
}

macro_rules! bind {
    ($libs:expr, $name:ident) => {{
        let name = concat!(stringify!($name), "\0");
        let sym = find($libs, CStr::from_bytes_with_nul(name.as_bytes()).ok()?)?;
        unsafe { cast(sym) }
    }};
}

fn load() -> Option<Api> {
    let names: [&CStr; 7] = [
        c"libglib-2.0.so.0",
        c"libgobject-2.0.so.0",
        c"libgdk_pixbuf-2.0.so.0",
        c"libgdk-3.so.0",
        c"libgtk-3.so.0",
        c"libjavascriptcoregtk-4.1.so.0",
        c"libwebkit2gtk-4.1.so.0",
    ];
    let mut libs = Vec::with_capacity(names.len());
    for name in names {
        libs.push(open(name)?);
    }
    let l = libs.as_slice();
    Some(Api {
        gtk_init_check: bind!(l, gtk_init_check),
        gtk_main: bind!(l, gtk_main),
        gtk_main_quit: bind!(l, gtk_main_quit),
        gtk_offscreen_window_new: bind!(l, gtk_offscreen_window_new),
        gtk_window_new: bind!(l, gtk_window_new),
        gtk_window_set_title: bind!(l, gtk_window_set_title),
        gtk_window_set_default_size: bind!(l, gtk_window_set_default_size),
        gtk_window_set_position: bind!(l, gtk_window_set_position),
        gtk_window_present: bind!(l, gtk_window_present),
        gtk_window_set_resizable: bind!(l, gtk_window_set_resizable),
        gtk_window_set_type_hint: bind!(l, gtk_window_set_type_hint),
        gtk_window_set_keep_above: bind!(l, gtk_window_set_keep_above),
        gtk_container_add: bind!(l, gtk_container_add),
        gtk_container_remove: bind!(l, gtk_container_remove),
        gtk_widget_show_all: bind!(l, gtk_widget_show_all),
        gtk_widget_hide: bind!(l, gtk_widget_hide),
        gtk_widget_set_size_request: bind!(l, gtk_widget_set_size_request),
        gtk_widget_get_window: bind!(l, gtk_widget_get_window),
        gtk_widget_grab_focus: bind!(l, gtk_widget_grab_focus),
        gtk_main_do_event: bind!(l, gtk_main_do_event),
        gtk_offscreen_window_get_pixbuf: bind!(l, gtk_offscreen_window_get_pixbuf),
        gdk_pixbuf_get_pixels: bind!(l, gdk_pixbuf_get_pixels),
        gdk_pixbuf_get_width: bind!(l, gdk_pixbuf_get_width),
        gdk_pixbuf_get_height: bind!(l, gdk_pixbuf_get_height),
        gdk_pixbuf_get_rowstride: bind!(l, gdk_pixbuf_get_rowstride),
        gdk_pixbuf_get_n_channels: bind!(l, gdk_pixbuf_get_n_channels),
        gdk_pixbuf_get_has_alpha: bind!(l, gdk_pixbuf_get_has_alpha),
        gdk_event_new: bind!(l, gdk_event_new),
        gdk_event_free: bind!(l, gdk_event_free),
        gdk_event_set_device: bind!(l, gdk_event_set_device),
        gdk_event_set_source_device: bind!(l, gdk_event_set_source_device),
        gdk_display_get_default: bind!(l, gdk_display_get_default),
        gdk_display_get_default_seat: bind!(l, gdk_display_get_default_seat),
        gdk_seat_get_pointer: bind!(l, gdk_seat_get_pointer),
        gdk_seat_get_keyboard: bind!(l, gdk_seat_get_keyboard),
        g_object_new: bind!(l, g_object_new),
        g_object_ref: bind!(l, g_object_ref),
        g_object_unref: bind!(l, g_object_unref),
        g_signal_connect_data: bind!(l, g_signal_connect_data),
        g_idle_add: bind!(l, g_idle_add),
        g_timeout_add: bind!(l, g_timeout_add),
        g_free: bind!(l, g_free),
        webkit_website_data_manager_get_type: bind!(l, webkit_website_data_manager_get_type),
        webkit_web_context_set_cache_model: bind!(l, webkit_web_context_set_cache_model),
        webkit_website_data_manager_get_cookie_manager: bind!(l, webkit_website_data_manager_get_cookie_manager),
        webkit_cookie_manager_set_persistent_storage: bind!(l, webkit_cookie_manager_set_persistent_storage),
        webkit_cookie_manager_set_accept_policy: bind!(l, webkit_cookie_manager_set_accept_policy),
        webkit_web_context_new_with_website_data_manager: bind!(
            l,
            webkit_web_context_new_with_website_data_manager
        ),
        webkit_user_content_manager_new: bind!(l, webkit_user_content_manager_new),
        webkit_user_content_manager_register_script_message_handler: bind!(
            l,
            webkit_user_content_manager_register_script_message_handler
        ),
        webkit_web_view_get_type: bind!(l, webkit_web_view_get_type),
        webkit_web_view_load_uri: bind!(l, webkit_web_view_load_uri),
        webkit_web_view_get_settings: bind!(l, webkit_web_view_get_settings),
        webkit_settings_set_enable_write_console_messages_to_stdout: bind!(
            l,
            webkit_settings_set_enable_write_console_messages_to_stdout
        ),
        webkit_settings_set_hardware_acceleration_policy: bind!(
            l,
            webkit_settings_set_hardware_acceleration_policy
        ),
        webkit_web_view_evaluate_javascript: bind!(l, webkit_web_view_evaluate_javascript),
        webkit_javascript_result_get_js_value: bind!(l, webkit_javascript_result_get_js_value),
        jsc_value_to_string: bind!(l, jsc_value_to_string),
        _libs: libs.iter().map(|&p| p as usize).collect(),
    })
}

pub fn signal(api: &Api, instance: Ptr, name: &CStr, handler: Callback) {
    unsafe {
        (api.g_signal_connect_data)(
            instance,
            name.as_ptr(),
            handler,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        );
    }
}

pub fn take_string(api: &Api, raw: *mut c_char) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { (api.g_free)(raw.cast()) };
    Some(text)
}
