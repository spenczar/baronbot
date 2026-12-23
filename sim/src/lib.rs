//! A fast 1894 simulator that follows the 18xx.games engine move for move.
//! docs/01-simulator.md is the specification.

use std::fmt;

pub mod data;
pub mod map;

/// What the engine decides at random when a game starts, plus the players.
pub struct Setup {
    pub players: Vec<String>,
}

impl Setup {
    /// From a trace header: player names and `major=PLM teleport=SAC`.
    pub fn parse(players: &[String], _setup: &str) -> Option<Setup> {
        Some(Setup {
            players: players.to_vec(),
        })
    }
}

#[derive(Clone, Copy, Default)]
pub struct State {}

impl State {
    pub fn new(_setup: &Setup) -> State {
        State {}
    }

    pub fn text(&self, _setup: &Setup) -> String {
        String::new()
    }

    pub fn legal(&self, _buf: &mut Vec<Move>) {}

    pub fn apply(&mut self, _m: Move) {}
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move(u64);

impl Move {
    pub fn parse(_text: &str) -> Option<Move> {
        None
    }
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "?")
    }
}
