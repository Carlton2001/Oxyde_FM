use super::*;

#[test]
fn photo_preset_formats_the_selected_date_and_keeps_extension() {
    let r = Recipe::photos_by_date(
        "Bretagne".into(),
        DateFormat::DayFirst,
        Missing::Use(Field::Modified),
    );
    let fields = [
        (Field::Taken, "2025-02-29"),
        (Field::Modified, "2025-08-20"),
    ];
    let result = preview(&r, "photo.JPG", &fields).unwrap();
    assert_eq!(result.name, "Bretagne 20-08-2025 001.JPG");
    assert_eq!(result.substitutions, [(Field::Taken, Field::Modified)]);
    let r = Recipe::photos_by_date(String::new(), DateFormat::Compact, Missing::Error);
    assert_eq!(
        preview(&r, "photo.jpg", &[]),
        Err(Problem::Missing(Field::Taken))
    );
    assert_eq!(
        preview(&r, "photo.jpg", &[(Field::Taken, "2024-02-29")])
            .unwrap()
            .name,
        "20240229 001.jpg"
    );
}

fn recipe(actions: Vec<Action>) -> Recipe {
    Recipe::new(actions.into_iter().map(Rule::new).collect())
}

fn preview(r: &Recipe, name: &str, fields: &[(Field, &str)]) -> Result<Preview, Problem> {
    let metadata = fields.iter().map(|(k, s)| (*k, s.to_string())).collect();
    r.compile().unwrap().preview(
        &Item {
            name,
            is_dir: false,
            metadata: &metadata,
        },
        0,
    )
}

fn replace(search: &str, regex: bool, replacement: Vec<Part>) -> Action {
    Action::Replace {
        search: search.into(),
        regex,
        case_sensitive: false,
        all: true,
        replacement,
    }
}

#[test]
fn photo_recipe_round_trip_and_fallback() {
    let r = recipe(vec![
        Action::RemovePrefix("IMG_".into()),
        replace("_", false, vec![Part::Text("-".into())]),
        Action::Lowercase,
        Action::Suffix(vec![
            Part::Text("-".into()),
            Part::Value {
                field: Field::Taken,
                missing: Missing::Use(Field::Modified),
            },
        ]),
    ]);
    let restored = Recipe::from_json(&r.to_json().unwrap()).unwrap();
    let result = preview(
        &restored,
        "IMG_LE_SILLON.JPG",
        &[(Field::Modified, "2025-08-20")],
    )
    .unwrap();
    assert_eq!(result.name, "le-sillon-2025-08-20.JPG");
    assert_eq!(result.substitutions, [(Field::Taken, Field::Modified)]);
    let result = preview(
        &restored,
        "IMG_LE_SILLON.JPG",
        &[(Field::Modified, "later"), (Field::Taken, "2025-08-14")],
    )
    .unwrap();
    assert_eq!(result.name, "le-sillon-2025-08-14.JPG");
    assert!(result.substitutions.is_empty());
}

#[test]
fn missing_fields_skip_whole_suffix_or_block() {
    let mut r = recipe(vec![Action::Suffix(vec![
        Part::Text("-".into()),
        Part::Value {
            field: Field::Taken,
            missing: Missing::SkipRule,
        },
    ])]);
    assert_eq!(preview(&r, "photo.jpg", &[]).unwrap().name, "photo.jpg");
    r.rules[0].action = Action::Suffix(vec![Part::Value {
        field: Field::Taken,
        missing: Missing::Error,
    }]);
    assert_eq!(
        preview(&r, "photo.jpg", &[]),
        Err(Problem::Missing(Field::Taken))
    );
}

#[test]
fn preserves_hidden_names_and_compound_extensions() {
    let mut r = recipe(vec![Action::Uppercase]);
    for (name, expected) in [
        (".bashrc", ".BASHRC"),
        (".env.local", ".ENV.local"),
        ("été.tar.Gz", "ÉTÉ.tar.Gz"),
        ("notes", "NOTES"),
    ] {
        assert_eq!(preview(&r, name, &[]).unwrap().name, expected);
    }
    let item = Item {
        name: "v1.txt",
        is_dir: true,
        metadata: &BTreeMap::new(),
    };
    assert_eq!(
        r.compile().unwrap().preview(&item, 0).unwrap().name,
        "V1.TXT"
    );
    r.scope = Scope::Extension;
    assert_eq!(
        r.compile().unwrap().preview(&item, 0).unwrap().name,
        "v1.txt"
    );
    assert_eq!(preview(&r, ".bashrc", &[]).unwrap().name, ".bashrc");
    assert_eq!(preview(&r, "é.txt", &[]).unwrap().name, "é.TXT");
}

