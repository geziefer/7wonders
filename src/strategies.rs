//! The heuristic strategies: Builder (A), Rush (B), Greedy (baseline).
//! Each policy scores every affordable candidate move with a value function
//! and plays the highest one. Rules follow SPEC §10.

use crate::engine::*;
use crate::moves::*;
use crate::player::*;
use crate::types::*;

/// Stand-in die for free-of-choice / double moves (no die cost).
const NO_DIE: Rolled = Rolled { kind: DieKind::Grey, face: 0, compartment: 0 };

// ---------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------

/// Map a ColorArea target to the plain target so value functions only have
/// to match one form.
fn norm(t: Target) -> Target {
    match t {
        Target::ColorArea(_, ColorTarget::RedAttack(s)) => Target::RedAttack(s),
        Target::ColorArea(_, ColorTarget::RedDefense(s)) => Target::RedDefense(s),
        Target::ColorArea(_, ColorTarget::BlueCell(c)) => Target::BlueCell(c),
        Target::ColorArea(_, ColorTarget::YellowSpace(i)) => Target::YellowSpace(i),
        Target::ColorArea(_, ColorTarget::GreenSpace(r, c)) => Target::GreenSpace(r, c),
        t => t,
    }
}

/// Best affordable die move by `value`: (score, slot, target).
fn best_die<F>(ctx: &Ctx, mut value: F) -> Option<(f64, usize, Target)>
where
    F: FnMut(&Cand, &Rolled) -> Option<f64>,
{
    let mut best: Option<(f64, usize, Target)> = None;
    for (slot, r) in ctx.pool.iter().enumerate() {
        if !die_usable(ctx.me, r.kind) {
            continue;
        }
        for c in &candidates(ctx.me, ctx.snap_opp, r) {
            if total_cost(ctx.me, r, c.cost) > ctx.me.coins {
                continue;
            }
            if let Some(v) = value(c, r) {
                if best.as_ref().map_or(true, |&(b, _, _)| v > b) {
                    best = Some((v, slot, c.target));
                }
            }
        }
    }
    best
}

/// Best affordable free-of-choice mark among `colors` by `value`.
fn best_color_mark<F>(ctx: &Ctx, colors: &[Color], mut value: F) -> Option<(f64, Color, ColorTarget)>
where
    F: FnMut(&Cand, &Rolled) -> Option<f64>,
{
    let mut v: Vec<Cand> = Vec::new();
    for &col in colors {
        color_area_candidates(ctx.me, ctx.snap_opp, col, &mut v);
    }
    let mut best: Option<(f64, Color, ColorTarget)> = None;
    for c in &v {
        if coin_gap(ctx.me, c.cost) > ctx.me.coins {
            continue;
        }
        if let (Target::ColorArea(col, ct), Some(s)) = (c.target, value(c, &NO_DIE)) {
            if best.as_ref().map_or(true, |&(b, _, _)| s > b) {
                best = Some((s, col, ct));
            }
        }
    }
    best
}

/// Last-resort: ANY affordable die mark (never 3 coins while something works).
pub fn any_affordable_die(ctx: &Ctx) -> Option<Action> {
    best_die(ctx, |c, r| {
        if matches!(c.target, Target::None) {
            return None;
        }
        Some(c.points as f64 * 10.0 - total_cost(ctx.me, r, c.cost) as f64)
    })
    .map(|(_, slot, target)| Action::UseDie { slot, target })
}

/// The yellow "+7 money" face, if rolled and affordable.
fn yellow_money(ctx: &Ctx) -> Option<Action> {
    ctx.pool.iter().enumerate().find_map(|(slot, r)| {
        let is_money = r.kind == DieKind::Yellow && (r.face == YEL_MONEY || r.face == YEL_MONEY + 1);
        (is_money && die_pick_cost(ctx.me, r) <= ctx.me.coins)
            .then_some(Action::UseDie { slot, target: Target::None })
    })
}

/// Coins the next wonder space would cost (resource gap), if affordable.
fn wonder_gap(p: &Player) -> Option<i32> {
    if p.wonder >= 3 {
        return None;
    }
    let gap = coin_gap(p, p.board.wonders[p.wonder as usize].cost);
    (gap <= p.coins).then_some(gap)
}

