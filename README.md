# Ludgic Builder

A native Commander deck builder for Windows, Linux and macOS, built with Rust and [GPUI](https://gpui.rs). Generate a 100-card deck from a budget, build around a favorite commander, or start with one of 18 complete lists. Browse real card scans, read Oracle text and plan purchases in EUR or USD. Search, prices, suggestions, deck checks and saving work offline.

![Ludgic Builder showing the featured commander and recommended decks](docs/discover.jpg)

**New here?** Try a guided starter, [build with your collection](#use-the-cards-you-own) or [play a few turns](#practice-and-analyze). The [feature review](docs/feature-review.md) compares common deck-building workflows and explains the current limits.

## Find a starter deck

Open **Discover → Starter decks** and choose EUR or USD. Enter what you want to spend on all 100 cards, or leave the budget blank. Pick a playstyle such as **Flying** or **Big creatures**. Open a deck for an opening-hand guide, a play tip and the complete list. **Build this deck** saves your chosen list and budget.

![Six starters at €8 or less, with adapted lists marked as budget versions](docs/starters.jpg)

The six original [starter lists](assets/starters) cost an estimated €6.90–€9.85 or $9.90–$15.75 each in the December 17 snapshot, including basic lands. These are singles estimates, excluding delivery and taxes. Live prices can change.

The finder shows original decks first, cheapest first within each group. **Budget version** means cheaper cards were substituted or the list was rebuilt around the same commander to fit your limit. Only complete, fully priced results appear. Review the cards before buying, especially if a tight budget changed the strategy.

## Explore the competitive meta

**Discover → cEDH meta** includes six first-place multiplayer Commander lists from November 28 through December 13, 2026. Each preview shows the pilot, placement, event date and a link to the published result. These are dated tournament snapshots. Prices update separately. Some lists contain expensive cards.

![Sisay Breach with tournament result, deck list and estimated price](docs/meta.jpg)

The original tournament results and deck lists are available on Drawstep Daily for [Sisay](https://drawstepdaily.com/cedh-deck.php?id=94975), [Tasigur](https://drawstepdaily.com/cedh-deck.php?id=95915), [Tayam](https://drawstepdaily.com/cedh-deck.php?id=96044), [Talion](https://drawstepdaily.com/cedh-deck.php?id=95628), [Kinnan](https://drawstepdaily.com/cedh-deck.php?id=92608) and [Rocco](https://drawstepdaily.com/cedh-deck.php?id=88975).

## Use the cards you own

1. Open **Collection** from **Card library** or **My decks**. Search and adjust quantities with **+** and **−**. Hold Shift to change ten at a time.
2. To import in bulk, copy a list or CSV with card names and quantities, then choose **Import from clipboard**. Review skipped rows. **Add copies** adds to your counts. **Set counts** replaces just the names in the import. You can export your inventory as CSV.
3. In **Discover → From collection**, compare the 18 bundled decks by estimated cost to finish. Set a limit for missing cards or narrow the results by color. **Copy missing** copies just the singles you need.
4. For a saved deck, open **Deck tools → Shopping list**. Each deck uses your available copies independently. Names are pooled across printings, and adding a card to a deck does not reserve it.

![Decks ranked by cost to finish from a sample collection](docs/collection.jpg)

## Generate a deck

1. Select **Generate deck** and choose EUR or USD. **Whole deck** limits the value of all 100 cards. **Missing cards** limits the cost of the copies you still need, including your commander and individual basic lands. Enter zero to try building entirely from your collection.
2. Keep **Automatic** to let Ludgic choose a commander, or select **Choose commander** and search by name.
3. Select **Generate deck** to review all 100 cards. Select a card for its scan, rules and prices. **Try another** requests a different automatic commander. **Back** lets you change your choices.
4. Choose **Save deck** to keep an editable copy. For a deck in progress, **Finish deck** preserves the cards you already chose. **Apply to deck** accepts the preview and **Undo** restores the draft.

![A Trelasarra list with 31 owned cards and 69 more to buy for €7.31 under an €8 purchase limit](docs/generate.jpg)

The generator reserves money for every open slot, including lands. It aims for 37 lands and balances colored mana, mana curve, acceleration, card draw, interaction and commander synergies. It only returns fully priced decks that pass the app's single-commander checks and fit your limit. For a very tight budget, try a less expensive commander or a different market. Generation uses heuristics, so review the strategy and mana sources before buying.

## Browse the card library

Open **Card library** and switch between **Gallery** for scans and **Details** for rules text previews. Search by English name, type or rules text and filter by color identity or commander eligibility. Select a card to read its full Oracle text, see flavor text when available and compare prices. **Show back** flips both the scan and the description on double-faced cards.

![Sol Ring with a paper scan, rules text and prices in both markets](docs/card.jpg)

Open **Filters** in the library or deck editor to try searches. Spaces combine conditions. Use `OR` for alternatives and a leading minus sign for exclusions.

| Search | Matches |
| --- | --- |
| `t:elf mv<=2 eur<1` | Elves with mana value up to two, under €1 |
| `is:owned -in:deck` | Cards in your collection outside the current deck |
| `o:"draw a card" -t:creature` | Noncreatures with that phrase in their rules text |
| `(role:ramp OR role:draw) price<=2` | Ramp or draw costing up to two in the active market |

## Build a deck

1. Open **Discover** and choose **View deck** to inspect a list. **Build this deck** saves an editable copy. You can also start with **New deck**, name it and choose a commander.
2. Open **Cards** and search English card names, types or rules text. Results respect your commander's color identity. Select a card name to see its details, or use **+** to add it.
3. **Suggestions** explains each pick. At 100 cards, use **Swap** to replace a card. **Undo** restores the previous list in one step.
4. **Analysis** shows the mana curve, land count, average mana value and validation issues. The curve includes the commander and excludes lands.
5. Find saved decks under **My decks**. Use **Copy list** to export or **Import from clipboard** to bring in a list.

Use **Deck tools → Notes & maybeboard** to write a primer, tag your cards and save possible additions. Adding a card promotes it from the maybeboard. Select **By type** to cycle through groupings including mana value, price, color, first tag and ownership.

Under **Versions & compare**, save a named snapshot before changing the list. Compare commanders, quantities, mana curves and current prices against a snapshot or another saved deck. Restoring a snapshot replaces the commander and main deck. It keeps notes, tags, budget and history. You can undo the restore or duplicate a deck for a separate experiment.

## Practice and analyze

**Playtest** deals seven cards from the main deck. Try a free multiplayer mulligan, then put one more card back for each additional mulligan. Play manually across six zones, draw, tap cards, track life or undo a move. Practice leaves the saved list intact. The table does not enforce spell effects or combat.

![A solo opening hand with card details, game zones and turn controls](docs/playtest.jpg)

**Analysis → Overview** shows the mana curve and estimates role coverage. **Mana** compares color requirements and potential land sources. Select a role, a color or your own group in **Draw odds** to calculate probabilities without replacement. Turn presets assume seven opening cards and one draw per turn. **Checks** lists deck construction issues.

![Exact probabilities for drawing lands from the current main deck](docs/analysis.jpg)

**Deck tools → Combos** scans 122,361 fully named combinations from [Commander Spellbook](https://commanderspellbook.com/find-my-combos/). Inspect combos in your list or see which single card would complete one, what it costs and which prerequisites apply. **View steps** opens the original instructions. Generic card templates are excluded. The 59 Game Changers follow [Wizards’ December 14 update](https://magic.wizards.com/en/news/announcements/commander-brackets-beta-update-december-14-2026). Use these as discussion prompts when choosing a table. Ludgic does not assign a bracket.

![One-card-away combos, setup and cost of the missing piece](docs/combos.jpg)

## Set a budget

Enter a limit when creating a deck or choose **Set budget** in the editor. Choose **EUR** for Cardmarket or **USD** for TCGplayer. Switching markets keeps the numeric budget and looks up independent prices in the selected market. Leave the field blank for no limit.

- Select **Whole deck** to count every copy or **Missing cards** to subtract your collection. **Edit budget** shows the biggest expenses first. Unpriced copies are counted separately and the subtotal only includes known prices.
- With a whole-deck limit, **Within budget** narrows card search to affordable additions or swaps. **Suggestions** favors cards that leave room for the remaining slots. You can still add a card manually if it would put you over budget.
- When a deck is over its whole-deck limit, **Fit budget** previews cheaper replacements while keeping the commander and land count. Compare the before and after totals, then choose **Apply swaps** to change the deck. **Undo** reverses the whole batch. The planner can change the deck's strategy and mana sources. Review each trade, especially for multicolor decks.
- A very low budget can be impossible to reach. The planner estimates savings from priced cards only and reports any remaining overage. It may miss other combinations that would fit.

![Budget preview for Reign of Fire showing each proposed swap and the estimated savings](docs/budget.jpg)

### How prices work

Ludgic checks [Scryfall bulk data](https://scryfall.com/docs/api/bulk-data) at launch and every six hours while open. **Check now** in the generator or budget dialog requests an immediate check. A newer daily file downloads in the background (about 56 MB as of December 2026). This request sends no deck information. The app validates both markets, stores the latest prices locally and recalculates estimates and suggestions. A price change invalidates pending generated decks and swap plans for review. Saved card lists stay intact.

If an update fails, Ludgic keeps the last usable prices and retries after 30 minutes. Offline first launches use the included December 17, 2026 prices. The price date is visible in the generator, budget dialog and card details. New cards, rules text and changes to legality require an updated catalog.

Each estimate uses the lowest available nonfoil price among eligible English paper printings in that market, with a labeled foil fallback. The scan may depict a different printing. Actual prices depend on condition, stock and seller. Shipping and taxes are excluded.

## Recommended decks

| Deck | Commander | Strategy |
| --- | --- | --- |
| [Reign of Fire](assets/decks/ur-dragon.txt) | The Ur-Dragon | Dragons |
| [Rising Tides](assets/decks/aesi.txt) | Aesi, Tyrant of Gyre Strait | Landfall |
| [Midnight Harvest](assets/decks/wilhelt.txt) | Wilhelt, the Rotcleaver | Zombies |
| [Wings of Dawn](assets/decks/feather.txt) | Feather, the Redeemed | Spellslinger |
| [Thornwood Court](assets/decks/lathril.txt) | Lathril, Blade of the Elves | Elves |
| [Last Rites](assets/decks/teysa.txt) | Teysa Karlov | Aristocrats |

Each linked file contains the 99 cards outside the command zone. The app supplies the commander. Suggestions combine those lists with up to 4,000 highly ranked candidates that meet the active price criteria in the bundled catalog, looking for creature types and mechanics that fit your commander and gaps in mana, card draw and interaction.

### Clipboard format

Use one card per line. A **Commander** heading identifies the leader. A list without a marked commander can contain up to 99 cards, and you can choose a commander after import.

```text
Commander
1 Aesi, Tyrant of Gyre Strait

Deck
1 Sol Ring
1 Cultivate
8 Forest
8 Island
```

## Motion

Open the gear menu to choose **System**, **Full** or **Reduced**. System follows the available Windows, macOS or GNOME setting. Full enables short transitions for navigation, previews, card flips and budget changes. Reduced skips the transitions. The app saves the choice separately from your decks.

## Run locally

See [build instructions and CI downloads](docs/build.md) for platform prerequisites. With the Rust toolchain and native dependencies installed, run the following from the project directory.

```sh
cargo run --release --locked
```

The [Build workflow](.github/workflows/build.yml) tests and packages a Windows x64 EXE, Linux x86-64 AppImage and macOS Apple silicon DMG as Actions artifacts. The macOS bundle is ad hoc signed and has no Apple notarization.

## Rules and data

- The embedded December 17, 2026 catalog contains 32,646 Commander-legal English paper cards and 3,734 solo commander candidates. Legality reflects the snapshot. Check the current [Commander rules](https://magic.wizards.com/en/formats/commander) for changes.
- Checks cover one commander, 100 cards, printed color identity, singleton limits and common copy exceptions. Paired commanders and selectable identity colors are unsupported. Commanders with Rulebreaker or color-choice text get a manual review warning.
- Decks, notes and snapshots autosave in `decks.json`. Inventory is stored separately in `collection.json`. Both files live in the platform's local app data directory. No account is needed. The app requests visible card scans from Scryfall using the printing ID. First views require internet access. Previously viewed images can load offline from a bounded local cache. Deck lists stay on the device.
- Card records come from [Scryfall Oracle Cards and Default Cards](https://scryfall.com/docs/api/bulk-data), including popularity rankings from [EDHREC](https://edhrec.com/). To rebuild the bundled catalog and its offline starting prices, run `python tools/refresh_catalog.py` with Python 3.10 or later. Refresh covers with `python tools/refresh_covers.py`, then run `cargo test --locked` and rebuild.
- Rebuild the offline combo index with `python tools/refresh_combos.py` after refreshing the catalog. See the [Commander Spellbook API](https://backend.commanderspellbook.com/schema/swagger/) and [terms](https://commanderspellbook.com/terms/).
- Deck covers use [Scryfall art crops](https://scryfall.com/docs/api/images) for the commander’s actual printing. The 18 featured illustrations are bundled for offline use. Saved decks load the matching artwork on demand. See the [printing and artist credits](assets/art/manifest.rs) or open a card in the app. The display typeface is [Spectral](assets/fonts/OFL.txt). Interface icons include Lucide icons through GPUI Component.

Ludgic Builder is unofficial fan content under the [Wizards Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy). Wizards of the Coast does not sponsor or endorse this project. Magic card text, names and card images are property of Wizards of the Coast. © Wizards of the Coast LLC.
