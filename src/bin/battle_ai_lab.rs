//! Battle AI lab: trait-driven fighting styles + round-robin tournaments on the tactical
//! simulator (`src/bin/battle/sim.rs`, rules untouched). Experimental rules (flanking, ZOC,
//! charge, woods, rout, canister) are emulated here through the per-unit modifiers and move
//! filters, so they can be judged before anyone changes sim.rs. See docs/BATTLE_STRATEGY.md.
//!
//! cargo run --release --bin battle_ai_lab -- [matrix|rules|all] [seeds]
#[allow(dead_code)]
#[path = "battle/sim.rs"]
mod sim;

use sim::{Battle, Kind, Params};
use std::collections::HashMap;

// ---------------------------------------------------------------------------------------------
// Experimental rules (lab-side emulation)
// ---------------------------------------------------------------------------------------------
#[derive(Clone, Copy, Default)]
struct Rules {
    flank: bool,    // +1 off from the side (same block row), +2 from behind
    zoc: bool,      // a unit starting next to an enemy block (dist <= 1) may not travel
    charge: bool,   // cavalry that travelled this turn: +2 off
    woods: bool,    // 4 woods blocks: +1 def, -20% accuracy against units inside
    rout: bool,     // a side that has lost 50% of its units breaks (the engine's retreat_at)
    canister: bool, // art_min_range 0 (guns fire at adjacent / same block)
    /// Designer's reserve rule: deploy in block rows 1-2 only, reserves enter free slots of row 1 at
    /// no cost and may act at once. Value = placements allowed per turn (0 = rule off, 99 = no cap).
    reserve: u8,
    fast_travel: bool,       // inf_travel 2, cav_travel 3
    move_after_attack: bool, // inf/cav may travel after attacking
}

const WOODS: [(i32, i32); 4] = [(0, 4), (2, 4), (1, 2), (1, 6)];

fn fwd(team: u8) -> i32 {
    if team == 1 {
        1
    } else {
        -1
    }
}
fn bd(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
}
fn blk(b: &Battle, i: usize) -> (i32, i32) {
    let u = &b.units[i];
    b.block_of(u.x, u.y)
}

/// (offense bonus, accuracy bonus, defense bonus) for an attack under the lab rules.
fn mods(r: &Rules, akind: Kind, abl: (i32, i32), moved: bool, tteam: u8, tbl: (i32, i32)) -> (i32, i32, i32) {
    let (mut off, mut acc, mut def) = (0, 0, 0);
    if r.flank {
        let rel = (abl.1 - tbl.1) * fwd(tteam); // >0: in front of the target
        if rel < 0 {
            off += 2;
        } else if rel == 0 && abl.0 != tbl.0 {
            off += 1;
        }
    }
    if r.charge && akind == Kind::Cavalry && moved {
        off += 2;
    }
    if r.woods && WOODS.contains(&tbl) {
        def += 1;
        acc -= 20;
    }
    (off, acc, def)
}

/// Expected damage of one attack (accuracy roll + ceil approximated).
#[allow(clippy::too_many_arguments)]
fn exp_dmg(p: &Params, r: &Rules, akind: Kind, ateam: u8, abl: (i32, i32), moved: bool, tkind: Kind, tteam: u8, tbl: (i32, i32)) -> f32 {
    let (o, a, d) = mods(r, akind, abl, moved, tteam, tbl);
    let off = Battle::stats(p, ateam, akind).1 + o;
    let def = Battle::stats(p, tteam, tkind).2 + d;
    let raw = (off - def).max(p.i("min_damage")) as f32;
    let k = akind.key();
    let dist = bd(abl, tbl);
    let s = -p.get("acc_falloff") * (dist - 1).max(0) as f32 + a as f32;
    let (lo, hi) = (p.get(&format!("{k}_acc_min")) + s, p.get(&format!("{k}_acc_max")) + s);
    if hi <= 0.0 {
        return 0.0;
    }
    let (ph, mean) = if lo >= 0.0 { (1.0, (lo + hi) / 2.0) } else { (hi / (hi - lo), hi / 2.0) };
    raw * mean / 100.0 * ph + 0.5 * ph
}

fn engaged(b: &Battle, i: usize) -> bool {
    let me = blk(b, i);
    let t = b.units[i].team;
    (0..b.units.len()).any(|j| b.units[j].team != t && bd(blk(b, j), me) <= 1)
}

