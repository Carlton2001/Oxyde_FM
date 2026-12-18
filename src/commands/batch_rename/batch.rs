//! The preview of a whole list: its names, what is wrong with each of them and the changes
//! that would be made. Runs off the UI thread; nothing is written.
use super::execution::{number_duplicates, prepare, single, Refusal, Unit};
use super::{
    changes_extension, check_name, links, read_media, Change, Conflict, Counts, Field, Item, Media,
    Numbering, Order, Part, Plan, Problem, Recipe, RecipeError, Source, Step,
};
use crate::utils::compare_natural;
use std::{
    borrow::Cow,
    cmp::Ordering as Compare,
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, PoisonError,
    },
};

/// Files opened, or workers run, at the same time.
const READERS: usize = 4;

/// Shared with the window: how far a reading or a rename is, and whether to stop.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
    cancel: AtomicBool,
}

impl Progress {
    pub(super) fn start(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    pub(super) fn advance(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// `None` until something is counted.
    pub fn counts(&self) -> Option<(usize, usize)> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| (self.done.load(Ordering::Relaxed), total))
    }
}

/// What the window asks to preview. Rows are named by their path.
#[derive(Clone, Debug)]
pub struct Request {
    pub paths: Arc<Vec<PathBuf>>,
    pub recipe: Recipe,
    pub excluded: HashSet<PathBuf>,
    /// Names typed by hand, which the rules no longer change.
    pub manual: HashMap<PathBuf, String>,
    pub number_duplicates: bool,
    /// Landscape, portrait and square as written in names.
    pub orientation: [String; 3],
    /// The row whose fields are shown as examples.
    pub sample: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowProblem {
    /// The entry cannot be opened or identified.
    Unreadable(String),
    /// The file has no such field.
    Missing(Field),
    /// No field can be read in this kind of file.
    Unsupported(Field),
    /// Reading the file's fields failed.
    Failed(Field, String),
    Name(Problem),
    /// The name typed for a linked file lacks this end, which is its own.
    Suffix(String),
    /// Another row, given here, gets the same name.
    Duplicate(usize),
    Occupied,
    CaseOnly,
    Cycle,
    /// No longer in its folder under this name.
    Vanished,
    Folder(String),
    /// Its folder's file system cannot rename without risking to replace a file.
    Unprotected,
}

#[derive(Clone, Debug, Default)]
pub struct RowResult {
    /// The name proposed, or the current one while there is none.
    pub name: String,
    pub directory: bool,
    pub included: bool,
    pub changed: bool,
    pub extension_changed: bool,
    pub manual: bool,
    pub adapted: bool,
    pub substitutions: Vec<(Field, Field)>,
    pub problem: Option<RowProblem>,
    /// The first row of its linked files.
    pub group: Option<usize>,
}

#[derive(Debug, Default)]
pub struct Evaluation {
    pub rows: Vec<RowResult>,
    /// Empty while a row has a problem.
    pub changes: Vec<Change>,
    pub recipe_error: Option<RecipeError>,
    /// Groups of files sharing a name, linked or not.
    pub groups: usize,
    /// How many of the checked rows have each field the recipe reads.
    pub coverage: BTreeMap<Field, usize>,
    /// The fields of the request's sample.
    pub sample: BTreeMap<Field, String>,
    /// The leading row of each row, and the counters it started from.
    traces: Vec<Option<(usize, Counts)>>,
}

impl Evaluation {
    pub fn changed(&self) -> usize {
        self.rows.iter().filter(|row| row.changed).count()
    }
}

#[derive(Clone)]
struct Entry {
    source: Arc<Source>,
    media: Option<Arc<Media>>,
}

/// Entries already opened and fields already read: an edit of the rules reads nothing
/// again, and a reading that was stopped goes on from where it was.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<PathBuf, Entry>>);

impl Cache {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The files changed outside: everything is read again.
    pub fn clear(&self) {
        self.entries().clear();
    }

    fn of(&self, paths: &[PathBuf]) -> Vec<Option<Entry>> {
        let entries = self.entries();
        paths
            .iter()
            .map(|path| entries.get(path).cloned())
            .collect()
    }
}

/// The system's fields and those of the content.
fn merged(entry: &Entry) -> Cow<'_, BTreeMap<Field, String>> {
    match entry.media.as_deref() {
        Some(Media::Read(media)) => {
            let mut fields = entry.source.fields.clone();
            for (field, value) in media {
                fields.entry(*field).or_insert_with(|| value.clone());
            }
            Cow::Owned(fields)
        }
        _ => Cow::Borrowed(&entry.source.fields),
    }
}

