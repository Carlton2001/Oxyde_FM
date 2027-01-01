//! « Open With » from the applications Windows lists for a file extension, as
//! Explorer's submenu shows them; any other application through Windows's own chooser.
use super::windows_com::ComApartment;
use crate::models::{ApplicationChoice, ApplicationFit, ApplicationIcon, MenuIcon};
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Shell::{
    AssocQueryStringW, BHID_DataObject, IAssocHandler, SHAssocEnumHandlers, SHDefExtractIconW,
    SHLoadIndirectString, ASSOCF_NONE, ASSOCSTR, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE,
    ASSOCSTR_FRIENDLYAPPNAME, ASSOC_FILTER_RECOMMENDED,
};
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// Runs `work` on a thread of its own, whose single-threaded apartment the Shell's
/// handlers need: a pooled worker may hold another apartment model already.
pub(super) fn on_own_thread<T: Send>(
    work: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("oxyde-open-with".into())
            .spawn_scoped(scope, work)
            .map_err(|error| error.to_string())?
            .join()
            .unwrap_or_else(|_| Err("Open With thread failed".into()))
    })
}

/// Icon side in pixels: the menu shows them at 16 logical pixels, up to twice that.
const ICON_SIDE: u32 = 32;

/// The extension every one of `paths` shares, with its dot (empty without one); None
/// when they differ, as Explorer offers no common « Open With » then.
pub(super) fn shared_extension<'a>(paths: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut shared: Option<String> = None;
    for path in paths {
        let extension = std::path::Path::new(path)
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        match &shared {
            None => shared = Some(extension),
            Some(kept) if *kept == extension => {}
            Some(_) => return None,
        }
    }
    shared
}

/// The recommended handlers of `extension`, in Windows's order.
fn handlers(extension: &str) -> Result<Vec<IAssocHandler>, String> {
    let extension = HSTRING::from(extension);
    let found = unsafe { SHAssocEnumHandlers(&extension, ASSOC_FILTER_RECOMMENDED) }
        .map_err(|error| format!("SHAssocEnumHandlers failed: {error}"))?;
    let mut handlers = Vec::new();
    loop {
        let mut batch: [Option<IAssocHandler>; 1] = [None];
        let mut fetched = 0;
        let result = unsafe { found.Next(&mut batch, Some(&mut fetched)) };
        if result.is_err() || fetched == 0 {
            break;
        }
        handlers.extend(batch[0].take());
    }
    Ok(handlers)
}

/// A string a handler gave, its allocation now owned here.
fn take_text(text: windows::core::Result<PWSTR>) -> Option<String> {
    let text = text.ok()?;
    // SAFETY: the handler's methods return a string the caller frees.
    unsafe { super::windows_com::take_string(text) }.ok()
}

/// What Windows answers about the default application of `extension`.
pub(super) fn association(extension: &str, kind: ASSOCSTR) -> Option<String> {
    let extension = HSTRING::from(extension);
    let mut value = vec![0u16; 1024];
    let mut length = value.len() as u32;
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            kind,
            &extension,
            PCWSTR::null(),
            Some(PWSTR(value.as_mut_ptr())),
            &mut length,
        )
        .ok()
        .ok()?;
    }
    let end = value.iter().position(|unit| *unit == 0).unwrap_or(0);
    let text = String::from_utf16_lossy(&value[..end]);
    (!text.is_empty()).then_some(text)
}

/// What names the application opening an extension by default.
#[derive(Default)]
struct DefaultApplication {
    /// Its program, for most applications.
    program: Option<String>,
    /// Its application identity, for packaged ones.
    app: Option<String>,
    /// Its display name, for packaged ones whose handler gives no program.
    name: Option<String>,
}

impl DefaultApplication {
    fn of(extension: &str) -> Self {
        Self {
            program: association(extension, ASSOCSTR_EXECUTABLE),
            app: association(extension, ASSOCSTR_APPID),
            name: association(extension, ASSOCSTR_FRIENDLYAPPNAME),
        }
    }

