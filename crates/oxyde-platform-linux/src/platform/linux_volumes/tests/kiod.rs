use super::*;

#[test]
fn a_worker_names_the_program_it_serves() {
    let worker = |plugin: &str, socket: &str| {
        user(format!("/usr/libexec/kf6/kioworker\0{plugin}\0mtp\0\0{socket}\0").as_bytes())
    };
    let mtp = "/usr/lib64/qt6/plugins/kf6/kio/mtp.so";
    let socket = "local:/run/user/1000/dolphinFWlIDO.2.kioworker.socket";
    assert_eq!(worker(mtp, socket).as_deref(), Some("Dolphin"));
    assert_eq!(worker(mtp, "local:/run/x").as_deref(), Some("KDE"));
    assert_eq!(
        worker("/usr/lib64/qt6/plugins/kf6/kio/smb.so", socket),
        None
    );
    assert_eq!(user(b"nano\0mtp.so\0"), None);
}

#[test]
fn the_daemon_is_told_from_other_programs() {
    let among =
        |names: &[&str]| among(&names.iter().map(ToString::to_string).collect::<Vec<_>>()).cloned();
    assert_eq!(among(&["adb", "kiod6"]).as_deref(), Some("kiod6"));
    assert_eq!(among(&["kiod5"]).as_deref(), Some("kiod5"));
    assert_eq!(among(&["kiodine", "adb"]), None);
}
