use super::dark;
use zbus::zvariant::Value;

#[test]
fn only_the_dark_preference_is_dark_however_deep_the_variant() {
    let wrapped = |scheme: u32| Value::Value(Box::new(Value::U32(scheme)));
    assert_eq!(dark(&wrapped(1)), Some(true));
    assert_eq!(dark(&wrapped(0)), Some(false));
    assert_eq!(dark(&Value::U32(2)), Some(false));
    assert_eq!(dark(&Value::from("dark")), None);
}
