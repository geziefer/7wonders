# 7 Wonders Dice — Simulation Specification

A faithful rules model of the dice game "7 Wonders Dice", written to drive a
strategy-comparison simulator. The simulator plays many 1-vs-1 games between two
strategies and reports which performs better on average.

This document is the authoritative rules reference for the implementation. It
contains **no code** — only the state model, the move/resolution model, the
board configurations, and scoring.

---

## 1. Overview

- 1-vs-1 only (me + 1 opponent). The real game supports 2–7 players; we model two.
- Each round, a shared pool of **7 dice** is rolled. Every die also lands in a
  **cost compartment 0–3** (uniform 1/4), the coin cost to pick that die this round.
- Both players see the **same roll** and each pick **one die independently**.
  Dice are **non-exclusive**: both players may use the same die. No contention.
- Players mark spaces on their own board. Spaces cost resources (paid by *count*
  of marked resource slots) with any shortfall paid in coins.
- Completing a countable area grants a one-time **bonus action**. Using all 3
  bonus actions triggers the end of the game.

---

## 2. Dice

Seven active dice. Each is a 6-sided die; faces listed below. Compartment cost
(0–3) is rolled independently per die per round and is uniform.

Initial pool: `grey, grey, grey, red, blue, yellow, green`.

| Die            | Faces (6)                                                        |
|----------------|------------------------------------------------------------------|
| grey (×3)      | `R1, R2, R3, R4, R5, R6`                                          |
| red            | `ATK_L, ATK_L, ATK_R, ATK_R, DEF, DEF`                           |
| blue           | 6 distinct symbols: 3 **row** symbols, 3 **column** symbols       |
| yellow         | `MONEY, MONEY, LEFT, LEFT, RIGHT, RIGHT`                         |
| green          | 3 **row** symbols, each appearing twice                          |
| purple (guild) | `red, blue, yellow, green, resources, wonder`                    |
| black (spy)    | `red, blue, yellow, green, joker, resources`                     |
| white (gallery)| `red, blue, yellow, green, mult, mult`                           |

### 2.1 Special dice replacement

During the game each **grey** die can be permanently replaced by a special die:
purple, black, or white. Replacement is global and triggered by the **first**
player to mark that die's activation space in the green area. The replaced grey
die leaves the game forever; the pool always has exactly 7 active dice.

- A special die can be **used** by a player only if **that player** has marked
  the corresponding green activation space. Global activation only determines
  which physical die sits in the pool.
- Consequence: once a grey slot is replaced, a player who has not yet marked
  their own green activation space can use **neither** the (gone) grey die nor
  the (not-personally-activated) special die — that pool slot is dead for them
  until they catch up in green.
- All three specials can be activated → then **no resource (grey) die remains**.
  A player who was too slow on resources (and already spent any free-of-choice
  resource opportunities) can no longer gain resources. This is a core strategic
  tension.

### 2.2 Compartment cost and reductions

- Compartment cost (0–3) is paid in **coins only**, before using the die.
- Reductions apply to this cost (not to space resource costs):
  - Yellow **die-cost-reduction** space: −1.
  - A color flagged **free-of-charge** (green row3 effect, and the board's
    free-of-charge die color): that color's die costs **0** to pick.
- Floor at 0; never refunded.

---

## 3. Board

The physical layout is irrelevant; only the mechanics matter. All boards share
the same area structures; per-board customization is in §9.

Resource costs of spaces are paid by the **count** of marked resource slots
(0–6), never consumed. Shortfall is paid in coins:
`coins_needed = max(0, space_cost − resource_count)`. If coins can't cover it,
the mark is **illegal**.

### 3.1 Resources (grey) — NOT a countable area

- 6 resource slots `R1..R6`, each with a **board-specific cost** (order matters).
- A grey die face `Rn` marks slot `Rn` specifically. No ordering among slots.
- Exactly 6 exist; each markable once; none ever returns.
- If several dice show the same resource, that's irrelevant — a slot is a slot.
- Marking a resource slot still costs its resource/coin price like any space.
- Resources never count toward area completion or bonus actions.

