use super::{drop_files, probe, read_by_cmd, runs_a_script, Batch};
use crate::platform::{DropOnFile, RunError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn file(folder: &Path, name: &str, content: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn shortcut(folder: &Path, name: &str, target: &Path) -> PathBuf {
    let bytes = super::super::windows_shortcuts::new_shortcut(target).unwrap();
    file(folder, name, &bytes)
}

fn taken(path: &Path) -> Option<DropOnFile> {
    probe(&path.to_string_lossy())
}

#[test]
fn programs_take_files_and_documents_do_not() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let program = dir.join("a program.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    let batch = file(dir, "a batch.bat", b"@echo off\r\n");
    let text = file(dir, "a note.txt", b"note");
    for taker in [&program, &batch] {
        assert_eq!(taken(taker), Some(DropOnFile::Shell), "{taker:?}");
    }
    assert_eq!(taken(&text), None);
    assert_eq!(
        taken(&shortcut(dir, "program.lnk", &program)),
        Some(DropOnFile::Shell)
    );
    assert_eq!(taken(&shortcut(dir, "note.lnk", &text)), None);
}

#[test]
fn a_shortcut_to_a_folder_receives_in_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let inner = dir.join("inner folder");
    std::fs::create_dir(&inner).unwrap();
    let link = shortcut(dir, "inner.lnk", &inner);
    let Some(DropOnFile::Folder(target)) = taken(&link) else {
        panic!("not a folder");
    };
    assert!(
        target.eq_ignore_ascii_case(&inner.to_string_lossy()),
        "{target}"
    );
    // Its target gone, it takes nothing.
    std::fs::remove_dir(&inner).unwrap();
    assert_eq!(taken(&link), None);
}

/// The script host opens no window, unlike a batch.
#[test]
fn dropped_files_reach_the_program_as_arguments() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let root = std::env::var("SystemRoot").unwrap();
    let host = format!(r"{root}\System32\wscript.exe");
    // The first file is the script, which records the others.
    let script = file(
        dir,
        "record.js",
        b"var out = new ActiveXObject('Scripting.FileSystemObject')\r\n\
          .CreateTextFile(WScript.ScriptFullName + '.txt');\r\n\
          for (var i = 0; i < WScript.Arguments.length; i++)\r\n\
          out.WriteLine(WScript.Arguments(i));\r\n\
          out.Close();\r\n",
    );
    let spaced = file(dir, "one two.txt", b"");
    let joined = file(dir, "a & b.txt", b"");
    let files = [script, spaced, joined].map(|path| text(&path));
    drop_files(&host, &files).unwrap();
    let expected = format!("{}\r\n{}\r\n", files[1], files[2]);
    let out = dir.join("record.js.txt");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let written = std::fs::read_to_string(&out).unwrap_or_default();
        if written == expected {
            break;
        }
        assert!(Instant::now() < deadline, "{written:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A shortcut saved as the user's own: to the shell item `target`, with `arguments`.
/// What it starts is minimized and leaves the focus where it is.
fn link(folder: &Path, name: &str, target: &str, arguments: &str) -> PathBuf {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{ILFree, IShellLinkW, SHParseDisplayName, ShellLink};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE;
    let path = folder.join(name);
    let _com = super::super::windows_com::ComApartment::sta().unwrap();
    // SAFETY: COM calls on objects made here, with strings that outlive them.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let mut item = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(target), None, &mut item, 0, None).unwrap();
        link.SetIDList(item).unwrap();
        ILFree(Some(item));
        link.SetArguments(&HSTRING::from(arguments)).unwrap();
        link.SetShowCmd(SW_SHOWMINNOACTIVE).unwrap();
        let file: IPersistFile = link.cast().unwrap();
        file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
    }
    path
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A library showing `folder`, saved by it.
fn library(dir: &Path, folder: &Path) -> PathBuf {
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <libraryDescription xmlns=\"http://schemas.microsoft.com/windows/2009/library\">\
         <searchConnectorDescriptionList><searchConnectorDescription>\
         <isDefaultSaveLocation>true</isDefaultSaveLocation>\
         <simpleLocation><url>{}</url></simpleLocation>\
         </searchConnectorDescription></searchConnectorDescriptionList></libraryDescription>",
        folder.display()
    );
    file(dir, "Trial.library-ms", content.as_bytes())
}

/// The Shell takes drops on many files that start no program: a library moves what it gets.
#[test]
fn a_handler_that_is_no_program_takes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let shelf = dir.join("shelf");
    std::fs::create_dir(&shelf).unwrap();
    let library = library(dir, &shelf);
    assert_eq!(taken(&library), None, "library");
    for extension in ["mydocs", "ZFSendToTarget", "DeskLink", "MAPIMail", "scf"] {
        let handler = file(dir, &format!("send.{extension}"), b"");
        assert_eq!(taken(&handler), None, "{extension}");
    }
    let to_library = link(dir, "library.lnk", &text(&library), "");
    assert_eq!(taken(&to_library), None, "shortcut to a library");
    let bin = link(
        dir,
        "bin.lnk",
        "::{645FF040-5081-101B-9F08-00AA002F954E}",
        "",
    );
    assert_eq!(taken(&bin), None, "shortcut to the recycle bin");

    let kept = file(dir, "kept.txt", b"kept");
    for target in [&library, &to_library] {
        assert!(
            drop_files(&text(target), &[text(&kept)]).is_err(),
            "{target:?}"
        );
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(kept.exists(), "moved");
    assert_eq!(std::fs::read_dir(&shelf).unwrap().count(), 0);
}

/// A folder whose path has no space: the Shell would quote every name in it.
fn folder_without_space() -> tempfile::TempDir {
    let shared = std::env::var_os("ProgramData").map(PathBuf::from);
    let folder = std::iter::once(std::env::temp_dir())
        .chain(shared)
        .find(|folder| !folder.to_string_lossy().contains(' '))
        .expect("a temporary folder without a space");
    tempfile::tempdir_in(folder).unwrap()
}

/// The name `x&md,injected`, unquoted, has `cmd` make a folder. So does `x &md,injected`
/// where `cmd` itself takes the outer quotes off its line.
#[test]
fn a_batch_is_given_no_name_cmd_would_run() {
    let folder = folder_without_space();
    let dir = folder.path();
    let batch = file(
        dir,
        "record.bat",
        b"@echo off\r\necho %*>\"%~dp0out.txt\"\r\n",
    );
    let to_batch = link(dir, "batch.lnk", &text(&batch), "");
    let comspec = std::env::var("ComSpec").unwrap();
    let to_cmd = link(dir, "cmd.lnk", &comspec, "/c rem");
    let quoted = format!("/c \"{}\"", text(&batch));
    let to_quoted = link(dir, "quoted.lnk", &comspec, &quoted);
    let [close, spaced] = ["x&md,injected", "x &md,injected"];
    for (target, name) in [
        (&batch, close),
        (&to_batch, close),
        (&to_cmd, close),
        (&to_quoted, close),
        (&to_quoted, spaced),
    ] {
        let dropped = drop_files(&text(target), &[text(&file(dir, name, b""))]);
        let refused: Result<(), _> = Err(RunError::UnsafeName(name.into()));
        assert_eq!(dropped, refused, "{target:?}");
    }
    std::thread::sleep(Duration::from_secs(2));
    assert!(!dir.join("injected").exists(), "a name ran as a command");
    assert!(!dir.join("out.txt").exists(), "the batch ran");
}

#[test]
fn powershell_takes_dropped_paths_as_arguments_of_a_script_alone() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let root = std::env::var("SystemRoot").unwrap();
    let shell = format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe");
    for (name, arguments) in [("bare", ""), ("command", "-NoProfile -Command Write-Host")] {
        let refused = link(dir, &format!("{name}.lnk"), &shell, arguments);
        assert_eq!(taken(&refused), None, "{arguments}");
    }
    let script = link(dir, "script.lnk", &shell, "-NoProfile -File run.ps1");
    assert_eq!(taken(&script), Some(DropOnFile::Shell));
}

