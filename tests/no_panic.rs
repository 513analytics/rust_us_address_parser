//! No input may panic. Deterministic pseudo-random strings over the whole of Unicode,
//! with extra weight on the characters that matter to the tokenizer and the features.

use usaddress_parser::{TagMapping, parse, tag, tag_with_mapping, tokenize};

/// xorshift64*, seeded: the same strings on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const INTERESTING: &[char] = &[
    '\0',
    '\n',
    '\r',
    '\t',
    ' ',
    ',',
    ';',
    '#',
    '&',
    '(',
    ')',
    '.',
    '-',
    '_',
    '\'',
    '"',
    '\\',
    '½',
    '²',
    '①',
    'İ',
    'Σ',
    'ς',
    '\u{85}',
    '\u{a0}',
    '\u{1c}',
    '\u{200b}',
    '\u{2028}',
    '\u{3000}',
    '\u{301}',
    '\u{feff}',
    '😀',
    '\u{10ffff}',
    '\u{e0001}',
    '١',
    '0',
    '9',
    'a',
    'Z',
];

fn random_string(rng: &mut Rng) -> String {
    let len = rng.below(40) as usize;
    (0..len)
        .map(|_| match rng.below(10) {
            0..=4 => INTERESTING[rng.below(INTERESTING.len() as u64) as usize],
            5..=6 => char::from_u32(0x20 + rng.below(0x5f) as u32).unwrap_or('?'),
            _ => loop {
                let c = rng.below(0x11_0000) as u32;
                if let Some(c) = char::from_u32(c) {
                    break c;
                }
            },
        })
        .collect()
}

#[test]
fn arbitrary_unicode_never_panics() {
    let mut rng = Rng(0x5eed_0fad_d7e5_5aa5);
    let mapping: TagMapping = [("StreetName", "street"), ("PlaceName", "street")].into();
    for _ in 0..5_000 {
        let s = random_string(&mut rng);
        let tokens = tokenize(&s);
        assert_eq!(parse(&s).len(), tokens.len());
        let _ = tag(&s);
        let _ = tag_with_mapping(&s, &mapping);
    }
}

#[test]
fn degenerate_inputs() {
    let long = "9".repeat(100_000);
    let many = "a ".repeat(50_000);
    for s in [
        "",
        " ",
        "\n",
        "(",
        "((((",
        ")",
        "#",
        "&",
        "&amp;",
        "&#38;",
        ".",
        "...",
        "\u{0}",
        "\u{10ffff}",
        long.as_str(),
        many.as_str(),
    ] {
        let _ = parse(s);
        let _ = tag(s);
    }
}
