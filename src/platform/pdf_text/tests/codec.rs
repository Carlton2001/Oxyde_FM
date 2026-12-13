use super::*;

fn page() -> PdfPageText {
    PdfPageText {
        text: "Né\n".into(),
        boxes: vec![
            [0.1, 0.2, 0.15, 0.25],
            [0.15, 0.2, 0.2, 0.25],
            [0.2, 0.2, 0.2, 0.25],
        ],
    }
}

#[test]
fn text_and_boxes_survive_the_trip_within_a_sixteen_bit_step() {
    let sent = page();
    let received = decode(&encode(Ok(sent.clone()))).unwrap();
    assert_eq!(received.text, sent.text);
    for (received, sent) in received.boxes.iter().zip(&sent.boxes) {
        for (received, sent) in received.iter().zip(sent) {
            assert!((received - sent).abs() <= 1.0 / SCALE);
        }
    }
}

#[test]
fn text_and_boxes_are_cut_to_the_shorter_of_the_two() {
    let mut more_boxes = page();
    more_boxes.boxes.push([0.0; 4]);
    assert_eq!(decode(&encode(Ok(more_boxes))).unwrap().boxes.len(), 3);
    let mut more_text = page();
    more_text.text.push_str("extra");
    let received = decode(&encode(Ok(more_text))).unwrap();
    assert_eq!(received.text, "Né\n");
}

#[test]
fn a_page_error_comes_back_as_an_error() {
    let error = decode(&encode(Err(CommandError::Other("broken page".into())))).unwrap_err();
    assert!(matches!(error, CommandError::Other(detail) if detail == "broken page"));
}

#[test]
fn malformed_replies_are_refused() {
    let bytes = encode(Ok(page()));
    assert!(decode(&[]).is_err());
    assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    let mut wrong_count = bytes.clone();
    wrong_count[1] = 2;
    assert!(decode(&wrong_count).is_err());
    let mut invalid_utf8 = bytes;
    invalid_utf8[9] = 0xFF;
    assert!(decode(&invalid_utf8).is_err());
}
