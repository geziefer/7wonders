//! The two heuristic strategies: Builder (A) and Rush (B).
//! Policies are deliberately explicit and readable per SPEC §10.

use crate::engine::*;
use crate::moves::*;
use crate::player::*;
use crate::types::*;

// ---------- shared helpers ----------

/// Evaluate every die slot x candidate, keep affordable ones, score each by a
/// policy-provided value function, return the best (slot, target).
fn best_die_action<F>(ctx: &Ctx, mut value: F) -> Option<Action>
where
    F: FnMut(&Cand, &Rolled, &Player) -> Option<f64>,
{
    let mut best: Option<(f64, usize, Target)> = None;
    for (slot, r) in ctx.pool.iter().enumerate() {
        if !die_usable(ctx.me, r.kind) {
            continue;
        }
        let cands = candidates(ctx.me, ctx.snap_opp, r);
        for c in &cands {
            // affordability: die pick cost + space gap payable
            let need = total_cost(ctx.me, r, c.cost);
            if need > ctx.me.coins {
                continue;
            }
            if let Some(v) = value(c, r, ctx.me) {
                let better = match best {
                    None => true,
                    Some((bv, _, _)) => v > bv,
                };
                if better {
                    best = Some((v, slot, c.target));
                }
            }
        }
    }
    best.map(|(_, slot, target)| Action::UseDie { slot, target })
}

/// Like `best_die_action` but also returns the score and the area touched, so
/// a policy can distinguish a primary move from a fallback.
fn best_die_scored<F>(ctx: &Ctx, mut value: F) -> Option<(f64, (usize, Target), usize)>
where
    F: FnMut(&Cand, &Rolled, &Player) -> Option<f64>,
{
    let mut best: Option<(f64, (usize, Target), usize)> = None;
    for (slot, r) in ctx.pool.iter().enumerate() {
        if !die_usable(ctx.me, r.kind) {
            continue;
        }
        for c in &candidates(ctx.me, ctx.snap_opp, r) {
            let need = total_cost(ctx.me, r, c.cost);
            if need > ctx.me.coins {
                continue;
            }
            if let Some(v) = value(c, r, ctx.me) {
                if best.as_ref().map_or(true, |&(bv, _, _)| v > bv) {
                    best = Some((v, (slot, c.target), c.area));
                }
            }
        }
    }
    best
}

/// Fallback: ANY affordable die mark, so a policy never wastes a turn on
/// 3-coins when something is markable. Prefers higher points then cheaper cost.
/// Excludes the yellow money face (that's a deliberate choice, not a fallback).
pub fn any_affordable_die(ctx: &Ctx) -> Option<Action> {
    let mut best: Option<(f64, usize, Target)> = None;
    for (slot, r) in ctx.pool.iter().enumerate() {
        if !die_usable(ctx.me, r.kind) {
            continue;
        }
        for c in &candidates(ctx.me, ctx.snap_opp, r) {
            if matches!(c.target, Target::None) {
                continue; // skip yellow-money as a "mark"
            }
            if total_cost(ctx.me, r, c.cost) > ctx.me.coins {
                continue;
            }
            let score = c.points as f64 * 10.0 - total_cost(ctx.me, r, c.cost) as f64;
            if best.as_ref().map_or(true, |&(b, _, _)| score > b) {
                best = Some((score, slot, c.target));
            }
        }
    }
    best.map(|(_, slot, target)| Action::UseDie { slot, target })
}

// =====================================================================
// Strategy A — Builder
// =====================================================================

pub struct Builder {
    pub res_target: u8,
}

impl Default for Builder {
    fn default() -> Self {
        Builder { res_target: 5 }
    }
}

impl Builder {
    /// Should Builder deliberately avoid completing a 3rd area now?
    fn should_hold(&self, ctx: &Ctx) -> bool {
        // Hold (don't rush end) while we have <2 completed areas AND we are not
        // clearly ahead, AND the opponent is not about to end.
        let my_completed = ctx.me.completed_area_count();
        if ctx.is_last_round {
            return false; // last round: grab everything
        }
        if ctx.opp_completed >= 2 {
            return false; // opponent about to end: go for burst
        }
        // If we are far ahead we can also finish.
        let ahead = ctx.me.score() as i64 - ctx.opp.score() as i64;
        if ahead > 25 {
            return false;
        }
        my_completed < 2 || ahead <= 25
    }

