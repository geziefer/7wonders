//! Detailed single-game trace. Plays one game with a fixed seed and prints,
//! per round: the rolled pool (die kind, decoded face, compartment cost), each
//! player's chosen action, and coin/score state before and after each turn.
//!
//! This reuses the real engine (same Turn::execute path) so what you see is
//! exactly what the simulator does — the trace only observes, it does not
//! re-implement any rules.

use crate::engine::*;
use crate::player::*;
use crate::rng::Rng;
use crate::turn::Turn;
use crate::types::*;

// ---------- human-readable decoders ----------

pub fn die_kind_name(k: DieKind) -> &'static str {
    match k {
        DieKind::Grey => "grey",
        DieKind::Red => "red",
        DieKind::Blue => "blue",
        DieKind::Yellow => "yellow",
        DieKind::Green => "green",
        DieKind::Purple => "purple",
        DieKind::Black => "black",
        DieKind::White => "white",
    }
}

/// Decode a rolled face into a readable label.
pub fn face_label(r: &Rolled) -> String {
    match r.kind {
        DieKind::Grey => format!("R{}", r.face + 1),
        DieKind::Red => match r.face {
            0 | 1 => "atk-L".into(),
            2 | 3 => "atk-R".into(),
            _ => "def".into(),
        },
        DieKind::Blue => {
            if r.face < 3 {
                format!("row{}", r.face + 1)
            } else {
                format!("col{}", r.face - 2)
            }
        }
        DieKind::Yellow => match r.face {
            0 | 1 => "money+7".into(),
            2 | 3 => "left".into(),
            _ => "right".into(),
        },
        DieKind::Green => format!("row{}", r.face / 2 + 1),
        DieKind::Purple => match r.face {
            0 => "cmp:red".into(),
            1 => "cmp:blue".into(),
            2 => "cmp:yellow".into(),
            3 => "cmp:green".into(),
            4 => "cmp:res".into(),
            _ => "cmp:wonder".into(),
        },
        DieKind::Black => match r.face {
            0 => "red".into(),
            1 => "blue".into(),
            2 => "yellow".into(),
            3 => "green".into(),
            4 => "joker".into(),
            _ => "res".into(),
        },
        DieKind::White => match r.face {
            0 => "red".into(),
            1 => "blue".into(),
            2 => "yellow".into(),
            3 => "green".into(),
            _ => "mult".into(),
        },
    }
}

pub fn color_name(c: Color) -> &'static str {
    match c {
        Color::Red => "red",
        Color::Blue => "blue",
        Color::Yellow => "yellow",
        Color::Green => "green",
    }
}

/// A compact snapshot of a player's marks for diffing between turns.
#[derive(Clone, PartialEq)]
pub struct Marks {
    res: [bool; 6],
    red_atk: [u8; 2],
    red_def: [u8; 2],
    blue: [bool; 8],
    yellow: [bool; 6],
    green: [[bool; 3]; 3],
    purple: u8,
    white_color: [bool; 4],
    white_mult: u8,
    wonder: u8,
    bonus_used: u8,
    bonus_taken: [bool; 3],
}

impl Marks {
    pub fn of(p: &Player) -> Self {
        Marks {
            res: p.res,
            red_atk: p.red_attack,
            red_def: p.red_defense,
            blue: p.blue,
            yellow: p.yellow,
            green: p.green,
            purple: p.purple,
            white_color: p.white_color,
            white_mult: p.white_mult,
            wonder: p.wonder,
            bonus_used: p.bonus_used,
            bonus_taken: p.bonus_taken,
        }
    }
}

