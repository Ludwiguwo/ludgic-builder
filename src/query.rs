//! Offline search. Compile the user's input once, then evaluate it against the
//! current prices, collection and deck without retaining a catalog snapshot.
use std::cell::OnceCell;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    catalog::{Card, Catalog},
    deck,
    pricing::{Currency, parse_budget},
};

pub const HELP: &[(&str, &str)] = &[
    ("t:creature mv<=3", "Creatures with mana value 3 or less"),
    ("n:\"Sol Ring\"", "A phrase in the card name"),
    (
        "o:\"draw a card\" -t:creature",
        "Rules text on noncreatures",
    ),
    (
        "(t:elf OR t:goblin) mv=2",
        "Either creature type, with mana value 2",
    ),
    (
        "is:commander id:wu",
        "Commanders playable in white-blue, including colorless",
    ),
    ("id=wu", "Exactly white and blue in the color identity"),
    ("is:land -is:basic", "Nonbasic lands"),
    (
        "role:ramp",
        "Mana ramp. Also try role:draw or role:interaction",
    ),
    ("price<=2.50", "At most 2.50 in the selected market"),
    ("eur<1 OR usd<1", "Under one euro or one dollar"),
    ("is:owned -in:deck", "Cards you own outside this deck"),
    ("owned>=2", "At least two copies in your collection"),
];

/// Keep ordinary searches on the catalog's ranked, pre-normalized index.
/// A few real names contain a colon, quotation marks or the word "or".
pub fn is_advanced(input: &str) -> bool {
    if input.contains(['<', '>', '=', '|', '(', ')'])
        || input.split_whitespace().any(|word| {
            word.starts_with(['-', '!']) || word.split_once(':').is_some_and(|(_, v)| !v.is_empty())
        })
    {
        return true;
    }
    (input.contains([':', '"'])
        || input
            .split_whitespace()
            .any(|w| w == "AND" || w.eq_ignore_ascii_case("or")))
        && Catalog::load().get(input).is_none()
}

#[derive(Debug)]
pub struct Query {
    // Each OR branch is a conjunction. Parentheses nest queries without
    // distributing terms, keeping the compiled form linear in the input.
    branches: Vec<Vec<Term>>,
}

#[derive(Debug)]
struct Term {
    negated: bool,
    test: Test,
}

#[derive(Debug)]
enum Test {
    Group(Query),
    Text(Field, String),
    Mana(Op, f32),
    Identity(Op, u8),
    ColorCount(Op, u8),
    Price(Option<Currency>, Op, u64),
    Priced(Option<Currency>, bool),
    Owned(Op, u32),
    InDeck(bool),
    Commander,
    Land,
    Basic,
    Legendary,
    DoubleFaced,
    Role(usize),
}

#[derive(Debug)]
enum Field {
    Any,
    Name,
    ExactName,
    Type,
    Oracle,
    Artist,
    Flavor,
    Set,
    Cost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Colon,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn compare<T: PartialOrd>(self, actual: T, wanted: T) -> bool {
        match self {
            Self::Colon | Self::Eq => actual == wanted,
            Self::Ne => actual != wanted,
            Self::Lt => actual < wanted,
            Self::Le => actual <= wanted,
            Self::Gt => actual > wanted,
            Self::Ge => actual >= wanted,
        }
    }

    fn identity(self, card: u8, wanted: u8) -> bool {
        match self {
            Self::Colon | Self::Le => card & wanted == card,
            Self::Lt => card != wanted && card & wanted == card,
            Self::Ge => card & wanted == wanted,
            Self::Gt => card != wanted && card & wanted == wanted,
            Self::Eq => card == wanted,
            Self::Ne => card != wanted,
        }
    }
}

impl Query {
    pub fn parse(input: &str) -> Result<Self, String> {
        Parser(input.trim()).group(0)
    }

