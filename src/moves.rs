//! Enumerate legal die targets for a rolled face, and helpers strategies share.
//! A "legal move" here means: the die is usable (entitlement) and there exists
//! at least one markable target respecting ordering; affordability is checked
//! separately by the strategy via `affordable_*` helpers so policies can reason
//! about coins.

use crate::engine::*;
use crate::player::*;
use crate::types::*;

/// Candidate concrete mark a die face offers, with the area it would touch and
/// the resource cost of the target space (for affordability / value reasoning).
#[derive(Clone, Copy)]
pub struct Cand {
    pub target: Target,
    pub area: usize,     // AREA_* ; usize::MAX for resources / none
    pub cost: u8,        // space resource cost
    pub points: i32,     // immediate scoring value if marked now (approx)
    pub is_resource: bool,
}

pub const NO_AREA: usize = usize::MAX;

/// Is this die usable by the player at all (entitlement + not a dead slot)?
pub fn die_usable(p: &Player, kind: DieKind) -> bool {
    match kind {
        DieKind::Purple => p.can_purple,
        DieKind::Black => p.can_black,
        DieKind::White => p.can_white,
        _ => true,
    }
}

/// Enumerate candidate targets for the rolled die for player `p`, given the
/// opponent snapshot (needed for purple comparison & red point estimates).
pub fn candidates(p: &Player, snap_opp: &Snapshot, r: &Rolled) -> Vec<Cand> {
    let mut v = Vec::new();
    if !die_usable(p, r.kind) {
        return v;
    }
    match r.kind {
        DieKind::Grey => {
            let slot = grey_face_slot(r.face);
            if !p.res[slot] {
                v.push(Cand {
                    target: Target::ResourceSlot(slot),
                    area: NO_AREA,
                    cost: p.board.resource_costs[slot],
                    points: 0,
                    is_resource: true,
                });
            }
        }
        DieKind::Red => red_candidates(p, snap_opp, r.face, &mut v),
        DieKind::Blue => blue_candidates(p, r.face, &mut v),
        DieKind::Yellow => yellow_candidates(p, r.face, &mut v),
        DieKind::Green => green_candidates(p, r.face, &mut v),
        DieKind::Purple => purple_candidates(p, snap_opp, r.face, &mut v),
        DieKind::Black => black_candidates(p, snap_opp, r.face, &mut v),
        DieKind::White => white_candidates(p, r.face, &mut v),
    }
    v
}

#[inline]
pub fn grey_face_slot(face: u8) -> usize {
    face as usize // faces 0..6 map to slots R1..R6
}

fn red_attack_points_est(p: &Player, side: usize, snap_opp: &Snapshot) -> i32 {
    let i = p.red_attack[side] as usize;
    if i >= 4 {
        return 0;
    }
    let reduction = if side == 0 { snap_opp.def_right } else { snap_opp.def_left };
    (RED_ATTACK_POINTS[i] as i32 - reduction as i32).max(1)
}

fn red_candidates(p: &Player, snap_opp: &Snapshot, face: u8, v: &mut Vec<Cand>) {
    if face == RED_ATK_L || face == RED_ATK_L + 1 {
        if p.red_attack[0] < 4 {
            let i = p.red_attack[0] as usize;
            v.push(Cand {
                target: Target::RedAttack(0),
                area: AREA_RED_L,
                cost: RED_ATTACK_COST[i],
                points: red_attack_points_est(p, 0, snap_opp),
                is_resource: false,
            });
        }
    } else if face == RED_ATK_R || face == RED_ATK_R + 1 {
        if p.red_attack[1] < 4 {
            let i = p.red_attack[1] as usize;
            v.push(Cand {
                target: Target::RedAttack(1),
                area: AREA_RED_R,
                cost: RED_ATTACK_COST[i],
                points: red_attack_points_est(p, 1, snap_opp),
                is_resource: false,
            });
        }
    } else {
        // DEF: either side
        for side in 0..2 {
            if p.red_defense[side] < 2 {
                let i = p.red_defense[side] as usize;
                let (cost, pts) = if side == 0 {
                    (RED_DEF_LEFT[i], RED_DEF_LEFT[i])
                } else {
                    (RED_DEF_RIGHT[i], RED_DEF_RIGHT[i])
                };
                let area = if side == 0 { AREA_RED_L } else { AREA_RED_R };
                v.push(Cand {
                    target: Target::RedDefense(side),
                    area,
                    cost,
                    points: pts as i32,
                    is_resource: false,
                });
            }
        }
    }
}

