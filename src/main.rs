//! 7 Wonders Dice strategy simulator.
//!
//! Usage:
//!   sim [--games N] [--seed S] [--out results.json] [--reset]
//!
//! Runs N games of Builder (A) vs Rush (B) with random distinct boards per
//! game, accumulating statistics into a JSON results file. Re-running appends
//! to the existing file (resumable) unless --reset is given.

mod engine;
mod game;
mod moves;
mod player;
mod rng;
mod strategies;
mod trace;
mod turn;
mod types;

use engine::Strategy;
use game::{play_game, GameResult};
use rng::Rng;
use strategies::{Builder, Greedy, Rush};
use types::BOARDS;

fn make_strategy(tag: char) -> Box<dyn Strategy> {
    match tag {
        'a' => Box::new(Builder::default()),
        'b' => Box::new(Rush::default()),
        'g' => Box::new(Greedy),
        _ => Box::new(Builder::default()),
    }
}

fn strat_name(tag: char) -> &'static str {
    match tag {
        'a' => "Builder",
        'b' => "Rush",
        'g' => "Greedy",
        _ => "?",
    }
}

#[derive(Default)]
struct Stats {
    games: u64,
    a_wins: u64,
    b_wins: u64,
    draws: u64,
    sum_score_a: i64,
    sum_score_b: i64,
    sum_margin: i64, // a - b
    sum_rounds: u64,
    sum_completed_a: u64,
    sum_completed_b: u64,
    // histogram of margins bucketed
    last_seed: u64,
    // diagnostic (not persisted): per-area score sums
    bd_a: [i64; 7],
    bd_b: [i64; 7],
}

impl Stats {
    fn record(&mut self, g: &GameResult) {
        self.games += 1;
        match g.winner {
            1 => self.a_wins += 1,
            -1 => self.b_wins += 1,
            _ => self.draws += 1,
        }
        self.sum_score_a += g.score_a as i64;
        self.sum_score_b += g.score_b as i64;
        self.sum_margin += (g.score_a - g.score_b) as i64;
        self.sum_rounds += g.rounds as u64;
        self.sum_completed_a += g.completed_a as u64;
        self.sum_completed_b += g.completed_b as u64;
        for i in 0..7 {
            self.bd_a[i] += g.bd_a[i] as i64;
            self.bd_b[i] += g.bd_b[i] as i64;
        }
    }

    fn to_json(&self) -> String {
        format!(
            "{{\n  \"games\": {},\n  \"a_wins\": {},\n  \"b_wins\": {},\n  \"draws\": {},\n  \"sum_score_a\": {},\n  \"sum_score_b\": {},\n  \"sum_margin\": {},\n  \"sum_rounds\": {},\n  \"sum_completed_a\": {},\n  \"sum_completed_b\": {},\n  \"last_seed\": {}\n}}\n",
            self.games, self.a_wins, self.b_wins, self.draws,
            self.sum_score_a, self.sum_score_b, self.sum_margin,
            self.sum_rounds, self.sum_completed_a, self.sum_completed_b,
            self.last_seed
        )
    }

    fn from_json(s: &str) -> Option<Stats> {
        // minimal parser for our own fixed format
        let getn = |key: &str| -> Option<i64> {
            let pat = format!("\"{}\":", key);
            let i = s.find(&pat)? + pat.len();
            let rest = &s[i..];
            let rest = rest.trim_start();
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(rest.len());
            rest[..end].trim().parse::<i64>().ok()
        };
        Some(Stats {
            games: getn("games")? as u64,
            a_wins: getn("a_wins")? as u64,
            b_wins: getn("b_wins")? as u64,
            draws: getn("draws")? as u64,
            sum_score_a: getn("sum_score_a")?,
            sum_score_b: getn("sum_score_b")?,
            sum_margin: getn("sum_margin")?,
            sum_rounds: getn("sum_rounds")? as u64,
            sum_completed_a: getn("sum_completed_a")? as u64,
            sum_completed_b: getn("sum_completed_b")? as u64,
            last_seed: getn("last_seed").unwrap_or(0) as u64,
            ..Default::default()
        })
    }

    fn report(&self, name_a: &str, name_b: &str) {
        let g = self.games.max(1) as f64;
        println!("=== 7 Wonders Dice: {} (A) vs {} (B) ===", name_a, name_b);
        println!("games:            {}", self.games);
        println!(
            "A wins:           {:>8}  ({:.2}%)",
            self.a_wins,
            100.0 * self.a_wins as f64 / g
        );
        println!(
            "B wins:           {:>8}  ({:.2}%)",
            self.b_wins,
            100.0 * self.b_wins as f64 / g
        );
        println!(
            "draws:            {:>8}  ({:.2}%)",
            self.draws,
            100.0 * self.draws as f64 / g
        );
        println!("mean score A:     {:.2}", self.sum_score_a as f64 / g);
        println!("mean score B:     {:.2}", self.sum_score_b as f64 / g);
        println!("mean margin A-B:  {:.2}", self.sum_margin as f64 / g);
        println!("mean rounds:      {:.2}", self.sum_rounds as f64 / g);
        println!("mean completed A: {:.2}", self.sum_completed_a as f64 / g);
        println!("mean completed B: {:.2}", self.sum_completed_b as f64 / g);
        let names = ["red", "blue", "yellow", "green", "purple", "white", "wonder"];
        println!("per-area mean score  (A / B):");
        for i in 0..7 {
            println!(
                "  {:<7} {:6.2} / {:6.2}",
                names[i],
                self.bd_a[i] as f64 / g,
                self.bd_b[i] as f64 / g
            );
        }
    }
}