#[test]
fn literal_and_capture_replacements_keep_dollar_signs() {
    let r = recipe(vec![replace(".", false, vec![Part::Text("$1".into())])]);
    assert_eq!(preview(&r, "a.b.c.txt", &[]).unwrap().name, "a$1b$1c.txt");
    let r = recipe(vec![replace(
        "^(?P<family>.+), (.+)$",
        true,
        vec![
            Part::Capture("2".into()),
            Part::Text(" ".into()),
            Part::Capture("family".into()),
        ],
    )]);
    assert_eq!(
        preview(&r, "Martin, Léa.txt", &[]).unwrap().name,
        "Léa Martin.txt"
    );
}

#[test]
fn invalid_rules_are_located_before_preview() {
    let mut r = recipe(vec![
        replace("(", true, vec![]),
        replace("(a)", true, vec![Part::Capture("2".into())]),
    ]);
    assert!(matches!(
        r.compile(),
        Err(RecipeError::Pattern { rule: 0, .. })
    ));
    r.rules[0].enabled = false;
    assert!(matches!(
        r.compile(),
        Err(RecipeError::Capture { rule: 1, .. })
    ));
    r.version = 99;
    assert!(matches!(r.compile(), Err(RecipeError::Version(99))));
}

#[test]
fn all_or_any_can_use_previous_result_in_else_branch() {
    let mut r = recipe(vec![
        Action::Lowercase,
        Action::Suffix(vec![Part::Text("-OK".into())]),
    ]);
    r.rules[1].conditions = vec![
        Condition {
            field: Field::Width,
            test: Test::AtLeast(3840),
        },
        Condition {
            field: Field::Taken,
            test: Test::Present,
        },
    ];
    r.rules[1].otherwise = Some(vec![Part::Current, Part::Text("-other".into())]);
    let fields = [(Field::Width, "4096")];
    assert_eq!(
        preview(&r, "TEST.JPG", &fields).unwrap().name,
        "test-other.JPG"
    );
    r.rules[1].any = true;
    assert_eq!(
        preview(&r, "TEST.JPG", &fields).unwrap().name,
        "test-OK.JPG"
    );
}

#[test]
fn numbering_is_deterministic_and_checked() {
    let plan = recipe(vec![Action::Prefix(vec![Part::Counter {
        start: 1,
        step: 2,
        width: 3,
        style: CounterStyle::Digits,
    }])])
    .compile()
    .unwrap();
    let item = Item {
        name: "a.txt",
        is_dir: false,
        metadata: &BTreeMap::new(),
    };
    for (i, name) in [(2, "005a.txt"), (0, "001a.txt"), (500, "1001a.txt")] {
        assert_eq!(plan.preview(&item, i).unwrap().name, name);
    }
    assert_eq!(plan.preview(&item, u64::MAX), Err(Problem::CounterOverflow));
}

#[test]
fn metadata_cannot_create_paths_or_expand_unboundedly() {
    let r = recipe(vec![Action::Compose(vec![Part::Value {
        field: Field::Artist,
        missing: Missing::Error,
    }])]);
    let result = preview(&r, "song.mp3", &[(Field::Artist, "AC/DC")]).unwrap();
    assert_eq!(result.name, "AC-DC.mp3");
    assert!(result.adapted);
    let r = recipe(vec![
        Action::Compose(vec![Part::Current, Part::Current]);
        20
    ]);
    assert_eq!(preview(&r, "x", &[]), Err(Problem::TooLong));
}

