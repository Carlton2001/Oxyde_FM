use super::super::{Action, CounterStyle, Missing, Order, Part, Problem, Recipe, RowProblem, Rule};
use super::*;
use std::fs;

struct Batch {
    root: tempfile::TempDir,
    request: Request,
    cache: Cache,
}

impl Batch {
    fn new(names: &[&str], actions: Vec<Action>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let paths = names
            .iter()
            .map(|name| {
                let path = root.path().join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, name).unwrap();
                path
            })
            .collect();
        Self {
            root,
            request: Request {
                paths: Arc::new(paths),
                recipe: Recipe::new(actions.into_iter().map(Rule::new).collect()),
                excluded: HashSet::new(),
                manual: HashMap::new(),
                number_duplicates: false,
                orientation: ["Landscape", "Portrait", "Square"].map(str::to_owned),
                sample: None,
            },
            cache: Cache::default(),
        }
    }

    fn evaluate(&self) -> Evaluation {
        evaluate(&self.request, &self.cache, &Progress::default(), &unread).unwrap()
    }

    fn names(&self) -> Vec<String> {
        self.evaluate()
            .rows
            .into_iter()
            .map(|row| row.name)
            .collect()
    }

    /// Gives a file the fields a worker would have read.
    fn media(&self, name: &str, fields: &[(Field, &str)]) {
        let path = self.root.path().join(name);
        let source = Arc::new(Source::capture(path.clone()).unwrap());
        let fields = fields
            .iter()
            .map(|(field, value)| (*field, (*value).to_owned()))
            .collect();
        let media = Some(Arc::new(Media::Read(fields)));
        self.cache.entries().insert(path, Entry { source, media });
    }
}

/// The tests give their fields to the files of a readable kind.
fn unread(_: &Path) -> Media {
    Media::Unsupported
}

fn counter() -> Part {
    Part::Counter {
        start: 1,
        step: 1,
        width: 2,
        style: CounterStyle::Digits,
    }
}

fn value(field: Field) -> Part {
    Part::Value {
        field,
        missing: Missing::Error,
    }
}

#[test]
fn a_row_in_error_leaves_the_others_previewed() {
    let mut batch = Batch::new(&["a.txt", "b.txt", "c.txt"], vec![Action::Uppercase]);
    let absent = batch.root.path().join("absent.txt");
    let mut paths = (*batch.request.paths).clone();
    paths.insert(0, absent.clone());
    batch.request.paths = Arc::new(paths);
    let result = batch.evaluate();
    assert!(matches!(
        result.rows[0].problem,
        Some(RowProblem::Unreadable(_))
    ));
    assert_eq!(result.rows[3].name, "C.txt");
    assert_eq!(result.changed(), 3);
    assert!(result.changes.is_empty());
    batch.request.excluded.insert(absent);
    assert_eq!(batch.evaluate().changes.len(), 3);
}

#[test]
fn both_rows_of_a_duplicate_are_marked_until_numbered() {
    let compose = Action::Compose(vec![Part::Text("x".into())]);
    let mut batch = Batch::new(&["a.txt", "b.txt", "c.md"], vec![compose]);
    let result = batch.evaluate();
    assert_eq!(result.rows[0].problem, Some(RowProblem::Duplicate(1)));
    assert_eq!(result.rows[1].problem, Some(RowProblem::Duplicate(0)));
    assert_eq!(result.rows[2].problem, None);
    batch.request.number_duplicates = true;
    let result = batch.evaluate();
    assert_eq!(result.rows[1].name, "x (1).txt");
    assert_eq!(result.changes.len(), 3);
}

#[test]
fn an_unreadable_kind_is_told_from_a_missing_field() {
    let batch = Batch::new(
        &["a.txt", "b.jpg"],
        vec![Action::Prefix(vec![value(Field::Taken)])],
    );
    batch.media("b.jpg", &[(Field::Width, "100")]);
    let result = batch.evaluate();
    assert_eq!(
        result.rows[0].problem,
        Some(RowProblem::Unsupported(Field::Taken))
    );
    assert_eq!(
        result.rows[1].problem,
        Some(RowProblem::Missing(Field::Taken))
    );
    assert_eq!(result.coverage[&Field::Taken], 0);
}