/// Immediate coins from a yellow right-side scaling space.
fn yellow_gain(p: &Player, idx: usize) -> i32 {
    match idx {
        YEL_PER_GREY => p.resource_count() as i32,
        YEL_PER_YELLOW => p.yellow_count() as i32 + 1,
        YEL_PER_WONDER => 2 * p.wonder as i32,
        _ => 0,
    }
}

/// Hard money rule: don't spend everything. Penalty by coins left after.
fn coin_penalty(after: i32, zero: f64, one: f64) -> f64 {
    match after {
        a if a <= 0 => zero,
        1 => one,
        _ => 0.0,
    }
}

fn would_complete(p: &Player, c: &Cand) -> bool {
    if c.area == NO_AREA {
        return false;
    }
    let mut q = p.clone();
    apply_cand_dryrun(&mut q, c) && q.is_area_complete(c.area) && !p.is_area_complete(c.area)
}

/// Apply a candidate ignoring payment, for completion detection only.
fn apply_cand_dryrun(p: &mut Player, c: &Cand) -> bool {
    match norm(c.target) {
        Target::ResourceSlot(s) if !p.res[s] => p.res[s] = true,
        Target::RedAttack(s) if p.red_attack[s] < 4 => p.red_attack[s] += 1,
        Target::RedDefense(s) if p.red_defense[s] < 2 => p.red_defense[s] += 1,
        Target::BlueCell(i) if !p.blue[i] => p.blue[i] = true,
        Target::YellowSpace(i) if !p.yellow[i] => p.yellow[i] = true,
        Target::GreenSpace(r, cc) if !p.green[r][cc] => p.green[r][cc] = true,
        Target::PurpleNext if p.purple < 3 => p.purple += 1,
        Target::WhiteColor(col) if !p.white_color[color_idx(col)] => {
            p.white_color[color_idx(col)] = true
        }
        Target::WhiteMult if p.white_mult < 2 => p.white_mult += 1,
        _ => return false,
    }
    true
}

fn cheapest_resource(p: &Player) -> Option<usize> {
    (0..6)
        .filter(|&s| !p.res[s])
        .min_by_key(|&s| p.board.resource_costs[s])
}

// =====================================================================
// Strategy A — Builder (long game, many points)
// =====================================================================

#[derive(Default)]
pub struct Builder;

impl Builder {
    /// "Main things" done: blue, white active, green points of all rows,
    /// yellow right side.
    fn core_done(p: &Player) -> bool {
        p.area_completed[AREA_BLUE]
            && p.can_white
            && p.green[0][1]
            && p.green[1][1]
            && p.green[2][1]
            && p.yellow[YEL_PER_GREY]
            && p.yellow[YEL_PER_YELLOW]
            && p.yellow[YEL_PER_WONDER]
    }

    /// Builder may trigger the end itself only with the core done and a
    /// clear lead (or in the final round anyway).
    fn may_end(ctx: &Ctx) -> bool {
        ctx.is_last_round || (Self::core_done(ctx.me) && ctx.me.score() - ctx.opp.score() >= 15)
    }

    /// The end is close: keep the coins needed for wonder #3 in the last move.
    fn end_near(ctx: &Ctx) -> bool {
        ctx.opp.bonus_used >= 2 || ctx.me.bonus_used >= 2
    }

    fn wonder3_reserve(p: &Player) -> i32 {
        if p.wonder >= 3 { 0 } else { coin_gap(p, p.board.wonders[2].cost) }
    }

