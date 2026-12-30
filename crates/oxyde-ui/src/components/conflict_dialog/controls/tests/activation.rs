use super::is_activation_key;

#[test]
fn enter_and_space_activate_the_focused_choice() {
    assert!(is_activation_key("enter"));
    assert!(is_activation_key("space"));
    assert!(!is_activation_key("escape"));
}
