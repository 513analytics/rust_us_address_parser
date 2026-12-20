# Models

## `usaddr.crfsuite` (reference model)

| | |
|---|---|
| File | `models/usaddr.crfsuite` (embedded with `include_bytes!`) |
| Size | 133,768 bytes |
| sha256 | `37ea2e93ece3b9340b4da455839ded8bb11a6c6ecaccfc3c8f80ed922f5065d9` |
| Source | `usaddress/usaddr.crfsuite` inside the usaddress 0.5.16 wheel from PyPI (the same bytes are in a fresh `uv` install of `usaddress==0.5.16`; checked) |
| Upstream | usaddress 0.5.16, tag `v0.5.16`, commit `aa7699b53a0843fc443f9e87285b88cbd9eaf50a` (2025-08-07) |
| Trainer | python-crfsuite 0.9.12 (CRFsuite, L-BFGS) driven by parserator 0.6.9 (the latest parserator release; the version pip would pick when the wheel was built) |
| Training data | `training/labeled.xml` from the same commit (1,513 `AddressString` rows), copied to `training/labeled.xml` here |
| Labels | 29 (`AddressNumber`, `StreetName`, ... `StreetNamePostModifier`) |

Upstream does not commit the model (`*.crfsuite` is in its `.gitignore`). `setup.py` trains it at wheel build time:

```
parserator train training/labeled.xml usaddress
```

parserator's `trainModel` creates `pycrfsuite.Trainer(verbose=False, params={"c1": 0.1, "c2": 0.01, "feature.minfreq": 0})`, appends `usaddress.tokens2features(tokens)` with each row's labels, and trains. All other parameters are python-crfsuite defaults (L-BFGS, 100 iterations). U4 trains with `crfs`. The U1 reproduction check is below.

## Provenance of the training data

Checked on 2026-12-20 against a clone of `datamade/usaddress` at commit `aa7699b`. Rows were compared after lowercasing and removing everything that is not a letter or digit.

### IITB / Sunita Sarawagi "us50" data: present, so the NCSA notice is included

- `raw/LICENSE.md` in usaddress says `us50.test.raw`, `us50.test.tagged`, `us50.train.raw` and `us50.train.tagged` are Copyright (c) 2004 Sunita Sarawagi, Indian Institute of Technology Bombay, under the University of Illinois/NCSA Open Source license. The notice is reproduced in `THIRD_PARTY_LICENSES.md`.
- 96 of the 1,513 rows in `training/labeled.xml` (85 distinct strings) match a line of `raw/us50.test.raw` or `raw/us50.train.raw`. Examples: `Mile K Beach Road # 1, Kenai, AK 99611`, `Mi K Beach Road # 2, Kenai, AK 99611`, `Box # 63, Cordova, AK 99574`. These are typo-bearing strings from the IITB set ("Mi K Beach Road"), so the match is not a coincidence of common street names.
- Related files: `training/us50_messiest_manual_label.xml` (63 rows; 26 of them are also in `labeled.xml`) and `training/us50_train_tagged.xml` (50 rows, none in `labeled.xml`) are not used to build the model. `measure_performance/test_data/us50_test_tagged.xml` (687 rows) is the us50 test set; 86 of its strings are in `labeled.xml`, so it is not a clean held-out set for the reference model.
- Conclusion: `labeled.xml` contains us50 data. The model embeds statistics learned from it. The NCSA license permits that with notice retention; `THIRD_PARTY_LICENSES.md` carries the notice. The test-data copy under `parity/corpora/upstream/us50_test_tagged.xml` is not in the published crate.

### OpenStreetMap-derived rows: probably present, license not stated upstream