#[test]
fn counters_follow_the_chosen_order_and_folder() {
    let action = Action::Prefix(vec![counter(), Part::Text("-".into())]);
    let mut batch = Batch::new(&["one/b.txt", "one/a.txt", "two/c.txt"], vec![action]);
    assert_eq!(batch.names(), ["01-b.txt", "02-a.txt", "03-c.txt"]);
    batch.request.recipe.numbering.order = Order::Name;
    assert_eq!(batch.names(), ["02-b.txt", "01-a.txt", "03-c.txt"]);
    batch.request.recipe.numbering.per_folder = true;
    assert_eq!(batch.names(), ["02-b.txt", "01-a.txt", "01-c.txt"]);
    let first = batch.request.paths[1].clone();
    batch.request.excluded.insert(first);
    assert_eq!(batch.names(), ["01-b.txt", "a.txt", "01-c.txt"]);
    let preview = batch.evaluate();
    super::super::execute(
        preview.changes,
        &crate::models::HistoryManager::new(),
        &Progress::default(),
    )
    .unwrap();
    for (path, row) in batch.request.paths.iter().zip(preview.rows) {
        let displayed = path.with_file_name(row.name);
        assert_eq!(
            fs::read_to_string(displayed).unwrap(),
            path.strip_prefix(batch.root.path())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        );
    }
}

#[test]
fn files_without_the_field_are_numbered_last() {
    let action = Action::Compose(vec![counter()]);
    let mut batch = Batch::new(&["a.jpg", "b.jpg", "c.jpg"], vec![action]);
    batch.request.recipe.numbering.order = Order::Taken;
    batch.media("a.jpg", &[]);
    batch.media("b.jpg", &[(Field::Taken, "2025-08-14 10:00:00")]);
    batch.media("c.jpg", &[(Field::Taken, "2025-08-14 09:00:00")]);
    assert_eq!(batch.names(), ["03.jpg", "02.jpg", "01.jpg"]);
}

#[test]
fn a_descending_order_keeps_files_without_the_field_last() {
    let action = Action::Compose(vec![counter()]);
    let mut batch = Batch::new(&["a.jpg", "b.jpg", "c.jpg"], vec![action]);
    batch.request.recipe.numbering.order = Order::Taken;
    batch.request.recipe.numbering.descending = true;
    batch.media("a.jpg", &[]);
    batch.media("b.jpg", &[(Field::Taken, "2025-08-14 10:00:00")]);
    batch.media("c.jpg", &[(Field::Taken, "2025-08-14 09:00:00")]);
    assert_eq!(batch.names(), ["03.jpg", "01.jpg", "02.jpg"]);
}

#[test]
fn counters_can_follow_sizes() {
    let action = Action::Compose(vec![counter()]);
    let mut batch = Batch::new(&["a.txt", "b.txt", "c.txt"], vec![action]);
    for (name, size) in [("a.txt", 30), ("b.txt", 9), ("c.txt", 200)] {
        fs::write(batch.root.path().join(name), vec![b'x'; size]).unwrap();
    }
    batch.request.recipe.numbering.order = Order::Size;
    assert_eq!(batch.names(), ["02.txt", "01.txt", "03.txt"]);
    batch.request.recipe.numbering.descending = true;
    assert_eq!(batch.names(), ["02.txt", "03.txt", "01.txt"]);
}

/// A counter of the given step, width and style.
fn counting(start: u64, step: i64, width: u8, style: CounterStyle) -> Action {
    let counter = Part::Counter {
        start,
        step,
        width,
        style,
    };
    Action::Compose(vec![counter])
}

#[test]
fn an_automatic_width_fits_the_last_number_of_each_counter() {
    let mut names: Vec<String> = (0..10).map(|index| format!("one/{index}.txt")).collect();
    names.extend(["two/a.txt".into(), "two/b.txt".into()]);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let action = counting(1, 1, 0, CounterStyle::Digits);
    let mut batch = Batch::new(&names, vec![action]);
    let numbered = batch.names();
    assert_eq!(numbered[0], "01.txt");
    assert_eq!(numbered[11], "12.txt");
    batch.request.recipe.numbering.per_folder = true;
    let numbered = batch.names();
    assert_eq!(numbered[9], "10.txt");
    assert_eq!(numbered[10..], ["1.txt", "2.txt"]);
}

