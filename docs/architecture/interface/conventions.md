# Interface conventions

Business state and actions live in `crates/oxyde-ui/src/app/`. Components receive data and callbacks and own only local focus, scroll or expansion state; `elements/` provides primitives. See also [keyboard](keyboard.md), [file views](file-views.md), [windows](windows.md) and the [development guide](../../guides/development.md).

## Themes

- Read the theme through `cx.theme()` and `OxydeTheme` tokens. A missing shared role gets a token in every palette.
- The fourteen built-in themes (`ThemeId::ALL`), seven light and seven dark, each derive from six seed colors (`theme/seed.rs`). User themes store the same seeds in `themes.json` (`models/custom_theme.rs` in `oxyde-config`), kept by a preferences reset.
- `app/theme_window` applies, previews (`preview_theme`) and edits them; the picker is `elements::color_picker`. Its miniatures (`miniature.rs`) use the seeds alone, without deriving each theme.
- `theme/selection.rs` decides the theme shown: one kept, or one per mode of the system (`theme_follows_system`, on for a new configuration only). Where the system does not tell its mode, the switch is off and disabled, one theme is in use, and the saved choice waits for a mode.
- A user theme belongs to the mode of its active pane's color, not of its base. While following, the other mode's theme chosen in the window shows as a preview (`in_view`), never saved, until the window closes.
- `Platform::prefers_dark` reads the system's mode at startup, 250 ms at most for the first window; `app/themes.rs` then follows GPUI's `observe_window_appearance`. Only a change counts there: on Linux, GPUI answers light until the portal has, and also calls when a window opens.
- File icon colors are computed from seeds (`theme/file_colors.rs`, 3:1 contrast). The color vision setting swaps the category table and moves success off green for red-green.
- `theme/legibility.rs` enforces minimum contrasts on borders, outlines, fills and hovers: raise the floor rather than tune a theme.
- `theme/states.rs` derives hover, size bar and selection fills from Oklab distances.

## Dimensions and text

- Express dimensions in `rems()` (16 px reference). Use `scale::rem_pixels` or `logical` for `Pixels` APIs, on the UI thread. GPUI coordinates are already pixels.
- Default weight is 400 (`style.rs`). Linux embeds static Inter weights, as GPUI ignores the variable weight axis.
- Figures are proportional. `tabular_figures` only for numbers aligned in columns or changing in place.

### Languages

Add keys with their translations in `locales/{fr,en,de,es,it}.ftl` for any user text, then check catalogs and parameters.

- Keep whole sentences in Fluent, with numeric parameters for plurals. Paths and names stay literal.
- Persistent errors keep their key, to follow a language change. Technical details go to logs.
- `format.rs` formats numbers, sizes and dates. Messages fall back to French.

## Chrome and heights

| Element | Height |
| --- | --- |
| Title, tab, navigation and status bars, collapsed sidebar, settings rows, menu entries (`MENU_ITEM_HEIGHT`), segmented control, sidebar places and drives | 2.25 rem |
| File rows, column headers, folder tree (`ROW_HEIGHT`, `COLUMN_HEADER_HEIGHT`, `SIDEBAR_ROW_H`), fields in bars | 1.75 rem |
| Separator between groups, line centered (`elements::separator`, `MENU_SEPARATOR_HEIGHT`) | 0.5 rem |

Borders are not separators and take no such space.

### Window buttons

`components/window_controls.rs` draws them in the style of `Platform::window_control_style`: Windows captions, Adwaita discs, Breeze glyphs on KDE. `cx.button_layout()` decides which show, in what order and side. The title bar logo belongs to the drag area.

## Components

