use super::within;

#[test]
fn paths_belong_to_their_volume_only() {
    let device = r"\Device\HarddiskVolume12";
    assert!(within(r"\Device\HarddiskVolume12", device));
    assert!(within(r"\Device\HarddiskVolume12\Photos\a.jpg", device));
    assert!(within(r"\device\harddiskvolume12\a", device));
    assert!(!within(r"\Device\HarddiskVolume120\a", device));
    assert!(!within(r"\Device\HarddiskVolume1", device));
}
