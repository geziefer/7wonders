//! Graphical single-game viewer.
//!
//!   cargo run --release --bin viz            (opens http://localhost:8080)
//!   cargo run --release --bin viz -- 9000    (other port)
//!
//! A tiny local web server (std only) serves one HTML page. The page asks for
//! a game via /game?a=<tag>&b=<tag>&seed=<n>; the server plays it with the real
//! engine and returns every round (dice, decisions, board states) as JSON.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use sevenwonders_dice::engine::*;
use sevenwonders_dice::game::{apply_activations, roll};
use sevenwonders_dice::player::*;
use sevenwonders_dice::rng::Rng;
use sevenwonders_dice::trace::{color_name, describe_diff, die_kind_name, face_label, Marks};
use sevenwonders_dice::turn::Turn;
use sevenwonders_dice::types::*;
use sevenwonders_dice::{make_strategy, strat_name};

const PAGE: &str = include_str!("viz.html");
const AREA_NAMES: [&str; 8] = ["red left", "red right", "blue", "yellow", "green", "purple", "white", "wonder"];

// ---------------------------------------------------------------------
// Decision recorder: wraps a strategy and logs everything it decides.
// ---------------------------------------------------------------------

struct Rec<'a> {
    inner: &'a mut dyn Strategy,
    log: Vec<String>,
    slots: Vec<usize>, // pool indices of dice this player used this round
}

fn target_label(t: Target) -> String {
    let side = |s: usize| if s == 0 { "left" } else { "right" };
    let ynames = ["7 coins", "free resource", "die cost -1", "coins/resource", "coins/yellow", "2 coins/wonder"];
    match t {
        Target::ResourceSlot(s) => format!("resource R{}", s + 1),
        Target::RedAttack(s) | Target::ColorArea(_, ColorTarget::RedAttack(s)) => format!("red attack {}", side(s)),
        Target::RedDefense(s) | Target::ColorArea(_, ColorTarget::RedDefense(s)) => format!("red defense {}", side(s)),
        Target::BlueCell(i) | Target::ColorArea(_, ColorTarget::BlueCell(i)) => {
            let (x, y) = blue_xy(i);
            format!("blue row {} col {}", y + 1, x + 1)
        }
        Target::YellowSpace(i) | Target::ColorArea(_, ColorTarget::YellowSpace(i)) => format!("yellow [{}]", ynames[i]),
        Target::GreenSpace(r, c) | Target::ColorArea(_, ColorTarget::GreenSpace(r, c)) => {
            format!("green row {} spot {}", r + 1, c + 1)
        }
        Target::PurpleNext => "purple (next spot)".into(),
        Target::WhiteColor(c) => format!("white {} (double move)", color_name(c)),
        Target::WhiteMult => "white multiplier".into(),
        Target::Wonder => "wonder".into(),
        Target::None => "+7 coins (yellow money face)".into(),
    }
}

fn die_label(r: &Rolled) -> String {
    format!("{} die '{}' [cost {}]", die_kind_name(r.kind), face_label(r), r.compartment)
}

fn action_label(ctx: &Ctx, a: &Action) -> String {
    match *a {
        Action::UseDie { slot, target } => format!("{} → {}", die_label(&ctx.pool[slot]), target_label(target)),
        Action::BuildWonder => format!("build wonder spot {}", ctx.me.wonder + 1),
        Action::TakeThreeCoins => "take 3 coins".into(),
    }
}

