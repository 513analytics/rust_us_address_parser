"""Every number in TRAINING.md.

    cd parity && uv sync && uv run python train_report.py

It builds the CLI and trace/ with cargo, trains all the models and writes
training_results.json and training_disagreements.jsonl. The cross-validation folds and
the run that logs the objective go side by side; every run whose time is reported then
goes alone, one after another, with the other busy processes of the machine recorded
beside its time. Trained models and their times stay in work/ (git-ignored); delete it
to train and time again.
"""

from __future__ import annotations

import glob
import gzip
import hashlib
import json
import os
import random
import re
import statistics
import struct
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pycrfsuite
import usaddress
from lxml import etree
from parserator.training import readTrainingData

import unlicensed_rows

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
WORK = HERE / "work"
TRAINING = REPO / "training" / "labeled.xml"
SHIPPED = REPO / "models" / "usaddr.crfsuite"
PARAMS = {"c1": 0.1, "c2": 0.01, "feature.minfreq": 0}
HELD_OUT = (
    "labeled",
    "multi_word_state_addresses",
    "simple_address_patterns",
    "synthetic_clean_osm_data",
    "synthetic_osm_data",
    "us50_test_tagged",
)
SHUFFLE_SEEDS = (1, 2, 3, 4, 5)
FOLDS = 5
LIST_CAP = 200
# `train::DEFAULT_MAX_ITERATIONS`
DEFAULT_LIMIT = 1000
CARGO = os.environ.get("CARGO", "cargo")
CLI = REPO / "target" / "release" / "usaddress-parser"
TRACE = HERE / "trace" / "target" / "release" / "train-trace"


def build() -> None:
    env = {k: v for k, v in os.environ.items() if k != "CARGO_TARGET_DIR"}
    subprocess.run([CARGO, "build", "--release", "--features", "cli,train"], cwd=REPO, env=env, check=True)
    subprocess.run([CARGO, "build", "--release"], cwd=HERE / "trace", env=env, check=True)


def rows_of(path: Path):
    """(raw string, ((token, label), ...)) as parserator reads them."""
    return list(readTrainingData([str(path)], usaddress.GROUP_LABEL))


def write_xml(path: Path, keep) -> None:
    """The rows of labeled.xml whose 0-based index `keep` accepts."""
    root = etree.parse(str(TRAINING)).getroot()
    body = "".join(
        "  " + etree.tostring(row, encoding="unicode", with_tail=False) + "\n"
        for i, row in enumerate(r for r in root if isinstance(r.tag, str))
        if keep(i)
    )
    path.write_text(f"<{root.tag}>\n{body}</{root.tag}>\n", encoding="utf-8")


def cached(out: Path, key: str, make) -> float:
    """Run `make(out)` unless `out` was made for `key`; the seconds it took."""
    stamp = out.with_suffix(".stamp")
    if out.exists() and stamp.exists():
        old = json.loads(stamp.read_text())
        if old["key"] == key:
            return old["seconds"]
    start = time.monotonic()
    make(out)
    seconds = round(time.monotonic() - start, 1)
    stamp.write_text(json.dumps({"key": key, "seconds": seconds}))
    return seconds


def digest(*paths) -> str:
    h = hashlib.sha256()
    for p in paths:
        h.update(Path(p).read_bytes())
    return h.hexdigest()


def trainer_digest() -> str:
    """Changes when something that decides a Rust-trained model changes."""
    names = ("train.rs", "features.rs", "charclass.rs", "tables.rs")
    return digest(*(REPO / "src" / n for n in names), REPO / "Cargo.lock")


def busy_processes() -> int:
    """Other processes using more than half a core right now."""
    out = subprocess.run(["ps", "-axo", "pid=,pcpu="], check=True, capture_output=True, text=True).stdout
    mine = os.getpid()
    return sum(float(cpu) > 50 and int(pid) != mine for pid, cpu in (line.split() for line in out.splitlines()))


def conditions() -> dict:
    return {"other_busy_processes": busy_processes(), "load_average": round(os.getloadavg()[0], 1)}


def timed(out: Path, key: str, make) -> dict:
    """Like `cached`, with the state of the machine before and after the run."""
    note = out.with_suffix(".conditions")

    def run(path):
        before = conditions()
        make(path)
        # The run has ended, so what is busy now is not part of it.
        note.write_text(json.dumps({"before": before, "after": conditions()}))

    seconds = cached(out, key, run)
    return {"seconds": seconds, "trainings_of_this_script_at_once": 1, **json.loads(note.read_text())}


