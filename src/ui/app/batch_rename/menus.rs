//! The window's lists and menus, one open at a time.
use super::fields::{Side, Slot};
use super::sources::Depth;
use super::state::Filter;
use super::template::token;
use super::{labels, BatchRenameWindow};
use crate::ui::components::dropdown::{DropdownItem, IconName};
use crate::ui::components::input::TextInput;
use crate::ui::components::regex_field::{self, Syntax};
use crate::ui::format::format_size;
use crate::ui::i18n::{FluentArgs, I18nContext, Language, Message};
use gpui::*;
use oxyde_lib::commands::batch_rename::{
    Action, Condition, CounterStyle, DateFormat, Field, Missing, Numbers, Order, Part, Scope,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A press on the button of an open list closes it, and must not open it again.
const REOPEN: Duration = Duration::from_millis(300);

pub(super) struct Menu {
    pub id: SharedString,
    pub items: Vec<DropdownItem>,
    pub scroll: UniformListScrollHandle,
    /// Under the button measured under the menu's name; else at this point.
    pub position: Option<Point<Pixels>>,
}

type Change =
    std::rc::Rc<dyn Fn(&mut BatchRenameWindow, &mut Window, &mut Context<BatchRenameWindow>)>;

impl BatchRenameWindow {
    fn show_menu(
        &mut self,
        id: SharedString,
        position: Option<Point<Pixels>>,
        items: Vec<DropdownItem>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(Menu {
            id,
            items,
            scroll: UniformListScrollHandle::new(),
            position,
        });
        cx.notify();
    }

    /// Opens the list of the button `id`, or closes it.
    pub(super) fn toggle_menu(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let dismissed = self.menu_dismissed.take();
        let open = self.menu.take().is_some_and(|menu| menu.id == id);
        let closed = dismissed.is_some_and(|(last, at)| last == id && at.elapsed() < REOPEN);
        if open || closed {
            cx.notify();
            return;
        }
        let items = self.menu_items(&id, cx);
        self.show_menu(id, None, items, cx);
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            self.menu_dismissed = Some((menu.id, Instant::now()));
            cx.notify();
        }
    }

    /// An entry that changes this window.
    pub(super) fn item(
        &self,
        label: impl Into<String>,
        cx: &Context<Self>,
        change: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> DropdownItem {
        let this = cx.entity().downgrade();
        let change: Change = std::rc::Rc::new(change);
        DropdownItem::new(label, move |window, cx| {
            // A menu is a window of its own: the change belongs to the one under it.
            let change = change.clone();
            let this = this.clone();
            let owner = crate::ui::components::popup::owner(window, cx)
                .unwrap_or_else(|| window.window_handle());
            cx.defer(move |cx| {
                let _ = owner.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| change(this, window, cx));
                });
            });
        })
    }

    /// An entry of a single choice.
    fn choice(
        &self,
        label: impl Into<String>,
        chosen: bool,
        cx: &Context<Self>,
        change: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> DropdownItem {
        let item = self.item(label, cx, change);
        if chosen {
            item.icon(IconName::CheckedChoice)
        } else {
            item
        }
    }

    fn menu_items(&self, id: &str, cx: &Context<Self>) -> Vec<DropdownItem> {
        let mut words = id.split('-').skip(1);
        let name = words.next().unwrap_or_default();
        let index = words.next().and_then(|word| word.parse::<usize>().ok());
        let side = match index {
            Some(1) => Side::Otherwise,
            _ => Side::Action,
        };
        match name {
            "rule" => self.kind_items(cx),
            "add" => self.add_items(cx),
            "recipes" => self.recipe_items(cx),
            "filter" => self.filter_items(cx),
            "scope" => self.scope_items(cx),
            "rulescope" => self.rule_scope_items(cx),
            "order" => self.order_items(cx),
            "variant" => self.variant_items(cx),
            "field" => self.field_items(side, cx),
            "help" => self
                .inputs
                .get(&Slot::Search)
                .map_or_else(Vec::new, |input| {
                    regex_field::help_items(Syntax::Replace, input, &self.owner, cx)
                }),
            "format" => self.format_items(side, cx),
            "style" => self.style_items(side, cx),
            "missing" => self.missing_items(side, cx),
            "source" => self.condition_field_items(index.unwrap_or(0), cx),
            "test" => self.test_items(index.unwrap_or(0), cx),
            _ => Vec::new(),
        }
    }

    fn kind_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let items = labels::Kind::ALL.into_iter().map(|kind| {
            let label = cx.i18n().text(kind.label()).to_string();
            self.item(label, cx, move |this, window, cx| {
                this.add_rule(kind.action(), window, cx)
            })
            .icon(kind.icon())
        });
        items.collect()
    }

    fn add_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let choose = |message, icon, folders, depth| {
            let label = cx.i18n().text(message).to_string();
            self.item(label, cx, move |this, window, cx| {
                this.choose_sources(folders, depth, window, cx)
            })
            .icon(icon)
        };
        let mut items = vec![
            choose(
                Message::BatchAddFiles,
                IconName::FilePlus,
                false,
                Depth::Itself,
            ),
            choose(
                Message::BatchAddFolders,
                IconName::FolderPlus,
                true,
                Depth::Itself,
            ),
            choose(
                Message::BatchAddFolderFiles,
                IconName::Files,
                true,
                Depth::Files,
            ),
            choose(
                Message::BatchAddFolderContent,
                IconName::FolderInput,
                true,
                Depth::Everything,
            ),
        ];
        if !self.paths.is_empty() {
            let label = cx.i18n().text(Message::BatchClear).to_string();
            items.push(DropdownItem::separator());
            items.push(
                self.item(label, cx, |this, _, cx| this.ask_clear(cx))
                    .icon(IconName::X),
            );
        }
        items
    }

    fn filter_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let mut items = Vec::new();
        for filter in Filter::ALL {
            let count = self.count(filter);
            let rare = matches!(filter, Filter::Fallback | Filter::Adapted | Filter::Manual);
            if rare && count == 0 {
                continue;
            }
            let label = cx.i18n().text(filter.label()).to_string();
            let chosen = self.filter == filter;
            let mut item = self.choice(label, chosen, cx, move |this, _, cx| {
                this.set_filter(filter, cx)
            });
            item.badge = Some(self.number(count, cx));
            item.is_dimmed = count == 0 && filter != Filter::All;
            items.push(item);
        }
        items
    }

    pub(super) fn number(&self, count: usize, cx: &App) -> String {
        crate::ui::format::format_number(count as u64, cx.i18n().language())
    }

    fn scope_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let scopes = [Scope::Stem, Scope::LastStem, Scope::Full, Scope::Extension];
        let items = scopes.into_iter().map(|scope| {
            let label = cx.i18n().text(labels::scope(scope)).to_string();
            let chosen = self.recipe.scope == scope;
            self.choice(label, chosen, cx, move |this, _, cx| {
                this.recipe.scope = scope;
                this.refresh(cx);
            })
        });
        items.collect()
    }

    /// The part the open rule works on: the options' one, or its own.
    fn rule_scope_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(current) = self.rule().map(|rule| rule.scope) else {
            return Vec::new();
        };
        let scopes = [Scope::Stem, Scope::LastStem, Scope::Full, Scope::Extension];
        let choices = std::iter::once(None).chain(scopes.map(Some));
        let mut items = Vec::new();
        for choice in choices {
            let label = labels::rule_scope(choice, Some(self.recipe.scope), cx.i18n());
            items.push(
                self.choice(label, choice == current, cx, move |this, _, cx| {
                    if let Some(rule) = this.rule_mut() {
                        rule.scope = choice;
                    }
                    this.refresh(cx);
                }),
            );
            if choice.is_none() {
                items.push(DropdownItem::separator());
            }
        }
        items
    }

    fn order_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let orders = [
            Order::List,
            Order::Name,
            Order::Modified,
            Order::Taken,
            Order::Created,
            Order::Size,
            Order::Track,
        ];
        let items = orders.into_iter().map(|order| {
            let label = cx.i18n().text(labels::order(order)).to_string();
            let chosen = self.recipe.numbering.order == order;
            self.choice(label, chosen, cx, move |this, _, cx| {
                this.recipe.numbering.order = order;
                this.refresh(cx);
            })
        });
        items.collect()
    }

    /// The places of an added text, the removals or the cases.
    fn variant_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(action) = self.rule().map(|rule| &rule.action) else {
            return Vec::new();
        };
        let actions = match labels::Kind::of(action) {
            labels::Kind::Case => labels::CASES.to_vec(),
            labels::Kind::Remove => labels::removals(action).to_vec(),
            labels::Kind::Pad => {
                let width = match action {
                    Action::PadNumbers { width, .. } => *width,
                    _ => 3,
                };
                [Numbers::All, Numbers::First, Numbers::Last]
                    .map(|which| Action::PadNumbers { width, which })
                    .to_vec()
            }
            _ => {
                let parts = action.template().cloned().unwrap_or_default();
                let position = match action {
                    Action::Insert { position, .. } | Action::InsertFromEnd { position, .. } => {
                        *position
                    }
                    _ => 1,
                };
                vec![
                    Action::Prefix(parts.clone()),
                    Action::Suffix(parts.clone()),
                    Action::Insert {
                        position,
                        text: parts.clone(),
                    },
                    Action::InsertFromEnd {
                        position,
                        text: parts,
                    },
                ]
            }
        };
        let items = actions.into_iter().map(|choice| {
            let label = cx.i18n().text(labels::variant(&choice)).to_string();
            let chosen = match (&choice, action) {
                (Action::PadNumbers { which, .. }, Action::PadNumbers { which: shown, .. }) => {
                    which == shown
                }
                _ => std::mem::discriminant(&choice) == std::mem::discriminant(action),
            };
            self.choice(label, chosen, cx, move |this, window, cx| {
                if let Some(rule) = this.rule_mut() {
                    rule.action = choice.clone();
                }
                this.rule_changed(window, cx);
            })
        });
        items.collect()
    }

    /// Opens or closes a family of fields in the menu shown, which stays where it is.
    fn family_item(&self, family: usize, open: bool, cx: &Context<Self>) -> DropdownItem {
        let label = cx.i18n().text(labels::FAMILIES[family].0).to_string();
        self.item(label, cx, move |this, _, cx| {
            this.families[family] = Some(!open);
            if let Some(id) = this.menu.as_ref().map(|menu| menu.id.clone()) {
                let items = this.menu_items(&id, cx);
                if let Some(menu) = &mut this.menu {
                    menu.items = items;
                }
            }
            cx.notify();
        })
        .icon(if open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        })
        .stay_open(true)
    }

    /// The families open in a menu of fields: those of the files listed and of the
    /// `current` field, unless the user chose otherwise.
    fn open_families(&self, current: Option<Field>) -> [bool; 4] {
        let extensions = self
            .paths
            .iter()
            .filter_map(|path| path.extension()?.to_str());
        let mut open = labels::families_of(extensions);
        for (family, open) in open.iter_mut().enumerate() {
            let shown = current.is_some_and(|field| labels::FAMILIES[family].1.contains(&field));
            *open = self.families[family].unwrap_or(*open || shown);
        }
        open
    }

    fn insertion(&self, label: String, text: String, slot: Slot) -> DropdownItem {
        regex_field::insertion(label, text, self.inputs.get(&slot).cloned())
    }

    /// The values a template can write, with those of the cursor's file.
    fn field_items(&self, side: Side, cx: &Context<Self>) -> Vec<DropdownItem> {
        let i18n = cx.i18n();
        let slot = Slot::Template(side);
        let mut items = Vec::new();
        for message in [
            Message::BatchPrevious,
            Message::BatchCounter,
            Message::BatchToday,
        ] {
            let label = i18n.text(message).to_string();
            let text = token(&label);
            let mut item = self.insertion(label, text, slot);
            if message == Message::BatchToday {
                item.badge = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
            }
            items.push(item);
        }
        let captures = match self.rule().map(|rule| &rule.action) {
            Some(Action::Replace {
                search,
                regex: true,
                ..
            }) if side == Side::Action => regex::Regex::new(search).ok(),
            _ => None,
        };
        let captures = captures.iter().flat_map(|pattern| pattern.capture_names());
        for (index, name) in captures.enumerate().skip(1) {
            let text = match name {
                Some(name) => format!("${{{name}}}"),
                None => format!("${index}"),
            };
            items.push(self.insertion(text.clone(), text, slot));
        }
        items.push(DropdownItem::separator());
        for (family, open) in self.open_families(None).into_iter().enumerate() {
            items.push(self.family_item(family, open, cx));
            let fields = labels::FAMILIES[family].1.iter();
            for field in fields.filter(|_| open) {
                let label = i18n.text(labels::field(*field)).to_string();
                let text = token(&label);
                let mut item = self.insertion(label, text, slot);
                item.badge = self.example(*field, i18n.language());
                items.push(item);
            }
        }
        items
    }

    /// The field of the cursor's file, short enough for a menu.
    fn example(&self, field: Field, language: Language) -> Option<String> {
        let path = self.sample.0.as_deref();
        let text = |part: Option<&std::ffi::OsStr>| Some(part?.to_string_lossy().into_owned());
        let read = self.sample.1.get(&field);
        let value = match field {
            Field::Stem => text(path?.file_stem())?,
            Field::Extension => text(path?.extension())?,
            Field::Size => format_size(read?.parse().ok()?, false, true, language),
            _ if field.is_date() => DateFormat::Iso.render(read?)?,
            _ => read?.clone(),
        };
        let short: String = value.chars().take(24).collect();
        Some(if short.len() < value.len() {
            format!("{short}…")
        } else {
            short
        })
    }

    fn format_items(&self, side: Side, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(Part::Date { format, .. }) = self.shown_value(side) else {
            return Vec::new();
        };
        let custom = format!("{}…", cx.i18n().text(Message::BatchCustomFormat));
        let choices = DateFormat::ALL
            .into_iter()
            .map(|choice| (labels::format(choice), choice));
        let choices: Vec<_> = choices.chain([(custom, DateFormat::Custom)]).collect();
        let mut items = Vec::new();
        for (label, choice) in choices {
            if choice == DateFormat::Custom {
                items.push(DropdownItem::separator());
            }
            let chosen = choice == *format;
            items.push(self.choice(label, chosen, cx, move |this, window, cx| {
                this.change_value(side, |part| {
                    if let Part::Date {
                        format, pattern, ..
                    } = part
                    {
                        // A custom format starts from the one it replaces.
                        if choice == DateFormat::Custom && pattern.is_empty() {
                            *pattern = format.pattern().to_owned();
                        }
                        *format = choice;
                    }
                });
                this.sync_fields(window, cx);
                this.refresh(cx);
            }));
        }
        items
    }

    fn style_items(&self, side: Side, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(Part::Counter { style, .. }) = self.shown_value(side) else {
            return Vec::new();
        };
        let styles = [
            CounterStyle::Digits,
            CounterStyle::Lower,
            CounterStyle::Upper,
        ];
        let items = styles.into_iter().map(|choice| {
            let chosen = choice == *style;
            self.choice(
                labels::style(choice),
                chosen,
                cx,
                move |this, window, cx| {
                    this.change_value(side, |part| {
                        if let Part::Counter { style, start, .. } = part {
                            *style = choice;
                            if !choice.is_digits() {
                                *start = (*start).max(1);
                            }
                        }
                    });
                    this.sync_fields(window, cx);
                    this.refresh(cx);
                },
            )
        });
        items.collect()
    }

    fn missing_items(&self, side: Side, cx: &Context<Self>) -> Vec<DropdownItem> {
        let (field, current) = match self.shown_value(side) {
            Some(Part::Date { field, missing, .. } | Part::Value { field, missing }) => {
                (*field, missing)
            }
            _ => return Vec::new(),
        };
        // Another date replaces a date; a name or a folder replaces a text.
        let others: &[Field] = if field.is_date() {
            &[Field::Taken, Field::Modified, Field::Created, Field::Today]
        } else {
            &[
                Field::Stem,
                Field::Parent,
                Field::Title,
                Field::Artist,
                Field::AlbumArtist,
                Field::Author,
            ]
        };
        let fixed = match current {
            Missing::Literal(text) => text.clone(),
            _ => String::new(),
        };
        let mut choices = vec![Missing::Error, Missing::SkipRule, Missing::Literal(fixed)];
        let others = others.iter().filter(|other| **other != field);
        choices.extend(others.map(|other| Missing::Use(*other)));
        if matches!(current, Missing::Use(other) if !choices.contains(&Missing::Use(*other))) {
            choices.push(current.clone());
        }
        let items = choices.into_iter().map(|choice| {
            let chosen = choice == *current;
            let label = labels::missing(&choice, cx.i18n());
            self.choice(label, chosen, cx, move |this, window, cx| {
                this.change_value(side, |part| {
                    if let Part::Date { missing, .. } | Part::Value { missing, .. } = part {
                        *missing = choice.clone();
                    }
                });
                this.sync_fields(window, cx);
                this.refresh(cx);
            })
        });
        items.collect()
    }

    fn condition_field_items(&self, index: usize, cx: &Context<Self>) -> Vec<DropdownItem> {
        let condition = self.rule().and_then(|rule| rule.conditions.get(index));
        let Some(current) = condition.map(|condition| condition.field) else {
            return Vec::new();
        };
        let pick = |field: Field| {
            let label = cx.i18n().text(labels::field(field)).to_string();
            self.choice(label, field == current, cx, move |this, window, cx| {
                this.change_condition(index, window, cx, |condition| {
                    let tests = labels::tests(field);
                    let same = tests.iter().find(|test| {
                        std::mem::discriminant(*test) == std::mem::discriminant(&condition.test)
                    });
                    let test = match same {
                        Some(_) => condition.test.clone(),
                        None => tests[0].clone(),
                    };
                    *condition = Condition { field, test };
                });
            })
        };
        // Whether an entry is a file or a folder is tested, never written: no family has it.
        let mut items = vec![pick(Field::Kind), DropdownItem::separator()];
        for (family, open) in self.open_families(Some(current)).into_iter().enumerate() {
            let fields = labels::FAMILIES[family].1;
            items.push(self.family_item(family, open, cx));
            items.extend(fields.iter().copied().filter(|_| open).map(pick));
        }
        items
    }

    fn test_items(&self, index: usize, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(condition) = self.rule().and_then(|rule| rule.conditions.get(index)) else {
            return Vec::new();
        };
        let typed = labels::operand(&condition.test, condition.field).unwrap_or_default();
        let field = condition.field;
        let items = labels::tests(field).into_iter().map(|test| {
            let label = cx.i18n().text(labels::test(&test)).to_string();
            let chosen = std::mem::discriminant(&test) == std::mem::discriminant(&condition.test);
            let test = labels::with_operand(&test, field, &typed);
            self.choice(label, chosen, cx, move |this, window, cx| {
                this.change_condition(index, window, cx, |condition| {
                    condition.test = test.clone();
                });
            })
        });
        items.collect()
    }

    /// The actions on a row, or on the selection holding it.
    pub(super) fn open_row_menu(
        &mut self,
        row: usize,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.publishing.is_some() {
            return;
        }
        let rows = self.targets(row);
        let i18n = cx.i18n();
        let manual = rows
            .iter()
            .any(|row| self.evaluation.rows.get(*row).is_some_and(|row| row.manual));
        let included = rows.iter().all(|row| self.is_included(*row));
        let label = |message| i18n.text(message).to_string();
        let mut items = vec![self
            .item(label(Message::BatchCorrect), cx, move |this, window, cx| {
                this.edit_name(row, window, cx)
            })
            .icon(IconName::Pencil)];
        if manual {
            let rows = rows.clone();
            let recompute = label(Message::BatchRecompute);
            items.push(
                self.item(recompute, cx, move |this, _, cx| this.recompute(&rows, cx))
                    .icon(IconName::Restore),
            );
        }
        let steps = label(Message::BatchSteps);
        items.push(
            self.item(steps, cx, move |this, _, cx| {
                this.steps_shown = true;
                this.point_at(row, cx);
            })
            .icon(IconName::ListOrdered),
        );
        let folders = rows.iter().filter(|row| {
            let state = self.evaluation.rows.get(**row);
            state.is_some_and(|state| state.directory)
        });
        let folders: Vec<PathBuf> = folders
            .filter_map(|row| self.paths.get(*row).cloned())
            .collect();
        if !folders.is_empty() {
            let mut args = FluentArgs::new();
            args.set("count", folders.len() as i64);
            let add = i18n.text_with_args(Message::BatchAddContent, &args);
            items.push(
                self.item(add.to_string(), cx, move |this, _, cx| {
                    this.add(folders.clone(), Depth::Content, cx)
                })
                .icon(IconName::FolderInput),
            );
        }
        items.push(DropdownItem::separator());
        let check = label(if included {
            Message::BatchUncheck
        } else {
            Message::BatchCheck
        });
        let targets = rows.clone();
        items.push(
            self.item(check, cx, move |this, _, cx| {
                this.include(&targets, !included, cx)
            })
            .icon(IconName::Checkbox(included)),
        );
        let remove = label(Message::BatchRemove);
        items.push(
            self.item(remove, cx, move |this, _, cx| this.remove(&rows, cx))
                .icon(IconName::X),
        );
        // A list of names, for the rows selected or all those shown.
        items.push(DropdownItem::separator());
        let pasted = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .is_some();
        let (copy, paste, import) = (
            label(Message::BatchCopyNames),
            label(Message::BatchPasteNames),
            label(Message::BatchImportNames),
        );
        items.push(
            self.item(copy, cx, |this, _, cx| this.copy_names(cx))
                .icon(IconName::Copy),
        );
        let mut paste = self
            .item(paste, cx, |this, _, cx| this.paste_names(cx))
            .icon(IconName::ClipboardPaste);
        paste.is_dimmed = !pasted;
        items.push(paste);
        items.push(
            self.item(import, cx, |this, window, cx| this.import_names(window, cx))
                .icon(IconName::FileInput),
        );
        // At the pointer, or under the row for the Menu key.
        let place = position.or_else(|| {
            let shown = self.visible.iter().position(|shown| *shown == row)?;
            let scroll = self.list_scroll.0.borrow();
            let top = scroll.base_handle.bounds().top() + scroll.base_handle.offset().y;
            let height = crate::ui::scale::rem_pixels(super::table::ROW);
            Some(point(
                self.names.get().left(),
                top + height * (shown + 1) as f32,
            ))
        });
        self.show_menu("batch-row".into(), place, items, cx);
    }

    /// Cut, Copy, Paste and Select all, on a field of the window.
    pub(super) fn open_text_menu(
        &mut self,
        input: Entity<TextInput>,
        selected: bool,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let clipboard = cx.read_from_clipboard();
        let can_paste = clipboard.and_then(|item| item.text()).is_some();
        let mut items = Vec::new();
        for (message, icon, enabled) in [
            (Message::Cut, IconName::Scissors, selected),
            (Message::Copy, IconName::Copy, selected),
            (Message::Paste, IconName::ClipboardPaste, can_paste),
            (Message::SelectAll, IconName::SquaresUnite, true),
        ] {
            if message == Message::SelectAll {
                items.push(DropdownItem::separator());
            }
            let input = input.clone();
            let label = cx.i18n().text(message).to_string();
            let mut item = DropdownItem::new(label, move |window, cx| {
                input.update(cx, |input, cx| match message {
                    Message::Cut => input.cut_selected_text(window, cx),
                    Message::Copy => input.copy_selected_text(cx),
                    Message::Paste => input.paste_from_clipboard(window, cx),
                    _ => input.select_all_text(cx),
                });
            });
            item.icon = Some(icon);
            item.is_dimmed = !enabled;
            items.push(item);
        }
        self.show_menu("batch-text".into(), Some(position), items, cx);
    }

    /// Draws the open menu: a window of its own, or within this one where none can be.
    pub(super) fn render_menu(
        &self,
        root: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use crate::ui::components::{popup, select_menu};
        let Some(menu) = &self.menu else {
            return root;
        };
        let button = self.anchors.borrow().get(&menu.id).copied();
        let button = button.filter(|_| menu.position.is_none());
        let scroll = menu.scroll.clone();
        let width = button.map(|bounds| select_menu::list_width(bounds.size.width));
        let this = cx.entity();
        if popup::supported(window, cx) {
            let anchor = match button {
                Some(bounds) => popup::PopupAnchor::element(bounds),
                None => popup::PopupAnchor::point(menu.position.unwrap_or_default(), false),
            };
            popup::text_menu(
                menu.id.clone(),
                anchor,
                this.clone(),
                this,
                menu.items.clone(),
                scroll.clone(),
                width.map(|width| width.as_f32()),
                window,
                cx,
                move |view: &Self| {
                    let menu = view.menu.as_ref();
                    menu.is_some_and(|menu| std::rc::Rc::ptr_eq(&menu.scroll.0, &scroll.0))
                },
                |view, _, cx| view.close_menu(cx),
            );
            return root;
        }
        let width = width.unwrap_or(crate::ui::scale::rem_pixels(rems(15.0)));
        let shown = crate::ui::components::client_decorations::content_bounds(window);
        let origin = match button {
            Some(bounds) => select_menu::list_origin(bounds),
            None => menu.position.unwrap_or_default(),
        };
        let most = shown.size.height.min(px(crate::ui::scale::logical(480.0)));
        let place = anchored().position(origin).snap_to_window();
        root.child(deferred(place.child(
            crate::ui::components::dropdown::GenericDropdown {
                id: menu.id.clone().into(),
                items: menu.items.clone(),
                reserve_icon_space: true,
                is_context_menu: true,
                shortcuts: false,
                scroll_handle: scroll,
                h_app: this.clone(),
                on_drag: std::rc::Rc::new(|_, _, _, _, _| {}),
                on_close: std::rc::Rc::new(move |_, cx| {
                    this.update(cx, |this, cx| this.close_menu(cx));
                }),
                on_outside: None,
                is_dragging: false,
                width: None,
                min_width: Some(width.as_f32()),
                max_height: most.as_f32(),
                header: None,
                footer: None,
                on_item_hover: None,
                on_width_calculated: None,
                on_hover_change: None,
            },
        )))
    }
}
