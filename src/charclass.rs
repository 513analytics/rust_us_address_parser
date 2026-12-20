//! Python-compatible character classes.
//!
//! The tables in `tables.rs` are dumped from CPython 3.13 (see `parity/gen_tables.py`),
//! because Python's `re` module and `str` methods use their own definitions of "word",
//! "space" and "digit" that differ from Rust's (for example, Python's `\w` excludes
//! combining marks, and `\s` includes U+001C to U+001F and U+0085 but not U+200B).

use crate::tables;

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    table
        .binary_search_by(|&(lo, hi)| {
            if c < lo {
                std::cmp::Ordering::Greater
            } else if c > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Python `re` `\w` in UNICODE mode.
pub(crate) fn is_word(c: char) -> bool {
    in_ranges(tables::WORD, c)
}

/// Python `re` `\s` in UNICODE mode (the same as `str.isspace()`).
pub(crate) fn is_space(c: char) -> bool {
    in_ranges(tables::SPACE, c)
}

/// Python `str.isdigit()` for one character.
pub(crate) fn is_digit(c: char) -> bool {
    in_ranges(tables::DIGIT, c)
}

/// Not `str.isprintable()` for one character.
pub(crate) fn is_nonprintable(c: char) -> bool {
    in_ranges(tables::NONPRINT, c)
}

fn lower_char(c: char) -> char {
    let code = u32::from(c);
    tables::LOWER
        .binary_search_by_key(&code, |&(from, _)| from)
        .ok()
        .and_then(|i| tables::LOWER.get(i))
        .and_then(|&(_, to)| char::from_u32(to))
        .unwrap_or(c)
}

/// Python `str.lower()`, including U+0130 (two code points) and the final sigma rule.
pub(crate) fn py_lower(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '\u{130}' => out.push_str("i\u{307}"),
            '\u{3a3}' => {
                // Final sigma: preceded by a cased letter (skipping case-ignorable
                // characters) and not followed by one.
                let before = chars[..i]
                    .iter()
                    .rev()
                    .find(|&&p| !in_ranges(tables::CASE_IGNORABLE, p));
                let preceded = before.is_some_and(|&p| in_ranges(tables::CASED, p));
                let followed = chars[i + 1..]
                    .iter()
                    .find(|&&n| !in_ranges(tables::CASE_IGNORABLE, n))
                    .is_some_and(|&n| in_ranges(tables::CASED, n));
                out.push(if preceded && !followed {
                    '\u{3c2}'
                } else {
                    '\u{3c3}'
                });
            }
            _ => out.push(lower_char(c)),
        }
    }
    out
}

/// Python `str.isdigit()`: true for a non-empty string of digit characters.
pub(crate) fn str_is_digit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_digit)
}

/// Whether `word` is in the sorted word list `list`.
pub(crate) fn in_list(list: &[&str], word: &str) -> bool {
    list.binary_search(&word).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_semantics() {
        // \s includes these, but not U+200B or U+2060.
        for c in [
            '\u{1c}', '\u{1f}', '\u{85}', '\u{a0}', '\u{2028}', '\u{3000}',
        ] {
            assert!(is_space(c), "{c:?}");
        }
        for c in ['\u{200b}', '\u{2060}', 'a'] {
            assert!(!is_space(c), "{c:?}");
        }
        // isdigit is true for superscripts and circled digits.
        assert!(is_digit('²') && is_digit('①') && is_digit('٣'));
        assert!(!is_digit('½'));
        // \w includes ½ (isnumeric) and `_`, but not combining marks.
        assert!(is_word('½') && is_word('_') && is_word('é'));
        assert!(!is_word('\u{301}') && !is_word('-'));
    }

    #[test]
    fn lower_matches_python() {
        assert_eq!(py_lower("MAIN St"), "main st");
        assert_eq!(py_lower("\u{130}"), "i\u{307}");
        assert_eq!(py_lower("ΑΣ"), "ας");
        assert_eq!(py_lower("ΑΣΑ"), "ασα");
        assert_eq!(py_lower("Σ"), "σ");
        assert_eq!(py_lower("Α.Σ"), "α.ς");
        // Added to Unicode after 15.1: CPython 3.13 does not lowercase it.
        assert_eq!(py_lower("\u{a7cb}"), "\u{a7cb}");
    }
}
