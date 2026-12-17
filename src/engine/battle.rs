//! Headless auto-resolve on top of the tactical simulator (`sim.rs`, rules unchanged).
//!
//! The engine drives the sim with its own greedy AI (same priorities as `Battle::ai_step`)
//! so it can enforce powder: a figure whose pouch or limber holds less than its attack cost
//! cannot fire; infantry and cavalry may still attack at range 0 (bayonet / sabre), artillery
//! cannot attack. Each side withdraws when its losses reach its retreat threshold.

use super::params::EngineParams;
use super::sim::{self, Battle, Kind};
use super::units::{fig_stats, FigKind, Figure};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SideSetup {
    pub figures: Vec<Figure>,
    pub leadership: i32,
    /// Leadership pool on this side's first turn (ambush bonus / penalty).
    pub first_turn_leadership: i32,
    /// Loss fraction (of fielded figures) at which the side withdraws (>1 = never).
    pub retreat_at: f32,
    /// Extra per-figure modifiers [offense, defense, accuracy %] (general booster, nation);
    /// empty = none. Figure levels are applied by `resolve` itself.
    pub mods: Vec<[i32; 3]>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Outcome {
    /// 0 = side A, 1 = side B, None = draw.
    pub winner: Option<usize>,
    pub survivors: [Vec<Figure>; 2],
    pub losses: [u32; 2],
    pub withdrew: [bool; 2],
    pub rounds: u32,
    pub charges_used: [i32; 2],
    pub fielded: [u32; 2],
}

fn attack_cost(k: FigKind, p: &EngineParams) -> i32 {
    match k {
        FigKind::Artillery => p.powder_per_art_shot as i32,
        FigKind::Cavalry => p.powder_per_cav_attack as i32,
        FigKind::General => 0,
        FigKind::Infantry => p.powder_per_volley as i32,
    }
}

/// Block distance between footprints (mirrors the sim's private distance, block mode).
fn fp_dist(b: &Battle, sp: &sim::Params, k1: Kind, x1: i32, y1: i32, k2: Kind, x2: i32, y2: i32) -> i32 {
    let diag = sp.i("diagonal") != 0;
    let mut best = i32::MAX;
    for a in 0..k1.len() {
        for c in 0..k2.len() {
            let (pa, pb) = if b.range_blocks { (b.block_of(x1, y1 + a), b.block_of(x2, y2 + c)) } else { ((x1, y1 + a), (x2, y2 + c)) };
            let (dx, dy) = ((pa.0 - pb.0).abs(), (pa.1 - pb.1).abs());
            best = best.min(if diag { dx.max(dy) } else { dx + dy });
        }
    }
    best
}

/// Auto-resolve a battle. Side A (index 0) is team 1 and moves first (the attacker).
pub fn resolve(a: SideSetup, bset: SideSetup, level: [u8; 2], seed: u64, p: &EngineParams) -> Outcome {
    sim::seed_rng(seed);
    let sides = [a, bset];
    let mut sp = sim::Params::defaults();
    // the engine keeps its own per-figure powder ledger (ammo below), so the sim must not
    sp.set("use_powder", 0.0);
    sp.set("use_food", 0.0); // campaign supply is handled by the engine itself
    sp.set("fog_of_war", 0.0); // auto-resolved campaign battles are fought in the open
    for (t, s) in sides.iter().enumerate() {
        let team = t + 1;
        // the general commands from behind the line: he is not a combat figure
        let cnt = |k: FigKind| s.figures.iter().filter(|f| f.kind == k).count() as f32;
        sp.set(&format!("t{team}_infantry"), cnt(FigKind::Infantry));
        sp.set(&format!("t{team}_cavalry"), cnt(FigKind::Cavalry));
        sp.set(&format!("t{team}_artillery"), cnt(FigKind::Artillery));
        sp.set(&format!("t{team}_leadership"), s.leadership.max(1) as f32);
        // per-figure levels are applied through unit modifiers relative to L1
        let _ = level;
        sp.set(&format!("t{team}_level"), 1.0);
    }
    let mut b = Battle::new(&sp);
    // map sim units to engine figures (same kind, in order; general rides with the infantry)
    let mut owner: Vec<(u32, usize, usize)> = vec![]; // (sim id, side, figure index)
    let mut used: [Vec<bool>; 2] = [vec![false; sides[0].figures.len()], vec![false; sides[1].figures.len()]];
    for u in b.units.iter_mut() {
        let s = (u.team - 1) as usize;
        let want = u.kind;
        // healthiest figures fight first
        let pick = (0..sides[s].figures.len())
            .filter(|&i| !used[s][i] && sides[s].figures[i].kind != FigKind::General && sides[s].figures[i].kind.sim_kind() == want)
            .max_by_key(|&i| (sides[s].figures[i].hp, std::cmp::Reverse(i)));
        if let Some(i) = pick {
            used[s][i] = true;
            let f = &sides[s].figures[i];
            u.hp = f.hp.max(1);
            let (_, o, d) = fig_stats(f.kind, f.level, &sp);
            let (_, o1, d1) = fig_stats(f.kind, 1, &sp);
            let m = sides[s].mods.get(i).copied().unwrap_or([0; 3]);
            u.off_mod = o - o1 + m[0];
            u.def_mod = d - d1 + m[1];
            u.acc_mod = m[2];
            owner.push((u.id, s, i));
        } else {
            u.hp = 0;
        }
    }
    b.units.retain(|u| u.hp > 0);
    let mut ammo: Vec<i32> = owner.iter().map(|&(_, s, i)| sides[s].figures[i].ammo).collect();
    let fielded = [owner.iter().filter(|o| o.1 == 0).count() as u32, owner.iter().filter(|o| o.1 == 1).count() as u32];
    let mut charges = [0i32; 2];
    let mut kills: Vec<u32> = vec![0; owner.len()];
    let mut withdrew = [false, false];
    b.pool = [sides[0].first_turn_leadership.max(0), b.pool[1]];
    let mut first_turn = [true, true];
    let max_rounds = p.battle_max_rounds as u32;

    while b.winner.is_none() {
        let team = b.active;
        let s = (team - 1) as usize;
        if first_turn[s] {
            b.pool[s] = sides[s].first_turn_leadership.max(0);
            first_turn[s] = false;
        }
        // greedy actions for the active team
        loop {
            if b.winner.is_some() {
                break;
            }
            let mut order: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].team == team).collect();
            order.sort_by_key(|&i| (match b.units[i].kind { Kind::Artillery => 0, Kind::Cavalry => 1, Kind::Infantry => 2 }, b.units[i].id));
            let mut acted = false;
            for i in order {
                let id = b.units[i].id;
                let oi = owner.iter().position(|o| o.0 == id).unwrap_or(0);
                let fk = sides[owner[oi].1].figures[owner[oi].2].kind;
                let cost = attack_cost(fk, p);
                let has_powder = ammo[oi] >= cost;
                let mut t = b.targets(&sp, i);
                if !has_powder {
                    if b.units[i].kind == Kind::Artillery {
                        t.clear();
                    } else {
                        t.retain(|&j| b.dist(&sp, i, j) <= 1); // bayonet / sabre (adjacent block)
                    }
                }
                if let Some(&j) = t.iter().min_by_key(|&&j| (b.units[j].hp, b.units[j].id)) {
                    let tid = b.units[j].id;
                    // bayonet / sabre without powder: offense penalty (decision D10)
                    let bayonet = !has_powder;
                    if bayonet {
                        b.units[i].off_mod -= p.bayonet_off_penalty as i32;
                    }
                    let enemies = |b: &Battle| b.units.iter().filter(|v| v.team != team).count();
                    let before = enemies(&b);
                    let res = b.do_attack(&sp, id, tid);
                    if bayonet {
                        if let Some(k) = b.idx(id) {
                            b.units[k].off_mod += p.bayonet_off_penalty as i32;
                        }
                    }
                    kills[oi] += before.saturating_sub(enemies(&b)) as u32;
                    if res.is_ok() {
                        if has_powder {
                            ammo[oi] -= cost;
                            charges[s] += cost;
                        }
                        acted = true;
                        break;
                    }
                }
                if b.travel_left(&sp, i) > 0 {
                    let u = b.units[i].clone();
                    let (lo, hi) = if has_powder || u.kind == Kind::Artillery { Battle::range(&sp, &u) } else { (0, 1) };
                    let score = |x: i32, y: i32| -> i32 {
                        b.units
                            .iter()
                            .filter(|v| v.team != u.team)
                            .map(|v| {
                                let d = fp_dist(&b, &sp, u.kind, x, y, v.kind, v.x, v.y);
                                if d < lo {
                                    lo - d
                                } else if d > hi {
                                    d - hi
                                } else {
                                    0
                                }
                            })
                            .min()
                            .unwrap_or(0)
                    };
                    let cur = score(u.x, u.y);
                    if cur == 0 {
                        continue;
                    }
                    let mut opts: Vec<(i32, i32, (i32, i32))> = b.reachable(&sp, i).into_iter().map(|(pos, c)| (score(pos.0, pos.1), c, pos)).collect();
                    opts.sort();
                    if let Some(&(sc, _, pos)) = opts.first() {
                        if sc < cur && b.do_move(&sp, id, pos.0, pos.1).is_ok() {
                            acted = true;
                            break;
                        }
                    }
                }
            }
            if !acted {
                break;
            }
        }
        // casualties and retreat thresholds
        for t in 0..2 {
            let alive = b.units.iter().filter(|u| u.team as usize == t + 1).count() as u32;
            let lost = fielded[t].saturating_sub(alive);
            if fielded[t] > 0 && lost as f32 >= sides[t].retreat_at * fielded[t] as f32 && b.winner.is_none() {
                withdrew[t] = true;
                b.winner = Some(if t == 0 { 2 } else { 1 });
            }
        }
        if b.winner.is_none() {
            b.end_turn(&sp);
            if b.turn > max_rounds {
                b.winner = Some(0);
            }
        }
    }
    let rounds = b.turn;
    // write results back
    let mut survivors: [Vec<Figure>; 2] = [vec![], vec![]];
    for s in 0..2 {
        for (i, f) in sides[s].figures.iter().enumerate() {
            if !used[s][i] {
                survivors[s].push(f.clone()); // reserves that did not fit the field
            }
        }
    }
    let mut generals_alive = [false, false];
    for (k, &(id, s, i)) in owner.iter().enumerate() {
        let mut f = sides[s].figures[i].clone();
        f.ammo = ammo[k];
        f.kills += kills[k];
        if let Some(j) = b.idx(id) {
            let hp = b.units[j].hp.min(f.max_hp);
            f.hurt += (f.hp - hp).max(0) as u32;
            f.hp = hp;
            if f.kind == FigKind::General {
                generals_alive[s] = true;
            }
            survivors[s].push(f);
        }
    }
    for s in 0..2 {
        survivors[s].sort_by_key(|f| (f.kind as u8, std::cmp::Reverse(f.hp)));
    }
    let _ = generals_alive;
    let losses = [
        sides[0].figures.len().saturating_sub(survivors[0].len()) as u32,
        sides[1].figures.len().saturating_sub(survivors[1].len()) as u32,
    ];
    let winner = match b.winner {
        Some(1) => Some(0),
        Some(2) => Some(1),
        _ => None,
    };
    Outcome { winner, survivors, losses, withdrew, rounds, charges_used: charges, fielded }
}