    /// Whether the handler `id`, shown as `name`, is this application.
    fn is(&self, id: &str, name: &str) -> bool {
        let same = |known: &Option<String>, value: &str| {
            known
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(value))
        };
        same(&self.program, id) || same(&self.app, id) || same(&self.name, name)
    }
}

/// Sizes of a packaged logo drawn for a given size, by preference: the smallest at
/// least as large as the icon, then larger ones.
const TARGET_SIZES: [u32; 10] = [32, 36, 40, 48, 60, 64, 72, 80, 96, 256];

/// The logo files drawn for a target size, which a packaged application ships beside
/// the scaled one Windows resolves (`resolved`), unplated first: Explorer's menus show
/// these. Its main package holds them when `resolved` lies in a resource package.
fn target_size_logos(location: &str, resolved: &Path) -> Vec<PathBuf> {
    let Some((full_name, resource)) = location
        .strip_prefix("@{")
        .and_then(|rest| rest.strip_suffix('}'))
        .and_then(|inner| inner.split_once('?'))
    else {
        return Vec::new();
    };
    let Some((_, relative)) = resource.split_once("/Files/") else {
        return Vec::new();
    };
    let relative = Path::new(relative);
    let (Some(folder), Some(stem)) = (relative.parent(), relative.file_stem()) else {
        return Vec::new();
    };
    let depth = relative.components().count();
    let Some(package) = resolved.ancestors().nth(depth) else {
        return Vec::new();
    };
    let mut packages = vec![package.to_path_buf()];
    if let Some(main) = package.parent().map(|root| root.join(full_name)) {
        if main != package {
            packages.insert(0, main);
        }
    }
    let stem = stem.to_string_lossy();
    let mut logos = Vec::new();
    for package in &packages {
        for size in TARGET_SIZES {
            for form in ["_altform-unplated", ""] {
                logos.push(
                    package
                        .join(folder)
                        .join(format!("{stem}.targetsize-{size}{form}.png")),
                );
            }
        }
    }
    logos
}

/// Beyond any logo a package ships: 1240 pixels a side and 256 KiB for the largest.
const MAX_LOGO_SIDE: u32 = 2048;
const MAX_LOGO_BYTES: u64 = 1024 * 1024;
const MAX_LOGO_ALLOC: u64 = 32 * 1024 * 1024;

/// Decodes a logo within the limits above: the file is the application's, not Oxyde's.
fn open_logo(path: &Path) -> Option<image::DynamicImage> {
    let format = image::ImageFormat::from_path(path).ok()?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_LOGO_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LOGO_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_LOGO_SIDE);
    limits.max_image_height = Some(MAX_LOGO_SIDE);
    limits.max_alloc = Some(MAX_LOGO_ALLOC);
    reader.limits(limits);
    reader.decode().ok()
}

/// A packaged application names its logo as an indirect resource, resolved to a file.
fn indirect_icon(location: &str) -> Option<image::RgbaImage> {
    let source = HSTRING::from(location);
    let mut value = vec![0u16; 1024];
    unsafe { SHLoadIndirectString(&source, &mut value, None) }.ok()?;
    let end = value.iter().position(|unit| *unit == 0).unwrap_or(0);
    let resolved = PathBuf::from(String::from_utf16_lossy(&value[..end]));
    let image = target_size_logos(location, &resolved)
        .into_iter()
        .find(|logo| logo.is_file())
        .and_then(|logo| open_logo(&logo))
        .or_else(|| open_logo(&resolved))?
        .into_rgba8();
    Some(image::imageops::resize(
        &image,
        ICON_SIDE,
        ICON_SIDE,
        image::imageops::FilterType::Lanczos3,
    ))
}

fn file_icon(location: &str, index: i32) -> Option<image::RgbaImage> {
    let source = HSTRING::from(location);
    let mut large = HICON::default();
    let side = ICON_SIDE as i32;
    unsafe { SHDefExtractIconW(&source, index, 0, Some(&mut large), None, side as u32) }
        .ok()
        .ok()?;
    if large.is_invalid() {
        return None;
    }
    let mut image = super::windows_icon_bitmap::into_image(large, side).ok()?;
    super::windows_icon_bitmap::unpremultiply(&mut image);
    Some(image)
}

