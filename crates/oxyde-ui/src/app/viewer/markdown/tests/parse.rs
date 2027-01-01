use super::*;

#[test]
fn headings_inline_styles_lists_and_fenced_code() {
    let (blocks, limited) = parse("# Title\n\nHello **bold** and *italic* with `code`.\n\n- first\n- second\n\n```rs\nlet x = 1;\n```", "C:/docs/readme.md");
    assert!(!limited);
    assert!(matches!(blocks[0].kind, Kind::Heading(1)));
    assert_eq!(blocks[0].text, "Title");
    assert!(blocks[1]
        .spans
        .iter()
        .any(|span| span.bold && &blocks[1].text[span.range.clone()] == "bold"));
    assert!(blocks[1].spans.iter().any(|span| span.italic));
    assert!(blocks[1].spans.iter().any(|span| span.code));
    assert!(blocks
        .iter()
        .any(|block| block.text == "first" && block.marker == Some(Marker::Bullet)));
    assert!(blocks.iter().any(
        |block| matches!(&block.kind, Kind::Code(Some(language)) if &**language == "rs")
            && block.text.contains("let x")
    ));
}

#[test]
fn local_images_resolve_relative_paths_and_remote_images_keep_alt_text() {
    let (blocks, _) = parse(
        "![été](images/my%20photo.png)\n\n![remote](https://example.org/photo.png)",
        "C:/docs/readme.md",
    );
    assert!(
        matches!(&blocks[0].kind, Kind::Image(Image { path: Some(path), .. }) if path.replace('\\', "/") == "C:/docs/images/my photo.png")
    );
    assert_eq!(blocks[0].text, "été");
    assert!(matches!(&blocks[1].kind, Kind::Image(image) if image.path.is_none()));
    assert_eq!(blocks[1].text, "remote");
    for destination in [
        "//server/image.png",
        "\\\\server\\image.png",
        "file:///C:/image.png",
        "data:image/png;base64,xx",
        "/image.png",
        "../image.png",
        "images/../../image.png",
    ] {
        assert!(local_image("C:/docs/readme.md", destination).is_none());
    }
    for device in ["NUL", "images/con.png", "COM1.jpg"] {
        assert_eq!(
            local_image("C:/docs/readme.md", device).is_none(),
            cfg!(windows),
            "{device}"
        );
    }
    assert!(local_image("C:/docs/readme.md", "./images/a.png").is_some());
}

#[test]
fn raw_html_stays_literal_and_all_style_offsets_are_utf8_boundaries() {
    let (blocks, _) = parse(
        "**été** <script>test()</script>\n\n> Citation\n\n~~barré~~",
        "readme.md",
    );
    assert!(blocks.iter().any(|block| block.text.contains("<script>")));
    assert!(blocks
        .iter()
        .any(|block| matches!(block.containers[..], [Container::Quote { alert: None, .. }])));
    for block in blocks {
        for span in block.spans {
            assert!(span.range.end <= block.text.len());
            assert!(block.text.is_char_boundary(span.range.start));
            assert!(block.text.is_char_boundary(span.range.end));
        }
    }
}

#[test]
fn tables_and_large_blocks_have_bounded_native_layout() {
    let (blocks, _) = parse(
        "| Name | Value |\n| --- | --- |\n| Alpha | Beta |",
        "readme.md",
    );
    assert!(matches!(blocks[0].kind, Kind::TableRow(true, _)));
    assert!(matches!(blocks[1].kind, Kind::TableRow(false, _)));
    assert_eq!(blocks[1].text, "Alpha\tBeta\t");
    let (blocks, limited) = parse(&"é".repeat(20_000), "readme.md");
    assert!(!limited);
    assert!(blocks.iter().all(|block| block.text.len() <= 16 * 1024));
    assert_eq!(
        blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<String>(),
        "é".repeat(20_000)
    );
}

