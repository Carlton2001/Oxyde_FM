pub(super) fn get_shortcut_info(path: &std::path::Path) -> Option<crate::models::ShortcutInfo> {
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        return None;
    }

    unsafe {
        let _com = super::windows_com::ComApartment::sta().ok()?;

        let link: IShellLinkW = match CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) {
            Ok(l) => l,
            Err(_) => {
                return None;
            }
        };

        let persist: IPersistFile = match link.cast() {
            Ok(p) => p,
            Err(_) => {
                return None;
            }
        };

        let wide_path = crate::utils::path_text::hstring(path).ok()?;
        if persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).is_err() {
            return None;
        }

        let mut target_buf = [0u16; 32768];
        let mut find_data = WIN32_FIND_DATAW::default();
        link.GetPath(&mut target_buf, &mut find_data, 4).ok()?;
        let target = String::from_utf16_lossy(&target_buf)
            .trim_matches('\0')
            .to_string();

        let mut args_buf = [0u16; 32768];
        link.GetArguments(&mut args_buf).ok()?;
        let arguments = String::from_utf16_lossy(&args_buf)
            .trim_matches('\0')
            .to_string();

        let mut dir_buf = [0u16; 32768];
        link.GetWorkingDirectory(&mut dir_buf).ok()?;
        let working_dir = String::from_utf16_lossy(&dir_buf)
            .trim_matches('\0')
            .to_string();

        let mut desc_buf = [0u16; 32768];
        link.GetDescription(&mut desc_buf).ok()?;
        let description = String::from_utf16_lossy(&desc_buf)
            .trim_matches('\0')
            .to_string();

        let run_window = link.GetShowCmd().map(|cmd| cmd.0).unwrap_or(1);

        Some(crate::models::ShortcutInfo {
            target,
            arguments,
            working_dir,
            description,
            run_window,
        })
    }
}

/// What a shortcut opens.
pub(super) struct Link {
    /// Its file or folder, environment variables expanded; None when it names none.
    pub target: Option<std::path::PathBuf>,
    pub arguments: String,
    /// It starts an application of the Apps folder, a packaged one having no file.
    pub application: bool,
}

/// Reads the shortcut at `path`. Blocking.
pub(super) fn link(path: &std::path::Path) -> Option<Link> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
    };
    use windows::Win32::UI::Shell::{
        FOLDERID_AppsFolder, ILFree, ILIsParent, IShellLinkW, SHGetKnownFolderIDList, ShellLink,
    };
    let _com = super::windows_com::ComApartment::sta().ok()?;
    let wide = crate::utils::path_text::hstring(path).ok()?;
    let mut file_name = vec![0u16; 32768];
    let mut arguments = vec![0u16; 32768];
    let text = |found: &[u16]| {
        let end = found.iter().position(|unit| *unit == 0).unwrap_or(0);
        std::ffi::OsString::from_wide(&found[..end])
    };
    // SAFETY: COM calls in this apartment, on buffers that outlive them; the item lists
    // are freed once compared.
    let application = unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        // A shortcut to no file answers with an empty path, or an error.
        let _ = link.GetPath(&mut file_name, &mut Default::default(), 0);
        link.GetArguments(&mut arguments).ok()?;
        let applications = SHGetKnownFolderIDList(&FOLDERID_AppsFolder, 0, None).ok()?;
        let item = link.GetIDList().ok();
        let found = item.is_some_and(|item| ILIsParent(applications, item, true).as_bool());
        if let Some(item) = item {
            ILFree(Some(item));
        }
        ILFree(Some(applications));
        found
    };
    let target = text(&file_name);
    Some(Link {
        target: (!target.is_empty()).then(|| target.into()),
        arguments: text(&arguments).to_string_lossy().into_owned(),
        application,
    })
}

/// The largest shortcut copied for a shortcut to a shortcut.
const MAX_SHORTCUT: u64 = 1024 * 1024;