#[test]
fn a_drop_reaches_a_batch_through_its_shortcut() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let batch = file(
        dir,
        "record.bat",
        b"@echo off\r\necho %*>\"%~dp0out.txt\"\r\n",
    );
    let shortcut = link(dir, "batch.lnk", &text(&batch), "first");
    let files = ["one two.txt", "a & b.txt"].map(|name| text(&file(dir, name, b"")));
    drop_files(&text(&shortcut), &files).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let written = std::fs::read_to_string(dir.join("out.txt")).unwrap_or_default();
        let both = ["one two.txt\"", "a & b.txt\""];
        if written.starts_with("first ") && both.iter().all(|name| written.contains(name)) {
            break;
        }
        assert!(Instant::now() < deadline, "{written:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn cmd_is_given_no_name_it_would_read_otherwise() {
    let read = |files: &[&str], batch: &str| {
        let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
        let batch = Batch {
            line: batch.into(),
            unquotes: batch.contains("cmd.exe"),
        };
        read_by_cmd(&files, &batch)
    };
    let batch = r"C:\tools\run.bat ";
    let named = |name: &str| Some(name.to_owned());
    assert_eq!(read(&[r"C:\a\b&c.txt"], batch), named("b&c.txt"));
    assert_eq!(
        read(&[r"C:\fine.txt", r"C:\x^y\z.txt"], batch),
        named("x^y")
    );
    assert_eq!(read(&[r"C:\%TEMP%.txt"], batch), named("%TEMP%.txt"));
    assert_eq!(
        read(&[r"C:\a b\100%.txt", r"C:\5%.txt"], batch),
        named("100%.txt")
    );
    assert_eq!(
        read(&[r"C:\100%.txt"], r"C:\50%\run.bat "),
        named("100%.txt")
    );
    // Quoted, or alone: a name like another.
    for safe in [r"C:\a & b.txt", r"C:\my files\x^y.txt", r"C:\100%.txt"] {
        assert_eq!(read(&[safe], batch), None, "{safe}");
    }
    assert_eq!(read(&[r"C:\a(1),b;c=d!.txt"], r"C:\%a%\run.bat "), None);
    // `cmd` itself takes the outer quotes off: a name with a space is no longer quoted.
    let shell = r#"C:\Windows\System32\cmd.exe /c "C:\run.bat""#;
    assert_eq!(read(&[r"C:\a &b.txt"], shell), named("a &b.txt"));
    assert_eq!(read(&[r"C:\x ^y\z.txt"], shell), named("x ^y"));
    assert_eq!(read(&[r"C:\my files\z.txt"], shell), None);
}