impl Strategy for Rec<'_> {
    fn choose_action(&mut self, ctx: &Ctx) -> Action {
        let a = self.inner.choose_action(ctx);
        self.log.push(action_label(ctx, &a));
        if let Action::UseDie { slot, .. } = a {
            self.slots.push(slot);
        }
        a
    }
    fn choose_bonus(&mut self, ctx: &Ctx, area: usize) -> Option<BonusChoice> {
        let b = self.inner.choose_bonus(ctx, area);
        let name = match b {
            Some(BonusChoice::SevenCoins) => "7 coins",
            Some(BonusChoice::FreeColor) => "free-of-choice",
            Some(BonusChoice::SecondDie) => "2nd die",
            None => "none",
        };
        self.log.push(format!("{} complete → bonus: {}", AREA_NAMES[area], name));
        b
    }
    fn choose_free_choice(&mut self, ctx: &Ctx, colors: &[Color]) -> Option<(Color, ColorTarget)> {
        let c = self.inner.choose_free_choice(ctx, colors);
        let cols: Vec<&str> = colors.iter().map(|&c| color_name(c)).collect();
        let what = c.map_or("nothing (fizzles)".into(), |(col, ct)| target_label(Target::ColorArea(col, ct)));
        self.log.push(format!("free-of-choice ({}) → {}", cols.join("/"), what));
        c
    }
    fn choose_bonus_die(&mut self, ctx: &Ctx) -> Option<Action> {
        let a = self.inner.choose_bonus_die(ctx);
        match a {
            Some(ref act) => {
                self.log.push(format!("2nd die: {}", action_label(ctx, act)));
                if let Action::UseDie { slot, .. } = *act {
                    self.slots.push(slot);
                }
            }
            None => self.log.push("2nd die: nothing".into()),
        }
        a
    }
    fn choose_double_move(&mut self, ctx: &Ctx, color: Color) -> Option<(Color, ColorTarget)> {
        let c = self.inner.choose_double_move(ctx, color);
        let what = c.map_or("nothing".into(), |(col, ct)| target_label(Target::ColorArea(col, ct)));
        self.log.push(format!("double move {} → {}", color_name(color), what));
        c
    }
    fn choose_free_resource(&mut self, ctx: &Ctx) -> Option<usize> {
        let s = self.inner.choose_free_resource(ctx);
        self.log.push(format!("free resource → {}", s.map_or("none".into(), |s| format!("R{}", s + 1))));
        s
    }
}

// ---------------------------------------------------------------------
// Minimal JSON helpers
// ---------------------------------------------------------------------

fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn jarr<T, F: Fn(&T) -> String>(v: &[T], f: F) -> String {
    format!("[{}]", v.iter().map(f).collect::<Vec<_>>().join(","))
}

fn board_json(b: &BoardConfig) -> String {
    let effect = |e: WonderEffect| match e {
        WonderEffect::None => String::new(),
        WonderEffect::Coins(n) => format!("+{} coins", n),
        WonderEffect::FreeResource => "free resource".into(),
        WonderEffect::FreeChoice(cols) => {
            format!("free {}", cols.iter().map(|&c| color_name(c)).collect::<Vec<_>>().join("/"))
        }
        WonderEffect::FreeDie => "free die".into(),
    };
    format!(
        "{{\"id\":{},\"res\":{},\"free\":{},\"money\":{},\"charge\":{},\"wonders\":{}}}",
        b.id,
        jarr(&b.resource_costs, |c| c.to_string()),
        js(color_name(b.free_color)),
        js(color_name(b.two_money_color)),
        js(color_name(b.free_of_charge_color)),
        jarr(&b.wonders, |w| format!(
            "{{\"cost\":{},\"points\":{},\"effect\":{}}}",
            w.cost,
            w.points,
            js(&effect(w.effect))
        ))
    )
}

