pub mod archive;
pub mod archive_codec;
pub mod archive_volumes;
pub mod base64_bytes;
pub mod change_signal;
pub mod device_media;
pub mod disk_image;
pub mod file_dates;
pub mod legacy_text;
pub mod open_regular;
pub mod path_security;
pub mod path_text;
pub mod portable_path;
pub mod visibility;
use unicode_normalization::UnicodeNormalization;

/// Removes accents from a string
pub fn remove_accents(s: &str) -> String {
    s.nfd().filter(|c| !char_is_mark(*c)).collect()
}

pub fn char_is_mark(c: char) -> bool {
    // Unicode mark category starts from '\u{0300}' to '\u{036F}' for basic accents
    // We check if the character is in the combining diacritical marks block
    ('\u{0300}'..='\u{036F}').contains(&c)
        || ('\u{1AB0}'..='\u{1AFF}').contains(&c)
        || ('\u{1DC0}'..='\u{1DFF}').contains(&c)
        || ('\u{20D0}'..='\u{20FF}').contains(&c)
        || ('\u{FE20}'..='\u{FE2F}').contains(&c)
}

/// Natural sorting comparison for strings (handles numeric segments correctly).
/// Zero-allocation: uses byte-slice indices instead of temporary Strings.
pub fn compare_natural(a: &str, b: &str) -> std::cmp::Ordering {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let mut ai = 0;
    let mut bi = 0;

    loop {
        match (a_bytes.get(ai), b_bytes.get(bi)) {
            (Some(&ac), Some(&bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    // Extract numeric segments by index (no allocation)
                    let a_start = ai;
                    while ai < a_bytes.len() && a_bytes[ai].is_ascii_digit() {
                        ai += 1;
                    }
                    let b_start = bi;
                    while bi < b_bytes.len() && b_bytes[bi].is_ascii_digit() {
                        bi += 1;
                    }

                    // Trim leading zeros by advancing start pointers
                    let mut a_trimmed = a_start;
                    while a_trimmed < ai - 1 && a_bytes[a_trimmed] == b'0' {
                        a_trimmed += 1;
                    }
                    let mut b_trimmed = b_start;
                    while b_trimmed < bi - 1 && b_bytes[b_trimmed] == b'0' {
                        b_trimmed += 1;
                    }

                    let a_len = ai - a_trimmed;
                    let b_len = bi - b_trimmed;

                    // Compare by length first (longer number = bigger)
                    if a_len != b_len {
                        return a_len.cmp(&b_len);
                    }
                    // Same length: compare digit-by-digit
                    let cmp = a_bytes[a_trimmed..ai].cmp(&b_bytes[b_trimmed..bi]);
                    if cmp != std::cmp::Ordering::Equal {
                        return cmp;
                    }
                    // Equal value: fewer leading zeros comes first
                    let a_total = ai - a_start;
                    let b_total = bi - b_start;
                    if a_total != b_total {
                        return a_total.cmp(&b_total);
                    }
                } else {
                    // Case-insensitive, by whole characters as the interface sorts:
                    // a byte of `é` or of a Cyrillic letter is no character of its own.
                    let ach = a[ai..].chars().next().unwrap_or(ac as char);
                    let bch = b[bi..].chars().next().unwrap_or(bc as char);
                    let ac_low = ach.to_lowercase().next().unwrap_or(ach);
                    let bc_low = bch.to_lowercase().next().unwrap_or(bch);

                    if ac_low != bc_low {
                        return ac_low.cmp(&bc_low);
                    }
                    ai += ach.len_utf8();
                    bi += bch.len_utf8();
                }
            }
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

#[cfg(test)]
#[path = "tests/natural.rs"]
mod natural_tests;
