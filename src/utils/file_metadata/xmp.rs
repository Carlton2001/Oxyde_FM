//! XMP packets, alone in a sidecar or inside a photo or a PDF.
use super::{date, FileMetadata};

pub(super) const MAX_PACKET: usize = 1024 * 1024;

const DC: &str = "http://purl.org/dc/elements/1.1/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const AUX: &str = "http://ns.adobe.com/exif/1.0/aux/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const PDF: &str = "http://ns.adobe.com/pdf/1.3/";

const PROPERTIES: &[(&str, &str, &str)] = &[
    (EXIF, "DateTimeOriginal", "taken"),
    (PHOTOSHOP, "DateCreated", "taken"),
    (XMP, "Rating", "rating"),
    (DC, "title", "title"),
    (DC, "creator", "author"),
    (DC, "subject", "keywords"),
    (PDF, "Keywords", "keywords"),
    (DC, "rights", "copyright"),
    (TIFF, "Make", "make"),
    (TIFF, "Model", "model"),
    (AUX, "Lens", "lens"),
];

/// Fills the fields still empty; `false` when the packet is not readable XMP.
pub(super) fn read(data: &mut FileMetadata, packet: &[u8]) -> bool {
    if packet.len() > MAX_PACKET {
        return false;
    }
    let Ok(text) = std::str::from_utf8(packet) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}').trim_matches('\0');
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 16000,
        ..Default::default()
    };
    let Ok(document) = roxmltree::Document::parse_with_options(text, options) else {
        return false;
    };
    let described = document
        .descendants()
        .any(|node| node.tag_name().name() == "RDF");
    for (namespace, property, name) in PROPERTIES {
        let value = document
            .descendants()
            .filter(roxmltree::Node::is_element)
            .find_map(|node| {
                if node.tag_name().name() == *property
                    && node.tag_name().namespace() == Some(namespace)
                {
                    let texts: Vec<_> = node
                        .descendants()
                        .filter(|child| child.is_text())
                        .filter_map(|child| child.text())
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .collect();
                    // Titles repeat by language; names and keywords are lists.
                    match *name {
                        "author" | "keywords" => Some(texts.join(", ")),
                        _ => texts.first().map(|text| (*text).to_owned()),
                    }
                    .filter(|text| !text.is_empty())
                } else {
                    node.attribute((*namespace, *property)).map(str::to_owned)
                }
            });
        match value {
            Some(value) if *name == "taken" => {
                if let Some(value) = date(&value) {
                    data.add(name, &value);
                }
            }
            Some(value) => data.add(name, &value),
            None => {}
        }
    }
    described
}