### 3.2 Red (two sides: L and R)

Each side has its own ordered tracks:
- **Attack**: 4 ordered spaces, cost `[2,3,5,6]`, points `[3,4,5,6]`.
- **Defense**: 2 ordered spaces.
  - Left defense: cost `[3,4]`, points `[3,4]`.
  - Right defense: cost `[2,5]`, points `[2,5]`.
  - (Defense cost and points are equal per space; fixed on all boards.)

Die faces: `ATK_L`/`ATK_R` advance that side's attack; `DEF` advances **either**
side's defense (player chooses). Tracks are strictly in order.

**Defense → opponent attack reduction (crossed/mirror mapping):**
- My **left** attack points are reduced by the count of my opponent's **right**
  defense spaces.
- My **right** attack points are reduced by the count of my opponent's **left**
  defense spaces.
- Reduction is 0, 1, or 2 (one per defense space on the mirrored side).
- Minimum attack points is 3 (first attack space), so reduced points stay ≥ 1.
- **Locked at marking time**: attack points are fixed when the attack space is
  marked, using the opponent's defense from the **turn-start snapshot** (§5.5) —
  the situation visible before the player began acting this turn. This is the
  only value that must be stored at mark time; all other points are computed at
  game end.

**Completion**: left red and right red complete **separately**; each counts as
its own completed area (and each can fire its own bonus action). Completing a
side requires all 6 of its spaces (4 attack + 2 defense).

### 3.3 Blue (3×3 matrix, 8 real cells)

Coordinates `(x=col, y=row)`. Reachable by a die symbol that matches the cell's
row **or** column; no ordering. Each cell has an individual cost; points equal
its column point value.

Cell costs:

| (x,y)  | cost | (x,y)  | cost | (x,y)  | cost |
|--------|------|--------|------|--------|------|
| (0,0)  | 1    | (1,0)  | 3    | (2,0)  | 4    |
| (0,1)  | 2    | (1,1)  | 3    | (2,1)  | 6    |
| (0,2)  | 4    | (1,2)  | 5    | (2,2)  | —    |

Points (derived per original row listing):
- row 0: points `3,4,5`  (cells (0,0),(1,0),(2,0))
- row 1: points `4,4,5`  (cells (0,1),(1,1),(2,1))
- row 2: points `5,5`    (cells (0,2),(1,2))

The cell **(2,2)** does not exist in the matrix. It represents a **+3 bonus**
awarded only to the **first** player (or both, if in the same round) to mark all
8 real cells. Later completion is still a completion but earns **no** +3.

**Completion**: blue is complete at the **8 real cells**; the +3 bonus is not
required for and does not affect completion.

### 3.4 Yellow (6 spaces, no order)

A yellow die `LEFT`/`RIGHT` face only chooses which set of 3 is selectable; any
unmarked space in that set may be marked. `MONEY` face marks nothing and grants
**7 coins** (repeatable whenever rolled; independent of the 7money space).

