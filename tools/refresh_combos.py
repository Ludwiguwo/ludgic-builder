"""Build the offline Commander Spellbook index with Python 3.10+.

Run python tools/refresh_combos.py [path/to/variants.json.gz] after refreshing
the card catalog. Without a local export, fetch the single recommended bulk
file. No account, website crawl, requests per variant or user deck uploads.

Bulk API and attribution: https://backend.commanderspellbook.com/schema/swagger/
Terms: https://commanderspellbook.com/terms/
The separately maintained assets/combos-game-changers.json follows the five
category tables in the dated Wizards article linked inside that file. Check
https://magic.wizards.com/en/formats/commander for updates to those tables.
"""

import argparse
import gzip
import json
import re
from io import BytesIO
from pathlib import Path
from urllib.request import Request, urlopen

ASSETS = Path(__file__).resolve().parents[1] / "assets"
BULK = "https://json.commanderspellbook.com/variants.json.gz"
ZONES = {
    "B": "Battlefield", "C": "Command zone", "E": "Exile",
    "G": "Graveyard", "H": "Hand", "L": "Library",
}


def export_records(source):
    # The uncompressed document is about a gigabyte. Read the metadata and
    # then one variant at a time, leaving the trailing alias array unused.
    decoder = json.JSONDecoder()
    chunk = 256 * 1024
    data = source.read(chunk)
    header = re.search(r'"variants"\s*:\s*\[', data)
    if not header:
        raise ValueError("Missing variants array in Spellbook export")
    metadata = json.loads(data[:header.start()].rstrip().removesuffix(",") + "}")
    yield metadata["timestamp"][:10]
    pos = header.end()
    separator = re.compile(r"[\s,]*")
    while True:
        pos = separator.match(data, pos).end()
        if data.startswith("]", pos):
            return
        try:
            record, pos = decoder.raw_decode(data, pos)
        except json.JSONDecodeError:
            # A record may span a chunk boundary. Fail on malformed data
            # instead of accumulating the rest of the entire export.
            more = source.read(chunk)
            if not more or len(data) - pos > 4 * chunk:
                raise
            data = data[pos:] + more
            pos = 0
            continue
        yield record


def piece(used):
    zones = used["zoneLocations"]
    state = " or ".join(ZONES[z] for z in zones)
    if used["usedFace"]:
        state += f" · Face {used['usedFace']}"
    for location in ("battlefield", "exile", "graveyard", "library"):
        if detail := used[location + "CardState"].strip():
            state += " · " + detail
    return used["card"]["name"], state, used["mustBeCommander"] or zones == ["C"]


def build(records):
    date = next(records)
    with gzip.open(ASSETS / "catalog.json.gz") as source:
        cards = {c["name"]: c["commander"] for c in json.load(source)}
    pieces, results, combos = {}, {}, []
    for row in records:
        # Only published, working, exact card sets. A template would be an
        # additional, unresolved requirement even when all named cards match.
        if (row["status"] != "OK" or not row["legalities"]["commander"]
                or row["spoiler"] or row["requires"] or not row["produces"]
                or len(row["uses"]) < 2
                or any(c["quantity"] != 1 for c in row["uses"])):
            continue
        uses = [piece(c) for c in row["uses"]]
        if (len({name for name, _, _ in uses}) != len(uses)
                or sum(leader for _, _, leader in uses) > 1
                or any(name not in cards or (leader and not cards[name])
                       for name, _, leader in uses)):
            continue
        if not re.fullmatch(r"[0-9]+(?:-[0-9]+)+", row["id"]):
            raise ValueError(f"Unexpected combo ID {row['id']}")
        # Put standalone results first in the compact list, retain all results
        # in the detail view. Keep additional conditions separate from zones.
        features = sorted(row["produces"], key=lambda f: f["feature"]["status"] != "S")
        result = " · ".join(f["feature"]["name"] if f["quantity"] == 1
                            else f"{f['quantity']}× {f['feature']['name']}" for f in features)
        if not result:
            raise ValueError(f"Missing result for {row['id']}")
        combo = {
            "id": row["id"],
            "uses": [pieces.setdefault(p, len(pieces)) for p in uses],
            "result": results.setdefault(result, len(results)),
            "mana": row["manaNeeded"],
            "needs": "\n".join(filter(None, (row["notablePrerequisites"],
                                             row["easyPrerequisites"], row["notes"]))),
        }
        combos.append((row["popularity"] or 0, combo))
    if not combos:
        raise ValueError("No matching Spellbook variants")
    combos.sort(key=lambda pair: (-pair[0], pair[1]["id"]))
    return {
        "date": date,
        "pieces": [dict(name=name, setup=setup, leader=leader)
                   for name, setup, leader in pieces],
        "results": list(results),
        "combos": [combo for _, combo in combos],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, nargs="?")
    args = parser.parse_args()
    if args.export:
        data = args.export.read_bytes()
    else:
        request = Request(BULK, headers={"User-Agent": "LudgicBuilder/0.1 (offline combo refresh)"})
        with urlopen(request, timeout=120) as response:
            data = response.read()
    with gzip.open(BytesIO(data), "rt", encoding="utf-8") as source:
        book = build(export_records(source))
    encoded = json.dumps(book, ensure_ascii=False, separators=(",", ":")).encode()
    output = ASSETS / "combos.json.gz"
    output.write_bytes(gzip.compress(encoded, compresslevel=9, mtime=0))
    print(f"{book['date']} · {len(book['combos']):,} combos · {output.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