    /// Core value function for Builder. Priorities (high to low):
    ///  - acquire ~4-5 resources early (enables affordable white activation)
    ///  - green 2-money reward early (money engine)
    ///  - green row1 → white activation once ~4 resources are in
    ///  - use white dice (color spaces + double moves) once active
    ///  - blue focus (cheap, high points, race the +3)
    ///  - points everywhere else; never pass if any useful mark exists
    fn value(&self, ctx: &Ctx, c: &Cand, r: &Rolled) -> Option<f64> {
        let p = ctx.me;
        let early = ctx.round <= 10;
        let res = p.resource_count();

        // Hold: don't complete a 3rd countable area prematurely (save the burst
        // for the end). Blocks only the mark that would be our 3rd completion.
        if self.should_hold(ctx) && c.area != NO_AREA {
            if would_complete(p, c) && p.completed_area_count() >= 2 {
                return None;
            }
        }

        let mut v = 0.0f64;

        // Base: immediate points.
        v += c.points as f64 * 10.0;

        // --- resources: need ~4-5 early to afford the white engine ---
        if c.is_resource && res < self.res_target {
            v += if res < 4 { 160.0 } else if early { 90.0 } else { 30.0 };
        }

        // --- green / white engine ---
        if let Target::GreenSpace(row, col) = c.target {
            if row == 1 && col == 0 {
                v += 120.0; // 2-money-per-color reward: grab early
            }
            if row == 0 {
                // row1 leads to white activation. Spaces 1-2 are cheap set-up;
                // the cost-6 activation (col2) only once we have ~4 resources.
                if col < 2 {
                    v += 70.0;
                } else if res >= 4 {
                    v += 200.0; // activate white — essential, now affordable
                } else {
                    v += 0.0; // not yet; don't force the cost-6 while poor
                }
            }
        }

        // --- use white dice once active: color spaces trigger double moves ---
        if matches!(c.target, Target::WhiteColor(_)) {
            v += 150.0; // white color space + free double move = strong
        }
        if matches!(c.target, Target::WhiteMult) {
            v += 90.0; // multiplier spaces make white score at all
        }

        // --- blue focus ---
        if c.area == AREA_BLUE {
            v += 40.0;
            let remaining = 8 - p.blue_count();
            if remaining <= 3 {
                v += 35.0; // push to finish blue first for +3
            }
        }

        // Prefer cheaper marks (coin hygiene), mild.
        v -= total_cost(p, r, c.cost) as f64 * 1.2;

        // When coins are low, avoid high-compartment dice.
        if p.coins < 4 {
            v -= die_pick_cost(p, r) as f64 * 2.0;
        }

        Some(v)
    }
}

impl Strategy for Builder {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let die = best_die_action(ctx, |c, r, _p| self.value(ctx, c, r));

        let can_build_wonder = ctx.me.wonder < 3 && {
            let ws = ctx.me.board.wonders[ctx.me.wonder as usize];
            affordable(ctx.me, ws.cost)
        };
        let build_is_final_close = ctx.me.wonder == 2; // would close wonder area

        // Builder builds wonder #1 and #2 early whenever there is no good die
        // move (they bring resources/coins/marks and prepare the end), but
        // HOLDS wonder #3 for the very end.
        let want_wonder = if ctx.is_last_round {
            can_build_wonder // last round: close wonder for points + cascade
        } else {
            can_build_wonder && !build_is_final_close && die.is_none()
        };

