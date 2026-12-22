//! Structural check of a CRFsuite model file before `crfs` reads it.
//!
//! `crfs` 0.4.1 trusts the offsets and ids in a model file: bad ones make it panic
//! (slice out of range, `unwrap` on a missing label) or, for a hash table without an
//! empty bucket, loop for ever. This module checks everything that `crfs` follows while
//! loading and tagging, so that neither can happen with a model that passed.

use std::collections::HashSet;

use crfs::Model;

use crate::label::Label;
use crate::parser::ModelError;

/// Far above the number of labels in [`Label`]; it bounds the `labels * labels` tables
/// that `crfs` allocates.
const MAX_LABELS: usize = 1024;
const HEADER: usize = 48;
const CQDB_HEADER: usize = 24 + 256 * 8;
const CQDB_BYTE_ORDER: usize = 0x6244_5371;

fn invalid(why: &str) -> ModelError {
    ModelError::Invalid(why.to_owned())
}

/// `len` bytes at `at`.
fn bytes(buf: &[u8], at: usize, len: usize) -> Result<&[u8], ModelError> {
    at.checked_add(len)
        .and_then(|end| buf.get(at..end))
        .ok_or_else(|| invalid("an offset or size points past the end of the data"))
}

/// The little-endian `u32` at `at`.
fn int(buf: &[u8], at: usize) -> Result<usize, ModelError> {
    let raw = bytes(buf, at, 4)?;
    let value = raw.iter().rev().fold(0u32, |v, &b| (v << 8) | u32::from(b));
    usize::try_from(value).map_err(|_| invalid("a number does not fit in memory"))
}

/// `base + index * size`, checked.
fn slot(base: usize, index: usize, size: usize) -> Result<usize, ModelError> {
    index
        .checked_mul(size)
        .and_then(|v| v.checked_add(base))
        .ok_or_else(|| invalid("an offset overflows"))
}

fn magic(buf: &[u8], at: usize, expected: &[u8]) -> Result<(), ModelError> {
    if bytes(buf, at, expected.len())? == expected {
        Ok(())
    } else {
        Err(invalid("a chunk does not start with its magic bytes"))
    }
}

/// A string dictionary (CQDB) holding the ids `0..count`.
fn check_cqdb(buf: &[u8], start: usize, count: usize) -> Result<(), ModelError> {
    let rest = buf
        .get(start..)
        .ok_or_else(|| invalid("a dictionary starts past the end of the data"))?;
    magic(rest, 0, b"CQDB")?;
    let size = int(rest, 4)?;
    let db = bytes(rest, 0, size)?;
    if size < CQDB_HEADER || int(db, 12)? != CQDB_BYTE_ORDER {
        return Err(invalid("bad dictionary header"));
    }
    // A record is `id, key size, key with its NUL`.
    let record = |at: usize| -> Result<usize, ModelError> {
        let key_size = int(db, slot(at, 1, 4)?)?;
        if key_size == 0 {
            return Err(invalid("a dictionary key has no terminator"));
        }
        bytes(db, slot(at, 2, 4)?, key_size)?;
        int(db, at)
    };
    let mut buckets = 0usize;
    for table in 0..256 {
        let at = slot(24, table, 8)?;
        let (offset, num) = (int(db, at)?, int(db, at + 4)?);
        if offset == 0 {
            if num != 0 {
                return Err(invalid("a hash table has entries but no offset"));
            }
            continue;
        }
        // Tables cannot hold more buckets than fit in the data, even if they overlap.
        buckets = buckets.saturating_add(num);
        if buckets > db.len() / 8 {
            return Err(invalid("the hash tables are larger than the dictionary"));
        }
        let mut has_empty = false;
        for bucket in 0..num {
            let target = int(db, slot(offset, bucket, 8)? + 4)?;
            if target == 0 {
                has_empty = true;
            } else if record(target)? >= count {
                return Err(invalid("a dictionary id is out of range"));
            }
        }
        if num > 0 && !has_empty {
            return Err(invalid("a hash table has no empty bucket"));
        }
    }
    let (bwd_size, bwd_offset) = (int(db, 16)?, int(db, 20)?);
    if count > 0 && (bwd_offset == 0 || bwd_size < count) {
        return Err(invalid("a dictionary does not name every id"));
    }
    for id in 0..count {
        let target = int(db, slot(bwd_offset, id, 4)?)?;
        if target == 0 {
            return Err(invalid("a dictionary does not name every id"));
        }
        record(target)?;
    }
    Ok(())
}

struct Features<'a> {
    buf: &'a [u8],
    start: usize,
    count: usize,
}

