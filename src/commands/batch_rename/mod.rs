//! Batch rename: a recipe's rules turn names into other names (`Plan`), a whole list is
//! previewed with its conflicts (`evaluate`), then the exact names shown are published
//! (`execute`). The preview never writes; a proposed name is checked again on disk.
use regex::{Captures, Regex};
use std::collections::BTreeMap;

mod batch;
mod conflicts;
mod execution;
mod links;
mod media;
mod names;
mod recipe;
mod text;
pub use batch::*;
pub use conflicts::*;
pub use execution::*;
pub use media::*;
pub use names::{changes_extension, check_name};
pub use recipe::*;

use names::{adapt, split};

#[derive(Debug)]
pub struct Item<'a> {
    pub name: &'a str,
    pub is_dir: bool,
    pub metadata: &'a BTreeMap<Field, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Missing(Field),
    InvalidName,
    TooLong,
    CounterOverflow,
    /// Counting down went below zero, or below a for letters.
    CounterUnderflow,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Preview {
    pub name: String,
    /// Absent fields and those used in their place.
    pub substitutions: Vec<(Field, Field)>,
    /// A tag held characters a name cannot, replaced by dashes.
    pub adapted: bool,
}

/// What one rule did to a name, to explain its result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The rule in the recipe, disabled ones counted.
    pub rule: usize,
    pub before: String,
    pub after: String,
    pub branch: Branch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Applied,
    /// The conditions do not hold and the rule's alternative applies.
    Otherwise,
    /// The conditions do not hold and nothing else is asked.
    NotMet,
    /// A field is missing and the rule is left out for it.
    Skipped,
}

/// How many names each rule has numbered so far, its alternative apart.
#[derive(Clone, Debug, Default)]
pub(super) struct Counts {
    base: u64,
    used: Vec<[u64; 2]>,
    /// The last position counters may reach here, for their automatic width.
    last: u64,
}

impl Counts {
    fn next(&self, step: usize, otherwise: bool) -> Option<u64> {
        let used = self
            .used
            .get(step)
            .map_or(0, |used| used[otherwise as usize]);
        self.base.checked_add(used)
    }

    fn consume(&mut self, step: usize, otherwise: bool) {
        if self.used.len() <= step {
            self.used.resize(step + 1, [0; 2]);
        }
        self.used[step][otherwise as usize] += 1;
    }
}

#[derive(Debug)]
pub struct Plan {
    scope: Scope,
    windows_names: bool,
    /// Landscape, portrait and square as written in names.
    orientation: [String; 3],
    /// When the plan was made, as `Field::Today` gives it.
    today: String,
    steps: Vec<(usize, Rule, Option<Regex>)>,
}

// Bound intermediate strings too, including repeated captures and metadata.
const MAX_BYTES: usize = 16 * 1024;
fn append(out: &mut String, text: &str) -> Result<(), Problem> {
    if text.len() > MAX_BYTES - out.len() {
        return Err(Problem::TooLong);
    }
    out.push_str(text);
    Ok(())
}

/// Seconds as `3m42s`, or `1h02m03s`: a colon is refused in names.
fn duration(value: &str) -> String {
    let Ok(seconds) = value.parse::<u64>() else {
        return value.to_owned();
    };
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h{minutes:02}m{seconds:02}s")
    } else {
        format!("{minutes}m{seconds:02}s")
    }
}

struct Row<'a> {
    plan: &'a Plan,
    original: &'a str,
    extension: &'a str,
    directory: bool,
    metadata: &'a BTreeMap<Field, String>,
    position: Option<u64>,
    last: u64,
    /// The rule being applied wrote a counter.
    numbered: bool,
    substitutions: Vec<(Field, Field)>,
    adapted: bool,
}