/// Destination blocks -> (cost, square) for a unit, honouring the lab ZOC rule.
fn dests(b: &Battle, p: &Params, r: &Rules, i: usize) -> Vec<((i32, i32), i32, (i32, i32))> {
    if b.travel_left(p, i) <= 0 || (r.zoc && engaged(b, i)) {
        return vec![];
    }
    let (ux, uy) = (b.units[i].x, b.units[i].y);
    let mut best: HashMap<(i32, i32), (i32, i32, (i32, i32))> = HashMap::new();
    for ((x, y), c) in b.reachable(p, i) {
        let bl = b.block_of(x, y);
        let key = (c, (x - ux).abs() + (y - uy).abs());
        let e = best.entry(bl).or_insert((key.0, key.1, (x, y)));
        if (key.0, key.1) < (e.0, e.1) {
            *e = (key.0, key.1, (x, y));
        }
    }
    let mut v: Vec<_> = best.into_iter().map(|(bl, (c, _, pos))| (bl, c, pos)).collect();
    v.sort();
    v
}

/// Expected damage a unit of `kind` would take next enemy turn at block `at`.
fn threat(b: &Battle, p: &Params, r: &Rules, team: u8, kind: Kind, at: (i32, i32)) -> f32 {
    let mut t = 0.0;
    for j in 0..b.units.len() {
        let e = &b.units[j];
        if e.team == team {
            continue;
        }
        let eb = blk(b, j);
        let d = bd(eb, at);
        let ok = match e.kind {
            Kind::Infantry => d <= p.i("inf_travel") + p.i("inf_range"),
            Kind::Cavalry => d <= p.i("cav_travel") + p.i("cav_range"),
            Kind::Artillery => {
                let (lo, hi) = Battle::range(p, e);
                (eb.0 == at.0 || eb.1 == at.1) && d >= lo && d <= hi
            }
        };
        if ok {
            let strike = if e.kind == Kind::Artillery { eb } else { at };
            t += exp_dmg(p, r, e.kind, e.team, strike, e.kind == Kind::Cavalry && d > 1, kind, team, at);
        }
    }
    t
}

/// Blocks still to cover before something is in range (0 = in range), like sim's ai_score.
fn gap(b: &Battle, p: &Params, i: usize, at: (i32, i32)) -> i32 {
    let u = &b.units[i];
    let (lo, hi) = Battle::range(p, u);
    let mut best = i32::MAX;
    for j in 0..b.units.len() {
        if b.units[j].team == u.team {
            continue;
        }
        let eb = blk(b, j);
        let d = bd(eb, at);
        let mut g = if d < lo { lo - d } else { (d - hi).max(0) };
        if u.kind == Kind::Artillery && p.i("art_straight") != 0 && eb.0 != at.0 && eb.1 != at.1 {
            g += 1; // needs a lane
        }
        best = best.min(g);
    }
    if best == i32::MAX {
        0
    } else {
        best
    }
}

fn lanes(b: &Battle, p: &Params, i: usize, at: (i32, i32)) -> i32 {
    let u = &b.units[i];
    let (lo, hi) = Battle::range(p, u);
    (0..b.units.len())
        .filter(|&j| b.units[j].team != u.team)
        .filter(|&j| {
            let eb = blk(b, j);
            let d = bd(eb, at);
            (eb.0 == at.0 || eb.1 == at.1) && d >= lo && d <= hi
        })
        .count() as i32
}

// ---------------------------------------------------------------------------------------------
// Personality traits (data-driven; see BATTLE_STRATEGY.md section 5)
// ---------------------------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct Traits {
    aggression: f32,         // weight of closing distance / getting in range
    caution: f32,            // weight of expected incoming damage at the destination
    focus_fire: f32,         // bonus for wounded targets and likely kills
    artillery_priority: f32, // extra value on enemy guns as targets
    cavalry_raid: f32,       // cavalry steers toward enemy guns
    cavalry_reserve: f32,    // 0..1: cavalry holds unless it can strike this turn
    art_lanes: f32,          // guns seek blocks with more straight-line targets
    screen: f32,             // infantry stands in the block in front of friendly guns
    hold: f32,               // 0..1: infantry/guns wait until the enemy is within hold_dist
    hold_dist: i32,
    retreat_threshold: f32,  // hp fraction under which threatened units pull back
    volley_attack_percentage: f32, // 0..100: chance to fire coordinated multi-unit volley
    reserve_frac: f32,       // share of infantry/cavalry held back (reserve rule only)
    reserve_guns: f32,       // 1 = keep every gun in reserve and drop it into a fresh lane
    commit_loss: f32,        // commit inf/cav reserves once this share of the deployed force is lost
}