impl Features<'_> {
    /// `(type, source)` of feature `id`.
    fn key(&self, id: usize) -> Result<(usize, usize), ModelError> {
        if id >= self.count {
            return Err(invalid("a feature id is out of range"));
        }
        let at = slot(self.start, id, 20)?;
        Ok((int(self.buf, at)?, int(self.buf, at + 4)?))
    }

    /// The feature lists of `count` labels or attributes; `kind` is the feature type
    /// each list must hold. `budget` is how many references are still allowed.
    fn check_refs(
        &self,
        chunk: usize,
        count: usize,
        kind: usize,
        budget: &mut usize,
    ) -> Result<(), ModelError> {
        for owner in 0..count {
            let list = int(self.buf, slot(chunk, owner, 4)? + 12)?;
            let len = int(self.buf, list)?;
            // Each feature is listed once, which also bounds the work done here.
            *budget = budget
                .checked_sub(len)
                .ok_or_else(|| invalid("more feature references than features"))?;
            for i in 0..len {
                let id = int(self.buf, slot(list, i, 4)? + 4)?;
                if self.key(id)? != (kind, owner) {
                    return Err(invalid("a feature is listed under the wrong owner"));
                }
            }
        }
        Ok(())
    }
}

/// Check that `buf` is a CRFsuite model that `crfs` can load and tag with, and that
/// all its labels are known.
pub(crate) fn check(buf: &[u8]) -> Result<(), ModelError> {
    if buf.len() <= HEADER {
        return Err(invalid("too short to be a model"));
    }
    magic(buf, 0, b"lCRF")?;
    magic(buf, 8, b"FOMC")?;
    if int(buf, 4)? != buf.len() {
        return Err(invalid(
            "the size in the header is not the size of the data (truncated?)",
        ));
    }
    if int(buf, 12)? != 100 {
        return Err(invalid("unsupported model version"));
    }
    let (labels, attrs) = (int(buf, 20)?, int(buf, 24)?);
    if labels == 0 || labels > MAX_LABELS {
        return Err(invalid("the number of labels is out of range"));
    }
    // Every attribute takes at least four bytes of offsets.
    if attrs > buf.len() / 4 {
        return Err(invalid("the number of attributes is out of range"));
    }

    let off_features = int(buf, 28)?;
    magic(buf, off_features, b"FEAT")?;
    // The count of the chunk, not of the header: CRFsuite leaves the latter zero.
    let count = int(buf, slot(off_features, 2, 4)?)?;
    let start = slot(off_features, 3, 4)?;
    bytes(buf, start, slot(0, count, 20)?)?;
    let features = Features { buf, start, count };
    for id in 0..count {
        let at = slot(start, id, 20)?;
        let (kind, source) = features.key(id)?;
        let target = int(buf, at + 8)?;
        let weight = bytes(buf, at + 12, 8)?
            .try_into()
            .map(f64::from_le_bytes)
            .map_err(|_| invalid("bad weight"))?;
        let sources = match kind {
            0 => attrs,
            1 => labels,
            _ => return Err(invalid("unknown feature type")),
        };
        if source >= sources || target >= labels {
            return Err(invalid("a feature refers to a missing label or attribute"));
        }
        if !weight.is_finite() {
            return Err(invalid("a weight is not a finite number"));
        }
    }

    check_cqdb(buf, int(buf, 32)?, labels)?;
    check_cqdb(buf, int(buf, 36)?, attrs)?;

    let mut budget = count;
    let off_label_refs = int(buf, 40)?;
    magic(buf, off_label_refs, b"LFRF")?;
    features.check_refs(off_label_refs, labels, 1, &mut budget)?;
    let off_attr_refs = int(buf, 44)?;
    magic(buf, off_attr_refs, b"AFRF")?;
    features.check_refs(off_attr_refs, attrs, 0, &mut budget)?;

    // The dictionaries are sound, so `crfs` can now read the label names.
    let model = Model::new(buf).map_err(|e| ModelError::Invalid(e.to_string()))?;
    let mut seen = HashSet::new();
    for id in 0..model.num_labels() {
        let name = model
            .to_label(id)
            .ok_or_else(|| invalid("a label name is not UTF-8"))?;
        let label: Label = name
            .parse()
            .map_err(|_| ModelError::UnknownLabel(name.to_owned()))?;
        if !seen.insert(label) {
            return Err(invalid("a label is listed twice"));
        }
    }
    model
        .tagger()
        .map_err(|e| ModelError::Invalid(e.to_string()))?;
    Ok(())
}
