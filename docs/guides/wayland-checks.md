# Wayland checks

What remains to try under Wayland, and how. Compositors differ where Oxyde relies on them: Mutter and KWin give an `xdg_popup` that grabs the keyboard, sway leaves it on the window beneath (see [menus on Wayland](../architecture/windows.md#menus-on-wayland)). Run each check on Mutter (GNOME) and on a wlroots compositor (sway), KWin when possible.

## Driving sway from WSL

Headless sway has a seat with no pointer or keyboard, so nothing reaches the client. Nest sway in WSLg instead:

```sh
mkdir -p /tmp/swt/rt && chmod 700 /tmp/swt /tmp/swt/rt
printf 'output * resolution 1400x900 position 0 0\ndefault_border none\nfocus_follows_mouse no\nxwayland disable\n' > /tmp/swt/config
env -u DISPLAY WAYLAND_DISPLAY=/mnt/wslg/runtime-dir/wayland-0 XDG_RUNTIME_DIR=/tmp/swt/rt \
    WLR_BACKENDS=wayland WLR_RENDERER=pixman sway -c /tmp/swt/config
```

Then, with `XDG_RUNTIME_DIR=/tmp/swt/rt`, `WAYLAND_DISPLAY=wayland-1` and `SWAYSOCK=/tmp/swt/rt/sway-ipc.<uid>.<sway pid>.sock`:

- Oxyde: `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json` (lavapipe), with `XDG_CONFIG_HOME` and `XDG_DATA_HOME` in a scratch folder.
- Pointer: `swaymsg seat - cursor set X Y`, then `cursor press button1` and `cursor release button1`.
- Keys: a single `wtype` call holding every key (`wtype -k Menu -s 1000 -k Down`); each call is a new virtual keyboard.
- Screenshots: `grim file.png`.
- Protocol trace: `WAYLAND_DEBUG=1`, written to stderr.

Rail menus close when the pointer leaves them: keep it still while typing.

## Driving Mutter, sway and KWin on Fedora

A headless Mutter on a private D-Bus session hosts everything; its RemoteDesktop and ScreenCast interfaces give the pointer, the keys (as keysyms) and screenshots, and sway or KWin run nested in it as ordinary windows, so the same input reaches all three.

- Mutter: `env -i HOME=<scratch> XDG_CONFIG_HOME=… XDG_DATA_HOME=… XDG_CACHE_HOME=… XDG_STATE_HOME=… XDG_RUNTIME_DIR=<private 0700 dir> dbus-run-session -- mutter --headless --wayland --no-x11 --virtual-monitor 1600x1000 --wayland-display oxyde-nest`. Redirect every XDG folder before `dbus-run-session`, so the services that bus starts never touch the real session, and symlink `pipewire-0` from `/run/user/<uid>` into the private runtime folder for ScreenCast.
- sway and KWin: a rootless Podman container (`--userns=keep-id:uid=0,gid=0 --security-opt label=disable --cap-add=SYS_NICE --device /dev/dri`, the private runtime folder mounted at the same path) with `sway wtype grim kwin-wayland dbus-daemon`. sway: `WAYLAND_DISPLAY=oxyde-nest WLR_BACKENDS=wayland WLR_RENDERER=pixman sway -c <config>`. KWin: `dbus-run-session -- kwin_wayland --wayland-display oxyde-nest --socket kwin-0 --width 1400 --height 900 --no-lockscreen --no-global-shortcuts`; without `/dev/dri` it never attaches a buffer, as its Wayland backend wants the render node the host announces.
- Oxyde on the host, with the nest's bus and runtime folder, scratch XDG folders and `WAYLAND_DISPLAY` set to `oxyde-nest`, `wayland-1` (sway) or `kwin-0`.
- X11 (menus drawn inside the window): Mutter without `--no-x11`, then Oxyde without `WAYLAND_DISPLAY`, with the `DISPLAY` Mutter logs and `XAUTHORITY` set to the `.mutter-Xwaylandauth.*` file of the runtime folder. Xwayland frames can reach ScreenCast late: wait a second before each capture.

Keys typed through the nested KWin follow the host's layout on the way in and KWin's own (us) on the way out: digits arrive as their shifted symbols. Navigation keys are unaffected.

## Checked (2026-12-11)

Under sway (b74a4bde, WSL, then native Fedora 45), Mutter and KWin 6.8 (native Fedora 45, nested):

- Context menu: Menu key opens it on its first row, arrows and End walk it, Right opens a submenu on its first row, Left closes only the submenu, Escape closes it, Enter runs the row (Properties opens).
- With a menu open, F2 renames, Delete asks to trash, Ctrl+C copies (sway forwards them, Mutter and KWin pass them from the menu).
- Properties: Permissions group dropdown, arrows then Escape (closes only the list).
- Breadcrumb separator menu: End, Up, Enter opens the folder.
- Column filter: Custom size fields take typing, Left moves the caret without closing, Escape closes.
- Pinned folders menu on the rail: End then Enter opens the entry.
- Settings default archive format dropdown: arrows, Enter selects, Escape keeps the value.
- A menu or dropdown opened with the pointer starts with no keyboard highlight. A command menu opened with the keyboard starts on its first row.
- A dropdown clicked then closed with Escape keeps the focus: Space opens it again (settings archive format, Properties group, Advanced Search unit; also the file chooser type on Mutter). Mutter, sway, KWin and X11 through Mutter's Xwayland, then GNOME Shell on a real seat.
- A file clicked after a settings drop-down takes the keyboard back: the Menu key opens its menu (GNOME Shell on a real seat).
- No tooltip shows on the Tools button while its menu is open (Mutter, KWin, X11).
- A control tooltip hides when the pointer leaves its button in a single jump.

Fixed on the way:

- The stuck tooltip happened on Mutter too: GPUI hid the tooltip during prepaint, where `refresh` does nothing, and the drawn frame kept its request, so the view of Oxyde's tooltip surface lived on. A tooltip hidden during a draw now asks for one more frame (`vendor/gpui/src/elements/div.rs`, `refresh_after_hide`).
- Under Mutter and KWin, a submenu opened with Right showed no row when the pointer had moved over the main window meanwhile: it took the main window's input modality. It now takes the modality of the menu it opens from (`popup/window.rs`).
- Under X11, the settings archive format list stayed open after a click elsewhere: its click-away layer covered only its row. It now closes on any click outside it, as the other lists drawn inside the window (`settings/default_format.rs`).
- Under X11, a menu drawn in a window stayed open when another window took the activation (the Advanced Search unit list, found open again behind the main window). It now closes then (`popup/keyboard/integrated.rs`). The unit list also checks the chosen unit, as the other lists.
- On GNOME Shell, a file clicked after a settings drop-down kept the keyboard in the settings: the file's press stops before the root takes the focus, so the Menu key did nothing and the arrows walked the settings. A press in a file pane now gives the keyboard back to the files (`layout/pane.rs`).

## Checked (2026-12-17)

Batch rename, under Mutter and sway (WSL, Fedora 45): the drop-down lists and the menus of fields with the pointer and the keyboard, a list clicked then closed with Escape opened again with Space, Tab through the fields, a file dragged from the main window, the rename and its undo. Under Mutter also Tab, Shift+Tab, Ctrl+Enter and the Rename button while a name is typed, the recipes, and the expressions of Advanced Search and of the name filter.

Fixed on the way: under sway, clicks near the bottom or the right edge of a tiled window went through it. sway takes the decorations over once the first frame is drawn with Oxyde's, and the input region of that frame stayed, at the size the window had then. It now leaves with the frame (`client_decorations.rs`, `pointer_area`). To check it, click the status bar of a tiled window, then toggle floating twice and click there again.

## Checked manually on GNOME Shell (2026-12-12)

- After Escape, Space reopens the settings archive format, Properties group and Advanced Search size unit lists with the checked row highlighted. The arrows move from that row and Escape keeps the original value. The archive format and size unit checks used 7z and Mo respectively.

## To check

- [x] GNOME Shell on a real seat (Wayland): context menu keys and submenu, the three drop-downs, the Tools tooltip.
- [ ] Plasma and sway on a real seat: everything else above ran nested.
