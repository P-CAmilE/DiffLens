//! AppKit services are registered once CPUI has created NSApplication.
use std::{
    ffi::{CStr, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};
unsafe extern "C" {
    fn difflens_register_services();
    fn difflens_fullscreen() -> i32;
    fn difflens_clipboard_paths(
        context: *mut c_void,
        push: extern "C" fn(*mut c_void, *const c_char),
    );
    fn difflens_memory_mb() -> f64;
    fn difflens_font_names(context: *mut c_void, push: extern "C" fn(*mut c_void, *const c_char));
}

pub fn register() {
    // Called on the UI thread after creating the application's first window.
    unsafe { difflens_register_services() }
}

pub fn fullscreen() -> Option<bool> {
    // AppKit has no main window when rendering to a CPUI offscreen target.
    match unsafe { difflens_fullscreen() } {
        -1 => None,
        value => Some(value != 0),
    }
}

pub fn memory_mb() -> f64 {
    // Match DiffLens's TASK_VM_INFO physical footprint, in MiB.
    unsafe { difflens_memory_mb() }
}
pub fn font_names() -> Vec<String> {
    extern "C" fn push(context: *mut c_void, value: *const c_char) {
        // The callback runs synchronously and the NSString owns this UTF-8 buffer.
        unsafe {
            let names = &mut *context.cast::<Vec<String>>();
            names.push(CStr::from_ptr(value).to_string_lossy().into_owned());
        }
    }
    let mut names = Vec::<String>::new();
    unsafe { difflens_font_names((&raw mut names).cast(), push) };
    names
}

pub fn clipboard_files() -> Vec<PathBuf> {
    extern "C" fn push(context: *mut c_void, path: *const c_char) {
        // The callback runs synchronously with the vector below alive and a valid URL path.
        unsafe {
            let files = &mut *context.cast::<Vec<PathBuf>>();
            files.push(PathBuf::from(OsStr::from_bytes(
                CStr::from_ptr(path).to_bytes(),
            )));
        }
    }
    let mut files = Vec::<PathBuf>::new();
    unsafe { difflens_clipboard_paths((&raw mut files).cast(), push) }
    files
}

use difflens_ui::{
    ai_api::{ApiKey, KeyPlace, KeyStore},
    core::lang::l,
};
use std::ffi::CString;

unsafe extern "C" {
    fn difflens_read_key(
        account: *const c_char,
        context: *mut c_void,
        receive: extern "C" fn(*mut c_void, *const u8, usize),
    ) -> i32;
    fn difflens_write_key(account: *const c_char, bytes: *const u8, length: usize) -> i32;
}

pub struct Keychain;

impl Keychain {
    fn check(status: i32) -> Result<(), String> {
        if status == 0 {
            Ok(())
        } else {
            Err(format!(
                "{} ({status})",
                l("Could not access Keychain", "无法访问钥匙串")
            ))
        }
    }
    fn write(account: &str, value: Option<&ApiKey>) -> Result<(), String> {
        let account = CString::new(account).map_err(|e| e.to_string())?;
        let (bytes, len) = value.map_or((std::ptr::null(), 0), |k| {
            (k.expose().as_ptr(), k.expose().len())
        });
        // The native call copies the bytes synchronously. A null pointer requests deletion.
        Self::check(unsafe { difflens_write_key(account.as_ptr(), bytes, len) })
    }
}

impl KeyStore for Keychain {
    fn read(&self, account: &str) -> Result<Option<ApiKey>, String> {
        extern "C" fn receive(out: *mut c_void, data: *const u8, len: usize) {
            // The callback is synchronous and NSData retains the bytes until it returns.
            unsafe {
                *out.cast::<Option<ApiKey>>() =
                    std::str::from_utf8(std::slice::from_raw_parts(data, len))
                        .ok()
                        .and_then(ApiKey::new);
            }
        }
        let account = CString::new(account).map_err(|e| e.to_string())?;
        let mut result: Option<ApiKey> = None;
        Self::check(unsafe {
            difflens_read_key(account.as_ptr(), (&raw mut result).cast(), receive)
        })?;
        Ok(result)
    }
    fn save(&self, account: &str, key: &ApiKey) -> Result<KeyPlace, String> {
        Self::write(account, Some(key)).map(|()| KeyPlace::System)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        Self::write(account, None)
    }
}

pub fn pick_projects(
    title: &str,
    wake: cpui::Waker,
) -> Option<std::sync::mpsc::Receiver<Vec<PathBuf>>> {
    use std::sync::mpsc;
    unsafe extern "C" {
        fn difflens_pick_projects(
            message: *const c_char,
            prompt: *const c_char,
            context: *mut c_void,
            push: extern "C" fn(*mut c_void, *const c_char),
            finish: extern "C" fn(*mut c_void),
        ) -> bool;
    }
    struct Selection {
        paths: Vec<PathBuf>,
        send: mpsc::Sender<Vec<PathBuf>>,
        wake: cpui::Waker,
    }
    extern "C" fn push(context: *mut c_void, path: *const c_char) {
        // The panel supplies each path on the main thread before calling finish.
        unsafe {
            (*context.cast::<Selection>())
                .paths
                .push(PathBuf::from(OsStr::from_bytes(
                    CStr::from_ptr(path).to_bytes(),
                )));
        }
    }
    extern "C" fn finish(context: *mut c_void) {
        // AppKit calls the completion handler exactly once, including on cancellation.
        let result = unsafe { Box::from_raw(context.cast::<Selection>()) };
        let _ = result.send.send(result.paths);
        result.wake.wake();
    }
    let message = CString::new(title).ok()?;
    let prompt = CString::new(l("Add", "添加")).ok()?;
    let (send, receive) = mpsc::channel();
    let selection = Box::into_raw(Box::new(Selection {
        paths: vec![],
        send,
        wake,
    }));
    // The strings are copied before returning. If there is no native window, the
    // panel never takes ownership and the caller can use CPUI's normal dialog.
    if unsafe {
        difflens_pick_projects(
            message.as_ptr(),
            prompt.as_ptr(),
            selection.cast(),
            push,
            finish,
        )
    } {
        Some(receive)
    } else {
        unsafe { drop(Box::from_raw(selection)) };
        None
    }
}

// NSMenu lives for the lifetime of the application. It only retains copied labels and IDs.
thread_local! {
    static MENU_EVENTS: std::cell::RefCell<std::collections::VecDeque<String>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    static MENU_WAKE: std::cell::OnceCell<cpui::Waker> = const { std::cell::OnceCell::new() };
}

pub fn next_menu_action() -> Option<String> {
    MENU_EVENTS.with_borrow_mut(|events| events.pop_front())
}

pub fn install_menu(wake: cpui::Waker, items: &[crate::menu::native::Item]) {
    unsafe extern "C" {
        fn difflens_begin_menu(dispatch: extern "C" fn(*const c_char));
        fn difflens_menu_item(
            depth: i32,
            title: *const c_char,
            action: *const c_char,
            shortcut: *const c_char,
            enabled: bool,
            checked: bool,
        );
        fn difflens_end_menu();
    }
    extern "C" fn dispatch(id: *const c_char) {
        // AppKit invokes the target synchronously on the main thread.
        let id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
        MENU_EVENTS.with_borrow_mut(|events| events.push_back(id));
        MENU_WAKE.with(|slot| {
            if let Some(wake) = slot.get() {
                wake.wake();
            }
        });
    }
    MENU_WAKE.with(|slot| {
        slot.get_or_init(|| wake);
    });
    // Each string is converted to an NSString before returning.
    unsafe {
        difflens_begin_menu(dispatch);
        for item in items {
            let title = CString::new(item.title.as_str()).unwrap_or_default();
            let id = CString::new(item.id).unwrap_or_default();
            let shortcut = CString::new(item.shortcut.as_str()).unwrap_or_default();
            difflens_menu_item(
                item.depth,
                title.as_ptr(),
                id.as_ptr(),
                shortcut.as_ptr(),
                item.enabled,
                item.checked,
            );
        }
        difflens_end_menu();
    }
}

pub fn menu_available() -> bool {
    unsafe extern "C" {
        fn difflens_menu_available() -> bool;
    }
    unsafe { difflens_menu_available() }
}