fn state_json(p: &Player) -> String {
    let b = |v: &bool| v.to_string();
    let n = |v: &u8| v.to_string();
    format!(
        "{{\"coins\":{},\"score\":{},\"bd\":{},\"res\":{},\"ra\":{},\"rd\":{},\"rl\":{},\"blue\":{},\"bb\":{},\
         \"y\":{},\"g\":{},\"p\":{},\"wc\":{},\"wm\":{},\"w\":{},\"bt\":{},\"can\":[{},{},{}],\"done\":{}}}",
        p.coins,
        p.score(),
        jarr(&p.score_breakdown(), |x| x.to_string()),
        jarr(&p.res, b),
        jarr(&p.red_attack, n),
        jarr(&p.red_defense, n),
        jarr(&p.red_attack_locked, |s| jarr(s, n)),
        jarr(&p.blue, b),
        p.blue_bonus,
        jarr(&p.yellow, b),
        jarr(&p.green, |r| jarr(r, b)),
        p.purple,
        jarr(&p.white_color, b),
        p.white_mult,
        p.wonder,
        jarr(&p.bonus_taken, b),
        p.can_white,
        p.can_purple,
        p.can_black,
        jarr(&p.area_completed, b),
    )
}

// ---------------------------------------------------------------------
// Play and record one game
// ---------------------------------------------------------------------

struct TurnRec {
    log: Vec<String>,
    slots: Vec<usize>,
    marked: String,
    coins0: i32,
    coins1: i32,
    score0: i32,
}

fn play_turn(
    strat: &mut dyn Strategy,
    me: &mut Player,
    opp: &Player,
    turn: &Turn,
) -> TurnRec {
    let before = Marks::of(me);
    let (coins0, score0) = (me.coins, me.score());
    let mut rec = Rec { inner: strat, log: Vec::new(), slots: Vec::new() };
    turn.execute(&mut rec, me, opp);
    let marked = describe_diff(&before, &Marks::of(me), me.coins - coins0);
    TurnRec { log: rec.log, slots: rec.slots, marked, coins0, coins1: me.coins, score0 }
}

