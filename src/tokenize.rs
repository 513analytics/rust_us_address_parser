//! The tokenizer: a hand-written equivalent of upstream's regular expression.

use crate::charclass::{is_space, is_word};

/// First character class of upstream's pattern: `[^\s,;#&()]`.
fn is_body(c: char) -> bool {
    !is_space(c) && !matches!(c, ',' | ';' | '#' | '&' | '(' | ')')
}

/// Trailing class of upstream's pattern: `[.,;)\n]`.
fn is_trailing(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ')' | '\n')
}

/// Replace `&#38;` and `&amp;` with `&` in one left-to-right pass, like
/// `re.sub("(&#38;)|(&amp;)", "&", s)` (a replacement is never rescanned).
fn unescape_ampersands(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("&#38;") {
            out.push('&');
            rest = &rest["&#38;".len()..];
        } else if rest.starts_with("&amp;") {
            out.push('&');
            rest = &rest["&amp;".len()..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// Tokenize an address string. This is upstream's `usaddress.tokenize`.
pub(crate) fn tokenize(address: &str) -> Vec<String> {
    // Upstream: \(*\b[^\s,;#&()]+[.,;)\n]*  |  [#&]
    let chars = unescape_ampersands(address);
    let n = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < n {
        // \(* : greedy. Giving parentheses back can never help, because the next
        // class excludes "(".
        let mut j = i;
        while j < n && chars[j] == '(' {
            j += 1;
        }
        if j < n && is_body(chars[j]) {
            // \b between chars[j - 1] and chars[j].
            let prev_word = j > 0 && is_word(chars[j - 1]);
            if prev_word != is_word(chars[j]) {
                let mut m = j;
                while m < n && is_body(chars[m]) {
                    m += 1;
                }
                while m < n && is_trailing(chars[m]) {
                    m += 1;
                }
                tokens.push(chars[i..m].iter().collect());
                i = m;
                continue;
            }
        }
        if matches!(chars[i], '#' | '&') {
            tokens.push(chars[i].to_string());
        }
        i += 1;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::tokenize;

    fn t(s: &str) -> Vec<String> {
        tokenize(s)
    }

    #[test]
    fn basic() {
        assert_eq!(t("123 Main St."), ["123", "Main", "St."]);
        assert_eq!(t("a, b;c"), ["a,", "b;", "c"]);
        assert_eq!(t("Apt #4"), ["Apt", "#", "4"]);
        assert_eq!(t("A&B"), ["A", "&", "B"]);
        assert_eq!(t(""), Vec::<String>::new());
        assert_eq!(t("   ,;  "), Vec::<String>::new());
    }

    #[test]
    fn parentheses() {
        assert_eq!(t("(rear) unit"), ["(rear)", "unit"]);
        assert_eq!(t("ab(cd"), ["ab", "(cd"]);
        assert_eq!(t("(((x"), ["(((x"]);
        assert_eq!(t("((("), Vec::<String>::new());
    }

    #[test]
    fn word_boundary_quirks() {
        // No \b at the start, so a leading "-" is dropped.
        assert_eq!(t("-ab"), ["ab"]);
        assert_eq!(t("a-b"), ["a-b"]);
        assert_eq!(t("--"), Vec::<String>::new());
    }

    #[test]
    fn newline_stays_in_token() {
        assert_eq!(t("Main St\nCity"), ["Main", "St\n", "City"]);
        assert_eq!(t("a.,;\n b"), ["a.,;\n", "b"]);
    }

    #[test]
    fn ampersand_entities() {
        assert_eq!(t("A &amp; B"), ["A", "&", "B"]);
        assert_eq!(t("A &#38; B"), ["A", "&", "B"]);
        // One pass: the result of a replacement is not rescanned.
        assert_eq!(t("&amp;#38;"), ["&", "#", "38;"]);
    }

    #[test]
    fn unicode_whitespace() {
        assert_eq!(t("a\u{a0}b"), ["a", "b"]);
        assert_eq!(t("a\u{3000}b\u{85}c"), ["a", "b", "c"]);
        assert_eq!(t("a\u{200b}b"), ["a\u{200b}b"]);
        assert_eq!(t("a\u{1c}b"), ["a", "b"]);
    }
}