const T0: Traits = Traits { aggression: 1.0, caution: 0.3, focus_fire: 0.5, artillery_priority: 0.0, cavalry_raid: 0.0, cavalry_reserve: 0.0, art_lanes: 0.5, screen: 0.0, hold: 0.0, hold_dist: 3, retreat_threshold: 0.0, volley_attack_percentage: 65.0, reserve_frac: 0.0, reserve_guns: 0.0, commit_loss: 0.0 };

#[derive(Clone, Copy)]
enum Style {
    SimAi,
    Greedy,
    General,
    T(Traits),
}

fn styles() -> Vec<(&'static str, Style)> {
    vec![
        ("SimAI", Style::SimAi),
        ("Greedy", Style::Greedy),
        ("Aggressor", Style::T(Traits { aggression: 1.6, caution: 0.0, focus_fire: 0.3, volley_attack_percentage: 50.0, ..T0 })),
        ("Gunline", Style::T(Traits { aggression: 0.6, caution: 0.6, focus_fire: 0.8, cavalry_reserve: 0.8, art_lanes: 1.0, screen: 0.6, hold: 1.0, hold_dist: 3, volley_attack_percentage: 90.0, ..T0 })),
        ("Artillery", Style::T(Traits { aggression: 0.7, caution: 0.5, artillery_priority: 0.5, art_lanes: 1.6, screen: 1.5, volley_attack_percentage: 80.0, ..T0 })),
        ("Flanker", Style::T(Traits { aggression: 1.1, caution: 0.2, artillery_priority: 1.5, cavalry_raid: 2.0, volley_attack_percentage: 55.0, ..T0 })),
        ("Attrition", Style::T(Traits { aggression: 0.6, caution: 1.5, focus_fire: 0.6, retreat_threshold: 0.5, cavalry_reserve: 0.5, volley_attack_percentage: 75.0, ..T0 })),
        ("Opportunist", Style::T(Traits { aggression: 1.0, caution: 0.3, focus_fire: 2.0, volley_attack_percentage: 95.0, ..T0 })),
        ("Reservist", Style::T(Traits { aggression: 0.9, caution: 0.5, focus_fire: 0.8, volley_attack_percentage: 70.0, reserve_frac: 0.35, commit_loss: 0.25, ..T0 })),
        ("GunDrop", Style::T(Traits { aggression: 1.0, caution: 0.4, focus_fire: 0.8, art_lanes: 1.0, volley_attack_percentage: 75.0, reserve_guns: 1.0, ..T0 })),
        ("General", Style::General),
    ]
}

#[derive(Clone)]
enum Act {
    Attack(usize, usize),
    Volley(Vec<usize>, usize),
    Move(usize, (i32, i32)),
}

fn value(p: &Params, team: u8, kind: Kind) -> f32 {
    let (hp, off, _) = Battle::stats(p, team, kind);
    off as f32 / hp.max(1) as f32
}

