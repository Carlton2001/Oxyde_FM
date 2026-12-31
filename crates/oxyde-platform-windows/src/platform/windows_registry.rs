//! Read-only registry helpers.
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE,
    RRF_RT_REG_DWORD,
};

pub(super) struct Key(pub(super) HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
pub(super) fn open(parent: HKEY, name: &str) -> Option<Key> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut key = HKEY::default();
    unsafe {
        (RegOpenKeyExW(
            parent,
            PCWSTR(wide.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS,
            &mut key,
        )
        .0 == 0)
            .then_some(Key(key))
    }
}
pub(super) fn subkey_names(key: HKEY) -> Vec<String> {
    let mut names = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        unsafe {
            if RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .0 != 0
            {
                break;
            }
        }
        if let Ok(name) = String::from_utf16(&name[..len as usize]) {
            names.push(name);
        }
    }
    names
}
pub(super) fn string(key: HKEY, name: PCWSTR) -> Option<String> {
    let mut data = [0u16; 32768];
    let mut bytes = (data.len() * 2) as u32;
    let mut kind = REG_VALUE_TYPE::default();
    unsafe {
        if RegQueryValueExW(
            key,
            name,
            None,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .0 != 0
        {
            return None;
        }
    }
    if kind != REG_SZ || bytes < 2 || bytes as usize > data.len() * 2 || !bytes.is_multiple_of(2) {
        return None;
    }
    let value = String::from_utf16(&data[..bytes as usize / 2]).ok()?;
    let value = value.trim_end_matches('\0');
    (!value.is_empty()).then(|| value.to_owned())
}
/// The mode chosen for applications in the Windows colors settings, which writes no value
/// until it is changed.
pub(super) fn prefers_dark() -> Option<bool> {
    let mut light = 0u32;
    let mut bytes = size_of_val(&light) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            windows::core::w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut bytes),
        )
    };
    (result.0 == 0).then_some(light == 0)
}
/// The Windows build number; Windows 11 starts at 22000.
pub(super) fn windows_build() -> Option<u32> {
    let key = open(
        windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
    )?;
    string(key.0, windows::core::w!("CurrentBuildNumber"))?
        .trim()
        .parse()
        .ok()
}
