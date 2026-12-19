//! 7 Wonders Dice engine + strategies, shared by the `sim` (batch) and `viz`
//! (single-game browser viewer) binaries.

pub mod engine;
pub mod game;
pub mod moves;
pub mod player;
pub mod rng;
pub mod strategies;
pub mod trace;
pub mod turn;
pub mod types;

use engine::Strategy;

/// Strategy by short tag: a = Builder, b = Rush, g = Greedy.
pub fn make_strategy(tag: char) -> Box<dyn Strategy> {
    match tag {
        'b' => Box::new(strategies::Rush),
        'g' => Box::new(strategies::Greedy),
        _ => Box::new(strategies::Builder),
    }
}

pub fn strat_name(tag: char) -> &'static str {
    match tag {
        'a' => "Builder",
        'b' => "Rush",
        'g' => "Greedy",
        _ => "?",
    }
}