#[test]
fn names_are_cut_and_cased_by_visible_characters() {
    let name = |action| {
        preview(&recipe(vec![action]), "e\u{301}tE d'été_01.JPG", &[])
            .unwrap()
            .name
    };
    assert_eq!(name(Action::RemoveFirst(1)), "tE d'été_01.JPG");
    assert_eq!(name(Action::RemoveLast(3)), "e\u{301}tE d'été.JPG");
    assert_eq!(name(Action::RemoveLast(0)), "e\u{301}tE d'été_01.JPG");
    assert_eq!(name(Action::RemoveBefore(" ".into())), "d'été_01.JPG");
    assert_eq!(
        name(Action::RemoveAfter("_".into())),
        "e\u{301}tE d'été.JPG"
    );
    assert_eq!(
        name(Action::RemoveAfter("#".into())),
        "e\u{301}tE d'été_01.JPG"
    );
    let text = |text: &str| vec![Part::Text(text.into())];
    let insert = Action::Insert {
        position: 1,
        text: text("-"),
    };
    assert_eq!(name(insert), "e\u{301}-tE d'été_01.JPG");
    assert_eq!(name(Action::SentenceCase), "E\u{301}te d'été_01.JPG");
    let clean = Action::Clean {
        separators: true,
        accents: true,
    };
    assert_eq!(name(clean), "etE d'ete 01.JPG");
    let title = recipe(vec![Action::TitleCase]);
    assert_eq!(
        preview(&title, "l'été à LA mer.jpg", &[]).unwrap().name,
        "L'été À La Mer.jpg"
    );
    let decomposed = "l'e\u{301}te\u{301} a\u{300} la mer.jpg";
    assert_eq!(
        preview(&title, decomposed, &[]).unwrap().name,
        "L'e\u{301}te\u{301} A\u{300} La Mer.jpg"
    );
}

#[test]
fn an_emptied_name_is_refused_and_an_untouched_one_never_is() {
    let remove = recipe(vec![Action::RemoveFirst(99)]);
    assert_eq!(preview(&remove, "a.txt", &[]), Err(Problem::InvalidName));
    let same = recipe(vec![Action::RemovePrefix("x".into())]);
    assert_eq!(preview(&same, "CON.txt", &[]).unwrap().name, "CON.txt");
}

#[test]
fn dates_show_only_the_time_they_hold() {
    let date = DateFormat::DateTime;
    assert_eq!(
        date.render("2025-08-14 18:32:04").as_deref(),
        Some("2025-08-14_18-32-04")
    );
    assert_eq!(date.render("2025-08-14"), None);
    assert_eq!(
        DateFormat::YearMonth.render("2025-08-14").as_deref(),
        Some("2025-08")
    );
    let value = |field| {
        vec![Part::Value {
            field,
            missing: Missing::Error,
        }]
    };
    let fields = [
        (Field::Modified, "2025-08-14 18:32:04"),
        (Field::Duration, "3723"),
    ];
    let name = |field| {
        let recipe = recipe(vec![Action::Compose(value(field))]);
        preview(&recipe, "a.txt", &fields).unwrap().name
    };
    assert_eq!(name(Field::Modified), "2025-08-14.txt");
    assert_eq!(name(Field::Duration), "1h02m03s.txt");
}

#[test]
fn text_conditions_ignore_case_and_numbers_take_decimals() {
    let holds = |test, value| {
        let field = Field::Aperture;
        Condition { field, test }.matches(value)
    };
    assert!(holds(Test::StartsWith("img".into()), Some("IMG_1")));
    assert!(holds(Test::EndsWith("É".into()), Some("café")));
    assert!(holds(Test::Excludes("x".into()), None));
    assert!(!holds(Test::Contains("x".into()), None));
    assert!(holds(Test::Below(3), Some("2.8")));
    assert!(!holds(Test::AtLeast(3), Some("2.8")));
}