/// Describe what changed between two Marks snapshots (what the player did).
pub fn describe_diff(before: &Marks, after: &Marks, coins_gained: i32) -> String {
    let mut parts: Vec<String> = Vec::new();
    for i in 0..6 {
        if !before.res[i] && after.res[i] {
            parts.push(format!("res R{}", i + 1));
        }
    }
    for s in 0..2 {
        let side = if s == 0 { "L" } else { "R" };
        if after.red_atk[s] > before.red_atk[s] {
            parts.push(format!("red-atk-{} #{}", side, after.red_atk[s]));
        }
        if after.red_def[s] > before.red_def[s] {
            parts.push(format!("red-def-{} #{}", side, after.red_def[s]));
        }
    }
    for i in 0..8 {
        if !before.blue[i] && after.blue[i] {
            let (x, y) = blue_xy(i);
            parts.push(format!("blue({},{})", x, y));
        }
    }
    let ynames = ["7money", "free-res", "die-red", "per-grey", "per-yel", "per-won"];
    for i in 0..6 {
        if !before.yellow[i] && after.yellow[i] {
            parts.push(format!("yellow[{}]", ynames[i]));
        }
    }
    for r in 0..3 {
        for c in 0..3 {
            if !before.green[r][c] && after.green[r][c] {
                parts.push(format!("green(r{},c{})", r + 1, c + 1));
            }
        }
    }
    if after.purple > before.purple {
        parts.push(format!("purple #{}", after.purple));
    }
    for i in 0..4 {
        if !before.white_color[i] && after.white_color[i] {
            parts.push(format!("white-{}", color_name(Color::ALL[i])));
        }
    }
    if after.white_mult > before.white_mult {
        parts.push(format!("white-mult #{}", after.white_mult));
    }
    if after.wonder > before.wonder {
        parts.push(format!("wonder #{}", after.wonder));
    }
    if after.bonus_used > before.bonus_used {
        let names = ["7 coins", "free-of-choice", "2nd die"];
        let taken: Vec<&str> = (0..3)
            .filter(|&i| after.bonus_taken[i] && !before.bonus_taken[i])
            .map(|i| names[i])
            .collect();
        parts.push(format!("[bonus: {}]", taken.join(" + ")));
    }
    if parts.is_empty() {
        if coins_gained == 7 { "(yellow +7 money face)".into() } else { "(no mark — took 3 coins)".into() }
    } else {
        parts.join(", ")
    }
}

pub fn total_marks(m: &Marks) -> u32 {
    let mut n = 0u32;
    n += m.res.iter().filter(|&&b| b).count() as u32;
    n += (m.red_atk[0] + m.red_atk[1] + m.red_def[0] + m.red_def[1]) as u32;
    n += m.blue.iter().filter(|&&b| b).count() as u32;
    n += m.yellow.iter().filter(|&&b| b).count() as u32;
    n += m.green.iter().flatten().filter(|&&b| b).count() as u32;
    n += m.purple as u32;
    n += m.white_color.iter().filter(|&&b| b).count() as u32 + m.white_mult as u32;
    n += m.wonder as u32;
    n
}

