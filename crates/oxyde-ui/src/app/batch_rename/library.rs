//! Saved recipes, those read from files, and the files and folders chosen for the list.
use super::banner::Banner;
use super::sources::Depth;
use super::{labels, BatchRenameWindow};
use crate::components::dropdown::{DropdownItem, IconName};
use crate::components::input::{InputAppearance, TextInputOptions};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_fs::commands::batch_rename::{
    Action, DateFormat, Draft, Field, Missing, Order, Part, Recipe, Rule, SavedRecipe,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A little over what a recipe may weigh: the rest is not read.
pub(super) const MAX_FILE: u64 = 2 * 1024 * 1024;

/// What the window opens with: one rule, which changes nothing yet.
pub(super) fn blank() -> Recipe {
    Recipe::new(vec![Rule::new(labels::Kind::Replace.action())])
}

/// What a reset takes away, to put it back.
pub(super) struct Composed {
    recipe: Recipe,
    name: Option<String>,
    excluded: HashSet<PathBuf>,
    manual: HashMap<PathBuf, String>,
    number_duplicates: bool,
}

/// `07 Title`, in the order of the tracks.
fn album() -> Recipe {
    let value = |field| Part::Value {
        field,
        missing: Missing::Error,
    };
    let parts = vec![
        value(Field::Track),
        Part::Text(" - ".into()),
        value(Field::Title),
    ];
    let mut recipe = Recipe::new(vec![Rule::new(Action::Compose(parts))]);
    recipe.numbering.order = Order::Track;
    recipe
}

impl BatchRenameWindow {
    fn saved(&self, cx: &App) -> Vec<SavedRecipe> {
        let owner = self.owner.upgrade();
        owner.map_or_else(Vec::new, |owner| {
            owner.read(cx).config.rename_recipes.clone()
        })
    }

    fn save_recipes(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<SavedRecipe>)) {
        let _ = self.owner.update(cx, |owner, cx| {
            change(&mut owner.config.rename_recipes);
            owner.save_preferences(cx);
        });
    }

    pub(super) fn recipe_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let text = |message| cx.i18n().text(message).to_string();
        // The recipe in use shows a check in place of its icon.
        let load = |label: String, icon: IconName, recipe: Recipe, name: Option<String>| {
            let chosen = name.is_some() && name == self.recipe_name;
            let item = self.item(label, cx, move |this, window, cx| {
                this.load(recipe.clone(), name.clone(), window, cx);
            });
            item.icon(if chosen {
                IconName::CheckedChoice
            } else {
                icon
            })
        };
        let photos = Recipe::photos_by_date(String::new(), DateFormat::Iso, Missing::Error);
        let mut items = vec![
            load(
                text(Message::BatchNewRecipe),
                IconName::FilePlus,
                blank(),
                None,
            ),
            DropdownItem::separator(),
            load(text(Message::BatchPhoto), IconName::Picture, photos, None),
            load(text(Message::BatchAudio), IconName::Music, album(), None),
        ];
        let saved = self.saved(cx);
        if !saved.is_empty() {
            items.push(DropdownItem::separator());
        }
        for recipe in saved {
            let name = recipe.name.clone();
            items.push(load(
                recipe.name,
                IconName::Layers,
                recipe.recipe,
                Some(name),
            ));
        }
        items.push(DropdownItem::separator());
        let named = self.recipe_name.clone().map(|name| {
            let mut args = crate::i18n::FluentArgs::new();
            args.set("name", name.clone());
            let save = cx.i18n().text_with_args(Message::BatchSave, &args);
            let delete = cx.i18n().text_with_args(Message::BatchDelete, &args);
            (name, save.to_string(), delete.to_string())
        });
        if let Some((name, save, _)) = named.clone() {
            items.push(
                self.item(save, cx, move |this, _, cx| this.store(name.clone(), cx))
                    .icon(IconName::Save),
            );
        }
        items.push(
            self.item(text(Message::BatchSaveAs), cx, |this, window, cx| {
                this.ask_name(window, cx)
            })
            .icon(IconName::SavePlus),
        );
        if let Some((name, _, delete)) = named {
            items.push(
                self.item(delete, cx, move |this, _, cx| {
                    let name = name.clone();
                    this.save_recipes(cx, |recipes| {
                        recipes.retain(|recipe| recipe.name != name);
                    });
                    this.recipe_name = None;
                    cx.notify();
                })
                .icon(IconName::Trash),
            );
        }
        items.push(DropdownItem::separator());
        items.push(
            self.item(text(Message::BatchImport), cx, |this, window, cx| {
                this.import(window, cx)
            })
            .icon(IconName::FileInput),
        );
        items.push(
            self.item(text(Message::BatchExport), cx, |this, window, cx| {
                this.export(window, cx)
            })
            .icon(IconName::FileOutput),
        );
        items
    }

    /// Something other than the list itself was chosen or typed.
    pub(super) fn can_reset(&self) -> bool {
        let edited = !self.excluded.is_empty() || !self.manual.is_empty();
        let composed = self.recipe != blank() || self.recipe_name.is_some();
        self.publishing.is_none() && (edited || composed || self.number_duplicates)
    }

    /// Keeps the rules and options for the next window, where they differ from a new one's.
    pub(super) fn keep_draft(&self, cx: &mut Context<Self>) {
        let draft = (self.recipe != blank()
            || self.recipe_name.is_some()
            || self.number_duplicates)
            .then(|| Draft {
                recipe: self.recipe.clone(),
                name: self.recipe_name.clone(),
                number_duplicates: self.number_duplicates,
            });
        let _ = self.owner.update(cx, |owner, cx| {
            if owner.config.rename_draft != draft {
                owner.config.rename_draft = draft;
                owner.save_preferences(cx);
            }
        });
    }

    /// Back to the window as it opens, with its list. The banner can put everything back.
    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_reset() {
            return;
        }
        let composed = Composed {
            recipe: self.recipe.clone(),
            name: self.recipe_name.clone(),
            excluded: std::mem::take(&mut self.excluded),
            manual: std::mem::take(&mut self.manual),
            number_duplicates: std::mem::take(&mut self.number_duplicates),
        };
        self.editing = None;
        self.naming = None;
        self.load(blank(), None, window, cx);
        self.banner = Some(Banner::Reset(Box::new(composed)));
        window.focus(&self.focus, cx);
    }

    pub(super) fn undo_reset(
        &mut self,
        composed: Composed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.excluded = composed.excluded;
        self.manual = composed.manual;
        self.number_duplicates = composed.number_duplicates;
        self.load(composed.recipe, composed.name, window, cx);
    }

    fn load(
        &mut self,
        recipe: Recipe,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.publishing.is_some() {
            return;
        }
        self.recipe = recipe;
        self.recipe_name = name;
        self.proposed_name.clear();
        // One rule shows its settings at once; several show their list.
        let open = (self.recipe.rules.len() == 1).then_some(0);
        self.unfold(open, window, cx);
        self.refresh(cx);
    }

    /// Asks the name to save under, over the rules.
    fn ask_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.recipe_name.clone();
        let name = name.unwrap_or_else(|| self.proposed_name.clone());
        let selection = 0..name.len();
        let options = TextInputOptions {
            appearance: InputAppearance::Inline,
            initial_selection: Some(selection),
            ..Default::default()
        };
        let input = self.submitted_field(
            name,
            options,
            window,
            cx,
            |this, _, _, cx| {
                // The question was about the name before this edit.
                if matches!(this.banner, Some(Banner::Replace(_))) {
                    this.banner = None;
                }
                cx.notify();
            },
            |this, window, cx| this.save_named(window, cx),
        );
        let placeholder = cx.i18n().text(Message::BatchRecipeName);
        input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        let focus = input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        self.naming = Some(input);
        cx.notify();
    }

    /// Saves under the name typed, asking first when a recipe has it.
    pub(super) fn save_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.naming else {
            return;
        };
        let name = input.read(cx).content().trim().to_owned();
        if name.is_empty() {
            input.update(cx, |input, cx| input.mark_invalid(cx));
            return;
        }
        if self.saved(cx).iter().any(|recipe| recipe.name == name) {
            // The field stays open, for another name. The keyboard starts on Cancel.
            self.banner = Some(Banner::Replace(name));
            window.focus(&self.banner_focus[0], cx);
            cx.notify();
            return;
        }
        self.stop_naming(window, cx);
        self.store(name, cx);
    }

    /// Closes the name's field, with the question about it.
    pub(super) fn stop_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = None;
        if matches!(self.banner, Some(Banner::Replace(_))) {
            self.banner = None;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Leaves the saved recipe as it is, and goes back to the name.
    pub(super) fn keep_recipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.banner = None;
        let field = self.naming.as_ref();
        let focus = field.map_or(self.focus.clone(), |input| {
            input.read(cx).focus_handle.clone()
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn replace_recipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Banner::Replace(name)) = self.banner.take() {
            self.stop_naming(window, cx);
            self.store(name, cx);
        }
    }

    /// Saves under `name`, in the place of a recipe of that name.
    fn store(&mut self, name: String, cx: &mut Context<Self>) {
        let saved = SavedRecipe {
            name: name.clone(),
            recipe: self.recipe.clone(),
        };
        self.save_recipes(cx, |recipes| {
            match recipes.iter_mut().find(|recipe| recipe.name == name) {
                Some(recipe) => *recipe = saved,
                None => {
                    recipes.push(saved);
                    recipes.sort_by(|a, b| oxyde_core::utils::compare_natural(&a.name, &b.name));
                }
            }
        });
        self.recipe_name = Some(name);
        cx.notify();
    }

    /// Where a chooser starts: the folder of the list, else the panel's.
    pub(super) fn start(&self, cx: &App) -> PathBuf {
        let listed = self.paths.first().and_then(|path| path.parent());
        if let Some(folder) = listed {
            return folder.to_path_buf();
        }
        let shown = self.owner.upgrade().and_then(|owner| {
            let state = &owner.read(cx).state;
            let pane = state.find_pane(&state.active_pane_id)?;
            let path = oxyde_core::utils::path_text::decode(&pane.active_tab().path);
            path.is_absolute().then_some(path)
        });
        shown.unwrap_or_else(|| crate::workspace::WorkspaceState::home_location().into())
    }

    pub(super) fn choose_sources(
        &mut self,
        folders: bool,
        depth: Depth,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let title = cx.i18n().text(match (folders, depth) {
            (false, _) => Message::BatchAddFiles,
            (true, Depth::Itself) => Message::BatchAddFolders,
            (true, Depth::Files) => Message::BatchAddFolderFiles,
            (true, Depth::Everything | Depth::Content) => Message::BatchAddFolderContent,
        });
        let title = title.trim_end_matches('…').to_owned();
        let accept = cx.i18n().text(Message::BatchAdd).to_string();
        let start = self.start(cx);
        let this = cx.entity().downgrade();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_entries(
                title,
                accept,
                start,
                folders,
                window,
                cx,
                move |_, paths, cx| {
                    let _ = this.update(cx, |this, cx| this.add(paths, depth, cx));
                },
            );
        });
    }

    fn import(&mut self, window: &Window, cx: &mut Context<Self>) {
        use crate::platform::{FileTypeFilter, FileTypePattern};
        let title = cx.i18n().text(Message::BatchImportTitle).to_string();
        let accept = cx.i18n().text(Message::BatchImportAccept).to_string();
        let filters = vec![FileTypeFilter {
            name: "JSON".into(),
            patterns: vec![FileTypePattern::Glob("*.json".into())],
        }];
        let start = self.start(cx);
        let this = cx.entity().downgrade();
        let handle = window.window_handle();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_file(
                title,
                accept,
                start,
                filters,
                window,
                cx,
                move |_, path, cx| {
                    let _ = this.update(cx, |this, cx| this.read_recipe(path, handle, cx));
                },
            );
        });
    }

    fn read_recipe(&mut self, path: PathBuf, window: AnyWindowHandle, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let name = name.into_owned();
            let read = async move {
                use std::io::Read;
                let mut bytes = Vec::new();
                let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
                let read = file.take(MAX_FILE).read_to_end(&mut bytes);
                read.map_err(|error| error.to_string())?;
                Recipe::from_json(&bytes).map_err(|error| error.to_string())
            };
            let result = cx.background_spawn(read).await;
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| match result {
                    Ok(recipe) => {
                        this.banner = None;
                        this.load(recipe, None, window, cx);
                        // Kept only if the user saves it, under the file's name at first.
                        this.proposed_name = name;
                    }
                    Err(error) => {
                        this.banner = Some(Banner::Unread(error));
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn export(&mut self, window: &Window, cx: &mut Context<Self>) {
        let json = match self.recipe.to_json() {
            Ok(json) => json,
            Err(error) => {
                self.banner = Some(Banner::Unsaved(error.to_string()));
                cx.notify();
                return;
            }
        };
        let title = cx.i18n().text(Message::BatchExportTitle).to_string();
        let accept = cx.i18n().text(Message::BatchExportAccept).to_string();
        let name = self.recipe_name.clone();
        let name = name.unwrap_or_else(|| cx.i18n().text(Message::BatchRecipe).to_string());
        let name = format!("{name}.json");
        let start = self.start(cx);
        let this = cx.entity().downgrade();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_destination(
                title,
                accept,
                start,
                name,
                window,
                cx,
                move |_, path, cx| {
                    let _ = this.update(cx, |_, cx| Self::write_recipe(path, json, cx));
                },
            );
        });
    }

    /// Writes beside the destination, then takes its place: the chooser asked already.
    fn write_recipe(mut path: PathBuf, json: Vec<u8>, cx: &mut Context<Self>) {
        if path.extension().is_none() {
            path.set_extension("json");
        }
        cx.spawn(async move |this, cx| {
            let write = async move { write_beside(&path, &json) };
            if let Err(error) = cx.background_spawn(write).await {
                let _ = this.update(cx, |this, cx| {
                    this.banner = Some(Banner::Unsaved(error.to_string()));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

/// Writes a new file, then gives it the name `path`, whose permissions it takes: a temporary
/// file is otherwise its owner's alone.
fn write_beside(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::PermissionsExt;
        // The umask applies, as for any new file.
        tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o666))
            .tempfile_in(folder)?
    };
    #[cfg(not(unix))]
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut file, bytes)?;
    #[cfg(unix)]
    if let Ok(replaced) = std::fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        let mode = replaced.permissions().mode() & 0o777;
        // A disk without permissions of its own refuses them.
        let _ = file
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(mode));
    }
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(all(test, unix))]
#[path = "tests/library.rs"]
mod tests;
