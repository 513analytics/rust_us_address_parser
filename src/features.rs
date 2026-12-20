//! Token features, flattened the way python-crfsuite hands them to CRFsuite.
//!
//! Upstream builds nested dicts (`tokenFeatures`, `tokens2features`); python-crfsuite
//! turns each dict into attributes: nested keys are joined with `:`, a `str` value
//! becomes part of the name with weight 1.0, and a `bool` keeps the key with weight
//! 1.0 or 0.0 (see `parity/README.md`). This module builds those attributes directly.

use crate::charclass::{in_list, is_word, py_lower, str_is_digit};
use crate::tables::{DIRECTIONS, STREET_NAMES};

/// One flattened attribute: name and weight.
pub(crate) type Attr = (String, f64);

/// The features of a single token (upstream's `tokenFeatures`).
struct TokenFeatures {
    abbrev: bool,
    digits: &'static str,
    /// `None` when upstream's value is `False` (all-digit tokens).
    word: Option<String>,
    /// `None` when upstream's value is `False` (non-digit tokens).
    trailing_zeros: Option<String>,
    length: String,
    /// `None` when upstream's value is `False`.
    endsinpunc: Option<char>,
    directional: bool,
    street_name: bool,
    has_vowels: bool,
}

/// `re.sub(r"(^[\W]*)|([^.\w]*$)", "", token, flags=re.UNICODE)`: strip the leading run
/// of non-word characters and the trailing run of characters that are neither `.` nor
/// word characters. A token without a word character becomes empty.
fn token_clean(token: &str) -> Vec<char> {
    let chars: Vec<char> = token.chars().collect();
    let Some(start) = chars.iter().position(|&c| is_word(c)) else {
        return Vec::new();
    };
    let end = chars
        .iter()
        .rposition(|&c| c == '.' || is_word(c))
        .map_or(start, |p| p + 1);
    chars[start..end.max(start)].to_vec()
}

/// `bool(re.match(r".+[^.\w]", token))`: some character after the first one, at or
/// before the first newline, is neither `.` nor a word character.
fn ends_in_punctuation_pattern(chars: &[char]) -> bool {
    let first_newline = chars.iter().position(|&c| c == '\n').unwrap_or(chars.len());
    let last = first_newline.min(chars.len().saturating_sub(1));
    (1..=last).any(|i| chars.get(i).is_some_and(|&c| c != '.' && !is_word(c)))
}

fn digits(clean: &str) -> &'static str {
    if str_is_digit(clean) {
        "all_digits"
    } else if clean.chars().any(|c| c.is_ascii_digit()) {
        "some_digits"
    } else {
        "no_digits"
    }
}

fn token_features(token: &str) -> TokenFeatures {
    let clean: String = if matches!(token, "&" | "#" | "½") {
        token.to_owned()
    } else {
        token_clean(token).into_iter().collect()
    };
    let abbrev_lower: String = py_lower(&clean).chars().filter(|&c| c != '.').collect();
    let is_digit = str_is_digit(&abbrev_lower);
    let token_chars: Vec<char> = token.chars().collect();

    TokenFeatures {
        abbrev: clean.ends_with('.'),
        digits: digits(&clean),
        word: (!is_digit).then(|| abbrev_lower.clone()),
        trailing_zeros: is_digit.then(|| {
            abbrev_lower
                .chars()
                .rev()
                .take_while(|&c| c == '0')
                .collect()
        }),
        length: format!(
            "{}:{}",
            if is_digit { "d" } else { "w" },
            abbrev_lower.chars().count()
        ),
        endsinpunc: if ends_in_punctuation_pattern(&token_chars) {
            token_chars.last().copied()
        } else {
            None
        },
        directional: in_list(DIRECTIONS, &abbrev_lower),
        street_name: in_list(STREET_NAMES, &abbrev_lower),
        has_vowels: abbrev_lower.chars().skip(1).any(|c| "aeiou".contains(c)),
    }
}

/// python-crfsuite hands attribute names to CRFsuite as C strings, so a name is cut at
/// its first NUL character.
fn c_string(mut name: String) -> String {
    if let Some(pos) = name.find('\0') {
        name.truncate(pos);
    }
    name
}

