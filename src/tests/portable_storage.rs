use oxyde_platform_api::app_paths::*;
use std::path::PathBuf;
#[test]
fn portable_process_routes_configuration_caches_and_environment_locally() {
    const CHILD: &str = "OXYDE_PORTABLE_STORAGE_TEST";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let system_temp = real_path(&std::env::temp_dir());
        initialize().unwrap();
        assert_eq!(system_temporary_dir().unwrap(), system_temp);
        assert_eq!(config_dir().unwrap(), root.join("data"));
        assert_eq!(cache_dir().unwrap(), root.join("data/cache"));
        assert_eq!(temporary_dir().unwrap(), root.join("data/temp"));
        assert_eq!(std::env::temp_dir(), root.join("data/temp"));
        let config = oxyde_config::models::ConfigManager::config_path().unwrap();
        assert_eq!(config, root.join("data/config.json"));
        std::fs::write(&config, b"portable session").unwrap();
        let cache = cache_dir().unwrap();
        for name in ["icons", "thumbnails"] {
            std::fs::create_dir_all(cache.join(name)).unwrap();
            std::fs::write(cache.join(name).join("fixture"), b"cached").unwrap();
        }
        oxyde_fs::commands::system::clear_app_cache().unwrap();
        assert!(!cache.join("icons").exists());
        assert!(!cache.join("thumbnails").exists());
        assert_eq!(std::fs::read(config).unwrap(), b"portable session");
        let temp = tempfile::tempdir().unwrap();
        assert!(temp.path().starts_with(root.join("data/temp")));
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let unrelated = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    let executable = root.path().join(if cfg!(windows) {
        "storage-test.exe"
    } else {
        "storage-test"
    });
    std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    let run = || {
        std::process::Command::new(&executable)
        .args(["--exact", "portable_storage_tests::portable_process_routes_configuration_caches_and_environment_locally", "--nocapture"])
        .env(CHILD, real_path(root.path())).current_dir(unrelated.path()).output()
    };
    // Linux: a process forked by another test while the copy was open for writing holds
    // that descriptor until it executes, and the copy is busy until then.
    let mut output = run();
    for _ in 0..100 {
        if !matches!(&output, Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        output = run();
    }
    let output = output.unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    assert_eq!(
        std::fs::read(root.path().join("data/config.json")).unwrap(),
        b"portable session"
    );
    assert_eq!(std::fs::read_dir(unrelated.path()).unwrap().count(), 0);
}
