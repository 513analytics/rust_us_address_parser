//! Custom models: loading, and what a damaged model file does.

use usaddress_parser::{ModelError, Parser, TagMapping, parse, tag, tag_with_mapping};

const EMBEDDED: &[u8] = include_bytes!("../models/usaddr.crfsuite");

const SAMPLES: &[&str] = &[
    "123 Main St, Springfield, IL 62701",
    "P.O. Box 5, Reno NV",
    "1 Main St, 2 Oak St, Springfield, 3 Pine St",
    "Corner of 5th & Broadway",
    "",
    "zzz qqq ### &&& 000",
];

fn exercise(parser: &Parser) {
    for s in SAMPLES {
        let _ = parser.parse(s);
        let _ = parser.tag(s);
    }
}

/// A small deterministic generator, so that the tests need no dependency.
fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn the_embedded_bytes_behave_like_the_free_functions() {
    let parser = Parser::from_bytes(EMBEDDED).expect("loads");
    let mapping: TagMapping = [("PlaceName", "city")].into();
    for s in SAMPLES {
        assert_eq!(parser.parse(s), parse(s));
        assert_eq!(parser.tag(s), tag(s));
        assert_eq!(
            parser.tag_with_mapping(s, &mapping),
            tag_with_mapping(s, &mapping)
        );
    }
}

#[test]
fn a_parser_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<Parser>();
}

#[test]
fn a_missing_file_is_an_io_error() {
    let err = Parser::from_path("no/such/model.crfsuite").expect_err("missing");
    assert!(matches!(err, ModelError::Io(_)), "{err}");
}

#[test]
fn empty_and_random_bytes_are_errors() {
    assert!(Parser::from_bytes(Vec::new()).is_err());
    let mut state = 0x9E37_79B9_7F4A_7C15;
    for len in [1, 47, 48, 49, 100, 3000, 100_000] {
        let mut bytes: Vec<u8> = (0..len).map(|_| xorshift(&mut state) as u8).collect();
        assert!(Parser::from_bytes(bytes.clone()).is_err());
        // With a plausible start, so that the checks behind the magic run too.
        if len >= 48 {
            bytes[..4].copy_from_slice(b"lCRF");
            bytes[4..8].copy_from_slice(&u32::try_from(len).expect("small").to_le_bytes());
            bytes[8..16].copy_from_slice(b"FOMC\x64\0\0\0");
            assert!(Parser::from_bytes(bytes).is_err());
        }
    }
}

#[test]
fn truncated_models_are_errors() {
    // Every offset near the start and the end, and many in between.
    let len = EMBEDDED.len();
    for cut in (0..200)
        .chain((200..len).step_by(997))
        .chain(len - 200..len)
    {
        let err = Parser::from_bytes(&EMBEDDED[..cut]).expect_err("truncated");
        assert!(matches!(err, ModelError::Invalid(_)), "{cut}: {err}");
        // The same with a header that claims the shorter size.
        let mut patched = EMBEDDED[..cut].to_vec();
        if cut >= 8 {
            patched[4..8].copy_from_slice(&u32::try_from(cut).expect("small").to_le_bytes());
            assert!(Parser::from_bytes(patched).is_err(), "patched {cut}");
        }
    }
}

#[test]
fn a_flipped_byte_is_an_error_or_a_model_that_still_works() {
    let header = 0..48;
    let mut state = 0x2545_F491_4F6C_DD1D;
    let random = (0..300).map(|_| xorshift(&mut state) as usize % EMBEDDED.len());
    let offsets: Vec<usize> = header.chain(random).collect();
    let mut bytes = EMBEDDED.to_vec();
    for at in offsets {
        for mask in [0x01, 0x80, 0xFF] {
            bytes[at] ^= mask;
            if let Ok(parser) = Parser::from_bytes(bytes.clone()) {
                exercise(&parser);
            }
            bytes[at] ^= mask;
        }
    }
}

#[test]
fn a_label_the_crate_does_not_know_is_rejected() {
    let mut bytes = EMBEDDED.to_vec();
    let at = bytes
        .windows(10)
        .position(|w| w == b"PlaceName\0")
        .expect("label in the model");
    bytes[at] = b'Q';
    let err = Parser::from_bytes(bytes).expect_err("unknown label");
    assert!(
        matches!(&err, ModelError::UnknownLabel(l) if l == "QlaceName"),
        "{err}"
    );
}
