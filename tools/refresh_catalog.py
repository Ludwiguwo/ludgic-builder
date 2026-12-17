"""Run `python tools/refresh_catalog.py` with Python 3.10+ to rebuild both assets.

Source: Scryfall Oracle Cards and Default Cards (https://scryfall.com/docs/api/bulk-data).
English names, card characteristics, Oracle and flavor text are Wizards of the Coast
material. EDHREC ranks from Scryfall determine browse order. No images are stored.
Prices are per-card estimates from Scryfall's Cardmarket (EUR) and TCGplayer (USD)
fields, not purchase offers. The date comes from the Default Cards snapshot.
"""

import gzip
import json
from decimal import Decimal
from pathlib import Path
from urllib.request import Request, urlopen

METADATA = "https://api.scryfall.com/bulk-data"
ASSETS = Path(__file__).resolve().parents[1] / "assets"


def fetch(url):
    request = Request(url, headers={
        "User-Agent": "LudgicBuilder/0.1 (offline catalog refresh)",
        "Accept": "application/json;q=0.9,*/*;q=0.8",
    })
    return urlopen(request, timeout=120)


def records(metadata):
    with fetch(metadata["jsonl_download_uri"]) as response, gzip.GzipFile(fileobj=response) as source:
        for line in source:
            yield json.loads(line)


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
    def sides(values):
        # Keep empty fields on double-sided cards so a back-face stat or cost
        # can never be displayed on the front (or vice versa).
        values = list(values)
        if "image_uris" in card:
            values = list(filter(None, values))
        return " // ".join(values) if any(values) else ""

    return {
        "name": card["name"],
        "mana_cost": sides(face["mana_cost"] for face in faces),
        "mana_value": card["cmc"],
        "characteristics": sides(map(characteristics, faces)),
        "type_line": card["type_line"],
        "text": "\n//\n".join(face["oracle_text"] or "No rules text." for face in faces),
        "colors": "".join(c for c in "WUBRG" if c in card["color_identity"]),
        "commander": eligible_commander(faces[0]),
    }


def paper_printing(card):
    # Memorabilia includes non-tournament printings such as Collector's Edition,
    # 30th Anniversary, display commanders, and World Championship replicas.
    return (
        card["lang"] == "en" and "paper" in card["games"]
        and not card["digital"] and not card["oversized"]
        and card["set_type"] != "memorabilia"
        and card["border_color"] in {"black", "white", "borderless"}
        and card["layout"] != "reversible_card"
    )


def quote(printing, currency):
    """Sort nonfoil before foil before missing, then by integer cents."""
    for rank, (finish, suffix) in enumerate((("nonfoil", ""), ("foil", "_foil"))):
        value = printing["prices"][currency + suffix]
        if value and finish in printing["finishes"]:
            cents = int(Decimal(value) * 100)
            if cents > 0:
                return rank, cents
    return 2, None


def image_details(printing):
    # Split, flip, and Adventure cards have multiple faces but a single scan.
    faces = [printing] if "image_uris" in printing else printing["card_faces"]
    uuid = printing["id"]
    for face, side in zip(faces, ("front", "back")):
        for size in ("small", "normal"):
            url = f"https://cards.scryfall.io/{size}/{side}/{uuid[0]}/{uuid[1]}/{uuid}.jpg"
            if face["image_uris"][size].partition("?")[0] != url:
                raise ValueError(f"Scryfall image path changed for {printing['name']}")
    flavors = [face.get("flavor_text", "") for face in printing.get("card_faces", [printing])]
    if len(faces) == 1:
        flavors = list(filter(None, flavors))
    return {
        "image_id": uuid,
        "artist": faces[0].get("artist") or printing.get("artist", ""),
        "back_artist": faces[1].get("artist") if len(faces) > 1 else None,
        "back_image_id": uuid if len(faces) == 2 else None,
        "set_code": printing["set"],
        "collector_number": printing["collector_number"],
        "flavor": "\n//\n".join(flavors) if any(flavors) else "",
    }


def add_printings(cards, printings):
    """Stream printings and keep independent minima for both markets and the scan."""
    prices = {}
    scans = {}
    for item in printings:
        key = item.get("oracle_id")
        if key not in cards or not paper_printing(item):
            continue
        eur, usd = quote(item, "eur"), quote(item, "usd")
        previous_eur, previous_usd = prices.get(key, (eur, usd))
        prices[key] = min(eur, previous_eur), min(usd, previous_usd)

        if item["image_status"] not in {"highres_scan", "lowres"}:
            continue
        # Prefer readable English art, then the best EUR printing among equal scans.
        score = (item["textless"], "flavor_name" in item, not item["highres_image"],
                 eur, usd, item["id"])
        if key not in scans or score < scans[key]:
            cards[key].update(image_details(item))
            scans[key] = score

    for key, (eur, usd) in prices.items():
        card = cards[key]
        if key not in scans:
            raise ValueError(f"No usable English scan for {card['name']}")
        card.update(eur_cents=eur[1], eur_foil=eur[0] == 1,
                    usd_cents=usd[1], usd_foil=usd[0] == 1)


def main():
    with fetch(METADATA) as response:
        metadata = {entry["type"]: entry for entry in json.load(response)["data"]}
    cards = {}
    ranks = {}
    for row in records(metadata["oracle_cards"]):
        if card := convert(row):
            cards[row["oracle_id"]] = card
            ranks[row["oracle_id"]] = row.get("edhrec_rank", float("inf"))

    snapshot = metadata["default_cards"]
    add_printings(cards, records(snapshot))
    # A digital-only Oracle variant has no qualifying paper printing.
    ordered = [cards[key] for key in sorted(cards, key=lambda k: (ranks[k], cards[k]["name"]))
               if "image_id" in cards[key]]
    if len(ordered) < 30_000 or len({card["name"] for card in ordered}) != len(ordered):
        raise ValueError("Incomplete or duplicate Oracle data. Existing catalog left untouched.")

    payload = json.dumps(ordered, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    compressed = gzip.compress(payload, compresslevel=9, mtime=0)
    (ASSETS / "catalog.json.gz").write_bytes(compressed)
    (ASSETS / "catalog.date").write_text(snapshot["updated_at"][:10], encoding="ascii")
    print(f"Scryfall {snapshot['updated_at']}: {len(ordered):,} cards, "
          f"{sum(c['commander'] for c in ordered):,} commanders, {len(compressed):,} bytes")
    for currency in ("eur", "usd"):
        unavailable = sum(c[currency + "_cents"] is None for c in ordered)
        foil = sum(c[currency + "_foil"] for c in ordered)
        print(f"{currency.upper()}: {foil} foil fallbacks, {unavailable} unknown")


if __name__ == "__main__":
    main()