fn trait_action(b: &Battle, p: &Params, r: &Rules, tr: &Traits) -> Option<Act> {
    let team = b.active;
    let mine: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].team == team).collect();
    let enemy_near = mine.iter().any(|&i| (0..b.units.len()).any(|j| b.units[j].team != team && bd(blk(b, i), blk(b, j)) <= tr.hold_dist));
    let mut best: Option<(f32, Act)> = None;
    let mut consider = |s: f32, a: Act| {
        if best.as_ref().map(|(bs, _)| s > *bs).unwrap_or(true) {
            best = Some((s, a));
        }
    };
    for &i in &mine {
        let u = &b.units[i];
        let maxhp = Battle::stats(p, team, u.kind).0.max(1) as f32;
        let cb = blk(b, i);
        let t_now = threat(b, p, r, team, u.kind, cb);
        let wounded = (u.hp as f32) < tr.retreat_threshold * maxhp && t_now > 0.0;
        for j in b.targets(p, i) {
            let t = &b.units[j];
            let tmax = Battle::stats(p, t.team, t.kind).0.max(1) as f32;
            let ed = exp_dmg(p, r, u.kind, team, cb, u.traveled > 0, t.kind, t.team, blk(b, j));
            let mut tv = value(p, t.team, t.kind);
            if t.kind == Kind::Artillery {
                tv *= 1.0 + tr.artillery_priority;
            }
            let eff = ed.min(t.hp as f32);
            let kill = if ed >= t.hp as f32 { Battle::stats(p, t.team, t.kind).1 as f32 * 0.5 } else { 0.0 };
            let mut s = 1.0 + eff * tv * (1.0 + tr.focus_fire * (1.0 - t.hp as f32 / tmax)) + tr.focus_fire * kill;
            if wounded {
                s *= 0.5;
            }
            consider(s, Act::Attack(i, j));
        }
        let ds = dests(b, p, r, i);
        if ds.is_empty() {
            continue;
        }
        let g_now = gap(b, p, i, cb);
        let la_now = if u.kind == Kind::Artillery { lanes(b, p, i, cb) } else { 0 };
        let can_strike_after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0 && b.moves_left(p, i) >= 2 && u.attacks == 0;
        let near_art = |at: (i32, i32)| (0..b.units.len()).filter(|&j| b.units[j].team != team && b.units[j].kind == Kind::Artillery).map(|j| bd(blk(b, j), at)).min();
        let screens = |at: (i32, i32)| mine.iter().any(|&k| k != i && b.units[k].kind == Kind::Artillery && blk(b, k) == (at.0, at.1 - fwd(team)));
        for (db, c, pos) in ds {
            let g_new = gap(b, p, i, db);
            let approach = (g_now - g_new) as f32;
            let enables = g_new == 0 && can_strike_after;
            let mut adv = tr.aggression * (approach * 0.6 + if enables { 0.8 } else { 0.0 });
            if tr.hold > 0.0 && u.kind != Kind::Cavalry && !enemy_near && approach > 0.0 {
                adv *= 1.0 - tr.hold;
            }
            if u.kind == Kind::Cavalry && !enables && approach > 0.0 {
                adv *= 1.0 - tr.cavalry_reserve;
            }
            let t_new = threat(b, p, r, team, u.kind, db);
            let mut s = adv - tr.caution * (t_new - t_now) / u.hp.max(1) as f32 - 0.05 * c as f32;
            if u.kind == Kind::Artillery {
                s += tr.art_lanes * 0.5 * (lanes(b, p, i, db) - la_now) as f32;
            }
            if u.kind == Kind::Infantry && tr.screen > 0.0 {
                s += tr.screen * 0.5 * (screens(db) as i32 - screens(cb) as i32) as f32;
            }
            if u.kind == Kind::Cavalry && tr.cavalry_raid > 0.0 {
                if let (Some(a), Some(n)) = (near_art(cb), near_art(db)) {
                    s += tr.cavalry_raid * 0.4 * (a - n) as f32;
                }
            }
            if wounded {
                s += 2.0 * (t_now - t_new) / u.hp.max(1) as f32 - adv;
            }
            if s > 0.15 {
                consider(s, Act::Move(i, pos));
            }
        }
    }
    best.map(|(_, a)| match a {
        Act::Attack(i, j) => {
            let pool = b.pool[(b.active - 1) as usize].max(0) as usize;
            if pool >= 2 {
                let tb = blk(b, j);
                let tt = b.units[j].team;
                let block_mode = p.i("block_attack") != 0;
                let mut shooters = vec![i];
                for &k in &mine {
                    if k != i && shooters.len() < pool && b.targets(p, k).iter().any(|&t| if block_mode { b.units[t].team == tt && blk(b, t) == tb } else { t == j }) {
                        shooters.push(k);
                    }
                }
                if shooters.len() >= 2 && (tr.volley_attack_percentage >= 100.0 || (tr.volley_attack_percentage > 0.0 && sim::rand01() * 100.0 < tr.volley_attack_percentage)) {
                    return Act::Volley(shooters, j);
                }
            }
            Act::Attack(i, j)
        }
        other => other,
    })
}

/// Re-implementation of sim::ai_step through the lab rules (art, cav, inf; attack the
/// lowest-HP target in range, else step to the block closest to a firing position).
fn greedy_action(b: &Battle, p: &Params, r: &Rules) -> Option<Act> {
    let mut order: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].team == b.active).collect();
    order.sort_by_key(|&i| (match b.units[i].kind { Kind::Artillery => 0, Kind::Cavalry => 1, Kind::Infantry => 2 }, b.units[i].id));
    for i in order {
        if let Some(j) = b.targets(p, i).into_iter().min_by_key(|&j| (b.units[j].hp, b.units[j].id)) {
            return Some(Act::Attack(i, j));
        }
        let cur = gap(b, p, i, blk(b, i));
        if cur == 0 {
            continue;
        }
        if let Some((s, _, pos)) = dests(b, p, r, i).into_iter().map(|(db, c, pos)| (gap(b, p, i, db), c, pos)).min() {
            if s < cur {
                return Some(Act::Move(i, pos));
            }
        }
    }
    None
}