#[test]
fn progressive_batches_preserve_large_styled_blocks_and_fences() {
    let paragraph = "été 🙂 ".repeat(12_000).trim_end().to_owned();
    let code = "let valeur = 42;\n".repeat(4_000);
    let source = format!("**{paragraph}**\n\n```rs\n{code}```\n\n# Fin");
    let mut batches = Vec::new();
    parse_progressively(&source, "readme.md", &|| false, &mut |batch| {
        batches.push(batch);
        true
    });
    assert_eq!(batches[0].len(), 1);
    assert!(batches.iter().all(|batch| batch.len() <= 32));
    let blocks = batches.into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(
        blocks
            .iter()
            .filter(|block| matches!(block.kind, Kind::Paragraph))
            .map(|block| block.text.as_str())
            .collect::<String>(),
        paragraph
    );
    assert_eq!(
        blocks
            .iter()
            .filter(|block| matches!(block.kind, Kind::Code(_)))
            .map(|block| block.text.as_str())
            .collect::<String>(),
        code.trim_end_matches('\n')
    );
    assert_eq!(blocks.last().unwrap().text, "Fin");
    for block in &blocks {
        assert!(block.text.len() <= 16 * 1024);
        for span in &block.spans {
            assert!(block.text.is_char_boundary(span.range.start));
            assert!(block.text.is_char_boundary(span.range.end));
            if matches!(block.kind, Kind::Paragraph) {
                assert!(span.bold);
            }
        }
    }
}

#[test]
fn long_document_passes_old_byte_event_and_block_limits() {
    let source = format!(
        "{}\n# LAST",
        format!("{} **bold**\n\n", "x".repeat(90)).repeat(25_000)
    );
    assert!(source.len() > 2 * 1024 * 1024);
    let mut count = 0;
    let mut last = String::new();
    parse_progressively(&source, "readme.md", &|| false, &mut |batch| {
        count += batch.len();
        last = batch.last().unwrap().text.clone();
        true
    });
    assert_eq!(count, 25_001);
    assert_eq!(last, "LAST");
}

#[test]
fn publication_can_stop_and_cancellation_suppresses_batches() {
    let source = "paragraph\n\n".repeat(1000);
    let mut calls = 0;
    parse_progressively(&source, "readme.md", &|| false, &mut |_| {
        calls += 1;
        false
    });
    assert_eq!(calls, 1);
    parse_progressively(&source, "readme.md", &|| true, &mut |_| panic!("cancelled"));
}

#[test]
fn reference_links_and_ordered_lists_keep_context_across_batches() {
    let source = format!(
        "{}\n[link][target]\n\n[target]: https://example.org",
        (1..=100)
            .map(|n| format!("{n}. item\n"))
            .collect::<String>()
    );
    let (blocks, _) = parse(&source, "readme.md");
    assert!(blocks
        .iter()
        .any(|block| block.text == "item" && block.marker == Some(Marker::Number(100))));
    let link = blocks.last().unwrap();
    assert_eq!(link.text, "link");
    assert!(link.spans.iter().any(|span| span.link));
    assert_eq!(link.links, [(0..4, Arc::from("https://example.org"))]);
}

#[test]
fn html_code_elements_render_as_code() {
    let (blocks, _) = parse(
        "Press <kbd>Ctrl</kbd> then <code>a &lt; b</code> or <b>bold</b>.\n\n<pre><code>fn main() {\n    let x = 1 &lt; 2;\n}\n</code></pre>\n\nAfter",
        "C:/docs/readme.md",
    );
    let inline = &blocks[0];
    let code: String = inline
        .spans
        .iter()
        .filter(|span| span.code)
        .map(|span| &inline.text[span.range.clone()])
        .collect::<Vec<_>>()
        .concat();
    assert!(code.contains("Ctrl"));
    assert!(code.contains("a < b"));
    assert!(!inline.text.contains("<kbd>") && !inline.text.contains("<b>"));
    assert!(inline
        .spans
        .iter()
        .any(|span| span.bold && &inline.text[span.range.clone()] == "bold"));
    let block = blocks
        .iter()
        .find(|block| matches!(block.kind, Kind::Code(None)))
        .expect("code block");
    assert_eq!(block.text, "fn main() {\n    let x = 1 < 2;\n}");
    assert_eq!(blocks.last().unwrap().text, "After");
}

