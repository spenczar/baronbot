//! A fast 1894 simulator that follows the 18xx.games engine move for move.
//! docs/01-simulator.md is the specification.

pub mod data;
pub mod import;
pub mod map;

mod auction;
mod graph;
mod moves;
mod operating;
mod router;
mod state;
mod stock;
mod text;
mod track;

pub use graph::{CONNECTED, Graph};
pub use moves::{Kind, Move};
pub use operating::Ent;
pub use router::Routes;
pub use state::*;

impl State {
    /// Appends every legal move to `buf`. Moves that take an amount appear once, ranged.
    pub fn legal(&self, buf: &mut Vec<Move>) {
        if self.finished {
            return;
        }
        match self.round {
            Round::Auction => self.auction_legal(buf),
            Round::Stock => self.stock_legal(buf),
            Round::Operating => self.operating_legal(buf),
        }
    }

    /// Plays a move, which must be legal.
    pub fn apply(&mut self, m: Move) {
        match self.round {
            Round::Auction => self.auction_apply(m),
            Round::Stock => self.stock_apply(m),
            Round::Operating => self.operating_apply(m),
        }
    }
}