impl Row<'_> {
    fn field(&self, field: Field) -> Option<&str> {
        match field {
            Field::Stem => Some(self.original),
            Field::Extension => Some(self.extension),
            Field::Kind => Some(if self.directory {
                KIND_FOLDER
            } else {
                KIND_FILE
            }),
            Field::Today => Some(self.plan.today.as_str()),
            _ => self.metadata.get(&field).map(String::as_str),
        }
        .filter(|value| !value.trim().is_empty())
    }

    /// `field` as `part` writes it.
    fn written(&self, field: Field, part: &Part) -> Option<String> {
        let value = self.field(field)?;
        Some(match part {
            Part::Date {
                format: DateFormat::Custom,
                pattern,
                ..
            } => DateFormat::custom(pattern, value)?,
            Part::Date { format, .. } => format.render(value)?,
            // A date without a format keeps its day: a time holds colons.
            _ if field.is_date() => value.get(..10).unwrap_or(value).to_owned(),
            _ if field == Field::Duration => duration(value),
            _ if field == Field::Orientation => ["Landscape", "Portrait", "Square"]
                .iter()
                .position(|name| *name == value)
                .map_or(value, |place| self.plan.orientation[place].as_str())
                .to_owned(),
            _ => value.to_owned(),
        })
    }

    /// `false` when a missing field leaves the whole rule out.
    fn render(
        &mut self,
        parts: &[Part],
        input: &str,
        captures: Option<&Captures<'_>>,
        out: &mut String,
    ) -> Result<bool, Problem> {
        for part in parts {
            match part {
                Part::Text(text) => append(out, text)?,
                Part::Current => append(out, input)?,
                Part::Capture(key) => {
                    let value = captures.and_then(|captures| match key.parse::<usize>() {
                        Ok(index) => captures.get(index),
                        Err(_) => captures.name(key),
                    });
                    if let Some(value) = value {
                        append(out, value.as_str())?;
                    }
                }
                Part::Counter {
                    start,
                    step,
                    width,
                    style,
                } => {
                    let at = |position: u64| {
                        let offset = i128::from(position) * i128::from(*step);
                        let number = i128::from(*start) + offset;
                        u64::try_from(number).map_err(|_| match number < 0 {
                            true => Problem::CounterUnderflow,
                            false => Problem::CounterOverflow,
                        })
                    };
                    let number = at(self.position.ok_or(Problem::CounterOverflow)?)?;
                    let width = match *width {
                        // The widest of the first and the last numbers.
                        0 => [*start, at(self.last).unwrap_or(0)]
                            .iter()
                            .map(|number| number.to_string().len())
                            .max()
                            .unwrap_or(1),
                        width => usize::from(width),
                    };
                    let text = style.render(number, width);
                    append(out, &text.ok_or(Problem::CounterUnderflow)?)?;
                    self.numbered = true;
                }
                Part::Value { field, missing } | Part::Date { field, missing, .. } => {
                    let mut source = *field;
                    let mut value = self.written(source, part);
                    if value.is_none() {
                        match missing {
                            Missing::Error => return Err(Problem::Missing(*field)),
                            Missing::SkipRule => return Ok(false),
                            Missing::Literal(text) => append(out, text)?,
                            Missing::Use(other) => {
                                source = *other;
                                value = self.written(source, part);
                                if value.is_none() {
                                    return Err(Problem::Missing(*other));
                                }
                                if !self.substitutions.contains(&(*field, *other)) {
                                    self.substitutions.push((*field, *other));
                                }
                            }
                        }
                    }
                    let Some(value) = value else { continue };
                    // The file's own name already holds only what a name can.
                    if matches!(source, Field::Stem | Field::Extension) {
                        append(out, &value)?;
                    } else {
                        let written = adapt(&value, self.plan.windows_names);
                        self.adapted |= written != value.trim();
                        append(out, &written)?;
                    }
                }
            }
        }
        Ok(true)
    }

    /// `None` when the rule leaves the name as it is.
    fn apply(
        &mut self,
        action: &Action,
        regex: Option<&Regex>,
        input: &str,
    ) -> Result<Option<String>, Problem> {
        let mut out = String::new();
        match action {
            Action::Uppercase => out = input.to_uppercase(),
            Action::Lowercase => out = input.to_lowercase(),
            Action::TitleCase => out = text::title_case(input),
            Action::SentenceCase => out = text::sentence_case(input),
            Action::Clean {
                separators,
                accents,
            } => out = text::clean(input, *separators, *accents),
            Action::RemovePrefix(prefix) => {
                return Ok(input.strip_prefix(prefix.as_str()).map(str::to_owned))
            }
            Action::RemoveSuffix(suffix) => {
                return Ok(input.strip_suffix(suffix.as_str()).map(str::to_owned))
            }
            Action::RemoveFirst(count) => {
                return Ok(Some(
                    input[text::grapheme_index(input, *count)..].to_owned(),
                ))
            }
            Action::RemoveLast(count) => {
                return Ok(Some(text::remove_last(input, *count).to_owned()))
            }
            Action::RemoveAt { position, count } => {
                let start = text::grapheme_index(input, *position);
                let end = start + text::grapheme_index(&input[start..], *count);
                out = format!("{}{}", &input[..start], &input[end..]);
            }
            Action::PadNumbers { width, which } => {
                out = text::pad_numbers(input, usize::from(*width), *which)
            }
            Action::RemoveBefore(delimiter) | Action::RemoveAfter(delimiter)
                if delimiter.is_empty() =>
            {
                return Ok(None)
            }
            Action::RemoveBefore(delimiter) => {
                return Ok(input
                    .split_once(delimiter.as_str())
                    .map(|(_, after)| after.to_owned()))
            }
            Action::RemoveAfter(delimiter) => {
                return Ok(input
                    .rsplit_once(delimiter.as_str())
                    .map(|(before, _)| before.to_owned()))
            }
            Action::Compose(parts) => {
                if !self.render(parts, input, None, &mut out)? {
                    return Ok(None);
                }
            }
            Action::Prefix(parts)
            | Action::Suffix(parts)
            | Action::Insert { text: parts, .. }
            | Action::InsertFromEnd { text: parts, .. } => {
                let at = match action {
                    Action::Prefix(_) => 0,
                    Action::Insert { position, .. } => text::grapheme_index(input, *position),
                    Action::InsertFromEnd { position, .. } => {
                        text::remove_last(input, *position).len()
                    }
                    _ => input.len(),
                };
                append(&mut out, &input[..at])?;
                if !self.render(parts, input, None, &mut out)? {
                    return Ok(None);
                }
                append(&mut out, &input[at..])?;
            }
            Action::Replace {
                all, replacement, ..
            } => {
                let Some(pattern) = regex else {
                    return Ok(None);
                };
                let mut end = 0;
                for captures in pattern.captures_iter(input) {
                    let Some(found) = captures.get(0) else {
                        break;
                    };
                    append(&mut out, &input[end..found.start()])?;
                    if !self.render(replacement, input, Some(&captures), &mut out)? {
                        return Ok(None);
                    }
                    end = found.end();
                    if !all {
                        break;
                    }
                }
                append(&mut out, &input[end..])?;
            }
        }
        Ok(Some(out))
    }
}

