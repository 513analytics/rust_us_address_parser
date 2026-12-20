//! Labels and address types.

use std::fmt;
use std::str::FromStr;

macro_rules! labels {
    ($( $(#[$m:meta])* $variant:ident => $text:literal ),+ $(,)?) => {
        /// A label of the usaddress model, or one of the `Second...` labels that
        /// [`tag`](crate::tag) gives to the second street of an intersection.
        ///
        /// [`as_str`](Label::as_str) is the exact string Python's usaddress uses.
        ///
        /// ```
        /// use usaddress_parser::Label;
        ///
        /// assert_eq!(Label::UspsBoxId.as_str(), "USPSBoxID");
        /// assert_eq!("StreetName".parse::<Label>(), Ok(Label::StreetName));
        /// assert_eq!(Label::ZipCode.to_string(), "ZipCode");
        /// ```
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[non_exhaustive]
        pub enum Label {
            $( $(#[$m])* $variant, )+
        }

        impl Label {
            /// Every label, in declaration order.
            pub const ALL: &'static [Label] = &[ $( Label::$variant, )+ ];

            /// The label as the Python package spells it.
            #[must_use]
            pub const fn as_str(&self) -> &'static str {
                match self {
                    $( Label::$variant => $text, )+
                }
            }
        }

        impl FromStr for Label {
            type Err = ParseLabelError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $( $text => Ok(Label::$variant), )+
                    _ => Err(ParseLabelError { input: s.to_owned() }),
                }
            }
        }
    };
}

labels! {
    /// A modifier before an address number, such as `Mile` or `#`.
    AddressNumberPrefix => "AddressNumberPrefix",
    /// The address number.
    AddressNumber => "AddressNumber",
    /// A modifier after an address number, such as `B` or `1/2`.
    AddressNumberSuffix => "AddressNumberSuffix",
    /// A modifier before a street name that is not a direction, such as `Old`.
    StreetNamePreModifier => "StreetNamePreModifier",
    /// A direction before a street name, such as `North` or `S`.
    StreetNamePreDirectional => "StreetNamePreDirectional",
    /// A street type that comes before a street name, such as `Route` or `Ave`.
    StreetNamePreType => "StreetNamePreType",
    /// The street name, excluding type and direction.
    StreetName => "StreetName",
    /// A street type that comes after a street name, such as `Avenue` or `Rd`.
    StreetNamePostType => "StreetNamePostType",
    /// A direction after a street name, such as `North` or `S`.
    StreetNamePostDirectional => "StreetNamePostDirectional",
    /// A modifier after a street name, such as `Ext`.
    StreetNamePostModifier => "StreetNamePostModifier",
    /// A level of detail in an address that is not an occupancy within a building, such as `Building` or `Tower`.
    SubaddressType => "SubaddressType",
    /// The name or identifier of a subaddress component.
    SubaddressIdentifier => "SubaddressIdentifier",
    /// The name of a building, such as `Atlanta Financial Center`.
    BuildingName => "BuildingName",
    /// A type of occupancy within a building, such as `Suite`, `Apt` or `Floor`.
    OccupancyType => "OccupancyType",
    /// The identifier of an occupancy, often a number or letter.
    OccupancyIdentifier => "OccupancyIdentifier",
    /// Words indicating that an address is a corner, such as `Junction` or `corner of`.
    CornerOf => "CornerOf",
    /// The name of a landmark, such as `Wrigley Field` or `Union Station`.
    LandmarkName => "LandmarkName",
    /// The city.
    PlaceName => "PlaceName",
    /// The state.
    StateName => "StateName",
    /// The ZIP code.
    ZipCode => "ZipCode",
    /// The four digits of a ZIP+4 code. In the model but not in the upstream documentation.
    ZipPlus4 => "ZipPlus4",
    /// The country. In the model but not in the upstream documentation.
    CountryName => "CountryName",
    /// A USPS box, such as `P.O. Box`.
    UspsBoxType => "USPSBoxType",
    /// The identifier of a USPS box, usually a number.
    UspsBoxId => "USPSBoxID",
    /// A name for a group of USPS boxes, such as `RR`.
    UspsBoxGroupType => "USPSBoxGroupType",
    /// The identifier of a USPS box group, usually a number.
    UspsBoxGroupId => "USPSBoxGroupID",
    /// A conjunction connecting parts of an intersection, such as `and` or `&`.
    IntersectionSeparator => "IntersectionSeparator",
    /// A non-address recipient, such as the name of a person or an organization.
    Recipient => "Recipient",
    /// A non-address component that does not refer to a recipient.
    NotAddress => "NotAddress",
    /// `StreetNamePreModifier` of the second street of an intersection.
    SecondStreetNamePreModifier => "SecondStreetNamePreModifier",
    /// `StreetNamePreDirectional` of the second street of an intersection.
    SecondStreetNamePreDirectional => "SecondStreetNamePreDirectional",
    /// `StreetNamePreType` of the second street of an intersection.
    SecondStreetNamePreType => "SecondStreetNamePreType",
    /// `StreetName` of the second street of an intersection.
    SecondStreetName => "SecondStreetName",
    /// `StreetNamePostType` of the second street of an intersection.
    SecondStreetNamePostType => "SecondStreetNamePostType",
    /// `StreetNamePostDirectional` of the second street of an intersection.
    SecondStreetNamePostDirectional => "SecondStreetNamePostDirectional",
    /// `StreetNamePostModifier` of the second street of an intersection.
    SecondStreetNamePostModifier => "SecondStreetNamePostModifier",
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AsRef<str> for Label {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// The error of [`Label::from_str`]: the text is not a known label.
///
/// ```
/// use usaddress_parser::Label;
///
/// let err = "Street".parse::<Label>().unwrap_err();
/// assert_eq!(err.to_string(), "unknown label: \"Street\"");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseLabelError {
    input: String,
}

impl fmt::Display for ParseLabelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown label: {:?}", self.input)
    }
}

impl std::error::Error for ParseLabelError {}

#[cfg(feature = "serde")]
impl serde::Serialize for Label {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Label {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// The kind of address that [`tag`](crate::tag) decided on.
///
/// ```
/// use usaddress_parser::{tag, AddressType};
///
/// let tagged = tag("P.O. Box 123, Springfield, IL 62701")?;
/// assert_eq!(tagged.address_type, AddressType::PoBox);
/// assert_eq!(tagged.address_type.as_str(), "PO Box");
/// # Ok::<(), usaddress_parser::RepeatedLabelError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddressType {
    /// The address has a number and is not an intersection.
    StreetAddress,
    /// Two streets joined by an intersection separator, without a number.
    Intersection,
    /// A USPS box.
    PoBox,
    /// None of the above.
    Ambiguous,
}

impl AddressType {
    /// The type as the Python package spells it: `Street Address`, `Intersection`,
    /// `PO Box` or `Ambiguous`.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            AddressType::StreetAddress => "Street Address",
            AddressType::Intersection => "Intersection",
            AddressType::PoBox => "PO Box",
            AddressType::Ambiguous => "Ambiguous",
        }
    }
}

impl fmt::Display for AddressType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for AddressType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for AddressType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.as_str() {
            "Street Address" => Ok(AddressType::StreetAddress),
            "Intersection" => Ok(AddressType::Intersection),
            "PO Box" => Ok(AddressType::PoBox),
            "Ambiguous" => Ok(AddressType::Ambiguous),
            other => Err(serde::de::Error::custom(format!(
                "unknown address type: {other:?}"
            ))),
        }
    }
}
