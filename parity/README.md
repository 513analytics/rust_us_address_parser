# parity/

The reference-implementation harness. A `uv` project pinned to the upstream versions
(usaddress 0.5.16, python-crfsuite 0.9.12, parserator 0.6.9) that generates the goldens
the Rust port is tested against. This directory is not part of the published crate.

```
cd parity
uv sync
uv run python gen_goldens.py        # rewrites goldens/ (about 3 s)
uv run python retrain_check.py      # retrains the model like upstream and compares (about 40 s)
uv run python train_report.py       # the numbers of TRAINING.md (about half an hour; needs cargo)
uv run python unlicensed_rows.py    # which training rows match OSM / OpenAddresses data
uv run python gen_tables.py         # rewrites ../src/tables.rs (Python's Unicode classes and word lists)
```

`gen_goldens.py` is deterministic: the same inputs give byte-identical goldens (gzip
files are written with mtime 0). `goldens/MANIFEST.json` lists the package versions, the
model sha256, and the record count, size and sha256 of every corpus.

`trace/` is a small Rust program that `train_report.py` builds; it shows the rows the Rust
trainer uses, its objective per iteration, and labels strings with `Parser`.

## Corpora (`corpora/`)

| Corpus (golden file) | Inputs | Where they come from |
|---|---|---|
| `upstream_tests` | 36 | String arguments of `tests/test_tokenizing.py`, `test_tagging.py`, `test_token_features.py` at usaddress tag v0.5.16, plus the two usage examples in upstream's README/docs. `corpora/upstream_tests.txt` |
| `edge_cases` | 396 | Written for this repo (`corpora/edge_cases.txt`): empty and whitespace-only input, punctuation, `&`/`#` forms, newlines and tabs, unicode digits, accents, emoji, 2,000-character input, `RepeatedLabelError` triggers, intersections, PO boxes, military and territory addresses, garbage. |
| `train_labeled` | 1,513 | `../training/labeled.xml` (usaddress training data), raw string rebuilt from the tagged tokens. |
| `test_labeled` | 146 | `corpora/upstream/labeled.xml` (usaddress `measure_performance/test_data/labeled.xml`). |
| `test_multi_word_state_addresses` | 5 | `corpora/upstream/multi_word_state_addresses.xml` |
| `test_simple_address_patterns` | 8 | `corpora/upstream/simple_address_patterns.xml` |
| `test_synthetic_clean_osm_data` | 4,120 | `corpora/upstream/synthetic_clean_osm_data.xml` (OpenStreetMap derived, see `../models/MODELS.md`) |
| `test_synthetic_osm_data` | 4,122 | `corpora/upstream/synthetic_osm_data.xml` (same) |
| `test_us50_test_tagged` | 687 | `corpora/upstream/us50_test_tagged.xml` (IITB us50 test set, NCSA notice in `../THIRD_PARTY_LICENSES.md`) |

Total 11,033 inputs. `test_labeling.py` upstream reads the `measure_performance/test_data/*.xml`
files, which is why those are corpora here and not duplicated in `upstream_tests`.

