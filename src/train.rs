//! Train a model from parserator XML (feature `train`).
//!
//! The XML is what [parserator](https://github.com/datamade/parserator) reads and
//! writes: a collection element with one element per string, and in it one element per
//! token, named after the token's label.
//!
//! ```xml
//! <AddressCollection>
//!   <AddressString><AddressNumber>123</AddressNumber> <StreetName>Main</StreetName></AddressString>
//! </AddressCollection>
//! ```
//!
//! ```no_run
//! use usaddress_parser::{train, Parser};
//!
//! let examples = train::read_xml("labeled.xml")?;
//! let summary = train::train(&examples, &train::Options::default(), "model.crfsuite")?;
//! println!("trained on {} rows", summary.examples_used);
//! let parser = Parser::from_path("model.crfsuite")?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Training uses the L-BFGS trainer of `crfs`, which does not stop where CRFsuite's
//! does, so it is limited to [`DEFAULT_MAX_ITERATIONS`] steps by default and its models
//! are not the ones python-crfsuite makes from the same data. See `parity/TRAINING.md`
//! in the repository for the measured differences.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::label::Label;
use crate::model_check;

/// One labeled string: its tokens and their labels.
///
/// The tokens are the text of the XML elements, as parserator takes them; they are not
/// run through [`tokenize`](crate::tokenize) again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Example {
    text: String,
    tokens: Vec<String>,
    labels: Vec<Label>,
}

impl Example {
    /// The string as written in the XML, with the text between the tokens.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The tokens.
    #[must_use]
    pub fn tokens(&self) -> &[String] {
        &self.tokens
    }

    /// The label of each token.
    #[must_use]
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }
}

/// The most steps [`train`] takes when [`Options::max_iterations`] is `None`.
///
/// parserator sets no limit, because CRFsuite stops by itself when the objective stops
/// improving. The trainer of `crfs` lacks that test and would run for several times as
/// long for very little change, so this limit stands in for it.
pub const DEFAULT_MAX_ITERATIONS: usize = 1000;

/// Training parameters. The default regularization and `min_freq` are parserator's.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// L1 regularization (`c1`). Default 0.1.
    pub c1: f64,
    /// L2 regularization (`c2`). Default 0.01.
    pub c2: f64,
    /// Drop features seen less often than this (`feature.minfreq`). Default 0.
    pub min_freq: f64,
    /// Take at most this many optimizer steps. Default `None`, which means
    /// [`DEFAULT_MAX_ITERATIONS`].
    pub max_iterations: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            c1: 0.1,
            c2: 0.01,
            min_freq: 0.0,
            max_iterations: None,
        }
    }
}

/// What [`train`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Examples given.
    pub examples_read: usize,
    /// Exact duplicates left out.
    pub duplicates_dropped: usize,
    /// Examples the model was trained on.
    pub examples_used: usize,
}

/// Why reading training data or training failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum TrainError {
    /// A file could not be read or written.
    Io {
        /// The file.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// The training data is not usable; the text says which file or row is at fault.
    Data(String),
    /// A value in [`Options`] is not allowed.
    Options(String),
    /// The trainer failed or gave a model that cannot be loaded.
    Trainer(String),
}

impl fmt::Display for TrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrainError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            TrainError::Data(why) => write!(f, "bad training data: {why}"),
            TrainError::Options(why) => write!(f, "bad training options: {why}"),
            TrainError::Trainer(why) => write!(f, "training failed: {why}"),
        }
    }
}

impl std::error::Error for TrainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TrainError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Read the examples of a parserator XML file (UTF-8).
///
/// # Errors
///
/// [`TrainError::Io`] if the file cannot be read, [`TrainError::Data`] as for
/// [`parse_xml`], naming the file.
pub fn read_xml(path: impl AsRef<Path>) -> Result<Vec<Example>, TrainError> {
    let path = path.as_ref();
    let raw = fs::read(path).map_err(|source| TrainError::Io {
        path: path.to_owned(),
        source,
    })?;
    let at = |why: &dyn fmt::Display| TrainError::Data(format!("{}: {why}", path.display()));
    let xml = String::from_utf8(raw).map_err(|_| at(&"not UTF-8"))?;
    parse_examples(&xml).map_err(|why| at(&why))
}

/// Read the examples of parserator XML.
///
/// Every element directly under the root is one string, and every element in it is one
/// token: the element's name is the label and its text the token. Comments are skipped.
///
/// # Errors
///
/// [`TrainError::Data`] if the XML is malformed (a DTD counts as malformed), or a row
/// has no token, an empty token or a label that is not a [`Label`]. The message names
/// the row, counted from 1.
///
/// ```
/// use usaddress_parser::{train, Label};
///
/// let examples = train::parse_xml(
///     "<C><S><AddressNumber>123</AddressNumber> <StreetName>Main</StreetName></S></C>",
/// )?;
/// assert_eq!(examples[0].tokens(), ["123", "Main"]);
/// assert_eq!(examples[0].labels(), [Label::AddressNumber, Label::StreetName]);
/// # Ok::<(), train::TrainError>(())
/// ```
pub fn parse_xml(xml: &str) -> Result<Vec<Example>, TrainError> {
    parse_examples(xml).map_err(TrainError::Data)
}

