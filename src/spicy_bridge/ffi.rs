use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::OnceLock;

pub type Ptr = *mut c_void;
pub type GType = usize;
pub type Callback = unsafe extern "C" fn();
pub type SourceFunc = unsafe extern "C" fn(Ptr) -> c_int;

pub const GTK_WINDOW_TOPLEVEL: c_int = 0;
pub const GTK_WIN_POS_CENTER: c_int = 1;
pub const WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER: c_int = 2;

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
    let names: [&CStr; 5] = [
        c"libglib-2.0.so.0",
        c"libgobject-2.0.so.0",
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
