"""Generate the parity goldens from the pinned upstream Python packages.

    cd parity && uv sync && uv run python gen_goldens.py

Writes parity/goldens/<corpus>.jsonl (or .jsonl.gz when large) and
parity/goldens/MANIFEST.json. If the environment variable PARITY_PRIVATE points to a
text file (one input per line, UTF-8), it also writes parity/private/goldens.jsonl,
which is git-ignored. See parity/README.md for the record schema.
"""

from __future__ import annotations

import gzip
import hashlib
import json
import os
import re
import sys
from importlib.metadata import version
from pathlib import Path

import pycrfsuite
import usaddress
from parserator.training import readTrainingData

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
GOLDENS = HERE / "goldens"
CORPORA = HERE / "corpora"
GZIP_ABOVE_BYTES = 2_000_000

# Every Nth record of the XML-derived corpora also gets a tag_mapping run.
MAPPED_EVERY = 10

TAG_MAPPING = json.loads((CORPORA / "tag_mapping.json").read_text())["mapping"]

# A tagger of our own (same model file as usaddress.TAGGER) so that we can ask for the
# probability of the label sequence.
TAGGER = pycrfsuite.Tagger()
TAGGER.open(usaddress.MODEL_PATH)


def dumps(obj) -> str:
    return json.dumps(obj, ensure_ascii=True, separators=(",", ":"))


def flatten(features_raw):
    """What CRFsuite sees: per token, sorted [name, weight] pairs."""
    out = []
    for item in pycrfsuite.ItemSequence(features_raw).items():
        out.append(sorted(([k, float(v)] for k, v in item.items()), key=lambda p: p[0]))
    return out


def tag_result(s: str, mapping=None):
    try:
        tagged, address_type = usaddress.tag(s, tag_mapping=mapping)
    except usaddress.RepeatedLabelError as e:
        m = re.search(r"^UNCERTAIN LABEL:  (.*)$", e.message, re.M)
        return {
            "error": "RepeatedLabelError",
            "repeated_label": m.group(1) if m else None,
            "original_string": e.original_string,
            "parsed": [[t, l] for t, l in e.parsed_string],
            "message": e.message,
        }
    except Exception as e:  # noqa: BLE001 - recorded, not hidden
        return {"error": type(e).__name__, "message": str(e)}
    return {"result": [[k, v] for k, v in tagged.items()], "address_type": address_type}


def record(s: str, source: str, mapped: bool, xml_labels=None) -> dict:
    rec: dict = {"input": s, "source": source}
    if xml_labels is not None:
        rec["xml_labels"] = list(xml_labels)
    tokens = usaddress.tokenize(s)
    rec["tokens"] = tokens
    if not tokens:
        rec.update(features_raw=[], features_crf=[], labels=[], probability=None)
    else:
        try:
            raw = usaddress.tokens2features(tokens)
            rec["features_raw"] = raw
            rec["features_crf"] = flatten(raw)
            labels = TAGGER.tag(raw)
            rec["labels"] = list(labels)
            rec["probability"] = TAGGER.probability(labels)
            # parse() must agree with our own tagger.
            assert [l for _, l in usaddress.parse(s)] == list(labels)
        except Exception as e:  # noqa: BLE001
            rec.update(features_raw=None, features_crf=None, labels=None, probability=None)
            rec["feature_error"] = {"type": type(e).__name__, "message": str(e)}
    rec["tag"] = tag_result(s)
    rec["tag_mapped"] = tag_result(s, TAG_MAPPING) if mapped else None
    return rec


def txt_corpus(path: Path):
    """JSON-string-per-line files; '%%' comments, blank lines skipped."""
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip() or line.startswith("%%"):
            continue
        yield json.loads(line), f"{path.relative_to(REPO)}:{n}", True, None


def xml_corpus(path: Path):
    for n, (raw, components) in enumerate(
        readTrainingData([str(path)], usaddress.GROUP_LABEL), 1
    ):
        labels = [label for _, label in components]
        yield raw, f"{path.relative_to(REPO)}#{n}", (n - 1) % MAPPED_EVERY == 0, labels


def corpora():
    yield "upstream_tests", txt_corpus(CORPORA / "upstream_tests.txt")
    yield "edge_cases", txt_corpus(CORPORA / "edge_cases.txt")
    yield "train_labeled", xml_corpus(REPO / "training" / "labeled.xml")
    for name in (
        "labeled",
        "multi_word_state_addresses",
        "simple_address_patterns",
        "synthetic_clean_osm_data",
        "synthetic_osm_data",
        "us50_test_tagged",
    ):
        yield f"test_{name}", xml_corpus(CORPORA / "upstream" / f"{name}.xml")


def private_corpus(path: Path):
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.strip():
            yield line, f"private:{n}", n % MAPPED_EVERY == 1, None


def write(name: str, rows) -> dict:
    GOLDENS.mkdir(exist_ok=True)
    lines = []
    for s, source, mapped, labels in rows:
        lines.append(dumps(record(s, source, mapped, labels)))
    data = ("\n".join(lines) + "\n").encode("ascii")
    for stale in (GOLDENS / f"{name}.jsonl", GOLDENS / f"{name}.jsonl.gz"):
        stale.unlink(missing_ok=True)
    if len(data) > GZIP_ABOVE_BYTES:
        out = GOLDENS / f"{name}.jsonl.gz"
        with out.open("wb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0, filename="") as gz:
            gz.write(data)
    else:
        out = GOLDENS / f"{name}.jsonl"
        out.write_bytes(data)
    return {
        "file": out.name,
        "records": len(lines),
        "uncompressed_bytes": len(data),
        "file_bytes": out.stat().st_size,
        "sha256_uncompressed": hashlib.sha256(data).hexdigest(),
    }


def main() -> int:
    manifest = {
        "usaddress": version("usaddress"),
        "python-crfsuite": version("python-crfsuite"),
        "parserator": version("parserator"),
        "python": sys.version.split()[0],
        "model_sha256": hashlib.sha256(Path(usaddress.MODEL_PATH).read_bytes()).hexdigest(),
        "corpora": {},
    }
    for name, rows in corpora():
        manifest["corpora"][name] = write(name, rows)
        info = manifest["corpora"][name]
        print(f"{name}: {info['records']} records, {info['file_bytes']} bytes ({info['file']})")
    (GOLDENS / "MANIFEST.json").write_text(json.dumps(manifest, indent=2) + "\n")

    private = os.environ.get("PARITY_PRIVATE")
    if private:
        out_dir = HERE / "private"
        out_dir.mkdir(exist_ok=True)
        lines = [
            dumps(record(s, src, m, lab))
            for s, src, m, lab in private_corpus(Path(private))
        ]
        (out_dir / "goldens.jsonl").write_text("\n".join(lines) + "\n", encoding="ascii")
        print(f"private: {len(lines)} records -> parity/private/goldens.jsonl")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
