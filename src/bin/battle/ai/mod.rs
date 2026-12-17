//! Battle AI: style table, dispatcher and the shared attack helper. One file per script:
//! greedy (1), traits (2, 3, 5, 6, 7), napoleon = General (10), marshal (11); eval = shared helpers,
//! deploy = auto placement / reinforce.
use super::*;

mod deploy;
mod eval;
mod greedy;
mod marshal;
mod napoleon;
mod traits;

use traits::AI_TRAITS;

thread_local! {
    /// While set, every script fires full coordinated volleys (Marshal sets it for its own side).
    pub(crate) static FORCE_VOLLEY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// ---------------------------------------------------------------------------------------------
// AI battle script profiles (ported from battle_ai_lab.rs + General)
// ---------------------------------------------------------------------------------------------
pub const AI_STYLES: &[&str] = &[
    "SimAI",
    "Greedy",
    "Aggressor",
    "Gunline",
    "Artillery",
    "Flanker",
    "Attrition",
    "Opportunist",
    "Reservist",
    "GunDrop",
    "General",
    "Marshal",
];

/// Scripts that can still be picked, in picker order. The numbers stay fixed so saved settings
/// keep pointing at the same script; SimAI (0), Artillery (4), Reservist (8) and GunDrop (9) were
/// retired as near-copies of Greedy, Gunline and the baseline scorer. A saved number outside this
/// list falls back to "Random" on the setup screen.
pub const AI_STYLE_IDS: &[usize] = &[1, 2, 3, 5, 6, 7, 10, 11];

/// Is `idx` a script that can still be played?
pub fn ai_style_valid(idx: i32) -> bool {
    idx >= 0 && AI_STYLE_IDS.contains(&(idx as usize))
}

pub fn ai_style_name(idx: i32) -> &'static str {
    let i = idx.clamp(0, (AI_STYLES.len() - 1) as i32) as usize;
    AI_STYLES[i]
}

/// Searching in the fog is a trait of the commander: when no enemy is in sight, these scripts
/// march their foot and horse forward to find him; the rest hold their ground (guns still fire
/// blind) and let the enemy come.
fn searches_in_fog(style: usize) -> bool {
    !matches!(style, 3 | 6) // Gunline and Attrition hold
}

/// Which blind-fire doctrine a style uses when fog hides every target in a gun's own lane
/// (see `Battle::ai_blind_bombard`).
#[derive(Clone, Copy)]
enum BlindFire {
    /// Peppers the nearest in-range row, just past minimum range: simple or risk-averse styles.
    FrontRow,
    /// Always shells the farthest in-range row: disciplined, methodical doctrines.
    BackRow,
    /// Shells one of the two farthest in-range rows at random: loose, improvised styles.
    RandomBackTwo,
    /// Marshal only: keeps shelling the block it last actually saw the enemy in, falling back
    /// to `BackRow` once that memory is stale or outside this gun's own lane.
    LastContact,
}

fn blind_fire_doctrine(style: usize) -> BlindFire {
    match style {
        3 | 6 | 10 => BlindFire::BackRow, // Gunline, Attrition, General
        5 | 7 => BlindFire::RandomBackTwo, // Flanker, Opportunist
        11 => BlindFire::LastContact,          // Marshal
        _ => BlindFire::FrontRow,          // Greedy, Aggressor
    }
}

impl Battle {
    /// One AI action for the active team, dispatched by `t{1,2}_ai_style`.
    /// Returns false when nothing useful is left.
    /// With fog of war the script decides on what its side can see (see `fogged_ai`).
    pub fn ai_step(&mut self, p: &Params) -> bool {
        if self.winner.is_some() || self.deploying {
            return false;
        }
        let style = self.ai_style_of(p, self.active);
        if style == 10 || style == 11 {
            // General and Marshal scout first and hold their guns: each scouting move is followed by
            // a fresh look, so the moment horse or foot spot the enemy the guns are still loaded to
            // join the first (planned) volley. Only when the scouts have found nothing do the guns
            // fire blind.
            return self.fogged_ai(p, |b| b.ai_step_raw(p) || b.ai_scout(p) || b.ai_blind_bombard(p));
        }
        self.fogged_ai(p, |b| b.ai_step_raw(p) || b.ai_blind_bombard(p) || b.ai_scout(p))
    }

