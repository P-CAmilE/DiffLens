use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::Write;
#[cfg(test)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use std::sync::{Arc, OnceLock};

use crate::unix_ai::private_file;
use difflens_ui::ai_api::{ApiKey, KeyPlace, KeyStore};

use difflens_ui::core::lang::l;

// MARK: - The key

/// Why a keyring did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RingError {
    /// There is none here: no libsecret, or no keyring service on the desktop.
    Missing(String),
    /// There is one, and it said no: the user left it locked, for one.
    Refused(String),
}

/// The desktop's keyring.
pub trait Ring: Send + Sync {
    fn read(&self, account: &str) -> Result<Option<String>, RingError>;
    fn save(&self, account: &str, key: &str) -> Result<(), RingError>;
    fn clear(&self, account: &str) -> Result<(), RingError>;
}

/// The key in the keyring, or where there is none in `file`, which only the user can read.
pub struct Keys<R: Ring> {
    pub ring: R,
    pub file: PathBuf,
}

/// The keys of this user, the file beside settings.ini.
pub fn key_store(config: &Path) -> Arc<dyn KeyStore> {
    Arc::new(Keys {
        ring: Libsecret,
        file: config.join("ai-key"),
    })
}

impl<R: Ring> Keys<R> {
    /// The key in the file, when it is this account's: the account on the first line, the key on the second.
    fn in_file(&self, account: &str) -> Option<ApiKey> {
        let text = std::fs::read_to_string(&self.file).ok()?;
        let (first, rest) = text.split_once('\n')?;
        (first == account).then(|| ApiKey::new(rest)).flatten()
    }

    fn write_file(&self, account: &str, key: &ApiKey) -> std::io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = self.file.with_extension("new");
        let _ = std::fs::remove_file(&new);
        private_file(&new)?.write_all(format!("{account}\n{}\n", key.expose()).as_bytes())?;
        std::fs::rename(&new, &self.file)
    }

    fn remove_file(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

impl<R: Ring> KeyStore for Keys<R> {
    fn read(&self, account: &str) -> Result<Option<ApiKey>, String> {
        if let Some(key) = self.in_file(account) {
            return Ok(Some(key));
        }
        match self.ring.read(account) {
            Ok(key) => Ok(key.as_deref().and_then(ApiKey::new)),
            Err(RingError::Missing(e) | RingError::Refused(e)) => Err(e),
        }
    }

    fn save(&self, account: &str, key: &ApiKey) -> Result<KeyPlace, String> {
        match self.ring.save(account, key.expose()) {
            Ok(()) => {
                self.remove_file()?;
                Ok(KeyPlace::System)
            }
            Err(RingError::Missing(_)) => {
                self.write_file(account, key).map_err(|e| e.to_string())?;
                Ok(KeyPlace::File)
            }
            // Not into the file behind the user's back, when they have a keyring and kept it closed.
            Err(RingError::Refused(e)) => Err(e),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        if self.in_file(account).is_some() {
            return self.remove_file();
        }
        match self.ring.clear(account) {
            Err(RingError::Refused(e)) => Err(e),
            _ => Ok(()),
        }
    }
}

/// The keyring through libsecret (GNOME Keyring, KWallet, KeePassXC), loaded when it is first needed: DiffLens runs
/// without it.
pub struct Libsecret;

#[repr(C)]
struct SchemaAttribute {
    name: *const c_char,
    kind: c_int,
}

/// libsecret's `SecretSchema`, as secret-schema.h lays it out.
#[repr(C)]
struct Schema {
    name: *const c_char,
    flags: c_int,
    attributes: [SchemaAttribute; 32],
    reserved: c_int,
    reserved_pointers: [*mut c_void; 7],
}

/// GLib's `GError`.
#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

type Store = unsafe extern "C" fn(
    *const Schema,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
    *mut *mut GError,
    ...
) -> c_int;
type Lookup =
    unsafe extern "C" fn(*const Schema, *mut c_void, *mut *mut GError, ...) -> *mut c_char;
type Clear = unsafe extern "C" fn(*const Schema, *mut c_void, *mut *mut GError, ...) -> c_int;

#[derive(Clone, Copy)]
struct Functions {
    store: Store,
    lookup: Lookup,
    clear: Clear,
    free_password: unsafe extern "C" fn(*mut c_char),
    free_error: unsafe extern "C" fn(*mut GError),
    quark_name: unsafe extern "C" fn(u32) -> *const c_char,
}

impl Functions {
    fn load() -> Option<Functions> {
        static LOADED: OnceLock<Option<Functions>> = OnceLock::new();
        *LOADED.get_or_init(|| unsafe {
            let library = libc::dlopen(c"libsecret-1.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if library.is_null() {
                return None;
            }
            // GLib's own two come through libsecret, which is linked with it.
            let find = |name: &CStr| {
                let at = libc::dlsym(library, name.as_ptr());
                (!at.is_null()).then_some(at)
            };
            Some(Functions {
                store: std::mem::transmute::<*mut c_void, Store>(find(c"secret_password_store_sync")?),
                lookup: std::mem::transmute::<*mut c_void, Lookup>(find(c"secret_password_lookup_sync")?),
                clear: std::mem::transmute::<*mut c_void, Clear>(find(c"secret_password_clear_sync")?),
                free_password: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_char)>(find(c"secret_password_free")?),
                free_error: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut GError)>(find(c"g_error_free")?),
                quark_name: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> *const c_char>(find(c"g_quark_to_string")?),
            })
        })
    }

    /// What `error` says, and frees it.
    unsafe fn take(&self, error: *mut GError) -> RingError {
        unsafe {
            let e = &*error;
            let domain = (self.quark_name)(e.domain);
            let domain = if domain.is_null() {
                String::new()
            } else {
                CStr::from_ptr(domain).to_string_lossy().into_owned()
            };
            let message = if e.message.is_null() {
                String::new()
            } else {
                CStr::from_ptr(e.message).to_string_lossy().into_owned()
            };
            let code = e.code;
            (self.free_error)(error);
            ring_error(&domain, code, message)
        }
    }
}

