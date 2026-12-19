//! Match driver: rolls, runs both players each round with frozen snapshots,
//! awards blue-first +3, and handles end-game timing (trigger + one final round).

use crate::engine::{Snapshot, Strategy};
use crate::player::*;
use crate::rng::Rng;
use crate::turn::Turn;
use crate::types::*;

pub struct GameResult {
    pub score_a: i32,
    pub score_b: i32,
    pub coins_a: i32,
    pub coins_b: i32,
    pub winner: i8, // 1 = A, -1 = B, 0 = draw
    pub rounds: u32,
    pub completed_a: u8,
    pub completed_b: u8,
    pub board_a: u8,
    pub board_b: u8,
    pub bd_a: [i32; 7], // per-area score breakdown A
    pub bd_b: [i32; 7],
}

/// Roll the 7 active dice. `active` is the current kind of each pool slot.
pub fn roll(active: &[DieKind; 7], rng: &mut Rng) -> Vec<Rolled> {
    active
        .iter()
        .map(|&kind| Rolled {
            kind,
            face: rng.d6(),
            compartment: rng.compartment(),
        })
        .collect()
}

/// Apply any pending global special-die activations: if either player has newly
/// gained a can_* entitlement and the corresponding grey slot still exists,
/// swap the first remaining grey slot for the special die.
pub fn apply_activations(active: &mut [DieKind; 7], pa: &Player, pb: &Player) {
    let want_white = pa.can_white || pb.can_white;
    let want_purple = pa.can_purple || pb.can_purple;
    let want_black = pa.can_black || pb.can_black;

    let has = |k: DieKind, a: &[DieKind; 7]| a.iter().any(|&x| x == k);

    let swap_first_grey = |a: &mut [DieKind; 7], to: DieKind| {
        for slot in a.iter_mut() {
            if *slot == DieKind::Grey {
                *slot = to;
                return true;
            }
        }
        false
    };

    if want_white && !has(DieKind::White, active) {
        swap_first_grey(active, DieKind::White);
    }
    if want_purple && !has(DieKind::Purple, active) {
        swap_first_grey(active, DieKind::Purple);
    }
    if want_black && !has(DieKind::Black, active) {
        swap_first_grey(active, DieKind::Black);
    }
}

pub fn play_game(
    strat_a: &mut dyn Strategy,
    strat_b: &mut dyn Strategy,
    board_a: BoardConfig,
    board_b: BoardConfig,
    rng: &mut Rng,
) -> GameResult {
    let mut pa = Player::new(board_a);
    let mut pb = Player::new(board_b);

    let mut active: [DieKind; 7] = [
        DieKind::Grey,
        DieKind::Grey,
        DieKind::Grey,
        DieKind::Red,
        DieKind::Blue,
        DieKind::Yellow,
        DieKind::Green,
    ];

    let mut round: u32 = 0;
    let mut end_triggered = false;
    let mut final_round_done = false;
    let max_rounds = 400u32; // safety cap

    loop {
        round += 1;

        // Activation swaps happen between rounds based on entitlements so far.
        apply_activations(&mut active, &pa, &pb);

        let pool = roll(&active, rng);

        // Freeze snapshots for both players BEFORE either acts this round.
        let snap_a = Snapshot::of(&pa);
        let snap_b = Snapshot::of(&pb);

        let blue_a_before = pa.area_completed[AREA_BLUE];
        let blue_b_before = pb.area_completed[AREA_BLUE];

        // This round is the final round iff the end was already triggered
        // in a previous round.
        let is_last = end_triggered;

        // Player A acts.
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
        // Player B acts (same pool, independent).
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

        // Blue first-completer +3. Determine who newly completed blue this round.
        let a_new_blue = !blue_a_before && pa.area_completed[AREA_BLUE];
        let b_new_blue = !blue_b_before && pb.area_completed[AREA_BLUE];
        // Only award if no one had the bonus yet.
        if !pa.blue_bonus && !pb.blue_bonus {
            match (a_new_blue, b_new_blue) {
                (true, true) => {
                    pa.blue_bonus = true;
                    pb.blue_bonus = true;
                }
                (true, false) => pa.blue_bonus = true,
                (false, true) => pb.blue_bonus = true,
                (false, false) => {}
            }
        }

        if is_last {
            // We just played the single final round after the trigger. Done.
            final_round_done = true;
        }

        // End-game trigger: a player reached 3 bonus actions used. The current
        // round has fully resolved (both acted + blue bonus). Mark triggered so
        // that exactly ONE more full round (the next iteration) is the final.
        if !end_triggered && (pa.bonus_used >= 3 || pb.bonus_used >= 3) {
            end_triggered = true;
        }

        if final_round_done {
            break;
        }
        if round >= max_rounds {
            break;
        }
    }

    let score_a = pa.score();
    let score_b = pb.score();

    debug_assert!(pa.coins >= 0 && pb.coins >= 0, "negative coins");
    debug_assert!(pa.purple <= 3 && pb.purple <= 3);
    debug_assert!(pa.wonder <= 3 && pb.wonder <= 3);
    debug_assert!(pa.white_mult <= 2 && pb.white_mult <= 2);
    debug_assert!(pa.red_attack[0] <= 4 && pa.red_attack[1] <= 4);
    debug_assert!(pa.bonus_used <= 3 && pb.bonus_used <= 3);
    debug_assert!(!(pa.blue_bonus && pb.blue_bonus) || true); // both allowed if same round
    debug_assert!(score_a >= 0 && score_b >= 0);

    let winner = if score_a > score_b {
        1
    } else if score_b > score_a {
        -1
    } else if pa.coins > pb.coins {
        1
    } else if pb.coins > pa.coins {
        -1
    } else {
        0
    };

    GameResult {
        score_a,
        score_b,
        coins_a: pa.coins,
        coins_b: pb.coins,
        winner,
        rounds: round,
        completed_a: pa.completed_area_count(),
        completed_b: pb.completed_area_count(),
        board_a: pa.board.id,
        board_b: pb.board.id,
        bd_a: pa.score_breakdown(),
        bd_b: pb.score_breakdown(),
    }
}