impl Plan {
    pub(super) fn new(
        scope: Scope,
        windows_names: bool,
        steps: Vec<(usize, Rule, Option<Regex>)>,
    ) -> Self {
        Self {
            scope,
            windows_names,
            orientation: ["Landscape", "Portrait", "Square"].map(str::to_owned),
            today: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            steps,
        }
    }

    /// The words written for an image's orientation, in the interface's language.
    pub fn with_orientation(mut self, names: [String; 3]) -> Self {
        self.orientation = names;
        self
    }

    /// Zero-based position in the included set, independent of preview filtering.
    pub fn preview(&self, item: &Item<'_>, position: u64) -> Result<Preview, Problem> {
        let mut counts = Counts {
            base: position,
            ..Counts::default()
        };
        self.run(item, &mut counts, None)
    }

    /// The steps taken for one item, up to the problem that stopped them.
    pub(super) fn explain(&self, item: &Item<'_>, mut counts: Counts) -> Vec<Step> {
        let mut steps = Vec::new();
        let _ = self.run(item, &mut counts, Some(&mut steps));
        steps
    }

    /// Each rule numbers only the names it writes a counter in.
    fn run(
        &self,
        item: &Item<'_>,
        counts: &mut Counts,
        mut trace: Option<&mut Vec<Step>>,
    ) -> Result<Preview, Problem> {
        let (stem, extension) = split(item.name, item.is_dir, self.scope != Scope::LastStem);
        let mut row = Row {
            plan: self,
            original: stem,
            extension,
            directory: item.is_dir,
            metadata: item.metadata,
            position: None,
            last: counts.last.max(counts.base),
            numbered: false,
            substitutions: Vec::new(),
            adapted: false,
        };
        let mut current = match self.scope {
            Scope::Full => item.name,
            Scope::Extension if extension.is_empty() => {
                return Ok(Preview {
                    name: item.name.to_owned(),
                    ..Preview::default()
                })
            }
            Scope::Extension => extension,
            _ => stem,
        }
        .to_owned();
        if current.len() > MAX_BYTES {
            return Err(Problem::TooLong);
        }
        for (step, (index, rule, pattern)) in self.steps.iter().enumerate() {
            let holds = |condition: &Condition| condition.matches(row.field(condition.field));
            let applies = rule.conditions.is_empty()
                || if rule.any {
                    rule.conditions.iter().any(holds)
                } else {
                    rule.conditions.iter().all(holds)
                };
            let before = (row.substitutions.len(), row.adapted);
            let mut branch = Branch::Applied;
            row.position = counts.next(step, !applies);
            row.numbered = false;
            let next = if applies {
                row.apply(&rule.action, pattern.as_ref(), &current)?
            } else if let Some(parts) = &rule.otherwise {
                branch = Branch::Otherwise;
                let mut out = String::new();
                row.render(parts, &current, None, &mut out)?.then_some(out)
            } else {
                branch = Branch::NotMet;
                None
            };
            if next.is_some() && row.numbered {
                counts.consume(step, !applies);
            }
            if next.is_none() {
                row.substitutions.truncate(before.0);
                row.adapted = before.1;
                if branch == Branch::Otherwise
                    || branch == Branch::Applied && rule.action.template().is_some()
                {
                    branch = Branch::Skipped;
                }
            }
            if next.as_ref().is_some_and(|next| next.len() > MAX_BYTES) {
                return Err(Problem::TooLong);
            }
            let after = next.unwrap_or_else(|| current.clone());
            if let Some(trace) = &mut trace {
                trace.push(Step {
                    rule: *index,
                    before: std::mem::take(&mut current),
                    after: after.clone(),
                    branch,
                });
            }
            current = after;
        }
        let name = match self.scope {
            Scope::Extension if current.is_empty() => stem.to_owned(),
            Scope::Extension => format!("{stem}.{current}"),
            // An emptied name must not leave its extension as a hidden file.
            Scope::Stem | Scope::LastStem if current.is_empty() => String::new(),
            Scope::Stem | Scope::LastStem if !extension.is_empty() => {
                format!("{current}.{extension}")
            }
            _ => current,
        };
        // A name left untouched is valid where its folder already holds it.
        if name != item.name {
            check_name(&name, self.windows_names)?;
        }
        Ok(Preview {
            name,
            substitutions: row.substitutions,
            adapted: row.adapted,
        })
    }
}

#[cfg(test)]
#[path = "tests/preview.rs"]
mod tests;