fn blue_candidates(p: &Player, face: u8, v: &mut Vec<Cand>) {
    // face 0..2 => row index; 3..5 => col index
    let is_row = face < 3;
    let idx = (face % 3) as u8;
    for cell in 0..8usize {
        if p.blue[cell] {
            continue;
        }
        let (x, y) = blue_xy(cell);
        let ok = if is_row { y == idx } else { x == idx };
        if ok {
            v.push(Cand {
                target: Target::BlueCell(cell),
                area: AREA_BLUE,
                cost: BLUE_COST[cell],
                points: BLUE_POINTS[cell] as i32,
                is_resource: false,
            });
        }
    }
}

fn yellow_candidates(p: &Player, face: u8, v: &mut Vec<Cand>) {
    if face == YEL_MONEY || face == YEL_MONEY + 1 {
        v.push(Cand {
            target: Target::None, // money, +7, no mark
            area: NO_AREA,
            cost: 0,
            points: 0,
            is_resource: false,
        });
    } else {
        let set = if face == YEL_LEFT || face == YEL_LEFT + 1 {
            [0usize, 1, 2]
        } else {
            [3usize, 4, 5]
        };
        for idx in set {
            if !p.yellow[idx] {
                // scaling spaces' "points" approximated by current counts
                let pts = match idx {
                    x if x == YEL_PER_YELLOW => p.yellow_count() as i32 + 1,
                    x if x == YEL_PER_GREY => p.resource_count() as i32,
                    x if x == YEL_PER_WONDER => 2 * p.wonder as i32,
                    _ => 0,
                };
                v.push(Cand {
                    target: Target::YellowSpace(idx),
                    area: AREA_YELLOW,
                    cost: YELLOW_COST[idx],
                    points: pts,
                    is_resource: false,
                });
            }
        }
    }
}

fn green_candidates(p: &Player, face: u8, v: &mut Vec<Cand>) {
    let row = (face / 2) as usize; // 0..3
    // next markable col in that row (order enforced)
    let c = (0..3).find(|&c| !p.green[row][c]);
    if let Some(c) = c {
        v.push(Cand {
            target: Target::GreenSpace(row, c),
            area: AREA_GREEN,
            cost: GREEN_COST[row][c],
            points: GREEN_POINTS[row][c] as i32,
            is_resource: false,
        });
    }
}

fn purple_candidates(p: &Player, snap_opp: &Snapshot, face: u8, v: &mut Vec<Cand>) {
    if p.purple >= 3 {
        return;
    }
    let cat = PURPLE_CATS[face as usize];
    // Compare MY frozen count (snapshot) vs opp frozen count. We approximate my
    // frozen count by current counts here (strategy-level estimate); the engine
    // enforces the true snapshot. For candidate generation current is fine.
    let mine = p.cat_count(cat);
    if mine > snap_opp.cat(cat) {
        let i = p.purple as usize;
        v.push(Cand {
            target: Target::PurpleNext,
            area: AREA_PURPLE,
            cost: PURPLE_COST[i],
            points: PURPLE_POINTS[i] as i32,
            is_resource: false,
        });
    }
}

fn black_candidates(p: &Player, snap_opp: &Snapshot, face: u8, v: &mut Vec<Cand>) {
    // 0..3 color, 4 joker, 5 resources
    let colors: &[Color] = match face {
        0 => &[Color::Red],
        1 => &[Color::Blue],
        2 => &[Color::Yellow],
        3 => &[Color::Green],
        4 => &Color::ALL,
        _ => {
            // resources: free choice of unmarked slot
            for slot in 0..6 {
                if !p.res[slot] {
                    v.push(Cand {
                        target: Target::ResourceSlot(slot),
                        area: NO_AREA,
                        cost: p.board.resource_costs[slot],
                        points: 0,
                        is_resource: true,
                    });
                }
            }
            return;
        }
    };
    for &col in colors {
        color_area_candidates(p, snap_opp, col, v);
    }
}

