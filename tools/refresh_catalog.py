"""Rebuild the embedded catalog. Run `python tools/refresh_catalog.py` (Python 3.10+).

Source: Scryfall Oracle Cards (https://scryfall.com/docs/api/bulk-data).
English names, card characteristics, and Oracle text are Wizards of the Coast
material. EDHREC ranks from Scryfall determine browse order. No images are stored.
"""

import gzip
import json
from pathlib import Path
from urllib.request import Request, urlopen

METADATA = "https://api.scryfall.com/bulk-data/oracle-cards"
OUTPUT = Path(__file__).resolve().parents[1] / "assets" / "catalog.json.gz"


def fetch(url):
    request = Request(url, headers={
        "User-Agent": "LudgicBuilder/0.1 (offline catalog refresh)",
        "Accept": "application/json;q=0.9,*/*;q=0.8",
    })
    return urlopen(request, timeout=120)


def eligible_commander(face):
    # Rule 903.3 checks the front face. A Background alone cannot lead a deck.
    types = face["type_line"].split()
    if "can be your commander" in face["oracle_text"]:
        return True
    # Grist counts as a creature while outside the battlefield.
    if face["name"] == "Grist, the Hunger Tide":
        return True
    return "Legendary" in types and (
        "Creature" in types
        or (("Spacecraft" in types or "Vehicle" in types)
            and "power" in face and "toughness" in face)
    )


def characteristics(face):
    if "power" in face and "toughness" in face:
        return f"{face['power']}/{face['toughness']}"
    if "loyalty" in face:
        return "Loyalty " + face["loyalty"]
    if "defense" in face:
        return "Defense " + face["defense"]
    return ""


def convert(card):
    if card["legalities"]["commander"] != "legal":
        return None
    # Scryfall labels meld results legal, but only their parts can be sleeved.
    if card["layout"] == "meld" and any(
        part["component"] == "meld_result" and part["name"] == card["name"]
        for part in card["all_parts"]
    ):
        return None

    faces = card.get("card_faces", [card])
    return {
        "name": card["name"],
        "mana_cost": " // ".join(face["mana_cost"] for face in faces if face["mana_cost"]),
        "mana_value": card["cmc"],
        "characteristics": " // ".join(filter(None, map(characteristics, faces))),
        "type_line": card["type_line"],
        "text": "\n//\n".join(face["oracle_text"] for face in faces),
        "colors": "".join(c for c in "WUBRG" if c in card["color_identity"]),
        "commander": eligible_commander(faces[0]),
        "image_id": card["id"],
    }


def main():
    with fetch(METADATA) as response:
        metadata = json.load(response)
    with fetch(metadata["jsonl_download_uri"]) as response, gzip.GzipFile(fileobj=response) as source:
        ranked = []
        for line in source:
            obj = json.loads(line)
            if card := convert(obj):
                ranked.append((obj.get("edhrec_rank", float("inf")), card))
    cards = [card for _, card in sorted(ranked, key=lambda row: (row[0], row[1]["name"]))]
    if len(cards) < 30_000 or len({card["name"] for card in cards}) != len(cards):
        raise ValueError("Incomplete or duplicate Oracle data. Existing catalog left untouched.")

    payload = json.dumps(cards, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    compressed = gzip.compress(payload, compresslevel=9, mtime=0)
    OUTPUT.write_bytes(compressed)
    print(f"Scryfall {metadata['updated_at']}: {len(cards):,} cards, "
          f"{sum(card['commander'] for card in cards):,} commanders, {len(compressed):,} bytes")


if __name__ == "__main__":
    main()
