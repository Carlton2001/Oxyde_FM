//! What the window calls fields, rules, tests and problems.
use super::template::{display, Names};
use crate::ui::components::dropdown::IconName;
use crate::ui::i18n::{FluentArgs, I18n, Message as M};
use oxyde_lib::commands::batch_rename::{
    readable, Action, Branch, CounterStyle, DateFormat, Field, Missing, Numbers, Order, Part,
    Problem, RowProblem, Rule, Scope, Test,
};

/// The families of the field menu, in their order. A field is in each family whose files
/// may hold it: one section is enough for files of one kind.
pub(super) const FAMILIES: [(M, &[Field]); 4] = [
    (
        M::BatchFamilyFile,
        &[
            Field::Stem,
            Field::Extension,
            Field::Parent,
            Field::Modified,
            Field::Created,
            Field::Size,
        ],
    ),
    (
        M::BatchFamilyPhoto,
        &[
            Field::Taken,
            Field::Dimensions,
            Field::Width,
            Field::Height,
            Field::Megapixels,
            Field::Orientation,
            Field::Duration,
            Field::Make,
            Field::Model,
            Field::Lens,
            Field::Iso,
            Field::Focal,
            Field::Aperture,
            Field::Exposure,
            Field::Title,
            Field::Author,
            Field::Keywords,
            Field::Copyright,
            Field::Rating,
        ],
    ),
    (
        M::BatchFamilyAudio,
        &[
            Field::Track,
            Field::Title,
            Field::Artist,
            Field::Album,
            Field::AlbumArtist,
            Field::Disc,
            Field::Year,
            Field::Genre,
            Field::Duration,
            Field::Copyright,
        ],
    ),
    (
        M::BatchFamilyDocument,
        &[Field::Title, Field::Author, Field::Pages, Field::Keywords],
    ),
];

/// The families whose fields files with these extensions may hold, the first for all.
pub(super) fn families_of<'a>(extensions: impl Iterator<Item = &'a str>) -> [bool; 4] {
    let mut found = [true, false, false, false];
    for extension in extensions {
        let family = match extension.to_ascii_lowercase().as_str() {
            "mp3" | "flac" | "m4a" | "m4b" | "ogg" | "oga" | "opus" | "wav" | "aac" | "aif"
            | "aiff" | "ape" | "wv" | "mpc" => 2,
            "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "pptx" | "pptm" | "ppsx" | "odt"
            | "ods" | "odp" | "odg" | "pdf" => 3,
            other if readable(other) => 1,
            _ => continue,
        };
        found[family] = true;
    }
    found
}

pub(super) fn field(field: Field) -> M {
    match field {
        Field::Stem => M::BatchStem,
        Field::Extension => M::BatchExtension,
        Field::Parent => M::BatchParent,
        Field::Size => M::BatchSize,
        Field::Modified => M::BatchModified,
        Field::Created => M::BatchCreated,
        Field::Taken => M::BatchTaken,
        Field::Width => M::BatchWidth,
        Field::Height => M::BatchHeight,
        Field::Dimensions => M::BatchDimensions,
        Field::Megapixels => M::BatchMegapixels,
        Field::Orientation => M::BatchOrientation,
        Field::Make => M::BatchMake,
        Field::Model => M::BatchCamera,
        Field::Lens => M::BatchLens,
        Field::Iso => M::BatchIso,
        Field::Focal => M::BatchFocal,
        Field::Aperture => M::BatchAperture,
        Field::Exposure => M::BatchExposure,
        Field::Rating => M::BatchRating,
        Field::Keywords => M::BatchKeywords,
        Field::Copyright => M::BatchCopyright,
        Field::Title => M::BatchTitle,
        Field::Artist => M::BatchArtist,
        Field::Album => M::BatchAlbum,
        Field::AlbumArtist => M::BatchAlbumArtist,
        Field::Track => M::BatchTrack,
        Field::Disc => M::BatchDisc,
        Field::Year => M::BatchYear,
        Field::Genre => M::BatchGenre,
        Field::Duration => M::BatchDuration,
        Field::Author => M::BatchAuthor,
        Field::Pages => M::BatchPages,
        Field::Kind => M::BatchKind,
        Field::Today => M::BatchToday,
    }
}

/// A field as a rule first writes it: a file without it is reported.
pub(super) fn part(field: Field) -> Part {
    let missing = Missing::Error;
    if field.is_date() {
        Part::Date {
            field,
            format: DateFormat::Iso,
            pattern: String::new(),
            missing,
        }
    } else {
        Part::Value { field, missing }
    }
}