- **Left set**:
  - `7money` (cost 1): on marking, +7 coins.
  - `free-resource` (cost 2): grants a one-time free-of-choice to mark any unmarked
    resource slot (you still pay that slot's resource/coin cost).
  - `die-cost-reduction` (cost 5): permanent −1 to die compartment cost.
- **Right set**:
  - `per-grey` (cost 3): immediate coins = current resource-slot count.
  - `per-yellow` (cost 4): immediate coins = current yellow-space count (incl. itself).
  - `per-wonder` (cost 6): immediate coins = 2 × current wonders built.

**Yellow scoring at game end (important):**
- The three fixed spaces (`7money`, `free-resource`, `die-cost-reduction`) score
  **0 points** — their value is only their effect.
- `per-yellow` → points = total yellow spaces marked at end (incl. itself), max 6.
- `per-grey` → points = resource slots marked at end (×1), max 6.
- `per-wonder` → points = 2 × wonders built at end, max 6.
- Maximum possible yellow = 6 + 6 + 6 = **18**.

**Completion**: all 6 yellow spaces.

### 3.5 Green (3 rows × 3 spaces, each row in order)

A green die symbol selects the **row**; within a row, spaces are marked strictly
left to right. Referenced colors are **board-specific** (see §9).

| Row | Space 1 (cost)                         | Space 2 (cost) | Space 3 (cost)            |
|-----|----------------------------------------|----------------|---------------------------|
| 1   | free-of-choice color `freeColor` (0)   | 3 points (3)   | activate **white** (6)    |
| 2   | 2-money-per-`twoMoneyColor` (1)        | 4 points (5)   | activate **purple** (5)   |
| 3   | free-of-charge `freeOfChargeColor` (2) | 5 points (3)   | activate **black** (4)    |

Effects:
- **free-of-choice color** (row1 space1): one-time free-of-choice mark in
  `freeColor` (pay the target space's resource cost; no die needed).
- **2-money-per-color** (row2 space1): from now on, each time you **pick a die of
  `twoMoneyColor`** you gain 2 coins (granted at the time of taking the die, can
  be billed against that turn's costs). Does **not** apply to color marks made via
  free-of-choice/black/white/wonder — only to actually taking that colored die.
  Not retroactive.
- **free-of-charge color** (row3 space1): permanent — picking a die of
  `freeOfChargeColor` costs 0 compartment coins, regardless of compartment. Does
  not affect the subsequent action's resource cost.
- **activation spaces** (row*, space3): marking it is this player's entitlement
  to use the corresponding special die; the first player to mark it also globally
  swaps the physical grey die for the special die.
- **point spaces** (row1 s2 = 3, row2 s2 = 4, row3 s2 = 5): score those points.

**Completion**: all 9 green spaces.

### 3.6 Purple area (own 3 ordered spaces)

The purple **area** has 3 ordered spaces, cost `[4,5,6]`, points `[5,6,7]`.

Advancement is driven by the **purple die (guild)**. Every one of its 6 faces is
a **comparison category**, and they all work the same way: the face names a
category, and you may mark the next (ordered) purple space **only if your count
in that category is strictly greater than the opponent's**. Categories:

- `red` → red spaces marked (both sides summed)
- `blue` → blue spaces marked
- `yellow` → yellow spaces marked
- `green` → green spaces marked
- `resources` → resource slots filled
- `wonder` → wonders built

There is nothing special about the color faces vs. the resources/wonder faces —
all six compare a count and, if you lead, let you mark the next purple space
(paying its cost). Opponent and self counts are taken from the **turn-start
snapshot** (see §5.5).

**Completion**: all 3 purple spaces.

### 3.7 White area (6 spaces, no order, all cost 0)

Reached only via the **white die** (and only if the player has activated white).
Faces:
- color face (`red/blue/yellow/green`): marks the matching white color-space
  (cost 0) **and** grants a one-time **double free-of-choice** in that color
  (two marks in that color area, each paying its own resource cost).
- `mult` face: marks one of the 2 multiplier spaces (cost 0).

Each white space is markable exactly once. If a white color-space is already
marked and that face is rolled again, the white die simply **cannot be used**
for it that round.

**White scoring at game end:**
`white_points = (multiplier spaces marked: 0/1/2) × (total white spaces marked,
including the multiplier spaces)`.
- 0 multipliers → 0 points regardless.
- 4 colors + 1 mult → 1 × 5 = 5.
- all 6 → 2 × 6 = 12.

**Completion**: all 6 white spaces.

### 3.8 Wonder (3 ordered spaces, board-specific)

No die advances wonders; a player may **build the next wonder space instead of
using a die** on their turn, paying its resource cost. Wonders cannot advance by
any other means. The 3rd space is always worth 7 points on every board; spaces 1
and 2 vary (points and/or effects) per board (§9).

Wonder effects that grant a free-of-choice color/resource execute **immediately**
upon marking that wonder space and constitute an extra, color-restricted action
(no die, no "take 3 coins", no additional wonder within that sub-action).

**Completion**: all 3 wonder spaces.

---

## 4. Coins

- Start: **7 coins**.
- Spend coins to pick dice (compartment cost) and to cover resource shortfalls.
- Gain coins via:
  - Yellow `MONEY` die face: +7 (repeatable).
  - Yellow `7money` space: +7 (once).
  - Yellow scaling spaces (`per-grey`, `per-yellow`, `per-wonder`): immediate, per §3.4.
  - Green `2-money-per-color`: +2 each time the matching colored die is picked.
  - Board wonder effects granting coins (immediate).
  - **Take 3 coins** turn action (see §5).
  - Bonus action "take 7 coins".
- Coin gains tied to a turn's die pick (the 2-money reward) are credited **before**
  paying that turn's costs and may be billed against them.

---

## 5. Turn structure

Each round: one shared roll of the 7 active dice (face + compartment). Both
players take exactly one **primary action**, independently, from:

1. **Use a die** — pick one rolled die (if entitled and affordable), resolve its
   face into a concrete mark.
2. **Build wonder** — mark the next ordered wonder space (no die), pay its cost.
3. **Take 3 coins** — always legal; marks nothing. (Usually an emergency move.)

Picks are independent (dice non-exclusive). The implementation may resolve
players sequentially, but all opponent-relative evaluations (attack reduction,
purple comparison) use the **turn-start snapshot** (§5.5).

### 5.5 Turn-start snapshot (opponent-relative evaluations)

A **turn** is a player's full primary action plus any cascaded bonus actions and
double moves triggered by it. The official purple note — *spaces crossed off
during the current turn do not count* — is generalized to all opponent-relative
evaluations:

- At the start of a player's turn, freeze a snapshot of **both** players' counts
  (red both sides, blue, yellow, green, resources, wonders built, and each
  defense side).
- All comparisons during that entire turn — purple-area leads AND red
  attack-reduction locking — use this frozen snapshot, **including during
  cascaded bonus actions**. Spaces the active player crosses off earlier in the
  same turn do not raise their own comparison counts until the turn ends.
- The snapshot refreshes at the start of the next turn.

### 5.1 Resolving a die face to a mark

- grey `Rn` / special `resources` → mark a resource slot (`Rn` fixed for grey;
  free choice of unmarked slot for purple/black `resources`).
- red `ATK_L`/`ATK_R` → next attack space on that side; `DEF` → next defense
  space on a chosen side.
- blue symbol → an unmarked cell in that symbol's row or column.
- yellow `MONEY` → +7 coins, no mark; `LEFT`/`RIGHT` → an unmarked space in that set.
- green symbol → next ordered space in that row.
- purple (guild) — ALL six faces drive a **purple-area** mark via comparison
  (§3.6): `red/blue/yellow/green/resources/wonder` each name a comparison
  category; if you lead the opponent (turn-start snapshot) in that category, mark
  the next ordered purple space. The purple die does NOT mark color areas,
  resources, or wonders directly.
- black (spy) `red/blue/yellow/green` → one mark in that color area;
  `joker` → one mark in any chosen color area; `resources` → a resource slot.
- white (gallery) color → mark white color-space + one-time double move in that
  color; `mult` → mark a multiplier space.

### 5.2 Legality gates (in order)

1. Special-die entitlement (`can_use_*`) for purple/black/white.
2. Target space exists, is unmarked, respects ordering.
3. Die-cost payable: `coins ≥ max(0, compartment − reductions)`, after crediting
   any 2-money color reward for taking that colored die.
4. Space resource cost payable: `coins ≥ max(0, space_cost − resource_count)`.
5. Purple area: `my_count(category) > opp_count(category)`, both taken from the
   **turn-start snapshot** (§5.5). Category = the purple die face.

Die-specific "already complete" rules:
- **Black** die **cannot be chosen** if the face's color area is already complete
  (joker: cannot be chosen only if all four color areas are complete).
- **White** die cannot be chosen if its target white space is unavailable; but if
  the white color-space is markable and only 1 space remains in that color area,
  the mark plus a **single** (not double) move is allowed — the pick is legal.

### 5.3 Payment / reward ordering (per turn)

1. Apply die-cost reductions.
2. Credit 2-money color reward (if taking a die of `twoMoneyColor`).
3. Pay die compartment cost (coins).
4. Perform the mark; pay the space's resource/coin gap.
5. Grant immediate coins from the marked space (yellow 7, scaling spaces, wonder
   board-coins). (Green 2-money is already handled at step 2 by definition.)

### 5.4 Cascades, bonus actions, and the "already-complete" edge case

- After **every** mark (including cascaded free-of-choice and double moves),
  re-check each countable area for new completion.
- Each newly completed countable area grants one **bonus-action right**. The
  player immediately chooses one **unused** option from:
  1. take **7 coins**,
  2. one free-of-choice mark in **R/B/Y/G**,
  3. take a **2nd die** (a full normal primary action: pick, pay, mark).
  Options 2 and 3 can themselves cause completions → further bonus rights,
  chaining until no new completion or all 3 bonus actions are spent.
- **Already-complete edge case** depends on the source of the action:
  - A **bonus/free-of-choice granted** by a wonder effect or the green row1
    free-color space: if the target area is already full, **nothing happens**
    (it fizzles). For a double move with only 1 space left, only 1 is marked.
  - A **black die** facing an already-complete color: **illegal pick** (can't be
    chosen at all) — not a fizzle.
  - A **white die** whose white space is markable but whose color area has only 1
    space left: legal; mark + single move.

Countable areas (for completion/bonus): **redL, redR, blue(8), yellow(6),
green(9), purple(3), white(6), wonder(3)**. Resources never count.

---

## 6. End of game

- When a player's **bonus actions used reaches 3** (⇒ ≥3 completed areas),
  the end is triggered.
- The current round is fully resolved. Then **exactly one** more full round is
  played under normal rules (both players, including the trigger-er). That final
  round grants no further special end effects — a player may still complete more
  areas, but no additional bonus actions matter for ending (already ended).
- After the final round, scores are totaled.

---

## 7. Scoring

Per player, sum:
- **Red**: each marked attack space = its **locked** points; each marked defense
  space = its track points.
- **Blue**: sum of marked cells' points, plus **+3** if first (or tied-first) to
  complete all 8.
- **Yellow**: per §3.4 (fixed spaces 0; scaling spaces per their end counts).
- **Green**: point spaces (3/4/5) only; effect/activation spaces score 0.
- **Purple**: marked spaces' points (5/6/7).
- **White**: `mult_marked × total_white_marked` (0 if no multiplier).
- **Wonder**: board-specific points per marked space (3rd always 7).

**Tiebreak**: higher total points wins → else higher coins → else draw.

---

## 8. Match / shared state (model summary)

Shared:
- `active_dice`: the 7 current die types (grey slots swap to specials on first
  global activation).
- `global_activated`: which specials have replaced a grey slot.
- `blue_first_completed_by`: none / me / opp / both (for the +3).
- `round_number`, `end_triggered`, `end_trigger_round`.
- Per round: 7 `(face, compartment)` pairs, uniform; same roll for both players.

Per player:
- `coins` (start 7).
- `resources_marked[6]` → `resource_count` = sum (0–6).
- Red per side: `attack_filled 0–4`, `defense_filled 0–2`, plus
  `attack_points_locked[]` per side.
- `blue_marked[8]`, `blue_bonus_awarded`.
- `yellow_marked[6]`.
- `green_marked[3][3]` (row order enforced).
- `purple_filled 0–3`.
- `white_color_marked[4]`, `white_mult_marked 0–2`.
- `wonder_filled 0–3`.
- Entitlements: `can_use_white/purple/black`.
- Permanent modifiers: `die_cost_reduction`, `free_of_charge_colors`,
  `two_money_color`.
- `bonus_actions_used 0–3`, `completed_areas` set (fire each bonus once).

---

## 9. Board configurations (B1–B7)

At game start each player is dealt a distinct board (no duplicates). Shared green
row layout is in §3.5; per board we list the green **colors**, the resource-slot
**costs** (order = R1..R6), and the three **wonder** spaces (3rd always 7 pts,
cost 6).

> Green colors key: `freeColor` (row1 s1 free-of-choice), `twoMoneyColor`
> (row2 s1 2-coins-per-pick), `freeOfChargeColor` (row3 s1 permanent die-cost
> waiver). These are the board's "free color / 2-money gain / free-of-charge die".

### B1
- Resource costs (R1..R6): `0,0,0,1,1,1`
- Green: freeColor = **yellow**, twoMoneyColor = **blue**, freeOfChargeColor = **red**
- Wonder: 1) 4 pts, cost 4 · 2) 4 pts, cost 4 · 3) 7 pts, cost 6

