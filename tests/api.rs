//! Behaviour of the public API that the goldens do not spell out.

use usaddress_parser::{
    AddressType, Label, RepeatedLabelError, TagMapping, parse, tag, tag_with_mapping,
};

#[test]
fn tag_orders_components_by_first_appearance() {
    let t = tag("Robie House, 5757 South Woodlawn Avenue, Chicago, IL 60637").expect("tags");
    let labels: Vec<&str> = t.components.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels[0], "BuildingName");
    assert_eq!(t.get("BuildingName"), Some("Robie House"));
    assert_eq!(t.get("ZipCode"), Some("60637"));
    assert_eq!(t.address_type, AddressType::StreetAddress);
}

#[test]
fn repeated_label_error_carries_python_fields() {
    let s = "1 Main St, 2 Oak St, Springfield, 3 Pine St";
    let e: RepeatedLabelError = tag(s).expect_err("repeats AddressNumber");
    assert_eq!(e.original_string, s);
    assert_eq!(e.repeated_label, "AddressNumber");
    assert_eq!(e.parsed_string.len(), parse(s).len());
    let msg = e.to_string();
    assert!(msg.starts_with("\nERROR: Unable to tag this string"));
    assert!(msg.contains("ORIGINAL STRING:  1 Main St, 2 Oak St"));
    assert!(msg.contains("PARSED TOKENS:    [('1', 'AddressNumber'), "));
    assert!(msg.ends_with("https://usaddress.readthedocs.io/"));
    let boxed: Box<dyn std::error::Error> = Box::new(e);
    assert!(
        boxed
            .to_string()
            .contains("UNCERTAIN LABEL:  AddressNumber")
    );
}

#[test]
fn mapping_merges_adjacent_labels_and_ignores_empty_values() {
    let mapping: TagMapping = [
        ("StateName", "region"),
        ("ZipCode", "region"),
        ("PlaceName", ""),
    ]
    .into();
    let t = tag_with_mapping("Springfield, IL 62701", &mapping).expect("tags");
    assert_eq!(t.get("region"), Some("IL 62701"));
    // An empty value is "no mapping", as in Python.
    assert_eq!(t.get("PlaceName"), Some("Springfield"));
}

#[test]
fn mapping_api() {
    let mut m = TagMapping::new();
    assert!(m.is_empty());
    assert_eq!(m.insert("a", "b"), None);
    assert_eq!(m.insert("a", "c"), Some("b".to_owned()));
    assert_eq!((m.len(), m.get("a"), m.get("z")), (1, Some("c"), None));
    assert_eq!(m.iter().collect::<Vec<_>>(), [("a", "c")]);
}

#[test]
fn labels() {
    assert_eq!(Label::ALL.len(), 36);
    assert_eq!("USPSBoxID".parse::<Label>(), Ok(Label::UspsBoxId));
    assert!("uspsboxid".parse::<Label>().is_err());
    assert_eq!(AddressType::PoBox.to_string(), "PO Box");
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trip() {
    let t = tag("123 Main St, Springfield, IL 62701").expect("tags");
    let json = serde_json::to_string(&t).expect("serialize");
    assert!(json.contains("\"Street Address\""));
    let back: usaddress_parser::Tagged = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, t);
    assert_eq!(
        serde_json::to_string(&Label::UspsBoxId).expect("label"),
        "\"USPSBoxID\""
    );
    let back: Label = serde_json::from_str("\"USPSBoxID\"").expect("label");
    assert_eq!(back, Label::UspsBoxId);
}