/// Runs `work` on each item with a few threads, until the reading is stopped.
fn parallel<T: Sync>(items: &[T], progress: &Progress, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let run = || {
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            if progress.cancelled() {
                return;
            }
            work(item);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..READERS.min(items.len()) {
            scope.spawn(run);
        }
        run();
    });
}

/// `None` when stopped; what was read stays in the cache.
pub fn evaluate(request: &Request, cache: &Cache, progress: &Progress) -> Option<Evaluation> {
    let refused = capture(request, cache, progress);
    let fields = request.recipe.fields();
    read_contents(request, &fields, cache, progress);
    if progress.cancelled() {
        return None;
    }
    let entries = cache.of(&request.paths);
    let mut result = Evaluation {
        traces: vec![None; entries.len()],
        ..Evaluation::default()
    };
    if let Some(sample) = &request.sample {
        if let Some(Some(entry)) = cache.of(std::slice::from_ref(sample)).first() {
            result.sample = merged(entry).into_owned();
        }
    }
    let rows = request.paths.iter().zip(&entries);
    result.rows = rows
        .map(|(path, entry)| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let included = !request.excluded.contains(path);
            let refused = (entry.is_none() && included)
                .then(|| RowProblem::Unreadable(refused.get(path).cloned().unwrap_or_default()));
            RowResult {
                name: name.into_owned(),
                directory: entry.as_ref().is_some_and(|entry| entry.source.directory),
                included,
                problem: refused,
                ..RowResult::default()
            }
        })
        .collect();
    for field in fields.iter().filter(|field| !field.is_system()) {
        let has = |entry: &Entry| match entry.media.as_deref() {
            Some(Media::Read(media)) => media.contains_key(field),
            _ => false,
        };
        let rows = entries.iter().zip(&result.rows);
        let count = rows
            .filter(|(entry, row)| row.included && entry.as_ref().is_some_and(has))
            .count();
        result.coverage.insert(*field, count);
    }
    match request.recipe.compile() {
        Ok(plan) => {
            let plan = plan.with_orientation(request.orientation.clone());
            let units = propose(request, &plan, &entries, &mut result);
            publishable(request, &entries, units, &mut result);
        }
        Err(error) => result.recipe_error = Some(error),
    }
    Some(result)
}

