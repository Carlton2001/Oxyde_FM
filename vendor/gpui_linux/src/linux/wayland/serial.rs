use collections::HashMap;
use std::time::{Duration, Instant};
use wayland_client::{Proxy, protocol::wl_surface};

/// Oxyde: how long a compositor has to give the keyboard of a closed window to another.
const KEYBOARD_RETURN: Duration = Duration::from_secs(1);

#[derive(Debug, Hash, PartialEq, Eq)]
pub(crate) enum SerialKind {
    DataDevice,
    InputMethod,
    MouseEnter,
    MousePress,
    KeyPress,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Serial(u32);

impl Serial {
    pub(super) fn as_raw(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SelectionSerial(Serial);

impl SelectionSerial {
    pub(super) fn as_raw(self) -> u32 {
        self.0.as_raw()
    }
}

/// The user interaction an `xdg_activation_v1` token request must reference.
#[derive(Clone, Debug)]
pub(crate) struct ActivationContext {
    pub(crate) serial: Serial,
    pub(crate) requesting_surface: wl_surface::WlSurface,
}

#[derive(Debug)]
struct Press {
    serial: Serial,
    focused_surface: Option<wl_surface::WlSurface>,
}

#[derive(Debug)]
/// Helper for tracking of different serial kinds.
pub(crate) struct SerialTracker {
    serials: HashMap<SerialKind, Serial>,
    latest_press: Option<Press>,
    /// Oxyde: the keyboard's entry into the surface holding it.
    keyboard_enter: Option<Press>,
    /// Oxyde: when the surface holding the keyboard was destroyed, until its next Enter or Leave.
    keyboard_closed: Option<Instant>,
    /// Oxyde: the keys held, by keycode, with the serial of their press, oldest first.
    held_keys: Vec<(u32, Serial)>,
}

impl SerialTracker {
    pub fn new() -> Self {
        Self {
            serials: HashMap::default(),
            latest_press: None,
            keyboard_enter: None,
            keyboard_closed: None,
            held_keys: Vec::new(),
        }
    }

    /// Oxyde: `key` went down with `serial`, or up with `None`.
    pub fn set_key(&mut self, key: u32, serial: Option<u32>) {
        self.held_keys.retain(|(held, _)| *held != key);
        if let Some(serial) = serial {
            self.held_keys.push((key, Serial(serial)));
        }
    }

    /// Oxyde: the keys an Enter says are down; the others went up elsewhere.
    pub fn keep_keys(&mut self, down: &[u32]) {
        self.held_keys.retain(|(key, _)| down.contains(key));
    }

    /// Oxyde: the key serial a popup's grab names. Mutter checks it at the popup's first
    /// commit, against the presses of the keys still down and the latest release: the
    /// press of the key held longest, Shift in Shift+F10, outlasts the release of F10 and
    /// of Shift itself, where the latest press would no longer count.
    pub fn popup_key_serial(&self) -> Serial {
        self.held_keys
            .first()
            .map(|(_, serial)| *serial)
            .unwrap_or_else(|| self.get(SerialKind::KeyPress))
    }

    pub fn update(&mut self, kind: SerialKind, value: u32) {
        self.update_with_focused_surface(kind, value, None);
    }

    /// Like [`Self::update`], but for key and pointer presses also records the surface
    /// that had focus, which activation token requests must name alongside the serial.
    pub fn update_with_focused_surface(
        &mut self,
        kind: SerialKind,
        value: u32,
        focused_surface: Option<wl_surface::WlSurface>,
    ) {
        let serial = Serial(value);

        if matches!(&kind, SerialKind::KeyPress | SerialKind::MousePress) {
            self.latest_press = Some(Press {
                serial,
                focused_surface,
            });
        }

        self.serials.insert(kind, serial);
    }

    /// Returns the latest tracked serial of the provided [`SerialKind`].
    ///
    /// Returns a serial with a raw value of 0 if the kind has not been tracked.
    pub fn get(&self, kind: SerialKind) -> Serial {
        self.serials.get(&kind).copied().unwrap_or(Serial(0))
    }

    pub fn selection_serial(&self) -> Option<SelectionSerial> {
        self.latest_press
            .as_ref()
            .map(|press| SelectionSerial(press.serial))
    }

    /// Oxyde: the keyboard entered `surface`, or left it with `None`.
    pub fn set_keyboard_enter(&mut self, enter: Option<(u32, wl_surface::WlSurface)>) {
        self.keyboard_closed = None;
        self.keyboard_enter = enter.map(|(serial, surface)| Press {
            serial: Serial(serial),
            focused_surface: Some(surface),
        });
    }

    /// Oxyde: the surface holding the keyboard is destroyed.
    pub fn close_keyboard_surface(&mut self, now: Instant) {
        self.keyboard_enter = None;
        self.keyboard_closed = Some(now);
    }

    /// Oxyde: the surface holding the keyboard was just destroyed, and the compositor has yet
    /// to give it to another. Some never tell a destroyed surface that it lost the keyboard,
    /// and no other may get it: past a moment, nothing is waited for.
    pub fn keyboard_surface_closed(&self, now: Instant) -> bool {
        self.keyboard_closed
            .is_some_and(|closed| now.saturating_duration_since(closed) < KEYBOARD_RETURN)
    }

    /// Oxyde: the keyboard's entry into the surface still holding it, an interaction
    /// Mutter grants a token for when it names that surface and serial.
    pub fn keyboard_activation_context(&self) -> Option<ActivationContext> {
        let enter = self.keyboard_enter.as_ref()?;
        let surface = enter
            .focused_surface
            .as_ref()
            .filter(|surface| surface.is_alive())?;
        Some(ActivationContext {
            serial: enter.serial,
            requesting_surface: surface.clone(),
        })
    }

    /// Returns the latest press if a still-alive surface had focus when it arrived.
    pub fn activation_context(&self) -> Option<ActivationContext> {
        let press = self.latest_press.as_ref()?;
        let surface = press
            .focused_surface
            .as_ref()
            .filter(|surface| surface.is_alive())?;
        Some(ActivationContext {
            serial: press.serial,
            requesting_surface: surface.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_selection_serial(serial_tracker: &SerialTracker) -> Option<u32> {
        serial_tracker
            .selection_serial()
            .map(SelectionSerial::as_raw)
    }

    #[test]
    fn test_selection_serial_ignores_unrelated_serial_kinds() {
        let mut serial_tracker = SerialTracker::new();
        serial_tracker.update(SerialKind::MousePress, 3783);
        serial_tracker.update(SerialKind::InputMethod, 5011);
        serial_tracker.update(SerialKind::KeyPress, 3787);
        serial_tracker.update(SerialKind::MouseEnter, 6000);
        serial_tracker.update(SerialKind::DataDevice, 7000);

        assert_eq!(raw_selection_serial(&serial_tracker), Some(3787));
    }

    #[test]
    fn test_selection_serial_uses_mouse_press_without_key_press() {
        let mut serial_tracker = SerialTracker::new();
        serial_tracker.update(SerialKind::MousePress, 3783);

        assert_eq!(raw_selection_serial(&serial_tracker), Some(3783));
    }

    #[test]
    fn test_selection_serial_uses_event_arrival_order_across_rollover() {
        let mut serial_tracker = SerialTracker::new();
        serial_tracker.update(SerialKind::KeyPress, 0xffff_fff0);
        serial_tracker.update(SerialKind::MousePress, 0x0000_0010);

        assert_eq!(raw_selection_serial(&serial_tracker), Some(0x0000_0010));
    }

    #[test]
    fn test_selection_serial_is_unavailable_without_eligible_input() {
        let mut serial_tracker = SerialTracker::new();

        assert_eq!(raw_selection_serial(&serial_tracker), None);

        serial_tracker.update(SerialKind::InputMethod, 5011);
        serial_tracker.update(SerialKind::MouseEnter, 6000);
        serial_tracker.update(SerialKind::DataDevice, 7000);

        assert_eq!(raw_selection_serial(&serial_tracker), None);
    }

    #[test]
    fn popup_grab_names_the_key_held_longest() {
        let mut serial_tracker = SerialTracker::new();
        serial_tracker.update(SerialKind::KeyPress, 10);
        serial_tracker.set_key(42, Some(10));
        serial_tracker.update(SerialKind::KeyPress, 12);
        serial_tracker.set_key(68, Some(12));
        assert_eq!(serial_tracker.popup_key_serial().as_raw(), 10);

        serial_tracker.set_key(42, None);
        assert_eq!(serial_tracker.popup_key_serial().as_raw(), 12);
        serial_tracker.set_key(68, None);
        assert_eq!(serial_tracker.popup_key_serial().as_raw(), 12);

        serial_tracker.set_key(42, Some(14));
        serial_tracker.keep_keys(&[]);
        assert_eq!(serial_tracker.popup_key_serial().as_raw(), 12);
    }

    #[test]
    fn a_closed_keyboard_surface_is_waited_for_a_moment() {
        let mut serial_tracker = SerialTracker::new();
        let now = Instant::now();
        assert!(!serial_tracker.keyboard_surface_closed(now));

        serial_tracker.close_keyboard_surface(now);
        assert!(serial_tracker.keyboard_surface_closed(now));
        assert!(!serial_tracker.keyboard_surface_closed(now + KEYBOARD_RETURN));

        serial_tracker.set_keyboard_enter(None);
        assert!(!serial_tracker.keyboard_surface_closed(now));
    }

    #[test]
    fn test_zero_is_a_valid_selection_serial() {
        let mut serial_tracker = SerialTracker::new();
        serial_tracker.update(SerialKind::KeyPress, 0);

        assert_eq!(raw_selection_serial(&serial_tracker), Some(0));
    }
}
