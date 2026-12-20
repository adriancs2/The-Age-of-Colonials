//! AI placement: auto placement in the deployment phase and auto reinforce from the reserve.
use super::super::*;

/// Marshal's opening hold-back: share of foot/horse kept in reserve, drawn uniformly from this
/// range each battle (team 2; team 1 uses half). Env MX_HOLD="lo,hi" overrides it for tests.
const MARSHAL_HOLD: (f32, f32) = (0.2, 0.6);
/// Chance (team 2; team 1 half) that each gun starts in reserve as a hidden counter-battery gun.
const MARSHAL_GUN_HOLD: f32 = 0.3;
/// Marshal as team 2 (moving second): fewest guns kept in reserve at deployment. In 80 team-2
/// test games, 2+ guns held back won 80%, 0-1 held back 62% (opening volleys hit them first).
const MARSHAL_GUN_FLOOR_T2: usize = 2;
/// From this turn on Marshal brings in whatever reserve is left, wanted or not.
const MARSHAL_ALL_IN_TURN: u32 = 5;

fn marshal_hold_range() -> (f32, f32) {
    if let Ok(v) = std::env::var("MX_HOLD") {
        let n: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if n.len() == 2 {
            return (n[0].clamp(0.0, 1.0), n[1].clamp(n[0].clamp(0.0, 1.0), 1.0));
        }
    }
    MARSHAL_HOLD
}

impl Battle {
    /// Squares of `team`'s deployment `row`, front-most first.
    pub(crate) fn row_squares(&self, team: u8, row: i32) -> Vec<(i32, i32)> {
        let mut ys: Vec<i32> = (0..self.rows).filter(|&y| self.row_of(team, y) == row).collect();
        if team == 1 {
            ys.reverse(); // team 1 faces +y
        }
        ys.iter().flat_map(|&y| (0..self.cols).map(move |x| (x, y))).collect()
    }

    /// Auto placement (deployment phase) for `team`. Marshal (style 11, AI side) uses its own
    /// engineered layout (`marshal_place`); every other script, and the Auto placement button
    /// for a human side, uses `random_place`. All randomness draws hardware entropy (see
    /// `rand_below`).
    pub fn auto_place(&mut self, p: &Params, team: u8) -> Result<String, String> {
        if !self.deploying {
            return Err("auto placement is for the deployment phase".into());
        }
        let ids: Vec<u32> = self.units.iter().filter(|u| u.team == team).map(|u| u.id).collect();
        for id in ids {
            self.undeploy(id).ok();
            self.log.pop();
        }
        let ai = p.team(team, "ai") != 0;
        let how = if ai && self.ai_style_of(p, team) == 11 {
            self.marshal_place(p, team)
        } else if ai && self.ai_style_of(p, team) == 3 && !super::gunline_old() {
            self.gunline_place(p, team)
        } else {
            self.random_place(p, team)
        };
        let placed = self.units.iter().filter(|u| u.team == team).count();
        let res = self.reserve.iter().filter(|u| u.team == team).count();
        let m = format!("T{team} auto placement ({how}): {placed} deployed, {res} in reserve");
        self.log.push(m.clone());
        Ok(m)
    }

