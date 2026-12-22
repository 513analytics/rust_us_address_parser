//! `tag`, the tag mapping, the address type and the error.

use std::fmt;

use crate::label::{AddressType, Label};
use crate::pyrepr::repr_pairs;

/// A mapping from label to label, applied by [`tag_with_mapping`](crate::tag_with_mapping).
///
/// It keeps insertion order and behaves like the `tag_mapping` dict of the Python
/// package. Keys are labels as Python spells them (`"StreetName"`, `"SecondStreetName"`,
/// ...). Like Python, an empty value means "no mapping".
///
/// ```
/// use usaddress_parser::TagMapping;
///
/// let mut mapping = TagMapping::new();
/// mapping.insert("PlaceName", "city");
/// mapping.insert("StateName", "state");
/// assert_eq!(mapping.get("PlaceName"), Some("city"));
///
/// let same: TagMapping = [("PlaceName", "city"), ("StateName", "state")].into();
/// assert_eq!(mapping, same);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TagMapping {
    entries: Vec<(String, String)>,
}

impl TagMapping {
    /// An empty mapping.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Map `from` to `to`. Returns the previous value of `from`, if any.
    pub fn insert(&mut self, from: impl Into<String>, to: impl Into<String>) -> Option<String> {
        let from = from.into();
        let to = to.into();
        if let Some(entry) = self.entries.iter_mut().find(|(k, _)| *k == from) {
            Some(std::mem::replace(&mut entry.1, to))
        } else {
            self.entries.push((from, to));
            None
        }
    }

    /// The value `from` maps to.
    #[must_use]
    pub fn get(&self, from: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == from)
            .map(|(_, v)| v.as_str())
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the mapping has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for TagMapping {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut mapping = TagMapping::new();
        for (k, v) in iter {
            mapping.insert(k, v);
        }
        mapping
    }
}

impl<K: Into<String>, V: Into<String>, const N: usize> From<[(K, V); N]> for TagMapping {
    fn from(pairs: [(K, V); N]) -> Self {
        pairs.into_iter().collect()
    }
}

/// The result of [`tag`](crate::tag): components in order of first appearance, and the
/// address type.
///
/// ```
/// use usaddress_parser::{tag, AddressType};
///
/// let tagged = tag("123 Main St, Springfield, IL 62701")?;
/// assert_eq!(tagged.get("PlaceName"), Some("Springfield"));
/// assert_eq!(tagged.address_type, AddressType::StreetAddress);
/// # Ok::<(), usaddress_parser::RepeatedLabelError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Tagged {
    /// `(label, value)` pairs in the order the Python dict has them. The label is as
    /// Python spells it, after `Second` prefixing and tag mapping.
    pub components: Vec<(String, String)>,
    /// The kind of address.
    pub address_type: AddressType,
}

impl Tagged {
    /// The value of a label (the first match, though labels are unique).
    #[must_use]
    pub fn get(&self, label: &str) -> Option<&str> {
        self.components
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, v)| v.as_str())
    }
}

/// The error of [`tag`](crate::tag): the same label occurs in two separate parts of
/// the address, so the parts cannot be put in one field. This is upstream's
/// `RepeatedLabelError`.
///
/// ```
/// use usaddress_parser::tag;
///
/// let err = tag("1 Main St, 2 Oak St, Springfield, 3 Pine St").unwrap_err();
/// assert!(!err.repeated_label.is_empty());
/// assert!(err.to_string().contains("UNCERTAIN LABEL:"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RepeatedLabelError {
    /// The string that was tagged.
    pub original_string: String,
    /// The output of [`parse`](crate::parse) as `(token, label)` pairs.
    pub parsed_string: Vec<(String, String)>,
    /// The repeated label, after `Second` prefixing and tag mapping.
    pub repeated_label: String,
}

impl fmt::Display for RepeatedLabelError {
    /// The message of the Python exception.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "\nERROR: Unable to tag this string because more than one area of the string has the same label\n\
             \n\
             ORIGINAL STRING:  {}\n\
             PARSED TOKENS:    {}\n\
             UNCERTAIN LABEL:  {}\n\
             \n\
             When this error is raised, it's likely that either (1) the string is not a valid person/corporation name or (2) some tokens were labeled incorrectly\n\
             \n\
             To report an error in labeling a valid name, open an issue at https://github.com/datamade/usaddress/issues/new - it'll help us continue to improve probablepeople!\n\
             \n\
             For more information, see the documentation at https://usaddress.readthedocs.io/",
            self.original_string,
            repr_pairs(&self.parsed_string),
            self.repeated_label,
        )
    }
}

impl std::error::Error for RepeatedLabelError {}

/// Upstream's `tag`, on the labelled tokens of `address`.
pub(crate) fn tag(
    address: &str,
    parsed: Vec<(String, Label)>,
    mapping: Option<&TagMapping>,
) -> Result<Tagged, RepeatedLabelError> {
    let mut components: Vec<(String, Vec<&str>)> = Vec::new();
    let mut last_label: Option<String> = None;
    let mut is_intersection = false;
    let mut has_address_number = false;
    let mut has_box_id = false;

    for (token, original) in &parsed {
        let mut label = original.as_str().to_owned();
        if *original == Label::IntersectionSeparator {
            is_intersection = true;
        }
        if label.contains("StreetName") && is_intersection {
            label = format!("Second{label}");
        }
        has_address_number |= *original == Label::AddressNumber;
        has_box_id |= *original == Label::UspsBoxId;

        // Upstream: `if tag_mapping and tag_mapping.get(label)`; an empty value is falsy.
        if let Some(mapped) = mapping
            .and_then(|m| m.get(&label))
            .filter(|m| !m.is_empty())
        {
            label = mapped.to_owned();
        }

        if last_label.as_deref() == Some(label.as_str()) {
            if let Some((_, tokens)) = components.last_mut() {
                tokens.push(token);
            }
        } else if components.iter().all(|(l, _)| *l != label) {
            components.push((label.clone(), vec![token.as_str()]));
        } else {
            return Err(RepeatedLabelError {
                original_string: address.to_owned(),
                parsed_string: parsed
                    .iter()
                    .map(|(t, l)| (t.clone(), l.as_str().to_owned()))
                    .collect(),
                repeated_label: label,
            });
        }
        last_label = Some(label);
    }

    let components = components
        .into_iter()
        .map(|(label, tokens)| {
            let joined = tokens.join(" ");
            (label, joined.trim_matches([' ', ',', ';']).to_owned())
        })
        .collect();

    let address_type = if has_address_number && !is_intersection {
        AddressType::StreetAddress
    } else if is_intersection && !has_address_number {
        AddressType::Intersection
    } else if has_box_id {
        AddressType::PoBox
    } else {
        AddressType::Ambiguous
    };

    Ok(Tagged {
        components,
        address_type,
    })
}
