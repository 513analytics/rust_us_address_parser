//! Custom models: [`Parser`] and [`ModelError`].

use std::fmt;
use std::io;
use std::path::Path;

use crfs::Model;

use crate::label::Label;
use crate::tag::{RepeatedLabelError, TagMapping, Tagged};
use crate::{model_check, tag};

/// A parser with its own model, for example one made with the `train` feature.
///
/// The free functions [`parse`](crate::parse) and [`tag`](crate::tag) always use the
/// embedded model; a `Parser` uses the model it was loaded with and otherwise behaves
/// the same. It is `Send` and `Sync`, so one value can serve many threads.
///
/// ```no_run
/// use usaddress_parser::Parser;
///
/// let parser = Parser::from_path("model.crfsuite")?;
/// let parsed = parser.parse("123 Main St");
/// let tagged = parser.tag("123 Main St")?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Parser {
    /// A CRFsuite model that passed [`model_check::check`].
    bytes: Vec<u8>,
}

impl Parser {
    /// Load a model from the bytes of a CRFsuite model file.
    ///
    /// The whole structure of the file is checked here, so that a corrupt or truncated
    /// file is an error and tagging cannot panic later. The format has no checksum: a
    /// damaged weight or attribute name can still give a model that loads and labels
    /// differently.
    ///
    /// # Errors
    ///
    /// [`ModelError::Invalid`] if the bytes are not a usable CRFsuite model, and
    /// [`ModelError::UnknownLabel`] if the model has a label that [`Label`] does not.
    pub fn from_bytes(model: impl Into<Vec<u8>>) -> Result<Parser, ModelError> {
        let bytes = model.into();
        model_check::check(&bytes)?;
        Ok(Parser { bytes })
    }

    /// Load a model file. See [`Parser::from_bytes`].
    ///
    /// # Errors
    ///
    /// [`ModelError::Io`] if the file cannot be read, and the errors of
    /// [`Parser::from_bytes`].
    pub fn from_path(path: impl AsRef<Path>) -> Result<Parser, ModelError> {
        Parser::from_bytes(std::fs::read(path).map_err(ModelError::Io)?)
    }

    /// Label each token of an address with this model. See [`parse`](crate::parse).
    #[must_use]
    pub fn parse(&self, s: &str) -> Vec<(String, Label)> {
        // `crfs::Tagger` borrows its model, which borrows the bytes, so both are built
        // here: about a tenth to a fifth of the time it takes to tag a short address.
        let model = Model::new(&self.bytes).ok();
        let tagger = model.as_ref().and_then(|m| m.tagger().ok());
        crate::parse_with(tagger.as_ref(), s)
    }

    /// Group the labelled tokens of an address into components with this model. See
    /// [`tag`](crate::tag()).
    ///
    /// # Errors
    ///
    /// [`RepeatedLabelError`], as for [`tag`](crate::tag()).
    pub fn tag(&self, s: &str) -> Result<Tagged, RepeatedLabelError> {
        tag::tag(s, self.parse(s), None)
    }

    /// Like [`Parser::tag`], renaming labels first. See
    /// [`tag_with_mapping`](crate::tag_with_mapping).
    ///
    /// # Errors
    ///
    /// [`RepeatedLabelError`], as for [`tag`](crate::tag()).
    pub fn tag_with_mapping(
        &self,
        s: &str,
        mapping: &TagMapping,
    ) -> Result<Tagged, RepeatedLabelError> {
        tag::tag(s, self.parse(s), Some(mapping))
    }
}

impl fmt::Debug for Parser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Parser")
            .field("model_bytes", &self.bytes.len())
            .finish()
    }
}

/// Why a model could not be loaded.
#[derive(Debug)]
#[non_exhaustive]
pub enum ModelError {
    /// The file could not be read.
    Io(io::Error),
    /// The bytes are not a usable CRFsuite model; the text says what is wrong.
    Invalid(String),
    /// The model has this label, which is not a [`Label`].
    UnknownLabel(String),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::Io(e) => write!(f, "cannot read model: {e}"),
            ModelError::Invalid(why) => write!(f, "invalid model: {why}"),
            ModelError::UnknownLabel(label) => {
                write!(f, "model has an unknown label: {label:?}")
            }
        }
    }
}

impl std::error::Error for ModelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ModelError::Io(e) => Some(e),
            _ => None,
        }
    }
}