        if want_wonder {
            return Action::BuildWonder;
        }
        if let Some(a) = die {
            return a;
        }
        // Never pass unless absolutely necessary. Try, in order:
        //  (1) build a non-closing wonder space even if a bit costly,
        //  (2) any affordable mark at all (cheapest useful),
        //  (3) in last round, close wonder,
        //  (4) only then take 3 coins.
        if !ctx.is_last_round && can_build_wonder && !build_is_final_close {
            return Action::BuildWonder;
        }
        if let Some(a) = any_affordable_die(ctx) {
            return a;
        }
        if ctx.is_last_round && can_build_wonder {
            return Action::BuildWonder;
        }
        Action::TakeThreeCoins
    }

    fn choose_bonus(&mut self, ctx: &Ctx) -> Option<BonusChoice> {
        if ctx.me.coins < 3 {
            return Some(BonusChoice::SevenCoins);
        }
        // In the end burst (last round, or we've decided to finish), prefer the
        // dice-independent free-of-choice so the cascade doesn't depend on the
        // roll — this is Builder's signature closing move.
        if ctx.is_last_round || ctx.opp_completed >= 2 {
            return Some(BonusChoice::FreeColor);
        }
        Some(BonusChoice::SecondDie)
    }

    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        pick_best_color_mark(ctx, colors, /*prefer_blue=*/ true)
    }

    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die_action(ctx, |c, r, _p| self.value(ctx, c, r))
    }

    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        pick_best_color_mark(ctx, &[color], true)
    }

    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        cheapest_resource(ctx.me)
    }
}

// =====================================================================
// Strategy B — Rush
// =====================================================================

pub struct Rush {
    pub res_cap: u8,
    /// Keep at least this many coins in reserve before spending on expensive
    /// target progress. Above it, Rush spends freely to keep the rush fast.
    pub coin_reserve: i32,
}

impl Default for Rush {
    fn default() -> Self {
        Rush { res_cap: 3, coin_reserve: 4 }
    }
}

impl Rush {
    /// Rush targets: wonder, yellow, one red side. Progress on targets beats
    /// cheap blue filler and is funded by the money engine — as long as coins
    /// are comfortable. When coins are tight, prefer cheap/free marks + money.
    fn value(&self, ctx: &Ctx, c: &Cand, r: &Rolled) -> Option<f64> {
        let p = ctx.me;
        let mut v = 0.0f64;

        // Coins remaining AFTER paying for this move this turn.
        let after = p.coins - total_cost(p, r, c.cost);
        let comfortable = after >= self.coin_reserve;

        match c.area {
            // --- primary targets ---
            AREA_YELLOW => {
                v += 1000.0;
                if would_complete(p, c) {
                    v += 800.0; // closing ends the game sooner: strongly prefer
                }
            }
            AREA_RED_L | AREA_RED_R => {
                v += 800.0;
                if would_complete(p, c) {
                    v += 800.0;
                }
            }
            // --- blue: fallback filler only ---
            // Low base so it only wins when no target move exists, OR when the
            // target move would be unaffordable / break the coin reserve.
            AREA_BLUE => {
                v += 10.0 + c.points as f64 * 6.0;
            }
            // Rush never spends a turn on green/purple/white.
            AREA_GREEN | AREA_PURPLE | AREA_WHITE => {
                return None;
            }
            _ => {}
        }

        let is_target = matches!(c.area, AREA_YELLOW | AREA_RED_L | AREA_RED_R);

        // Coin-comfort gate: spending on an EXPENSIVE target is fine when coins
        // are comfortable (the money engine funds it). When not comfortable,
        // penalize the spend so cheap/free marks and money moves win instead.
        let spend = total_cost(p, r, c.cost) as f64;
        if is_target {
            if comfortable {
                // essentially free to spend: tiny tie-break toward cheaper
                v -= spend * 0.5;
            } else {
                // coins tight: discourage, but don't forbid — closing still
                // matters. Heavier penalty the deeper below reserve we'd go.
                let deficit = (self.coin_reserve - after).max(0) as f64;
                v -= spend * 2.0 + deficit * 30.0;
            }
        } else {
            // non-target (blue): mild preference for cheap
            v -= spend * 1.0;
        }

        // Resources: only free (no coin gap) and under cap.
        if c.is_resource {
            if p.resource_count() >= self.res_cap {
                return None;
            }
            if coin_gap(p, c.cost) > 0 {
                return None;
            }
            v += 500.0;
        }

        // Yellow money face: valuable early to build the reserve; later only if
        // coins are tight (refill) — otherwise it wastes a turn.
        if let Target::None = c.target {
            if ctx.round <= 5 || p.coins < self.coin_reserve {
                v += 450.0;
            } else {
                return None;
            }
        }

        Some(v)
    }
}