fn execute(b: &mut Battle, p: &Params, r: &Rules, a: Act) -> bool {
    match a {
        Act::Move(i, (x, y)) => {
            let id = b.units[i].id;
            b.do_move(p, id, x, y).is_ok()
        }
        Act::Attack(i, j) => {
            let (ab, tb) = (blk(b, i), blk(b, j));
            let (o, acc, _) = mods(r, b.units[i].kind, ab, b.units[i].traveled > 0, b.units[j].team, tb);
            if r.woods {
                for k in 0..b.units.len() {
                    let kb = blk(b, k);
                    b.units[k].def_mod = WOODS.contains(&kb) as i32;
                }
            }
            b.units[i].off_mod = o;
            b.units[i].acc_mod = acc;
            let (aid, tid) = (b.units[i].id, b.units[j].id);
            let ok = b.do_attack(p, aid, tid).is_ok();
            if let Some(k) = b.idx(aid) {
                b.units[k].off_mod = 0;
                b.units[k].acc_mod = 0;
            }
            ok
        }
        Act::Volley(shooters, j) => {
            let tb = blk(b, j);
            let (tt, tid) = (b.units[j].team, b.units[j].id);
            if r.woods {
                for k in 0..b.units.len() {
                    let kb = blk(b, k);
                    b.units[k].def_mod = WOODS.contains(&kb) as i32;
                }
            }
            let mut ids = Vec::with_capacity(shooters.len());
            for &s in &shooters {
                let ab = blk(b, s);
                let (o, acc, _) = mods(r, b.units[s].kind, ab, b.units[s].traveled > 0, tt, tb);
                b.units[s].off_mod = o;
                b.units[s].acc_mod = acc;
                ids.push(b.units[s].id);
            }
            let ok = b.do_volley(p, &ids, tid).is_ok();
            for aid in ids {
                if let Some(k) = b.idx(aid) {
                    b.units[k].off_mod = 0;
                    b.units[k].acc_mod = 0;
                }
            }
            ok
        }
    }
}

/// Straight-line targets a gun of `team` would have from block `at`.
fn lanes_at(b: &Battle, p: &Params, gun: &sim::Unit, at: (i32, i32)) -> i32 {
    let (lo, hi) = Battle::range(p, gun);
    (0..b.units.len())
        .filter(|&j| b.units[j].team != gun.team)
        .filter(|&j| {
            let eb = blk(b, j);
            let d = bd(eb, at);
            (eb.0 == at.0 || eb.1 == at.1) && d >= lo && d <= hi
        })
        .count() as i32
}

/// Designer's reserve rule: put reserves into free slots of block row 1 (rearmost), free of
/// cost, at most `limit` per turn. Guns go where they get the most lanes (only if they get
/// one); infantry/cavalry are committed once `commit_loss` of the deployed force is gone, or
/// when nothing of the side is left on the field.
fn place_reserves(b: &mut Battle, p: &Params, tr: &Traits, res: &mut Vec<sim::Unit>, deployed0: u32, limit: u8) {
    let team = b.active;
    let row = if team == 1 { 0 } else { b.rows / b.bh - 1 };
    let mut placed = 0u8;
    let mut k = 0;
    while k < res.len() && placed < limit {
        let on_field = b.units.iter().filter(|u| u.team == team).count() as u32;
        let alive_total = on_field + res.len() as u32;
        let lost = (deployed0 + res.len() as u32).saturating_sub(alive_total).max(deployed0.saturating_sub(on_field));
        let commit = on_field == 0 || lost as f32 >= tr.commit_loss * deployed0 as f32;
        let mut u = res[k].clone();
        let mut best: Option<(i32, (i32, i32))> = None;
        for y in row * b.bh..(row + 1) * b.bh {
            for x in 0..b.cols {
                let ok = (0..u.kind.len()).all(|d| y + d < b.rows && b.block_of(x, y + d) == b.block_of(x, y) && b.unit_at(x, y + d).is_none());
                if !ok {
                    continue;
                }
                let sc = if u.kind == Kind::Artillery { lanes_at(b, p, &u, b.block_of(x, y)) } else { -(x - b.cols / 2).abs() };
                if best.map(|(s, _)| sc > s).unwrap_or(true) {
                    best = Some((sc, (x, y)));
                }
            }
        }
        let go = match best {
            Some((sc, _)) if u.kind == Kind::Artillery => sc > 0 || on_field == 0,
            Some(_) => commit,
            None => false,
        };
        if go {
            let (x, y) = best.map(|b| b.1).unwrap_or((0, 0));
            u.x = x;
            u.y = y;
            u.id = b.units.iter().map(|v| v.id).max().unwrap_or(0) + 1;
            b.units.push(u);
            res.remove(k);
            placed += 1;
        } else {
            k += 1;
        }
    }
}

struct Res {
    winner: u8,
    turns: u32,
    lost: [u32; 2],
}

