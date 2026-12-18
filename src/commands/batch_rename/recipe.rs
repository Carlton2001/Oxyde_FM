//! What the user composes and saves: rules, their templates and the batch's options.
//! A recipe never holds paths, results or single-row corrections.
use super::Plan;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

const MAX_JSON: usize = 1024 * 1024;
const MAX_RULES: usize = 128;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub version: u32,
    pub scope: Scope,
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub numbering: Numbering,
    /// Files of one shot (RAW, JPEG, XMP) keep a common name and number.
    #[serde(default)]
    pub link_files: bool,
    /// Off Windows, also refuses the names Windows refuses, for shared disks.
    #[serde(default)]
    pub windows_names: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Stem,
    /// Only the last suffix is kept: `.tar.gz` leaves `.tar` in the name.
    LastStem,
    Full,
    Extension,
}

/// A recipe kept under a name for later batches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedRecipe {
    pub name: String,
    pub recipe: Recipe,
}

/// The rules and options of the window last closed, given back at the next opening.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub recipe: Recipe,
    /// The saved recipe they came from.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub number_duplicates: bool,
}

impl Draft {
    /// `None` for a draft this version cannot read: it is dropped, never refused whole.
    pub fn from_value(value: serde_json::Value) -> Option<Self> {
        let draft: Self = serde_json::from_value(value).ok()?;
        (draft.recipe.version == Recipe::VERSION).then_some(draft)
    }
}

/// How a counter writes its number.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterStyle {
    #[default]
    Digits,
    /// a to z, then aa: 1 is a.
    Lower,
    Upper,
}

impl CounterStyle {
    pub fn is_digits(&self) -> bool {
        *self == Self::Digits
    }

    /// `None` for letters below 1, which have none.
    pub fn render(self, number: u64, width: usize) -> Option<String> {
        let first = match self {
            Self::Digits => return Some(format!("{number:0width$}")),
            Self::Lower => b'a',
            Self::Upper => b'A',
        };
        let mut letters = Vec::new();
        let mut rest = number;
        while rest > 0 {
            rest -= 1;
            letters.push(first + (rest % 26) as u8);
            rest /= 26;
        }
        letters.reverse();
        (!letters.is_empty()).then(|| letters.into_iter().map(char::from).collect())
    }
}

/// Where counters take their order from; the list itself never moves.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Numbering {
    pub order: Order,
    /// Counters start again in each folder.
    pub per_folder: bool,
    /// From the last to the first; files without the value stay last.
    #[serde(default)]
    pub descending: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    List,
    Name,
    Modified,
    Taken,
    Track,
    Size,
    Created,
}

impl Order {
    pub fn field(self) -> Option<Field> {
        match self {
            Self::List | Self::Name => None,
            Self::Size => Some(Field::Size),
            Self::Created => Some(Field::Created),
            Self::Modified => Some(Field::Modified),
            Self::Taken => Some(Field::Taken),
            Self::Track => Some(Field::Track),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub enabled: bool,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// One condition is enough; otherwise all must hold.
    #[serde(default)]
    pub any: bool,
    pub action: Action,
    /// Template of the whole scoped name where the conditions do not hold.
    #[serde(default)]
    pub otherwise: Option<Vec<Part>>,
    /// The part of the name this rule works on, when not the batch's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
}

impl Rule {
    pub fn new(action: Action) -> Self {
        Self {
            enabled: true,
            conditions: Vec::new(),
            any: false,
            action,
            otherwise: None,
            scope: None,
        }
    }
}

/// Characters are counted as the user sees them (graphemes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Prefix(Vec<Part>),
    Suffix(Vec<Part>),
    Insert {
        position: u32,
        text: Vec<Part>,
    },
    /// Inserts before the last `position` characters.
    InsertFromEnd {
        position: u32,
        text: Vec<Part>,
    },
    Compose(Vec<Part>),
    RemovePrefix(String),
    RemoveSuffix(String),
    RemoveFirst(u32),
    RemoveLast(u32),
    /// Removes `count` characters after the first `position`.
    RemoveAt {
        position: u32,
        count: u32,
    },
    /// Removes the text up to the first delimiter, itself included.
    RemoveBefore(String),
    /// Removes the text from the last delimiter, itself included.
    RemoveAfter(String),
    Uppercase,
    Lowercase,
    TitleCase,
    SentenceCase,
    /// Trims the name and joins repeated spaces.
    Clean {
        /// Underscores and dots become spaces first.
        separators: bool,
        accents: bool,
    },
    Replace {
        search: String,
        regex: bool,
        case_sensitive: bool,
        all: bool,
        replacement: Vec<Part>,
    },
    /// Writes numbers already in the name with `width` digits at least.
    PadNumbers {
        width: u8,
        which: Numbers,
    },
}

/// The numbers of a name a rule changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Numbers {
    All,
    First,
    Last,
}