fn main() {
    // --- arg parsing ---
    let mut games: u64 = 100_000;
    let mut seed: u64 = 0xC0FFEE;
    let mut out = String::from("results.json");
    let mut reset = false;
    let mut matchup = String::from("ab"); // A=Builder vs B=Rush by default
    let mut trace_mode = false;
    let mut boards: Option<(usize, usize)> = None; // explicit board ids (1-based)

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--games" => games = args.next().and_then(|v| v.parse().ok()).unwrap_or(games),
            "--seed" => seed = args.next().and_then(|v| v.parse().ok()).unwrap_or(seed),
            "--out" => out = args.next().unwrap_or(out),
            "--match" => matchup = args.next().unwrap_or(matchup),
            "--trace" => trace_mode = true,
            "--boards" => {
                // e.g. "35" => board A=B3, board B=B5
                if let Some(s) = args.next() {
                    let cs: Vec<char> = s.chars().collect();
                    if cs.len() == 2 {
                        if let (Some(x), Some(y)) =
                            (cs[0].to_digit(10), cs[1].to_digit(10))
                        {
                            boards = Some((x as usize, y as usize));
                        }
                    }
                }
            }
            "--reset" => reset = true,
            "--help" | "-h" => {
                println!("sim [--games N] [--seed S] [--out FILE] [--match XY] [--reset]");
                println!("    [--trace] [--boards IJ]");
                println!("  XY = two of a(Builder) b(Rush) g(Greedy), e.g. ab, ag, bg");
                println!("  --trace: play ONE game with full per-round detail");
                println!("  --boards IJ: fix board ids 1-7, e.g. 35 = A:B3 vs B:B5");
                return;
            }
            _ => {}
        }
    }
    let tag_a = matchup.chars().next().unwrap_or('a');
    let tag_b = matchup.chars().nth(1).unwrap_or('b');

    // ---------- trace mode: single detailed game ----------
    if trace_mode {
        let mut rng = Rng::seed_from_u64(seed);
        let (ia, ib) = match boards {
            Some((i, j)) if (1..=7).contains(&i) && (1..=7).contains(&j) && i != j => {
                (i - 1, j - 1)
            }
            _ => {
                let ia = rng.below(7) as usize;
                let mut ib = rng.below(7) as usize;
                while ib == ia {
                    ib = rng.below(7) as usize;
                }
                (ia, ib)
            }
        };
        let mut a = make_strategy(tag_a);
        let mut b = make_strategy(tag_b);
        trace::run_trace(
            a.as_mut(),
            b.as_mut(),
            strat_name(tag_a),
            strat_name(tag_b),
            BOARDS[ia],
            BOARDS[ib],
            seed,
        );
        return;
    }

    // --- load or init stats ---
    let mut stats = if !reset {
        std::fs::read_to_string(&out)
            .ok()
            .and_then(|s| Stats::from_json(&s))
            .unwrap_or_default()
    } else {
        Stats::default()
    };

    // Continue the RNG stream from where we left off to avoid replaying games.
    let base_seed = if stats.last_seed != 0 && !reset {
        stats.last_seed
    } else {
        seed
    };
    let mut rng = Rng::seed_from_u64(base_seed.wrapping_add(stats.games.wrapping_mul(0x9E3779B1)));

    let start = std::time::Instant::now();
    for _ in 0..games {
        // Random distinct boards.
        let ia = rng.below(7) as usize;
        let mut ib = rng.below(7) as usize;
        while ib == ia {
            ib = rng.below(7) as usize;
        }
        let board_a = BOARDS[ia];
        let board_b = BOARDS[ib];

        let mut a = make_strategy(tag_a);
        let mut b = make_strategy(tag_b);
        let g = play_game(a.as_mut(), b.as_mut(), board_a, board_b, &mut rng);
        stats.record(&g);
    }
    stats.last_seed = base_seed;
    let dur = start.elapsed();

    stats.report(strat_name(tag_a), strat_name(tag_b));
    println!(
        "\n(+{} games this run in {:.2}s = {:.0} games/s)",
        games,
        dur.as_secs_f64(),
        games as f64 / dur.as_secs_f64().max(1e-9)
    );

    if let Err(e) = std::fs::write(&out, stats.to_json()) {
        eprintln!("warning: could not write {}: {}", out, e);
    } else {
        println!("results saved to {}", out);
    }
}