pub(super) fn counter() -> Part {
    Part::Counter {
        start: 1,
        step: 1,
        width: 3,
        style: CounterStyle::Digits,
    }
}

impl Names for I18n {
    fn name(&self, part: &Part) -> Option<String> {
        let message = match part {
            Part::Text(_) | Part::Capture(_) => return None,
            Part::Current => M::BatchPrevious,
            Part::Counter { .. } => M::BatchCounter,
            Part::Value { field, .. } | Part::Date { field, .. } => self::field(*field),
        };
        Some(self.text(message).to_string())
    }

    fn part(&self, name: &str) -> Option<Part> {
        if name == self.text(M::BatchPrevious).as_ref() {
            return Some(Part::Current);
        }
        if name == self.text(M::BatchCounter).as_ref() {
            return Some(counter());
        }
        if name == self.text(M::BatchToday).as_ref() {
            return Some(part(Field::Today));
        }
        let mut fields = FAMILIES.iter().flat_map(|(_, fields)| fields.iter());
        fields
            .find(|field| self.text(self::field(**field)).as_ref() == name)
            .map(|field| part(*field))
    }
}

/// The kinds of rules offered, each with the settings its card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Replace,
    Add,
    Remove,
    Case,
    Clean,
    Compose,
    Number,
    Pad,
}

impl Kind {
    pub(super) const ALL: [Self; 8] = [
        Self::Replace,
        Self::Add,
        Self::Remove,
        Self::Case,
        Self::Clean,
        Self::Compose,
        Self::Number,
        Self::Pad,
    ];

    pub(super) fn icon(self) -> IconName {
        match self {
            Self::Replace => IconName::Replace,
            Self::Add => IconName::Type,
            Self::Remove => IconName::Eraser,
            Self::Case => IconName::CaseSensitive,
            Self::Clean => IconName::BrushCleaning,
            Self::Compose => IconName::TextCursorInput,
            Self::Number => IconName::ListOrdered,
            Self::Pad => IconName::Hash,
        }
    }

    pub(super) fn of(action: &Action) -> Self {
        match action {
            Action::Replace { .. } => Self::Replace,
            Action::Compose(_) => Self::Compose,
            Action::PadNumbers { .. } => Self::Pad,
            Action::Prefix(parts)
            | Action::Suffix(parts)
            | Action::Insert { text: parts, .. }
            | Action::InsertFromEnd { text: parts, .. } => {
                // A counter with its separator is numbering, whatever its place.
                let others = |part: &Part| !matches!(part, Part::Text(_) | Part::Counter { .. });
                let counts = |part: &Part| matches!(part, Part::Counter { .. });
                if parts.iter().any(counts) && !parts.iter().any(others) {
                    Self::Number
                } else {
                    Self::Add
                }
            }
            Action::Uppercase | Action::Lowercase | Action::TitleCase | Action::SentenceCase => {
                Self::Case
            }
            Action::Clean { .. } => Self::Clean,
            _ => Self::Remove,
        }
    }

    pub(super) fn label(self) -> M {
        match self {
            Self::Replace => M::BatchReplace,
            Self::Add => M::BatchAddText,
            Self::Remove => M::BatchRemoveText,
            Self::Case => M::BatchCase,
            Self::Clean => M::BatchClean,
            Self::Compose => M::BatchCompose,
            Self::Number => M::BatchNumber,
            Self::Pad => M::BatchPad,
        }
    }

    pub(super) fn action(self) -> Action {
        match self {
            Self::Replace => Action::Replace {
                search: String::new(),
                regex: false,
                case_sensitive: false,
                all: true,
                replacement: Vec::new(),
            },
            Self::Add => Action::Suffix(Vec::new()),
            Self::Remove => Action::RemovePrefix(String::new()),
            Self::Case => Action::Lowercase,
            Self::Clean => Action::Clean {
                separators: true,
                accents: false,
            },
            Self::Compose => Action::Compose(vec![Part::Current]),
            Self::Number => Action::Suffix(vec![Part::Text(" ".into()), counter()]),
            Self::Pad => Action::PadNumbers {
                width: 3,
                which: Numbers::All,
            },
        }
    }
}

/// The choices of a "Remove" rule, with the text or the number each keeps.
pub(super) fn removals(action: &Action) -> [Action; 7] {
    let text = match action {
        Action::RemovePrefix(text)
        | Action::RemoveSuffix(text)
        | Action::RemoveBefore(text)
        | Action::RemoveAfter(text) => text.clone(),
        _ => String::new(),
    };
    let count = match action {
        Action::RemoveFirst(count) | Action::RemoveLast(count) => *count,
        Action::RemoveAt { count, .. } => *count,
        _ => 1,
    };
    let position = match action {
        Action::RemoveAt { position, .. } => *position,
        _ => 1,
    };
    [
        Action::RemovePrefix(text.clone()),
        Action::RemoveSuffix(text.clone()),
        Action::RemoveFirst(count),
        Action::RemoveLast(count),
        Action::RemoveAt { position, count },
        Action::RemoveBefore(text.clone()),
        Action::RemoveAfter(text),
    ]
}