#[test]
fn task_items_replace_the_bullet_with_their_box() {
    let (blocks, _) = parse(
        "- [ ] todo\n- [x] done\n  - [ ] nested\n- plain",
        "C:/docs/readme.md",
    );
    let item = |text: &str| {
        let block = blocks.iter().find(|block| block.text == text).unwrap();
        (block.marker, block.containers.len())
    };
    assert_eq!(item("todo"), (Some(Marker::Task(false)), 1));
    assert_eq!(item("done"), (Some(Marker::Task(true)), 1));
    assert_eq!(item("nested"), (Some(Marker::Task(false)), 2));
    assert_eq!(item("plain"), (Some(Marker::Bullet), 1));
}

#[test]
fn plain_text_addresses_become_links_but_not_inside_code() {
    let (blocks, _) = parse(
        "Visit www.example.com. Or `www.code.org`.",
        "C:/docs/readme.md",
    );
    let block = &blocks[0];
    let linked: Vec<_> = block
        .spans
        .iter()
        .filter(|span| span.link)
        .map(|span| &block.text[span.range.clone()])
        .collect();
    assert_eq!(linked, ["www.example.com"]);
}

#[test]
fn alerts_get_a_title_and_footnotes_close_the_document() {
    let (blocks, _) = parse(
        "> [!WARNING]\n> Careful.\n\nText[^b] and[^a].\n\n[^a]: First.\n\n[^b]: Second.\n\nEnd.",
        "C:/docs/readme.md",
    );
    assert!(matches!(
        blocks[0].kind,
        Kind::AlertTitle(BlockQuoteKind::Warning)
    ));
    assert!(
        matches!(
            blocks[1].containers[..],
            [Container::Quote {
                alert: Some(BlockQuoteKind::Warning),
                ..
            }]
        ) && blocks[1].text == "Careful."
    );
    assert_eq!(blocks[2].text, "Text1 and2.");
    assert!(blocks[2]
        .spans
        .iter()
        .any(|span| span.script == Some(Script::Super) && span.link));
    assert_eq!(blocks[2].links[0].1.as_ref(), "#^1");
    assert_eq!(blocks[5].anchors, ["^1"]);
    assert_eq!(blocks[3].text, "End.");
    assert!(matches!(blocks[4].kind, Kind::Rule));
    assert_eq!(blocks[5].text, "1. Second.");
    assert_eq!(blocks[6].text, "2. First.");
}

#[test]
fn table_rows_carry_their_column_alignment() {
    let (blocks, _) = parse(
        "| a | b | c |\n|:--|:-:|--:|\n| 1 | 2 | 3 |",
        "C:/docs/readme.md",
    );
    assert!(matches!(&blocks[1].kind, Kind::TableRow(false, alignments)
        if alignments[..] == [Alignment::Left, Alignment::Center, Alignment::Right]));
}

#[test]
fn unclosed_tag_ending_with_multibyte_char_does_not_panic() {
    for (source, code) in [("<pre>a <é\n</pre>", "a <é"), ("<pre>x <\n</pre>", "x <")] {
        let (blocks, _) = parse(source, "readme.md");
        assert_eq!(blocks[0].text, code);
    }
}

#[test]
fn a_heading_goes_on_after_an_image_it_starts_with() {
    let (blocks, _) = parse(
        "# ![badge](https://example.org/b.svg) Title",
        "C:/docs/readme.md",
    );
    assert!(matches!(&blocks[0].kind, Kind::Image(image) if image.path.is_none()));
    assert!(matches!(blocks[1].kind, Kind::Heading(1)));
    assert_eq!(blocks[1].text.trim(), "Title");
}

fn texts(blocks: &[Block]) -> Vec<&str> {
    blocks.iter().map(|block| block.text.as_str()).collect()
}