/// The bytes of a shortcut to `target`: target and working folder, the icon left to the
/// system. As Explorer, a shortcut gets a copy of itself. Blocking.
pub(super) fn new_shortcut(target: &std::path::Path) -> std::io::Result<std::sync::Arc<[u8]>> {
    use std::io::{Error, ErrorKind};
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::MAX_PATH;
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CoCreateInstance, IPersistStream, CLSCTX_INPROC_SERVER, STREAM_SEEK_CUR, STREAM_SEEK_SET,
    };
    use windows::Win32::UI::Shell::{
        ILFree, IShellLinkW, SHCreateMemStream, SHParseDisplayName, ShellLink,
    };

    let metadata = std::fs::symlink_metadata(target)?;
    let shortcut = target
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"));
    if shortcut && metadata.is_file() {
        if metadata.len() > MAX_SHORTCUT {
            return Err(ErrorKind::FileTooLarge.into());
        }
        return Ok(std::fs::read(target)?.into());
    }
    let com = |error: windows::core::Error| Error::other(error.to_string());
    let _com = super::windows_com::ComApartment::sta_or_existing().map_err(com)?;
    // SAFETY: COM calls on objects created here; the strings and buffers outlive them.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(com)?;
        // By its item, as Explorer: `SetPath` refuses long paths and names such as
        // `a%TEMP%.txt`.
        let path = crate::utils::path_text::hstring(target)?;
        let mut item = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item, 0, None).map_err(com)?;
        let set = link.SetIDList(item);
        ILFree(Some(item));
        set.map_err(com)?;
        // A link to a folder is taken for one: no folder to start in.
        if !std::fs::metadata(target).is_ok_and(|metadata| metadata.is_dir()) {
            // The folder as the shortcut names it, short where the whole path does not fit. A
            // volume without short names has it cut, which leads nowhere: better none then.
            let mut written = [0_u16; 32768];
            let mut found = WIN32_FIND_DATAW::default();
            let named = link
                .GetPath(&mut written, &mut found, 4)
                .ok()
                .and_then(|()| {
                    let length = written.iter().position(|unit| *unit == 0)?;
                    let path = std::path::PathBuf::from(
                        <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(
                            &written[..length],
                        ),
                    );
                    std::fs::symlink_metadata(&path).ok()?;
                    path.parent().map(std::path::Path::to_path_buf)
                });
            if let Some(folder) = named.or_else(|| target.parent().map(Into::into)) {
                let folder = crate::utils::path_text::hstring(folder)?;
                if folder.len() < MAX_PATH as usize {
                    link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))
                        .map_err(com)?;
                }
            }
        }
        // Saved in memory: the file is then created under a name that is free.
        let stream = SHCreateMemStream(None).ok_or_else(|| Error::from(ErrorKind::OutOfMemory))?;
        link.cast::<IPersistStream>()
            .map_err(com)?
            .Save(&stream, true)
            .map_err(com)?;
        let mut length = 0;
        stream
            .Seek(0, STREAM_SEEK_CUR, Some(&mut length))
            .map_err(com)?;
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(com)?;
        let mut bytes = vec![0_u8; usize::try_from(length).map_err(Error::other)?];
        let mut read = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                u32::try_from(bytes.len()).map_err(Error::other)?,
                Some(&mut read),
            )
            .ok()
            .map_err(com)?;
        if read as usize != bytes.len() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(bytes.into())
    }
}