/// Errors of the bus mean no keyring answers there; libsecret's own, and a prompt the user closed, that one did.
fn ring_error(domain: &str, code: i32, message: String) -> RingError {
    const IO_CANCELLED: i32 = 19;
    match domain {
        "g-dbus-error-quark" => RingError::Missing(message),
        "g-io-error-quark" if code != IO_CANCELLED => RingError::Missing(message),
        _ => RingError::Refused(message),
    }
}

const ATTRIBUTE: &CStr = c"address";

fn schema() -> Schema {
    let mut attributes = [const {
        SchemaAttribute {
            name: std::ptr::null(),
            kind: 0,
        }
    }; 32];
    // SECRET_SCHEMA_ATTRIBUTE_STRING is 0.
    attributes[0].name = ATTRIBUTE.as_ptr();
    Schema {
        name: c"io.difflens.desktop.ai".as_ptr(),
        flags: 0,
        attributes,
        reserved: 0,
        reserved_pointers: [std::ptr::null_mut(); 7],
    }
}

impl Libsecret {
    fn functions() -> Result<Functions, RingError> {
        Functions::load().ok_or_else(|| {
            RingError::Missing(l("libsecret is not installed", "没有安装 libsecret"))
        })
    }

    fn text(text: &str) -> Result<CString, RingError> {
        CString::new(text).map_err(|e| RingError::Refused(e.to_string()))
    }
}

impl Ring for Libsecret {
    fn read(&self, account: &str) -> Result<Option<String>, RingError> {
        let f = Self::functions()?;
        let account = Self::text(account)?;
        let schema = schema();
        let mut error = std::ptr::null_mut();
        unsafe {
            let found = (f.lookup)(
                &schema,
                std::ptr::null_mut(),
                &mut error,
                ATTRIBUTE.as_ptr(),
                account.as_ptr(),
                std::ptr::null::<c_char>(),
            );
            if !error.is_null() {
                return Err(f.take(error));
            }
            if found.is_null() {
                return Ok(None);
            }
            let key = CStr::from_ptr(found).to_string_lossy().into_owned();
            (f.free_password)(found);
            Ok(Some(key))
        }
    }

    fn save(&self, account: &str, key: &str) -> Result<(), RingError> {
        let f = Self::functions()?;
        let label = Self::text(&format!("DiffLens AI: {account}"))?;
        let (account, key) = (Self::text(account)?, Self::text(key)?);
        let schema = schema();
        let mut error = std::ptr::null_mut();
        unsafe {
            // No collection named: the default one, which opens with the session.
            let saved = (f.store)(
                &schema,
                std::ptr::null(),
                label.as_ptr(),
                key.as_ptr(),
                std::ptr::null_mut(),
                &mut error,
                ATTRIBUTE.as_ptr(),
                account.as_ptr(),
                std::ptr::null::<c_char>(),
            );
            if !error.is_null() {
                return Err(f.take(error));
            }
            if saved == 0 {
                return Err(RingError::Refused(l(
                    "the keyring stayed locked",
                    "密钥环没有解锁",
                )));
            }
        }
        Ok(())
    }