fn record_game(tag_a: char, tag_b: char, seed: u64) -> String {
    let mut rng = Rng::seed_from_u64(seed);
    let ia = rng.below(7) as usize;
    let mut ib = rng.below(7) as usize;
    while ib == ia {
        ib = rng.below(7) as usize;
    }
    let mut sa = make_strategy(tag_a);
    let mut sb = make_strategy(tag_b);
    // Fresh RNG for the game itself, same as `sim --trace --seed N`, so a seed
    // shows the identical game in both tools.
    let mut rng = Rng::seed_from_u64(seed);
    let mut pa = Player::new(BOARDS[ia]);
    let mut pb = Player::new(BOARDS[ib]);
    let mut active = [
        DieKind::Grey, DieKind::Grey, DieKind::Grey,
        DieKind::Red, DieKind::Blue, DieKind::Yellow, DieKind::Green,
    ];
    let initial = format!("[{},{}]", state_json(&pa), state_json(&pb));

    let mut rounds: Vec<String> = Vec::new();
    let mut round = 0u32;
    let mut end_triggered = false;

    loop {
        round += 1;
        apply_activations(&mut active, &pa, &pb);
        let pool = roll(&active, &mut rng);
        let snap_a = Snapshot::of(&pa);
        let snap_b = Snapshot::of(&pb);
        let blue_a = pa.area_completed[AREA_BLUE];
        let blue_b = pb.area_completed[AREA_BLUE];
        let is_last = end_triggered;
        let mut notes: Vec<String> = Vec::new();

        let ta = {
            let t = Turn { snap_me: snap_a, snap_opp: snap_b, pool: &pool, round,
                opp_completed: pb.completed_area_count(), is_last_round: is_last };
            play_turn(sa.as_mut(), &mut pa, &pb, &t)
        };
        let tb = {
            let t = Turn { snap_me: snap_b, snap_opp: snap_a, pool: &pool, round,
                opp_completed: pa.completed_area_count(), is_last_round: is_last };
            play_turn(sb.as_mut(), &mut pb, &pa, &t)
        };

        let a_new = !blue_a && pa.area_completed[AREA_BLUE];
        let b_new = !blue_b && pb.area_completed[AREA_BLUE];
        if !pa.blue_bonus && !pb.blue_bonus {
            if a_new {
                pa.blue_bonus = true;
            }
            if b_new {
                pb.blue_bonus = true;
            }
            match (a_new, b_new) {
                (true, true) => notes.push("Both complete blue first: +3 each".into()),
                (true, false) => notes.push("Me: blue completed first: +3".into()),
                (false, true) => notes.push("Opponent: blue completed first: +3".into()),
                _ => {}
            }
        }
        let mut triggered_now = false;
        if !end_triggered && (pa.bonus_used >= 3 || pb.bonus_used >= 3) {
            end_triggered = true;
            triggered_now = true;
            let who = if pa.bonus_used >= 3 { "Me" } else { "Opponent" };
            notes.push(format!("END TRIGGERED by {} (3rd bonus action) - one final round follows", who));
        }

        let pool_json = jarr(&pool, |r| {
            format!("{{\"kind\":{},\"face\":{},\"cost\":{}}}", js(die_kind_name(r.kind)), js(&face_label(r)), r.compartment)
        });
        let turn_json = |t: &TurnRec, p: &Player| {
            format!(
                "{{\"log\":{},\"slots\":{},\"marked\":{},\"coins0\":{},\"coins1\":{},\"score0\":{},\"state\":{}}}",
                jarr(&t.log, |s| js(s)),
                jarr(&t.slots, |s| s.to_string()),
                js(&t.marked),
                t.coins0,
                t.coins1,
                t.score0,
                state_json(p)
            )
        };
        rounds.push(format!(
            "{{\"round\":{},\"final\":{},\"trigger\":{},\"pool\":{},\"players\":[{},{}],\"notes\":{}}}",
            round,
            is_last,
            triggered_now,
            pool_json,
            turn_json(&ta, &pa),
            turn_json(&tb, &pb),
            jarr(&notes, |s| js(s))
        ));

        if is_last || round >= 400 {
            break;
        }
    }

    let (sa_, sb_) = (pa.score(), pb.score());
    let winner = if sa_ != sb_ {
        if sa_ > sb_ { "me" } else { "opp" }
    } else if pa.coins != pb.coins {
        if pa.coins > pb.coins { "me" } else { "opp" }
    } else {
        "draw"
    };
    format!(
        "{{\"seed\":{},\"players\":[{{\"name\":{},\"board\":{}}},{{\"name\":{},\"board\":{}}}],\
         \"initial\":{},\"rounds\":[{}],\"winner\":{}}}",
        seed,
        js(strat_name(tag_a)),
        board_json(&pa.board),
        js(strat_name(tag_b)),
        board_json(&pb.board),
        initial,
        rounds.join(","),
        js(winner)
    )
}

// ---------------------------------------------------------------------
// HTTP server
// ---------------------------------------------------------------------

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| {
        let mut it = kv.splitn(2, '=');
        (it.next() == Some(key)).then(|| it.next().unwrap_or(""))
    })
}

fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        ctype,
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body.as_bytes());
}

fn handle(mut s: TcpStream) {
    let mut buf = [0u8; 4096];
    let n = s.read(&mut buf).unwrap_or(0);
    let req = String::from_utf8_lossy(&buf[..n]);
    let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    match route {
        "/" => respond(&mut s, "200 OK", "text/html; charset=utf-8", PAGE),
        "/game" => {
            let tag = |k: &str, d: char| query_param(query, k).and_then(|v| v.chars().next()).unwrap_or(d);
            let seed = query_param(query, "seed")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or_else(|| {
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64 % 1_000_000)
                        .unwrap_or(1)
                });
            let body = record_game(tag("a", 'b'), tag("b", 'a'), seed);
            respond(&mut s, "200 OK", "application/json", &body);
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found"),
    }
}

fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(8080);
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on port {}: {}", port, e);
            std::process::exit(1);
        }
    };
    let url = format!("http://localhost:{}", port);
    println!("7 Wonders Dice viewer running at {}  (Ctrl+C to stop)", url);
    let _ = std::process::Command::new("open").arg(&url).spawn();
    for stream in listener.incoming().flatten() {
        handle(stream);
    }
}