#[test]
fn front_matter_becomes_a_folded_metadata_block() {
    for source in [
        "---\ntitle: Demo\ntags: [a]\n---\n\n# Titre",
        "+++\ntitle = \"Demo\"\n+++\n\n# Titre",
    ] {
        let (blocks, _) = parse(source, "readme.md");
        assert!(matches!(blocks[0].kind, Kind::Metadata));
        assert!(blocks[0].text.starts_with("title"));
        assert!(!blocks[0].text.ends_with('\n'));
        assert!(matches!(blocks[1].kind, Kind::Heading(1)));
        assert_eq!(blocks.len(), 2);
    }
}

#[test]
fn html_comments_vanish_inline_and_as_blocks() {
    let (blocks, _) = parse(
        "<!-- block\ncomment -->\n\nBefore <!-- inline --> after <!-- two\nlines --> end.",
        "readme.md",
    );
    assert_eq!(texts(&blocks), ["Before  after  end."]);
}

#[test]
fn inline_html_styles_breaks_and_links() {
    let (blocks, _) = parse(
        "a<br>b H<sub>2</sub>O x<sup>2</sup> <ins>i</ins> <u>u</u> <mark>m</mark> <s>s</s> <em>e</em> <a href=\"https://x.org\">x</a><a name=\"here\"></a> <span>t</span> <foo>",
        "readme.md",
    );
    let block = &blocks[0];
    let text = |predicate: &dyn Fn(&Span) -> bool| {
        block
            .spans
            .iter()
            .filter(|span| predicate(span))
            .map(|span| &block.text[span.range.clone()])
            .collect::<String>()
    };
    assert!(block.text.starts_with("a\nb H2O x2 i u m s e x t "));
    assert_eq!(text(&|span| span.script == Some(Script::Sub)), "2");
    assert_eq!(text(&|span| span.script == Some(Script::Super)), "2");
    assert_eq!(text(&|span| span.underline), "iu");
    assert_eq!(text(&|span| span.mark), "m");
    assert_eq!(text(&|span| span.strike), "s");
    assert_eq!(text(&|span| span.italic), "e");
    assert_eq!(text(&|span| span.code), "<foo>");
    assert_eq!(block.links.len(), 1);
    assert_eq!(&block.text[block.links[0].0.clone()], "x");
    assert_eq!(block.links[0].1.as_ref(), "https://x.org");
    assert_eq!(block.anchors, ["here"]);
}

#[test]
fn inline_html_left_open_ends_with_its_block() {
    let (blocks, _) = parse(
        "a <b>bold <sup>up <a href=\"https://x.org\">link <code>code\n\nplain\n\n- <i>item\n- next\n\n| <s>h</s> | <u>cell |\n| - | - |\n| x | y |\n\n# <mark>Title\n\nafter",
        "readme.md",
    );
    let styled = |block: &Block| {
        block.spans.iter().any(|span| {
            span.bold
                || span.italic
                || span.strike
                || span.underline
                || span.mark
                || span.code
                || span.script.is_some()
        })
    };
    assert!(styled(&blocks[0]) && !blocks[0].links.is_empty());
    for text in ["plain", "next", "after"] {
        let block = blocks.iter().find(|block| block.text == text).unwrap();
        assert!(!styled(block), "{text} keeps a style left open before it");
        assert!(
            block.links.is_empty(),
            "{text} keeps a link left open before it"
        );
    }
    // In a table, the cell after an unclosed tag starts plain.
    let row = blocks
        .iter()
        .find(|block| matches!(block.kind, Kind::TableRow(false, _)))
        .unwrap();
    assert!(!styled(row));
}

#[test]
fn an_html_block_link_still_wraps_the_next_blocks() {
    let (blocks, _) = parse(
        "<a href=\"https://x.org\">\n\n![badge](badge.png)\n\n</a>\n\nafter",
        "C:/docs/readme.md",
    );
    assert!(matches!(blocks[0].kind, Kind::Image(_)));
    assert_eq!(blocks[0].links[0].1.as_ref(), "https://x.org");
    assert!(blocks.last().unwrap().links.is_empty());
}