### B2
- Resource costs: `0,0,0,1,0,2`
- Green: freeColor = **red**, twoMoneyColor = **blue**, freeOfChargeColor = **green**
- Wonder: 1) free resource, cost 2 · 2) free resource + 3 pts, cost 4 · 3) 7 pts, cost 6

### B3
- Resource costs: `0,0,0,0,1,2`
- Green: freeColor = **red**, twoMoneyColor = **green**, freeOfChargeColor = **yellow**
- Wonder: 1) free-of-choice blue **or** yellow, cost 3 · 2) free-of-choice red **or**
  green + 3 pts, cost 5 · 3) 7 pts, cost 6

### B4
- Resource costs: `0,0,0,1,2,0`
- Green: freeColor = **blue**, twoMoneyColor = **red**, freeOfChargeColor = **green**
- Wonder: 1) 3 pts + 3 coins, cost 3 · 2) 3 pts + 4 coins, cost 4 · 3) 7 pts, cost 6

### B5
- Resource costs: `0,0,0,2,0,1`
- Green: freeColor = **yellow**, twoMoneyColor = **red**, freeOfChargeColor = **blue**
- Wonder: 1) free-of-choice red, cost 3 · 2) free-of-choice red, cost 3 · 3) 7 pts, cost 6

### B6
- Resource costs: `0,0,0,0,2,1`
- Green: freeColor = **blue**, twoMoneyColor = **green**, freeOfChargeColor = **yellow**
- Wonder: 1) use a die free-of-charge, cost 3 · 2) use a die free-of-charge + 3 pts,
  cost 4 · 3) 7 pts, cost 6

