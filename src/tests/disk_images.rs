use crate::platform::platform;
#[test]
#[ignore = "requires Windows Storage access and mounts only a generated test ISO"]
fn windows_iso_mount_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    for extension in ["ISO", "img"] {
        let image = temp.path().join(format!("Oxyde épreuve '$().{extension}"));
        crate::commands::archive::test_iso_image(&image);
        let path = image.to_string_lossy().into_owned();
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = platform().volumes().unmount_disk_image(&self.0);
            }
        }
        let cleanup = Cleanup(path.clone());
        let roots = platform().volumes().mount_disk_image(&path).unwrap();
        assert!(!roots.is_empty(), "mounted ISO has no accessible drive");
        assert!(std::path::Path::new(&roots[0]).join("DOCS").is_dir());
        assert_eq!(
            std::fs::read(std::path::Path::new(&roots[0]).join("DOCS/README.TXT")).unwrap(),
            b"ISO content"
        );
        let images = platform().volumes().mounted_disk_images().unwrap();
        assert!(
            images.iter().any(
                |image| image.image_path.eq_ignore_ascii_case(&path) && !image.roots.is_empty()
            ),
            "image count: {}; exact path matches: {}; root counts: {:?}",
            images.len(),
            images
                .iter()
                .filter(|image| image.image_path.eq_ignore_ascii_case(&path))
                .count(),
            images
                .iter()
                .map(|image| image.roots.len())
                .collect::<Vec<_>>()
        );
        let repeated = platform().volumes().mount_disk_image(&path).unwrap();
        assert_eq!(repeated, roots);
        platform().volumes().unmount_disk_image(&path).unwrap();
        assert!(!platform()
            .volumes()
            .mounted_disk_images()
            .unwrap()
            .iter()
            .any(|image| image.image_path.eq_ignore_ascii_case(&path)));
        drop(cleanup);
    }
}
