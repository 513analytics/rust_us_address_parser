#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod charclass;
mod features;
mod label;
mod model_check;
mod parser;
mod pyrepr;
mod tables;
mod tag;
mod tokenize;
#[cfg(feature = "train")]
pub mod train;

use std::sync::LazyLock;

use crfs::{Attribute, Model, Tagger};

pub use label::{AddressType, Label, ParseLabelError};
pub use parser::{ModelError, Parser};
pub use tag::{RepeatedLabelError, TagMapping, Tagged};

/// The usaddress 0.5.16 model, in CRFsuite's file format (see `models/MODELS.md`).
static MODEL_BYTES: &[u8] = include_bytes!("../models/usaddr.crfsuite");

/// The model, parsed once. `None` only if the embedded bytes were corrupt, which the
/// test suite rules out.
static MODEL: LazyLock<Option<Model<'static>>> = LazyLock::new(|| Model::new(MODEL_BYTES).ok());

/// The tagger, built once and shared by all threads. `Tagger::tag` takes `&self` and
/// keeps no per-call state in the tagger, so concurrent calls need no lock.
static TAGGER: LazyLock<Option<Tagger<'static>>> =
    LazyLock::new(|| MODEL.as_ref().and_then(|m| m.tagger().ok()));

/// Split an address string into tokens. This is upstream's `usaddress.tokenize`.
///
/// Whitespace, `,`, `;`, `(` and `)` separate tokens, and `#` and `&` are tokens of their
/// own. Trailing punctuation (`. , ; )` and a newline) stays with its token, so
/// `"Main St."` gives `["Main", "St."]`. `&amp;` and `&#38;` are read as `&`.
///
/// ```
/// use usaddress_parser::tokenize;
///
/// assert_eq!(tokenize("123 Main St., Apt #4"), ["123", "Main", "St.,", "Apt", "#", "4"]);
/// assert!(tokenize("   ").is_empty());
/// ```
#[must_use]
pub fn tokenize(address: &str) -> Vec<String> {
    tokenize::tokenize(address)
}

/// Label each token of an address. This is upstream's `usaddress.parse`.
///
/// The result has one `(token, label)` pair per token; an input without tokens gives an
/// empty list.
///
/// ```
/// use usaddress_parser::{parse, Label};
///
/// let parsed = parse("123 Main St");
/// assert_eq!(parsed[0], ("123".to_owned(), Label::AddressNumber));
/// assert_eq!(parsed[2], ("St".to_owned(), Label::StreetNamePostType));
/// ```
#[must_use]
pub fn parse(address: &str) -> Vec<(String, Label)> {
    parse_with(TAGGER.as_ref(), address)
}

/// The labelling shared by [`parse`] and [`Parser::parse`].
fn parse_with(tagger: Option<&Tagger<'_>>, address: &str) -> Vec<(String, Label)> {
    let tokens = tokenize::tokenize(address);
    if tokens.is_empty() {
        return Vec::new();
    }
    let xseq = attributes(&tokens);

    let labels: Option<Vec<Label>> = tagger
        .and_then(|tagger| tagger.tag(&xseq).ok())
        .filter(|labels| labels.len() == tokens.len())
        .and_then(|labels| labels.into_iter().map(|l| l.parse().ok()).collect());

    match labels {
        Some(labels) => tokens.into_iter().zip(labels).collect(),
        // Unreachable with a model that passed loading; keeps the function total.
        None => tokens.into_iter().map(|t| (t, Label::NotAddress)).collect(),
    }
}

/// The attributes of each token, as `crfs` takes them for tagging and training.
fn attributes(tokens: &[String]) -> Vec<Vec<Attribute>> {
    features::tokens2features(tokens)
        .into_iter()
        .map(|item| {
            item.into_iter()
                .map(|(name, weight)| Attribute::new(name, weight))
                .collect()
        })
        .collect()
}