    /// Shuffle in place with the battle RNG (hardware entropy unless seeded).
    fn shuffle<T>(v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, ai_rand_below(i + 1));
        }
    }

    /// Place `id` on the first valid square of `cands`, in the order given. Returns success.
    pub(super) fn place_first(&mut self, p: &Params, id: u32, cands: &[(i32, i32)]) -> bool {
        for &(x, y) in cands {
            if self.deploy_check(p, id, x, y).is_ok() {
                self.deploy(p, id, x, y).ok();
                self.log.pop();
                return true;
            }
        }
        false
    }

    /// Random placement for every script but Marshal: a coin decides full deployment (nothing
    /// held back) or partial (a random number of random foot/horse, up to the reserve cap,
    /// stay in reserve); every deployed unit takes a random free square of rows 1-2.
    fn random_place(&mut self, p: &Params, team: u8) -> String {
        let mut pool: Vec<u32> = self.reserve.iter().filter(|u| u.team == team).map(|u| u.id).collect();
        let total = pool.len();
        let cap = Self::reserve_cap(p, total);
        let mut ic: Vec<u32> = self.reserve.iter().filter(|u| u.team == team && u.kind != Kind::Artillery).map(|u| u.id).collect();
        let full = cap == 0 || ic.is_empty() || ai_rand_below(2) == 0;
        let keep: Vec<u32> = if full {
            vec![]
        } else {
            Self::shuffle(&mut ic);
            let n = 1 + ai_rand_below(cap.min(ic.len()));
            ic.into_iter().take(n).collect()
        };
        pool.retain(|id| !keep.contains(id));
        Self::shuffle(&mut pool);
        // guns go first (random squares still), so a crowded field never leaves one unplaced
        let is_gun = |b: &Self, id: u32| b.reserve.iter().any(|u| u.id == id && u.kind == Kind::Artillery);
        let (mut g, rest): (Vec<u32>, Vec<u32>) = pool.into_iter().partition(|&id| is_gun(self, id));
        g.extend(rest);
        let pool = g;
        let mut squares: Vec<(i32, i32)> = self.row_squares(team, 1).into_iter().chain(self.row_squares(team, 2)).collect();
        for id in pool {
            Self::shuffle(&mut squares);
            self.place_first(p, id, &squares);
        }
        if full { "random, full".into() } else { format!("random, {} held back", keep.len()) }
    }

    /// Own units of `team` whose head stands in block `blk`.
    fn block_load(&self, team: u8, blk: (i32, i32)) -> usize {
        self.units.iter().filter(|u| u.team == team && self.block_of(u.x, u.y) == blk).count()
    }

    /// Marshal's mixed-strategy layout. Blind fire hits a whole block, so Marshal spreads out,
    /// and every choice below is drawn fresh each battle (hardware entropy):
    /// - hold back: a random share of foot/horse, drawn from MARSHAL_HOLD (team 2; team 1
    ///   half), picked at random among them and capped by the reserve limit; each gun stays
    ///   back with chance MARSHAL_GUN_HOLD (team 1 half), but at least one gun is deployed;
    /// - row weight: one draw `w1` in 20%..80% = the chance that each deployed unit prefers
    ///   row 1 over row 2 (no fixed row for any arm);
    /// - guns first, one per block: each gun draws its row with `w1`, then takes the block
    ///   holding the fewest own guns, so no block holds two guns while a free one remains;
    /// - foot and horse: each draws its row with `w1`, then takes the least crowded block.
    /// Ties are broken at random; within a block the square is random (see `marshal_spread`).
    fn marshal_place(&mut self, p: &Params, team: u8) -> String {
        let mut res: Vec<Unit> = self.reserve.iter().filter(|u| u.team == team).cloned().collect();
        let total = res.len();
        // mixed strategy: hold back a random share of foot/horse (team 2 more, since it takes
        // the first shelling) and each gun with its own chance; nothing about it is fixed
        let (lo, hi) = marshal_hold_range();
        let scale = if team == 2 { 1.0 } else { 0.5 };
        let share = (lo + (hi - lo) * ai_rand01()) * scale;
        let mut ic: Vec<u32> = res.iter().filter(|u| u.kind != Kind::Artillery).map(|u| u.id).collect();
        Self::shuffle(&mut ic);
        let n_hold = ((share * ic.len() as f32).round() as usize).min(Self::reserve_cap(p, total));
        let mut held: Vec<u32> = ic.into_iter().take(n_hold).collect();
        let gun_ids: Vec<u32> = res.iter().filter(|u| u.kind == Kind::Artillery).map(|u| u.id).collect();
        let gun_chance = MARSHAL_GUN_HOLD * scale;
        let mut guns_held: Vec<u32> = gun_ids.iter().copied().filter(|_| ai_rand01() < gun_chance).collect();
        // moving second, the enemy's opening volleys land before our guns fire: at least
        // MARSHAL_GUN_FLOOR_T2 guns wait in reserve (the roll above may hold more)
        if team == 2 {
            let mut spare: Vec<u32> = gun_ids.iter().copied().filter(|g| !guns_held.contains(g)).collect();
            while guns_held.len() < MARSHAL_GUN_FLOOR_T2.min(gun_ids.len().saturating_sub(1)) && !spare.is_empty() {
                // Marshal's own dice, so the seeded sequence of the other scripts is untouched
                let k = ai_rand_below(spare.len());
                guns_held.push(spare.swap_remove(k));
            }
        }
        if guns_held.len() == gun_ids.len() && !gun_ids.is_empty() {
            guns_held.pop(); // keep at least one gun on the field
        }
        held.extend(guns_held.iter().copied());
        res.retain(|u| !held.contains(&u.id));
        // the rest stand in row 1 or row 2 by a random weight per battle (no fixed row)
        let w1 = 0.2 + 0.6 * ai_rand01();
        let how = format!("Marshal mixed: {} foot/horse + {} gun(s) held back, row-1 weight {:.0}%", held.len() - guns_held.len(), guns_held.len(), w1 * 100.0);
        self.marshal_spread(p, team, &res, w1);
        how
    }

    /// Spread `res` over the deployment blocks: guns one per block, everyone else into the
    /// least crowded block; each unit's row is drawn with `w1` = chance of row 1.
    fn marshal_spread(&mut self, p: &Params, team: u8, res: &[Unit], w1: f32) {
        let res: Vec<Unit> = res.to_vec();
        let lanes = (self.cols / self.bw).max(1);
        let block_row = |r: i32| -> i32 { if team == 1 { r - 1 } else { self.rows / self.bh - r } };
        let blocks_of = |r: i32| -> Vec<(i32, i32)> { (0..lanes).map(|bx| (bx, block_row(r))).collect() };
        let (r1, r2) = (blocks_of(1), blocks_of(2));
        let squares_in = |b: &Self, blk: (i32, i32)| -> Vec<(i32, i32)> {
            let mut v: Vec<(i32, i32)> = (blk.1 * b.bh..(blk.1 + 1) * b.bh).flat_map(|y| (blk.0 * b.bw..(blk.0 + 1) * b.bw).map(move |x| (x, y))).collect();
            Self::shuffle(&mut v);
            v
        };
        // put `id` into the least crowded of `blocks` (earlier list = preferred on ties)
        let place_spread = |b: &mut Self, id: u32, prefs: &[Vec<(i32, i32)>]| -> bool {
            let mut order: Vec<(usize, usize, usize, (i32, i32))> = vec![];
            for (rank, list) in prefs.iter().enumerate() {
                let mut l = list.clone();
                Self::shuffle(&mut l);
                for (k, blk) in l.into_iter().enumerate() {
                    order.push((b.block_load(team, blk), rank, k, blk));
                }
            }
            order.sort();
            for (_, _, _, blk) in order {
                let sq = squares_in(b, blk);
                if b.place_first(p, id, &sq) {
                    return true;
                }
            }
            false
        };
        // guns: one per block (least gunned first); the row of each is drawn with w1
        let mut guns: Vec<u32> = res.iter().filter(|u| u.kind == Kind::Artillery).map(|u| u.id).collect();
        Self::shuffle(&mut guns);
        for id in guns {
            let (first, second) = if ai_rand01() < w1 { (&r1, &r2) } else { (&r2, &r1) };
            let gun_load = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && b.block_of(u.x, u.y) == blk).count();
            let mut order: Vec<(usize, usize, usize, (i32, i32))> = vec![];
            for (rank, list) in [first, second].into_iter().enumerate() {
                let mut l = list.clone();
                Self::shuffle(&mut l);
                for (k, blk) in l.into_iter().enumerate() {
                    order.push((gun_load(self, blk), rank, k, blk));
                }
            }
            order.sort();
            for (_, _, _, blk) in order {
                let sq = squares_in(self, blk);
                if self.place_first(p, id, &sq) {
                    break;
                }
            }
        }
        // foot and horse: least crowded block, the row drawn with w1 per unit
        let mut rest: Vec<u32> = res.iter().filter(|u| u.kind != Kind::Artillery).map(|u| u.id).collect();
        Self::shuffle(&mut rest);
        for id in rest {
            let prefs = if ai_rand01() < w1 { [r1.clone(), r2.clone()] } else { [r2.clone(), r1.clone()] };
            place_spread(self, id, &prefs);
        }
    }
    /// Auto reinforce for the active team (once per turn, as many units as slots allow): a gun when a
    /// row-1 slot has an enemy in its lane; infantry/cavalry when the field is empty, losses
    /// reach `reserve_commit_loss`, the guns are unscreened or the enemy has more inf+cav.
    /// Places every reserve unit the policy wants while free row-1 slots last (once a commit
    /// of foot/horse is triggered it keeps going until the reserve or the slots run out).
    pub fn ai_reinforce(&mut self, p: &Params) -> bool {
        self.fogged_ai(p, |b| b.ai_reinforce_raw(p))
    }

    fn ai_reinforce_raw(&mut self, p: &Params) -> bool {
        let team = self.active;
        let t = (team - 1) as usize;
        if self.deploying || self.winner.is_some() || self.auto_turn[t] == self.turn {
            return false;
        }
        let mut placed = false;
        let mut committed = false;
        while self.reserve.iter().any(|u| u.team == team) && self.winner.is_none() {
            match self.reinforce_one(p, team, &mut committed) {
                true => placed = true,
                false => break,
            }
        }
        if placed {
            self.auto_turn[t] = self.turn;
        }
        placed
    }

    /// Marshal's arrivals: a reserve unit enters row 1 only when it can act at once, so it never
    /// stands idle under shelling. A gun enters where it sees a target, or in a lane where
    /// memory suspects unseen guns within its range (it then fires blind); foot/horse enter
    /// when an enemy is visible within their reach from row 1 (travel + musket range). From
    /// MARSHAL_ALL_IN_TURN, or once the field is empty or losses reach `reserve_commit_loss`,
    /// everything comes in.
    pub(crate) fn marshal_reinforce_one(&mut self, p: &Params, team: u8) -> bool {
        let t = (team - 1) as usize;
        let res: Vec<Unit> = self.reserve.iter().filter(|u| u.team == team).cloned().collect();
        let field = self.units.iter().filter(|u| u.team == team).count();
        let lost = self.start_count[t].saturating_sub(field + res.len());
        let all_in = self.turn >= MARSHAL_ALL_IN_TURN || field == 0 || lost as f32 >= p.get("reserve_commit_loss") * self.start_count[t] as f32;
        // opening turns (shelled or not): held-back guns come in before the guns on the field
        // fire, so they all join the first volley
        let opening = self.marshal_unshelled_opening() || (self.turn <= 2 && !super::mem_off());
        let mut best: Option<(i32, u32, (i32, i32))> = None;
        for u in &res {
            for (x, y) in self.deploy_slots(p, u.id) {
                let score = if u.kind == Kind::Artillery {
                    let seen = self.targets_from(p, team, u.kind, x, y).len() as i32;
                    let blk = self.block_of(x, y);
                    let lane = self.mem[t].suspected(blk.0, self.turn).map(|(g, row)| {
                        let d = (row - blk.1).abs();
                        let tmp = Unit { x, y, ..u.clone() };
                        let (lo, hi) = Self::range(p, &tmp);
                        if d >= lo && d <= hi { g } else { 0.0 }
                    }).unwrap_or(0.0);
                    if seen > 0 { 10 + seen } else if lane >= 0.5 || opening { 5 } else if all_in { 1 } else { 0 }
                } else {
                    // reach in blocks from this slot: travel, then musket / carbine range 1
                    let reach = if u.kind == Kind::Cavalry { 3 } else { 2 };
                    let blk = self.block_of(x, y);
                    let near = self.units.iter().filter(|v| v.team != team).map(|v| {
                        let b = self.block_of(v.x, v.y);
                        (b.0 - blk.0).abs().max((b.1 - blk.1).abs())
                    }).min().unwrap_or(99);
                    if near <= reach { 8 - near } else if all_in { 1 } else { 0 }
                };
                if score > 0 && best.map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, u.id, (x, y)));
                }
            }
        }
        match best {
            Some((s, id, (x, y))) => {
                let k = self.any_unit(id).map(|u| u.kind.name()).unwrap_or("unit");
                let gun = self.any_unit(id).map(|u| u.kind == Kind::Artillery).unwrap_or(false);
                let why = match (gun, s) {
                    (_, 1) => "all reserves committed",
                    (true, s) if s >= 10 => "a target in sight",
                    (true, _) if self.marshal_unshelled_opening() => "opening counter-battery (not shelled yet)",
                    (true, _) if self.turn <= 2 => "opening: joins the guns' first volley",
                    (true, _) => "memory suspects guns in its lane",
                    (false, _) => "an enemy within reach",
                };
                self.ai_note(|| format!("reserve {k}#{id} enters at ({x},{y}): {why}"));
                self.deploy(p, id, x, y).is_ok()
            }
            None => false,
        }
    }

    fn reinforce_one(&mut self, p: &Params, team: u8, committed: &mut bool) -> bool {
        if p.team(team, "ai") != 0 && self.ai_style_of(p, team) == 11 && !super::mem_off() {
            return self.marshal_reinforce_one(p, team);
        }
        if p.team(team, "ai") != 0 && self.ai_style_of(p, team) == 3 && !super::gunline_old() {
            if let Some(r) = self.gunline_reinforce_one(p, team) {
                return r;
            }
        }
        let t = (team - 1) as usize;
        let mut res: Vec<Unit> = self.reserve.iter().filter(|u| u.team == team).cloned().collect();
        res.sort_by_key(|u| (-u.hp, u.id));
        let mut best: Option<(usize, u32, (i32, i32))> = None;
        for u in res.iter().filter(|u| u.kind == Kind::Artillery) {
            for (x, y) in self.deploy_slots(p, u.id) {
                let n = self.targets_from(p, team, u.kind, x, y).len();
                if n > 0 && best.map(|b| n > b.0).unwrap_or(true) {
                    best = Some((n, u.id, (x, y)));
                }
            }
        }
        if best.is_none() {
            let own = |k: &dyn Fn(&Unit) -> bool| self.units.iter().filter(|u| u.team == team && k(u)).count();
            let field = own(&|_| true);
            let lost = self.start_count[t].saturating_sub(field + res.len());
            let ic = own(&|u| u.kind != Kind::Artillery);
            let enemy_ic = self.units.iter().filter(|u| u.team != team && u.kind != Kind::Artillery).count();
            let guns = own(&|u| u.kind == Kind::Artillery);
            let screen = own(&|u| u.kind != Kind::Artillery && self.row_of(team, u.y) <= 2);
            let commit = *committed || field == 0 || lost as f32 >= p.get("reserve_commit_loss") * self.start_count[t] as f32 || screen < guns || ic < enemy_ic;
            if commit {
                *committed = true;
                let gun_x: Vec<i32> = self.units.iter().filter(|v| v.team == team && v.kind == Kind::Artillery).map(|v| v.x).collect();
                let mid = (self.cols - 1) as f32 / 2.0;
                for u in res.iter().filter(|u| u.kind != Kind::Artillery) {
                    if let Some(q) = self.deploy_slots(p, u.id).into_iter().min_by_key(|&(x, _)| (!gun_x.contains(&x) as i32, ((x as f32 - mid).abs() * 10.0) as i32)) {
                        best = Some((0, u.id, q));
                        break;
                    }
                }
            }
        }
        match best {
            Some((_, id, (x, y))) => self.deploy(p, id, x, y).is_ok(),
            None => false,
        }
    }
}
