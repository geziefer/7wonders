//! The rules engine: snapshot, action application, payment, cascades, round loop.
//!
//! The engine exposes a set of *primitive* mark operations that already encode
//! legality + payment + immediate rewards + completion/cascade handling. A
//! strategy picks a primary action each turn; the engine resolves it together
//! with all triggered bonus actions, using the strategy's callbacks to choose
//! among options during cascades.

use crate::player::*;
use crate::rng::Rng;
use crate::types::*;

/// Opponent snapshot frozen at the start of a player's turn.
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub red_total: u8,
    pub blue: u8,
    pub yellow: u8,
    pub green: u8,
    pub resources: u8,
    pub wonder: u8,
    pub def_left: u8,  // opponent left-defense count
    pub def_right: u8, // opponent right-defense count
}

impl Snapshot {
    pub fn of(p: &Player) -> Self {
        Snapshot {
            red_total: p.red_count(),
            blue: p.blue_count(),
            yellow: p.yellow_count(),
            green: p.green_count(),
            resources: p.resource_count(),
            wonder: p.wonder,
            def_left: p.red_defense[0],
            def_right: p.red_defense[1],
        }
    }
    pub fn cat(&self, c: PurpleCat) -> u8 {
        match c {
            PurpleCat::Red => self.red_total,
            PurpleCat::Blue => self.blue,
            PurpleCat::Yellow => self.yellow,
            PurpleCat::Green => self.green,
            PurpleCat::Resources => self.resources,
            PurpleCat::Wonder => self.wonder,
        }
    }
}

/// A fully-resolved primary action a strategy may request on its turn.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// Use the pool die at index `slot`, with a concrete target resolved below.
    UseDie { slot: usize, target: Target },
    /// Build the next wonder space (no die).
    BuildWonder,
    /// Take 3 coins (always legal).
    TakeThreeCoins,
}

/// The concrete choice within a die face (e.g. which blue cell, which red side).
#[derive(Clone, Copy, Debug)]
pub enum Target {
    ResourceSlot(usize), // 0..6
    RedAttack(usize),    // side 0/1
    RedDefense(usize),   // side 0/1
    BlueCell(usize),     // 0..8
    YellowSpace(usize),  // 0..6
    GreenSpace(usize, usize),
    PurpleNext,
    WhiteColor(Color),  // marks white color space + double move
    WhiteMult,
    // Black / joker / purple-color map onto generic "mark in color area"
    ColorArea(Color, ColorTarget), // used by black die / free-of-choice
    Wonder,
    None, // yellow money face
}

/// For a generic "mark one space in a color area", which space.
#[derive(Clone, Copy, Debug)]
pub enum ColorTarget {
    RedAttack(usize),
    RedDefense(usize),
    BlueCell(usize),
    YellowSpace(usize),
    GreenSpace(usize, usize),
}

/// Trait the strategies implement. The engine calls these to drive play,
/// passing read-only context so policies can inspect both boards.
pub trait Strategy {
    /// Choose the primary action for this turn. Must return a legal action.
    fn choose_action(&mut self, ctx: &Ctx) -> Action;

    /// Choose a bonus action after `area` (AREA_*) completes. Each option can be
    /// used once per game; the engine substitutes an unused one if needed.
    fn choose_bonus(&mut self, ctx: &Ctx, area: usize) -> Option<BonusChoice>;

    /// When a free-of-choice mark in one of `colors` is granted (wonder/green/
    /// bonus), pick a concrete color + space, or None to fizzle.
    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)>;

    /// For a bonus "2nd die", choose a full die action (like choose_action).
    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action>;

    /// For the white double-move in `color`, choose each of up to 2 marks.
    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)>;

    /// Choose which resource slot to fill for a free-resource grant.
    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BonusChoice {
    SevenCoins,
    FreeColor, // free-of-choice in any R/B/Y/G
    SecondDie,
}

impl BonusChoice {
    pub fn idx(self) -> usize {
        match self {
            BonusChoice::SevenCoins => 0,
            BonusChoice::FreeColor => 1,
            BonusChoice::SecondDie => 2,
        }
    }
}

/// First option in `prefs` the player has not used yet.
pub fn pick_unused(p: &Player, prefs: &[BonusChoice]) -> Option<BonusChoice> {
    prefs.iter().copied().find(|b| !p.bonus_taken[b.idx()])
}

/// Read-only context handed to the strategy during decisions.
pub struct Ctx<'a> {
    pub me: &'a Player,
    pub opp: &'a Player,
    pub snap_opp: &'a Snapshot, // opponent snapshot (turn start)
    pub pool: &'a [Rolled],
    pub round: u32,
    pub opp_completed: u8,
    pub is_last_round: bool,
}

/// Compute coin cost to pick a die given modifiers.
pub fn die_pick_cost(p: &Player, r: &Rolled) -> i32 {
    let mut c = r.compartment as i32 - p.die_cost_reduction as i32;
    if let Some(col) = die_color(r.kind) {
        if p.free_charge_colors[color_idx(col)] {
            c = 0;
        }
    }
    if c < 0 {
        c = 0;
    }
    c
}

/// The "color" of a physical die for free-of-charge purposes.
pub fn die_color(k: DieKind) -> Option<Color> {
    match k {
        DieKind::Red => Some(Color::Red),
        DieKind::Blue => Some(Color::Blue),
        DieKind::Yellow => Some(Color::Yellow),
        DieKind::Green => Some(Color::Green),
        _ => None,
    }
}

#[inline]
pub fn color_idx(c: Color) -> usize {
    match c {
        Color::Red => 0,
        Color::Blue => 1,
        Color::Yellow => 2,
        Color::Green => 3,
    }
}

