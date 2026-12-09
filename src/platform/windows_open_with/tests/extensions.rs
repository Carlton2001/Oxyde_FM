use super::*;

fn paths(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|name| format!(r"C:\Data\{name}"))
        .collect()
}

#[test]
fn files_share_an_extension_whatever_its_case() {
    assert_eq!(
        shared_extension(&paths(&["a.TXT", "b.txt"])).as_deref(),
        Some(".txt")
    );
}

#[test]
fn files_without_extension_share_the_empty_one() {
    assert_eq!(
        shared_extension(&paths(&["README", "LICENSE"])).as_deref(),
        Some("")
    );
}

#[test]
fn files_of_several_extensions_share_none() {
    assert_eq!(shared_extension(&paths(&["a.txt", "b.png"])), None);
    assert_eq!(shared_extension(&paths(&["a.txt", "README"])), None);
}

#[test]
fn default_matches_program_identity_or_name_regardless_of_case() {
    let default = DefaultApplication {
        program: Some(r"C:\Windows\System32\notepad.exe".into()),
        app: Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into()),
        name: Some("Bloc-notes".into()),
    };
    assert!(default.is(r"c:\windows\system32\NOTEPAD.EXE", "Notepad"));
    assert!(default.is("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad"));
    // A packaged handler gives its display name for a name.
    assert!(default.is("Bloc-notes", "Bloc-notes"));
    assert!(!default.is(r"C:\Tools\other.exe", "Other"));
    assert!(!DefaultApplication::default().is("anything", "anything"));
}

#[test]
#[ignore = "prints what this machine's Windows lists"]
fn probe_handlers() {
    for extension in [".txt", ".png", ".pdf", ".mp4", ".rs"] {
        let paths = vec![format!(r"C:\probe\file{extension}")];
        println!("{extension}:");
        for choice in on_own_thread(move || choices(&paths)).unwrap() {
            println!(
                "  {} | {} | default {} | icon {}",
                choice.id,
                choice.name,
                choice.is_default,
                choice.icon.is_some()
            );
        }
    }
}

#[test]
fn packaged_logos_drawn_for_a_size_come_from_the_main_package_first() {
    let location = "@{Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe?ms-resource://Microsoft.Paint/Files/Assets/PaintAppList.png}";
    let resolved = Path::new(
        r"C:\Apps\Microsoft.Paint_11.2609.441.0_neutral_split.scale-100_8wekyb3d8bbwe\Assets\PaintAppList.scale-100.png",
    );
    let logos = target_size_logos(location, resolved);
    assert_eq!(
        logos[0],
        Path::new(
            r"C:\Apps\Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe\Assets\PaintAppList.targetsize-32_altform-unplated.png"
        )
    );
    assert_eq!(
        logos[1],
        Path::new(
            r"C:\Apps\Microsoft.Paint_11.2609.441.0_x64__8wekyb3d8bbwe\Assets\PaintAppList.targetsize-32.png"
        )
    );
    // Then the resource package Windows resolved the scaled logo in.
    assert!(logos.contains(&PathBuf::from(
        r"C:\Apps\Microsoft.Paint_11.2609.441.0_neutral_split.scale-100_8wekyb3d8bbwe\Assets\PaintAppList.targetsize-48.png"
    )));
}

#[test]
fn logos_in_the_main_package_are_listed_once_per_name() {
    let location = "@{Photos_1_x64__id?ms-resource://Photos/Files/Assets/Retail/PhotosAppList.png}";
    let resolved = Path::new(r"C:\Apps\Photos_1_x64__id\Assets\Retail\PhotosAppList.scale-100.png");
    let logos = target_size_logos(location, resolved);
    assert_eq!(logos.len(), TARGET_SIZES.len() * 2);
    assert_eq!(
        logos[0],
        Path::new(
            r"C:\Apps\Photos_1_x64__id\Assets\Retail\PhotosAppList.targetsize-32_altform-unplated.png"
        )
    );
}

#[test]
fn icon_files_of_programs_have_no_logo_variants() {
    assert!(target_size_logos(r"C:\Program Files\App\app.exe", Path::new("x")).is_empty());
}