    /// Fog view with no enemy in sight: one infantry / cavalry unit that has not acted yet
    /// marches toward the enemy edge (guns stay to fire). Returns false when none can.
    fn ai_scout(&mut self, p: &Params) -> bool {
        let team = self.active;
        if !self.fogged || self.units.iter().any(|u| u.team != team) {
            return false;
        }
        if !searches_in_fog(self.ai_style_of(p, team)) {
            return false; // a holding commander waits for the enemy to show himself
        }
        let fwd = |y: i32| if team == 1 { y } else { -y };
        let mut best: Option<(i32, u32, (i32, i32))> = None;
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            let (id, y0) = (u.id, fwd(u.y));
            // furthest forward square, keeping to the unit's own column when possible
            if let Some((q, _)) = self.reachable(p, i).into_iter().max_by_key(|&((x, y), _)| (fwd(y), -(x - u.x).abs(), -x)) {
                let gain = fwd(q.1) - y0;
                if gain > 0 && best.map(|b| (gain, std::cmp::Reverse(id)) > (b.0, std::cmp::Reverse(b.1))).unwrap_or(true) {
                    best = Some((gain, id, q));
                }
            }
        }
        match best {
            Some((_, id, (x, y))) => self.do_move(p, id, x, y).is_ok(),
            None => false,
        }
    }

    /// Fog fallback: a gun that can still fire but has no visible target in its own lane
    /// shells a row chosen by its style's blind-fire doctrine (`BlindFire`), one gun per call
    /// like the other AI actions, instead of standing idle until an enemy walks into view.
    fn ai_blind_bombard(&mut self, p: &Params) -> bool {
        let team = self.active;
        if !self.fogged {
            return false;
        }
        let style = self.ai_style_of(p, team);
        let doctrine = blind_fire_doctrine(style);
        let Some(i) = (0..self.units.len()).find(|&i| {
            let u = &self.units[i];
            u.team == team && u.kind == Kind::Artillery && self.can_attack(p, i) && self.targets(p, i).is_empty()
        }) else {
            return false;
        };
        let id = self.units[i].id;
        match self.ai_blind_target(p, i, doctrine) {
            Some(blk) => self.do_blind_fire(p, &[id], blk).is_ok(),
            None => false,
        }
    }

    /// In-range rows a gun at `i` could blind-fire into, forward of its own position and kept
    /// to its own block column (always a legal lane, `art_straight` on or off); nearest first.
    fn ai_blind_rows(&self, p: &Params, i: usize) -> Vec<((i32, i32), i32)> {
        let u = &self.units[i];
        let ab = self.block_of(u.x, u.y);
        let (lo, hi) = Self::range(p, u);
        let by_max = self.rows / self.bh;
        let fwd = |by: i32| if u.team == 1 { by - ab.1 } else { ab.1 - by };
        let mut rows: Vec<((i32, i32), i32)> = (0..by_max)
            .filter(|&by| fwd(by) > 0)
            .filter_map(|by| {
                let d = (by - ab.1).abs();
                (d >= lo && d <= hi).then_some(((ab.0, by), d))
            })
            .collect();
        rows.sort_by_key(|&(_, d)| d);
        rows
    }

    /// Block a gun at `i` should blind-fire into, per its style's doctrine. `None` when no row
    /// is in range at all.
    fn ai_blind_target(&self, p: &Params, i: usize, doctrine: BlindFire) -> Option<(i32, i32)> {
        let rows = self.ai_blind_rows(p, i);
        let (nearest, farthest) = (rows.first()?.0, rows.last()?.0);
        Some(match doctrine {
            BlindFire::FrontRow => nearest,
            BlindFire::BackRow => farthest,
            BlindFire::RandomBackTwo => {
                let n = rows.len().min(2);
                rows[rows.len() - 1 - rand_below(n)].0
            }
            BlindFire::LastContact => {
                let team = self.units[i].team;
                self.last_contact[(team - 1) as usize]
                    .filter(|c| c.0 == nearest.0)
                    .and_then(|c| rows.iter().min_by_key(|r| (r.0 .1 - c.1).abs()).map(|r| r.0))
                    .unwrap_or(farthest)
            }
        })
    }

    fn ai_step_raw(&mut self, p: &Params) -> bool {
        if self.auto_reinforce[(self.active - 1) as usize] && self.ai_reinforce(p) {
            return true;
        }
        let style = self.ai_style_of(p, self.active);
        // General and Marshal first look for a planned volley: move horse and foot into range
        // of one enemy block, then fire them all together
        if (style == 10 || style == 11) && self.ai_planned_volley(p) {
            return true;
        }
        if style == 1 {
            return self.ai_step_greedy(p);
        }
        if style == 10 {
            return self.ai_step_napoleon(p);
        }
        if style == 11 {
            return self.ai_step_marshal(p);
        }
        self.ai_step_traits(p, &AI_TRAITS[style - 2])
    }

    /// The script a team plays; a retired or unknown number plays as General.
    pub(crate) fn ai_style_of(&self, p: &Params, team: u8) -> usize {
        let s = p.team(team, "ai_style");
        if ai_style_valid(s) { s as usize } else { 10 }
    }

    /// Planned volley (General and Marshal): for every visible enemy block, gather the units
    /// that can hit it this turn - already in range, or after a move (cavalry up to 2 blocks,
    /// infantry 1; guns only from where they stand) - value the whole group with the real volley
    /// bonus, minus the danger at the squares the movers end on. Among blocks where such a group
    /// (3+ shooters, at least one moving in, worth firing) exists, it strikes the one holding the
    /// most enemy soldiers - a block volley hits every soldier in it - with the group value
    /// breaking ties. The movers step in, then everyone fires as one volley.
    pub(crate) fn ai_planned_volley(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool < 3 || p.i("block_attack") == 0 {
            return false;
        }
        let mut blocks: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team != team).map(|u| self.block_of(u.x, u.y)).collect();
        blocks.sort();
        blocks.dedup();
        // (score, movers [(id, square)], shooter ids, target id)
        let mut best: Option<(f32, Vec<(u32, (i32, i32))>, Vec<u32>, u32)> = None;
        for tb in blocks {
            let hits = |b: &Self, v: &[usize]| v.iter().any(|&t| b.units[t].team != team && b.block_of(b.units[t].x, b.units[t].y) == tb);
            let mut cand: Vec<(f32, usize, (i32, i32), Option<(i32, i32)>)> = vec![]; // (value, idx, from block, move-to square)
            let mut taken: Vec<(i32, i32)> = vec![];
            for i in 0..self.units.len() {
                let u = &self.units[i];
                if u.team != team || !self.can_attack(p, i) {
                    continue;
                }
                if hits(self, &self.targets(p, i)) {
                    let ub = self.block_of(u.x, u.y);
                    cand.push((self.mx_volley_value(p, team, &[(i, ub)], tb), i, ub, None));
                    continue;
                }
                let after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0;
                if u.attacks > 0 || !after || self.travel_left(p, i) <= 0 || self.moves_left(p, i) < 2 {
                    continue;
                }
                let (kind, ml) = (u.kind, self.moves_left(p, i));
                let sq = self
                    .reachable(p, i)
                    .into_iter()
                    .filter(|&((x, y), c)| ml > c && !taken.contains(&(x, y)) && hits(self, &self.targets_from(p, team, kind, x, y)))
                    .min_by_key(|&((x, y), c)| (c, x, y));
                if let Some(((x, y), _)) = sq {
                    let db = self.block_of(x, y);
                    let hp = u.hp.max(1) as f32;
                    let danger = self.ai_threat(p, team, kind, db) / hp;
                    cand.push((self.mx_volley_value(p, team, &[(i, db)], tb) - 0.5 * danger, i, db, Some((x, y))));
                    taken.push((x, y));
                }
            }
            cand.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            cand.truncate(pool);
            if cand.len() < 3 || !cand.iter().any(|c| c.3.is_some()) {
                continue;
            }
            let group: Vec<(usize, (i32, i32))> = cand.iter().map(|c| (c.1, c.2)).collect();
            let danger: f32 = cand
                .iter()
                .filter(|c| c.3.is_some())
                .map(|c| 0.5 * self.ai_threat(p, team, self.units[c.1].kind, c.2) / self.units[c.1].hp.max(1) as f32)
                .sum();
            let score = self.mx_volley_value(p, team, &group, tb) - danger;
            let Some(target) = self.units.iter().find(|v| v.team != team && self.block_of(v.x, v.y) == tb).map(|v| v.id) else { continue };
            // target the densest block (most enemy soldiers in it); the group's value only breaks ties
            let dense = self.units.iter().filter(|v| v.team != team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == tb)).count() as f32;
            let worth = score > 0.5; // the volley must still be worth firing
            let score = dense * 1000.0 + score;
            if worth && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                let movers = cand.iter().filter_map(|c| c.3.map(|sq| (self.units[c.1].id, sq))).collect();
                let ids = cand.iter().map(|c| self.units[c.1].id).collect();
                best = Some((score, movers, ids, target));
            }
        }
        let Some((_, movers, ids, target)) = best else { return false };
        for (id, (x, y)) in movers {
            self.do_move(p, id, x, y).ok();
        }
        if self.idx(target).is_none() {
            return true; // moved; the plan is redone next step
        }
        self.do_volley(p, &ids, target).is_ok()
    }

    pub(crate) fn effective_volley_pct(&self, p: &Params, profile_pct: f32) -> f32 {
        if FORCE_VOLLEY.with(|f| f.get()) {
            return 100.0; // Marshal playing a borrowed plan: always concentrate fire
        }
        let ov = p.get(&format!("t{}_volley_attack_percentage", self.active));
        if ov >= 0.0 { ov.clamp(0.0, 100.0) } else { profile_pct.clamp(0.0, 100.0) }
    }

    /// Before a forced volley on block `blk`: units of the active team that cannot reach it yet
    /// but can still move and then fire (enough action budget) step into a square from which
    /// they can, so they join the volley. The shooter `i` itself stays put.
    pub(crate) fn ai_converge(&mut self, p: &Params, i: usize, tgt_team: u8, blk: (i32, i32)) {
        let shooter = self.units[i].id;
        let hits = |b: &Self, v: &[usize]| v.iter().any(|&t| b.units[t].team == tgt_team && b.block_of(b.units[t].x, b.units[t].y) == blk);
        let ids: Vec<u32> = self.units.iter().filter(|u| u.team == self.active && u.id != shooter).map(|u| u.id).collect();
        for id in ids {
            let Some(k) = self.idx(id) else { continue };
            let u = &self.units[k];
            let after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0;
            if u.attacks > 0 || !after || self.travel_left(p, k) <= 0 || self.moves_left(p, k) < 2 || hits(self, &self.targets(p, k)) {
                continue;
            }
            let (team, kind) = (u.team, u.kind);
            let best = self
                .reachable(p, k)
                .into_iter()
                .filter(|&((x, y), c)| self.moves_left(p, k) > c && hits(self, &self.targets_from(p, team, kind, x, y)))
                .min_by_key(|&((x, y), c)| (c, x, y));
            if let Some(((x, y), _)) = best {
                self.do_move(p, id, x, y).ok();
            }
        }
    }

    pub(crate) fn try_ai_attack(&mut self, p: &Params, i: usize, j: usize, profile_pct: f32) -> bool {
        let id = self.units[i].id;
        let tid = self.units[j].id;
        let tgt_team = self.units[j].team;
        let blk = self.block_of(self.units[j].x, self.units[j].y);
        let block_mode = p.i("block_attack") != 0;
        let pool = self.pool().max(0) as usize;
        if pool >= 2 && block_mode && FORCE_VOLLEY.with(|f| f.get()) {
            self.ai_converge(p, i, tgt_team, blk);
        }
        let i = self.idx(id).unwrap_or(i);
        let pool = self.pool().max(0) as usize;
        if pool >= 2 {
            let mut others: Vec<usize> = (0..self.units.len())
                .filter(|&k| {
                    k != i
                        && self.units[k].team == self.active
                        && self.targets(p, k).iter().any(|&t| {
                            if block_mode {
                                self.units[t].team == tgt_team && self.block_of(self.units[t].x, self.units[t].y) == blk
                            } else {
                                t == j
                            }
                        })
                })
                .collect();
            others.sort_by_key(|&k| self.units[k].id);
            let mut shooter_ids = vec![id];
            for k in others {
                if shooter_ids.len() >= pool {
                    break;
                }
                shooter_ids.push(self.units[k].id);
            }
            let victims_hp: i32 = if block_mode {
                self.units
                    .iter()
                    .filter(|v| v.team != self.active && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == blk))
                    .map(|v| v.hp)
                    .sum()
            } else {
                self.units[j].hp
            };
            if victims_hp <= 3 && shooter_ids.len() > 2 {
                shooter_ids.truncate(2);
            }
            if shooter_ids.len() >= 2 {
                let pct = self.effective_volley_pct(p, profile_pct);
                let fire_volley = pct >= 100.0 || (pct > 0.0 && rand01() * 100.0 < pct);
                if fire_volley {
                    return self.do_volley(p, &shooter_ids, tid).is_ok();
                }
            }
        }
        self.do_attack(p, id, tid).is_ok()
    }

    pub fn ai_turn(&mut self, p: &Params) {
        while self.ai_step(p) {}
        self.end_turn(p);
    }

    pub fn run_to_end(&mut self, p: &Params) {
        while self.winner.is_none() {
            self.ai_turn(p);
        }
    }
}