    fn value(&self, ctx: &Ctx, c: &Cand, r: &Rolled) -> Option<f64> {
        let p = ctx.me;
        let res = p.resource_count();
        let spend = total_cost(p, r, c.cost);
        let after = p.coins - spend;

        // Don't complete a 3rd area (would trigger the end) unless allowed.
        if c.area != NO_AREA && p.completed_area_count() >= 2 && !Self::may_end(ctx) && would_complete(p, c) {
            return None;
        }

        let mut v = c.points as f64 * 10.0;
        v += match norm(c.target) {
            // First 2 resources even with payment; the rest only for free.
            Target::ResourceSlot(_) => {
                if res < 2 {
                    220.0
                } else if res < 5 && coin_gap(p, c.cost) == 0 {
                    120.0
                } else if res < 5 {
                    5.0
                } else {
                    -50.0
                }
            }
            Target::YellowSpace(i) => match i {
                YEL_7MONEY => 90.0,
                YEL_FREE_RES => if res < 5 { 110.0 } else { 10.0 },
                YEL_DIE_RED => 25.0,
                _ => 50.0 + yellow_gain(p, i) as f64 * 4.0, // right side: money + points
            },
            Target::GreenSpace(row, col) => match (row, col) {
                (0, 0) => 130.0,
                (0, 1) => 110.0,
                // White activation (cost 6): needs resources and a cheap die.
                (0, 2) => {
                    if res >= 3 && die_pick_cost(p, r) <= 1 && after >= 1 { 300.0 } else { -50.0 }
                }
                (1, 0) => 80.0, // 2-coin reward, also needed for the 4 points
                (2, 0) => 50.0,
                (_, 1) => 40.0, // green points spaces
                (1, 2) => 15.0, // purple activation: nice, no priority
                _ => 0.0,       // black activation: least important
            },
            // White color space = double move; only if not too expensive.
            Target::WhiteColor(_) => if after >= 2 { 200.0 } else { 20.0 },
            Target::WhiteMult => 110.0,
            Target::BlueCell(_) => {
                let mut b = 45.0;
                if 8 - p.blue_count() <= 3 {
                    b += 35.0; // finish blue before the opponent
                }
                if coin_gap(p, c.cost) == 0 {
                    b += 20.0; // blue if cheap
                }
                b
            }
            Target::RedAttack(_) | Target::RedDefense(_) => 30.0, // alternative for points
            Target::PurpleNext => 20.0,
            _ => return None, // yellow money face: handled as fallback
        };

        // Spending hurts while money is short; with plenty of coins it's cheap.
        let spend_w = if p.coins >= 8 { 2.0 } else { 6.0 };
        v -= spend as f64 * spend_w;
        v -= coin_penalty(after, 400.0, 25.0);
        if Self::end_near(ctx) && after < Self::wonder3_reserve(p) {
            v -= 200.0; // keep the gold for the final wonder move
        }
        Some(v)
    }

    /// Value of building the next wonder space now.
    fn wonder_value(&self, ctx: &Ctx) -> Option<f64> {
        let p = ctx.me;
        let gap = wonder_gap(p)?;
        let ws = p.board.wonders[p.wonder as usize];
        if p.wonder == 2 {
            // Last spot: the final move (or our own end when allowed).
            return if ctx.is_last_round {
                Some(10_000.0)
            } else if Self::may_end(ctx) {
                Some(400.0)
            } else {
                None
            };
        }
        let effect = match ws.effect {
            WonderEffect::FreeChoice(_) => 60.0,
            WonderEffect::FreeResource => if p.resource_count() < 5 { 70.0 } else { 0.0 },
            WonderEffect::Coins(n) => n as f64 * 5.0,
            WonderEffect::FreeDie => 30.0,
            WonderEffect::None => 0.0,
        };
        let after = p.coins - gap;
        Some(70.0 + ws.points as f64 * 10.0 + effect - gap as f64 * 6.0 - coin_penalty(after, 400.0, 25.0))
    }
}

