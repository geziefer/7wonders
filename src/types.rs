//! Core domain types: colors, die kinds, faces, board configs.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    Red,
    Blue,
    Yellow,
    Green,
}

impl Color {
    pub const ALL: [Color; 4] = [Color::Red, Color::Blue, Color::Yellow, Color::Green];
}

/// Which physical die sits in one of the 7 pool slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DieKind {
    Grey,
    Red,
    Blue,
    Yellow,
    Green,
    Purple, // guild
    Black,  // spy
    White,  // gallery
}

/// A concrete rolled face on a die. The interpretation depends on DieKind.
/// We store the raw face index 0..6 and resolve meaning in the engine.
#[derive(Clone, Copy, Debug)]
pub struct Rolled {
    pub kind: DieKind,
    pub face: u8,        // 0..6
    pub compartment: u8, // 0..=3
}

// ----- Red die faces -----
// 0,1 => ATK_L ; 2,3 => ATK_R ; 4,5 => DEF (either side)
pub const RED_ATK_L: u8 = 0;
pub const RED_ATK_R: u8 = 2;
pub const RED_DEF: u8 = 4;

// ----- Yellow die faces -----
// 0,1 => MONEY(+7) ; 2,3 => LEFT set ; 4,5 => RIGHT set
pub const YEL_MONEY: u8 = 0;
pub const YEL_LEFT: u8 = 2;
pub const YEL_RIGHT: u8 = 4;

// ----- Blue die faces -----
// 0,1,2 => row symbols (select a cell in that row)
// 3,4,5 => column symbols (select a cell in that column)
// Row/col index = face % 3.

// ----- Green die faces -----
// face/2 => row index 0..3 (each row symbol appears twice)

// ----- Purple (guild) faces: comparison categories -----
// 0=red 1=blue 2=yellow 3=green 4=resources 5=wonder
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PurpleCat {
    Red,
    Blue,
    Yellow,
    Green,
    Resources,
    Wonder,
}
pub const PURPLE_CATS: [PurpleCat; 6] = [
    PurpleCat::Red,
    PurpleCat::Blue,
    PurpleCat::Yellow,
    PurpleCat::Green,
    PurpleCat::Resources,
    PurpleCat::Wonder,
];

// ----- Black (spy) faces -----
// 0=red 1=blue 2=yellow 3=green 4=joker 5=resources

// ----- White (gallery) faces -----
// 0=red 1=blue 2=yellow 3=green 4,5=mult

// ---------------- Board configuration ----------------