    pub fn matches(&self, card: &Card, currency: Currency, owned: u32, in_deck: bool) -> bool {
        let roles = OnceCell::new();
        self.branches.iter().any(|branch| {
            branch.iter().all(|term| {
                let found = match &term.test {
                    Test::Group(group) => group.matches(card, currency, owned, in_deck),
                    Test::Text(field, value) => field.matches(card, value),
                    Test::Mana(op, value) => op.compare(card.mana_value, *value),
                    Test::Identity(op, mask) => {
                        color_mask(&card.colors).is_some_and(|colors| op.identity(colors, *mask))
                    }
                    Test::ColorCount(op, n) => op.compare(card.colors.len() as u8, *n),
                    Test::Price(market, op, cents) => market
                        .unwrap_or(currency)
                        .price(card)
                        .is_some_and(|price| op.compare(u64::from(price), *cents)),
                    Test::Priced(market, known) => {
                        market.unwrap_or(currency).price(card).is_some() == *known
                    }
                    Test::Owned(op, n) => op.compare(owned, *n),
                    Test::InDeck(yes) => in_deck == *yes,
                    Test::Commander => card.commander,
                    Test::Land => deck::is_land(card),
                    Test::Basic => deck::front_type(card).contains("Basic "),
                    Test::Legendary => deck::front_type(card).contains("Legendary "),
                    Test::DoubleFaced => card.back_image_id.is_some(),
                    Test::Role(index) => roles.get_or_init(|| card_roles(card))[*index],
                };
                found != term.negated
            })
        })
    }
}

// Reuse the deck's heuristics. The bundled Oracle texts fit on the stack,
// but future snapshots can contain longer cards.
fn card_roles(card: &Card) -> [bool; 3] {
    if deck::is_land(card) {
        return [false; 3];
    }
    let text = &card.text;
    let mut buffer = [0; 1024];
    let Some(bytes) = buffer.get_mut(..text.len()) else {
        return deck::roles(&text.to_ascii_lowercase());
    };
    bytes.copy_from_slice(text.as_bytes());
    bytes.make_ascii_lowercase();
    deck::roles(std::str::from_utf8(bytes).unwrap())
}

fn normalize(value: &str) -> String {
    if value.is_ascii() {
        return value.to_ascii_lowercase();
    }
    value
        .nfd()
        .filter(|&ch| !is_combining_mark(ch))
        .flat_map(char::to_lowercase)
        .map(|ch| match ch {
            '’' | '‘' => '\'',
            '꞉' => ':',
            _ => ch,
        })
        .collect()
}

fn contains(text: &str, value: &str) -> bool {
    let needle = value.as_bytes();
    text.as_bytes()
        .windows(needle.len())
        .any(|part| part[0].to_ascii_lowercase() == needle[0] && part.eq_ignore_ascii_case(needle))
        // Most non-ASCII Oracle text is just punctuation such as an em dash.
        // Only fold accents when there's a character that needs it.
        || (!text.is_ascii()
            && text.chars().any(|c| !c.is_ascii() && (c.is_alphabetic() || matches!(c, '’' | '‘' | '꞉')))
            && normalize(text).contains(value))
}

impl Field {
    fn matches(&self, card: &Card, value: &str) -> bool {
        let exact_name = |name: &str| {
            if name.is_ascii() {
                name.eq_ignore_ascii_case(value)
            } else {
                normalize(name) == value
            }
        };
        match self {
            Self::Any => {
                contains(&card.name, value)
                    || contains(&card.type_line, value)
                    || contains(&card.text, value)
            }
            Self::Name => contains(&card.name, value),
            Self::ExactName => {
                exact_name(&card.name)
                    || card
                        .name
                        .split_once(" // ")
                        .is_some_and(|(front, back)| exact_name(front) || exact_name(back))
            }
            // A Rat is a different creature type from a Pirate.
            Self::Type if !value.contains(' ') => card
                .type_line
                .split_ascii_whitespace()
                .any(|word| word.eq_ignore_ascii_case(value)),
            Self::Type => contains(&card.type_line, value),
            Self::Oracle => contains(&card.text, value),
            Self::Artist => {
                contains(&card.artist, value)
                    || card
                        .back_artist
                        .as_ref()
                        .is_some_and(|a| contains(a, value))
            }
            Self::Flavor => contains(&card.flavor, value),
            Self::Set => card.set_code.eq_ignore_ascii_case(value),
            Self::Cost => contains(&card.mana_cost, value),
        }
    }
}