pub(super) const CASES: [Action; 4] = [
    Action::Lowercase,
    Action::Uppercase,
    Action::TitleCase,
    Action::SentenceCase,
];

/// The variant of a rule, where its kind offers several.
pub(super) fn variant(action: &Action) -> M {
    match action {
        Action::RemovePrefix(_) => M::BatchPrefix,
        Action::RemoveSuffix(_) => M::BatchSuffix,
        Action::RemoveFirst(_) => M::BatchFirst,
        Action::RemoveLast(_) => M::BatchLast,
        Action::RemoveAt { .. } => M::BatchRemoveAt,
        Action::RemoveBefore(_) => M::BatchBeforeText,
        Action::RemoveAfter(_) => M::BatchAfterText,
        Action::Uppercase => M::BatchUpper,
        Action::TitleCase => M::BatchTitleCase,
        Action::SentenceCase => M::BatchSentenceCase,
        Action::Prefix(_) => M::BatchAtStart,
        Action::Suffix(_) => M::BatchAtEnd,
        Action::Insert { .. } => M::BatchAtPosition,
        Action::InsertFromEnd { .. } => M::BatchAtPositionFromEnd,
        Action::PadNumbers { which, .. } => match which {
            Numbers::All => M::BatchNumbersAll,
            Numbers::First => M::BatchNumbersFirst,
            Numbers::Last => M::BatchNumbersLast,
        },
        _ => M::BatchLower,
    }
}

/// What a closed rule does, in one line.
pub(super) fn summary(rule: &Rule, i18n: &I18n) -> String {
    let quoted = |text: &str| {
        let mut args = FluentArgs::new();
        args.set("text", text.to_owned());
        i18n.text_with_args(M::BatchQuoted, &args).to_string()
    };
    let variant = || i18n.text(variant(&rule.action)).to_string();
    let empty = match &rule.action {
        Action::RemovePrefix(text)
        | Action::RemoveSuffix(text)
        | Action::RemoveBefore(text)
        | Action::RemoveAfter(text) => text.is_empty(),
        action => action.template().is_some_and(|parts| parts.is_empty()),
    };
    let mut text = match &rule.action {
        Action::Replace { search, .. } if search.is_empty() => {
            i18n.text(M::BatchNothingToFind).to_string()
        }
        Action::Replace {
            search,
            regex,
            replacement,
            ..
        } => format!(
            "{} → {}",
            quoted(search),
            quoted(&display(replacement, *regex, i18n))
        ),
        // Replacing by nothing removes: the only rule an empty text means something in.
        action if empty && !matches!(action, Action::Replace { .. }) => {
            i18n.text(M::BatchNoText).to_string()
        }
        Action::RemovePrefix(text)
        | Action::RemoveSuffix(text)
        | Action::RemoveBefore(text)
        | Action::RemoveAfter(text) => format!("{} {}", variant(), quoted(text)),
        Action::RemoveFirst(count) | Action::RemoveLast(count) => {
            format!("{} {count}", variant())
        }
        Action::RemoveAt { position, count } => {
            let mut args = FluentArgs::new();
            args.set("count", *count);
            args.set("position", *position);
            i18n.text_with_args(M::BatchRemoveAtSummary, &args)
                .to_string()
        }
        Action::PadNumbers { width, .. } => {
            let mut args = FluentArgs::new();
            args.set("numbers", variant());
            args.set("digits", *width);
            i18n.text_with_args(M::BatchPadSummary, &args).to_string()
        }
        Action::Prefix(parts) | Action::Suffix(parts) => {
            format!("{} {}", variant(), quoted(&display(parts, false, i18n)))
        }
        Action::Insert { position, text } | Action::InsertFromEnd { position, text } => format!(
            "{} {position} {}",
            variant(),
            quoted(&display(text, false, i18n))
        ),
        Action::Compose(parts) => display(parts, false, i18n),
        Action::Clean {
            separators,
            accents,
        } => [
            (true, M::BatchCleanSpaces),
            (*separators, M::BatchCleanSeparators),
            (*accents, M::BatchCleanAccents),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, message)| i18n.text(message).to_string())
        .collect::<Vec<_>>()
        .join(", "),
        _ => variant(),
    };
    if let Some(scope) = rule.scope {
        text.push_str(" · ");
        text.push_str(i18n.text(self::scope(scope)).as_ref());
    }
    if !rule.conditions.is_empty() {
        text.push_str(" · ");
        text.push_str(i18n.text(M::BatchUnderCondition).as_ref());
    }
    text
}

