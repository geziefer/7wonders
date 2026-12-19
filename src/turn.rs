//! Turn orchestration: applies a strategy's primary action, resolves die pick
//! cost + rewards, performs the mark, then resolves completion-triggered bonus
//! actions and cascades. Holds the frozen turn-start snapshots for BOTH players
//! so opponent-relative evaluations (purple, red reduction) are stable through
//! the whole turn, including cascades.

use crate::engine::*;
use crate::player::*;
use crate::types::*;

pub struct Turn<'a> {
    pub snap_me: Snapshot,  // my counts frozen at turn start
    pub snap_opp: Snapshot, // opponent counts frozen at turn start
    pub pool: &'a [Rolled],
    pub round: u32,
    pub opp_completed: u8,
    pub is_last_round: bool,
}

impl<'a> Turn<'a> {
    fn ctx<'c>(&'c self, me: &'c Player, opp: &'c Player) -> Ctx<'c> {
        Ctx {
            me,
            opp,
            snap_opp: &self.snap_opp,
            pool: self.pool,
            round: self.round,
            opp_completed: self.opp_completed,
            is_last_round: self.is_last_round,
        }
    }

    /// Execute a full primary action for `me`, resolving cascades. `opp` is
    /// read-only (used only for ctx; opponent is not modified).
    pub fn execute(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
    ) {
        let action = {
            let ctx = self.ctx(me, opp);
            strat.choose_action(&ctx)
        };
        self.apply_primary(strat, me, opp, action);
    }

    fn apply_primary(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
        action: Action,
    ) {
        let marked_ok = match action {
            Action::TakeThreeCoins => {
                me.coins += 3;
                false // no mark, no completion possible
            }
            Action::BuildWonder => self.do_build_wonder(strat, me, opp),
            Action::UseDie { slot, target } => {
                self.do_use_die(strat, me, opp, slot, target)
            }
        };
        if marked_ok {
            self.resolve_completions(strat, me, opp);
        }
    }

    /// Pay die pick cost (and credit 2-money) for the die at `slot`.
    /// Returns true if the die could be afforded and paid.
    fn pay_die(&self, me: &mut Player, slot: usize) -> bool {
        let r = self.pool[slot];
        // 2-money reward credited before paying, if taking that colored die.
        if let (Some(tm), Some(dc)) = (me.two_money_color, die_color(r.kind)) {
            if tm == dc {
                me.coins += 2;
            }
        }
        // free-die charge waives compartment entirely (choose to use if >0 cost)
        let mut cost = die_pick_cost(me, &r);
        if cost > 0 && me.free_die_charges > 0 {
            me.free_die_charges -= 1;
            cost = 0;
        }
        if cost > me.coins {
            return false;
        }
        me.coins -= cost;
        true
    }

    fn do_build_wonder(&self, strat: &mut dyn Strategy, me: &mut Player, opp: &Player) -> bool {
        let next = me.wonder as usize;
        if next >= 3 {
            return false;
        }
        let effect = me.board.wonders[next].effect;
        if !me.build_wonder() {
            return false;
        }
        // Resolve wonder effects requiring choices, immediately.
        match effect {
            WonderEffect::FreeResource => {
                let ctx = self.ctx(me, opp);
                if let Some(slot) = strat.choose_free_resource(&ctx) {
                    me.mark_resource(slot);
                    // marking a resource can't complete a countable area
                }
            }
            WonderEffect::FreeChoice(colors) => {
                self.grant_free_choice(strat, me, opp, colors);
            }
            _ => {}
        }
        true
    }

    fn do_use_die(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
        slot: usize,
        target: Target,
    ) -> bool {
        let r = self.pool[slot];
        let _ = r;
        // Pay pick cost first (die cost must be payable before use).
        if !self.pay_die(me, slot) {
            return false;
        }
        let fx = FxState::of(me);
        // Resolve the mark based on die kind + target.
        let did = match target {
            Target::ResourceSlot(s) => me.mark_resource(s),
            Target::RedAttack(side) => me.mark_red_attack(side, &self.snap_opp),
            Target::RedDefense(side) => me.mark_red_defense(side),
            Target::BlueCell(cell) => me.mark_blue(cell),
            Target::YellowSpace(idx) => me.mark_yellow(idx),
            Target::GreenSpace(rr, cc) => me.mark_green(rr, cc),
            Target::PurpleNext => self.do_purple(me),
            Target::WhiteColor(col) => {
                let did = me.mark_white_color(col);
                if did {
                    // one-time double move in that color
                    self.grant_double_move(strat, me, opp, col);
                }
                did
            }
            Target::WhiteMult => me.mark_white_mult(),
            Target::ColorArea(col, ct) => self.mark_color_area(me, col, ct),
            Target::Wonder => {
                // purple wonder face never marks wonder; guild wonder handled
                // via purple comparison. This path is for black->wonder? none.
                // Treat as no-op false.
                false
            }
            Target::None => {
                // yellow money face: +7, no mark
                me.coins += 7;
                false
            }
        };
        if did {
            self.space_effects(strat, me, opp, fx);
        }
        did
    }

    /// Effects of special spaces that grant a follow-up action: green row1
    /// space1 (free-of-choice in the board's free color) and the yellow
    /// free-resource space. Called after any mark that may have set them.
    fn space_effects(&self, strat: &mut dyn Strategy, me: &mut Player, opp: &Player, before: FxState) {
        if !before.green_free && me.green[0][0] {
            let col = me.board.free_color;
            self.grant_free_choice(strat, me, opp, &[col]);
        }
        if !before.yellow_free_res && me.yellow[YEL_FREE_RES] {
            let slot = {
                let ctx = self.ctx(me, opp);
                strat.choose_free_resource(&ctx)
            };
            if let Some(s) = slot {
                me.mark_resource(s);
            }
        }
    }

    /// Mark in a color area (free-of-choice / double move) incl. space effects.
    fn mark_color_area_fx(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
        col: Color,
        ct: ColorTarget,
    ) -> bool {
        let fx = FxState::of(me);
        let did = self.mark_color_area(me, col, ct);
        if did {
            self.space_effects(strat, me, opp, fx);
        }
        did
    }

    fn do_purple(&self, me: &mut Player) -> bool {
        if me.purple >= 3 {
            return false;
        }
        // The purple die face determines the comparison category. The engine
        // does not receive the face here, so purple marking requires the
        // category to have been validated by the caller. We conservatively
        // enforce: there must exist at least one category where my FROZEN count
        // strictly exceeds the opponent's FROZEN count. (Candidate generation
        // chose a specific category; this guards against illegal cascade marks.)
        let mut ok = false;
        for &cat in &PURPLE_CATS {
            if self.snap_me.cat(cat) > self.snap_opp.cat(cat) {
                ok = true;
                break;
            }
        }
        if !ok {
            return false;
        }
        let cost = PURPLE_COST[me.purple as usize];
        let gap = coin_gap(me, cost);
        if gap > me.coins {
            return false;
        }
        me.coins -= gap;
        me.purple += 1;
        true
    }

    fn mark_color_area(&self, me: &mut Player, col: Color, ct: ColorTarget) -> bool {
        match (col, ct) {
            (Color::Red, ColorTarget::RedAttack(s)) => me.mark_red_attack(s, &self.snap_opp),
            (Color::Red, ColorTarget::RedDefense(s)) => me.mark_red_defense(s),
            (Color::Blue, ColorTarget::BlueCell(c)) => me.mark_blue(c),
            (Color::Yellow, ColorTarget::YellowSpace(i)) => me.mark_yellow(i),
            (Color::Green, ColorTarget::GreenSpace(r, c)) => me.mark_green(r, c),
            _ => false,
        }
    }

    /// Grant a one-time free-of-choice mark among `colors` (wonder/green/bonus).
    /// Fizzles silently if strategy declines or target full.
    fn grant_free_choice(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
        colors: &[Color],
    ) {
        let choice = {
            let ctx = self.ctx(me, opp);
            strat.choose_free_choice(&ctx, colors)
        };
        if let Some((col, ct)) = choice {
            let did = self.mark_color_area_fx(strat, me, opp, col, ct);
            if did {
                self.resolve_completions(strat, me, opp);
            }
        }
    }

    /// White double move: up to two marks in `color`, each paying its own cost.
    fn grant_double_move(
        &self,
        strat: &mut dyn Strategy,
        me: &mut Player,
        opp: &Player,
        color: Color,
    ) {
        for _ in 0..2 {
            let choice = {
                let ctx = self.ctx(me, opp);
                strat.choose_double_move(&ctx, color)
            };
            match choice {
                Some((col, ct)) if col == color => {
                    let did = self.mark_color_area_fx(strat, me, opp, col, ct);
                    if did {
                        self.resolve_completions(strat, me, opp);
                    } else {
                        break; // nothing markable
                    }
                }
                _ => break,
            }
        }
    }

    /// After a mark, check every countable area for new completion, fire bonus
    /// actions, and recurse on cascades until nothing new or 3 bonuses used.
    fn resolve_completions(&self, strat: &mut dyn Strategy, me: &mut Player, opp: &Player) {
        loop {
            let mut newly: Option<usize> = None;
            for a in 0..8 {
                if !me.area_completed[a] && me.is_area_complete(a) {
                    newly = Some(a);
                    break;
                }
            }
            let area = match newly {
                Some(a) => a,
                None => return,
            };
            me.area_completed[area] = true;
            // Blue first-completer +3 is awarded by the round loop, which can
            // see both players. It inspects area_completed[AREA_BLUE] transitions.

            if me.bonus_used >= 3 {
                // Already ended; further completions grant nothing.
                continue;
            }

            // Offer a bonus action; each option only once per game.
            let choice = {
                let ctx = self.ctx(me, opp);
                strat.choose_bonus(&ctx, area)
            };
            let choice = match choice {
                Some(c) if me.bonus_taken[c.idx()] => pick_unused(
                    me,
                    &[BonusChoice::FreeColor, BonusChoice::SecondDie, BonusChoice::SevenCoins],
                ),
                c => c,
            };
            if let Some(c) = choice {
                me.bonus_taken[c.idx()] = true;
            }
            match choice {
                None => { /* decline */ }
                Some(BonusChoice::SevenCoins) => {
                    me.coins += 7;
                    me.bonus_used += 1;
                }
                Some(BonusChoice::FreeColor) => {
                    me.bonus_used += 1;
                    self.grant_free_choice(strat, me, opp, &Color::ALL);
                }
                Some(BonusChoice::SecondDie) => {
                    me.bonus_used += 1;
                    let act = {
                        let ctx = self.ctx(me, opp);
                        strat.choose_bonus_die(&ctx)
                    };
                    if let Some(a) = act {
                        // a bonus die is a full primary action (recurses)
                        self.apply_primary(strat, me, opp, a);
                    }
                }
            }
            // loop again to catch cascaded completions
        }
    }
}

/// Flags captured before a mark, to detect newly marked effect spaces.
#[derive(Clone, Copy)]
struct FxState {
    green_free: bool,
    yellow_free_res: bool,
}

impl FxState {
    fn of(p: &Player) -> Self {
        FxState {
            green_free: p.green[0][0],
            yellow_free_res: p.yellow[YEL_FREE_RES],
        }
    }
}