impl TokenFeatures {
    /// Push the flattened attributes, every name prefixed with `prefix`.
    fn flatten_into(&self, prefix: &str, out: &mut Vec<Attr>) {
        let flag = |name: &str, on: bool| (c_string(format!("{prefix}{name}")), f64::from(on));
        let text = |name: &str, value: &str| (c_string(format!("{prefix}{name}:{value}")), 1.0);
        out.push(flag("abbrev", self.abbrev));
        out.push(text("digits", self.digits));
        out.push(match &self.word {
            Some(w) => text("word", w),
            None => flag("word", false),
        });
        out.push(match &self.trailing_zeros {
            Some(z) => text("trailing.zeros", z),
            None => flag("trailing.zeros", false),
        });
        out.push(text("length", &self.length));
        out.push(match self.endsinpunc {
            Some(c) => text("endsinpunc", c.encode_utf8(&mut [0; 4])),
            None => flag("endsinpunc", false),
        });
        out.push(flag("directional", self.directional));
        out.push(flag("street_name", self.street_name));
        out.push(flag("has.vowels", self.has_vowels));
    }
}

/// Upstream's `tokens2features`, flattened. Returns one attribute list per token.
pub(crate) fn tokens2features(tokens: &[String]) -> Vec<Vec<Attr>> {
    let base: Vec<TokenFeatures> = tokens.iter().map(|t| token_features(t)).collect();
    let n = base.len();
    let mut result = Vec::with_capacity(n);
    for (i, current) in base.iter().enumerate() {
        let mut attrs = Vec::with_capacity(9 * 3 + 4);
        current.flatten_into("", &mut attrs);
        if i > 0 {
            base[i - 1].flatten_into("previous:", &mut attrs);
            if i == 1 {
                attrs.push(("previous:address.start".to_owned(), 1.0));
            }
        }
        if i + 1 < n {
            base[i + 1].flatten_into("next:", &mut attrs);
            if i + 2 == n {
                attrs.push(("next:address.end".to_owned(), 1.0));
            }
        }
        if i == 0 {
            attrs.push(("address.start".to_owned(), 1.0));
        }
        if i + 1 == n {
            attrs.push(("address.end".to_owned(), 1.0));
        }
        result.push(attrs);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(token: &str) -> Vec<Attr> {
        let mut v = Vec::new();
        token_features(token).flatten_into("", &mut v);
        v
    }

    fn has(attrs: &[Attr], name: &str, weight: f64) -> bool {
        attrs.iter().any(|(n, w)| n == name && *w == weight)
    }

    #[test]
    fn token_clean_matches_regex() {
        let c = |s: &str| token_clean(s).into_iter().collect::<String>();
        assert_eq!(c("St."), "St.");
        assert_eq!(c("(rear)"), "rear");
        assert_eq!(c("Main,"), "Main");
        assert_eq!(c("..a.."), "a..");
        assert_eq!(c("a.\n"), "a.");
        assert_eq!(c("---"), "");
    }

    #[test]
    fn digits_and_zeros() {
        let a = f("1200");
        assert!(has(&a, "digits:all_digits", 1.0));
        assert!(has(&a, "word", 0.0));
        assert!(has(&a, "trailing.zeros:00", 1.0));
        assert!(has(&a, "length:d:4", 1.0));
        let b = f("4B");
        assert!(has(&b, "digits:some_digits", 1.0));
        assert!(has(&b, "word:4b", 1.0));
        assert!(has(&b, "trailing.zeros", 0.0));
    }

    #[test]
    fn unicode_digits_and_lowering() {
        // isdigit() is true for superscripts, but some_digits looks at ASCII only.
        let a = f("²");
        assert!(has(&a, "digits:all_digits", 1.0));
        assert!(has(&a, "trailing.zeros:", 1.0));
        // U+0130 lowercases to two code points.
        assert!(has(&f("İ"), "length:w:2", 1.0));
    }

    #[test]
    fn endsinpunc_pattern() {
        assert!(has(&f("Main,"), "endsinpunc:,", 1.0));
        assert!(has(&f("St."), "endsinpunc", 0.0));
        assert!(has(&f("St\n"), "endsinpunc:\n", 1.0));
        assert!(has(&f("(rear)"), "endsinpunc:)", 1.0));
        assert!(has(&f("(rear"), "endsinpunc", 0.0));
    }

    #[test]
    fn names_are_cut_at_nul() {
        assert!(has(&f("St\0Apt"), "word:st", 1.0));
    }

    #[test]
    fn sequence_flags() {
        let one = tokens2features(&["a".to_owned()]);
        assert!(has(&one[0], "address.start", 1.0) && has(&one[0], "address.end", 1.0));
        let two = tokens2features(&["a".to_owned(), "b".to_owned()]);
        assert!(has(&two[0], "next:address.end", 1.0));
        assert!(has(&two[1], "previous:address.start", 1.0));
        assert!(tokens2features(&[]).is_empty());
    }
}