/// The part a rule works on: its own, or the one of the options, named in a menu.
pub(super) fn rule_scope(own: Option<Scope>, batch: Option<Scope>, i18n: &I18n) -> String {
    match (own, batch) {
        (Some(scope), _) => i18n.text(self::scope(scope)).to_string(),
        (None, Some(batch)) => format!(
            "{} ({})",
            i18n.text(M::BatchAsOptions),
            i18n.text(self::scope(batch))
        ),
        (None, None) => i18n.text(M::BatchAsOptions).to_string(),
    }
}

pub(super) fn scope(scope: Scope) -> M {
    match scope {
        Scope::Stem => M::BatchScope,
        Scope::LastStem => M::BatchLastSuffix,
        Scope::Full => M::BatchFull,
        Scope::Extension => M::BatchExt,
    }
}

pub(super) fn order(order: Order) -> M {
    match order {
        Order::List => M::BatchOrderList,
        Order::Name => M::BatchOrderName,
        Order::Modified => M::BatchModified,
        Order::Taken => M::BatchTaken,
        Order::Track => M::BatchTrack,
        Order::Size => M::BatchSize,
        Order::Created => M::BatchCreated,
    }
}

/// A counter's style by its first three values.
pub(super) fn style(style: CounterStyle) -> String {
    let values = (1..=3).filter_map(|number| style.render(number, 1));
    values.collect::<Vec<_>>().join(", ")
}

/// A date format by its result on one day.
pub(super) fn format(format: DateFormat) -> String {
    format.render("2025-08-14 18:32:04").unwrap_or_default()
}

/// A field compared as a number, with what one unit of the number typed is worth.
pub(super) fn unit(field: Field) -> Option<(u64, &'static str)> {
    Some(match field {
        Field::Size => (1024, "KiB"),
        Field::Width | Field::Height => (1, "px"),
        Field::Megapixels => (1, "MP"),
        Field::Focal => (1, "mm"),
        Field::Duration => (1, "s"),
        Field::Iso
        | Field::Aperture
        | Field::Rating
        | Field::Track
        | Field::Disc
        | Field::Year
        | Field::Pages => (1, ""),
        _ => return None,
    })
}

pub(super) fn test(test: &Test) -> M {
    match test {
        Test::Present => M::BatchIsPresent,
        Test::Absent => M::BatchIsAbsent,
        Test::Equals(_) => M::BatchEquals,
        Test::Contains(_) => M::BatchContains,
        Test::Excludes(_) => M::BatchExcludes,
        Test::StartsWith(_) => M::BatchStartsWith,
        Test::EndsWith(_) => M::BatchEndsWith,
        Test::AtLeast(_) => M::BatchAtLeast,
        Test::Below(_) => M::BatchBelow,
        Test::File => M::BatchIsFile,
        Test::Folder => M::BatchIsFolder,
    }
}

/// The value a test compares with, as typed; `None` where it needs none.
pub(super) fn operand(condition: &Test, field: Field) -> Option<String> {
    match condition {
        Test::Present | Test::Absent | Test::File | Test::Folder => None,
        Test::Equals(text)
        | Test::Contains(text)
        | Test::Excludes(text)
        | Test::StartsWith(text)
        | Test::EndsWith(text) => Some(text.clone()),
        Test::AtLeast(number) | Test::Below(number) => {
            let unit = unit(field).map_or(1, |(unit, _)| unit);
            Some((number / unit).to_string())
        }
    }
}

/// The same test with another value.
pub(super) fn with_operand(condition: &Test, field: Field, text: &str) -> Test {
    let number = || {
        let unit = unit(field).map_or(1, |(unit, _)| unit);
        text.trim().parse::<u64>().unwrap_or(0).saturating_mul(unit)
    };
    match condition {
        Test::Present => Test::Present,
        Test::Absent => Test::Absent,
        Test::Equals(_) => Test::Equals(text.into()),
        Test::Contains(_) => Test::Contains(text.into()),
        Test::Excludes(_) => Test::Excludes(text.into()),
        Test::StartsWith(_) => Test::StartsWith(text.into()),
        Test::EndsWith(_) => Test::EndsWith(text.into()),
        Test::AtLeast(_) => Test::AtLeast(number()),
        Test::Below(_) => Test::Below(number()),
        Test::File => Test::File,
        Test::Folder => Test::Folder,
    }
}