impl Action {
    /// The template this action writes, where it writes one.
    pub fn template(&self) -> Option<&Vec<Part>> {
        match self {
            Self::Prefix(parts)
            | Self::Suffix(parts)
            | Self::Compose(parts)
            | Self::Insert { text: parts, .. }
            | Self::InsertFromEnd { text: parts, .. }
            | Self::Replace {
                replacement: parts, ..
            } => Some(parts),
            _ => None,
        }
    }

    pub fn template_mut(&mut self) -> Option<&mut Vec<Part>> {
        match self {
            Self::Prefix(parts)
            | Self::Suffix(parts)
            | Self::Compose(parts)
            | Self::Insert { text: parts, .. }
            | Self::InsertFromEnd { text: parts, .. }
            | Self::Replace {
                replacement: parts, ..
            } => Some(parts),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Stem,
    Extension,
    Parent,
    Size,
    Modified,
    Created,
    Taken,
    Width,
    Height,
    Dimensions,
    Megapixels,
    Orientation,
    Make,
    Model,
    Lens,
    Iso,
    Focal,
    Aperture,
    Exposure,
    Rating,
    Keywords,
    Copyright,
    Title,
    Artist,
    Album,
    AlbumArtist,
    Track,
    Disc,
    Year,
    Genre,
    Duration,
    Author,
    Pages,
    /// File or folder: tested by conditions, never written in a name.
    Kind,
    /// The date and time of the preview, written in names, never tested.
    Today,
}

impl Field {
    /// Dates are kept as `YYYY-MM-DD`, with ` HH:MM:SS` where the source gives a time.
    pub fn is_date(self) -> bool {
        matches!(
            self,
            Self::Modified | Self::Created | Self::Taken | Self::Today
        )
    }

    /// Known without opening the file's content.
    pub fn is_system(self) -> bool {
        matches!(
            self,
            Self::Stem
                | Self::Extension
                | Self::Parent
                | Self::Size
                | Self::Modified
                | Self::Created
                | Self::Kind
                | Self::Today
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Part {
    Text(String),
    /// What the rule receives from the previous one.
    Current,
    Capture(String),
    Counter {
        start: u64,
        /// Negative to count down.
        step: i64,
        /// Digits at least; 0 fits the largest number the batch may write.
        width: u8,
        #[serde(default, skip_serializing_if = "CounterStyle::is_digits")]
        style: CounterStyle,
    },
    Value {
        field: Field,
        missing: Missing,
    },
    Date {
        field: Field,
        format: DateFormat,
        /// Read by a custom format, kept by the others for when it comes back.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pattern: String,
        missing: Missing,
    },
}

impl Part {
    /// The fields this part may read, its fallback included.
    pub fn fields(&self) -> impl Iterator<Item = Field> {
        let (first, second) = match self {
            Self::Value { field, missing } | Self::Date { field, missing, .. } => (
                Some(*field),
                match missing {
                    Missing::Use(other) => Some(*other),
                    _ => None,
                },
            ),
            _ => (None, None),
        };
        first.into_iter().chain(second)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    Iso,
    DayFirst,
    Compact,
    Year,
    YearMonth,
    DateTime,
    CompactTime,
    Time,
    /// The pattern of its part.
    Custom,
}

impl DateFormat {
    pub const ALL: [Self; 8] = [
        Self::Iso,
        Self::DayFirst,
        Self::Compact,
        Self::YearMonth,
        Self::Year,
        Self::DateTime,
        Self::CompactTime,
        Self::Time,
    ];

    /// The pattern of a format, as `custom` reads it; a custom one starts as ISO.
    pub fn pattern(self) -> &'static str {
        match self {
            Self::Iso | Self::Custom => "%Y-%m-%d",
            Self::DayFirst => "%d-%m-%Y",
            Self::Compact => "%Y%m%d",
            Self::Year => "%Y",
            Self::YearMonth => "%Y-%m",
            Self::DateTime => "%Y-%m-%d_%H-%M-%S",
            Self::CompactTime => "%Y%m%d_%H%M%S",
            Self::Time => "%H-%M-%S",
        }
    }

    /// `None` where the value is no date, or lacks the time this format shows.
    pub fn render(self, value: &str) -> Option<String> {
        Self::custom(self.pattern(), value)
    }

    /// Writes a date by a pattern of `%Y`, `%y`, `%m`, `%d`, `%H`, `%M` and `%S`, `%%` for
    /// a percent sign; any other text is kept as it is. `None` where the value is no date,
    /// or lacks the time the pattern shows.
    pub fn custom(pattern: &str, value: &str) -> Option<String> {
        use chrono::{Datelike, Timelike};
        // The metadata reader supplies calendar values, with no timezone conversion.
        let date = chrono::NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()?;
        let time = || chrono::NaiveTime::parse_from_str(value.get(10..)?.trim(), "%H:%M:%S").ok();
        let mut out = String::with_capacity(pattern.len() + 8);
        let mut chars = pattern.chars();
        while let Some(char) = chars.next() {
            if char != '%' {
                out.push(char);
                continue;
            }
            let number = match chars.next() {
                Some('Y') => format!("{:04}", date.year()),
                Some('y') => format!("{:02}", date.year().rem_euclid(100)),
                Some('m') => format!("{:02}", date.month()),
                Some('d') => format!("{:02}", date.day()),
                Some('H') => format!("{:02}", time()?.hour()),
                Some('M') => format!("{:02}", time()?.minute()),
                Some('S') => format!("{:02}", time()?.second()),
                Some('%') => "%".to_owned(),
                Some(other) => format!("%{other}"),
                None => "%".to_owned(),
            };
            out.push_str(&number);
        }
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    Error,
    /// The whole rule is left out, its separators included.
    SkipRule,
    Literal(String),
    Use(Field),
}

/// The values of `Field::Kind`.
pub(super) const KIND_FILE: &str = "file";
pub(super) const KIND_FOLDER: &str = "folder";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: Field,
    pub test: Test,
}

/// Text is compared without its case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    Present,
    Absent,
    Equals(String),
    Contains(String),
    Excludes(String),
    StartsWith(String),
    EndsWith(String),
    AtLeast(u64),
    Below(u64),
    /// The entry is a file, a link included; tests `Field::Kind`.
    File,
    Folder,
}

impl Condition {
    pub(super) fn matches(&self, value: Option<&str>) -> bool {
        let number = || value.and_then(|text| text.trim().parse::<f64>().ok());
        let text = || value.unwrap_or_default().to_lowercase();
        match &self.test {
            Test::Present => value.is_some(),
            Test::Absent => value.is_none(),
            Test::Equals(other) => value.is_some() && text() == other.to_lowercase(),
            Test::Contains(other) => value.is_some() && text().contains(&other.to_lowercase()),
            Test::Excludes(other) => !text().contains(&other.to_lowercase()),
            Test::StartsWith(other) => value.is_some() && text().starts_with(&other.to_lowercase()),
            Test::EndsWith(other) => value.is_some() && text().ends_with(&other.to_lowercase()),
            Test::AtLeast(limit) => number().is_some_and(|value| value >= *limit as f64),
            Test::Below(limit) => number().is_some_and(|value| value < *limit as f64),
            Test::File => value == Some(KIND_FILE),
            Test::Folder => value == Some(KIND_FOLDER),
        }
    }
}

#[derive(Debug)]
pub enum RecipeError {
    Json(serde_json::Error),
    Version(u32),
    TooLarge,
    Pattern { rule: usize, error: regex::Error },
    Capture { rule: usize, key: String },
}

impl RecipeError {
    /// The rule at fault, disabled ones counted.
    pub fn rule(&self) -> Option<usize> {
        match self {
            Self::Pattern { rule, .. } | Self::Capture { rule, .. } => Some(*rule),
            _ => None,
        }
    }
}

impl std::fmt::Display for RecipeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => error.fmt(formatter),
            Self::Version(version) => write!(formatter, "version {version}"),
            Self::TooLarge => formatter.write_str("> 1 MiB"),
            // The last line says what is wrong; those above repeat the pattern.
            Self::Pattern { error, .. } => {
                let text = error.to_string();
                formatter.write_str(text.lines().last().unwrap_or_default().trim())
            }
            Self::Capture { key, .. } => write!(formatter, "${key}"),
        }
    }
}

fn validate_parts(parts: &[Part], pattern: Option<&Regex>, rule: usize) -> Result<(), RecipeError> {
    for part in parts {
        if let Part::Capture(key) = part {
            let valid = pattern.is_some_and(|pattern| match key.parse::<usize>() {
                Ok(index) => index < pattern.captures_len(),
                Err(_) => pattern.capture_names().flatten().any(|name| name == key),
            });
            if !valid {
                return Err(RecipeError::Capture {
                    rule,
                    key: key.clone(),
                });
            }
        }
    }
    Ok(())
}

impl Recipe {
    pub const VERSION: u32 = 1;

