use super::*;

#[test]
fn nobody_else_looks_into_it_and_it_goes_with_all_it_holds() {
    let folder = PrivateFolder::new("oxyde-extract-").unwrap();
    let path = folder.path().to_path_buf();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o700);
    }
    std::fs::create_dir(path.join("below")).unwrap();
    std::fs::write(path.join("below/file"), "decoded").unwrap();
    drop(folder);
    assert!(!path.exists());
}
