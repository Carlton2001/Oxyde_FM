use crate::ui::app::OxydeApp;
use crate::ui::components::scrollbar::{render_scrollbar_with_pointer, ScrollbarAxis};
use crate::ui::i18n::{I18n, I18nContext, Message};
use crate::ui::scale::{logical, rem_pixels};
use crate::ui::style::TabularFigures;
use crate::ui::style::HIDDEN_OPACITY;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

/// The keys of an entry whose command the keyboard reaches on the menu's target.
/// Delete in the trash deletes for good, so it shows the plain key there.
fn context_shortcut(item: &DropdownItem, i18n: &I18n, shift: bool) -> Option<String> {
    use crate::ui::shortcuts::Command;
    let command = match item.icon {
        Some(IconName::Undo) => Some(Command::Undo),
        Some(IconName::Redo) => Some(Command::Redo),
        _ if item.label == i18n.text(Message::TrashDeletePermanent).as_ref() => Some(if shift {
            Command::DeletePermanently
        } else {
            Command::Delete
        }),
        _ => Command::of_menu_label(&item.label, i18n),
    };
    command.map(|command| command.label(i18n))
}

#[cfg(test)]
#[path = "dropdown/tests/context_shortcuts.rs"]
mod context_shortcuts;

#[derive(Clone)]
pub enum IconName {
    Separator,
    ListOrdered,
    Funnel,
    SquareDashedMousePointer,
    Contrast,
    Disc,
    Eject,
    Unplug,
    Check,
    /// The current value of a single-choice list.
    CheckedChoice,
    Checkbox(bool),
    /// Some of the values below are checked.
    CheckboxMixed,
    /// A filter value: its check, then the icon of the files it stands for, from `path`
    /// (the system's when `system`).
    CheckboxFile {
        checked: bool,
        path: String,
        icon: crate::ui::components::icons::IconType,
        system: bool,
    },
    Folder,
    #[cfg(not(target_os = "windows"))]
    FolderOpen,
    NativeFolder(String),
    FileType {
        path: String,
        icon: crate::ui::components::icons::IconType,
        system: bool,
    },
    #[cfg(target_os = "windows")]
    ShellIcon(std::sync::Arc<RenderImage>),
    /// An image file, such as an application's icon; the window icon when missing.
    Image(Option<std::path::PathBuf>),
    HardDrive,
    CloudUpload,
    CloudDownload,
    Copy,
    Undo,
    Redo,
    ReopenClosedTab,
    Shield,
    Printer,
    Settings,
    Play,
    Search,
    Code,
    Terminal,
    GitBranch,
    Share,
    Server,
    ServerOff,
    Cast,
    Pin,
    PinOff,
    Star,
    StarOff,
    ArchiveRestore,
    FolderInput,
    Refresh,
    BrushCleaning,
    CheckCircle,
    Pencil,
    ExternalLink,
    ShieldCheck,
    Archive,
    Scissors,
    ClipboardPaste,
    FolderPlus,
    FilePlus,
    Ellipsis,
    ChevronDown,
    ChevronUp,
    CircleX,
    Trash,
    TrashPermanent,
    Restore,
    CopyPlus,
    AppWindow,
    CopyX,
    ArrowRightToLine,
    ArrowLeftToLine,
    CopyMinus,
    Plus,
    X,
}