impl Strategy for Builder {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let die = best_die(ctx, |c, r| self.value(ctx, c, r));
        let wonder = self.wonder_value(ctx);
        match (die, wonder) {
            (Some((dv, ..)), Some(wv)) if wv >= dv => return Action::BuildWonder,
            (None, Some(_)) => return Action::BuildWonder,
            (Some((_, slot, target)), _) => return Action::UseDie { slot, target },
            _ => {}
        }
        // Never 3 coins while anything else is possible.
        if let Some(a) = any_affordable_die(ctx).or_else(|| yellow_money(ctx)) {
            return a;
        }
        if ctx.me.wonder < 2 && wonder_gap(ctx.me).is_some() {
            return Action::BuildWonder;
        }
        Action::TakeThreeCoins
    }

    fn choose_bonus(&mut self, ctx: &Ctx, _area: usize) -> Option<BonusChoice> {
        use BonusChoice::*;
        if ctx.is_last_round {
            // Final cascade: free-of-choice (dice-independent) first.
            return pick_unused(ctx.me, &[FreeColor, SecondDie, SevenCoins]);
        }
        // Mid-game: keep free-of-choice for the final move.
        let good_die = best_die(ctx, |c, r| self.value(ctx, c, r)).map_or(false, |(v, ..)| v >= 100.0);
        if good_die {
            pick_unused(ctx.me, &[SecondDie, SevenCoins, FreeColor])
        } else {
            pick_unused(ctx.me, &[SevenCoins, SecondDie, FreeColor])
        }
    }

    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        best_color_mark(ctx, colors, |c, r| self.value(ctx, c, r)).map(|(_, col, ct)| (col, ct))
    }

    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die(ctx, |c, r| self.value(ctx, c, r))
            .map(|(_, slot, target)| Action::UseDie { slot, target })
            .or_else(|| any_affordable_die(ctx))
    }

    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        self.choose_free_choice(ctx, &[color])
    }

    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        cheapest_resource(ctx.me)
    }
}

// =====================================================================
// Strategy B — Rush (quick finish: wonder, yellow, one red side)
// =====================================================================

#[derive(Default)]
pub struct Rush;

impl Rush {
    /// The red side we concentrate on: the one further advanced; on a tie the
    /// one where the opponent's defense reduces our attack less.
    fn focus_side(ctx: &Ctx) -> usize {
        let p = ctx.me;
        let prog = |s: usize| p.red_attack[s] + p.red_defense[s];
        if prog(0) != prog(1) {
            return if prog(0) > prog(1) { 0 } else { 1 };
        }
        // my left is reduced by opp right defense, my right by opp left defense
        if ctx.snap_opp.def_right <= ctx.snap_opp.def_left { 0 } else { 1 }
    }

    fn value(&self, ctx: &Ctx, c: &Cand, r: &Rolled) -> Option<f64> {
        let p = ctx.me;
        let res = p.resource_count();
        let spend = total_cost(p, r, c.cost);
        let after = p.coins - spend;
        let red_started = p.red_count() > 0;

        let mut v = match norm(c.target) {
            // 3 resources at the start if cheap; the 4th via the yellow side.
            Target::ResourceSlot(_) => {
                if res < 3 && (coin_gap(p, c.cost) == 0 || (res < 2 && after >= 2)) {
                    700.0
                } else if res < 3 {
                    150.0
                } else {
                    return None;
                }
            }
            Target::YellowSpace(i) => {
                600.0
                    + match i {
                        YEL_7MONEY => 350.0,
                        YEL_FREE_RES => if res < 4 { 250.0 } else { 50.0 },
                        YEL_DIE_RED => 80.0,
                        // right side: value the NET coins (gain minus paid gap)
                        _ => 150.0 + (yellow_gain(p, i) - coin_gap(p, c.cost)) as f64 * 25.0,
                    }
            }
            Target::RedAttack(s) | Target::RedDefense(s) => {
                let mut x = if !red_started {
                    450.0
                } else if s == Self::focus_side(ctx) {
                    500.0
                } else {
                    120.0
                };
                // attack faces are rarer: take them when cheap
                if matches!(norm(c.target), Target::RedAttack(_)) && spend == 0 {
                    x += 120.0;
                }
                x
            }
            Target::BlueCell(_) => 60.0 + c.points as f64 * 6.0,
            Target::None => {
                // yellow +7 face: costs a mark, but it's 7 coins
                if p.coins <= 2 { 500.0 } else if ctx.round <= 3 { 250.0 } else { 30.0 }
            }
            // green, purple, white: ignored completely
            _ => return None,
        };
        if would_complete(p, c) {
            v += 400.0;
        }
        // Money check: spending is expensive while we are poor.
        let spend_w = if after < 3 { 40.0 } else { 12.0 };
        v -= spend as f64 * spend_w;
        v -= coin_penalty(after, 800.0, 60.0);
        Some(v)
    }

