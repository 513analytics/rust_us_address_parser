"""Retrain the usaddress model the way upstream does and compare it with the shipped one.

    cd parity && uv run python retrain_check.py [--seeds 0 1 2]

Upstream builds usaddr.crfsuite at wheel build time with
    parserator train training/labeled.xml usaddress
(usaddress setup.py). This script runs exactly that command in a scratch directory
(so the installed model is not touched), under several PYTHONHASHSEED values, and
compares the sha256 of each result with the model in models/usaddr.crfsuite.

parserator's `training_data()` collects the XML rows in a Python `set`, so the order
in which the CRF sees the training instances depends on PYTHONHASHSEED. Different order
gives different floating-point sums in L-BFGS, hence a different file. This script
shows that and also reports how much the retrained models differ in behaviour
from the shipped one (label agreement on every golden input).
"""

from __future__ import annotations

import argparse
import glob
import gzip
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import pycrfsuite

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
REFERENCE = REPO / "models" / "usaddr.crfsuite"
TRAINING = REPO / "training" / "labeled.xml"
GOLDENS = HERE / "goldens"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def parserator_train(seed: str, workdir: Path) -> tuple[Path, str]:
    """Run `parserator train labeled.xml usaddress` with PYTHONHASHSEED=seed."""
    run = workdir / f"seed_{seed}"
    (run / "usaddress").mkdir(parents=True)
    shutil.copy(TRAINING, run / "labeled.xml")
    env = dict(os.environ, PYTHONHASHSEED=seed, PYTHONPATH=".")
    parserator = Path(sys.executable).with_name("parserator")
    out = subprocess.run(
        [str(parserator), "train", "labeled.xml", "usaddress"],
        cwd=run, env=env, check=True, capture_output=True, text=True,
    ).stdout
    n = next((l.strip() for l in out.splitlines() if "training examples" in l), "")
    return run / "usaddress" / "usaddr.crfsuite", n


def golden_feature_sequences():
    for f in sorted(glob.glob(str(GOLDENS / "*.jsonl*"))):
        op = gzip.open if f.endswith(".gz") else open
        with op(f, "rt", encoding="ascii") as fh:
            for line in fh:
                r = json.loads(line)
                if r["features_raw"]:
                    yield r["features_raw"]


def agreement(model_a: Path, model_b: Path) -> dict:
    a, b = pycrfsuite.Tagger(), pycrfsuite.Tagger()
    a.open(str(model_a))
    b.open(str(model_b))
    records = same = tokens = tokens_same = 0
    for feats in golden_feature_sequences():
        la, lb = a.tag(feats), b.tag(feats)
        records += 1
        same += la == lb
        tokens += len(la)
        tokens_same += sum(x == y for x, y in zip(la, lb))
    return {
        "records": records,
        "records_identical": same,
        "records_pct": round(100 * same / records, 3),
        "tokens": tokens,
        "tokens_identical": tokens_same,
        "tokens_pct": round(100 * tokens_same / tokens, 4),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--seeds", nargs="+", default=["0", "1", "2"])
    args = ap.parse_args()

    ref_sha = sha256(REFERENCE)
    print(f"reference  {ref_sha}  {REFERENCE.relative_to(REPO)} ({REFERENCE.stat().st_size} bytes)")
    results = []
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        seeds = args.seeds + [args.seeds[0]]  # repeat the first seed: same seed must reproduce
        for i, seed in enumerate(seeds):
            repeat = i == len(seeds) - 1
            model, n = parserator_train(seed, work / ("repeat" if repeat else "main"))
            sha = sha256(model)
            row = {"seed": seed, "repeat_of_first": repeat, "sha256": sha, "size": model.stat().st_size,
                   "matches_reference": sha == ref_sha, "log": n}
            if not repeat:
                row["vs_reference"] = agreement(REFERENCE, model)
            results.append(row)
            print(json.dumps(row))
        first = results[0]["sha256"]
        print(f"same seed twice gives same bytes: {results[-1]['sha256'] == first}")
        print(f"any seed reproduces the reference: {any(r['matches_reference'] for r in results)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