#[test]
fn a_counter_counts_down_and_stops_below_zero() {
    let action = counting(2, -1, 0, CounterStyle::Digits);
    let batch = Batch::new(&["a.txt", "b.txt", "c.txt", "d.txt"], vec![action]);
    let result = batch.evaluate();
    let names: Vec<&str> = result.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names[..3], ["2.txt", "1.txt", "0.txt"]);
    assert_eq!(
        result.rows[3].problem,
        Some(RowProblem::Name(Problem::CounterUnderflow))
    );
}

#[test]
fn a_counter_of_letters_goes_on_after_z() {
    let names: Vec<String> = (0..28).map(|index| format!("{index:02}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let action = counting(1, 1, 3, CounterStyle::Lower);
    let mut batch = Batch::new(&names, vec![action]);
    let numbered = batch.names();
    assert_eq!(numbered[..2], ["a.txt", "b.txt"]);
    assert_eq!(numbered[25..], ["z.txt", "aa.txt", "ab.txt"]);
    batch.request.recipe.rules[0].action = counting(2, -1, 3, CounterStyle::Upper);
    let result = batch.evaluate();
    assert_eq!(result.rows[1].name, "A.txt");
    assert_eq!(
        result.rows[2].problem,
        Some(RowProblem::Name(Problem::CounterUnderflow))
    );
}

#[test]
fn a_rule_numbers_only_the_files_it_applies_to() {
    let action = Action::Suffix(vec![counter()]);
    let mut batch = Batch::new(&["xa.txt", "b.txt", "xc.txt"], vec![action]);
    batch.request.recipe.rules[0].conditions = vec![super::super::Condition {
        field: Field::Stem,
        test: super::super::Test::StartsWith("x".into()),
    }];
    assert_eq!(batch.names(), ["xa01.txt", "b.txt", "xc02.txt"]);
}

#[test]
fn a_kind_condition_numbers_the_files_and_leaves_the_folders() {
    use super::super::{Condition, Test};
    let action = Action::Suffix(vec![counter()]);
    let mut batch = Batch::new(&["a.txt", "c.txt"], vec![action]);
    let folder = batch.root.path().join("b");
    fs::create_dir(&folder).unwrap();
    let mut paths = batch.request.paths.to_vec();
    paths.insert(1, folder);
    batch.request.paths = Arc::new(paths);
    batch.request.recipe.rules[0].conditions = vec![Condition {
        field: Field::Kind,
        test: Test::File,
    }];
    assert_eq!(batch.names(), ["a01.txt", "b", "c02.txt"]);
    batch.request.recipe.rules[0].conditions[0].test = Test::Folder;
    assert_eq!(batch.names(), ["a.txt", "b01", "c.txt"]);
}

#[test]
fn linked_files_share_a_name_a_number_and_their_fields() {
    let action = Action::Compose(vec![value(Field::Taken), Part::Text(" ".into()), counter()]);
    let names = ["d.jpg", "d.NEF", "d.NEF.xmp", "e.jpg", "notes.txt"];
    let mut batch = Batch::new(&names, vec![action]);
    batch.request.recipe.link_files = true;
    batch.media("d.jpg", &[(Field::Taken, "2025-08-14 10:00:00")]);
    batch.media("d.NEF", &[]);
    batch.media("d.NEF.xmp", &[]);
    batch.media("e.jpg", &[(Field::Taken, "2025-08-15")]);
    let notes = batch.request.paths[4].clone();
    batch.request.excluded.insert(notes);
    let expected = [
        "2025-08-14 01.jpg",
        "2025-08-14 01.NEF",
        "2025-08-14 01.NEF.xmp",
        "2025-08-15 02.jpg",
        "notes.txt",
    ];
    let result = batch.evaluate();
    assert_eq!(result.groups, 1);
    let shown: Vec<_> = result.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(shown, expected);
    let steps = explain(&batch.request, &batch.cache, &result, 2);
    assert_eq!(steps[0].after, "2025-08-14 01");
    // A name typed for one of them is the name of all.
    let raw = batch.request.paths[1].clone();
    batch.request.manual.insert(raw, "Port.NEF".into());
    assert_eq!(batch.names()[..3], ["Port.jpg", "Port.NEF", "Port.NEF.xmp"]);
}

#[test]
fn a_linked_file_keeps_its_extension_or_holds_the_batch() {
    let names = ["d.jpg", "d.NEF", "d.NEF.xmp"];
    let mut batch = Batch::new(&names, vec![Action::Uppercase]);
    batch.request.recipe.link_files = true;
    let paths = batch.request.paths.clone();
    for (row, typed, suffix) in [(0, "Port.tif", ".jpg"), (2, "Port.xmp", ".NEF.xmp")] {
        batch.request.manual = [(paths[row].clone(), typed.into())].into();
        let result = batch.evaluate();
        assert!(result.changes.is_empty());
        for (other, state) in result.rows.iter().enumerate() {
            let problem = (other == row).then(|| RowProblem::Suffix(suffix.into()));
            assert_eq!(state.problem, problem);
        }
        assert!(result.rows[row].manual);
        assert_eq!(result.rows[row].name, typed);
        assert_eq!(result.rows[1].name, "D.NEF");
    }
    // Alone, the file takes the name typed.
    batch.request.recipe.link_files = false;
    batch.request.manual = [(paths[0].clone(), "Port.tif".into())].into();
    assert_eq!(batch.names()[0], "Port.tif");
}

#[test]
fn a_typed_name_is_checked_and_keeps_its_number() {
    let action = Action::Compose(vec![counter()]);
    let mut batch = Batch::new(&["a.txt", "b.txt"], vec![action]);
    let first = batch.request.paths[0].clone();
    batch.request.manual.insert(first.clone(), "free.md".into());
    let result = batch.evaluate();
    assert!(result.rows[0].manual && result.rows[0].extension_changed);
    assert_eq!(result.rows[1].name, "02.txt");
    batch.request.manual.insert(first, "a/b".into());
    let result = batch.evaluate();
    assert_eq!(
        result.rows[0].problem,
        Some(RowProblem::Name(Problem::InvalidName))
    );
}

#[test]
fn a_stopped_reading_gives_no_preview() {
    let batch = Batch::new(&["a.txt"], vec![Action::Uppercase]);
    let progress = Progress::default();
    progress.cancel();
    assert!(evaluate(&batch.request, &batch.cache, &progress, &unread).is_none());
}

/// Run with `--release --ignored --nocapture`: the aim is 100 ms after an edit.
#[test]
#[ignore]
fn measure_ten_thousand_names() {
    let names: Vec<String> = (0..10_000)
        .map(|index| format!("IMG_{index}.JPG"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let batch = Batch::new(
        &names,
        vec![
            Action::RemovePrefix("IMG_".into()),
            Action::Suffix(vec![Part::Text("-".into()), counter()]),
        ],
    );
    for label in ["first", "edited"] {
        let start = std::time::Instant::now();
        assert_eq!(batch.evaluate().changes.len(), 10_000);
        println!("{label}: {:?}", start.elapsed());
    }
}

#[test]
fn linked_files_keep_their_number_under_a_rule_on_extensions() {
    let counter = Action::Suffix(vec![Part::Text(" ".into()), counter()]);
    let mut extensions = Rule::new(Action::Lowercase);
    extensions.scope = Some(super::super::Scope::Extension);
    let mut batch = Batch::new(
        &["DSC_1.NEF", "DSC_1.JPG", "DSC_1.NEF.XMP", "x.TXT"],
        vec![counter],
    );
    batch.request.recipe.rules.push(extensions);
    assert!(batch.request.recipe.can_link());
    assert_eq!(
        batch.names(),
        [
            "DSC_1 01.nef",
            "DSC_1 01.jpg",
            "DSC_1 01.NEF.xmp",
            "x 02.txt"
        ]
    );
    // A rule on the whole name parts them: each file is named on its own.
    batch.request.recipe.rules[1].scope = Some(super::super::Scope::Full);
    assert!(!batch.request.recipe.can_link());
    assert_eq!(batch.names()[1], "dsc_1 02.jpg");
}