fn parse_examples(xml: &str) -> Result<Vec<Example>, String> {
    let document = roxmltree::Document::parse(xml).map_err(|e| format!("malformed XML: {e}"))?;
    let rows = document
        .root_element()
        .children()
        .filter(roxmltree::Node::is_element);
    let mut examples = Vec::new();
    for (index, row) in rows.enumerate() {
        let row_number = index + 1;
        let mut tokens = Vec::new();
        let mut labels = Vec::new();
        for element in row.children().filter(roxmltree::Node::is_element) {
            let name = element.tag_name().name();
            let label = name
                .parse::<Label>()
                .map_err(|_| format!("row {row_number}: unknown label {name:?}"))?;
            let token = element
                .text()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| format!("row {row_number}: empty {name} element"))?;
            tokens.push(token.to_owned());
            labels.push(label);
        }
        if tokens.is_empty() {
            return Err(format!("row {row_number}: no tokens"));
        }
        // parserator drops the text before the first element of a row and keeps the rest.
        let text = row
            .children()
            .skip_while(roxmltree::Node::is_text)
            .flat_map(|child| child.descendants())
            .filter(roxmltree::Node::is_text)
            .filter_map(|node| node.text())
            .collect();
        examples.push(Example {
            text,
            tokens,
            labels,
        });
    }
    Ok(examples)
}

/// The examples without exact duplicates, in first-seen order.
fn unique(examples: &[Example]) -> Vec<&Example> {
    let mut seen = HashSet::new();
    examples.iter().filter(|e| seen.insert(*e)).collect()
}

fn check_options(options: &Options) -> Result<(), TrainError> {
    let numbers = [
        ("c1", options.c1),
        ("c2", options.c2),
        ("min_freq", options.min_freq),
    ];
    for (name, value) in numbers {
        if !value.is_finite() || value < 0.0 {
            return Err(TrainError::Options(format!(
                "{name} must be a finite number, 0 or more, not {value}"
            )));
        }
    }
    if options.max_iterations == Some(0) {
        return Err(TrainError::Options(
            "max_iterations must be at least 1".to_owned(),
        ));
    }
    Ok(())
}

/// A file next to the output that is removed unless it was renamed over the output.
struct Scratch(PathBuf);

impl Scratch {
    fn create(out: &Path) -> Result<Scratch, TrainError> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let fail = |source| TrainError::Io {
            path: out.to_owned(),
            source,
        };
        if out.is_dir() {
            return Err(fail(io::Error::other("is a directory")));
        }
        let Some(file_name) = out.file_name() else {
            return Err(fail(io::Error::other("not a file name")));
        };
        let mut name = file_name.to_owned();
        name.push(format!(
            ".tmp-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let path = out.with_file_name(name);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(fail)?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Gone already after a successful rename.
        let _ = fs::remove_file(&self.0);
    }
}

/// Train a model on the examples and write it to `out` in CRFsuite's file format.
///
/// Exact duplicates are dropped and the first-seen order is kept, so the same input
/// gives the same file. The features are those that [`parse`](crate::parse) uses. The
/// model is written next to `out` and renamed over it only when it is complete and
/// loads, so a failure leaves an existing file as it was.
///
/// Training on a large set takes a while; there is no progress output.
///
/// # Errors
///
/// [`TrainError::Options`] for a negative or non-finite value, [`TrainError::Data`] for
/// an empty set, [`TrainError::Io`] if `out` cannot be written, and
/// [`TrainError::Trainer`] if training fails.
pub fn train(
    examples: &[Example],
    options: &Options,
    out: impl AsRef<Path>,
) -> Result<Summary, TrainError> {
    let out = out.as_ref();
    check_options(options)?;
    let used = unique(examples);
    if used.is_empty() {
        return Err(TrainError::Data("there are no examples".to_owned()));
    }
    let scratch = Scratch::create(out)?;

    let trainer_error = |e: io::Error| TrainError::Trainer(e.to_string());
    let mut trainer = crfs::Trainer::lbfgs();
    trainer
        .params_mut()
        .set_c1(options.c1)
        .map_err(trainer_error)?;
    trainer
        .params_mut()
        .set_c2(options.c2)
        .map_err(trainer_error)?;
    // `liblbfgs`, under `crfs`, counts a first pass that does not move, so it takes one
    // step fewer than the limit it is given.
    let steps = options.max_iterations.unwrap_or(DEFAULT_MAX_ITERATIONS);
    trainer
        .params_mut()
        .set_max_iterations(steps.saturating_add(1))
        .map_err(trainer_error)?;
    trainer
        .set_feature_minfreq(options.min_freq)
        .map_err(trainer_error)?;
    for example in &used {
        let labels: Vec<&str> = example.labels.iter().map(Label::as_str).collect();
        trainer
            .append(&crate::attributes(&example.tokens), &labels)
            .map_err(trainer_error)?;
    }
    trainer.train(&scratch.0).map_err(trainer_error)?;

    // `crfs` does not report every write error, so read the file back.
    let written = fs::read(&scratch.0).map_err(|source| TrainError::Io {
        path: out.to_owned(),
        source,
    })?;
    model_check::check(&written)
        .map_err(|e| TrainError::Trainer(format!("the model written is not usable: {e}")))?;
    fs::rename(&scratch.0, out).map_err(|source| TrainError::Io {
        path: out.to_owned(),
        source,
    })?;

    Ok(Summary {
        examples_read: examples.len(),
        duplicates_dropped: examples.len() - used.len(),
        examples_used: used.len(),
    })
}