    pub fn new(rules: Vec<Rule>) -> Self {
        Self {
            version: Self::VERSION,
            scope: Scope::Stem,
            rules,
            numbering: Numbering::default(),
            // A shot's files part only when asked: alone, a file is not affected.
            link_files: true,
            windows_names: false,
        }
    }

    /// The caller decides explicitly how to handle a missing capture date.
    pub fn photos_by_date(prefix: String, format: DateFormat, missing: Missing) -> Self {
        let mut parts = Vec::new();
        if !prefix.is_empty() {
            parts.push(Part::Text(format!("{prefix} ")));
        }
        parts.extend([
            Part::Date {
                field: Field::Taken,
                format,
                pattern: String::new(),
                missing,
            },
            Part::Text(" ".into()),
            Part::Counter {
                start: 1,
                step: 1,
                width: 3,
                style: CounterStyle::Digits,
            },
        ]);
        let mut recipe = Self::new(vec![Rule::new(Action::Compose(parts))]);
        recipe.numbering.order = Order::Taken;
        recipe
    }

    /// Every field the enabled rules, or the numbering, may read.
    pub fn fields(&self) -> Vec<Field> {
        let mut fields: Vec<Field> = self.numbering.order.field().into_iter().collect();
        for rule in self.rules.iter().filter(|rule| rule.enabled) {
            fields.extend(rule.conditions.iter().map(|condition| condition.field));
            let templates = rule.action.template().into_iter().chain(&rule.otherwise);
            fields.extend(templates.flatten().flat_map(Part::fields));
        }
        fields.sort_unstable();
        fields.dedup();
        fields
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, RecipeError> {
        if bytes.len() > MAX_JSON {
            return Err(RecipeError::TooLarge);
        }
        // Editors may save a byte order mark, which JSON does not allow.
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let recipe: Self = serde_json::from_slice(bytes).map_err(RecipeError::Json)?;
        recipe.compile()?;
        Ok(recipe)
    }

    pub fn to_json(&self) -> Result<Vec<u8>, RecipeError> {
        self.compile()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(RecipeError::Json)?;
        if bytes.len() > MAX_JSON {
            return Err(RecipeError::TooLarge);
        }
        Ok(bytes)
    }

    /// Compile once per edit, never once per file. Rule indices include disabled rows.
    /// Every rule works on the name without its extension, which files of one shot
    /// share, or on the extension alone, which each of them keeps its own.
    pub fn can_link(&self) -> bool {
        let rules = self.rules.iter().filter(|rule| rule.enabled);
        let mut scopes = rules.map(|rule| rule.scope.unwrap_or(self.scope));
        let stems = |scope| matches!(scope, Scope::Stem | Scope::LastStem);
        stems(self.scope) && scopes.all(|scope| stems(scope) || scope == Scope::Extension)
    }

    /// The rules working on the extension alone, which a linked file applies to its own.
    pub(super) fn extension_rules(&self) -> Option<Self> {
        let mut only = self.clone();
        for rule in &mut only.rules {
            rule.enabled &= rule.scope.unwrap_or(self.scope) == Scope::Extension;
            rule.scope = Some(Scope::Extension);
        }
        only.rules.iter().any(|rule| rule.enabled).then_some(only)
    }

    pub fn compile(&self) -> Result<Plan, RecipeError> {
        if self.version != Self::VERSION {
            return Err(RecipeError::Version(self.version));
        }
        if self.rules.len() > MAX_RULES {
            return Err(RecipeError::TooLarge);
        }
        let mut steps = Vec::new();
        for (index, rule) in self.rules.iter().enumerate() {
            if !rule.enabled {
                continue;
            }
            let mut pattern = None;
            match &rule.action {
                Action::Replace {
                    search,
                    regex,
                    case_sensitive,
                    replacement,
                    ..
                } => {
                    if search.is_empty() {
                        continue;
                    }
                    let source = if *regex {
                        search.clone()
                    } else {
                        regex::escape(search)
                    };
                    let compiled = RegexBuilder::new(&source)
                        .case_insensitive(!case_sensitive)
                        .size_limit(1024 * 1024)
                        .build()
                        .map_err(|error| RecipeError::Pattern { rule: index, error })?;
                    validate_parts(replacement, regex.then_some(&compiled), index)?;
                    pattern = Some(compiled);
                }
                action => {
                    if let Some(parts) = action.template() {
                        validate_parts(parts, None, index)?
                    }
                }
            }
            if let Some(other) = &rule.otherwise {
                validate_parts(other, None, index)?
            }
            steps.push((index, rule.clone(), pattern));
        }
        Ok(Plan::new(
            self.scope,
            cfg!(windows) || self.windows_names,
            steps,
        ))
    }
}
