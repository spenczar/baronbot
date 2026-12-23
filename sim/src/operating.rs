//! Operating rounds: Engine::Round::Operating and its steps.

use crate::moves::Move;
use crate::state::*;

impl State {
    pub(crate) fn start_operating(&mut self, n: u8) {
        self.round = Round::Operating;
        self.round_num = n;
        self.payout_companies();
        let mut list: Vec<usize> = self
            .corporations()
            .filter(|&c| self.corps[c].floated)
            .collect();
        list.sort_by_key(|&c| self.sort_key(c));
        for (i, &c) in list.iter().enumerate() {
            self.entities[i] = c as u8;
        }
        self.nentities = list.len() as u8;
        self.entity_index = 0;
    }

    pub(crate) fn operating_turn(&self) -> (usize, &'static str) {
        (self.entities[self.entity_index as usize] as usize, "?")
    }

    pub(crate) fn operating_legal(&self, _buf: &mut Vec<Move>) {}

    pub(crate) fn operating_apply(&mut self, _m: Move) {}
}