/// Effect attached to a wonder space (resolved when the space is built).
#[derive(Clone, Copy, Debug)]
pub enum WonderEffect {
    None,
    Coins(i32),
    FreeResource,
    FreeChoice(&'static [Color]), // immediate free-of-choice mark in one of these colors
    FreeDie,                      // "use a die free-of-charge" (one-time waive next die compartment)
}

#[derive(Clone, Copy, Debug)]
pub struct WonderSpace {
    pub cost: u8,
    pub points: u8,
    pub effect: WonderEffect,
}

#[derive(Clone, Copy, Debug)]
pub struct BoardConfig {
    pub id: u8, // 1..=7
    pub resource_costs: [u8; 6],
    pub free_color: Color,          // green row1 s1
    pub two_money_color: Color,     // green row2 s1
    pub free_of_charge_color: Color, // green row3 s1 (permanent die-cost waiver)
    pub wonders: [WonderSpace; 3],
}

use Color::*;
use WonderEffect::*;

pub const BOARDS: [BoardConfig; 7] = [
    // B1
    BoardConfig {
        id: 1,
        resource_costs: [0, 0, 0, 1, 1, 1],
        free_color: Yellow,
        two_money_color: Blue,
        free_of_charge_color: Red,
        wonders: [
            WonderSpace { cost: 4, points: 4, effect: None },
            WonderSpace { cost: 4, points: 4, effect: None },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B2
    BoardConfig {
        id: 2,
        resource_costs: [0, 0, 0, 1, 0, 2],
        free_color: Red,
        two_money_color: Blue,
        free_of_charge_color: Green,
        wonders: [
            WonderSpace { cost: 2, points: 0, effect: FreeResource },
            WonderSpace { cost: 4, points: 3, effect: FreeResource },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B3
    BoardConfig {
        id: 3,
        resource_costs: [0, 0, 0, 0, 1, 2],
        free_color: Red,
        two_money_color: Green,
        free_of_charge_color: Yellow,
        wonders: [
            WonderSpace { cost: 3, points: 0, effect: FreeChoice(&[Blue, Yellow]) },
            WonderSpace { cost: 5, points: 3, effect: FreeChoice(&[Red, Green]) },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B4
    BoardConfig {
        id: 4,
        resource_costs: [0, 0, 0, 1, 2, 0],
        free_color: Blue,
        two_money_color: Red,
        free_of_charge_color: Green,
        wonders: [
            WonderSpace { cost: 3, points: 3, effect: Coins(3) },
            WonderSpace { cost: 4, points: 3, effect: Coins(4) },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B5
    BoardConfig {
        id: 5,
        resource_costs: [0, 0, 0, 2, 0, 1],
        free_color: Yellow,
        two_money_color: Red,
        free_of_charge_color: Blue,
        wonders: [
            WonderSpace { cost: 3, points: 0, effect: FreeChoice(&[Red]) },
            WonderSpace { cost: 3, points: 0, effect: FreeChoice(&[Red]) },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B6
    BoardConfig {
        id: 6,
        resource_costs: [0, 0, 0, 0, 2, 1],
        free_color: Blue,
        two_money_color: Green,
        free_of_charge_color: Yellow,
        wonders: [
            WonderSpace { cost: 3, points: 0, effect: FreeDie },
            WonderSpace { cost: 4, points: 3, effect: FreeDie },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
    // B7
    BoardConfig {
        id: 7,
        resource_costs: [0, 0, 0, 2, 1, 0],
        free_color: Green,
        two_money_color: Yellow,
        free_of_charge_color: Red,
        wonders: [
            WonderSpace { cost: 2, points: 0, effect: FreeChoice(&[Green]) },
            WonderSpace { cost: 4, points: 0, effect: FreeChoice(&[Green]) },
            WonderSpace { cost: 6, points: 7, effect: None },
        ],
    },
];

// ---------------- Static area tables ----------------

// Red attack: 4 ordered spaces.
pub const RED_ATTACK_COST: [u8; 4] = [2, 3, 5, 6];
pub const RED_ATTACK_POINTS: [u8; 4] = [3, 4, 5, 6];
// Defense: left side cost/points [3,4]; right side cost/points [2,5].
pub const RED_DEF_LEFT: [u8; 2] = [3, 4];
pub const RED_DEF_RIGHT: [u8; 2] = [2, 5];

// Blue: 8 cells indexed 0..8 in row-major order (x + 3*y), skipping (2,2).
// index: (x,y) -> cost, points
// (0,0)=0 (1,0)=1 (2,0)=2 (0,1)=3 (1,1)=4 (2,1)=5 (0,2)=6 (1,2)=7
pub const BLUE_COST: [u8; 8] = [1, 3, 4, 2, 3, 6, 4, 5];
pub const BLUE_POINTS: [u8; 8] = [3, 4, 5, 4, 4, 5, 5, 5];
// Map a blue cell index to (x,y)
#[inline]
pub fn blue_xy(idx: usize) -> (u8, u8) {
    (idx as u8 % 3, idx as u8 / 3)
}
// Cells reachable by row r (y==r): all idx with idx/3==r (but idx 8 excluded)
// Cells reachable by col c (x==c): idx with idx%3==c, excluding (2,2) i.e. idx would be 8.

// Yellow: 6 spaces. left = 0,1,2 ; right = 3,4,5
// 0 = 7money (cost1), 1 = free-resource (cost2), 2 = die-cost-reduction (cost5)
// 3 = per-grey (cost3), 4 = per-yellow (cost4), 5 = per-wonder (cost6)
pub const YELLOW_COST: [u8; 6] = [1, 2, 5, 3, 4, 6];
pub const YEL_7MONEY: usize = 0;
pub const YEL_FREE_RES: usize = 1;
pub const YEL_DIE_RED: usize = 2;
pub const YEL_PER_GREY: usize = 3;
pub const YEL_PER_YELLOW: usize = 4;
pub const YEL_PER_WONDER: usize = 5;

// Green: 3 rows x 3 spaces. cost table [row][col]
// row1: freeColor(0), 3pts(3), activate-white(6)
// row2: 2money(1), 4pts(5), activate-purple(5)
// row3: freeOfCharge(2), 5pts(3), activate-black(4)
pub const GREEN_COST: [[u8; 3]; 3] = [[0, 3, 6], [1, 5, 5], [2, 3, 4]];
pub const GREEN_POINTS: [[u8; 3]; 3] = [[0, 3, 0], [0, 4, 0], [0, 5, 0]];

// Purple area: 3 ordered spaces
pub const PURPLE_COST: [u8; 3] = [4, 5, 6];
pub const PURPLE_POINTS: [u8; 3] = [5, 6, 7];
