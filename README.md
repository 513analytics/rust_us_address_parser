# usaddress-parser

A Rust port of [usaddress](https://github.com/datamade/usaddress) by [DataMade](https://datamade.us).

usaddress tags the parts of a US address string (street number, street name, city,
state, ZIP code, and so on) with a conditional random field (CRF). This crate does the
same in pure Rust: no Python and no C at build time or at run time. The model is
embedded in the crate, so there is nothing to download or train.

This crate is **not affiliated with or endorsed by DataMade** or The Atlanta Journal
Constitution. All credit for the method, the label set, the feature design, the word
lists, the model and the training data belongs to them.

## Install

```text
cargo add usaddress-parser
```

Minimum supported Rust version: 1.88. Optional features: `serde` (serialize and
deserialize the output types) and `cli` (the `usaddress-parser` binary).

## Usage

`parse` labels every token. `Label::as_str` gives the exact string Python's usaddress
uses.

```rust
use usaddress_parser::{parse, Label};

let parsed = parse("123 Main St, Springfield, IL 62701");
assert_eq!(parsed[0], ("123".to_owned(), Label::AddressNumber));
assert_eq!(parsed[1], ("Main".to_owned(), Label::StreetName));
assert_eq!(parsed[2].1.as_str(), "StreetNamePostType");
```

`tag` merges neighbouring tokens that share a label, strips spaces, commas and
semicolons from the ends of each value, and decides the address type. The components
come in order of first appearance, like the ordered dict of the Python package.

```rust
use usaddress_parser::{tag, AddressType};

let tagged = tag("Robie House, 5757 South Woodlawn Avenue, Chicago, IL 60637")?;
assert_eq!(tagged.get("BuildingName"), Some("Robie House"));
assert_eq!(tagged.get("StreetName"), Some("Woodlawn"));
assert_eq!(tagged.address_type, AddressType::StreetAddress);
for (label, value) in &tagged.components {
    println!("{label}: {value}");
}
# Ok::<(), usaddress_parser::RepeatedLabelError>(())
```

`tag_with_mapping` renames labels, for example to your own column names. Labels that
map to one name are merged when they are next to each other.

```rust
use usaddress_parser::{tag_with_mapping, TagMapping};

let mapping: TagMapping = [
    ("AddressNumber", "address1"),
    ("StreetNamePreDirectional", "address1"),
    ("StreetName", "address1"),
    ("StreetNamePostType", "address1"),
    ("PlaceName", "city"),
    ("StateName", "state"),
    ("ZipCode", "zip_code"),
]
.into();
let tagged = tag_with_mapping("5757 South Woodlawn Avenue, Chicago, IL 60637", &mapping)?;
assert_eq!(tagged.get("address1"), Some("5757 South Woodlawn Avenue"));
assert_eq!(tagged.get("zip_code"), Some("60637"));
# Ok::<(), usaddress_parser::RepeatedLabelError>(())
```

### Errors

`tag` returns a `RepeatedLabelError` when one label occurs in two separate parts of the
string, because the parts cannot be put in one field. Like the Python exception, it
carries the original string and the output of `parse`, so you can handle the string
yourself. Its `Display` is the Python message.

```rust
use usaddress_parser::tag;

match tag("1 Main St, 2 Oak St, Springfield, 3 Pine St") {
    Ok(tagged) => println!("{tagged:?}"),
    Err(e) => {
        assert_eq!(e.repeated_label, "AddressNumber");
        assert_eq!(e.original_string, "1 Main St, 2 Oak St, Springfield, 3 Pine St");
        assert!(!e.parsed_string.is_empty());
    }
}
```

The model is loaded once, on first use, and shared by all threads: the functions take
no lock and can be called from any number of threads at the same time.

### Command line

```text
cargo install usaddress-parser --features cli

usaddress-parser tag "123 Main St, Springfield, IL 62701"
usaddress-parser parse "123 Main St, Springfield, IL 62701"
printf '123 Main St\nPO Box 5, Reno NV\n' | usaddress-parser tag --jsonl
```

`tag` prints `{"address_type": ..., "components": {...}}`; `parse` prints
`{"tokens": [{"token": ..., "label": ...}]}`. With `--jsonl`, each input line gives one
JSON object that also has an `"input"` field. A repeated label is reported as
`{"error": "RepeatedLabelError", ...}`; `tag <ADDRESS>` then exits with status 1.

## Labels

The labels of the model, from the
[usaddress documentation](https://usaddress.readthedocs.io/). They are the variants of
`Label`. `tag` also produces `Second` + a street label (`SecondStreetName`,
`SecondStreetNamePostType`, and so on) for the second street of an intersection.

| Label | Meaning |
|---|---|
| `AddressNumber` | The address number. |
| `AddressNumberPrefix` | A modifier before an address number, such as `Mile` or `#`. |
| `AddressNumberSuffix` | A modifier after an address number, such as `B` or `1/2`. |
| `BuildingName` | The name of a building, such as `Atlanta Financial Center`. |
| `CornerOf` | Words indicating that an address is a corner, such as `Junction` or `corner of`. |
| `IntersectionSeparator` | A conjunction connecting parts of an intersection, such as `and` or `&`. |
| `LandmarkName` | The name of a landmark, such as `Wrigley Field` or `Union Station`. |
| `NotAddress` | A non-address component that does not refer to a recipient. |
| `OccupancyType` | A type of occupancy within a building, such as `Suite`, `Apt` or `Floor`. |
| `OccupancyIdentifier` | The identifier of an occupancy, often a number or letter. |
| `PlaceName` | City. |
| `Recipient` | A non-address recipient, such as the name of a person or an organization. |
| `StateName` | State. |
| `StreetName` | Street name, excluding type and direction. |
| `StreetNamePreDirectional` | A direction before a street name, such as `North` or `S`. |
| `StreetNamePreModifier` | A modifier before a street name that is not a direction, such as `Old`. |
| `StreetNamePreType` | A street type that comes before a street name, such as `Route` or `Ave`. |
| `StreetNamePostDirectional` | A direction after a street name, such as `North` or `S`. |
| `StreetNamePostModifier` | A modifier after a street name, such as `Ext`. |
| `StreetNamePostType` | A street type that comes after a street name, such as `Avenue` or `Rd`. |
| `SubaddressIdentifier` | The name or identifier of a subaddress component. |
| `SubaddressType` | A level of detail in an address that is not an occupancy within a building, such as `Building` or `Tower`. |
| `USPSBoxGroupID` | The identifier of a USPS box group, usually a number. |
| `USPSBoxGroupType` | A name for a group of USPS boxes, such as `RR`. |
| `USPSBoxID` | The identifier of a USPS box, usually a number. |
| `USPSBoxType` | A USPS box, such as `P.O. Box`. |
| `ZipCode` | ZIP code. |
| `ZipPlus4` | The four digits of a ZIP+4 code. In the model, not in the upstream list. |
| `CountryName` | The country. In the model, not in the upstream list. |

## Parity with usaddress

The crate matches **usaddress 0.5.16** (git tag `v0.5.16`, with python-crfsuite 0.9.12)
and ships the official model from that release unchanged. The goal is the same output as
the Python package for every input, including its quirks.

This is tested against goldens that were generated by the pinned Python packages
(`parity/` in the repository): for 11,033 inputs (the upstream test cases, the upstream
training and test corpora, and an edge-case set), the tests compare the tokens, every
feature name and weight (bit for bit), the labels, and the results and errors of `tag`
with and without a tag mapping. All of them match. Where upstream looks wrong, this crate
is wrong in the same way. See [PARITY.md](https://github.com/513analytics/rust_us_address_parser/blob/main/PARITY.md) for the quirks that were ported.

## Credits

- [usaddress](https://github.com/datamade/usaddress) and
  [parserator](https://github.com/datamade/parserator), by [DataMade](https://datamade.us)
  (MIT). The model, the training data, the features and the label set come from usaddress.
- [CRFsuite](https://github.com/chokkan/crfsuite) by Naoaki Okazaki (BSD-3-Clause):
  the CRF implementation and model file format.
- [crfs](https://github.com/messense/crfs-rs) by messense (MIT): the pure-Rust port of
  CRFsuite that this crate uses for tagging.
- [python-crfsuite](https://github.com/scrapinghub/python-crfsuite) by ScrapingHub
  (MIT): used to train the reference model and to generate the parity goldens.
- The training data includes the IITB / Sunita Sarawagi us50 address set
  (University of Illinois/NCSA license), and rows derived from OpenStreetMap
  (© OpenStreetMap contributors, ODbL) and OpenAddresses. See
  [MODELS.md](https://github.com/513analytics/rust_us_address_parser/blob/main/models/MODELS.md) for what is known about them.

Full license texts: [THIRD_PARTY_LICENSES.md](https://github.com/513analytics/rust_us_address_parser/blob/main/THIRD_PARTY_LICENSES.md).

## Authorship

The Rust code in this crate was written by Claude (Anthropic) — Claude Opus 5.5 and
Claude Sonnet 5.5, working in Claude Code — directed and reviewed by 513 Analytics LLC.

## Roadmap

Training a model from your own labeled XML (a parserator-compatible trainer built on
`crfs`) is planned for a later release. Version 0.1 only tags.

## License

MIT, Copyright (c) 2026 513 Analytics LLC, with portions Copyright (c) 2014 The Atlanta
Journal Constitution (usaddress). See [LICENSE](https://github.com/513analytics/rust_us_address_parser/blob/main/LICENSE). Third-party notices are in
[THIRD_PARTY_LICENSES.md](https://github.com/513analytics/rust_us_address_parser/blob/main/THIRD_PARTY_LICENSES.md).