/// Match the semantic Lucide icon used by the former Tauri context menu.
pub fn native_menu_icon(verb: Option<&str>, label: &str) -> Option<IconName> {
    let verb = verb.unwrap_or_default().to_lowercase();
    let label = label.to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|term| label.contains(term));

    if verb == "runas" || has(&["administrateur", "administrator"]) {
        Some(IconName::Shield)
    } else if verb == "open" || has(&["ouvrir", "open"]) {
        Some(IconName::ExternalLink)
    } else if verb == "print" || has(&["imprimer", "print"]) {
        Some(IconName::Printer)
    } else if verb == "properties" || has(&["propriétés", "properties"]) {
        Some(IconName::Settings)
    } else if verb == "play" || has(&["jouer", "lecture", "play"]) {
        Some(IconName::Play)
    } else if verb == "edit" || has(&["modifier", "edit"]) {
        Some(IconName::Pencil)
    } else if verb == "find" || has(&["rechercher", "find"]) {
        Some(IconName::Search)
    } else if has(&["code", "visual studio"]) {
        Some(IconName::Code)
    } else if has(&["terminal", "powershell", "cmd"]) {
        Some(IconName::Terminal)
    } else if has(&["git ", "github", "commit", "tortoisegit"]) {
        Some(IconName::GitBranch)
    } else if verb == "share" || has(&["partager", "share"]) {
        Some(IconName::Share)
    } else if has(&[
        "scan",
        "defender",
        "antivirus",
        "malware",
        "eset",
        "kaspersky",
        "norton",
        "bitdefender",
    ]) {
        Some(IconName::ShieldCheck)
    } else if verb == "cast" || has(&["diffuser", "cast"]) {
        Some(IconName::Cast)
    } else if verb == "pin" || has(&["épingler", "pin", "accès rapide"]) {
        Some(IconName::Pin)
    } else if verb == "format" || has(&["formater", "format"]) {
        Some(IconName::HardDrive)
    } else if has(&["extraire", "extract", "unzip"]) {
        Some(IconName::ArchiveRestore)
    } else if has(&["compresser", "compress", "zip", "rar", "7z", "ajouter à"]) {
        Some(IconName::Archive)
    } else if has(&["synchroniser", "sync"]) {
        Some(IconName::Refresh)
    } else if has(&["libérer de l'espace", "free up space"]) {
        Some(IconName::BrushCleaning)
    } else if has(&["toujours conserver", "always keep"]) {
        Some(IconName::CheckCircle)
    } else {
        None
    }
}

#[derive(Clone)]
pub struct DropdownItem {
    pub label: String,
    pub badge: Option<String>,
    pub icon: Option<IconName>,
    pub stay_open: bool,
    pub has_submenu: bool,
    /// Disabled: no hover, click or keyboard focus.
    pub is_dimmed: bool,
    /// Hidden or system entry: drawn faded like in the file list, still actionable.
    pub is_faded: bool,
    pub on_click: Rc<dyn Fn(&mut Window, &mut App)>,
    pub on_hover: Option<Rc<dyn Fn(Point<Pixels>, bool, &mut App)>>,
}

impl DropdownItem {
    pub fn separator() -> Self {
        Self::new("", |_, _| {}).icon(IconName::Separator)
    }
    pub fn new(
        label: impl Into<String>,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon: None,
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: Rc::new(on_click),
            on_hover: None,
        }
    }

    pub fn on_hover(mut self, f: impl Fn(Point<Pixels>, bool, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(f));
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn stay_open(mut self, stay_open: bool) -> Self {
        self.stay_open = stay_open;
        self
    }

    pub fn has_submenu(mut self, has_submenu: bool) -> Self {
        self.has_submenu = has_submenu;
        self
    }
}

#[derive(IntoElement)]
pub struct GenericDropdown<T: crate::ui::components::scrollbar::ScrollbarState + 'static = OxydeApp>
{
    pub id: ElementId,
    pub items: Vec<DropdownItem>,
    /// Keep labels aligned when some rows have no icon.
    pub reserve_icon_space: bool,
    pub is_context_menu: bool,
    /// Shows the entries' keyboard shortcuts, only where the keyboard acts on the
    /// menu's target: the file list's items and folder, or a text field.
    pub shortcuts: bool,
    pub scroll_handle: UniformListScrollHandle,
    pub h_app: Entity<T>,
    pub on_drag: Rc<dyn Fn(&mut T, String, f32, f32, &mut App)>,
    pub on_close: Rc<dyn Fn(&mut Window, &mut App)>,
    pub on_outside: Option<Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>>,
    pub is_dragging: bool,
    pub width: Option<f32>,
    /// Narrowest outer width, such as the trigger's for a list opened from one.
    pub min_width: Option<f32>,
    pub max_height: f32,
    pub header: Option<AnyElement>,
    /// Below the list, which scrolls alone between header and footer.
    pub footer: Option<AnyElement>,
    pub on_item_hover: Option<Rc<dyn Fn(usize, Point<Pixels>, &mut App)>>,
    pub on_width_calculated: Option<Rc<dyn Fn(Pixels, &mut App)>>,
    /// Fired with `true` when mouse enters, `false` when mouse leaves.
    pub on_hover_change: Option<Rc<dyn Fn(bool, &mut App)>>,
}