### B7
- Resource costs: `0,0,0,2,1,0`
- Green: freeColor = **green**, twoMoneyColor = **yellow**, freeOfChargeColor = **red**
- Wonder: 1) free-of-choice green, cost 2 · 2) free-of-choice green, cost 4 · 3) 7 pts, cost 6

---

## 10. Strategies & experiment

Both strategies are explicit heuristic policies (not optimal play). Each policy,
given the current match state + the rolled pool, returns a primary action and
all bonus-action / cascade choices. Results reflect "this encoding of A vs. this
encoding of B under these rules," not game-theoretic truth. Policies are kept
auditable and tweakable.

### 10.1 Strategy A — "Builder" (long game, maximize points)

Guiding idea: score points every round to stay ahead or within overtaking range,
stretch the game out, and win with a large point total (often via a late
dice-independent cascade).

Policy:
1. **Early resources** up to a target of **5** (not 6): via grey dice, yellow
   `free-resource`, board free-of-choice. Prioritized while resource_count < 5
   and the game is early.
2. **Coin hygiene:** avoid dropping to a coin level that blocks desirable moves;
   acquire green `2-money-per-color` early.
3. **Enable white early:** push green row 1 to completion to activate the white
   die (extra option, double moves, points).
4. **Blue focus:** prioritize blue marks (cheap, high-value); aim to be first to
   complete blue for +3 (35 cell pts + 3 = 38; in 2-player the +3 is effectively
   a 6-point swing).