/// Group the labelled tokens of an address into components. This is upstream's
/// `usaddress.tag` without a tag mapping.
///
/// Components keep the order in which their labels first appear. For an intersection,
/// the street labels after the separator get a `Second` prefix. Tokens of one label are
/// joined with a space and stripped of spaces, commas and semicolons at both ends.
///
/// # Errors
///
/// [`RepeatedLabelError`] if one label occurs in two parts of the string that are not
/// next to each other.
///
/// ```
/// use usaddress_parser::{tag, AddressType};
///
/// let tagged = tag("1600 Pennsylvania Ave NW, Washington, DC 20500")?;
/// assert_eq!(tagged.get("AddressNumber"), Some("1600"));
/// assert_eq!(tagged.get("StreetName"), Some("Pennsylvania"));
/// assert_eq!(tagged.get("ZipCode"), Some("20500"));
/// assert_eq!(tagged.address_type, AddressType::StreetAddress);
/// # Ok::<(), usaddress_parser::RepeatedLabelError>(())
/// ```
pub fn tag(address: &str) -> Result<Tagged, RepeatedLabelError> {
    tag::tag(address, parse(address), None)
}

/// Like [`tag`], renaming labels with a [`TagMapping`] first. This is upstream's
/// `usaddress.tag(address, tag_mapping=...)`.
///
/// The mapping is applied after the `Second` prefix. Labels that map to the same name
/// merge when they are next to each other and are a [`RepeatedLabelError`] when they are
/// not. The address type does not depend on the mapping.
///
/// # Errors
///
/// [`RepeatedLabelError`], as for [`tag`]; its `repeated_label` is the mapped label.
///
/// ```
/// use usaddress_parser::{tag_with_mapping, TagMapping};
///
/// let mapping: TagMapping = [
///     ("AddressNumber", "address1"),
///     ("StreetName", "address1"),
///     ("StreetNamePostType", "address1"),
///     ("PlaceName", "city"),
///     ("StateName", "state"),
/// ]
/// .into();
/// let tagged = tag_with_mapping("123 Main St, Springfield, IL", &mapping)?;
/// assert_eq!(tagged.get("address1"), Some("123 Main St"));
/// assert_eq!(tagged.get("city"), Some("Springfield"));
/// # Ok::<(), usaddress_parser::RepeatedLabelError>(())
/// ```
pub fn tag_with_mapping(address: &str, mapping: &TagMapping) -> Result<Tagged, RepeatedLabelError> {
    tag::tag(address, parse(address), Some(mapping))
}

/// The attributes CRFsuite sees for each token, as `(name, weight)` pairs.
///
/// Not part of the public API: the parity tests compare it with python-crfsuite.
#[doc(hidden)]
#[must_use]
pub fn __features(tokens: &[String]) -> Vec<Vec<(String, f64)>> {
    features::tokens2features(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_model_loads_with_all_labels() {
        let model = MODEL.as_ref().expect("embedded model must load");
        assert!(TAGGER.is_some());
        assert_eq!(model.num_labels(), 29);
        for id in 0..model.num_labels() {
            let name = model.to_label(id).expect("label");
            assert!(name.parse::<Label>().is_ok(), "unknown model label {name}");
        }
    }

    #[test]
    fn tagger_is_shared_across_threads() {
        fn assert_sync<T: Send + Sync>() {}
        assert_sync::<Tagged>();
        assert_sync::<RepeatedLabelError>();
        let handles: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| tag("123 Main St, Springfield, IL 62701")))
            .collect();
        let first = tag("123 Main St, Springfield, IL 62701");
        for h in handles {
            assert_eq!(h.join().expect("thread"), first);
        }
    }

    #[test]
    fn empty_input() {
        assert!(parse("").is_empty());
        let t = tag("").expect("empty tags");
        assert!(t.components.is_empty());
        assert_eq!(t.address_type, AddressType::Ambiguous);
    }
}