fn white_candidates(p: &Player, face: u8, v: &mut Vec<Cand>) {
    match face {
        0..=3 => {
            let col = Color::ALL[face as usize];
            let ci = color_idx(col);
            if !p.white_color[ci] {
                v.push(Cand {
                    target: Target::WhiteColor(col),
                    area: AREA_WHITE,
                    cost: 0,
                    points: 0, // white scores via multiplier at end; approx 0
                    is_resource: false,
                });
            }
        }
        _ => {
            if p.white_mult < 2 {
                v.push(Cand {
                    target: Target::WhiteMult,
                    area: AREA_WHITE,
                    cost: 0,
                    points: 0,
                    is_resource: false,
                });
            }
        }
    }
}

/// Enumerate markable spaces in a color area as ColorTarget (for black/joker/
/// free-choice/double-move), pushing Target::ColorArea candidates.
pub fn color_area_candidates(p: &Player, snap_opp: &Snapshot, col: Color, v: &mut Vec<Cand>) {
    match col {
        Color::Red => {
            for side in 0..2 {
                if p.red_attack[side] < 4 {
                    let i = p.red_attack[side] as usize;
                    v.push(Cand {
                        target: Target::ColorArea(Color::Red, ColorTarget::RedAttack(side)),
                        area: if side == 0 { AREA_RED_L } else { AREA_RED_R },
                        cost: RED_ATTACK_COST[i],
                        points: red_attack_points_est(p, side, snap_opp),
                        is_resource: false,
                    });
                }
                if p.red_defense[side] < 2 {
                    let i = p.red_defense[side] as usize;
                    let (cost, pts) = if side == 0 {
                        (RED_DEF_LEFT[i], RED_DEF_LEFT[i])
                    } else {
                        (RED_DEF_RIGHT[i], RED_DEF_RIGHT[i])
                    };
                    v.push(Cand {
                        target: Target::ColorArea(Color::Red, ColorTarget::RedDefense(side)),
                        area: if side == 0 { AREA_RED_L } else { AREA_RED_R },
                        cost,
                        points: pts as i32,
                        is_resource: false,
                    });
                }
            }
        }
        Color::Blue => {
            for cell in 0..8 {
                if !p.blue[cell] {
                    v.push(Cand {
                        target: Target::ColorArea(Color::Blue, ColorTarget::BlueCell(cell)),
                        area: AREA_BLUE,
                        cost: BLUE_COST[cell],
                        points: BLUE_POINTS[cell] as i32,
                        is_resource: false,
                    });
                }
            }
        }
        Color::Yellow => {
            for idx in 0..6 {
                if !p.yellow[idx] {
                    let pts = match idx {
                        x if x == YEL_PER_YELLOW => p.yellow_count() as i32 + 1,
                        x if x == YEL_PER_GREY => p.resource_count() as i32,
                        x if x == YEL_PER_WONDER => 2 * p.wonder as i32,
                        _ => 0,
                    };
                    v.push(Cand {
                        target: Target::ColorArea(Color::Yellow, ColorTarget::YellowSpace(idx)),
                        area: AREA_YELLOW,
                        cost: YELLOW_COST[idx],
                        points: pts,
                        is_resource: false,
                    });
                }
            }
        }
        Color::Green => {
            for row in 0..3 {
                if let Some(c) = (0..3).find(|&c| !p.green[row][c]) {
                    v.push(Cand {
                        target: Target::ColorArea(Color::Green, ColorTarget::GreenSpace(row, c)),
                        area: AREA_GREEN,
                        cost: GREEN_COST[row][c],
                        points: GREEN_POINTS[row][c] as i32,
                        is_resource: false,
                    });
                }
            }
        }
    }
}

/// Affordable if coins cover the coin-gap of the space cost.
#[inline]
pub fn affordable(p: &Player, cost: u8) -> bool {
    coin_gap(p, cost) <= p.coins
}

/// Total coins needed this turn = die pick cost + space gap (approx, ignoring
/// 2-money credit which only helps).
pub fn total_cost(p: &Player, r: &Rolled, space_cost: u8) -> i32 {
    die_pick_cost(p, r) + coin_gap(p, space_cost)
}