impl Strategy for Rush {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let res = ctx.me.resource_count();
        let next_w = ctx.me.wonder as usize;
        let wonder_closes = ctx.me.wonder == 2;
        // Gate: don't CLOSE the wonder (cost-6 #3) until we have ~3-4 resources,
        // so the 7-coin completion bonus isn't eaten by coin-paid resource gaps.
        let res_ok_for_close = res >= self.res_cap.min(3);
        let can_build_wonder = next_w < 3 && {
            let ws = ctx.me.board.wonders[next_w];
            affordable(ctx.me, ws.cost) && (!wonder_closes || res_ok_for_close)
        };

        let best = best_die_scored(ctx, |c, r, _p| self.value(ctx, c, r));
        let die_is_primary = best
            .as_ref()
            .map(|(_, _, area)| matches!(*area, AREA_YELLOW | AREA_RED_L | AREA_RED_R))
            .unwrap_or(false);
        let die = best
            .as_ref()
            .map(|&(_, (slot, target), _)| Action::UseDie { slot, target });

        // Wonder: build it whenever affordable and it advances the rush. Prefer
        // wonder over a mere blue fallback, but let a PRIMARY die move win over
        // a non-closing wonder step.
        if can_build_wonder {
            let wonder_closes = ctx.me.wonder == 2;
            let build_good = die.is_none() || wonder_closes || !die_is_primary;
            if build_good {
                return Action::BuildWonder;
            }
        }

        if let Some(a) = die {
            return a;
        }
        // Early money if nothing else (build the reserve).
        if ctx.round <= 5 || ctx.me.coins < self.coin_reserve {
            for (slot, r) in ctx.pool.iter().enumerate() {
                if r.kind == DieKind::Yellow && (r.face == YEL_MONEY || r.face == YEL_MONEY + 1) {
                    if die_pick_cost(ctx.me, r) <= ctx.me.coins {
                        return Action::UseDie { slot, target: Target::None };
                    }
                }
            }
        }
        if can_build_wonder {
            return Action::BuildWonder;
        }
        // Never pass unless absolutely necessary: take ANY affordable mark
        // before resorting to 3 coins.
        if let Some(a) = any_affordable_die(ctx) {
            return a;
        }
        Action::TakeThreeCoins
    }

    fn choose_bonus(&mut self, ctx: &Ctx) -> Option<BonusChoice> {
        // Prefer 2nd die to advance a target; else 7 coins. Never green.
        // If a useful die move exists, take 2nd die.
        let die = best_die_action(ctx, |c, r, _p| self.value(ctx, c, r));
        if die.is_some() {
            Some(BonusChoice::SecondDie)
        } else {
            Some(BonusChoice::SevenCoins)
        }
    }

    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        // Rush only values red/yellow among a free-choice.
        let filt: Vec<Color> = colors
            .iter()
            .cloned()
            .filter(|c| matches!(c, Color::Red | Color::Yellow))
            .collect();
        let use_colors = if filt.is_empty() { colors } else { &filt };
        pick_best_color_mark(ctx, use_colors, /*prefer_blue=*/ false)
    }

    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die_action(ctx, |c, r, _p| self.value(ctx, c, r))
    }

    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        pick_best_color_mark(ctx, &[color], false)
    }

    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        // Only accept a free resource if truly free (cost 0).
        for slot in 0..6 {
            if !ctx.me.res[slot] && ctx.me.board.resource_costs[slot] == 0 {
                return Some(slot);
            }
        }
        None
    }
}

// =====================================================================
// Baseline — Greedy (sanity bot): always take the highest immediate points,
// no long-term planning, no holding, builds wonder when cheap.
// =====================================================================

pub struct Greedy;

impl Greedy {
    fn value(_ctx: &Ctx, c: &Cand, r: &Rolled, p: &Player) -> Option<f64> {
        let mut v = c.points as f64 * 10.0;
        if c.is_resource && p.resource_count() < 4 {
            v += 30.0;
        }
        v -= total_cost(p, r, c.cost) as f64;
        Some(v)
    }
}