def rust_train(name: str, xml: Path, *options: str, measure=None):
    out = WORK / f"{name}.crfsuite"

    def make(path):
        subprocess.run([CLI, "train", "-o", path, *options, xml], check=True, stdout=subprocess.DEVNULL)

    return out, (measure or cached)(out, trainer_digest() + digest(xml) + " ".join(options), make)


def py_train(name: str, rows, **extra) -> tuple[Path, float, list]:
    """Train with pycrfsuite on `rows` in this order; also the loss per iteration."""
    out = WORK / f"{name}.crfsuite"
    trainer = pycrfsuite.Trainer(verbose=False, params={**PARAMS, **extra})
    for _, components in rows:
        tokens, labels = zip(*components)
        trainer.append(usaddress.tokens2features(list(tokens)), labels)
    start = time.monotonic()
    trainer.train(str(out))
    seconds = round(time.monotonic() - start, 1)
    log = trainer.logparser
    return out, seconds, [it["loss"] for it in log.iterations], log.featgen_num_features


def tagger(model: Path) -> pycrfsuite.Tagger:
    t = pycrfsuite.Tagger()
    t.open(str(model))
    return t


def golden_inputs():
    """(input string, feature dicts) of every golden that has tokens."""
    for f in sorted(glob.glob(str(HERE / "goldens" / "*.jsonl*"))):
        op = gzip.open if f.endswith(".gz") else open
        with op(f, "rt", encoding="ascii") as fh:
            for line in fh:
                r = json.loads(line)
                if r["features_raw"]:
                    yield r["input"], r["features_raw"]


def labels_on_goldens(model: Path, goldens) -> list:
    t = tagger(model)
    return [t.tag(features) for _, features in goldens]


def agreement(a: list, b: list) -> dict:
    tokens = sum(len(x) for x in a)
    same_tokens = sum(i == j for x, y in zip(a, b) for i, j in zip(x, y))
    same = sum(x == y for x, y in zip(a, b))
    return {
        "strings": len(a),
        "strings_identical": same,
        "strings_pct": round(100 * same / len(a), 3),
        "tokens": tokens,
        "tokens_identical": same_tokens,
        "tokens_pct": round(100 * same_tokens / tokens, 4),
    }


def read_model(model: Path) -> tuple[dict, set]:
    """(features -> weight, attributes) from a CRFsuite model file.

    Read here because `Tagger.info()` parses CRFsuite's text dump, which breaks on
    attribute names that hold a newline (`endsinpunc:\n`).
    """
    data = model.read_bytes()

    def u32(at: int) -> int:
        return struct.unpack_from("<I", data, at)[0]

    def names(chunk: int, count: int) -> list[str]:
        backward = chunk + u32(chunk + 20)
        out = []
        for i in range(count):
            record = chunk + u32(backward + 4 * i)
            size = u32(record + 4)
            out.append(data[record + 8 : record + 8 + size - 1].decode("utf-8"))
        return out

    labels = names(u32(32), u32(20))
    attrs = names(u32(36), u32(24))
    features = {}
    start = u32(28)
    for i in range(u32(start + 8)):
        kind, source, target, weight = struct.unpack_from("<IIId", data, start + 12 + 20 * i)
        if kind == 0:
            features["state", attrs[source], labels[target]] = weight
        else:
            features["trans", labels[source], labels[target]] = weight
    return features, set(attrs)


def compare_weights(a: Path, b: Path) -> dict:
    (wa, attrs_a), (wb, attrs_b) = read_model(a), read_model(b)
    keys = wa.keys() | wb.keys()
    diffs = [abs(wa.get(k, 0.0) - wb.get(k, 0.0)) for k in keys]
    return {
        "features": [len(wa), len(wb)],
        "features_in_both": len(wa.keys() & wb.keys()),
        "features_in_either": len(keys),
        "attributes": [len(attrs_a), len(attrs_b)],
        "attributes_in_both": len(attrs_a & attrs_b),
        "max_abs_diff": round(max(diffs), 4),
        "median_abs_diff": round(statistics.median(diffs), 6),
    }