#[test]
fn a_script_is_named_before_any_command() {
    for script in [
        "-File run.ps1",
        "-NoProfile -ExecutionPolicy Bypass -File \"C:\\my scripts\\run.ps1\"",
        "/nologo -w hidden -f run.ps1",
        "\u{2013}File run.ps1",
    ] {
        assert!(runs_a_script(script), "{script}");
    }
    for command in [
        "",
        "-NoExit",
        "-Command Get-Item",
        "-c Get-Item -File",
        "-EncodedCommand AAAA -File x",
        "-e AAAA",
        "Get-Item -File",
        "-ExecutionPolicy -File",
    ] {
        assert!(!runs_a_script(command), "{command}");
    }
}

#[test]
fn a_shortcut_to_an_application_names_no_file() {
    let folder = tempfile::tempdir().unwrap();
    let settings = "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy\
                    !microsoft.windows.immersivecontrolpanel";
    let application = link(folder.path(), "settings.lnk", settings, "");
    assert!(
        super::super::windows_shortcuts::link(&application)
            .unwrap()
            .application
    );
    let bin = link(
        folder.path(),
        "bin.lnk",
        "::{645FF040-5081-101B-9F08-00AA002F954E}",
        "",
    );
    let found = super::super::windows_shortcuts::link(&bin).unwrap();
    assert!(!found.application && found.target.is_none());
}
