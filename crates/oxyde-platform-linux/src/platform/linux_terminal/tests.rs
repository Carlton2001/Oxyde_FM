use super::*;

fn names(desktop: &str) -> Vec<&'static str> {
    terminals(desktop)
        .into_iter()
        .map(|terminal| terminal.program)
        .collect()
}

#[test]
fn the_standard_comes_first_then_the_terminal_of_the_desktop() {
    assert_eq!(names("GNOME")[..2], ["xdg-terminal-exec", "ptyxis"]);
    assert_eq!(names("KDE")[..2], ["xdg-terminal-exec", "konsole"]);
    assert_eq!(names("XFCE")[..2], ["xdg-terminal-exec", "xfce4-terminal"]);
}

#[test]
fn each_terminal_is_tried_once() {
    let mut list = names("KDE");
    let count = list.len();
    list.sort();
    list.dedup();
    assert_eq!(list.len(), count);
}

#[test]
fn a_missing_folder_is_not_mistaken_for_a_missing_terminal() {
    let error = open(Path::new("/nonexistent/oxyde-terminal")).unwrap_err();
    assert!(error.contains("oxyde-terminal"), "{error}");
}

#[test]
fn a_command_given_as_one_line_keeps_each_argument_whole() {
    let line = line(&["/opt/a b/run".into(), "it's".into(), String::new().into()]);
    assert_eq!(line.to_str().unwrap(), r#"'/opt/a b/run' 'it'\''s' ''"#);
}

#[test]
fn a_terminal_running_a_program_has_a_session_of_its_own() {
    // A shell stands for the terminal.
    let shell = terminal("sh", &[], &["-c"]);
    let environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let script = "read -r pid name state parent group session rest < /proc/$$/stat; \
                  [ \"$pid\" = \"$session\" ]";
    let status = with_command(shell, Path::new("/"), &[script.into()], &environment)
        .status()
        .unwrap();
    assert!(status.success(), "the terminal stays in Oxyde's session");
}