    fn clear(&self, account: &str) -> Result<(), RingError> {
        let f = Self::functions()?;
        let account = Self::text(account)?;
        let schema = schema();
        let mut error = std::ptr::null_mut();
        unsafe {
            (f.clear)(
                &schema,
                std::ptr::null_mut(),
                &mut error,
                ATTRIBUTE.as_ptr(),
                account.as_ptr(),
                std::ptr::null::<c_char>(),
            );
            if !error.is_null() {
                return Err(f.take(error));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A keyring for tests: there, missing, or locked.
    #[derive(Default)]
    struct FakeRing {
        error: Mutex<Option<RingError>>,
        held: Mutex<HashMap<String, String>>,
    }

    impl FakeRing {
        fn check(&self) -> Result<(), RingError> {
            self.error.lock().unwrap().clone().map_or(Ok(()), Err)
        }
    }

    impl Ring for FakeRing {
        fn read(&self, account: &str) -> Result<Option<String>, RingError> {
            self.check()
                .map(|()| self.held.lock().unwrap().get(account).cloned())
        }
        fn save(&self, account: &str, key: &str) -> Result<(), RingError> {
            self.check()
                .map(|()| drop(self.held.lock().unwrap().insert(account.into(), key.into())))
        }
        fn clear(&self, account: &str) -> Result<(), RingError> {
            self.check()
                .map(|()| drop(self.held.lock().unwrap().remove(account)))
        }
    }

    #[test]
    fn the_key_is_in_the_keyring_or_in_a_file_of_the_users_own() {
        let dir = tempfile::tempdir().unwrap();
        let keys = Keys {
            ring: FakeRing::default(),
            file: dir.path().join("DiffLens/ai-key"),
        };
        let (one, two) = (
            ApiKey::new("sk-test-1").unwrap(),
            ApiKey::new("sk-test-2").unwrap(),
        );
        // With a keyring: there, and nowhere else.
        assert_eq!(keys.save("https://a", &one), Ok(KeyPlace::System));
        assert!(!keys.file.exists());
        assert_eq!(keys.read("https://a"), Ok(Some(one.clone())));
        assert_eq!(keys.read("https://b"), Ok(None));
        keys.delete("https://a").unwrap();
        assert_eq!(keys.read("https://a"), Ok(None));
        // Locked, and kept so: no key, and no file instead.
        *keys.ring.error.lock().unwrap() = Some(RingError::Refused("locked".into()));
        assert_eq!(keys.save("https://a", &one), Err("locked".into()));
        assert!(!keys.file.exists());
        assert_eq!(keys.read("https://a"), Err("locked".into()));
        // None at all: the file, for this user alone, and for the address it was typed for.
        *keys.ring.error.lock().unwrap() = Some(RingError::Missing("none".into()));
        assert_eq!(keys.save("https://a", &one), Ok(KeyPlace::File));
        assert_eq!(
            std::fs::metadata(&keys.file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(keys.read("https://a"), Ok(Some(one)));
        assert_eq!(keys.read("https://b"), Err("none".into()));
        assert_eq!(keys.save("https://b", &two), Ok(KeyPlace::File));
        assert_eq!(keys.read("https://b"), Ok(Some(two.clone())));
        keys.delete("https://b").unwrap();
        assert!(!keys.file.exists());
        // A keyring since: the next key goes there, and the file goes.
        keys.save("https://b", &two).unwrap();
        *keys.ring.error.lock().unwrap() = None;
        assert_eq!(keys.save("https://b", &two), Ok(KeyPlace::System));
        assert!(!keys.file.exists());
    }

    #[test]
    fn a_missing_keyring_is_told_from_a_locked_one() {
        let of = |domain: &str, code: i32| ring_error(domain, code, "x".into());
        assert_eq!(of("g-dbus-error-quark", 2), RingError::Missing("x".into()));
        assert_eq!(of("g-io-error-quark", 1), RingError::Missing("x".into()));
        assert_eq!(of("g-io-error-quark", 19), RingError::Refused("x".into()));
        assert_eq!(of("secret-error", 2), RingError::Refused("x".into()));
        // The layout secret-schema.h gives it on 64-bit systems.
        assert_eq!(std::mem::size_of::<Schema>(), 8 + 8 + 32 * 16 + 8 + 7 * 8);
    }
}
