# Changelog

All notable changes to this crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.2.0

The library API of 0.1.0 is unchanged, and so is the embedded model.

### Added
- `Parser`: load a custom model (`from_bytes`, `from_path`) and use `parse`, `tag` and
  `tag_with_mapping` with it. `ModelError` says why a model could not be loaded.
- Feature `train`: the `train` module reads parserator XML and trains a model with the
  `crfs` trainer, for at most `DEFAULT_MAX_ITERATIONS` (1000) steps unless
  `max_iterations` says otherwise. Its models differ from python-crfsuite's and it takes
  longer; see `parity/TRAINING.md` in the repository.
- CLI: `train` command, `--model`, `--`, `--opt=value`, `parse --help`, `tag --help`.

### Changed (CLI output)
- A single TEXT now prints the same object as a `--jsonl` line, starting with
  `"input"`.
- A repeated label is now `{"input":..., "error": {"type": "RepeatedLabelError",
  "message":..., "repeated_label":..., "tokens": [...]}}`. In 0.1.0, `"error"` was the
  type name, and `repeated_label` and `message` were beside it.
- `tag` of a single TEXT that fails also writes the message to stderr.
- `--jsonl` decodes a line that is not UTF-8 lossily instead of stopping with status 2.
- A closed output pipe ends with status 0 and no message.
- A single TEXT that starts with `-` is now an unknown option; put `--` before it.
- Usage errors point to `--help` instead of printing the whole help.

## 0.1.0

First release. A pure-Rust port of usaddress 0.5.16 with its official model.

### Added
- `tokenize`, `parse`, `tag` and `tag_with_mapping`, with the `Label`, `AddressType`,
  `Tagged`, `TagMapping` and `RepeatedLabelError` types.
- The usaddress 0.5.16 model, embedded and loaded once; the tagger is shared by all
  threads without locking.
- Output identical to usaddress 0.5.16 (tokens, features, labels, `tag` results and
  errors) on 11,033 test inputs; see `PARITY.md`.
- Feature `serde`: `Serialize` and `Deserialize` for the output types.
- Feature `cli`: the `usaddress-parser` binary (`parse`, `tag`, `--jsonl`).

### Not included
- Training a model. It is planned for a later release.
