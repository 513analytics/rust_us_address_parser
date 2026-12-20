# Parity with usaddress 0.5.16

`usaddress-parser` 0.1 reproduces the output of the Python package
[usaddress](https://github.com/datamade/usaddress) 0.5.16 (python-crfsuite 0.9.12, the
model from the 0.5.16 wheel). Where upstream's behaviour looks wrong, this crate does the
same and the quirk is listed here.

## How it is tested

`parity/` is a `uv` project pinned to the upstream versions. `gen_goldens.py` runs the
Python package on 11,033 inputs and records, per input, the tokens, the features as
python-crfsuite flattens them (names and weights), the labels, and the result or error of
`tag()` with and without a `tag_mapping`. `tests/parity.rs` runs the same inputs through
this crate and compares everything: tokens, every feature name and weight (bit for bit),
labels, `tag` and `tag_mapped` including the fields and the message of
`RepeatedLabelError`. All of them match (see the README of `parity/` for the corpora).

The Unicode tables in `src/tables.rs` are generated from CPython 3.13 (Unicode 15.1) by
`parity/gen_tables.py`. A further 20,000 random strings (mixed Unicode, whitespace, NUL,
combining marks, digits of other scripts, sigma, `&amp;`) were compared with the Python
package during development and matched too; `PARITY_EXTRA=file.jsonl cargo test --test
parity` runs any such file written with `gen_goldens.py`'s `record()`.

## Quirks that are ported

Tokenizer

- The pattern is `\(*\b[^\s,;#&()]+[.,;)\n]*|[#&]` in Python's UNICODE mode. `\w`, `\s`
  and `\b` follow Python, not the `regex` crate: `\w` is `str.isalnum()` or `_` (so it
  excludes combining marks and includes `½` and `²`), `\s` includes U+001C to U+001F,
  U+0085, U+00A0, U+2028, U+2029, U+3000 and excludes U+200B and U+2060.
- `\b` is needed before the first character of a token, so a leading `-` or `.` is
  dropped: `-ab` gives `ab`, while `a-b` stays whole. A string of only such characters has
  no tokens.
- `&amp;` and `&#38;` become `&` in one pass; the result is not rescanned, so `&amp;#38;`
  gives `&`, `#`, `38;`.
- A trailing newline stays inside its token (`St\n`), as do other trailing `. , ; )`.
- Parentheses are only part of a token when a word follows: `(rear)` is one token, `(((`
  is none.

Features

- `&`, `#` and `½` are used as they are; every other token is stripped with
  `re.sub(r"(^[\W]*)|([^.\w]*$)", "", token)`: the leading non-word run (including `.`)
  and the trailing run of characters that are neither `.` nor word characters.
- `isdigit()` is Python's: true for `²`, `①` and Arabic-Indic digits, so such a token has
  `digits:all_digits`, `length:d:N` and `trailing.zeros:`. `some_digits` and the trailing
  zeros look at ASCII `0-9` only.
- `str.lower()` is Python's: `İ` becomes two code points, and a capital sigma follows the
  final-sigma rule. `length` counts code points, after removing `.`.
- `has.vowels` ignores the first code point.
- `endsinpunc` is `re.match(r".+[^.\w]", token)`, which is not anchored at the end: it is
  true when any character after the first, up to the first newline, is neither `.` nor a
  word character. `(rear)` therefore has `endsinpunc:)`, but `(rear` has none. The value is
  the last character of the token.
- A false feature is still emitted, with weight 0.0 (for example `word` for a numeric
  token), as python-crfsuite does. A string feature with an empty value gives a name with
  a trailing colon (`trailing.zeros:`).
- python-crfsuite passes attribute names to CRFsuite as C strings, so a name is cut at the
  first NUL character (`St\0Apt` gives `word:st`).
- `previous:address.start` is only set on the second token and `next:address.end` only on
  the second-to-last one; the neighbour features are copies of the neighbour's base
  features (no nesting beyond one level).

Tagging

- The model has 29 labels. `ZipPlus4` and `CountryName` are in the model but not in
  upstream's `LABELS` list or documentation.
- The `Second` prefix is added to every label that contains `StreetName`, after the
  `IntersectionSeparator`. The tag mapping is applied after that, with the prefixed label
  as key. An empty mapped value counts as "no mapping".
- Tokens of one label merge only when adjacent. The same label in two separate places
  raises `RepeatedLabelError` (with a mapping, after mapping: two different labels mapped
  to one name merge when adjacent and fail when not). `repeated_label` is the mapped
  label; `parsed_string` has the original model labels.
- Values are joined with a space and stripped of ` `, `,` and `;` at both ends.
- The address type is decided from the labels before mapping, in this order: `Street
  Address` (has `AddressNumber` and is not an intersection), `Intersection` (has a
  separator and no `AddressNumber`), `PO Box` (has `USPSBoxID`), `Ambiguous`. An empty
  string gives no components and `Ambiguous`.
- The exception text is `probableparsing`'s message with Python's `repr` of the
  `(token, label)` list, including its quote choice and `\x`, `\u` and `\U` escapes for
  non-printable characters (printability is from CPython's tables).

## Not ported

- Python `bytes` input (the Rust API takes `&str`) and lone surrogates (not valid in a
  Rust string).
- `tokenFeatures` raises `IndexError` in Python for a token that cleans to nothing. Such a
  token cannot come out of `tokenize`, so the case does not occur in this crate.
- Characters added to Unicode after 15.1 are unknown, as they are to CPython 3.13: the
  character tables are fixed and do not change with the Rust toolchain.
