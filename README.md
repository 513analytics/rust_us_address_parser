# usaddress-parser

A Rust port of [usaddress](https://github.com/datamade/usaddress) by [DataMade](https://datamade.us).

usaddress tags the parts of a US address string (street number, street name, city,
state, ZIP code, and so on) with a conditional random field (CRF). This crate does the
same in pure Rust: no Python and no C at build time or at run time. The model is
embedded in the crate, so there is nothing to download or train. You can also train a
model on your own labeled strings and load it.

This crate is **not affiliated with or endorsed by DataMade** or The Atlanta Journal
Constitution. All credit for the method, the label set, the feature design, the word
lists, the model and the training data belongs to them.

## Install

```text
cargo add usaddress-parser@0.2
```

Minimum supported Rust version: 1.88.

| Feature | What it adds | Extra dependencies |
|---|---|---|
| (default) | `parse`, `tag`, the embedded model, custom models with `Parser` | none beyond `crfs` |
| `serde` | `Serialize` and `Deserialize` for the output types | `serde` |
| `train` | the `train` module: read parserator XML and train a model | `roxmltree` |
| `cli` | the `usaddress-parser` binary (`parse`, `tag`) | `serde`, `serde_json` |
| `cli` and `train` | also `usaddress-parser train` | |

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

### Custom models

A `Parser` owns a model in CRFsuite's file format and offers `parse`, `tag` and
`tag_with_mapping` like the free functions, which always use the embedded model. It is
`Send` and `Sync`.

```rust,no_run
use usaddress_parser::Parser;

let parser = Parser::from_path("model.crfsuite")?; // or Parser::from_bytes(bytes)
let tagged = parser.tag("123 Main St, Springfield, IL 62701")?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Loading checks the whole file, so a truncated or corrupt model is a `ModelError` and not
a panic, and a model with a label that `Label` does not have is rejected. The format has
no checksum, so a damaged weight or name can still load and label differently. A model
file made by python-crfsuite for usaddress loads too.

## Training

With the `train` feature the crate trains a model from
[parserator](https://github.com/datamade/parserator) XML, with the features that tagging
uses:

```rust,no_run
# #[cfg(feature = "train")]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use usaddress_parser::train::{self, Options};

let examples = train::read_xml("labeled.xml")?;
let summary = train::train(&examples, &Options::default(), "model.crfsuite")?;
println!("{} rows used", summary.examples_used);
# Ok(())
# }
# #[cfg(not(feature = "train"))]
# fn main() {}
```

Exact duplicate rows are dropped and the order of the rest is kept, so the same input
gives the same file. `Options::default()` has parserator's regularization (`c1` 0.1,
`c2` 0.01, `min_freq` 0) and `max_iterations: None`, which means
`train::DEFAULT_MAX_ITERATIONS`, 1000 optimizer steps.

**The trainer is not CRFsuite's.** It is the L-BFGS trainer of `crfs` 0.4.1, which has a
different line search and lacks CRFsuite's test for "the objective has stopped
improving". The limit of 1000 steps stands in for that test. It is still more steps than
python-crfsuite takes, each is slower, and the model's weights differ, though its labels
hardly do. The measured times, differences and accuracy are in
[parity/TRAINING.md](https://github.com/513analytics/rust_us_address_parser/blob/main/parity/TRAINING.md).

## Command line

```text
cargo install usaddress-parser@0.2 --features cli,train

usaddress-parser parse [OPTIONS] [TEXT]
usaddress-parser tag   [OPTIONS] [TEXT]
usaddress-parser train [OPTIONS] -o MODEL XML...
usaddress-parser --help | --version
```

| Option | Meaning |
|---|---|
| `--jsonl` | One input per line on stdin, one JSON object per line on stdout. Not with TEXT. |
| `--model PATH` | Use a custom model file. |
| `--` | End of options, so TEXT may start with `-`. |
| `-o`, `--output PATH` | `train`: where to write the model. |
| `--c1`, `--c2`, `--min-freq`, `--max-iterations` | `train`: the parameters of `Options`. |

Every input gives one JSON object, the same for a single TEXT and with `--jsonl`:

```json
{"input":"123 Main","tokens":[{"token":"123","label":"AddressNumber"},{"token":"Main","label":"StreetName"}]}
{"input":"123 Main St","address_type":"Street Address","components":{"AddressNumber":"123","StreetName":"Main","StreetNamePostType":"St"}}
{"input":"...","error":{"type":"RepeatedLabelError","message":"...","repeated_label":"...","tokens":[{"token":"...","label":"..."}]}}
```

`train` prints `{"model":"PATH","examples_read":N,"duplicates_dropped":N,"examples_used":N}`.

| Exit status | Meaning |
|---|---|
| 0 | Success. With `--jsonl`, repeated labels are reported on their lines. |
| 1 | `tag` of a single TEXT found a repeated label (the JSON is on stdout, the message on stderr), or training failed. |
| 2 | Usage error, unreadable model or I/O error. |

A `\r` at the end of a line is removed, an empty line is an empty input, a line that is
not UTF-8 is decoded lossily, and a closed output pipe ends the program quietly.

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
  CRFsuite that this crate uses for tagging and training.
- [python-crfsuite](https://github.com/scrapinghub/python-crfsuite) by ScrapingHub
  (MIT): used to train the reference model and to generate the parity goldens.
- The training data includes the IITB / Sunita Sarawagi us50 address set
  (University of Illinois/NCSA license), and rows derived from OpenStreetMap
  (© OpenStreetMap contributors, ODbL) and OpenAddresses. See
  [MODELS.md](https://github.com/513analytics/rust_us_address_parser/blob/main/models/MODELS.md) for what is known about them.

Full license texts: [THIRD_PARTY_LICENSES.md](https://github.com/513analytics/rust_us_address_parser/blob/main/THIRD_PARTY_LICENSES.md).

## Authorship

The Rust code in this crate was written by Claude (Anthropic) — Claude Opus 5.5 and
Claude Sonnet 5.5 and 5.6, working in Claude Code — directed and reviewed by 513 Analytics LLC.

## License

MIT, Copyright (c) 2026 513 Analytics LLC, with portions Copyright (c) 2014 The Atlanta
Journal Constitution (usaddress). See [LICENSE](https://github.com/513analytics/rust_us_address_parser/blob/main/LICENSE). Third-party notices are in
[THIRD_PARTY_LICENSES.md](https://github.com/513analytics/rust_us_address_parser/blob/main/THIRD_PARTY_LICENSES.md).
