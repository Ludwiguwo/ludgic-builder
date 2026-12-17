//! A manual practice table. Card indices distinguish physical copies, even
//! when the commander and a main-deck card have the same name.
use rand::seq::SliceRandom;
use std::collections::{BTreeSet, VecDeque};

pub const HAND_SIZE: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Hand,
    Table,
    Graveyard,
    Exile,
    Command,
    Library,
}

impl Zone {
    pub const ALL: [Self; 6] = [
        Self::Hand,
        Self::Table,
        Self::Graveyard,
        Self::Exile,
        Self::Command,
        Self::Library,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Opening(usize),
    Bottom(usize),
    Playing,
}

#[derive(Clone, Copy)]
pub enum Action {
    View(Zone),
    Select(usize),
    Mulligan,
    Keep,
    Bottom,
    Move(Zone),
    Draw,
    Advance,
    Tap,
    Shuffle,
    Life(i32),
    Undo,
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    // The top of the library is always position zero.
    zones: [Vec<usize>; Zone::ALL.len()],
    pub focus: Zone,
    pub index: usize,
    pub phase: Phase,
    pub tapped: BTreeSet<usize>,
    pub turn: u32,
    pub life: i32,
}

impl Board {
    fn deal(library_size: usize, commander: Option<usize>) -> Self {
        let mut table = Self {
            zones: Default::default(),
            focus: Zone::Hand,
            index: 0,
            phase: Phase::Opening(0),
            tapped: BTreeSet::new(),
            turn: 0,
            life: 40,
        };
        table.zone_mut(Zone::Command).extend(commander);
        table.zone_mut(Zone::Library).extend(0..library_size);
        table.deal_seven();
        table
    }

    pub fn zone(&self, zone: Zone) -> &[usize] {
        &self.zones[zone as usize]
    }

    fn zone_mut(&mut self, zone: Zone) -> &mut Vec<usize> {
        &mut self.zones[zone as usize]
    }

    pub fn selected(&self) -> Option<usize> {
        self.zone(self.focus).get(self.index).copied()
    }

    fn deal_seven(&mut self) {
        let hand = std::mem::take(self.zone_mut(Zone::Hand));
        let library = self.zone_mut(Zone::Library);
        library.extend(hand);
        library.shuffle(&mut rand::rng());
        let next: Vec<_> = library.drain(..HAND_SIZE).collect();
        *self.zone_mut(Zone::Hand) = next;
        self.focus = Zone::Hand;
        self.index = 0;
    }

    fn draw(&mut self) {
        if !self.zone(Zone::Library).is_empty() {
            let card = self.zone_mut(Zone::Library).remove(0);
            self.focus = Zone::Hand;
            self.index = self.zone(Zone::Hand).len();
            self.zone_mut(Zone::Hand).push(card);
        }
    }