def normalize(s: str) -> str:
    return unlicensed_rows.normalize(s)


def held_out_sets(training_rows) -> dict:
    """name -> (rows left, rows in file, rows dropped because they are in the training data)."""
    seen = {normalize(raw) for raw, _ in training_rows}
    sets = {}
    for name in HELD_OUT:
        rows = rows_of(HERE / "corpora" / "upstream" / f"{name}.xml")
        left = [r for r in rows if normalize(r[0]) not in seen]
        sets[name] = (left, len(rows), len(rows) - len(left))
    return sets


def score(model: Path, rows) -> list:
    """[correct tokens, tokens, correct strings, strings], tagging the XML's tokens."""
    t = tagger(model)
    counts = [0, 0, 0, 0]
    for _, components in rows:
        tokens, gold = zip(*components)
        got = t.tag(usaddress.tokens2features(list(tokens)))
        right = sum(g == p for g, p in zip(gold, got))
        counts = [c + d for c, d in zip(counts, (right, len(gold), int(right == len(gold)), 1))]
    return counts


def accuracy(counts) -> dict:
    right, tokens, strings, total = counts
    return {
        "tokens": f"{right}/{tokens}",
        "tokens_pct": round(100 * right / tokens, 3),
        "strings": f"{strings}/{total}",
        "strings_pct": round(100 * strings / total, 3),
    }


def held_out_accuracy(model: Path, sets) -> dict:
    total = [0, 0, 0, 0]
    small = [0, 0, 0, 0]
    result = {}
    for name, (rows, _, _) in sets.items():
        counts = score(model, rows)
        result[name] = accuracy(counts)
        total = [a + b for a, b in zip(total, counts)]
        if not name.startswith("synthetic"):
            small = [a + b for a, b in zip(small, counts)]
    result["total"] = accuracy(total)
    result["total_without_synthetic"] = accuracy(small)
    return result


def rust_losses(rows_xml: Path) -> list:
    """Objective of the Rust trainer with no iteration limit, by number of steps."""
    log = WORK / "rust_verbose.log"

    def make(path):
        with path.open("w") as fh:
            subprocess.run([TRACE, "verbose", WORK / "verbose.crfsuite", rows_xml], check=True, stdout=fh)

    # The trace tool calls `crfs` itself, so `src/train.rs` does not matter to it.
    sources = [REPO / "src" / n for n in ("features.rs", "charclass.rs", "tables.rs")]
    cached(log, digest(*sources, REPO / "Cargo.lock", rows_xml), make)
    # crfs's "Iteration 1" is the starting point, the same as its "Iteration 0".
    # "Iteration k + 1" follows step k: the first pass does not move.
    return [float(m) for m in re.findall(r"^Iteration [1-9]\d*: loss = ([\d.]+)", log.read_text(), re.M)]


def delta_stop(losses: list, period: int = 10, delta: float = 1e-5) -> int | None:
    """The iteration at which CRFsuite's stopping test would end this run."""
    for k in range(period, len(losses)):
        if (losses[k - period] - losses[k]) / losses[k] < delta:
            return k
    return None