#[test]
fn details_open_folding_sections_with_their_summary() {
    let (blocks, _) = parse(
        "<details>\n<summary>Plus <b>de</b> détails</summary>\n\nCorps **gras**\n\n<details open><summary>Inner</summary>\n\nDeep\n\n</details>\n\nBack\n\n</details>\n\n<details>\n\nNo summary\n\n</details>\n\nAfter",
        "readme.md",
    );
    assert_eq!(
        texts(&blocks),
        [
            "Plus de détails",
            "Corps gras",
            "Inner",
            "Deep",
            "Back",
            "",
            "No summary",
            "After"
        ]
    );
    let summary = |index: usize| match &blocks[index].kind {
        Kind::Summary(section) => *section,
        _ => panic!("summary at {index}"),
    };
    assert_eq!(
        summary(0),
        Section {
            id: 0,
            parent: None,
            open: false
        }
    );
    assert_eq!(
        summary(2),
        Section {
            id: 1,
            parent: Some(0),
            open: true
        }
    );
    assert_eq!(summary(5).id, 2);
    let sections: Vec<_> = blocks.iter().map(|block| block.section).collect();
    assert_eq!(
        sections,
        [
            None,
            Some(0),
            Some(0),
            Some(1),
            Some(0),
            None,
            Some(2),
            None
        ]
    );
}

#[test]
fn html_images_keep_width_alignment_and_dark_variant() {
    let (blocks, _) = parse(
        "<p align=\"center\">\n  <img src=\"logo.png\" width=\"50%\" alt=\"Logo\">\n</p>\n\n<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"dark.png 2x\">\n  <img src=\"light.png\" width=\"120px\" align=\"right\">\n</picture>\n\n<a href=\"https://x.org\"><img src=\"https://img.shields.io/b.svg\" alt=\"badge\"></a>",
        "/docs/readme.md",
    );
    let image = |index: usize| match &blocks[index].kind {
        Kind::Image(image) => image.clone(),
        _ => panic!("image at {index}"),
    };
    assert_eq!(blocks[0].text, "Logo");
    let logo = image(0);
    assert!(logo.path.unwrap().ends_with("logo.png"));
    assert_eq!(logo.width, Some(Width::Percent(50.0)));
    assert_eq!(logo.align, Align::Center);
    let picture = image(1);
    assert!(picture.path.unwrap().ends_with("light.png"));
    assert!(picture.dark.unwrap().ends_with("dark.png"));
    assert_eq!(picture.width, Some(Width::Pixels(120.0)));
    assert_eq!(picture.align, Align::Right);
    assert_eq!(blocks[2].text, "badge");
    assert!(image(2).path.is_none());
    assert_eq!(blocks[2].links[0].1.as_ref(), "https://x.org");
    assert_eq!(blocks.len(), 3);
}

#[test]
fn list_items_and_their_content_keep_their_column() {
    let (blocks, _) = parse(
        "- un\n  long texte\n  - deux\n\n    paragraphe\n\n    ```rust\n    fn a() {}\n    ```\n3. trois\n",
        "readme.md",
    );
    let block = |text: &str| blocks.iter().find(|block| block.text == text).unwrap();
    assert_eq!(block("un long texte").marker, Some(Marker::Bullet));
    assert_eq!(block("un long texte").containers.len(), 1);
    assert_eq!(block("deux").containers.len(), 2);
    assert_eq!(block("paragraphe").marker, None);
    assert_eq!(block("paragraphe").containers.len(), 2);
    let code = block("fn a() {}");
    assert!(matches!(code.kind, Kind::Code(_)) && code.marker.is_none());
    assert_eq!(code.containers.len(), 2);
    assert_eq!(block("trois").marker, Some(Marker::Number(3)));
    assert_eq!(
        block("trois").containers[..],
        [Container::Item { ordered: true }]
    );
}

