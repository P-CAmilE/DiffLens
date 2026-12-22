use windows::{
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
    core::{HSTRING, PCWSTR, w},
};
pub fn wsl_distros() -> Vec<String> {
    const LXSS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Lxss");
    let text = |key: HKEY, sub: PCWSTR, name: PCWSTR| -> Option<String> {
        let mut size = 0u32;
        unsafe {
            if RegGetValueW(key, sub, name, RRF_RT_REG_SZ, None, None, Some(&mut size))
                != ERROR_SUCCESS
                || size < 2
            {
                return None;
            }
            let mut buf = vec![0u16; size as usize / 2];
            if RegGetValueW(
                key,
                sub,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            ) != ERROR_SUCCESS
            {
                return None;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..len]))
        }
    };
    let mut root = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, LXSS, None, KEY_READ, &mut root) } != ERROR_SUCCESS
    {
        return Vec::new();
    }
    let default = text(root, PCWSTR::null(), w!("DefaultDistribution"));
    let mut found: Vec<(bool, String)> = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 128];
        let mut len = name.len() as u32;
        let r = unsafe {
            RegEnumKeyExW(
                root,
                index,
                Some(windows::core::PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if r != ERROR_SUCCESS {
            break;
        }
        let key = String::from_utf16_lossy(&name[..len as usize]);
        let sub = HSTRING::from(key.as_str());
        if let Some(distro) = text(root, PCWSTR(sub.as_ptr()), w!("DistributionName")) {
            found.push((
                default
                    .as_deref()
                    .is_some_and(|d| d.eq_ignore_ascii_case(&key)),
                distro,
            ));
        }
    }
    unsafe {
        let _ = RegCloseKey(root);
    }
    found.sort_by_key(|(is_default, _)| !is_default);
    found.into_iter().map(|(_, name)| name).collect()
}
