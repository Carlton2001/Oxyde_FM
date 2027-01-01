use super::write_beside;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn an_exported_recipe_has_the_permissions_of_an_ordinary_file() {
    let folder = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let ordinary = folder.path().join("ordinary");
    std::fs::write(&ordinary, b"").unwrap();
    let recipe = folder.path().join("recipe.json");
    write_beside(&recipe, b"first").unwrap();
    assert_eq!(mode(&recipe), mode(&ordinary));

    // One replaced keeps its own, wider than the umask or narrower.
    for kept in [0o664, 0o640] {
        std::fs::set_permissions(&recipe, std::fs::Permissions::from_mode(kept)).unwrap();
        write_beside(&recipe, b"second").unwrap();
        assert_eq!(mode(&recipe), kept);
    }
    assert_eq!(std::fs::read(&recipe).unwrap(), b"second");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
}
