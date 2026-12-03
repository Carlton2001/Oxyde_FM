use super::{is_network_location, NEIGHBORHOOD};

#[test]
fn the_network_and_its_servers_are_browsed_not_chosen() {
    assert!(is_network_location(NEIGHBORHOOD));
    if cfg!(target_os = "windows") {
        assert!(is_network_location(r"\\server"));
        // A share is a folder of its own.
        assert!(!is_network_location(r"\\server\share"));
        assert!(!is_network_location(r"C:\Users"));
    } else {
        assert!(is_network_location("smb://server/"));
        assert!(is_network_location("smb://server/share"));
        assert!(is_network_location("network:///"));
        assert!(!is_network_location(
            "/run/user/1000/gvfs/smb-share:server=server,share=share"
        ));
        assert!(!is_network_location("/home"));
    }
}