- usaddress ships `training/synthetic_osm_data_xml.xml` and `training/synthetic_clean_osm_data.xml` (about 16,500 rows each), generated from `raw/osm_data*.xml` by `parse_scripts/import_osm.py` (an Overpass query on `addr:*` tags).
- 14 rows of `labeled.xml` match rows of `synthetic_clean_osm_data.xml` and 20 match `synthetic_osm_data_xml.xml`. Examples with a distinctive shape: `618 1/2 Church Street, Evanston, 60201`, `6257A North McCormick Road, Chicago, 60659`, `1 Avila Beach Drive, Avila Beach`. A match in a ~16,000-row file is suggestive, not proof, since short strings can collide. Git history shows the files were added together on 2014-12-11.
- OpenStreetMap data is licensed under the ODbL 1.0 (attribution required; share-alike for databases). usaddress does not state an OSM license or attribution anywhere in the repo (`README.md` and `raw/LICENSE.md` do not mention OSM). A handful of facts-only address strings in a 133 KB statistical model is unlikely to be a "Database" in ODbL terms, but this is an open licensing question and not a legal opinion. Attribution to OpenStreetMap contributors is given in the README as a precaution.

### OpenAddresses-derived rows: probably present, license not stated upstream

- usaddress ships `raw/openaddresses/us-ia-linn.json` (Linn County, Iowa GIS points) and `training/openaddress_us_ia_linn.xml` (95,156 rows), built by `parse_scripts/parse_openaddress.py`.
- 35 rows of `labeled.xml` match that file. Examples: `3948 21st Avenue Pl SW, Unit 4 Cedar Rapids, IA, 52404`, `3701 16th Ave SW, Trlr 11 Cedar Rapids, IA, 52404`, `2535 26th Street Dr SE Cedar Rapids IA 52403`. The comma pattern and "Trlr"/"Unit" placement make a chance match unlikely.
- OpenAddresses aggregates government data sets, each with its own terms; the Linn County license is not recorded in the usaddress repo. Same caveat as OSM: record-level facts, no license text upstream, not a legal opinion.

### Everything else

The remaining rows (about 1,300) were not traced. They look hand-collected (court, business and user-submitted addresses and bug reports; usaddress's issue tracker was the intake path per `training/README.md`). usaddress as a whole is MIT, and DataMade/The Atlanta Journal Constitution distribute `labeled.xml` under that license.

### Questions for the owner before publishing

1. Is the ODbL/OpenAddresses attribution note in the README enough, or should the model be retrained without those rows (U4 makes this possible)?
2. DataMade could be asked how `labeled.xml` was assembled. This crate makes no claim beyond the evidence above.

## Reproducing the reference model (U1 result, 2026-12-20)

`parity/retrain_check.py` runs the upstream command (`parserator train labeled.xml usaddress`, parserator 0.6.9, python-crfsuite 0.9.12, same `labeled.xml`) in a scratch directory, with several `PYTHONHASHSEED` values, and compares sha256 with `models/usaddr.crfsuite`.

**Result: the sha256 does not reproduce, and it cannot, by construction.** Same file size (133,768 bytes) every time, different bytes every time:

| `PYTHONHASHSEED` | sha256 |
|---|---|
| 0 | `28cae628...c793d` |
| 1 | `aa18af0e...de3b4` |
| 2 | `9cdc9262...94741` |
| 3 | `956245d0...ce534` |
| 0 again | `28cae628...c793d` (same seed gives the same bytes) |
| reference (wheel) | `37ea2e93...065d9` |

Why:

1. parserator's CLI (`parserator/main.py`, `training_data()`) collects the training rows in a Python `set` (`training_data = set(); training_data.update(TrainingData(file_xml))`). The training order is therefore the set's iteration order, which depends on `PYTHONHASHSEED` (string hashing is randomized per process). A wheel build gets a random order.
2. The set also drops duplicate rows: 1,513 rows in `labeled.xml` give **1,488** training examples (25 exact duplicates).
3. CRFsuite's L-BFGS sums gradients in instance order, so a different order gives slightly different floating-point weights and a different file, although the training is otherwise deterministic (same seed twice gives identical bytes; the run is single-threaded).

Behaviour is the same: on all 10,997 non-empty golden inputs (60,788 tokens) every retrained model (seeds 0 to 3) gives **100% identical labels** to the reference model. So label parity does not depend on which of these models is embedded, and a Rust-trained model should be judged by label agreement with the reference (U4), not by bytes. The shipped model was not replaced.

Consequences for U4: train on the **deduplicated** rows (1,488), accept that order changes the result in the last digits, and compare with the reference on the goldens. Retraining with the `crfs` trainer will not match the bytes either.