fn color_mask(colors: &str) -> Option<u8> {
    colors.bytes().try_fold(0, |mask, c| {
        Some(
            mask | match c.to_ascii_lowercase() {
                b'w' => 1,
                b'u' => 2,
                b'b' => 4,
                b'r' => 8,
                b'g' => 16,
                _ => return None,
            },
        )
    })
}

fn identity(op: Op, value: &str) -> Result<Test, String> {
    if let Ok(n @ 0..=5) = value.parse::<u8>() {
        return Ok(Test::ColorCount(op, n));
    }
    let colors = match value {
        "c" | "colorless" | "colourless" => "",
        "white" => "w",
        "blue" => "u",
        "black" => "b",
        "red" => "r",
        "green" => "g",
        _ => value,
    };
    color_mask(colors)
        .map(|mask| Test::Identity(op, mask))
        .ok_or_else(|| {
            "Use W, U, B, R or G for color identity, or C for colorless. Try id:wu or id=wu.".into()
        })
}

fn flag(value: &str) -> Result<Test, String> {
    Ok(match value {
        "commander" | "leader" => Test::Commander,
        "land" => Test::Land,
        "basic" => Test::Basic,
        "legendary" => Test::Legendary,
        "dfc" | "doublefaced" => Test::DoubleFaced,
        "owned" | "collection" => Test::Owned(Op::Gt, 0),
        "deck" | "indeck" | "in-deck" => Test::InDeck(true),
        "priced" => Test::Priced(None, true),
        "unpriced" => Test::Priced(None, false),
        "colorless" => Test::ColorCount(Op::Eq, 0),
        "mono" | "monocolored" => Test::ColorCount(Op::Eq, 1),
        "multicolor" | "multicolored" => Test::ColorCount(Op::Gt, 1),
        _ => {
            return Err(format!(
                "Unknown filter “{value}”. Try is:commander, is:land, is:owned or in:deck."
            ));
        }
    })
}

fn filter(key: &str, op: Op, value: String) -> Result<Test, String> {
    let simple = matches!(op, Op::Colon | Op::Eq);
    let yes = matches!(value.as_str(), "yes" | "true");
    let no = matches!(value.as_str(), "no" | "false");
    Ok(match key {
        "mv" | "cmc" | "manavalue" => {
            let number = value
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() && value.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .ok_or("Mana value needs a number. Try mv<=3 or mv=0.")?;
            Test::Mana(op, number)
        }
        "id" | "ci" | "identity" | "color" | "c" => return identity(op, &value),
        "price" | "market" | "eur" | "usd" => {
            let market = match key {
                "eur" => Some(Currency::Eur),
                "usd" => Some(Currency::Usd),
                _ => None,
            };
            match value.as_str() {
                "unknown" | "missing" if simple => Test::Priced(market, false),
                "known" if simple => Test::Priced(market, true),
                _ => {
                    let cents = parse_budget(&value)
                        .ok()
                        .flatten()
                        .ok_or("Use a price with up to two decimals, like price<=2.50 or eur<1.")?;
                    Test::Price(market, op, cents)
                }
            }
        }
        "owned" if simple && (yes || no) => Test::Owned(if yes { Op::Gt } else { Op::Eq }, 0),
        "owned" | "qty" => Test::Owned(
            op,
            value
                .parse::<u32>()
                .map_err(|_| "Use a whole number of owned copies, like owned>=2 or owned=0.")?,
        ),
        _ if !simple => {
            return Err(format!(
                "Use {key}:word for a text filter. Add a minus sign to exclude it."
            ));
        }
        "is" | "not" | "in" => return flag(&value),
        "deck" | "indeck" => match value.as_str() {
            "yes" | "true" | "1" => Test::InDeck(true),
            "no" | "false" | "0" => Test::InDeck(false),
            _ => {
                return Err(
                    "Use in:deck for cards in this deck or -in:deck to exclude them.".into(),
                );
            }
        },
        "role" => match value.as_str() {
            "ramp" | "mana" | "mana ramp" => Test::Role(0),
            "draw" | "card draw" => Test::Role(1),
            "interaction" | "removal" => Test::Role(2),
            "land" => Test::Land,
            _ => return Err("Try role:ramp, role:draw or role:interaction.".into()),
        },
        _ => {
            let field = match key {
                "" => Field::Any,
                "!" => Field::ExactName,
                "n" | "name" if op == Op::Eq => Field::ExactName,
                "n" | "name" => Field::Name,
                "t" | "type" => Field::Type,
                "o" | "oracle" | "text" => Field::Oracle,
                "a" | "artist" => Field::Artist,
                "ft" | "flavor" => Field::Flavor,
                "s" | "set" | "e" => Field::Set,
                "m" | "mana" => Field::Cost,
                _ => {
                    return Err(format!(
                        "Unknown filter “{key}”. Try name:, type:, o: or mv<=3."
                    ));
                }
            };
            Test::Text(field, value)
        }
    })
}