/// The tests that make sense for a field.
pub(super) fn tests(field: Field) -> Vec<Test> {
    if field == Field::Kind {
        return vec![Test::File, Test::Folder];
    }
    let mut tests = Vec::new();
    if !matches!(field, Field::Stem | Field::Parent) {
        tests.extend([Test::Present, Test::Absent]);
    }
    if unit(field).is_some() {
        tests.extend([Test::AtLeast(0), Test::Below(0)]);
        if field != Field::Size {
            tests.push(Test::Equals(String::new()));
        }
    } else {
        tests.extend([
            Test::Contains(String::new()),
            Test::Excludes(String::new()),
            Test::StartsWith(String::new()),
            Test::EndsWith(String::new()),
            Test::Equals(String::new()),
        ]);
    }
    tests
}

pub(super) fn missing(missing: &Missing, i18n: &I18n) -> String {
    match missing {
        Missing::Error => i18n.text(M::BatchFlag).to_string(),
        Missing::SkipRule => i18n.text(M::BatchSkip).to_string(),
        Missing::Literal(_) => i18n.text(M::BatchFixedText).to_string(),
        Missing::Use(other) => i18n.text(field(*other)).to_string(),
    }
}

/// What to correct on a row. `other` names the row asking for the same name.
pub(super) fn problem(
    problem: &RowProblem,
    other: impl Fn(usize) -> String,
    i18n: &I18n,
) -> String {
    let with_field = |message, missing: Field| {
        let mut args = FluentArgs::new();
        args.set("field", i18n.text(field(missing)).to_string());
        i18n.text_with_args(message, &args).to_string()
    };
    let with_error = |message, error: &str| {
        let detail = crate::ui::format::error_detail(error, i18n);
        format!("{} {detail}", i18n.text(message))
    };
    match problem {
        RowProblem::Unreadable(error) => with_error(M::BatchUnreadable, error),
        RowProblem::Folder(error) => with_error(M::BatchFolderUnreadable, error),
        RowProblem::Missing(field) => with_field(M::BatchMissingField, *field),
        RowProblem::Unsupported(field) => with_field(M::BatchUnsupported, *field),
        RowProblem::Failed(field, _) => with_field(M::BatchReadFailed, *field),
        RowProblem::Name(Problem::Missing(field)) => with_field(M::BatchMissingField, *field),
        RowProblem::Name(Problem::InvalidName) => i18n.text(M::BatchInvalidName).to_string(),
        RowProblem::Name(Problem::TooLong) => i18n.text(M::BatchTooLong).to_string(),
        RowProblem::Name(Problem::CounterOverflow) => i18n.text(M::BatchOverflow).to_string(),
        RowProblem::Name(Problem::CounterUnderflow) => i18n.text(M::BatchUnderflow).to_string(),
        RowProblem::Suffix(suffix) => {
            let mut args = FluentArgs::new();
            args.set("suffix", suffix.clone());
            i18n.text_with_args(M::BatchKeepExtension, &args)
                .to_string()
        }
        RowProblem::Duplicate(row) => {
            let mut args = FluentArgs::new();
            args.set("name", other(*row));
            i18n.text_with_args(M::BatchDuplicate, &args).to_string()
        }
        RowProblem::Occupied => i18n.text(M::BatchOccupied).to_string(),
        RowProblem::CaseOnly => i18n.text(M::BatchCaseOnly).to_string(),
        RowProblem::Cycle => i18n.text(M::BatchCycle).to_string(),
        RowProblem::Vanished => i18n.text(M::BatchVanished).to_string(),
        RowProblem::Unprotected => i18n.text(M::BatchUnprotected).to_string(),
    }
}

/// Why a file system refuses, for the problems it alone causes.
pub(super) fn problem_detail(problem: &RowProblem, i18n: &I18n) -> Option<String> {
    let message = match problem {
        RowProblem::CaseOnly => M::BatchCaseOnlyDetail,
        RowProblem::Unprotected => M::BatchUnprotectedDetail,
        _ => return None,
    };
    Some(i18n.text(message).to_string())
}

/// Why a step left the name as it was, when its rule did not simply apply.
pub(super) fn branch(branch: Branch) -> Option<M> {
    match branch {
        Branch::Applied => None,
        Branch::Otherwise => Some(M::BatchStepOtherwise),
        Branch::NotMet => Some(M::BatchStepNotMet),
        Branch::Skipped => Some(M::BatchStepSkipped),
    }
}

#[cfg(test)]
#[path = "tests/labels.rs"]
mod tests;