#[test]
fn each_step_is_explained() {
    let mut r = recipe(vec![
        Action::Lowercase,
        Action::Uppercase,
        Action::Suffix(vec![Part::Value {
            field: Field::Taken,
            missing: Missing::SkipRule,
        }]),
        Action::RemoveFirst(1),
    ]);
    r.rules[0].enabled = false;
    r.rules[3].conditions = vec![Condition {
        field: Field::Stem,
        test: Test::Contains("z".into()),
    }];
    let metadata = BTreeMap::new();
    let item = Item {
        name: "ab.txt",
        is_dir: false,
        metadata: &metadata,
    };
    let steps = r.compile().unwrap().explain(&item, Counts::default());
    let shown: Vec<_> = steps
        .iter()
        .map(|step| (step.rule, step.after.as_str(), step.branch))
        .collect();
    assert_eq!(
        shown,
        [
            (1, "AB", Branch::Applied),
            (2, "AB", Branch::Skipped),
            (3, "AB", Branch::NotMet),
        ]
    );
}

#[test]
fn recipes_of_the_first_version_still_load() {
    let json = r#"{"version":1,"scope":"stem","rules":[{"enabled":true,"action":
        {"suffix":[{"text":"-"},{"date":{"field":"taken","format":"iso","missing":{"use":"modified"}}}]},
        "conditions":[{"field":"width","test":{"at_least":800}},{"field":"taken","test":"present"}]},
        {"enabled":true,"action":"lowercase"}]}"#;
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend(json.as_bytes());
    let recipe = Recipe::from_json(&bytes).unwrap();
    assert_eq!(recipe.rules.len(), 2);
    assert!(!recipe.link_files);
    assert_eq!(
        recipe.fields(),
        [Field::Modified, Field::Taken, Field::Width]
    );
}

#[test]
fn a_new_recipe_keeps_files_of_one_shot_together() {
    assert!(Recipe::new(Vec::new()).link_files);
}

#[test]
fn a_draft_of_another_version_is_dropped() {
    let draft = Draft {
        recipe: recipe(vec![Action::Uppercase]),
        name: Some("Photos".into()),
        number_duplicates: true,
    };
    let value = serde_json::to_value(&draft).unwrap();
    assert_eq!(Draft::from_value(value.clone()), Some(draft));
    let mut later = value;
    later["recipe"]["version"] = 2.into();
    assert_eq!(Draft::from_value(later), None);
    assert_eq!(Draft::from_value(serde_json::json!({ "recipe": 3 })), None);
}

#[test]
fn text_is_inserted_and_removed_at_a_position_counted_in_characters() {
    let insert = |position| Action::InsertFromEnd {
        position,
        text: vec![Part::Text("-".into())],
    };
    let remove = |position, count| Action::RemoveAt { position, count };
    for (action, expected) in [
        (insert(2), "été-25.txt"),
        (insert(0), "été25-.txt"),
        (insert(9), "-été25.txt"),
        (remove(1, 2), "é25.txt"),
        (remove(3, 9), "été.txt"),
        (remove(9, 1), "été25.txt"),
    ] {
        let name = preview(&recipe(vec![action.clone()]), "été25.txt", &[]);
        assert_eq!(name.unwrap().name, expected, "{action:?}");
    }
}

#[test]
fn numbers_in_the_name_are_padded_as_chosen() {
    let pad = |which| Action::PadNumbers { width: 3, which };
    for (which, expected) in [
        (Numbers::All, "img001_v002 (1234).jpg"),
        (Numbers::First, "img001_v2 (1234).jpg"),
        (Numbers::Last, "img1_v2 (1234).jpg"),
    ] {
        let name = preview(&recipe(vec![pad(which)]), "img1_v2 (1234).jpg", &[]);
        assert_eq!(name.unwrap().name, expected);
    }
    let name = preview(&recipe(vec![pad(Numbers::Last)]), "track 7.mp3", &[]);
    assert_eq!(name.unwrap().name, "track 007.mp3");
    let name = preview(&recipe(vec![pad(Numbers::All)]), "notes.txt", &[]);
    assert_eq!(name.unwrap().name, "notes.txt");
}

#[test]
fn removing_accents_also_spells_out_latin_letters_with_inner_marks() {
    let clean = Action::Clean {
        separators: false,
        accents: true,
    };
    let name = preview(&recipe(vec![clean]), "Łódź Ærø Œuvre Straße þorn.txt", &[]);
    assert_eq!(name.unwrap().name, "Lodz AEro OEuvre Strasse thorn.txt");
}