Raw strings for the XML corpora are rebuilt with parserator's own reader
(`parserator.training.readTrainingData`): the text of each `<AddressString>` with the
whitespace between the tagged elements kept (the tails), so the string is the tokens joined as
they were written. Each XML record also carries the tagged labels as `xml_labels` (token
order of the XML, which is not always the tokenizer's token order).

Text corpora (`*.txt`) contain one **JSON string literal per line** (quotes included), so that
newlines, tabs and unicode can be written unambiguously. Lines starting with `%%` are
comments and blank lines are skipped. `source` is `path:line`; for XML corpora `path#row`
(1-based row among the `AddressString` elements).

`tag_mapping.json` is the `tag_mapping` example from usaddress's docs (`docs/index.rst`).

### Private corpus

If `PARITY_PRIVATE` points to a UTF-8 text file with one input per line (blank lines
skipped), `gen_goldens.py` also writes `parity/private/goldens.jsonl` with the same record
schema. `parity/private/` is git-ignored. Nothing in this repository reads or contains
private data.

```
PARITY_PRIVATE=/path/to/addresses.txt uv run python gen_goldens.py
```

## Golden record schema

One JSON object per line, ASCII-only (non-ASCII is `\uXXXX`-escaped, so U+2028 and lone
surrogates cannot cause trouble). Files above 2 MB uncompressed are written as `.jsonl.gz`
(deterministic gzip); the Rust test reads both.

| Field | Type | Meaning |
|---|---|---|
| `input` | string | The raw input. |
| `source` | string | Corpus file and line or row. |
| `xml_labels` | list of string | Only for XML corpora: the labels from the tagged XML. |
| `tokens` | list of string | `usaddress.tokenize(input)`. |
| `features_raw` | list of object | `usaddress.tokens2features(tokens)`: per token a (nested) dict of `str`, `bool`. `[]` if there are no tokens. |
| `features_crf` | list of list of `[name, weight]` | What CRFsuite sees, per token: `pycrfsuite.ItemSequence(features_raw).items()`, sorted by name. `[]` if there are no tokens. **This is the contract the Rust feature code must reproduce.** |
| `labels` | list of string | The labels of `usaddress.parse(input)` (`[]` if there are no tokens). |
| `probability` | number or null | The tagger's probability of that label sequence (`Tagger.probability`); `null` if there are no tokens. Low values flag near-ties. |
| `tag` | object | `usaddress.tag(input)`: `{"result": [[label, value], ...], "address_type": "..."}` with the pairs in the dict's insertion order, or an error object (below). |
| `tag_mapped` | object or null | The same with `tag_mapping=` the mapping from `tag_mapping.json`. Present for all `upstream_tests` and `edge_cases` records and for every 10th record of the other corpora; `null` otherwise. |
| `feature_error` | object | Only if Python raised while computing features: `{"type", "message"}`; then `features_raw`, `features_crf`, `labels`, `probability` are `null`. Does not occur in the current corpora. |

Error object for `tag` / `tag_mapped`:

```json
{"error": "RepeatedLabelError", "repeated_label": "PlaceName",
 "original_string": "...", "parsed": [["token", "Label"], ...], "message": "..."}
```

`original_string` and `parsed` are the exception's `original_string` and `parsed_string`
attributes (the `parse()` output, as `[token, label]` pairs); `message` is its full text
(`str(e)`). `repeated_label` is not an attribute upstream: it is read from the
`UNCERTAIN LABEL:` line of the message, which is the only place it is kept. With a
`tag_mapping`, `repeated_label` is the **mapped** label. Any other exception would be
`{"error": "<ExceptionName>", "message": ...}`; none occurs.

## How CRFsuite flattens the feature dicts

`pycrfsuite.ItemSequence` turns each token's nested dict into attribute name to weight
pairs (python-crfsuite 0.9.12, `_pycrfsuite.pyx`). Verified against the goldens:

- Nested dicts add a `key:` prefix per level: `{"next": {"word": "main"}}` gives
  `next:word:main`.
- A `str` value becomes part of the name and the weight is `1.0`: `"length": "d:3"` gives
  `length:d:3` = 1.0. An empty string leaves a trailing colon: `"trailing.zeros": ""` gives
  `trailing.zeros:` = 1.0.
- A `bool` or number value keeps the plain key and becomes the weight: `True` gives
  `abbrev` = 1.0, `False` gives `abbrev` = 0.0, `2` gives 2.0. **A false feature is still
  emitted, with weight 0.0**; the tagger ignores it (0 contributes nothing), but the Rust
  code can skip or keep it.
- An empty dict adds nothing. `None` or a list raises (`SystemError`); `usaddress` never
  produces them.
- Key order is not meaningful (CRFsuite sees a set); the goldens sort by name. Names are
  compared exactly, so the case and punctuation of values matter (`word:st.` never
  occurs because dots are stripped, `endsinpunc:,` does).
- For token features usaddress emits these keys, in this order: `abbrev`, `digits:<kind>`,
  `word` (the lowercase de-dotted token, as `word:<w>`; `word` = 0.0 for all-digit tokens),
  `trailing.zeros` (`trailing.zeros:<zeros>` for digit tokens, else 0.0), `length:<d|w>:<n>`,
  `endsinpunc` (`endsinpunc:<char>` or 0.0), `directional`, `street_name`, `has.vowels`; then
  `previous:*` / `next:*` copies of the neighbours' keys, and `address.start`,
  `address.end`, `previous:address.start`, `next:address.end` flags.

## Retraining check

`retrain_check.py` runs upstream's command in a scratch directory; findings are in
`../models/MODELS.md`.