/// Resource/coin cost of marking a space with resource cost `cost`.
#[inline]
pub fn coin_gap(p: &Player, cost: u8) -> i32 {
    (cost as i32 - p.resource_count() as i32).max(0)
}

// ------------- primitive mark operations -------------
// Each returns true if the mark happened. They assume legality already checked
// by the caller OR check it themselves and return false if illegal.
// They perform payment of the SPACE resource/coin gap and immediate rewards.
// They do NOT handle the die pick cost (caller does that before marking).
// They do NOT handle completion; caller resolves completion after.

impl Player {
    /// Pay the resource/coin gap for a space; return false if unaffordable.
    fn pay_space(&mut self, cost: u8) -> bool {
        let gap = coin_gap(self, cost);
        if gap > self.coins {
            return false;
        }
        self.coins -= gap;
        true
    }

    pub fn mark_resource(&mut self, slot: usize) -> bool {
        if self.res[slot] {
            return false;
        }
        let cost = self.board.resource_costs[slot];
        if !self.pay_space(cost) {
            return false;
        }
        self.res[slot] = true;
        true
    }

    /// Mark next red attack on side; lock points using opponent snapshot.
    pub fn mark_red_attack(&mut self, side: usize, snap_opp: &Snapshot) -> bool {
        let i = self.red_attack[side] as usize;
        if i >= 4 {
            return false;
        }
        let cost = RED_ATTACK_COST[i];
        if !self.pay_space(cost) {
            return false;
        }
        // Crossed reduction: my left (side0) reduced by opp right-defense; my
        // right (side1) reduced by opp left-defense.
        let reduction = if side == 0 { snap_opp.def_right } else { snap_opp.def_left };
        let base = RED_ATTACK_POINTS[i];
        let locked = (base as i32 - reduction as i32).max(1) as u8;
        self.red_attack_locked[side][i] = locked;
        self.red_attack[side] += 1;
        true
    }

    pub fn mark_red_defense(&mut self, side: usize) -> bool {
        let i = self.red_defense[side] as usize;
        if i >= 2 {
            return false;
        }
        let cost = if side == 0 { RED_DEF_LEFT[i] } else { RED_DEF_RIGHT[i] };
        if !self.pay_space(cost) {
            return false;
        }
        self.red_defense[side] += 1;
        true
    }

    pub fn mark_blue(&mut self, cell: usize) -> bool {
        if cell >= 8 || self.blue[cell] {
            return false;
        }
        if !self.pay_space(BLUE_COST[cell]) {
            return false;
        }
        self.blue[cell] = true;
        true
    }

    /// Mark a yellow space; handle immediate rewards.
    pub fn mark_yellow(&mut self, idx: usize) -> bool {
        if self.yellow[idx] {
            return false;
        }
        if !self.pay_space(YELLOW_COST[idx]) {
            return false;
        }
        self.yellow[idx] = true;
        // Immediate rewards
        match idx {
            x if x == YEL_7MONEY => self.coins += 7,
            x if x == YEL_DIE_RED => self.die_cost_reduction = 1,
            x if x == YEL_PER_GREY => self.coins += self.resource_count() as i32,
            x if x == YEL_PER_YELLOW => self.coins += self.yellow_count() as i32,
            x if x == YEL_PER_WONDER => self.coins += 2 * self.wonder as i32,
            _ => {}
        }
        true
    }

    pub fn mark_green(&mut self, r: usize, c: usize) -> bool {
        // order within a row
        if self.green[r][c] {
            return false;
        }
        if c > 0 && !self.green[r][c - 1] {
            return false;
        }
        if !self.pay_space(GREEN_COST[r][c]) {
            return false;
        }
        self.green[r][c] = true;
        // Effects of special green spaces
        match (r, c) {
            (0, 0) => {} // free-color: handled as a grant by caller
            (0, 2) => self.can_white = true,
            (1, 0) => self.two_money_color = Some(self.board.two_money_color),
            (1, 2) => self.can_purple = true,
            (2, 0) => {
                let col = self.board.free_of_charge_color;
                self.free_charge_colors[color_idx(col)] = true;
            }
            (2, 2) => self.can_black = true,
            _ => {}
        }
        true
    }

    pub fn mark_purple(&mut self, snap_opp: &Snapshot, cat: PurpleCat) -> bool {
        if self.purple >= 3 {
            return false;
        }
        // comparison uses MY turn-start snapshot? Spec: both counts frozen at
        // turn start. We pass my snapshot-equivalent via current counts is wrong
        // during cascade; caller supplies my frozen count.
        // Handled in engine (see apply). Here we only pay & mark.
        let _ = cat;
        let cost = PURPLE_COST[self.purple as usize];
        if !self.pay_space(cost) {
            return false;
        }
        self.purple += 1;
        let _ = snap_opp;
        true
    }

    pub fn mark_white_color(&mut self, col: Color) -> bool {
        let ci = color_idx(col);
        if self.white_color[ci] {
            return false;
        }
        // cost 0 always
        self.white_color[ci] = true;
        true
    }

    pub fn mark_white_mult(&mut self) -> bool {
        if self.white_mult >= 2 {
            return false;
        }
        self.white_mult += 1;
        true
    }

    pub fn build_wonder(&mut self) -> bool {
        if self.wonder >= 3 {
            return false;
        }
        let ws = self.board.wonders[self.wonder as usize];
        if !self.pay_space(ws.cost) {
            return false;
        }
        self.wonder += 1;
        // Coins effect resolved immediately; other effects handled by caller
        // because they may require strategy choices (free-choice / free-res).
        if let WonderEffect::Coins(n) = ws.effect {
            self.coins += n;
        }
        if let WonderEffect::FreeDie = ws.effect {
            self.free_die_charges += 1;
        }
        true
    }
}