| Need | Use |
| --- | --- |
| Button | `elements/button/style.rs` (`button_style`, `ButtonVariant`), `elements/button.rs` (`action`) |
| Bar button | `elements/bar_button.rs` |
| Menu or list of choices | `components/dropdown.rs` (`GenericDropdown`), `components/select_menu.rs` (`trigger`, `surface`, `row`, `choice`) |
| Few short exclusive options | `elements/segmented.rs` |
| Number | `elements::stepper` |
| Checkbox, toggle | `elements::checkbox::checkbox`, `elements::toggle::toggle` |
| Form or modal | `components/modal.rs` (`Modal`, `form_row`, `field_error`) |
| Prompt button and keyboard | `components/dialog.rs` (`button`, `cycle`) |
| Failure notice | `app/dialog_windows/fixed/notice.rs` ([when](#messages)) |
| Card in the corner | `OxydeApp::toast` (`app/toasts.rs`, [when](#messages)) |
| Confirmation | `components/confirmation.rs` (`body`, `Tone::Danger`) |
| Secondary window | `components/tool_window` |
| Text field | `TextInput::new`; `input::field_frame` with `InputAppearance::Embedded` when composite |

Views keep dimensions, identifiers and callbacks. A disabled button also needs its callback removed or guarded.

- **Bar buttons** fill the bar height, the whole cell clickable; active toggles use `selected`. `SQUARE_FILL` switches to an inset rounded fill.
- **Segmented**: one frame shared with the stepper; the focus ring shows only when reached by keyboard. Longer lists stay in menus. A held stepper repeats after 400 ms, then every 80 ms.
- **Menus** share surface, entries and shadow. A list opens 0.25 rem under its button, at least 10 rem wide.
- **Checkbox**: 1 rem; partial state shows a dash on a faint accent.

## Messages

What the user has to do next decides where a message shows, not where it comes from.

| Place | When |
| --- | --- |
| Notice, a window (`report_notice`) | An operation under way failed, files are in an unexpected state, a list is to be looked at, or Retry is offered |
| Card (`toast`) | The action succeeded, or was refused and changed nothing: trying again is enough |
| In place | The window or the field concerned is still open |

- Kinds: `Info`, `Success`, `Warning` (done with a reservation, or something to do first), `Error`.
- A card shows for the time to read it (`app/toasts/timing.rs`), and stays under the pointer. A warning or an error also waits until its window is active.
- Five cards at most. Good news leaves first, and never takes the place of a problem.
- A card stays until closed when it offers an action to take, tells a limit of an archive, or names files left by an interrupted Oxyde, as a notice at startup would be in the way.
- A message given a cause shows it: its text holds `{ $detail }` in all five languages.
- The Viewer tells its own over its content (`show_notice`): fullscreen hides the cards of the main window.
- A window that cannot open is told by a card, not by another window.

## Prompts

Prompts are windows (`Modal`, see [windows](windows.md)): forms 30 rem, confirmations 27.5 rem.

- Buttons are `dialog::button`, Cancel before the action: `Secondary`, `Primary` or `Danger`.
- The keyboard starts on Cancel for irreversible or destructive choices, on the action otherwise.
- Escape cancels, Enter presses the default. In a path field (`with_path_submit`), Enter takes the suggestion and checks the path off the UI thread.
- A date field opens its picker as a popup (`advanced_search/calendar.rs`).
- A path shown on several lines goes through `format::breakable_paths`: it breaks after its separators, not after the colon of its drive.
- Window footers may wrap; `modal::responsive_form_row` stacks label and value. Zoom never widens the native window.

## Text fields

Standard field: 2.25 rem, text 0.8125 rem, radius `FIELD_RADIUS`, margins 0.75 rem, accent border on focus. Do not redraw the frame. `clearable: true` adds Clear.

| Appearance | Use |
| --- | --- |
| `Bare` | Parent gives margins (`FIELD_PADDING`); the quick search |
| `Inline` | Frame at the parent's height, for rename and path editing |
| `Embedded` | Editor inside a composite frame, no second border |

- Icons are 1 rem. In-field buttons are `input::field_button`: full-height 2 rem cells against the frame edge. Lasting options (regex, show password) are `input::field_option`.
- Regex fields use `components/regex_field.rs`; passwords `input::password_field`.
- A refused text (`mark_invalid`) stays in error until edited.
- Search and filter fields empty on Escape, then let Escape through.
- Editing (`input/`): selection with auto-scroll, word moves (end of word on Linux, next start on Windows), Ctrl+Z / Ctrl+Y history (none for passwords), input method composition.
- Do not hide suggestions with `overflow_hidden` in the integrated fallback.

## Scrollbars

`components/scrollbar.rs` draws all of them: permanent track, pill thumb widening on hover. Do not hide the track or add per-list looks.

- Drags go through `Thumb` and `drag_scrolled`; wheel over a rail scrolls its content (`WheelTarget`); a click beside the thumb centers it there.
- Forms and modals use `components/scroll_area.rs`, with room reserved only on overflow.
- A keyboard-focused control scrolls into view (GPUI patch, `gpui::reveal_offset`). Lists with their own cursor use `popup::keyboard::reveal`.

## Animations

An animation never delays an action. Animate only elements appearing at the margin, in 150 ms at most, exit shorter than entry, no bounce. Never list content, selection, row hover, tab changes, resizing or owned windows appearing.

- Springs: `elements/motion.rs` (`presence`, `glide`, `slide`). Remove a repeating animation once useless.
- Resize separators are `elements::resize_separator`: 1 px line, 7 px hit area, accent after 250 ms. Double click equalizes panes or fits the widest row.
- Linux: an inactive window fades its title bar to half opacity (`components/backdrop.rs`); its menus and prompts keep it active.

| Exception | Effect |
| --- | --- |
| Folder size that changes | Accent fade over 300 ms |
| New tab | Accent flash over 700 ms (`TabState::opened_at`) |

## Preferences and responsiveness

- `AppConfig` holds settings, saved in order in the background. Old files stay readable through defaults; an unreadable one is not overwritten. Reset keeps session, geometry and duplicate preferences.
- The settings tab (`settings://`, `workspace/settings.rs`) is one per window, in its own pane that never becomes active and opens at the far right, after the Viewer's. Width follows its widest row, with some room (`settings/measure.rs`); one row unfolds at a time.
- No I/O or heavy computation at render. Asynchronous answers check owner and revision before publishing.

## Drawing cost

At 240 Hz a frame has 4.17 ms, preparation and GPU together. A frame just over it takes two refreshes, so halving a cost can change nothing on screen, and a small addition can halve the frame rate.

- **Sections** (`app/layout/section.rs`): the sidebar, tab strips, navigation bars, actions bar and file lists are cached views, drawn again only when something they read is notified. Scrolling a list or moving the pointer over it notifies that list alone (`list_view`), never the application.
- State that a section shows must be notified when it changes (`cx.notify()`), or be changed with `window.refresh()`. A value read from a `static`, a clock or a `Cell` does not redraw anything by itself.
- While a window is drawn, `window.refresh()` is dropped and `cx.notify()` waits for a frame that nothing requests. What a frame measures and the next one must show goes through `elements::redraw::at_next_frame`, only when the measure changed. Scrollbars do it for the content they follow.
- The title bar is never a section: GPUI does not replay the areas of the window buttons and of the window's drag for a cached view. Menus, prompts and cards stay in the root view too.
- An item and the container that tracks its tooltip belong to the same section.
- While a window is drawn, do not read the entity of another one, such as a menu's root: each change of it would draw the window again, which updates the menu in turn. An open menu kept both redrawing at every refresh. `components/popup/window.rs` keeps the facts the parent asks for beside the windows (`Surfaces::shown`).
- **Frames of windows** (`client_decorations::frame`) are declared opaque to the Wayland compositor inside their rounded corners, which spares it from drawing what lies behind. Every window using it must fill it with an opaque background.
- **Large folders**: a key or a click must not read the whole list. `TabState::position_of` and `selection_snapshot` find the selected files without it.
- **Rows and cards** paint their text and icons themselves, at places computed once per list (`elements/painted.rs`, `file_list/row_content.rs`, `file_list/card_face.rs`), instead of one element for each. Only what is seldom there or takes the pointer is an element laid over them: checkbox, rename field, thumbnail, loading dots.
- Round each length to device pixels, then add them, as the layout engine does. Rounding the sum shifts by one pixel at fractional scales. The details list counts its rows with `TabState::details_row_height`, not `style::row_height`: a fraction of a pixel per row is rows away at the end of a long list.

Check the result with [visual checks](../../guides/visual-checks.md).
