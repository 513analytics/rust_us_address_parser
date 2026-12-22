//! Training (feature `train`), on small sets so that the tests stay quick.

#![cfg(feature = "train")]

use std::path::{Path, PathBuf};

use usaddress_parser::train::{self, Options, TrainError};
use usaddress_parser::{Label, Parser};

const LABELED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/training/labeled.xml");

/// A directory of its own, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("train-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("directory");
        Scratch(path)
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .expect("list")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first rows of the training data: `training/` is not in the published crate.
fn subset() -> Vec<train::Example> {
    let mut examples = train::read_xml(LABELED).expect("training data");
    examples.truncate(60);
    examples
}

fn quick() -> Options {
    Options {
        max_iterations: Some(30),
        ..Options::default()
    }
}

#[test]
fn reads_the_upstream_training_data() {
    let examples = train::read_xml(LABELED).expect("training data");
    assert_eq!(examples.len(), 1513);
    let first = &examples[0];
    assert_eq!(first.tokens()[..2], ["8128", "S."]);
    assert_eq!(first.labels()[0], Label::AddressNumber);
    assert!(first.text().starts_with("8128 S. DR"));
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let scratch = Scratch::new("deterministic");
    let mut examples = subset();
    let copy = examples[0].clone();
    examples.push(copy);
    let (a, b) = (scratch.0.join("a"), scratch.0.join("b"));
    let summary = train::train(&examples, &quick(), &a).expect("train");
    train::train(&examples, &quick(), &b).expect("train");
    let unique = examples
        .iter()
        .collect::<std::collections::HashSet<_>>()
        .len();
    assert!(unique < 61);
    assert_eq!(summary.examples_read, 61);
    assert_eq!(summary.duplicates_dropped, 61 - unique);
    assert_eq!(summary.examples_used, unique);
    assert_eq!(std::fs::read(&a).expect("a"), std::fs::read(&b).expect("b"));
    assert_eq!(scratch.files(), ["a", "b"], "no scratch files left");

    let parser = Parser::from_path(&a).expect("loads");
    let example = &examples[0];
    let parsed = parser.parse(example.text());
    assert_eq!(parsed.len(), example.tokens().len());
}

#[test]
fn a_model_trained_to_convergence_reproduces_a_small_set() {
    let scratch = Scratch::new("converged");
    let examples = train::parse_xml(
        "<C><S><AddressNumber>123</AddressNumber> <StreetName>Main</StreetName> \
         <StreetNamePostType>St</StreetNamePostType></S>\
         <S><PlaceName>Reno,</PlaceName> <StateName>NV</StateName></S></C>",
    )
    .expect("examples");
    let out = scratch.0.join("m");
    train::train(&examples, &Options::default(), &out).expect("train");
    let parser = Parser::from_path(&out).expect("loads");
    for example in &examples {
        let labels: Vec<Label> = parser.parse(example.text()).iter().map(|p| p.1).collect();
        assert_eq!(labels, example.labels());
    }
}

/// The number of features in a model file, from its feature chunk.
fn features(model: &Path) -> u32 {
    let bytes = std::fs::read(model).expect("model");
    let int = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
    int(int(28) as usize + 8)
}

/// `liblbfgs` takes one step fewer than the limit it is given, so a limit passed on
/// unchanged would make one iteration leave every weight at zero.
#[test]
fn one_iteration_is_one_step() {
    let scratch = Scratch::new("one-step");
    let out = scratch.0.join("m");
    let options = Options {
        max_iterations: Some(1),
        ..Options::default()
    };
    train::train(&subset(), &options, &out).expect("train");
    assert!(features(&out) > 0);
}

#[test]
fn the_default_limit_is_1000() {
    assert_eq!(train::DEFAULT_MAX_ITERATIONS, 1000);
    assert_eq!(Options::default().max_iterations, None);
}

#[test]
fn comments_and_entities_are_read_like_parserator() {
    let examples = train::parse_xml(
        "<?xml version=\"1.0\"?><C><!-- a comment --><S>lost <Recipient>A&amp;B</Recipient>, \
         <!-- another --> kept</S></C>",
    )
    .expect("examples");
    assert_eq!(examples.len(), 1);
    assert_eq!(examples[0].tokens(), ["A&B"]);
    assert_eq!(examples[0].text(), "A&B,  kept");
}

#[test]
fn bad_data_names_the_row() {
    let row = "<S><StreetName>Main</StreetName></S>";
    for (bad, needle) in [
        (
            "<S><Street>x</Street></S>",
            "row 2: unknown label \"Street\"",
        ),
        ("<S><StreetName/></S>", "row 2: empty StreetName"),
        ("<S></S>", "row 2: no tokens"),
    ] {
        let err = train::parse_xml(&format!("<C>{row}{bad}</C>")).expect_err("bad");
        assert!(matches!(err, TrainError::Data(_)));
        assert!(err.to_string().contains(needle), "{err}");
    }
    let err = train::parse_xml("<C><S>").expect_err("malformed");
    assert!(err.to_string().contains("malformed XML"), "{err}");
    let err = train::read_xml("no/such.xml").expect_err("missing");
    assert!(matches!(err, TrainError::Io { .. }));
    assert!(err.to_string().contains("no/such.xml"), "{err}");
}

#[test]
fn failures_leave_an_existing_model_alone() {
    let scratch = Scratch::new("keep");
    let out = scratch.0.join("m");
    std::fs::write(&out, b"old").expect("write");
    let examples = subset();

    let err = train::train(&[], &quick(), &out).expect_err("empty");
    assert!(matches!(err, TrainError::Data(_)), "{err}");
    for options in [
        Options {
            c1: -1.0,
            ..quick()
        },
        Options {
            c2: f64::NAN,
            ..quick()
        },
        Options {
            min_freq: f64::INFINITY,
            ..quick()
        },
        Options {
            max_iterations: Some(0),
            ..quick()
        },
    ] {
        let err = train::train(&examples, &options, &out).expect_err("options");
        assert!(matches!(err, TrainError::Options(_)), "{err}");
    }
    assert_eq!(std::fs::read(&out).expect("read"), b"old");
    assert_eq!(scratch.files(), ["m"]);

    for path in [scratch.0.clone(), scratch.0.join("no/dir/m")] {
        let err = train::train(&examples, &quick(), &path).expect_err("unwritable");
        assert!(matches!(err, TrainError::Io { .. }), "{err}");
    }

    train::train(&examples, &quick(), &out).expect("replaces");
    assert!(Parser::from_path(&out).is_ok());
}
