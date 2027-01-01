use super::{parse_document, BlockKind, Content};

#[test]
fn document_lines_become_typed_blocks() {
    let blocks =
        parse_document("h1\tTitle\np\tBody\nli\tItem\ntr\ta\u{1f}b\nsheet\tData\nbad line\n");
    let kinds: Vec<_> = blocks.iter().map(|block| block.kind).collect();
    assert!(
        kinds
            == [
                BlockKind::Heading(1),
                BlockKind::Paragraph,
                BlockKind::Item,
                BlockKind::Row,
                BlockKind::Sheet
            ]
    );
    assert_eq!(blocks[3].cells.len(), 2);
}

#[test]
fn a_large_document_is_not_laid_out_whole() {
    let rows = |count: usize| parse_document(&"tr\ta\n".repeat(count));
    assert!(matches!(
        Content::document(rows(100)),
        Content::Document(_, _, None)
    ));
    assert!(matches!(
        Content::document(rows(5_000)),
        Content::Document(_, _, Some(_))
    ));
}
