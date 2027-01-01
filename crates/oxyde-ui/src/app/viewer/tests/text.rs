use super::{line_starts, wrap};

fn rows(text: &str, columns: usize) -> Vec<&str> {
    let lines = line_starts(text);
    let starts = wrap(text, &lines, columns);
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let end = starts
                .get(index + 1)
                .map_or(text.len(), |end| *end as usize);
            text[*start as usize..end].trim_end_matches(['\n', '\r'])
        })
        .collect()
}

#[test]
fn every_line_is_kept_and_words_wrap_at_spaces() {
    assert_eq!(
        rows("hello wide world\r\nnext", 11),
        ["hello wide ", "world", "next"]
    );
    assert_eq!(rows("a\n\nb\n", 10), ["a", "", "b"]);
    assert_eq!(rows("", 10), [""]);
}

#[test]
fn words_longer_than_a_row_break_inside_and_wide_characters_count_twice() {
    assert_eq!(rows("abcdefgh", 3), ["abc", "def", "gh"]);
    assert_eq!(rows("日本語の", 4), ["日本", "語の"]);
    // A tab is four columns and a break opportunity: the word moves down whole.
    assert_eq!(rows("\tab", 5), ["\t", "ab"]);
}

#[test]
fn line_numbers_skip_continuations_and_styling_expands_tabs() {
    use super::{syntax, Rows};
    use std::sync::Arc;
    let text = "\tété long\nnext";
    let lines = line_starts(text);
    let rows = Rows {
        text: Arc::new(text.into()),
        rows: Arc::new(wrap(text, &lines, 8)),
        lines: Arc::new(lines),
        highlights: Arc::new(vec![Arc::from([syntax::Span {
            range: 0..7,
            kind: syntax::Kind::String,
        }])]),
        columns: 8,
    };
    assert_eq!(rows.line_number(0), "1");
    assert_eq!(rows.line_number(1), "");
    assert_eq!(rows.line_number(2), "2");
    assert_eq!(rows.row(0).unwrap().as_ref(), "    été ");
    let highlights = rows.row_highlights(0, &crate::theme::OxydeTheme::dark());
    assert_eq!(highlights.len(), 1);
    assert_eq!(highlights[0].0, 0..10);
    assert!(rows
        .row_highlights(1, &crate::theme::OxydeTheme::dark())
        .is_empty());
}

#[test]
fn highlights_are_clipped_to_each_wrapped_utf8_row() {
    use super::{syntax, Rows};
    use std::sync::Arc;
    let text = "éété";
    let lines = line_starts(text);
    let rows = Rows {
        text: Arc::new(text.into()),
        rows: Arc::new(wrap(text, &lines, 2)),
        lines: Arc::new(lines),
        highlights: Arc::new(vec![Arc::from([syntax::Span {
            range: 0..text.len(),
            kind: syntax::Kind::String,
        }])]),
        columns: 2,
    };
    let theme = crate::theme::OxydeTheme::light();
    assert_eq!(rows.row_highlights(0, &theme)[0].0, 0..4);
    assert_eq!(rows.row_highlights(1, &theme)[0].0, 0..3);
}

#[test]
fn wrapped_rows_preserve_indent_and_shift_syntax_ranges() {
    use super::{syntax, Rows};
    use std::sync::Arc;
    for (source, columns, indent) in [
        ("    alpha beta gamma", 12, 4),
        ("\talpha beta gamma", 12, 4),
        ("        alpha beta", 6, 3),
    ] {
        let lines = line_starts(source);
        let starts = wrap(source, &lines, columns);
        let rows = Rows {
            text: Arc::new(source.into()),
            rows: Arc::new(starts),
            lines: Arc::new(lines),
            highlights: Arc::new(vec![Arc::from([syntax::Span {
                range: 0..source.len(),
                kind: syntax::Kind::String,
            }])]),
            columns,
        };
        assert!(rows.rows.len() > 1);
        for index in 1..rows.rows.len() {
            let row = rows.row(index).unwrap();
            assert!(row.starts_with(&" ".repeat(indent)));
            assert!(row.chars().count() <= columns);
            assert_eq!(rows.line_number(index), "");
            assert_eq!(
                rows.row_highlights(index, &crate::theme::OxydeTheme::dark())[0]
                    .0
                    .start,
                indent
            );
        }
    }
}

#[test]
fn wrapping_never_loses_source_bytes_in_narrow_panes() {
    for source in [
        "    alpha beta gamma\n  next",
        "\t日本語の texte\r\n",
        "            ",
        "éé abc",
    ] {
        for columns in 1..20 {
            let starts = wrap(source, &line_starts(source), columns);
            assert!(starts.windows(2).all(|pair| pair[0] < pair[1]));
            let restored: String = starts
                .iter()
                .enumerate()
                .map(|(index, &start)| {
                    let end = starts
                        .get(index + 1)
                        .map_or(source.len(), |end| *end as usize);
                    &source[start as usize..end]
                })
                .collect();
            assert_eq!(restored, source);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_instead_of_blocking_the_viewer() {
    use super::read;
    let directory = tempfile::tempdir().unwrap();
    let pipe = directory.path().join("tube.txt");
    let c_path = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) }, 0);
    assert!(read(pipe.to_str().unwrap(), &|| false).is_err());
}

#[test]
fn a_row_reads_its_highlights_across_analysis_chunks() {
    use super::{syntax, Rows};
    use std::sync::Arc;
    let text = "one two three\nfour";
    let lines = line_starts(text);
    let rows = Rows {
        text: Arc::new(text.into()),
        rows: Arc::new(wrap(text, &lines, 80)),
        lines: Arc::new(lines),
        highlights: Arc::new(vec![
            Arc::from([syntax::Span {
                range: 0..3,
                kind: syntax::Kind::String,
            }]),
            Arc::from([
                syntax::Span {
                    range: 4..7,
                    kind: syntax::Kind::String,
                },
                syntax::Span {
                    range: 8..13,
                    kind: syntax::Kind::String,
                },
            ]),
            Arc::from([syntax::Span {
                range: 14..18,
                kind: syntax::Kind::String,
            }]),
        ]),
        columns: 80,
    };
    let theme = crate::theme::OxydeTheme::dark();
    let first: Vec<_> = rows
        .row_highlights(0, &theme)
        .into_iter()
        .map(|(range, _)| range)
        .collect();
    assert_eq!(first, [0..3, 4..7, 8..13]);
    let second: Vec<_> = rows
        .row_highlights(1, &theme)
        .into_iter()
        .map(|(range, _)| range)
        .collect();
    assert_eq!(second, vec![0..4]);
}

#[test]
fn a_cut_utf8_file_keeps_its_text_and_marks_the_cut() {
    let mut bytes = "abc é".as_bytes().to_vec();
    bytes.pop();
    assert_eq!(super::decode::decode(bytes), "abc \u{FFFD}");
}

#[test]
fn a_text_left_meanwhile_is_not_read_to_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("log.txt");
    std::fs::write(&path, vec![b'a'; 3 * 1024 * 1024]).unwrap();
    let path = path.to_str().unwrap();
    assert_eq!(
        super::read(path, &|| false).unwrap().0.len(),
        3 * 1024 * 1024
    );
    let parts = std::cell::Cell::new(0);
    let left = || parts.replace(parts.get() + 1) == 1;
    assert!(super::read(path, &left).is_err());
    assert_eq!(parts.get(), 2);
}
