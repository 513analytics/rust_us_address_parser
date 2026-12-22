# Training: the Rust trainer compared with python-crfsuite

`usaddress-parser` 0.2 trains with the L-BFGS trainer of
[`crfs`](https://github.com/messense/crfs-rs) 0.4.1. This report compares it with
python-crfsuite 0.9.12, which runs CRFsuite itself. The embedded model is not affected:
it is still the one from the usaddress 0.5.16 wheel.

All numbers come from `uv run python train_report.py`, which writes
`training_results.json` (every number here and more) and
`training_disagreements.jsonl`. Parameters are parserator's: `c1` 0.1, `c2` 0.01,
`feature.minfreq` 0. "Rust" means this crate's default, at most 1,000 optimizer steps
(`DEFAULT_MAX_ITERATIONS`). python-crfsuite has no limit and stops by itself.
"Rust, no limit" is an extra run for comparison and is not what users get.

Measured on 2026-12-22 on an Apple Silicon Mac (16 cores). Every training time quoted for
all the rows is of a run that was the only training of this report at that moment. The
machine was not idle: one or two other processes using more than half a core ran beside
it (recorded per run in `training_results.json`). Times depend on the machine and its
load.

## Summary

- **Labels:** the Rust and the python-crfsuite model give identical labels on 10,996 of
  10,997 golden strings (60,787 of 60,788 tokens). Retraining python-crfsuite on a
  shuffled order of the same rows varies by the same amount.
- **Accuracy:** on the held-out sets the two score the same; in 5-fold cross-validation
  python-crfsuite gets 1,128 of 1,488 strings right and Rust 1,126.
- **Weights differ**, mostly because `crfs` lacks one of CRFsuite's stopping tests.
- **Speed:** training takes about 20 times as long as python-crfsuite (147.7 s against
  7.0 s).
- **Without the 69 rows that match unlicensed data** (section 5), accuracy drops on the
  OpenStreetMap-style synthetic files (`synthetic_clean_osm_data` 4,067 to 3,902 of 4,100
  strings; `synthetic_osm_data` 4,104 to 3,968 of 4,104). It does not drop in the same
  way on the hand-labeled files (182 to 181 of 749 strings).

## Differences between the `crfs` 0.4.1 and CRFsuite trainers

Found by reading `crfs` 0.4.1 and the `liblbfgs` 0.1.0 it uses, against the sources that
python-crfsuite 0.9.12 builds: `chokkan/crfsuite` at `dc5b6c7` (`train_lbfgs.c`) and
`chokkan/liblbfgs` at `57678b1` (`lbfgs.c`).

| Setting | CRFsuite (python-crfsuite defaults) | `crfs` 0.4.1 |
|---|---|---|
| Memories `m` | 6 | 6. `num_memories` can be set but is ignored. |
| `epsilon` (gradient test) | 1e-5 | 1e-5, same test |
| `period` 10 / `delta` 1e-5 (stop when the objective improves too little) | applied | **Not applied.** The values are passed to `liblbfgs` 0.1.0, which has the test commented out. |
| Maximum iterations | unlimited | unlimited; this crate sets 1,000 steps by default |
| What the iteration limit counts | steps | one more than steps: a first pass does not move. This crate passes the limit plus one. |
| Line search when `c1` > 0 (OWL-QN) | backtracking; accepts on a decrease measured along the step actually taken after projection | backtracking; accepts on a decrease measured along the search direction before projection |
| Step length after the first iteration | starts at 1 | starts at `min(1, \|d\|) / \|d\|`, so no step is longer than 1 |
| Line search when `c1` = 0 | More-Thuente | More-Thuente |
| Maximum line search trials | 20 | 20 |
| Orthant of a weight that is zero (OWL-QN) | from the pseudo-gradient | from the plain gradient |
| Trial limit reached in a line search | an error: training stops with the last accepted weights | accepted: the last trial is kept |
| Line search that fails otherwise | stops training with the last accepted weights | takes back the step, prints to standard output and carries on |
| `feature.possible_states`, `feature.possible_transitions` | off | not implemented, which is the same as off |
| `feature.minfreq`, objective (L1 and L2 terms), dropping of zero weights | | same |

The failing line search was not seen in any run for this report. From the code, a failure
would put text on the output of `usaddress-parser train` and could leave the optimizer
with values that are not numbers; `train` rejects a model with such weights. The
iteration limit bounds how long such a run could go on.

## 1. Same rows, same order

The rows the Rust trainer uses (1,488 of 1,513 after exact duplicates, first-seen order)
are equal, text, tokens and labels, to parserator's reading of the file with duplicates
removed in the same way. python-crfsuite was trained on exactly those.

Both generate 10,008 features. Loaded with `Parser`, the Rust model labels all 10,997
golden strings as CRFsuite's tagger does with the same file.

| On the 10,997 golden strings (60,788 tokens) | strings identical | tokens identical |
|---|---|---|
| python-crfsuite / Rust | 10,996 (99.991%) | 60,787 (99.998%) |
| shipped / python-crfsuite | 10,997 (100%) | 60,788 (100%) |
| shipped / Rust | 10,996 (99.991%) | 60,787 (99.998%) |
| python-crfsuite / Rust, no limit | 10,996 (99.991%) | 60,787 (99.998%) |
| shipped / Rust, no limit | 10,996 (99.991%) | 60,787 (99.998%) |

The only disagreeing string (of a total of 1, so the list is complete) is `& #`:
python-crfsuite says `OccupancyIdentifier OccupancyIdentifier`, the Rust model
`IntersectionSeparator OccupancyIdentifier`. The goldens include the training strings.

| Weights against python-crfsuite | Rust | Rust, no limit |
|---|---|---|
| Features with a weight (python-crfsuite has 2,605) | 2,595 (2,585 in both, 2,615 in either) | 2,599 (2,585 in both, 2,619 in either) |
| Attributes (python-crfsuite has 1,270) | 1,261 (1,261 in both) | 1,262 (1,261 in both) |
| Largest absolute difference (a missing feature counts as 0) | 0.171 | 0.254 |
| Median absolute difference | 0.011 | 0.011 |
| Model file (python-crfsuite's is 133,768 bytes) | 133,064 bytes | 133,212 bytes |

| Training time on the 1,488 rows | steps | seconds |
|---|---|---|
| python-crfsuite | 523 | 7.0 |
| Rust | 1,000 | 147.7 |
| Rust, no limit | 3,177 | 622.3 |

## 2. Why the weights differ

The objective (the value being minimized) after each step:

| Step | python-crfsuite | python-crfsuite with `delta` 0 | Rust |
|---|---|---|---|
| 1 | 29210.38 | 29210.38 | 29210.38 |
| 2 | 19427.36 | 19427.36 | 23898.78 |
| 10 | 5554.74 | 5554.74 | 8335.22 |
| 100 | 561.784 | 561.784 | 674.177 |
| 523 | **551.151** (stops) | 551.151 | 551.184 |
| 568 | | 551.131 | 551.154 |
| 1000 | | 551.097 | 551.100 (**default limit**) |
| 2379 | | **551.096** (stops) | 551.096 |
| 3177 | | | **551.096** (stops with no limit) |

**Shown by these runs:**

- The same features and the same first step; the paths part at the second, so the
  difference is in the optimizer and not in the data.
- CRFsuite stops at step 523 because of the `delta` test. Turning that test off
  (`delta` 0) makes it run to 2,379, and that model agrees with the Rust one with no limit
  on all 10,997 strings, with a largest weight difference of 0.0033 (median 0.00005) and
  the same 2,599 features. So the missing test accounts for nearly all of the difference
  in weights and for the one disagreeing string.
- At the default limit of 1,000 steps the Rust objective is below the one python-crfsuite
  stops at (551.100 against 551.151).
- Applying CRFsuite's test by hand to the Rust objective values, the Rust run would have
  stopped at step 568. Training with `--max-iterations 568` (59.9 s) agrees with
  python-crfsuite on the same 10,996 strings and still differs in weights (largest
  0.182): stopped there, the two paths are at different points of a flat region.

**Suspected, not proved:** that the shorter steps in the table above are why `crfs` needs
more steps for the same objective (3,177 against 2,379 without the `delta` test). We did
not change `crfs` to check.

## 3. How much python-crfsuite varies by itself

Five shuffled orders of the same rows (seeds 1 to 5), compared in all 10 pairs on the
10,997 strings: between 10,996 and 10,997 identical strings (99.991% to 100%), between
60,787 and 60,788 identical tokens. Against the first-seen order: 99.991% to 100%. The
Rust model's one disagreement is within this.

## 4. Accuracy on held-out data

The sets are the files of usaddress's `measure_performance/test_data/`
(`corpora/upstream/`). A row whose string is in the training data (compared as letters
and digits only, lowercased) is left out. The tokens of the XML are labeled, so this
measures the model and not the tokenizer.

| Set | rows used (dropped) | shipped, python-crfsuite, Rust, Rust with no limit: tokens | strings |
|---|---|---|---|
| `labeled` | 136 (10) | 1035/1035 (100%) | 136/136 (100%) |
| `multi_word_state_addresses` | 5 (0) | 50/50 (100%) | 5/5 (100%) |
| `simple_address_patterns` | 7 (1) | 46/46 (100%) | 7/7 (100%) |
| `us50_test_tagged` | 601 (86) | 3178/4025 (78.96%) | 34/601 (5.66%) |
| `synthetic_clean_osm_data` | 4100 (20) | 20822/20858 (99.83%) | 4067/4100 (99.20%) |
| `synthetic_osm_data` | 4104 (18) | 20907/20907 (100%) | 4104/4104 (100%) |
| total without the synthetic files | 749 | 4309/5156 (83.57%) | 182/749 (24.30%) |
| total | 8953 (135) | 46038/46921 (98.12%) | 8353/8953 (93.30%) |

The four models score the same on every set. The low numbers on `us50_test_tagged` are a
difference in labeling convention: that file labels the whole street as `StreetName`, so
a model that answers `StreetNamePostType`, `StreetNamePreDirectional` and so on is
counted wrong (845 of the 847 wrong tokens on the rows used are of this kind). The two
synthetic files are large and uniform and dominate the total.

5-fold cross-validation (fold = row number modulo 5 over the 1,488 rows; similar rows can
fall in different folds, so read it as a comparison of the trainers):

| Trainer | tokens | strings |
|---|---|---|
| python-crfsuite | 9796/10554 (92.82%) | 1128/1488 (75.81%) |
| Rust | 9794/10554 (92.80%) | 1126/1488 (75.67%) |

## 5. Without the rows that match unlicensed data

`models/MODELS.md` records rows of `training/labeled.xml` that match data built from
OpenStreetMap (ODbL) and OpenAddresses (Linn County, IA), with no license stated
upstream. `unlicensed_rows.py` finds them the same way: 14 and 20 rows in the two
synthetic OSM files and 35 in the OpenAddresses file. The groups do not overlap: 69 of
1,513 rows, leaving 1,421 distinct rows (from 1,488). A second Rust model was trained
without them, with the default limit (151.9 s for 1,421 rows). It is not shipped and not
committed.

| Identical labels on the 10,997 golden strings | strings | tokens |
|---|---|---|
| Rust without the rows / full Rust | 10,685 (97.16%) | 60,447 (99.44%) |
| Rust without the rows / shipped | 10,686 (97.17%) | 60,448 (99.44%) |

| Held-out set | full (shipped or Rust): tokens, strings | without the rows: tokens, strings |
|---|---|---|
| `labeled` | 100%, 100% | 1034/1035 (99.90%), 135/136 (99.27%) |
| `multi_word_state_addresses` | 100%, 100% | 100%, 100% |
| `simple_address_patterns` | 100%, 100% | 100%, 100% |
| `us50_test_tagged` | 78.96%, 5.66% | 3177/4025 (78.93%), 34/601 (5.66%) |
| `synthetic_clean_osm_data` | 99.83%, 99.20% | 20557/20858 (98.56%), 3902/4100 (95.17%) |
| `synthetic_osm_data` | 100%, 100% | 20771/20907 (99.35%), 3968/4104 (96.69%) |
| total without the synthetic files | 83.57%, 24.30% | 4307/5156 (83.53%), 181/749 (24.17%) |
| total | 98.12%, 93.30% | 45635/46921 (97.26%), 8051/8953 (89.93%) |

**Does accuracy hold?** On the hand-labeled files, nearly: `labeled` loses one string
(136 to 135 of 136), `us50_test_tagged` loses one token and no string, and the other two
are unchanged. On the OpenStreetMap-style synthetic files it does not: 165 more strings
are wrong in `synthetic_clean_osm_data` and 136 more in `synthetic_osm_data`. Over all
8,953 rows that takes strings from 93.30% to 89.93%. Those two files come from the same
source as 34 of the removed rows, so they are the sets most likely to lose. A python-crfsuite model
without the rows scores the same as the Rust one on every set, so this is the data and
not the trainer.