#[test]
fn nested_quotes_stack_and_consecutive_quotes_differ() {
    let (blocks, _) = parse("> a\n> > b\n\n> c", "readme.md");
    let ids = |block: &Block| {
        block
            .containers
            .iter()
            .filter_map(|container| match container {
                Container::Quote { id, .. } => Some(*id),
                Container::Item { .. } => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&blocks[0]), [0]);
    assert_eq!(ids(&blocks[1]), [0, 1]);
    assert_eq!(ids(&blocks[2]), [2]);
}

#[test]
fn headings_get_github_anchors_without_duplicates() {
    let (blocks, _) = parse(
        "# Été 2.0\n\n## Notes\n\n## Notes\n\n<h2>Html</h2>",
        "readme.md",
    );
    let anchors: Vec<_> = blocks.iter().map(|block| block.anchors.clone()).collect();
    assert_eq!(
        anchors,
        [
            vec!["été-20".to_owned()],
            vec!["notes".to_owned()],
            vec!["notes-1".to_owned()],
            vec!["html".to_owned()]
        ]
    );
    assert!(matches!(blocks[3].kind, Kind::Heading(2)));
}

#[test]
fn gfm_extensions_parse() {
    let (blocks, _) = parse(
        "~one~ ~~two~~ https://example.org/path and me@example.org\n\n| a |\n|---|\n| b |",
        "readme.md",
    );
    let block = &blocks[0];
    let struck: String = block
        .spans
        .iter()
        .filter(|span| span.strike)
        .map(|span| &block.text[span.range.clone()])
        .collect();
    assert_eq!(struck, "onetwo");
    let destinations: Vec<_> = block.links.iter().map(|(_, link)| link.as_ref()).collect();
    assert_eq!(destinations, ["https://example.org/path", "me@example.org"]);
    assert!(matches!(blocks[1].kind, Kind::TableRow(true, _)));
}

#[test]
fn a_split_code_block_is_copied_whole_from_any_piece() {
    let code = (0..4_000)
        .map(|line| format!("line {line:05} of a long log"))
        .collect::<Vec<_>>()
        .join("\n");
    let (blocks, _) = parse(
        &format!("```log\n{code}\n```\n\nafter"),
        "C:/docs/readme.md",
    );
    let pieces = blocks.len() - 1;
    assert!(pieces > 2);
    for index in 0..pieces {
        assert_eq!(super::super::selection::code_source(&blocks, index), code);
    }
    assert_eq!(
        super::super::selection::code_source(&blocks, pieces),
        "after"
    );
    assert!(blocks[1..pieces].iter().all(|block| block.continued));
    assert!(!blocks[0].continued && !blocks[pieces].continued);
}

#[test]
fn a_code_block_shows_its_tabs_as_spaces_and_copies_them() {
    let source = "```make\nall:\n\t\techo é\tb    c\n```\n\na\tb";
    let (blocks, _) = parse(source, "C:/docs/readme.md");
    let block = &blocks[0];
    assert_eq!(block.text, "all:\n        echo é    b    c");
    let copied = |range| block.source(range);
    assert_eq!(copied(0..block.text.len()), "all:\n\t\techo é\tb    c");
    // A tab selected in part is the spaces that show.
    assert_eq!(copied(7..13), "  \t");
    assert_eq!(copied(5..5), "");
    assert_eq!(blocks[1].source(0..blocks[1].text.len()), "a    b");
}

#[test]
fn a_tab_is_never_cut_between_the_pieces_of_a_code_block() {
    for shift in 0..5 {
        let code = format!("{}{}", "x".repeat(shift), "\ty\t\tz".repeat(5_000));
        let (blocks, _) = parse(&format!("```\n{code}\n```"), "C:/docs/readme.md");
        assert!(blocks.len() > 3);
        assert_eq!(super::super::selection::code_source(&blocks, 1), code);
    }
}

#[test]
fn a_table_is_copied_past_the_images_in_its_cells() {
    let source = "| a | b ![i](i.png) c | d |\n|---|---|---|\n| ![i](i.png) | ![i](i.png)![i](i.png) | e |\n| f | g | ![i](i.png) |\n| h | i | j |\n\n![i](i.png)\n\nend";
    let (blocks, _) = parse(source, "C:/docs/readme.md");
    let expected = "a\tb  c\td\n\t\te\nf\tg\t\nh\ti\tj";
    for (index, block) in blocks.iter().enumerate() {
        if matches!(block.kind, Kind::TableRow(true, _)) {
            assert_eq!(
                super::super::selection::table_source(&blocks, index),
                expected
            );
        }
    }
}
