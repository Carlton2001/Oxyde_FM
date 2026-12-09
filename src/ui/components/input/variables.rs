//! Environment variables in a typed path, as the system's own explorer reads them:
//! `%NAME%` on Windows, `$NAME` and `${NAME}` elsewhere. A name that is not defined
//! stays as typed, since it may belong to a real folder's name.

/// `text` with its defined variables replaced; addresses and shell locations as they are.
pub(super) fn expand_variables(text: &str) -> String {
    if text.contains("://") || text.starts_with("::{") {
        return text.to_string();
    }
    let lookup =
        |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    if cfg!(target_os = "windows") {
        expand_percent(text, lookup)
    } else {
        expand_dollar(text, lookup)
    }
}

/// `%NAME%`, the name's case ignored by the lookup. An undefined name keeps its `%`, and
/// its closing one may open the next name, as `ExpandEnvironmentStrings` reads it.
fn expand_percent(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut expanded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        expanded.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let value = after
            .find('%')
            .filter(|&end| end > 0)
            .and_then(|end| Some((end, lookup(&after[..end])?)));
        match value {
            Some((end, value)) => {
                expanded.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                expanded.push('%');
                rest = after;
            }
        }
    }
    expanded.push_str(rest);
    expanded
}

/// `$NAME` or `${NAME}`, a name of letters, digits and `_` not starting with a digit.
fn expand_dollar(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let is_name = |name: &str| {
        name.chars()
            .next()
            .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
            && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
    };
    let mut expanded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('$') {
        expanded.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let (name, length) = match after.strip_prefix('{') {
            Some(braced) => match braced.find('}') {
                Some(end) => (&braced[..end], end + 2),
                None => ("", 0),
            },
            None => {
                let end = after
                    .find(|c: char| c != '_' && !c.is_ascii_alphanumeric())
                    .unwrap_or(after.len());
                (&after[..end], end)
            }
        };
        match is_name(name).then(|| lookup(name)).flatten() {
            Some(value) => {
                expanded.push_str(&value);
                rest = &after[length..];
            }
            None => {
                expanded.push('$');
                rest = after;
            }
        }
    }
    expanded.push_str(rest);
    expanded
}

#[cfg(test)]
#[path = "tests/variables.rs"]
mod tests;
