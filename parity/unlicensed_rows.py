"""Find the rows of training/labeled.xml that match data with no license stated upstream.

    cd parity && uv run python unlicensed_rows.py

models/MODELS.md records that some rows of `labeled.xml` also appear in files that
usaddress built from OpenStreetMap (ODbL) and OpenAddresses (Linn County, IA) data.
This script finds them the same way: the three upstream files, at the pinned commit,
and a comparison of the strings after lowercasing and removing everything that is not a
letter or a digit. A match is evidence, not proof, of where a row came from.

The upstream files (about 35 MB) are downloaded into work/upstream_training/ and
checked against the sizes below.
"""

from __future__ import annotations

import html
import re
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRAINING = HERE.parent / "training" / "labeled.xml"
DOWNLOADS = HERE / "work" / "upstream_training"
COMMIT = "aa7699b53a0843fc443f9e87285b88cbd9eaf50a"
URL = f"https://raw.githubusercontent.com/datamade/usaddress/{COMMIT}/training/"

# file name: (size in bytes at that commit, group)
SOURCES = {
    "synthetic_clean_osm_data.xml": (3539019, "OSM, clean"),
    "synthetic_osm_data_xml.xml": (3537621, "OSM"),
    "openaddress_us_ia_linn.xml": (28363875, "OpenAddresses, Linn County IA"),
}


def normalize(text: str) -> str:
    return "".join(c for c in text.lower() if c.isalnum())


def strings(path: Path) -> list[str]:
    """The text of every row, with what is between the tokens.

    Read with patterns, not an XML parser: the upstream synthetic files are not all
    well-formed XML (a bare `<` in an address).
    """
    text = path.read_text(encoding="utf-8")
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    rows = re.findall(r"<AddressString>(.*?)</AddressString>", text, flags=re.S)
    return [html.unescape(re.sub(r"</?[A-Za-z][^<>]*>", "", row)) for row in rows]


def download(name: str, size: int) -> Path:
    DOWNLOADS.mkdir(parents=True, exist_ok=True)
    path = DOWNLOADS / name
    if not path.exists() or path.stat().st_size != size:
        with urllib.request.urlopen(URL + name) as response:
            path.write_bytes(response.read())
    if path.stat().st_size != size:
        raise SystemExit(f"{name}: unexpected size {path.stat().st_size}, not {size}")
    return path


def matches() -> dict[str, set[int]]:
    """group -> indexes (0-based) of the matching rows of labeled.xml."""
    rows = [normalize(s) for s in strings(TRAINING)]
    found = {}
    for name, (size, group) in SOURCES.items():
        source = {normalize(s) for s in strings(download(name, size))}
        found[group] = {i for i, row in enumerate(rows) if row in source}
    return found


def main() -> int:
    found = matches()
    for group, indexes in found.items():
        print(f"{group}: {len(indexes)} rows")
    print(f"together: {len(set().union(*found.values()))} of {len(strings(TRAINING))} rows")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
