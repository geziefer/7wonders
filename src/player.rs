//! Per-player mutable state and derived queries.

use crate::types::*;

#[derive(Clone)]
pub struct Player {
    pub board: BoardConfig,
    pub coins: i32,

    // Resources: 6 slots.
    pub res: [bool; 6],

    // Red, per side [L=0, R=1]
    pub red_attack: [u8; 2],  // 0..=4 filled
    pub red_defense: [u8; 2], // 0..=2 filled
    // Locked attack points at marking time, per side, per space.
    pub red_attack_locked: [[u8; 4]; 2],

    // Blue 8 cells
    pub blue: [bool; 8],
    pub blue_bonus: bool, // +3 awarded to this player

    // Yellow 6 spaces
    pub yellow: [bool; 6],

    // Green [row][col]
    pub green: [[bool; 3]; 3],

    // Purple area filled 0..=3
    pub purple: u8,

    // White: 4 color spaces + mult count
    pub white_color: [bool; 4],
    pub white_mult: u8, // 0..=2

    // Wonder filled 0..=3
    pub wonder: u8,

    // Entitlements (this player marked the activation space)
    pub can_white: bool,
    pub can_purple: bool,
    pub can_black: bool,

    // Permanent modifiers
    pub die_cost_reduction: u8, // yellow die-cost-reduction space => 1
    pub free_charge_colors: [bool; 4], // per Color index: die compartment waived
    pub two_money_color: Option<Color>,

    // One-time free-die charges (from B6 wonder effect)
    pub free_die_charges: u8,

    // End-game bookkeeping
    pub bonus_used: u8, // 0..=3
    // Which bonus options were already taken: [7 coins, free-of-choice, 2nd die]
    pub bonus_taken: [bool; 3],
    // Which countable areas are already completed (fire bonus once).
    // index: 0 redL,1 redR,2 blue,3 yellow,4 green,5 purple,6 white,7 wonder
    pub area_completed: [bool; 8],
}

pub const AREA_RED_L: usize = 0;
pub const AREA_RED_R: usize = 1;
pub const AREA_BLUE: usize = 2;
pub const AREA_YELLOW: usize = 3;
pub const AREA_GREEN: usize = 4;
pub const AREA_PURPLE: usize = 5;
pub const AREA_WHITE: usize = 6;
pub const AREA_WONDER: usize = 7;

impl Player {
    pub fn new(board: BoardConfig) -> Self {
        Player {
            board,
            coins: 7,
            res: [false; 6],
            red_attack: [0; 2],
            red_defense: [0; 2],
            red_attack_locked: [[0; 4]; 2],
            blue: [false; 8],
            blue_bonus: false,
            yellow: [false; 6],
            green: [[false; 3]; 3],
            purple: 0,
            white_color: [false; 4],
            white_mult: 0,
            wonder: 0,
            can_white: false,
            can_purple: false,
            can_black: false,
            die_cost_reduction: 0,
            free_charge_colors: [false; 4],
            two_money_color: None,
            free_die_charges: 0,
            bonus_used: 0,
            bonus_taken: [false; 3],
            area_completed: [false; 8],
        }
    }

    #[inline]
    pub fn resource_count(&self) -> u8 {
        self.res.iter().filter(|&&b| b).count() as u8
    }

    // ----- comparison category counts (for purple & snapshot) -----
    pub fn red_count(&self) -> u8 {
        self.red_attack[0] + self.red_attack[1] + self.red_defense[0] + self.red_defense[1]
    }
    pub fn blue_count(&self) -> u8 {
        self.blue.iter().filter(|&&b| b).count() as u8
    }
    pub fn yellow_count(&self) -> u8 {
        self.yellow.iter().filter(|&&b| b).count() as u8
    }
    pub fn green_count(&self) -> u8 {
        self.green.iter().flatten().filter(|&&b| b).count() as u8
    }

    pub fn cat_count(&self, cat: PurpleCat) -> u8 {
        match cat {
            PurpleCat::Red => self.red_count(),
            PurpleCat::Blue => self.blue_count(),
            PurpleCat::Yellow => self.yellow_count(),
            PurpleCat::Green => self.green_count(),
            PurpleCat::Resources => self.resource_count(),
            PurpleCat::Wonder => self.wonder,
        }
    }

    // ----- completion checks -----
    pub fn is_area_complete(&self, area: usize) -> bool {
        match area {
            AREA_RED_L => self.red_attack[0] == 4 && self.red_defense[0] == 2,
            AREA_RED_R => self.red_attack[1] == 4 && self.red_defense[1] == 2,
            AREA_BLUE => self.blue.iter().all(|&b| b),
            AREA_YELLOW => self.yellow.iter().all(|&b| b),
            AREA_GREEN => self.green.iter().flatten().all(|&b| b),
            AREA_PURPLE => self.purple == 3,
            AREA_WHITE => self.white_color.iter().all(|&b| b) && self.white_mult == 2,
            AREA_WONDER => self.wonder == 3,
            _ => unreachable!(),
        }
    }

    pub fn completed_area_count(&self) -> u8 {
        (0..8).filter(|&a| self.area_completed[a]).count() as u8
    }

    // ----- scoring -----
    pub fn score(&self) -> i32 {
        let b = self.score_breakdown();
        b.iter().sum()
    }

    /// Score split by area: [red, blue, yellow, green, purple, white, wonder]
    pub fn score_breakdown(&self) -> [i32; 7] {
        let mut red = 0i32;
        for side in 0..2 {
            for i in 0..self.red_attack[side] as usize {
                red += self.red_attack_locked[side][i] as i32;
            }
            for i in 0..self.red_defense[side] as usize {
                let pts = if side == 0 { RED_DEF_LEFT[i] } else { RED_DEF_RIGHT[i] };
                red += pts as i32;
            }
        }

        let mut blue = 0i32;
        for i in 0..8 {
            if self.blue[i] {
                blue += BLUE_POINTS[i] as i32;
            }
        }
        if self.blue_bonus {
            blue += 3;
        }

        let mut yellow = 0i32;
        if self.yellow[YEL_PER_YELLOW] {
            yellow += self.yellow_count() as i32;
        }
        if self.yellow[YEL_PER_GREY] {
            yellow += self.resource_count() as i32;
        }
        if self.yellow[YEL_PER_WONDER] {
            yellow += 2 * self.wonder as i32;
        }

        let mut green = 0i32;
        for r in 0..3 {
            for c in 0..3 {
                if self.green[r][c] {
                    green += GREEN_POINTS[r][c] as i32;
                }
            }
        }

        let mut purple = 0i32;
        for i in 0..self.purple as usize {
            purple += PURPLE_POINTS[i] as i32;
        }

        let white_spaces =
            self.white_color.iter().filter(|&&b| b).count() as i32 + self.white_mult as i32;
        let white = self.white_mult as i32 * white_spaces;

        let mut wonder = 0i32;
        for i in 0..self.wonder as usize {
            wonder += self.board.wonders[i].points as i32;
        }

        [red, blue, yellow, green, purple, white, wonder]
    }
}