#[test]
fn a_custom_date_format_writes_its_pattern() {
    let custom = |pattern: &str, value| DateFormat::custom(pattern, value);
    let value = "2025-08-04 07:05:09";
    assert_eq!(custom("%Y.%m.%d", value).as_deref(), Some("2025.08.04"));
    assert_eq!(
        custom("%y%m%d_%Hh%M-%S", value).as_deref(),
        Some("250804_07h05-09")
    );
    // Codes it does not know and a lone percent sign stay as they are.
    assert_eq!(custom("100%% %q %", value).as_deref(), Some("100% %q %"));
    assert_eq!(custom("%H", "2025-08-04"), None);
    assert_eq!(custom("%Y", "not a date"), None);
    let date = Part::Date {
        field: Field::Taken,
        format: DateFormat::Custom,
        pattern: "%d-%m".into(),
        missing: Missing::Error,
    };
    let recipe = recipe(vec![Action::Compose(vec![date])]);
    let fields = [(Field::Taken, value)];
    assert_eq!(
        preview(&recipe, "a.jpg", &fields).unwrap().name,
        "04-08.jpg"
    );
}

#[test]
fn todays_date_is_the_plans_own() {
    let before = chrono::Local::now().format("%Y-%m-%d").to_string();
    let today = Part::Date {
        field: Field::Today,
        format: DateFormat::Iso,
        pattern: String::new(),
        missing: Missing::Error,
    };
    let recipe = recipe(vec![Action::Prefix(vec![today, Part::Text(" ".into())])]);
    let name = preview(&recipe, "a.txt", &[]).unwrap().name;
    let after = chrono::Local::now().format("%Y-%m-%d").to_string();
    assert!([format!("{before} a.txt"), format!("{after} a.txt")].contains(&name));
}

/// A recipe of rules, each on its own part of the name where one is given.
fn scoped(scope: Scope, rules: Vec<(Action, Option<Scope>)>) -> Recipe {
    let mut recipe = Recipe::new(Vec::new());
    recipe.scope = scope;
    for (action, own) in rules {
        let mut rule = Rule::new(action);
        rule.scope = own;
        recipe.rules.push(rule);
    }
    recipe
}

#[test]
fn a_rule_can_work_on_another_part_than_the_batch() {
    let name = |recipe: &Recipe, name| preview(recipe, name, &[]).unwrap().name;
    let recipe = scoped(
        Scope::Stem,
        vec![
            (Action::Uppercase, None),
            (Action::Lowercase, Some(Scope::Extension)),
        ],
    );
    assert_eq!(name(&recipe, "Photo.JPG"), "PHOTO.jpg");
    assert!(recipe.can_link());
    let dots = replace(".", false, vec![Part::Text("_".into())]);
    let recipe = scoped(
        Scope::Stem,
        vec![(dots.clone(), None), (Action::Uppercase, Some(Scope::Full))],
    );
    assert_eq!(name(&recipe, "a.b.txt"), "A_B.TXT");
    let recipe = scoped(Scope::Stem, vec![(dots, Some(Scope::Full))]);
    assert_eq!(name(&recipe, "a.b.txt"), "a_b_txt");
    // A name without extension is left to the rules on its stem.
    let recipe = scoped(
        Scope::Extension,
        vec![
            (Action::Uppercase, None),
            (
                Action::Prefix(vec![Part::Text("x".into())]),
                Some(Scope::Stem),
            ),
        ],
    );
    assert_eq!(name(&recipe, "readme"), "xreadme");
    assert_eq!(name(&recipe, "notes.md"), "xnotes.MD");
    let recipe = scoped(
        Scope::LastStem,
        vec![(Action::Uppercase, Some(Scope::Stem))],
    );
    assert_eq!(name(&recipe, "backup.tar.gz"), "BACKUP.tar.gz");
}

#[test]
fn rules_of_another_scope_keep_their_json_tidy() {
    let mut recipe = scoped(Scope::Stem, vec![(Action::Uppercase, None)]);
    let json = serde_json::to_string(&recipe).unwrap();
    assert!(!json.contains("\"scope\":null"));
    recipe.rules[0].scope = Some(Scope::Extension);
    let json = serde_json::to_vec(&recipe).unwrap();
    assert_eq!(Recipe::from_json(&json).unwrap(), recipe);
}
