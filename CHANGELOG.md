# Changelog

All notable changes to this crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
