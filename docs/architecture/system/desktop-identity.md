# Linux desktop identity

What makes freedesktop desktops recognize Oxyde. Opening folder arguments and AppStream come with [the packages](../../guides/linux-distribution.md). The Windows identity is in [system menus](menus.md#taskbar-menu-windows).

- Identifier `io.github.Carlton2001.Oxyde`: window `app_id` (`APP_ID` in `crates/oxyde-ui/src/lib.rs`), desktop entry, icon, `StartupWMClass`. It never changes once published.
- Desktop entry modeled on Nautilus's, translated in five languages. `Exec=oxyde %U`; the `new-window` action runs `oxyde`.
- Icon: `assets/icons/logo_oxyde.svg`, in `hicolor/scalable/apps`.
- `scripts/install-linux-desktop.sh` installs or removes them; `--profile` isolates a profile.

Pitfall: GNOME refuses window queries; use `WAYLAND_DEBUG=client`, and `desktop-file-validate` for the entry.