impl<T: crate::ui::components::scrollbar::ScrollbarState + 'static> RenderOnce
    for GenericDropdown<T>
{
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::ui::theme::OxydeTheme;
        let theme = *OxydeTheme::global(cx);
        for item in &mut self.items {
            if matches!(item.icon, Some(IconName::Trash))
                && [Message::Delete, Message::TrashDeletePermanent]
                    .iter()
                    .any(|message| item.label == cx.i18n().text(*message).as_ref())
            {
                item.label = cx
                    .i18n()
                    .text(if window.modifiers().shift {
                        Message::TrashDeletePermanent
                    } else {
                        Message::Delete
                    })
                    .to_string();
            }
        }

        // Menu-specific colors — richer and more visible than the generic theme values
        let menu_bg: Hsla = theme.menu_surface;
        let menu_border: Hsla = theme.menu_border; // ~8% white — subtle but visible
        let item_hover: Hsla = theme.menu_hover; // Distinct but restrained hover state
        let icon_color: Hsla = theme.text;
        let chevron_color: Hsla = theme.icon_disabled; // ~20% white for chevron arrow

        // Menus have a floor of their own; a list opened from a button takes `min_width`.
        let mut calculated_width: f32 = if self.min_width.is_some() {
            0.0
        } else {
            logical(180.0)
        };

        let text_system = window.text_system();
        let font = window.text_style().font();

        for item in &self.items {
            let line = text_system.shape_line(
                item.label.clone().into(),
                rem_pixels(rems(0.8125)),
                &[TextRun {
                    len: item.label.len(),
                    font: font.clone(),
                    color: theme.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            );
            let icon_width = if matches!(item.icon, Some(IconName::CheckboxFile { .. })) {
                logical(44.0)
            } else if item.icon.is_some() || self.reserve_icon_space {
                logical(24.0)
            } else {
                0.0
            };
            let split_copy = self.is_context_menu
                && item.has_submenu
                && item.label == cx.i18n().text(Message::Copy).as_ref();
            let chevron_width = if item.has_submenu {
                logical(if split_copy { 23.0 } else { 14.0 })
            } else {
                0.0
            };
            let shortcut_width = if self.shortcuts {
                context_shortcut(item, cx.i18n(), window.modifiers().shift).map_or(
                    0.0,
                    |shortcut| {
                        text_system
                            .shape_line(
                                shortcut.clone().into(),
                                rem_pixels(rems(0.75)),
                                &[TextRun {
                                    len: shortcut.len(),
                                    font: font.clone(),
                                    color: theme.text_muted,
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                }],
                                None,
                            )
                            .width
                            .as_f32()
                            + logical(16.0)
                    },
                )
            } else {
                0.0
            };
            let badge_width = item.badge.as_ref().map_or(0.0, |badge| {
                let line = text_system.shape_line(
                    badge.clone().into(),
                    rem_pixels(rems(0.6875)),
                    &[TextRun {
                        len: badge.len(),
                        font: Font {
                            features: crate::ui::style::TNUM.clone(),
                            ..font.clone()
                        },
                        color: theme.text_muted,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }],
                    None,
                );
                line.width.as_f32().max(logical(12.0)) + logical(16.0)
            });
            // Row padding (16) + optional icon slot + optional submenu arrow.
            calculated_width = calculated_width.max(
                line.width.as_f32()
                    + logical(16.0)
                    + icon_width
                    + chevron_width
                    + badge_width
                    + shortcut_width,
            );
        }

        // A field-only popup has no scrollbar gutter; keep its editor centered.
        let right_padding = if self.is_context_menu && !self.items.is_empty() {
            logical(5.0)
        } else {
            logical(4.0)
        };
        let requested_width = self
            .width
            .unwrap_or(calculated_width)
            .max(self.min_width.unwrap_or(0.0) - logical(4.0) - right_padding);
        let outer_width = (requested_width + logical(4.0) + right_padding).min(
            (crate::ui::components::popup::available_size(window, cx)
                .width
                .as_f32()
                - logical(16.0))
            .max(1.0),
        );
        let width = (outer_width - logical(4.0) - right_padding).max(1.0);

        // Report computed width including the menu's horizontal padding.
        if let Some(on_width) = self.on_width_calculated.take() {
            let origin =
                crate::ui::components::popup::owner_point(window, cx, point(px(0.0), px(0.0)));
            let end = crate::ui::components::popup::owner_point(
                window,
                cx,
                point(px(outer_width), px(0.0)),
            );
            (on_width)(end.x - origin.x, cx);
        }

        let h_app_copy = self.h_app.clone();
        let scroll_handle = self.scroll_handle.clone();
        let base_scroll_handle = scroll_handle.0.borrow().base_handle.clone();
        let is_dragging = self.is_dragging;
        let on_drag = self.on_drag.clone();

        let item_h: f32 = crate::ui::scale::device_snapped(
            crate::ui::style::menu_item_height(),
            window.scale_factor(),
        );
        // Draw separators between action rows rather than reserving a full row.
        let mut separator_before = Vec::new();
        let mut original_indices = Vec::new();
        let mut pending_separator = false;
        let mut visible_items = Vec::new();
        // Moved, not copied: a long list (a folder's subfolders) is not cloned twice a frame.
        for (index, item) in std::mem::take(&mut self.items).into_iter().enumerate() {
            if matches!(item.icon, Some(IconName::Separator)) {
                pending_separator = true;
            } else {
                separator_before.push(pending_separator);
                original_indices.push(index);
                visible_items.push(item);
                pending_separator = false;
            }
        }
        self.items = visible_items;
        let item_count = self.items.len();
        let maximum = crate::ui::style::menu_list_max_height(
            crate::ui::components::popup::available_size(window, cx)
                .height
                .as_f32(),
            self.header.is_some(),
            self.max_height,
        );
        let separator_height = crate::ui::scale::device_snapped(
            crate::ui::style::menu_separator_height(),
            window.scale_factor(),
        );
        let separator_count = separator_before.iter().filter(|value| **value).count();
        let viewport_h =
            (item_count as f32 * item_h + separator_count as f32 * separator_height).min(maximum);
        let content_h = item_count as f32 * item_h + separator_count as f32 * separator_height;
        let has_scrollbar = content_h > viewport_h;

        let list_w = if has_scrollbar {
            width - crate::ui::components::scrollbar::track_width()
        } else {
            width
        };

        let self_is_context_menu = self.is_context_menu;
        let shows_shortcuts = self.shortcuts;
        let on_item_hover = self.on_item_hover.clone();
        let reserve_icon_space = self.reserve_icon_space;

        let framed = self.header.is_some() || self.footer.is_some();
        let mut scrollbar = has_scrollbar.then(|| {
            // A wheel at the top leaves a positive offset until prepaint clamps it:
            // negated, the thumb stays at the top instead of mirroring it downward.
            let current_scroll = -scroll_handle.0.borrow().base_handle.offset().y.as_f32();
            render_scrollbar_with_pointer(
                theme,
                h_app_copy,
                ScrollbarAxis::Vertical,
                viewport_h,
                content_h,
                current_scroll,
                is_dragging,
                format!(
                    "context-menu-scrollbar-{:?}",
                    window.window_handle().window_id()
                ),
                None,
                base_scroll_handle.clone(),
                move |this, tid, vh, ch, _, cx| {
                    (on_drag)(this, tid, vh, ch, cx);
                },
            )
        });

        // Drawn inside its window, it takes the keys a menu window would.
        let keys = (self.id.clone(), self.on_close.clone());
        let menu = div()
            .occlude()
            .id(self.id)
            .flex_col()
            .pt(rems(0.25))
            .pb(rems(0.25))
            .pl(rems(0.25))
            .pr(px(right_padding))
            .w(px(outer_width))
            .bg(menu_bg)
            .border(rems(0.0625))
            .border_color(menu_border)
            .rounded(rems(0.5))
            .shadow(crate::ui::style::menu_shadow())
            // A header alone, such as a row of buttons, keeps the menu's padding even.
            .when_some(self.header.take(), |s, h| {
                s.child(div().when(item_count > 0, |header| header.mb(rems(0.125))).child(h))
            })
            .child(div().relative().flex().child(
                div().w(px(list_w)).h(px(viewport_h)).child(
                    div().id("dropdown-items").flex_col().overflow_y_scroll().children({
                        let items = std::mem::take(&mut self.items);
                        let initial = items.iter().filter(|item| !item.is_dimmed)
                            .position(|item| matches!(item.icon, Some(IconName::CheckedChoice)));
                        let on_close = self.on_close.clone();
                        let list_w_inner = list_w;
                        let on_hover_list = on_item_hover.clone();
                        (0..item_count)
                                .map(|ix| {
                                    let item = &items[ix];
                                    let original_ix = original_indices[ix];
                                    let has_separator = separator_before[ix];
                                    let on_click = item.on_click.clone();
                                    let on_close_inner = on_close.clone();
                                    let stay_open = item.stay_open;
                                    let is_dimmed = item.is_dimmed;
                                    let is_destructive =
                                        matches!(item.icon.as_ref(), Some(IconName::TrashPermanent))
                                            || (matches!(item.icon.as_ref(), Some(IconName::Trash))
                                                && item.label == cx.i18n().text(Message::TrashDeletePermanent).as_ref());
                                    let on_h = on_hover_list.clone();
                                    let arrow_hover = on_hover_list.clone();
                                    let row_bounds = Rc::new(std::cell::Cell::new(None::<Bounds<Pixels>>));
                                    let measured_row = row_bounds.clone();
                                    let hovered_row = row_bounds.clone();
                                    let shortcut = if shows_shortcuts { context_shortcut(item, cx.i18n(), window.modifiers().shift) } else { None };
                                    let split_copy = self_is_context_menu && item.has_submenu
                                        && item.label == cx.i18n().text(Message::Copy).as_ref();

                                    let key_click = item.on_click.clone();
                                    let key_close = on_close.clone();
                                    let key_action = Rc::new(move |window: &mut Window, cx: &mut App| crate::ui::components::popup::with_owner(window, cx, |window, cx| { key_click(window, cx); if !stay_open { key_close(window, cx); } }));
                                    let key_hover = on_hover_list.clone();
                                    let key_bounds = row_bounds.clone();
                                    let submenu: Option<crate::ui::components::popup::keyboard::Action> = if item.has_submenu { key_hover.map(|hover| Rc::new(move |window: &mut Window, cx: &mut App| { let position = key_bounds.get().map(|bounds| bounds.origin).unwrap_or_default(); hover(original_ix, crate::ui::components::popup::owner_point(window, cx, position), cx); }) as crate::ui::components::popup::keyboard::Action) } else { None };
                                    let key_action = if item.has_submenu && !split_copy { submenu.clone().unwrap_or(key_action) } else { key_action };
                                    let row = div()
                                        // Keep action hover state stable across menu renders.
                                        .id(("dropdown-item", ix))
                                        .w(px(list_w_inner))
                                        .h(px(item_h))
                                        .px(rems(0.5))
                                        .flex()
                                        .items_center()
                                        .relative()
                                        .rounded(rems(0.3125))
                                        .when(item.is_dimmed, |d| d.opacity(0.42))
                                        .when(item.is_faded && !item.is_dimmed, |d| d.opacity(HIDDEN_OPACITY))
                                        .when(!item.is_dimmed, |d| d.hover(|s| s.bg(item_hover)))
                                        .child(canvas(|bounds, _, _| bounds, move |bounds, _, window, cx| { measured_row.set(Some(bounds)); crate::ui::components::popup::record_row(window, cx, original_ix, bounds); }).absolute().size_full())
                                        .on_mouse_move(move |event, window, cx| {
                                            if let Some(on_h) = &on_h {
                                                let position = if crate::ui::components::popup::is_menu(window, cx) { hovered_row.get().map(|bounds| bounds.origin).unwrap_or(event.position) } else { event.position };
                                                (on_h)(original_ix, crate::ui::components::popup::owner_point(window, cx, position), cx);
                                            }
                                        })
                                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            if !is_dimmed {
                                                crate::ui::components::popup::with_owner(window, cx, |window, cx| {
                                                (on_click)(window, cx);
                                                if !stay_open {
                                                    (on_close_inner)(window, cx);
                                                }
                                                });
                                            }
                                        })
                                        // Nested Shell menus omit the empty icon column.
                                        .when(item.icon.is_some() || reserve_icon_space, |row| {
                                            row.child(
                                                div()
                                                    .flex_none()
                                                    .w(rems(1.0))
                                                    .h(rems(1.0))
                                                    .mr(rems(0.5))
                                                    .when_some(item.icon.as_ref(), |d, icon| {
                                                        if let IconName::NativeFolder(path) = icon {
                                                            return d.child(crate::ui::components::icons::render_file_icon(
                                                                path.clone(), crate::ui::components::icons::IconType::Folder,
                                                                rems(1.0), &theme, true, false,
                                                            )).when(item.is_dimmed, |d| d.opacity(0.5));
                                                        }
                                                        if let IconName::FileType { path, icon, system } = icon {
                                                            return d.child(crate::ui::components::icons::render_file_icon(
                                                                path.clone(), *icon, rems(1.0), &theme, *system, false,
                                                            )).when(item.is_dimmed, |d| d.opacity(0.5));
                                                        }
                                                        #[cfg(target_os = "windows")]
                                                        if let IconName::ShellIcon(image) = icon {
                                                            return d.child(img(image.clone()).size_full().object_fit(ObjectFit::Contain))
                                                                .when(item.is_dimmed, |d| d.opacity(0.5));
                                                        }
                                                        if let IconName::Image(Some(path)) = icon {
                                                            return d.child(img(path.clone()).size_full().object_fit(ObjectFit::Contain))
                                                                .when(item.is_dimmed, |d| d.opacity(0.5));
                                                        }
                                                        if let IconName::CheckboxFile { checked, path, icon, system } = icon {
                                                            return d.w(rems(2.25)).flex().items_center().gap(rems(0.25))
                                                                .child(crate::ui::elements::checkbox::checkbox(theme, *checked, false))
                                                                .child(crate::ui::components::icons::render_file_icon(path.clone(), *icon, rems(1.0), &theme, *system, false));
                                                        }
                                                        if let IconName::CheckboxMixed = icon {
                                                            return d.child(crate::ui::elements::checkbox::checkbox(theme, false, true));
                                                        }
                                                        if let IconName::Checkbox(checked) = icon {
                                                            return d.child(crate::ui::elements::checkbox::checkbox(theme, *checked, false)).when(item.is_dimmed, |d| d.opacity(0.5));
                                                        }
                                                        d.child(
                                                            svg()
                                                                .path(match icon {
                                                                    IconName::SquareDashedMousePointer => {
                                                                        "icons/square-dashed-mouse-pointer.svg"
                                                                    }
                                                                    IconName::Contrast => "icons/contrast.svg",
                                                                    IconName::Disc => "icons/disc.svg",
                                                                    IconName::Eject => "icons/eject.svg",
                                                                    IconName::Unplug => "icons/unplug.svg",
                                                                    IconName::Check | IconName::CheckedChoice => {
                                                                        "icons/check.svg"
                                                                    }
                                                                    IconName::Checkbox(_) | IconName::CheckboxMixed | IconName::CheckboxFile { .. } => {
                                                                        "icons/square.svg"
                                                                    }
                                                                    IconName::NativeFolder(_) => "icons/folder.svg",
                                                                    IconName::FileType { icon, .. } => icon.path(),
                                                                    #[cfg(target_os = "windows")]
                                                                    IconName::ShellIcon(_) => unreachable!("Shell bitmap rendered above"),
                                                                    IconName::Image(_) => "icons/app-window.svg",
                                                                    IconName::Folder => "icons/folder.svg",
                                                                    #[cfg(not(target_os = "windows"))]
                                                                    IconName::FolderOpen => "icons/folder-open.svg",
                                                                    IconName::HardDrive => {
                                                                        "icons/hard-drive.svg"
                                                                    }
                                                                    IconName::CloudUpload => "icons/cloud-upload.svg",
                                                                    IconName::CloudDownload => "icons/cloud-download.svg",
                                                                    IconName::Undo | IconName::ReopenClosedTab => "icons/undo-2.svg",
                                                                    IconName::Redo => "icons/redo-2.svg",
                                                                    IconName::Copy => {
                                                                        "icons/copy.svg"
                                                                    }
                                                                    IconName::Shield => {
                                                                        "icons/shield.svg"
                                                                    }
                                                                    IconName::Printer => {
                                                                        "icons/printer.svg"
                                                                    }
                                                                    IconName::Settings => {
                                                                        "icons/settings.svg"
                                                                    }
                                                                    IconName::Play => {
                                                                        "icons/play.svg"
                                                                    }
                                                                    IconName::Search => {
                                                                        "icons/search.svg"
                                                                    }
                                                                    IconName::Code => {
                                                                        "icons/code.svg"
                                                                    }
                                                                    IconName::Terminal => {
                                                                        "icons/terminal.svg"
                                                                    }
                                                                    IconName::GitBranch => {
                                                                        "icons/git-branch.svg"
                                                                    }
                                                                    IconName::Share => {
                                                                        "icons/share-2.svg"
                                                                    }
                                                                    IconName::Server => "icons/server.svg",
                                                                    IconName::ServerOff => "icons/server-off.svg",
                                                                    IconName::Cast => {
                                                                        "icons/cast.svg"
                                                                    }
                                                                    IconName::Pin => {
                                                                        "icons/pin.svg"
                                                                    }
                                                                    IconName::PinOff => {
                                                                        "icons/pin-off.svg"
                                                                    }
                                                                    IconName::Star => "icons/star.svg",
                                                                    IconName::StarOff => "icons/star-off.svg",
                                                                    IconName::ArchiveRestore => {
                                                                        "icons/archive-restore.svg"
                                                                    }
                                                                    IconName::FolderInput => {
                                                                        "icons/folder-input.svg"
                                                                    }
                                                                    IconName::Refresh => {
                                                                        "icons/refresh-cw.svg"
                                                                    }
                                                                    IconName::BrushCleaning => {
                                                                        "icons/brush-cleaning.svg"
                                                                    }
                                                                    IconName::CheckCircle => {
                                                                        "icons/circle-check.svg"
                                                                    }
                                                                    IconName::Pencil => {
                                                                        "icons/pencil.svg"
                                                                    }
                                                                    IconName::ExternalLink => {
                                                                        "icons/external-link.svg"
                                                                    }
                                                                    IconName::ShieldCheck => {
                                                                        "icons/shield-check.svg"
                                                                    }
                                                                    IconName::Archive => {
                                                                        "icons/archive.svg"
                                                                    }
                                                                    IconName::Scissors => {
                                                                        "icons/scissors.svg"
                                                                    }
                                                                    IconName::ClipboardPaste => {
                                                                        "icons/clipboard-paste.svg"
                                                                    }
                                                                    IconName::FolderPlus => {
                                                                        "icons/folder-plus.svg"
                                                                    }
                                                                    IconName::FilePlus => {
                                                                        "icons/file-plus.svg"
                                                                    }
                                                                    IconName::Ellipsis => {
                                                                        "icons/ellipsis.svg"
                                                                    }
                                                                    IconName::ChevronDown => {
                                                                        "icons/chevron-down.svg"
                                                                    }
                                                                    IconName::ChevronUp => {
                                                                        "icons/chevron-up.svg"
                                                                    }
                                                                    IconName::CircleX => {
                                                                        "icons/circle-x.svg"
                                                                    }
                                                                    IconName::Restore => { "icons/rotate-ccw.svg" }
                                                                    IconName::TrashPermanent => { "icons/trash-2.svg" }
                                                                    IconName::Trash => {
                                                                        "icons/trash.svg"
                                                                    }
                                                                    IconName::CopyPlus => {
                                                                        "icons/copy-plus.svg"
                                                                    }
                                                                    IconName::AppWindow => "icons/app-window.svg",
                                                                    IconName::Plus => "icons/plus.svg",
 IconName::X => "icons/x.svg",
                                                                    IconName::Separator => unreachable!("separator rows have no icon"),
                                                                    IconName::ListOrdered => {
                                                                        "icons/list-ordered.svg"
                                                                    }
                                                                    IconName::Funnel => "icons/funnel.svg",
                                                                    IconName::CopyX => {
                                                                        "icons/copy-x.svg"
                                                                    }
                                                                    IconName::ArrowRightToLine => "icons/arrow-right-to-line.svg",
                                                                    IconName::ArrowLeftToLine => "icons/arrow-left-to-line.svg",
                                                                    IconName::CopyMinus => "icons/copy-minus.svg",
                                                                })
                                                                .size_full()
                                                                .text_color(if item.is_dimmed {
                                                                    theme.icon_disabled
                                                                } else if is_destructive {
                                                                    theme.error
                                                                } else {
                                                                    icon_color
                                                                }),
                                                        )
                                                    }),
                                            )
                                        })
                                        // Label
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_size(rems(0.8125))
                                                .text_color(if item.is_dimmed {
                                                    theme.text_muted
                                                } else if is_destructive {
                                                    theme.error
                                                } else {
                                                    theme.text
                                                })
                                                .child(item.label.clone()),
                                        )
                                        .when_some(item.badge.clone(), |row, badge| {
                                            row.child(div()
                                                .flex_none()
                                                .min_w(rems(1.25))
                                                .px(rems(0.25))
                                                .ml(rems(0.5))
                                                .rounded(rems(0.25))
                                                .bg(theme.badge_surface)
                                                .text_color(theme.text_muted)
                                                .text_size(rems(0.6875))
                                                .text_center()
                                                .tabular_figures()
                                                .child(badge))
                                        })
                                        .when_some(shortcut, |row, shortcut| row.child(
                                            div().flex_none().ml(rems(0.5)).mr(rems(0.25))
                                                .text_size(rems(0.75)).text_color(theme.text_muted).child(shortcut)
                                        ))
                                        .when(split_copy, |row| row.child(
                                            div().flex_none().w(rems(0.0625)).h(rems(1.0))
                                                .mx(rems(0.25)).bg(theme.border)
                                        ))
                                        // Submenu arrow
                                        .when(item.has_submenu, |s| {
                                            s.child(
                                                div().id(("submenu-arrow", ix)).flex_none().h_full()
                                                    .flex().items_center()
                                                    .when(split_copy, |arrow| arrow.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                                        cx.stop_propagation();
                                                        if let Some(on_hover) = &arrow_hover {
                                                            on_hover(original_ix, crate::ui::components::popup::owner_point(window, cx, event.position), cx);
                                                        }
                                                    }))
                                                    .child(svg().path("icons/chevron-right.svg")
                                                        .size(rems(0.875)).text_color(chevron_color)),
                                            )
                                        });
                                    div().flex_col().flex_none()
                                        .when(has_separator, |group| group.child(
                                            div().h(px(separator_height)).px(rems(0.5)).flex().items_center()
                                                .child(div().w_full().h(rems(0.0625)).bg(menu_border)),
                                        ))
                                        .child(if is_dimmed { row.into_any_element() } else { crate::ui::components::popup::keyboard::item(row, key_action, submenu, Some((base_scroll_handle.clone(), ix))).start_at(initial).into_any_element() })
                                })
                                .collect::<Vec<_>>()
                    })
                    .track_scroll(&base_scroll_handle)
                    .size_full(),
                ),
            // With a header or footer, the scrollbar spans the list alone.
            ).when(framed, |list| list.children(scrollbar.take())))
            .when_some(self.footer.take(), |s, f| {
                s.child(div().mt(rems(0.125)).child(f))
            })
            .children(scrollbar)
            .on_mouse_down_out({
                let on_close = self.on_close.clone();
                let on_outside = self.on_outside.clone();
                move |event, window, cx| {
                    if let Some(on_outside) = &on_outside {
                        let point = crate::ui::components::popup::owner_point(window, cx, event.position);
                        crate::ui::components::popup::with_owner(window, cx, |window, cx| (on_outside)(point, window, cx));
                    } else {
                        crate::ui::components::popup::with_owner(window, cx, |window, cx| (on_close)(window, cx));
                    }
                }
            })
            .when_some(self.on_hover_change.clone(), |d, cb| {
                d.on_hover(move |is_hovering, _, cx| {
                    (cb)(*is_hovering, cx);
                })
            });
        crate::ui::components::popup::keyboard::integrated(keys.0, keys.1, menu)
    }
}