/// The handler's icon, in the BGRA order the interface draws.
fn icon(handler: &IAssocHandler) -> Option<MenuIcon> {
    let mut location = PWSTR::null();
    let mut index = 0;
    unsafe { handler.GetIconLocation(&mut location, &mut index) }.ok()?;
    // SAFETY: GetIconLocation returns a string the caller frees.
    let location = unsafe { super::windows_com::take_string(location) }.ok()?;
    let mut pixels = if location.starts_with('@') {
        indirect_icon(&location)?
    } else {
        file_icon(&location, index)?
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    MenuIcon::new(pixels.width(), pixels.height(), pixels.into_raw())
}

/// The recommended applications for `paths`, the default first; an error for files of
/// several extensions.
pub(super) fn choices(paths: &[String]) -> Result<Vec<ApplicationChoice>, String> {
    let extension =
        shared_extension(paths.iter().map(String::as_str)).ok_or("Files of several types")?;
    let _com = ComApartment::sta().map_err(|error| error.to_string())?;
    let default = DefaultApplication::of(&extension);
    let mut found: Vec<ApplicationChoice> = Vec::new();
    for handler in handlers(&extension)? {
        let Some(id) = take_text(unsafe { handler.GetName() }) else {
            continue;
        };
        // One program may be listed for several of the extension's types.
        if found
            .iter()
            .any(|choice| choice.id.eq_ignore_ascii_case(&id))
        {
            continue;
        }
        let name = take_text(unsafe { handler.GetUIName() }).unwrap_or_else(|| id.clone());
        found.push(ApplicationChoice {
            is_default: !found.iter().any(|choice| choice.is_default) && default.is(&id, &name),
            icon: icon(&handler).map(ApplicationIcon::Pixels),
            id,
            name,
            fit: ApplicationFit::Recommended,
        });
    }
    if let Some(index) = found.iter().position(|choice| choice.is_default) {
        let default = found.remove(index);
        found.insert(0, default);
    }
    Ok(found)
}

/// Opens `paths` with the handler named `id` among their extension's.
pub(super) fn launch(id: &str, paths: &[String]) -> Result<(), String> {
    let extension =
        shared_extension(paths.iter().map(String::as_str)).ok_or("Files of several types")?;
    let _com = ComApartment::sta().map_err(|error| error.to_string())?;
    let handler = handlers(&extension)?
        .into_iter()
        .find(|handler| take_text(unsafe { handler.GetName() }).as_deref() == Some(id))
        .ok_or("The application is no longer offered for these files")?;
    let selection = super::windows_shell_selection::shell_selection(paths)
        .map_err(|error| error.to_string())?;
    let data: IDataObject = unsafe { selection.BindToHandler(None, &BHID_DataObject) }
        .map_err(|error| error.to_string())?;
    unsafe { handler.Invoke(&data) }.map_err(|error| error.to_string())
}

/// Windows's application chooser for `paths`, over `owner`: Explorer's « Choose
/// another app », which may also make the choice the default.
pub(super) fn choose(paths: &[String], owner: HWND) -> Result<(), String> {
    use windows::Win32::UI::Shell::{CMF_NORMAL, CMINVOKECOMMANDINFO};
    let _com = ComApartment::sta().map_err(|error| error.to_string())?;
    let menu = super::windows_shell::context_menu_for(paths, false, owner)
        .map_err(|error| error.to_string())?;
    // The Shell's menu answers a verb only once filled.
    let _popup =
        super::windows_shell::query_menu(&menu, CMF_NORMAL).map_err(|error| error.to_string())?;
    let info = CMINVOKECOMMANDINFO {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
        hwnd: owner,
        lpVerb: windows::core::PCSTR(c"openas".as_ptr().cast()),
        nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { menu.InvokeCommand(&info) }.map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "windows_open_with/tests/extensions.rs"]
mod extensions_tests;

#[cfg(test)]
#[path = "windows_open_with/tests/logos.rs"]
mod logos_tests;