/// Cursor always points at a UTF-8 boundary, with leading spaces removed.
struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn eat(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(prefix) {
            self.0 = rest.trim_start();
            true
        } else {
            false
        }
    }

    fn word(&mut self, word: &str) -> bool {
        if let Some((head, rest)) = self.0.split_at_checked(word.len())
            && head.eq_ignore_ascii_case(word)
            && (rest.is_empty()
                || rest.starts_with(['(', ')', '|'])
                || rest.starts_with(char::is_whitespace))
        {
            self.0 = rest.trim_start();
            return true;
        }
        false
    }

    fn group(&mut self, depth: usize) -> Result<Query, String> {
        if depth > 16 {
            return Err("Too many nested groups. Use fewer parentheses.".into());
        }
        let mut branches = Vec::new();
        let mut terms = Vec::new();
        let mut after_and = false;
        while !self.0.is_empty() && !self.0.starts_with(')') {
            let or = self.eat("||") || self.eat("|") || self.word("OR");
            if or || self.word("AND") {
                if terms.is_empty() || after_and {
                    return Err(
                        "Put a search on each side of OR or AND, like t:elf OR t:goblin.".into(),
                    );
                }
                if or {
                    branches.push(std::mem::take(&mut terms));
                }
                after_and = !or;
                continue;
            }

            let mut negated = self.eat("-");
            if negated && (self.0.is_empty() || self.0.starts_with(['-', ')', '|'])) {
                return Err("Put a filter after the minus sign, like -is:land.".into());
            }
            let test = if self.eat("(") {
                Test::Group(self.group(depth + 1)?)
            } else {
                if self.0.starts_with([':', '=', '<', '>']) {
                    return Err("Add a filter name first, like type:elf or mv<=3.".into());
                }
                let (key, op) = self.field();
                negated ^= key == "not";
                if self.word("OR") || self.word("AND") {
                    return Err("Add a value before OR or AND. To search for the word itself, put it in quotes.".into());
                }
                let value = self.value()?;
                if value.is_empty() {
                    return Err(if key.is_empty() {
                        "Enter a word or phrase between the quotes.".into()
                    } else {
                        format!("Add a value after “{key}”. Put phrases in double quotes.")
                    });
                }
                filter(&key, op, value)?
            };
            terms.push(Term { negated, test });
            after_and = false;
        }
        if after_and || (terms.is_empty() && !branches.is_empty()) {
            return Err("Add a search after OR or AND, or remove the extra operator.".into());
        }
        if depth > 0 {
            if !self.eat(")") {
                return Err("Add a closing parenthesis ) to finish the group.".into());
            }
            if terms.is_empty() {
                return Err(
                    "Put a search inside the parentheses, like (t:elf OR t:goblin).".into(),
                );
            }
        } else if !self.0.is_empty() {
            return Err("Remove the extra closing parenthesis ).".into());
        }
        branches.push(terms);
        // Cheap filters can spare a full scan of the rules text.
        for branch in &mut branches {
            branch.sort_by_key(|term| {
                matches!(term.test, Test::Text(..) | Test::Group(_) | Test::Role(_))
            });
        }
        Ok(Query { branches })
    }

    fn field(&mut self) -> (String, Op) {
        if self.eat("!") {
            return ("!".into(), Op::Eq);
        }
        let len = self.0.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (key, rest) = self.0.split_at(len);
        let mut tail = Parser(rest.trim_start());
        for (symbol, op) in [
            (":", Op::Colon),
            ("!=", Op::Ne),
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("=", Op::Eq),
            ("<", Op::Lt),
            (">", Op::Gt),
        ] {
            if tail.eat(symbol) {
                self.0 = tail.0;
                return (key.to_ascii_lowercase(), op);
            }
        }
        (String::new(), Op::Colon)
    }

    fn value(&mut self) -> Result<String, String> {
        if let Some(rest) = self.0.strip_prefix('"') {
            let mut value = String::new();
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => {
                        if let Some(next) = chars.as_str().chars().next()
                            && !next.is_whitespace()
                            && !matches!(next, ')' | '|')
                        {
                            return Err(
                                "Leave a space after the closing quote before the next filter."
                                    .into(),
                            );
                        }
                        self.0 = chars.as_str().trim_start();
                        return Ok(normalize(value.trim()));
                    }
                    '\\' if chars.as_str().starts_with(['"', '\\']) => {
                        value.push(chars.next().unwrap())
                    }
                    _ => value.push(c),
                }
            }
            return Err("Close the double quote at the end of the phrase.".into());
        }
        let end = self
            .0
            .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '|'))
            .unwrap_or(self.0.len());
        let (value, rest) = self.0.split_at(end);
        self.0 = rest.trim_start();
        if value.contains('"') {
            return Err("Wrap the whole phrase in double quotes, like o:\"draw a card\".".into());
        }
        Ok(normalize(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, name: &str) -> bool {
        let catalog = Catalog::load();
        let card = catalog.get(name).unwrap();
        Query::parse(query)
            .unwrap()
            .matches(card, Currency::Eur, 0, false)
    }

    #[test]
    fn plain_search_keeps_ranking_even_for_names_that_look_like_queries() {
        let catalog = Catalog::load();
        for card in catalog.cards() {
            assert!(!is_advanced(&card.name), "{}", card.name);
        }
        for simple in [
            "",
            "  ",
            "eowyn",
            "artifact creature",
            "draw three cards",
            "Fire // Ice",
        ] {
            assert!(!is_advanced(simple), "{simple}");
        }
        for advanced in [
            "-land",
            "\"mana value\"",
            "elf OR goblin",
            "mv >= 2",
            "typo:dragon",
        ] {
            assert!(is_advanced(advanced), "{advanced}");
        }
        for &(example, _) in HELP {
            assert!(is_advanced(example), "{example}");
            let query = Query::parse(example).unwrap();
            assert!(
                catalog
                    .cards()
                    .iter()
                    .any(|c| query.matches(c, Currency::Eur, 2, false)),
                "{example}"
            );
        }
    }

    #[test]
    fn fields_phrases_and_exact_names_match_both_faces() {
        assert!(matches(
            r#"nazgul T:Wraith o:"the ring tempts you""#,
            "Nazgûl"
        ));
        assert!(matches(r#""draw three cards" type:sorcery"#, "Harmonize"));
        assert!(!matches(r#"o:"draw cards""#, "Harmonize"));
        assert!(matches(
            r#"name:"god of lies" oracle:"exile all graveyards""#,
            "Valki, God of Lies"
        ));
        assert!(matches(
            r#"!"Tibalt, Cosmic Impostor" is:dfc"#,
            "Valki, God of Lies"
        ));
        assert!(matches(
            r#"n="Henzie \"Toolbox\" Torre""#,
            "Henzie \"Toolbox\" Torre"
        ));
        assert!(!matches("name=Sol", "Sol Ring"));
        assert!(matches(r#"n:sol o:"{T}: Add" -t:creature"#, "Sol Ring"));
        assert!(matches("o:nazgul", "Nazgûl"));
        assert!(matches("t:rat", "Pack Rat"));
        assert!(!matches("t:rat", "Fathom Fleet Captain"));
    }

    #[test]
    fn and_binds_more_tightly_than_or_and_groups_can_be_negated() {
        let query = "t:artifact OR t:creature mv<=1";
        assert!(matches(query, "Arcane Signet"));
        assert!(!matches(
            "(t:artifact OR t:creature) mv<=1",
            "Arcane Signet"
        ));
        assert!(matches(
            "-(t:artifact | is:land) AND (cmc=1 or cmc>3)",
            "Birds of Paradise"
        ));
        assert!(matches("mv >= 1 mv < 2 mv!=0", "Sol Ring"));
        assert!(!matches("mv>1", "Sol Ring"));
    }

    #[test]
    fn identity_uses_inclusion_not_color_order_or_mana_symbols() {
        let valki = "Valki, God of Lies";
        assert!(matches("is:commander id:ubr ci=rb id>=b", valki));
        assert!(!matches("id:b", valki));
        assert!(!matches("id=ubr", valki));
        assert!(matches("id:green id=c", "Sol Ring"));
        assert!(!matches("id=g", "Sol Ring"));
        assert!(matches("id=5 id=wubrg", "Kenrith, the Returned King"));
    }

    #[test]
    fn land_and_role_checks_agree_with_the_deck_editor() {
        assert!(matches("is:land is:basic -role:ramp", "Island"));
        assert!(matches("is:land -is:basic", "Westvale Abbey"));
        assert!(matches("t:land -is:land", "Sea Gate Restoration"));
        assert!(matches("role:ramp", "Cultivate"));
        assert!(matches("role:interaction", "Counterspell"));
        assert!(matches("role:draw", "Harmonize"));
        assert!(matches("role:ramp OR role:draw", "Harmonize"));
    }

    #[test]
    fn prices_are_in_cents_and_the_selected_market_stays_dynamic() {
        let mut card = Catalog::load().get("Sol Ring").unwrap().clone();
        card.eur_cents = Some(129);
        card.usd_cents = Some(130);
        let query = Query::parse("eur=1.29 usd>=1,3 price<1.30").unwrap();
        assert!(query.matches(&card, Currency::Eur, 0, false));
        assert!(!query.matches(&card, Currency::Usd, 0, false));
        card.eur_cents = None;
        for filter in ["price<2", "eur=0", "eur!=1", "is:priced"] {
            assert!(
                !Query::parse(filter)
                    .unwrap()
                    .matches(&card, Currency::Eur, 0, false)
            );
        }
        assert!(Query::parse("eur:unknown usd:known").unwrap().matches(
            &card,
            Currency::Usd,
            0,
            false
        ));
    }

    #[test]
    fn collection_and_current_deck_are_independent() {
        let catalog = Catalog::load();
        let card = catalog.get("Sol Ring").unwrap();
        let q = Query::parse("is:owned owned>=2 -in:deck").unwrap();
        assert!(!q.matches(card, Currency::Eur, 1, false));
        assert!(q.matches(card, Currency::Eur, 2, false));
        assert!(!q.matches(card, Currency::Eur, 2, true));
        assert!(
            Query::parse("is:indeck owned=0")
                .unwrap()
                .matches(card, Currency::Usd, 0, true)
        );
    }

    #[test]
    fn errors_identify_missing_or_invalid_input() {
        for input in [
            "t:",
            ":card",
            "t: OR t:land",
            "name:\"sol\"oops",
            "o:\"unfinished",
            "name:\"\"",
            "unknown:card",
            "mv>lots",
            "mv=NaN",
            "price<=1.999",
            "usd=0.1.2",
            "id:uz",
            "is:cat",
            "role:magic",
            "owned=-1",
            "owned>1.5",
            "-",
            "OR t:land",
            "is:land OR",
            "a OR OR b",
            "()",
            "(t:elf",
            "t:elf)",
        ] {
            assert!(!Query::parse(input).unwrap_err().is_empty(), "{input}");
        }
        assert!(Query::parse(&"(".repeat(10_000)).is_err());
    }
}