fn play(p: &Params, r: &Rules, s: [Style; 2], seed: u64) -> Res {
    sim::seed_rng(seed);
    let mut b = Battle::new(p);
    let n0 = [1u8, 2].map(|t| b.units.iter().filter(|u| u.team == t).count() as u32);
    let mut res: [Vec<sim::Unit>; 2] = [vec![], vec![]];
    if r.reserve > 0 {
        for t in 0..2 {
            if let Style::T(tr) = s[t] {
                for kind in [Kind::Artillery, Kind::Cavalry, Kind::Infantry] {
                    let idx: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].team as usize == t + 1 && b.units[i].kind == kind).collect();
                    let hold = if kind == Kind::Artillery { if tr.reserve_guns >= 0.5 { idx.len() } else { 0 } } else { (tr.reserve_frac * idx.len() as f32).round() as usize };
                    // hold back the rearmost units of that kind
                    let mut sorted = idx;
                    sorted.sort_by_key(|&i| b.units[i].y * fwd(t as u8 + 1));
                    let ids: Vec<u32> = sorted.iter().take(hold).map(|&i| b.units[i].id).collect();
                    for id in ids {
                        if let Some(i) = b.idx(id) {
                            res[t].push(b.units.remove(i));
                        }
                    }
                }
            }
        }
    }
    let deployed0 = [0usize, 1].map(|t| n0[t] - res[t].len() as u32);
    let revive = |b: &mut Battle, res: &[Vec<sim::Unit>; 2]| {
        if b.winner.is_some() && (0..2).any(|t| !res[t].is_empty() && !b.units.iter().any(|u| u.team as usize == t + 1)) {
            b.winner = None; // the side still has reserves to bring on
        }
    };
    while b.winner.is_none() {
        let t = (b.active - 1) as usize;
        let st = s[t];
        if let Style::T(tr) = st {
            if !res[t].is_empty() {
                place_reserves(&mut b, p, &tr, &mut res[t], deployed0[t], r.reserve);
            }
        }
        match st {
            Style::SimAi => while b.ai_step(p) {},
            Style::General => {
                let mut pn = p.clone();
                pn.set("t1_ai_style", 10.0);
                pn.set("t2_ai_style", 10.0);
                while b.ai_step(&pn) {}
            }
            _ => loop {
                if b.winner.is_some() {
                    break;
                }
                let a = match &st {
                    Style::Greedy => greedy_action(&b, p, r),
                    Style::T(tr) => trait_action(&b, p, r, tr),
                    Style::SimAi | Style::General => None,
                };
                let Some(a) = a else { break };
                if execute(&mut b, p, r, a) {
                    revive(&mut b, &res);
                } else {
                    break;
                }
            },
        }
        revive(&mut b, &res);
        if r.rout && b.winner.is_none() {
            for t in 0..2 {
                let alive = b.units.iter().filter(|u| u.team as usize == t + 1).count() as u32 + res[t].len() as u32;
                if alive * 2 <= n0[t] && b.winner.is_none() {
                    b.winner = Some(if t == 0 { 2 } else { 1 });
                }
            }
        }
        b.end_turn(p);
    }
    let lost = [1u8, 2].map(|t| n0[(t - 1) as usize] - b.units.iter().filter(|u| u.team == t).count() as u32 - res[(t - 1) as usize].len() as u32);
    Res { winner: b.winner.unwrap_or(0), turns: b.turn, lost }
}

// ---------------------------------------------------------------------------------------------
// Tournament
// ---------------------------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct Cfg {
    name: &'static str,
    inf: i32,
    cav: i32,
    art: i32,
    level: i32,
}

const MIXES: [(&str, i32, i32, i32); 4] = [("std 9/3/2", 9, 3, 2), ("line 12/0/3", 12, 0, 3), ("horse 6/6/0", 6, 6, 0), ("guns 6/2/4", 6, 2, 4)];

fn params(c: &Cfg, r: &Rules) -> Params {
    let mut p = Params::defaults();
    for t in [1, 2] {
        p.set(&format!("t{t}_infantry"), c.inf as f32);
        p.set(&format!("t{t}_cavalry"), c.cav as f32);
        p.set(&format!("t{t}_artillery"), c.art as f32);
        p.set(&format!("t{t}_level"), c.level as f32);
    }
    p.set("max_turns", 60.0);
    if r.canister {
        p.set("art_min_range", 0.0);
    }
    if r.reserve > 0 {
        p.set("deploy_rows", 4.0); // block rows 1-2 only
    }
    if r.fast_travel {
        p.set("inf_travel", 2.0);
        p.set("cav_travel", 3.0);
    }
    if r.move_after_attack {
        p.set("inf_move_after_attack", 1.0);
        p.set("cav_move_after_attack", 1.0);
    }
    p
}

