use super::*;

#[test]
fn windows_naming_rules_apply_only_on_windows() {
    // Linux kernel sources, logs named by the hour, trailing dots.
    for name in [
        "drivers/gpu/drm/nouveau/nvkm/subdev/i2c/aux.c",
        "logs/12:30.log",
        "what?/now*.txt",
        "notes.",
    ] {
        let relative = relative_archive_path(name);
        assert_eq!(relative.is_err(), cfg!(windows), "{name:?}");
        if let Ok(relative) = relative {
            assert_eq!(relative, Path::new(name));
        }
    }
}

#[test]
fn names_an_archive_would_refuse_when_read_back_are_told_before_it_is_written() {
    for name in ["notes.", "aux.c", "trailing "] {
        let refused = refused_name(&Path::new("folder").join(name));
        assert_eq!(refused.is_some(), cfg!(windows), "{name:?}");
    }
    assert_eq!(refused_name(Path::new("a\\b")).is_some(), cfg!(unix));
    assert!(refused_name(Path::new("folder/line\nbreak")).is_some());
    for name in [".hidden", "école.tar.gz", "..two", "a b"] {
        assert!(refused_name(&Path::new("folder").join(name)).is_none());
    }
}