/// Opens the entries not known yet, and gives the reasons of those that refuse.
fn capture(request: &Request, cache: &Cache, progress: &Progress) -> HashMap<PathBuf, String> {
    let missing: Vec<&PathBuf> = {
        let entries = cache.entries();
        let unknown = |path: &&PathBuf| !entries.contains_key(*path);
        request.paths.iter().filter(unknown).collect()
    };
    let refused = Mutex::new(HashMap::new());
    parallel(&missing, progress, |path| {
        let path: &PathBuf = path;
        match Source::capture(path.clone()) {
            Ok(source) => {
                let entry = Entry {
                    source: Arc::new(source),
                    media: None,
                };
                cache.entries().insert(path.clone(), entry);
            }
            Err(error) => {
                let mut refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
                refused.insert(path.clone(), error.to_string());
            }
        }
    });
    refused.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Opens the files whose content the recipe, or the sample, needs.
fn read_contents(request: &Request, fields: &[Field], cache: &Cache, progress: &Progress) {
    let wanted = fields.iter().any(|field| !field.is_system());
    let unread: Vec<(&PathBuf, Arc<Source>)> = {
        let entries = cache.entries();
        let paths = request.paths.iter();
        let paths = paths.filter(|path| wanted && !request.excluded.contains(*path));
        let mut seen = HashSet::new();
        let all = request.sample.iter().chain(paths);
        all.filter(|path| seen.insert(*path))
            .filter_map(|path| {
                let entry = entries.get(path).filter(|entry| entry.media.is_none())?;
                Some((path, entry.source.clone()))
            })
            .collect()
    };
    // The sample alone is no wait worth showing.
    if wanted {
        progress.start(unread.len());
    }
    parallel(&unread, progress, |(path, source)| {
        // A link is renamed itself: its target is neither followed nor read.
        let media = if source.regular {
            read_media(path)
        } else {
            Media::Unsupported
        };
        if let Some(entry) = cache.entries().get_mut(*path) {
            entry.media = Some(Arc::new(media));
        }
        progress.advance();
    });
}

/// The rows named together, the leading one first. Counts the groups in any case.
fn linked(
    request: &Request,
    entries: &[Option<Entry>],
    result: &mut Evaluation,
) -> Vec<Vec<usize>> {
    let files = entries.iter().enumerate().filter_map(|(row, entry)| {
        let source = &entry.as_ref()?.source;
        source
            .regular
            .then(|| (row, source.folder(), source.name()))
    });
    let mut groups = links::groups(files);
    result.groups = groups.len();
    if !request.recipe.link_files || !request.recipe.can_link() {
        return Vec::new();
    }
    for group in &mut groups {
        for row in group.iter() {
            result.rows[*row].group = Some(group[0]);
        }
        group.retain(|row| result.rows[*row].included);
        group.sort_by_key(|row| {
            let name = entries[*row].as_ref().map(|entry| entry.source.name());
            (name.and_then(links::parts).map(|(.., role)| role), *row)
        });
    }
    groups.retain(|group| !group.is_empty());
    groups
}

/// Puts the rows in the order counters follow.
fn numbering(numbering: Numbering, entries: &[Option<Entry>], units: &mut [Vec<usize>]) {
    let order = numbering.order;
    let place = |unit: &Vec<usize>| unit.iter().copied().min();
    // The disc of a track, then the value itself.
    let key = |row: usize| -> [Option<String>; 2] {
        let Some(entry) = &entries[row] else {
            return [None, None];
        };
        if order == Order::Name {
            return [None, Some(entry.source.name().to_owned())];
        }
        let fields = merged(entry);
        let value = order.field().and_then(|field| fields.get(&field).cloned());
        let disc = fields.get(&Field::Disc).cloned();
        [
            disc.filter(|_| order == Order::Track && value.is_some()),
            value,
        ]
    };
    let mut keyed: Vec<_> = units
        .iter_mut()
        .map(|unit| (key(unit[0]), std::mem::take(unit)))
        .collect();
    let compare = |left: &Option<String>, right: &Option<String>| match (left, right) {
        (Some(left), Some(right)) => compare_natural(left, right),
        _ => Compare::Equal,
    };
    keyed.sort_by(|(left, first), (right, second)| {
        let ordered = compare(&left[0], &right[0])
            .then_with(|| compare(&left[1], &right[1]))
            .then_with(|| place(first).cmp(&place(second)));
        // Files without the field come last, whichever the direction.
        (left[1].is_none().cmp(&right[1].is_none())).then(match numbering.descending {
            true => ordered.reverse(),
            false => ordered,
        })
    });
    for (unit, (_, sorted)) in units.iter_mut().zip(keyed) {
        *unit = sorted;
    }
}

/// Applies the rules to each checked row, linked files as one.
fn propose(
    request: &Request,
    plan: &Plan,
    entries: &[Option<Entry>],
    result: &mut Evaluation,
) -> Vec<Unit> {
    let mut order = linked(request, entries, result);
    let grouped: HashSet<usize> = order.iter().flatten().copied().collect();
    let rows = result.rows.iter().enumerate();
    let alone = rows
        .filter(|(row, state)| state.included && state.problem.is_none() && !grouped.contains(row));
    order.extend(alone.map(|(row, _)| vec![row]));
    numbering(request.recipe.numbering, entries, &mut order);
    let extensions = request.recipe.extension_rules().and_then(|recipe| {
        let plan = recipe.compile().ok()?;
        Some(plan.with_orientation(request.orientation.clone()))
    });
    let per_folder = request.recipe.numbering.per_folder;
    let scope = |row: usize| {
        let leader = entries[row].as_ref()?;
        Some(per_folder.then(|| leader.source.folder()))
    };
    // How far each counter may go, for the width that fits its last number.
    let mut sizes: HashMap<Option<&Path>, u64> = HashMap::new();
    for folder in order.iter().filter_map(|group| scope(group[0])) {
        *sizes.entry(folder).or_default() += 1;
    }
    let mut counters: HashMap<Option<&Path>, Counts> = HashMap::new();
    let mut units = Vec::with_capacity(order.len());
    for group in order {
        let (Some(leader), Some(folder)) = (&entries[group[0]], scope(group[0])) else {
            continue;
        };
        let counts = counters.entry(folder).or_insert_with(|| Counts {
            last: sizes.get(&folder).map_or(0, |size| size.saturating_sub(1)),
            ..Counts::default()
        });
        for row in &group {
            result.traces[*row] = Some((group[0], counts.clone()));
        }
        // A name typed by hand keeps its number: the next ones do not move.
        let outcome = with_item(entries, &group, |item| plan.run(item, counts, None));
        let outcome = outcome.map_err(|problem| explained(problem, leader));
        let typed = |row: usize| request.manual.get(&request.paths[row]);
        if result.rows[group[0]].group.is_none() {
            let row = group[0];
            let state = &mut result.rows[row];
            match (typed(row), outcome) {
                (Some(name), _) => {
                    state.manual = true;
                    state.name.clone_from(name);
                }
                (None, Ok(preview)) => {
                    state.name = preview.name;
                    state.substitutions = preview.substitutions;
                    state.adapted = preview.adapted;
                }
                (None, Err(problem)) => {
                    state.problem = Some(problem);
                    continue;
                }
            }
            units.push(single(row, &state.name, state.directory));
            continue;
        }
        // Linked files: one shared name, each keeping what follows it.
        let mut members: Vec<(usize, String)> = group
            .iter()
            .filter_map(|row| {
                let (_, suffix, _) = links::parts(entries[*row].as_ref()?.source.name())?;
                Some((*row, suffix.to_owned()))
            })
            .collect();
        let shared = members.iter().find_map(|(row, suffix)| {
            let stem = typed(*row)?.strip_suffix(suffix.as_str())?;
            Some(stem.to_owned())
        });
        // A name typed without what is the file's own cannot be shared: it is shown as typed.
        members.retain(|(row, suffix)| {
            let Some(name) = typed(*row).filter(|name| !name.ends_with(suffix.as_str())) else {
                return true;
            };
            let state = &mut result.rows[*row];
            state.manual = true;
            state.name.clone_from(name);
            state.problem = Some(RowProblem::Suffix(suffix.clone()));
            false
        });
        let manual = shared.is_some();
        let outcome = match shared {
            Some(stem) => Ok((stem, Vec::new(), false)),
            None => outcome.map(|preview| {
                let stem = super::split(&preview.name, false, false).0;
                (stem.to_owned(), preview.substitutions, preview.adapted)
            }),
        };
        match outcome {
            Err(problem) => {
                for (row, _) in members {
                    result.rows[row].problem = Some(problem.clone());
                }
            }
            Ok((stem, substitutions, adapted)) => {
                if let Some(extensions) = extensions.as_ref().filter(|_| !manual) {
                    own_extensions(extensions, entries, &mut members, result);
                }
                for (row, _) in &members {
                    let state = &mut result.rows[*row];
                    state.manual = manual;
                    state.substitutions.clone_from(&substitutions);
                    state.adapted = adapted;
                }
                units.push(Unit { stem, members });
            }
        }
    }
    units
}

/// Gives each linked file the extension the rules on extensions write for its own.
fn own_extensions(
    plan: &Plan,
    entries: &[Option<Entry>],
    members: &mut Vec<(usize, String)>,
    result: &mut Evaluation,
) {
    members.retain_mut(|(row, suffix)| {
        let Some(entry) = &entries[*row] else {
            return true;
        };
        let written = with_item(entries, &[*row], |item| {
            plan.run(item, &mut Counts::default(), None)
        });
        match written {
            Ok(preview) => {
                let old = super::split(entry.source.name(), false, true).1;
                let new = super::split(&preview.name, false, true).1;
                if let Some(kept) = suffix.strip_suffix(old) {
                    // An emptied extension takes its dot along.
                    let kept = if new.is_empty() {
                        kept.strip_suffix('.').unwrap_or(kept)
                    } else {
                        kept
                    };
                    *suffix = format!("{kept}{new}");
                }
                true
            }
            Err(problem) => {
                result.rows[*row].problem = Some(explained(problem, entry));
                false
            }
        }
    });
}

/// Calls the plan with the name and the fields of a row, completed by its linked files.
fn with_item<T>(
    entries: &[Option<Entry>],
    group: &[usize],
    call: impl FnOnce(&Item<'_>) -> Result<T, Problem>,
) -> Result<T, Problem> {
    let mut found = group.iter().filter_map(|row| entries[*row].as_ref());
    let Some(leader) = found.next() else {
        return Err(Problem::InvalidName);
    };
    let mut fields = merged(leader);
    for other in found {
        if let Some(Media::Read(media)) = other.media.as_deref() {
            for (field, value) in media {
                if !fields.contains_key(field) {
                    fields.to_mut().insert(*field, value.clone());
                }
            }
        }
    }
    let name = leader.source.name();
    // A sidecar leading its group is read as if it followed the shared name alone.
    let short = links::parts(name)
        .filter(|_| group.len() > 1)
        .and_then(|(stem, suffix, _)| Some(format!("{stem}{}", &suffix[suffix.rfind('.')?..])));
    call(&Item {
        name: short.as_deref().unwrap_or(name),
        is_dir: leader.source.directory,
        metadata: &fields,
    })
}

/// Tells a field the file lacks from one that could not be read.
fn explained(problem: Problem, entry: &Entry) -> RowProblem {
    match problem {
        Problem::Missing(field) => match entry.media.as_deref() {
            Some(Media::Unsupported) if !field.is_system() => RowProblem::Unsupported(field),
            Some(Media::Failed(error)) if !field.is_system() => {
                RowProblem::Failed(field, error.clone())
            }
            _ => RowProblem::Missing(field),
        },
        problem => RowProblem::Name(problem),
    }
}

/// Checks the names against the folders, and fills the changes when all can be made.
fn publishable(
    request: &Request,
    entries: &[Option<Entry>],
    mut units: Vec<Unit>,
    result: &mut Evaluation,
) {
    let sources: HashMap<usize, &Source> = entries
        .iter()
        .enumerate()
        .filter_map(|(row, entry)| Some((row, &*entry.as_ref()?.source)))
        .collect();
    if request.number_duplicates {
        number_duplicates(&mut units, &sources);
    }
    for unit in &units {
        for (row, suffix) in &unit.members {
            let state = &mut result.rows[*row];
            let Some(source) = sources.get(row) else {
                continue;
            };
            let name = format!("{}{suffix}", unit.stem);
            state.changed = name != source.name();
            if state.changed {
                // An emptied name must not leave its extension as a hidden file.
                let checked = if unit.stem.is_empty() {
                    Err(Problem::InvalidName)
                } else {
                    check_name(&name, request.recipe.windows_names)
                };
                state.problem = checked.err().map(RowProblem::Name);
                state.extension_changed =
                    !state.directory && changes_extension(source.name(), &name);
            }
            state.name = name;
        }
    }
    let rows: Vec<(usize, &Source, &str)> = result
        .rows
        .iter()
        .enumerate()
        .filter(|(_, state)| state.included && state.problem.is_none())
        .filter_map(|(row, state)| Some((row, *sources.get(&row)?, state.name.as_str())))
        .collect();
    let prepared = prepare(&rows);
    match prepared {
        Ok(changes) => {
            if result.rows.iter().all(|row| row.problem.is_none()) {
                result.changes = changes;
            }
        }
        Err(refusals) => {
            for (row, refusal) in refusals {
                let problem = match refusal {
                    Refusal::Folder(error) => RowProblem::Folder(error),
                    Refusal::Unprotected => RowProblem::Unprotected,
                    Refusal::Conflict(conflict) => match conflict {
                        Conflict::MissingSource(_) | Conflict::AmbiguousSource(_) => {
                            RowProblem::Vanished
                        }
                        Conflict::DuplicateTarget(other, _) => RowProblem::Duplicate(other),
                        Conflict::Occupied(_) => RowProblem::Occupied,
                        Conflict::CaseOnly(_) => RowProblem::CaseOnly,
                        Conflict::Cycle(_) => RowProblem::Cycle,
                    },
                };
                result.rows[row].problem.get_or_insert(problem);
            }
        }
    }
    for row in &mut result.rows {
        row.changed &= row.problem.is_none();
    }
}

/// How the rules made one row's name, for the request the evaluation answers.
pub fn explain(request: &Request, cache: &Cache, result: &Evaluation, row: usize) -> Vec<Step> {
    let Some(Some((leader, counts))) = result.traces.get(row) else {
        return Vec::new();
    };
    let Ok(plan) = request.recipe.compile() else {
        return Vec::new();
    };
    let plan = plan.with_orientation(request.orientation.clone());
    let linked = result.rows[*leader].group;
    let mut group = vec![*leader];
    let rows = result.rows.iter().enumerate();
    group.extend(
        rows.filter(|(other, state)| {
            linked.is_some() && other != leader && state.group == linked && state.included
        })
        .map(|(other, _)| other),
    );
    with_item(&cache.of(&request.paths), &group, |item| {
        Ok(plan.explain(item, counts.clone()))
    })
    .unwrap_or_default()
}

/// Whether the recipe writes a counter: the numbering options matter then.
pub fn numbers(recipe: &Recipe) -> bool {
    recipe.rules.iter().filter(|rule| rule.enabled).any(|rule| {
        let templates = rule.action.template().into_iter().chain(&rule.otherwise);
        templates
            .flatten()
            .any(|part| matches!(part, Part::Counter { .. }))
    })
}

#[cfg(test)]
#[path = "tests/batch.rs"]
mod tests;
