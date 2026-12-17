//! Properties of Office, OpenDocument, EPUB and PDF files.
use super::{xmp, FileMetadata, MAX_SOURCE};
use regex::bytes::Regex;
use std::io::{self, Read, Seek};

const MAX_PART: u64 = 1024 * 1024;

/// Whether the archive is one of the documents whose properties are known.
pub(super) fn zipped<R: Read + Seek>(data: &mut FileMetadata, input: R) -> bool {
    let Ok(mut archive) = zip::ZipArchive::new(input) else {
        return false;
    };
    let mut known = false;
    for part in ["docProps/core.xml", "docProps/app.xml", "meta.xml"] {
        let mut text = String::new();
        let Ok(entry) = archive.by_name(part) else {
            continue;
        };
        if entry.take(MAX_PART).read_to_string(&mut text).is_err() {
            continue;
        }
        let options = roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 16000,
            ..Default::default()
        };
        let Ok(document) = roxmltree::Document::parse_with_options(&text, options) else {
            continue;
        };
        known = true;
        let mut keywords = Vec::new();
        for node in document.descendants().filter(roxmltree::Node::is_element) {
            let text = node.text().unwrap_or_default().trim();
            match node.tag_name().name() {
                "title" => data.add("title", text),
                "creator" | "initial-creator" => data.add("author", text),
                "keywords" => data.add("keywords", text),
                "keyword" if !text.is_empty() => keywords.push(text),
                "Pages" | "Slides" if text != "0" => data.add("pages", text),
                "document-statistic" => {
                    let pages = node
                        .attributes()
                        .find(|attribute| attribute.name() == "page-count");
                    if let Some(pages) = pages {
                        data.add("pages", pages.value());
                    }
                }
                _ => {}
            }
        }
        data.add("keywords", &keywords.join(", "));
    }
    known
}

/// What a PDF tells without decoding its streams: its information dictionary, its XMP
/// packet and its page count, all three often readable. Encrypted files keep theirs.
pub(super) fn pdf<R: Read>(data: &mut FileMetadata, input: &mut R) -> io::Result<bool> {
    let mut bytes = Vec::new();
    input.take(MAX_SOURCE).read_to_end(&mut bytes)?;
    let pattern = |text: &str| Regex::new(text).map_err(io::Error::other);
    if pattern(r"(?-u)/Encrypt\s+\d+\s+\d+\s+R")?.is_match(&bytes) {
        return Ok(true);
    }
    let close = pattern("endobj")?;
    let reference = pattern(r"(?-u)/Info\s+(\d+)\s+(\d+)\s+R")?;
    if let Some(found) = reference.captures_iter(&bytes).last() {
        let number = |index| String::from_utf8_lossy(&found[index]).into_owned();
        let open = format!(r"(?-u)(?:^|[\r\n ]){}\s+{}\s+obj", number(1), number(2));
        if let Some(open) = pattern(&open)?.find_iter(&bytes).last() {
            let end = close
                .find_at(&bytes, open.end())
                .map_or(bytes.len(), |end| end.start());
            let object = &bytes[open.end()..end];
            for (key, name) in [
                ("Title", "title"),
                ("Author", "author"),
                ("Keywords", "keywords"),
            ] {
                let key = pattern(&format!(r"(?-u)/{key}\s*[(<]"))?;
                if let Some(found) = key.find(object) {
                    data.add(name, &string(&object[found.end() - 1..]));
                }
            }
        }
    }
    let open = pattern(r"<\?xpacket begin")?.find_iter(&bytes).last();
    let end = open.and_then(|open| {
        let end = pattern(r"<\?xpacket end").ok()?;
        Some((open.start(), end.find_at(&bytes, open.end())?.start()))
    });
    if let Some((start, end)) = end {
        // Without its closing instruction, the packet is still whole XML.
        xmp::read(data, &bytes[start..end]);
    }
    // Bookmarks count too: only the objects of the page tree are asked.
    let count = pattern(r"(?-u)/Count\s+(\d+)")?;
    let opening = pattern(r"(?-u)\d\s+obj\b")?;
    let pages = pattern(r"(?-u)/Type\s*/Pages\b")?
        .find_iter(&bytes)
        .take(10_000)
        .filter_map(|tree| {
            let floor = tree.start().saturating_sub(64 * 1024);
            let start = opening.find_iter(&bytes[floor..tree.start()]).last()?.end() + floor;
            let end = close.find_at(&bytes, tree.end())?.start();
            let found = count.captures(&bytes[start..end])?;
            std::str::from_utf8(&found[1]).ok()?.parse::<u32>().ok()
        })
        .max();
    if let Some(pages) = pages.filter(|pages| *pages > 0) {
        data.add("pages", &pages.to_string());
    }
    Ok(true)
}

/// A PDF string, literal or in hexadecimal, from its opening mark.
fn string(source: &[u8]) -> String {
    let mut bytes = Vec::new();
    if source.first() == Some(&b'<') {
        let digits: Vec<u8> = source[1..]
            .iter()
            .take_while(|byte| **byte != b'>')
            .filter_map(|byte| (*byte as char).to_digit(16).map(|digit| digit as u8))
            .collect();
        bytes = digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or_default())
            .collect();
    } else {
        let mut depth = 0;
        let mut rest = source.iter().copied().peekable();
        while let Some(byte) = rest.next() {
            match byte {
                b'(' => {
                    depth += 1;
                    if depth == 1 {
                        continue;
                    }
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\\' => {
                    match rest.next() {
                        Some(b'n' | b'r' | b't') => bytes.push(b' '),
                        Some(digit @ b'0'..=b'7') => {
                            let mut code = u32::from(digit - b'0');
                            for _ in 0..2 {
                                let Some(next) = rest.next_if(|byte| (b'0'..=b'7').contains(byte))
                                else {
                                    break;
                                };
                                code = code * 8 + u32::from(next - b'0');
                            }
                            bytes.push(code as u8);
                        }
                        Some(b'\r' | b'\n') | None => {}
                        Some(other) => bytes.push(other),
                    }
                    continue;
                }
                _ => {}
            }
            bytes.push(byte);
        }
    }
    if let Some(wide) = bytes.strip_prefix(b"\xfe\xff") {
        let units: Vec<u16> = wide
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)) {
        Ok(text) => text.to_owned(),
        // PDF's own encoding follows Latin-1 for accented letters.
        Err(_) => bytes.iter().map(|byte| *byte as char).collect(),
    }
}