5. **Die choice rule:** when picking a die, **prefer point-scoring spaces over
   long-term-advantage spaces**.
6. **Double moves** (white) when worthwhile — skip if the white die sits in a
   high compartment (e.g. 3) and coins are not comfortable.
7. **Never close the wonder** until the very end (it is dice-independent, so it
   is always available as a guaranteed final move).
8. **Reserve a free-of-choice bonus for the end** so the final burst doesn't
   depend on the dice roll.
9. **Don't rush to end:** stay at ≤2 completed areas during normal play. Because
   the simulator can see the opponent's score, trigger the end-burst when either
   (a) Builder is comfortably ahead and can finish, or (b) the opponent is about
   to end (≥2 completed areas) — then cascade wonder-close + reserved
   free-of-choice / 2nd-die to close multiple areas in one turn.
10. **Bonus-action preference:** generally take the option that advances points /
    the burst; take 7 coins when coin-starved.

Wonder note: boards whose wonders grant extra **actions / free-of-choice** (not
just points) suit Builder better; the pure-points wonder board is least
preferred (qualitative expectation to verify in results).

### 10.2 Strategy B — "Rush" (speed / money / tempo)

Guiding idea: finish 3 areas fast (typically wonder + yellow + one red side),
funded by money, with minimal resources, and trigger the end before the
opponent's slower engine pays off.