def main() -> int:
    WORK.mkdir(exist_ok=True)
    build()
    all_rows = rows_of(TRAINING)
    rows = list(dict.fromkeys(all_rows))
    results: dict = {"rows_read": len(all_rows), "rows_used": len(rows)}

    dumped = subprocess.run([TRACE, "rows", TRAINING], check=True, capture_output=True, text=True).stdout
    rust_rows = [json.loads(line) for line in dumped.split("\n") if line]
    results["rust_rows_equal_python_rows"] = [
        (r["text"], tuple(zip(r["tokens"], r["labels"]))) for r in rust_rows
    ] == [(raw, tuple(c)) for raw, c in rows]

    unlicensed = unlicensed_rows.matches()
    removed = set().union(*unlicensed.values())
    reduced_xml = WORK / "without_unlicensed.xml"
    write_xml(reduced_xml, lambda i: i not in removed)
    reduced_rows = list(dict.fromkeys(r for i, r in enumerate(all_rows) if i not in removed))
    results["unlicensed"] = {
        "matching_rows": {g: len(v) for g, v in unlicensed.items()},
        "rows_removed": len(removed),
        "rows_used_after": len(reduced_rows),
    }

    fold_of = {row: i % FOLDS for i, row in enumerate(rows)}
    fold_xml = []
    for fold in range(FOLDS):
        path = WORK / f"fold_{fold}.xml"
        write_xml(path, lambda i: fold_of[all_rows[i]] != fold)
        fold_xml.append(path)

    with ThreadPoolExecutor(max_workers=FOLDS + 1) as pool:
        losses_job = pool.submit(rust_losses, TRAINING)
        futures = [pool.submit(rust_train, f"rust_fold_{i}", p) for i, p in enumerate(fold_xml)]
        folds = [f.result()[0] for f in futures]
        rust_loss = losses_job.result()
    stop = delta_stop(rust_loss)

    # Timed runs, one at a time.
    times = {}

    def measured(name, xml, *options):
        model, times[name] = rust_train(name, xml, *options, measure=timed)
        return model

    rust = measured("rust", TRAINING)
    rust_unlimited = measured("rust_unlimited", TRAINING, "--max-iterations", "1000000")
    rust_stopped = measured("rust_stopped", TRAINING, "--max-iterations", str(stop))
    rust_reduced = measured("rust_without_unlicensed", reduced_xml)

    def py_timed(name, **extra):
        before = conditions()
        model, seconds, losses, features = py_train(name, rows, **extra)
        times[name] = {
            "seconds": seconds,
            "trainings_of_this_script_at_once": 1,
            "before": before,
            "after": conditions(),
        }
        return model, losses, features

    py, py_loss_tail, py_features = py_timed("py")
    py_nodelta, nodelta_loss, _ = py_timed("py_nodelta", delta=0.0)
    py_reduced = py_train("py_reduced", reduced_rows)[0]
    times["pycrfsuite"] = times.pop("py")
    times["pycrfsuite_no_delta"] = times.pop("py_nodelta")

    models = {
        "shipped": SHIPPED,
        "pycrfsuite": py,
        "rust": rust,
        "rust_unlimited": rust_unlimited,
        "rust_stopped": rust_stopped,
        "pycrfsuite_no_delta": py_nodelta,
        "rust_without_unlicensed": rust_reduced,
        "pycrfsuite_without_unlicensed": py_reduced,
    }
    results["training_time"] = times
    results["cpu_cores"] = os.cpu_count()
    results["model_bytes"] = {name: path.stat().st_size for name, path in models.items()}

    # Objective per iteration. CRFsuite's log starts at iteration 1.
    def at(losses, k):
        return losses[k] if k < len(losses) else None

    py_loss = [None, *py_loss_tail]
    nodelta = [None, *nodelta_loss]
    results["iterations"] = {
        "features_generated": {"pycrfsuite": py_features},
        "pycrfsuite_stopped_at": len(py_loss_tail),
        "pycrfsuite_no_delta_stopped_at": len(nodelta_loss),
        "rust_default_limit": DEFAULT_LIMIT,
        "rust_unlimited_stopped_at": len(rust_loss) - 1,
        "rust_would_stop_with_delta_test_at": stop,
        "loss": [
            {"iteration": k, "pycrfsuite": at(py_loss, k), "pycrfsuite_no_delta": at(nodelta, k), "rust": at(rust_loss, k)}
            for k in sorted(
                {1, 2, 5, 10, 20, 50, 100, 200, 300, len(py_loss_tail), stop, DEFAULT_LIMIT, len(nodelta_loss), len(rust_loss) - 1}
            )
        ],
    }
    verbose = (WORK / "rust_verbose.log").read_text()
    results["iterations"]["features_generated"]["rust"] = int(re.search(r"Number of features: (\d+)", verbose)[1])
    results["iterations"]["rust_line_search_messages"] = sum(
        not re.match(r"(Iteration|Generating|Number of|Saving|Training|Final)", line)
        for line in verbose.splitlines()
    )

    goldens = list(golden_inputs())
    labels = {name: labels_on_goldens(path, goldens) for name, path in models.items()}

    # The same model through the crate's own `Parser` and through CRFsuite.
    stdin = "".join(json.dumps(s) + "\n" for s, _ in goldens)
    parsed = subprocess.run([TRACE, "parse", models["rust"]], input=stdin, check=True, capture_output=True, text=True)
    results["crate_parser_vs_crfsuite_on_rust_model"] = agreement(
        labels["rust"], [json.loads(line) for line in parsed.stdout.splitlines()]
    )

    weight_pairs = [
        ("pycrfsuite", "rust"),
        ("pycrfsuite", "rust_unlimited"),
        ("pycrfsuite", "rust_stopped"),
        ("pycrfsuite_no_delta", "rust_unlimited"),
        ("pycrfsuite", "pycrfsuite_no_delta"),
    ]
    pairs = [
        *weight_pairs,
        ("shipped", "pycrfsuite"),
        ("shipped", "rust"),
        ("shipped", "rust_unlimited"),
        ("shipped", "rust_without_unlicensed"),
        ("rust", "rust_without_unlicensed"),
        ("pycrfsuite", "pycrfsuite_without_unlicensed"),
    ]
    results["agreement_on_goldens"] = {f"{a} / {b}": agreement(labels[a], labels[b]) for a, b in pairs}
    results["weights"] = {f"{a} / {b}": compare_weights(models[a], models[b]) for a, b in weight_pairs}

    disagreements = [
        {"input": s, "pycrfsuite": x, "rust": y}
        for (s, _), x, y in zip(goldens, labels["pycrfsuite"], labels["rust"])
        if x != y
    ]
    results["disagreements"] = {"total": len(disagreements), "listed": min(len(disagreements), LIST_CAP)}
    with (HERE / "training_disagreements.jsonl").open("w", encoding="ascii") as fh:
        for d in disagreements[:LIST_CAP]:
            fh.write(json.dumps(d, separators=(",", ":")) + "\n")

    shuffled = {}
    for seed in SHUFFLE_SEEDS:
        order = rows[:]
        random.Random(seed).shuffle(order)
        model = py_train(f"py_shuffle_{seed}", order)[0]
        shuffled[seed] = (model, labels_on_goldens(model, goldens))
    between = [
        agreement(shuffled[a][1], shuffled[b][1])
        for i, a in enumerate(SHUFFLE_SEEDS)
        for b in SHUFFLE_SEEDS[i + 1 :]
    ]
    results["shuffled_orders"] = {
        "pairs": len(between),
        **{
            f"{k}_{what}": f(x[k] for x in between)
            for k in ("strings_identical", "strings_pct", "tokens_identical", "tokens_pct")
            for what, f in (("min", min), ("max", max))
        },
        "against_ordered_strings_pct": [
            agreement(labels["pycrfsuite"], shuffled[s][1])["strings_pct"] for s in SHUFFLE_SEEDS
        ],
    }

    sets = held_out_sets(all_rows)
    results["held_out_rows"] = {
        name: {"in_file": n, "dropped_as_in_training": d, "used": len(left)} for name, (left, n, d) in sets.items()
    }
    results["held_out_accuracy"] = {name: held_out_accuracy(path, sets) for name, path in models.items()}
    results["held_out_accuracy_shuffled_total"] = [
        held_out_accuracy(shuffled[s][0], sets)["total"] for s in SHUFFLE_SEEDS
    ]

    # What the shipped model gets wrong on the us50 test file.
    t = tagger(SHIPPED)
    wrong = street = 0
    for _, components in sets["us50_test_tagged"][0]:
        tokens, gold = zip(*components)
        for g, p in zip(gold, t.tag(usaddress.tokens2features(list(tokens)))):
            wrong += g != p
            street += g != p and g == "StreetName" and p.startswith("StreetName")
    results["us50_wrong_tokens"] = {"wrong": wrong, "street_part_where_file_says_StreetName": street}

    cv = {"pycrfsuite": [], "rust": []}
    for fold in range(FOLDS):
        test = [r for r in rows if fold_of[r] == fold]
        train = [r for r in rows if fold_of[r] != fold]
        cv["pycrfsuite"].append(score(py_train(f"py_fold_{fold}", train)[0], test))
        cv["rust"].append(score(folds[fold], test))
    results["cross_validation"] = {
        name: {
            "all_folds": accuracy([sum(c) for c in zip(*counts)]),
            "per_fold_strings_pct": [accuracy(c)["strings_pct"] for c in counts],
        }
        for name, counts in cv.items()
    }

    (HERE / "training_results.json").write_text(json.dumps(results, indent=1) + "\n")
    print(json.dumps(results, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