pub(super) fn set_shortcut_info(
    path: &str,
    info: &crate::models::ShortcutInfo,
) -> Result<(), String> {
    if !std::path::Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        return Err("Only .lnk files can be edited".into());
    }
    if [
        info.target.as_str(),
        info.arguments.as_str(),
        info.working_dir.as_str(),
        info.description.as_str(),
    ]
    .iter()
    .any(|value| value.contains('\0'))
    {
        return Err("Invalid shortcut fields".into());
    }
    (|| -> Result<(), crate::models::CommandError> {
        use crate::models::CommandError;
        use windows::core::{Interface, HSTRING, PCWSTR};
        use windows::Win32::System::Com::{
            CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READWRITE,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let path_buf = crate::utils::path_text::decode(path);
        let wide = |path: &std::path::Path| {
            crate::utils::path_text::hstring(path)
                .map_err(|error| CommandError::SystemError(error.to_string()))
        };

        unsafe {
            let _com = super::windows_com::ComApartment::sta()
                .map_err(|e| CommandError::SystemError(e.to_string()))?;

            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| {
                    CommandError::SystemError(format!("CoCreateInstance failed: {}", e))
                })?;

            let persist: IPersistFile = link.cast().map_err(|e| {
                CommandError::SystemError(format!("Cast to IPersistFile failed: {}", e))
            })?;

            let wide_path = wide(&path_buf)?;
            persist
                .Load(PCWSTR(wide_path.as_ptr()), STGM_READWRITE)
                .map_err(|e| CommandError::SystemError(format!("Load failed: {}", e)))?;

            // Rewriting an unchanged target would turn an advertised or Shell-only
            // shortcut into a plain path, so only an edited target is written.
            let mut current = [0u16; 32768];
            let mut find_data = windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW::default();
            let unchanged = link.GetPath(&mut current, &mut find_data, 4).is_ok()
                && String::from_utf16_lossy(&current).trim_matches('\0') == info.target;
            if !unchanged {
                if info.target.trim().is_empty() {
                    return Err(CommandError::SystemError("Invalid shortcut fields".into()));
                }
                let wide_target = HSTRING::from(info.target.as_str());
                link.SetPath(PCWSTR(wide_target.as_ptr()))
                    .map_err(|e| CommandError::SystemError(format!("SetPath failed: {}", e)))?;
            }

            let wide_args = HSTRING::from(info.arguments.as_str());
            link.SetArguments(PCWSTR(wide_args.as_ptr()))
                .map_err(|e| CommandError::SystemError(format!("SetArguments failed: {}", e)))?;

            let wide_dir = HSTRING::from(info.working_dir.as_str());
            link.SetWorkingDirectory(PCWSTR(wide_dir.as_ptr()))
                .map_err(|e| {
                    CommandError::SystemError(format!("SetWorkingDirectory failed: {}", e))
                })?;

            let wide_desc = HSTRING::from(info.description.as_str());
            link.SetDescription(PCWSTR(wide_desc.as_ptr()))
                .map_err(|e| CommandError::SystemError(format!("SetDescription failed: {}", e)))?;

            link.SetShowCmd(windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD(
                info.run_window,
            ))
            .map_err(|e| CommandError::SystemError(format!("SetShowCmd failed: {}", e)))?;

            // Written beside the shortcut, then put in its place: a full disk or a power
            // cut leaves the old shortcut, not a truncated one.
            let temporary = path_buf.with_extension("lnk.oxyde-tmp");
            let wide_temporary = wide(&temporary)?;
            let saved = persist
                .Save(PCWSTR(wide_temporary.as_ptr()), true)
                .map_err(|e| CommandError::SystemError(format!("Save failed: {}", e)));
            drop(persist);
            drop(link);
            let saved = saved.and_then(|()| {
                std::fs::rename(&temporary, &path_buf)
                    .map_err(|e| CommandError::SystemError(format!("Replace failed: {}", e)))
            });
            if saved.is_err() {
                let _ = std::fs::remove_file(&temporary);
            }
            saved?;
        }
        Ok(())
    })()
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    #[test]
    fn shortcut_edits_preserve_icon_and_hotkey() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.lnk");
        unsafe {
            let _com = super::super::windows_com::ComApartment::sta().unwrap();
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(PCWSTR(HSTRING::from("C:\\original.exe").as_ptr()))
                .unwrap();
            link.SetIconLocation(PCWSTR(HSTRING::from("C:\\icons.dll").as_ptr()), 4)
                .unwrap();
            link.SetHotkey(0x0241).unwrap();
            let persist: IPersistFile = link.cast().unwrap();
            persist
                .Save(
                    PCWSTR(HSTRING::from(path.to_string_lossy().as_ref()).as_ptr()),
                    true,
                )
                .unwrap();
        }
        let mut info = get_shortcut_info(&path).unwrap();
        info.target = "C:\\edited.exe".into();
        info.arguments = "--name \"a b\"".into();
        info.working_dir = directory.path().to_string_lossy().into_owned();
        info.description = "updated".into();
        info.run_window = 3;
        set_shortcut_info(path.to_str().unwrap(), &info).unwrap();
        let loaded = get_shortcut_info(&path).unwrap();
        assert_eq!(loaded.target, info.target);
        assert_eq!(loaded.arguments, info.arguments);
        assert_eq!(loaded.working_dir, info.working_dir);
        assert_eq!(loaded.description, info.description);
        assert_eq!(loaded.run_window, 3);
        unsafe {
            let _com = super::super::windows_com::ComApartment::sta().unwrap();
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let persist: IPersistFile = link.cast().unwrap();
            persist
                .Load(
                    PCWSTR(HSTRING::from(path.to_string_lossy().as_ref()).as_ptr()),
                    windows::Win32::System::Com::STGM_READ,
                )
                .unwrap();
            let mut icon_buf = [0u16; 260];
            let mut icon_index = 0;
            link.GetIconLocation(&mut icon_buf, &mut icon_index)
                .unwrap();
            assert_eq!(
                String::from_utf16_lossy(&icon_buf).trim_matches('\0'),
                "C:\\icons.dll",
            );
            assert_eq!(icon_index, 4);
            assert_eq!(link.GetHotkey().unwrap(), 0x0241);
        }
        info.target.clear();
        assert!(set_shortcut_info(path.to_str().unwrap(), &info).is_err());
        assert_eq!(get_shortcut_info(&path).unwrap().target, loaded.target);
    }
}

#[cfg(test)]
#[path = "windows_shortcuts/tests/new_shortcut.rs"]
mod new_shortcut_tests;