    // Only the actual commander is eligible for the command zone.
    fn transfer(&mut self, destination: Zone, bottom: bool, commander: Option<usize>) {
        let Some(card) = self.selected() else { return };
        if (destination == self.focus && destination != Zone::Library)
            || (destination == Zone::Command && Some(card) != commander)
        {
            return;
        }
        let index = self.index;
        self.zone_mut(self.focus).remove(index);
        self.tapped.remove(&card);
        let target = self.zone_mut(destination);
        let position = if destination == Zone::Library && !bottom {
            0
        } else {
            target.len()
        };
        target.insert(position, card);
        self.index = index.min(self.zone(self.focus).len().saturating_sub(1));
    }
}

pub struct Playtest {
    pub title: String,
    pub names: Vec<String>,
    pub commander: Option<usize>,
    pub board: Board,
    pub drawn: Option<usize>,
    history: VecDeque<Board>,
}

impl Playtest {
    pub fn new(
        title: String,
        commander: Option<String>,
        mut cards: Vec<String>,
    ) -> Result<Self, &'static str> {
        let size = cards.len();
        if size < HAND_SIZE {
            return Err("Add at least seven cards outside the command zone to test a hand.");
        }
        if size + usize::from(commander.is_some()) > 100 {
            return Err("Reduce the deck to 100 cards or fewer before playtesting.");
        }
        let leader = commander.map(|name| {
            cards.push(name);
            size
        });
        Ok(Self {
            title,
            names: cards,
            commander: leader,
            board: Board::deal(size, leader),
            drawn: None,
            history: VecDeque::new(),
        })
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn apply(&mut self, action: Action) {
        use Action::*;
        let b = &mut self.board;
        self.drawn = None;
        // Navigation does not consume undo steps.
        match action {
            View(zone) => {
                if b.phase == Phase::Playing || zone == Zone::Hand || zone == Zone::Command {
                    b.focus = zone;
                    b.index = 0;
                }
                return;
            }
            Select(index) => {
                if index < b.zone(b.focus).len() {
                    b.index = index;
                }
                return;
            }
            Undo => {
                if let Some(previous) = self.history.pop_back() {
                    *b = previous;
                }
                return;
            }
            _ => {}
        }

        let before = b.clone();
        match (b.phase, action) {
            (_, Reset) => {
                *b = Board::deal(
                    self.names.len() - usize::from(self.commander.is_some()),
                    self.commander,
                );
            }
            (Phase::Opening(taken), Mulligan) if taken <= HAND_SIZE => {
                b.deal_seven();
                b.phase = Phase::Opening(taken + 1);
            }
            (Phase::Opening(taken), Keep) => {
                b.focus = Zone::Hand;
                b.index = 0;
                // The first mulligan is free in multiplayer Commander.
                b.phase = match taken.saturating_sub(1) {
                    0 => Phase::Playing,
                    due => Phase::Bottom(due),
                };
            }
            (Phase::Bottom(due), Bottom) if b.focus == Zone::Hand && b.selected().is_some() => {
                b.transfer(Zone::Library, true, self.commander);
                b.phase = if due == 1 {
                    Phase::Playing
                } else {
                    Phase::Bottom(due - 1)
                };
            }
            (Phase::Playing, Draw) => b.draw(),
            (Phase::Playing, Advance) => {
                b.turn = b.turn.saturating_add(1);
                b.tapped.clear();
                b.draw();
            }
            (Phase::Playing, Move(zone)) => b.transfer(zone, false, self.commander),
            (Phase::Playing, Bottom) => b.transfer(Zone::Library, true, self.commander),
            (Phase::Playing, Tap) if b.focus == Zone::Table => {
                if let Some(card) = b.selected()
                    && !b.tapped.remove(&card)
                {
                    b.tapped.insert(card);
                }
            }
            (Phase::Playing, Shuffle) => {
                b.zone_mut(Zone::Library).shuffle(&mut rand::rng());
                if b.focus == Zone::Library {
                    b.index = 0;
                }
            }
            (Phase::Playing, Life(delta)) => b.life = b.life.saturating_add(delta),
            _ => return,
        }
        if matches!(action, Draw | Advance)
            && b.zone(Zone::Hand).len() > before.zone(Zone::Hand).len()
        {
            self.drawn = b.selected();
        }
        if before != *b {
            if self.history.len() >= 48 {
                self.history.pop_front();
            }
            self.history.push_back(before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Phase, Playtest, Zone::*};

    fn game() -> Playtest {
        Playtest::new(
            "Practice".into(),
            Some("Leader".into()),
            vec!["Island".into(); 99],
        )
        .unwrap()
    }

    fn account_for_all(g: &Playtest) {
        let board = &g.board;
        let mut ids: Vec<_> = super::Zone::ALL
            .into_iter()
            .flat_map(|z| board.zone(z))
            .copied()
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..g.names.len()).collect::<Vec<_>>());
        assert!(board.tapped.iter().all(|id| board.zone(Table).contains(id)));
        assert!(
            board
                .zone(Command)
                .iter()
                .all(|&id| Some(id) == g.commander)
        );
        assert!(board.zone(board.focus).is_empty() || board.selected().is_some());
    }

    #[test]
    fn commander_starts_outside_the_library_and_first_redraw_is_free() {
        let mut g = game();
        assert_eq!(g.board.life, 40);
        assert_eq!(g.board.zone(Command), &[99]);
        assert_eq!(g.board.zone(Hand).len(), 7);
        assert_eq!(g.board.zone(Library).len(), 92);
        for action in [Draw, Shuffle, View(Library), Move(Table), Advance] {
            g.apply(action);
        }
        assert!(!g.can_undo());
        g.apply(Mulligan);
        g.apply(Keep);
        assert_eq!(g.board.phase, Phase::Playing);
        assert_eq!(g.board.zone(Hand).len(), 7);
        g.apply(Advance);
        assert_eq!(g.board.turn, 1);
        assert_eq!(g.board.zone(Hand).len(), 8);
        account_for_all(&g);
    }