    fn wonder_value(&self, ctx: &Ctx) -> Option<f64> {
        let p = ctx.me;
        let gap = wonder_gap(p)?;
        let ws = p.board.wonders[p.wonder as usize];
        let after = p.coins - gap;
        if p.wonder == 2 {
            // Last spot (cost 6): short wait until resources/coins allow it.
            if p.resource_count() < 3 && after < 3 {
                return None;
            }
            return Some(1100.0 - gap as f64 * 12.0 - coin_penalty(after, 800.0, 60.0));
        }
        let effect = match ws.effect {
            WonderEffect::FreeChoice(_) => 100.0,
            WonderEffect::FreeResource => if p.resource_count() < 4 { 100.0 } else { 0.0 },
            WonderEffect::Coins(n) => n as f64 * 20.0,
            WonderEffect::FreeDie => 50.0,
            WonderEffect::None => 0.0,
        };
        Some(650.0 + effect - gap as f64 * 12.0 - coin_penalty(after, 800.0, 60.0))
    }
}

impl Strategy for Rush {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let die = best_die(ctx, |c, r| self.value(ctx, c, r));
        let wonder = self.wonder_value(ctx);
        match (die, wonder) {
            (Some((dv, ..)), Some(wv)) if wv >= dv => return Action::BuildWonder,
            (None, Some(_)) => return Action::BuildWonder,
            (Some((_, slot, target)), _) => return Action::UseDie { slot, target },
            _ => {}
        }
        if let Some(a) = any_affordable_die(ctx).or_else(|| yellow_money(ctx)) {
            return a;
        }
        if wonder_gap(ctx.me).is_some() {
            return Action::BuildWonder;
        }
        Action::TakeThreeCoins
    }

    fn choose_bonus(&mut self, ctx: &Ctx, area: usize) -> Option<BonusChoice> {
        use BonusChoice::*;
        if area == AREA_WONDER {
            return pick_unused(ctx.me, &[SevenCoins, SecondDie, FreeColor]);
        }
        // do-again if a sensible target die is there, else free-of-choice
        let sensible = best_die(ctx, |c, r| self.value(ctx, c, r)).map_or(false, |(v, ..)| v >= 400.0);
        if sensible {
            pick_unused(ctx.me, &[SecondDie, FreeColor, SevenCoins])
        } else {
            pick_unused(ctx.me, &[FreeColor, SevenCoins, SecondDie])
        }
    }

    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        best_color_mark(ctx, colors, |c, r| self.value(ctx, c, r)).map(|(_, col, ct)| (col, ct))
    }

    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die(ctx, |c, r| self.value(ctx, c, r))
            .map(|(_, slot, target)| Action::UseDie { slot, target })
            .or_else(|| any_affordable_die(ctx))
    }

    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        self.choose_free_choice(ctx, &[color])
    }

    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        if ctx.me.resource_count() < 4 { cheapest_resource(ctx.me) } else { None }
    }
}

// =====================================================================
// Baseline — Greedy: highest immediate points, no planning.
// =====================================================================

pub struct Greedy;

impl Greedy {
    fn value(p: &Player, c: &Cand, r: &Rolled) -> Option<f64> {
        let mut v = c.points as f64 * 10.0;
        if c.is_resource && p.resource_count() < 4 {
            v += 30.0;
        }
        Some(v - total_cost(p, r, c.cost) as f64)
    }
}

impl Strategy for Greedy {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        if let Some((_, slot, target)) = best_die(ctx, |c, r| Greedy::value(ctx.me, c, r)) {
            return Action::UseDie { slot, target };
        }
        if wonder_gap(ctx.me).is_some() {
            return Action::BuildWonder;
        }
        Action::TakeThreeCoins
    }
    fn choose_bonus(&mut self, ctx: &Ctx, _area: usize) -> Option<BonusChoice> {
        use BonusChoice::*;
        if ctx.me.coins < 3 {
            pick_unused(ctx.me, &[SevenCoins, SecondDie, FreeColor])
        } else {
            pick_unused(ctx.me, &[SecondDie, FreeColor, SevenCoins])
        }
    }
    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        best_color_mark(ctx, colors, |c, r| Greedy::value(ctx.me, c, r)).map(|(_, col, ct)| (col, ct))
    }
    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die(ctx, |c, r| Greedy::value(ctx.me, c, r)).map(|(_, slot, target)| Action::UseDie { slot, target })
    }
    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        self.choose_free_choice(ctx, &[color])
    }
    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        cheapest_resource(ctx.me)
    }
}