#[derive(Clone, Default)]
struct Cell {
    games: u32,
    score: f32, // win 1, draw 0.5 (for the row style)
    draws: u32,
    turns: u64,
    lost_own: u64,
    lost_opp: u64,
    first_wins: u32, // games won by team 1 (first mover)
}

fn tournament(names: &[(&'static str, Style)], cfgs: &[Cfg], r: Rules, seeds: u64) -> Vec<Vec<Cell>> {
    let n = names.len();
    let per_cfg: Vec<Vec<Vec<Cell>>> = std::thread::scope(|sc| {
        let hs: Vec<_> = cfgs
            .iter()
            .enumerate()
            .map(|(ci, c)| {
                let c = *c;
                sc.spawn(move || {
                    let p = params(&c, &r);
                    let mut m = vec![vec![Cell::default(); n]; n];
                    for a in 0..n {
                        for bb in 0..n {
                            for sd in 0..seeds {
                                // a plays team 1 (moves first) vs bb as team 2; the reverse order
                                // is the (bb, a) iteration of the same loop
                                let seed = 0x9E37_79B9_7F4A_7C15u64 ^ ((ci as u64) << 48) ^ ((a as u64) << 40) ^ ((bb as u64) << 32) ^ sd.wrapping_mul(2_654_435_761);
                                let res = play(&p, &r, [names[a].1, names[bb].1], seed);
                                for (row, col, me) in [(a, bb, 1u8), (bb, a, 2u8)] {
                                    let cell = &mut m[row][col];
                                    cell.games += 1;
                                    cell.score += if res.winner == me { 1.0 } else if res.winner == 0 { 0.5 } else { 0.0 };
                                    cell.draws += (res.winner == 0) as u32;
                                    cell.turns += res.turns as u64;
                                    cell.lost_own += res.lost[(me - 1) as usize] as u64;
                                    cell.lost_opp += res.lost[(2 - me) as usize] as u64;
                                    cell.first_wins += (res.winner == 1) as u32;
                                }
                            }
                        }
                    }
                    m
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("worker")).collect()
    });
    let mut tot = vec![vec![Cell::default(); n]; n];
    for m in &per_cfg {
        for a in 0..n {
            for b in 0..n {
                let (s, t) = (&m[a][b], &mut tot[a][b]);
                t.games += s.games;
                t.score += s.score;
                t.draws += s.draws;
                t.turns += s.turns;
                t.lost_own += s.lost_own;
                t.lost_opp += s.lost_opp;
                t.first_wins += s.first_wins;
            }
        }
    }
    if cfgs.len() > 1 {
        println!("\nPer-config overall score (% vs field):");
        print!("{:<22}", "config");
        for (nm, _) in names {
            print!("{nm:>12}");
        }
        println!();
        for (ci, m) in per_cfg.iter().enumerate() {
            print!("{:<22}", format!("{} L{}", cfgs[ci].name, cfgs[ci].level));
            for row in m {
                let (g, s): (u32, f32) = row.iter().fold((0, 0.0), |acc, c| (acc.0 + c.games, acc.1 + c.score));
                print!("{:>12.1}", 100.0 * s / g.max(1) as f32);
            }
            println!();
        }
    }
    tot
}

fn report(names: &[(&'static str, Style)], m: &[Vec<Cell>]) -> Vec<f32> {
    let n = names.len();
    println!("\nWin-rate matrix (row style score % vs column, draws = 1/2):");
    print!("{:<12}", "");
    for (nm, _) in names {
        print!("{:>12}", nm);
    }
    println!("{:>9}{:>8}{:>8}{:>8}{:>8}", "OVERALL", "draw%", "turns", "lostO%", "lostX%");
    let mut overall = vec![];
    for a in 0..n {
        print!("{:<12}", names[a].0);
        let (mut g, mut s, mut d, mut t, mut lo, mut lx) = (0u32, 0f32, 0u32, 0u64, 0u64, 0u64);
        for b in 0..n {
            let c = &m[a][b];
            print!("{:>12.1}", 100.0 * c.score / c.games.max(1) as f32);
            if a != b {
                g += c.games;
                s += c.score;
                d += c.draws;
                t += c.turns;
                lo += c.lost_own;
                lx += c.lost_opp;
            }
        }
        let ov = 100.0 * s / g.max(1) as f32;
        overall.push(ov);
        // losses as % of the starting units are approximated with 14 units per side (std mix)
        println!("{:>9.1}{:>8.1}{:>8.1}{:>8.2}{:>8.2}", ov, 100.0 * d as f32 / g.max(1) as f32, t as f32 / g.max(1) as f32, lo as f32 / g.max(1) as f32, lx as f32 / g.max(1) as f32);
    }
    let (mut fw, mut fg, mut dr) = (0u32, 0u32, 0u32);
    for a in 0..n {
        fw += m[a][a].first_wins / 2; // mirror cells count each game twice
        fg += m[a][a].games / 2;
        dr += m[a][a].draws / 2;
    }
    println!("(lostO/lostX = average units lost by own / opposing side per battle)");
    println!("Mirror matches: first mover (team 1) wins {:.1}%, draws {:.1}% of {} games", 100.0 * fw as f32 / fg.max(1) as f32, 100.0 * dr as f32 / fg.max(1) as f32, fg);
    // non-transitive triples a>b>c>a (each > 55%)
    let w = |a: usize, b: usize| m[a][b].score / m[a][b].games.max(1) as f32 > 0.55;
    let mut cycles = 0;
    for a in 0..n {
        for b in 0..n {
            for c in 0..n {
                if a < b && a < c && b != c && w(a, b) && w(b, c) && w(c, a) {
                    cycles += 1;
                }
            }
        }
    }
    let mean = overall.iter().sum::<f32>() / n as f32;
    let sd = (overall.iter().map(|o| (o - mean).powi(2)).sum::<f32>() / n as f32).sqrt();
    println!("Overall-score spread (std dev) {sd:.1} pts; rock-paper-scissors cycles (>55%): {cycles}");
    overall
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("all");
    let seeds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let all = styles();
    let mut cfgs = vec![];
    for (name, inf, cav, art) in MIXES {
        for level in [1, 3] {
            cfgs.push(Cfg { name, inf, cav, art, level });
        }
    }
    if mode == "napoleon" {
        let base = Rules::default();
        for (vn, r) in [
            ("baseline rules", base),
            ("fast travel + move_after_attack=1", Rules { fast_travel: true, move_after_attack: true, ..base }),
        ] {
            println!("\n=== General benchmark ({vn}): {} styles x {} configs x {} seeds x 2 sides ===", all.len(), cfgs.len(), seeds);
            let m = tournament(&all, &cfgs, r, seeds);
            report(&all, &m);
        }
    }
    if mode == "fast" {
        let base = Rules::default();
        for (vn, r) in [
            ("fast travel (inf 2, cav 3, move_after_attack=0)", Rules { fast_travel: true, ..base }),
            ("fast travel + move_after_attack=1", Rules { fast_travel: true, move_after_attack: true, ..base }),
        ] {
            println!("\n=== {vn}: {} styles x {} configs x {} seeds x 2 sides ===", all.len(), cfgs.len(), seeds);
            let m = tournament(&all, &cfgs, r, seeds);
            report(&all, &m);
        }
    }
    if mode == "matrix" || mode == "all" {
        println!("=== Current rules: {} styles x {} configs x {} seeds x 2 sides ===", all.len(), cfgs.len(), seeds);
        let m = tournament(&all, &cfgs, Rules::default(), seeds);
        report(&all, &m);
    }
    if mode == "rules" || mode == "all" {
        let lab: Vec<_> = all.iter().filter(|(n, _)| *n != "SimAI").cloned().collect();
        let std_cfgs: Vec<Cfg> = cfgs.iter().filter(|c| c.name.starts_with("std") || c.name.starts_with("guns")).cloned().collect();
        let base = Rules::default();
        let variants: Vec<(&str, Rules)> = vec![
            ("baseline", base),
            ("flank", Rules { flank: true, ..base }),
            ("zoc", Rules { zoc: true, ..base }),
            ("charge", Rules { charge: true, ..base }),
            ("woods", Rules { woods: true, ..base }),
            ("rout50", Rules { rout: true, ..base }),
            ("canister", Rules { canister: true, ..base }),
            ("flank+zoc+charge", Rules { flank: true, zoc: true, charge: true, ..base }),
            ("reserve 1/turn", Rules { reserve: 1, ..base }),
            ("reserve no cap", Rules { reserve: 99, ..base }),
            ("all", Rules { flank: true, zoc: true, charge: true, woods: true, rout: true, canister: true, ..base }),
        ];
        for (vn, r) in variants {
            println!("\n=== Rule variant: {vn} (std 9/3/2 + guns 6/2/4, L1+L3, {seeds} seeds x 2 sides) ===");
            let m = tournament(&lab, &std_cfgs, r, seeds);
            report(&lab, &m);
        }
    }
}