    #[test]
    fn london_mulligan_bottoms_exactly_the_chosen_physical_copies_in_order() {
        let mut g = game();
        for action in [Mulligan, Mulligan, Mulligan, Keep] {
            g.apply(action);
        }
        assert_eq!(g.board.phase, Phase::Bottom(2));
        let hand = g.board.zone(Hand).to_vec();
        let top = g.board.zone(Library)[0];
        for action in [
            View(Command),
            Bottom,
            Draw,
            Mulligan,
            View(Hand),
            Select(6),
            Bottom,
            Select(2),
            Bottom,
        ] {
            g.apply(action);
        }
        assert_eq!(g.board.phase, Phase::Playing);
        assert_eq!(g.board.zone(Hand).len(), 5);
        assert_eq!(g.board.zone(Library)[0], top);
        assert!(g.board.zone(Library).ends_with(&[hand[6], hand[2]]));
        account_for_all(&g);
    }

    #[test]
    fn mulligans_stop_at_zero_and_cannot_remove_the_commander() {
        let mut g = game();
        for _ in 0..15 {
            g.apply(Mulligan);
        }
        assert_eq!(g.board.phase, Phase::Opening(8));
        g.apply(Keep);
        for _ in 0..7 {
            g.apply(Bottom);
        }
        assert_eq!(g.board.phase, Phase::Playing);
        assert!(g.board.zone(Hand).is_empty());
        assert_eq!(g.board.zone(Command), &[99]);
        assert_eq!(g.board.zone(Library).len(), 99);
        account_for_all(&g);
    }

    #[test]
    fn turns_untap_and_draw_and_off_table_cards_do_not_stay_tapped() {
        let mut g = game();
        for action in [Keep, Move(Command), Move(Table), View(Table), Tap] {
            g.apply(action);
        }
        assert_eq!(g.board.tapped.len(), 1);
        assert_eq!(g.board.zone(Command), &[99]);
        let before = g.board.clone();
        let next = before.zone(Library)[0];
        g.apply(Advance);
        assert!(g.board.tapped.is_empty());
        assert_eq!(g.board.selected(), Some(next));
        assert_eq!(g.drawn, Some(next));
        g.apply(View(Exile));
        g.apply(Undo);
        assert_eq!(g.board, before);
        g.apply(Move(Graveyard));
        assert!(g.board.tapped.is_empty());
        for action in [
            View(Graveyard),
            Move(Exile),
            View(Exile),
            Move(Library),
            Draw,
        ] {
            g.apply(action);
        }
        assert_eq!(g.board.selected(), before.selected());
        account_for_all(&g);
    }

    #[test]
    fn reset_keeps_the_saved_list_and_undo_restores_the_exact_library() {
        let mut g = game();
        for action in [
            Keep,
            View(Command),
            Move(Table),
            View(Table),
            Tap,
            Life(-5),
            Bottom,
            View(Library),
            Select(21),
            Move(Library),
        ] {
            g.apply(action);
        }
        assert_eq!(g.board.zone(Library).last(), Some(&99));
        assert_eq!(g.board.life, 35);
        assert!(g.board.zone(Command).is_empty());
        let before = g.board.clone();
        g.apply(Reset);
        assert_eq!(g.board.phase, Phase::Opening(0));
        assert_eq!(g.board.zone(Command), &[99]);
        assert_eq!(g.board.life, 40);
        g.apply(Undo);
        assert_eq!(g.board, before);
        account_for_all(&g);
    }

    #[test]
    fn short_drafts_are_safe_and_an_empty_library_never_fabricates_cards() {
        assert!(Playtest::new("Tiny".into(), None, vec!["Forest".into(); 6]).is_err());
        assert!(Playtest::new("Large".into(), None, vec!["Forest".into(); 101]).is_err());
        let mut g = Playtest::new("Draft".into(), None, vec!["Plains".into(); 7]).unwrap();
        for action in [
            Keep,
            Draw,
            Advance,
            Draw,
            View(Library),
            Select(49),
            Move(Table),
            Shuffle,
        ] {
            g.apply(action);
        }
        assert_eq!(g.board.zone(Hand).len(), 7);
        assert_eq!(g.board.zone(Library).len(), 0);
        account_for_all(&g);
    }
}