Policy:
1. **No fixed completion order**; wonder is usually easiest (dice-independent),
   then yellow, then one red side — greedy-closest among these three targets.
2. **Yellow money first:** rush yellow (`MONEY` face early, `7money` space,
   scaling spaces) to fund coin-paid resource gaps.
3. **Few resources:** cap ~3 (occasionally 4); mark a resource only when it costs
   **no coin gap** (cost ≤ current resource_count); otherwise skip and pay coins
   for shortfalls later.
4. **Red side:** don't care which; chase whichever attack face appears, grab
   early attacks (ideally before the opponent plays defense), then concentrate
   the defense and remaining attacks on the faster-advancing side.
5. **Ignore blue, green, specials (purple/black/white) entirely** — never spend
   turns activating them or scoring green points.
6. **7-yellow die face** only in a very early phase (it costs a mark); later,
   money is expected to arrive by other means, so don't waste moves on it.
7. **Bonus-action preference:** prefer the **2nd die** (advances a target area)
   or **7 coins**; **never** take the green option; avoid wasting bonuses.
8. **Goal:** reach 3 completed areas and trigger end with a modest-but-sufficient
   point + coin total.

### 10.3 Experiment design

- **Board assignment:** random **distinct** boards per match (wide coverage over
  all 42 ordered board pairs). ME = player-1 slot for bookkeeping only; there is
  no turn-order advantage (simultaneous, non-exclusive dice).
- **Head-to-head:** A assigned one random board, B the other, no duplicate.
- **RNG:** seeded, reproducible. The roll (faces + compartments) is shared by
  both players each round, per the rules.
- **Volume:** configurable; runs are **resumable/append-mode** — a results file
  accumulates across invocations so the user can keep adding games (e.g. run
  overnight) and the aggregate statistics update rather than reset.
- **Metrics reported:** A win-rate, B win-rate, draw-rate; mean & distribution of
  final score for each; mean margin; mean game length (rounds); mean completed
  areas each; and per-area average point contribution (for later qualitative
  observations). Confidence narrows as the accumulated game count grows.
- **Sanity baselines (pre-flight):** before trusting the head-to-head, run each
  strategy vs. a trivial greedy/random bot to confirm each behaves as intended
  (e.g. Rush ends games fast; Builder scores high and stretches length).

### 10.4 Caveat

Outcomes are sensitive to the explicit tie-break rules above (A's stall/burst
timing; B's completion order and resource cap). All such rules live in code in a
readable form so they can be audited and adjusted; a surprising result should
prompt inspection of the relevant decision rule before being accepted.

*Phase 2 (general observations / adaptive bots) is deferred per the user's
request to focus on this specific A-vs-B comparison first.*