impl Strategy for Greedy {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let die = best_die_action(ctx, |c, r, p| Greedy::value(ctx, c, r, p));
        let can_build_wonder = ctx.me.wonder < 3 && {
            let ws = ctx.me.board.wonders[ctx.me.wonder as usize];
            affordable(ctx.me, ws.cost)
        };
        if let Some(a) = die {
            return a;
        }
        if can_build_wonder {
            return Action::BuildWonder;
        }
        Action::TakeThreeCoins
    }
    fn choose_bonus(&mut self, ctx: &Ctx) -> Option<BonusChoice> {
        if ctx.me.coins < 3 {
            Some(BonusChoice::SevenCoins)
        } else {
            Some(BonusChoice::SecondDie)
        }
    }
    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        pick_best_color_mark(ctx, colors, false)
    }
    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        best_die_action(ctx, |c, r, p| Greedy::value(ctx, c, r, p))
    }
    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        pick_best_color_mark(ctx, &[color], false)
    }
    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        cheapest_resource(ctx.me)
    }
}

// ---------- shared mark pickers ----------

fn would_complete(p: &Player, c: &Cand) -> bool {
    if c.area == NO_AREA {
        return false;
    }
    // Simulate: is this the last remaining space of the area?
    let mut q = p.clone();
    let applied = apply_cand_dryrun(&mut q, c);
    applied && q.is_area_complete(c.area) && !p.is_area_complete(c.area)
}

/// Apply a candidate ignoring payment, for completion detection only.
fn apply_cand_dryrun(p: &mut Player, c: &Cand) -> bool {
    match c.target {
        Target::ResourceSlot(s) => {
            if p.res[s] { return false; }
            p.res[s] = true; true
        }
        Target::RedAttack(side) | Target::ColorArea(Color::Red, ColorTarget::RedAttack(side)) => {
            if p.red_attack[side] >= 4 { return false; }
            p.red_attack[side] += 1; true
        }
        Target::RedDefense(side) | Target::ColorArea(Color::Red, ColorTarget::RedDefense(side)) => {
            if p.red_defense[side] >= 2 { return false; }
            p.red_defense[side] += 1; true
        }
        Target::BlueCell(cell) | Target::ColorArea(Color::Blue, ColorTarget::BlueCell(cell)) => {
            if p.blue[cell] { return false; }
            p.blue[cell] = true; true
        }
        Target::YellowSpace(i) | Target::ColorArea(Color::Yellow, ColorTarget::YellowSpace(i)) => {
            if p.yellow[i] { return false; }
            p.yellow[i] = true; true
        }
        Target::GreenSpace(r, cc) | Target::ColorArea(Color::Green, ColorTarget::GreenSpace(r, cc)) => {
            if p.green[r][cc] { return false; }
            p.green[r][cc] = true; true
        }
        Target::PurpleNext => {
            if p.purple >= 3 { return false; }
            p.purple += 1; true
        }
        Target::WhiteColor(col) => {
            let ci = color_idx(col);
            if p.white_color[ci] { return false; }
            p.white_color[ci] = true; true
        }
        Target::WhiteMult => {
            if p.white_mult >= 2 { return false; }
            p.white_mult += 1; true
        }
        Target::Wonder => {
            if p.wonder >= 3 { return false; }
            p.wonder += 1; true
        }
        _ => false,
    }
}

/// Pick the best markable space among `colors` for a free-choice/double move,
/// maximizing points (optionally biasing toward blue).
fn pick_best_color_mark(
    ctx: &Ctx,
    colors: &[Color],
    prefer_blue: bool,
) -> Option<(Color, ColorTarget)> {
    let mut v: Vec<Cand> = Vec::new();
    for &col in colors {
        color_area_candidates(ctx.me, ctx.snap_opp, col, &mut v);
    }
    let mut best: Option<(f64, Color, ColorTarget)> = None;
    for c in &v {
        if coin_gap(ctx.me, c.cost) > ctx.me.coins {
            continue;
        }
        if let Target::ColorArea(col, ct) = c.target {
            let mut score = c.points as f64 * 10.0 - c.cost as f64;
            if prefer_blue && col == Color::Blue {
                score += 15.0;
            }
            let better = match best {
                None => true,
                Some((bs, _, _)) => score > bs,
            };
            if better {
                best = Some((score, col, ct));
            }
        }
    }
    best.map(|(_, col, ct)| (col, ct))
}

fn cheapest_resource(p: &Player) -> Option<usize> {
    let mut best: Option<(u8, usize)> = None;
    for slot in 0..6 {
        if !p.res[slot] {
            let cost = p.board.resource_costs[slot];
            if best.map_or(true, |(bc, _)| cost < bc) {
                best = Some((cost, slot));
            }
        }
    }
    best.map(|(_, s)| s)
}