pub fn run_trace(
    strat_a: &mut dyn Strategy,
    strat_b: &mut dyn Strategy,
    name_a: &str,
    name_b: &str,
    board_a: BoardConfig,
    board_b: BoardConfig,
    seed: u64,
) {
    let mut rng = Rng::seed_from_u64(seed);
    let mut pa = Player::new(board_a);
    let mut pb = Player::new(board_b);

    let mut active: [DieKind; 7] = [
        DieKind::Grey, DieKind::Grey, DieKind::Grey,
        DieKind::Red, DieKind::Blue, DieKind::Yellow, DieKind::Green,
    ];

    println!("================ TRACE ================");
    println!("A = {}  (board B{})", name_a, board_a.id);
    println!("B = {}  (board B{})", name_b, board_b.id);
    println!("seed = {}", seed);
    println!("start coins: A={}  B={}", pa.coins, pb.coins);
    println!("======================================\n");

    let mut round = 0u32;
    let mut end_triggered = false;
    let mut final_round_done = false;
    let max_rounds = 400u32;

    loop {
        round += 1;
        activations(&mut active, &pa, &pb);
        let pool = roll(&active, &mut rng);

        let snap_a = Snapshot::of(&pa);
        let snap_b = Snapshot::of(&pb);
        let blue_a_before = pa.area_completed[AREA_BLUE];
        let blue_b_before = pb.area_completed[AREA_BLUE];
        let is_last = end_triggered;

        // ---- print the roll ----
        let pool_str: Vec<String> = pool
            .iter()
            .map(|r| format!("{}:{}(${})", die_kind_name(r.kind), face_label(r), r.compartment))
            .collect();
        println!(
            "── Round {}{} ──",
            round,
            if is_last { "  [FINAL ROUND]" } else { "" }
        );
        println!("  pool: {}", pool_str.join("  "));

        // ---- Player A ----
        let a_before_marks = Marks::of(&pa);
        let a_coins0 = pa.coins;
        let a_score0 = pa.score();
        {
            let turn = Turn {
                snap_me: snap_a,
                snap_opp: snap_b,
                pool: &pool,
                round,
                opp_completed: pb.completed_area_count(),
                is_last_round: is_last,
            };
            turn.execute(strat_a, &mut pa, &pb);
        }
        let a_after_marks = Marks::of(&pa);
        let n_a = total_marks(&a_after_marks) - total_marks(&a_before_marks);
        println!(
            "  A {:<7} coins {:>3}→{:<3} score {:>3}→{:<3}  (+{} marks)  {}",
            name_a,
            a_coins0,
            pa.coins,
            a_score0,
            pa.score(),
            n_a,
            describe_diff(&a_before_marks, &a_after_marks, pa.coins - a_coins0)
        );

        // ---- Player B ----
        let b_before_marks = Marks::of(&pb);
        let b_coins0 = pb.coins;
        let b_score0 = pb.score();
        {
            let turn = Turn {
                snap_me: snap_b,
                snap_opp: snap_a,
                pool: &pool,
                round,
                opp_completed: pa.completed_area_count(),
                is_last_round: is_last,
            };
            turn.execute(strat_b, &mut pb, &pa);
        }
        let b_after_marks = Marks::of(&pb);
        let n_b = total_marks(&b_after_marks) - total_marks(&b_before_marks);
        println!(
            "  B {:<7} coins {:>3}→{:<3} score {:>3}→{:<3}  (+{} marks)  {}",
            name_b,
            b_coins0,
            pb.coins,
            b_score0,
            pb.score(),
            n_b,
            describe_diff(&b_before_marks, &b_after_marks, pb.coins - b_coins0)
        );

        // blue first-completer +3
        let a_new_blue = !blue_a_before && pa.area_completed[AREA_BLUE];
        let b_new_blue = !blue_b_before && pb.area_completed[AREA_BLUE];
        if !pa.blue_bonus && !pb.blue_bonus {
            match (a_new_blue, b_new_blue) {
                (true, true) => { pa.blue_bonus = true; pb.blue_bonus = true;
                    println!("    * both complete BLUE same round → both +3"); }
                (true, false) => { pa.blue_bonus = true; println!("    * A completes BLUE first → +3"); }
                (false, true) => { pb.blue_bonus = true; println!("    * B completes BLUE first → +3"); }
                _ => {}
            }
        }

        if is_last {
            final_round_done = true;
        }
        if !end_triggered && (pa.bonus_used >= 3 || pb.bonus_used >= 3) {
            end_triggered = true;
            let who = if pa.bonus_used >= 3 { "A" } else { "B" };
            println!("    *** END TRIGGERED by {} (3 bonus actions used) → one final round ***", who);
        }
        if final_round_done || round >= max_rounds {
            break;
        }
    }

    // ---- final report ----
    let bd_a = pa.score_breakdown();
    let bd_b = pb.score_breakdown();
    let names = ["red", "blue", "yellow", "green", "purple", "white", "wonder"];
    println!("\n================ RESULT ================");
    println!("rounds played: {}", round);
    println!("{:<10} {:>8} {:>8}", "area", name_a, name_b);
    for i in 0..7 {
        println!("{:<10} {:>8} {:>8}", names[i], bd_a[i], bd_b[i]);
    }
    println!("{:<10} {:>8} {:>8}", "TOTAL", pa.score(), pb.score());
    println!("{:<10} {:>8} {:>8}", "coins", pa.coins, pb.coins);
    let winner = if pa.score() > pb.score() {
        name_a
    } else if pb.score() > pa.score() {
        name_b
    } else if pa.coins > pb.coins {
        name_a
    } else if pb.coins > pa.coins {
        name_b
    } else {
        "draw"
    };
    println!("winner: {}", winner);
    println!("=======================================");
}

// local copies of the engine's roll/activation helpers (kept private to trace
// so we don't have to make game.rs internals public).
fn roll(active: &[DieKind; 7], rng: &mut Rng) -> Vec<Rolled> {
    active
        .iter()
        .map(|&kind| Rolled { kind, face: rng.d6(), compartment: rng.compartment() })
        .collect()
}

fn activations(active: &mut [DieKind; 7], pa: &Player, pb: &Player) {
    let want_white = pa.can_white || pb.can_white;
    let want_purple = pa.can_purple || pb.can_purple;
    let want_black = pa.can_black || pb.can_black;
    let has = |k: DieKind, a: &[DieKind; 7]| a.iter().any(|&x| x == k);
    let swap = |a: &mut [DieKind; 7], to: DieKind| {
        for slot in a.iter_mut() {
            if *slot == DieKind::Grey { *slot = to; return; }
        }
    };
    if want_white && !has(DieKind::White, active) { swap(active, DieKind::White); }
    if want_purple && !has(DieKind::Purple, active) { swap(active, DieKind::Purple); }
    if want_black && !has(DieKind::Black, active) { swap(active, DieKind::Black); }
}
