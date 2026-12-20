//! Style 3 "Gunline": one massed battery behind a fixed defensive screen.
//!
//! - Deployment: a hardware-entropy vote picks the battery lane (0, 1 or 2) and which of the
//!   two deployment rows is primary (row 1 = own edge, or row 2). Guns fill the primary block of
//!   that lane, the rest the secondary block; guns that still do not fit trigger a fresh
//!   lane + row vote. Team 2 (moving second) first keeps 2-4 guns (entropy) in reserve so the
//!   enemy's turn-1 strike cannot find them; they enter on its own first turn, in the battery's
//!   lane (row voted again), so they join the first volley. Foot and horse all deploy.
//! - Blind fire: each lane's guns fire one super volley at the unseen block of their lane they
//!   believe fullest (battle memory; shelling lowers a block's belief, so the enemy's rows 1 and
//!   2 take turns). Equal beliefs go to an entropy vote.
//! - Suspect-empty lane: nothing visible in the guns' lane while enemies show up in another
//!   lane, or both enemy rows there believed under half full. The guns get one entropy vote a
//!   turn: plan 1 shift a lane toward the enemy (most sighted, then fullest belief), plan 2
//!   keep the battery firing blind.
//! - Counter-battery: a lane where enemy guns fired from the fog (battle memory) is never
//!   treated as empty: the guns keep shelling its rows 1 and 2 by turns until the lane goes
//!   silent (no gunfire from it through an enemy turn) or the memory fades. Then the guns shift,
//!   without a vote, toward the next lane remembered for enemy gunfire.
//! - Counter-battery (line holds): while our foot and horse hold and no enemy foot or horse is
//!   close, a lane that remembers enemy guns firing shells the enemy base line (their row 1)
//!   with 3-gun volleys, alternating with row 2, until the lane goes silent.
//! - Spotted enemies, by logic: 1) infantry one block from reaching us, 2) cavalry two blocks
//!   from reaching us (cavalry first), 3) otherwise the densest enemy block the guns can hit;
//!   all guns in the lane that reach it fire together.
//! - Defence: foot and horse march to own rows 3-4 only, spread over the lanes, and hold there,
//!   firing at whatever comes into reach.
//! - Spread: once an enemy is sighted (or after `OPENING_TURNS` turns) the guns side-step until
//!   every lane holds the same number of guns, then keep the alternating blind fire per lane.
use super::super::*;
use super::super::memory::OCC_PICK;

/// Most turns of massed opening fire before the guns spread out regardless.
const OPENING_TURNS: u32 = 4;

impl Battle {
    /// Block-row index of `team`'s row `r` (row 1 = that team's own edge).
    fn gl_block_row(&self, team: u8, r: i32) -> i32 {
        if team == 1 { r - 1 } else { self.rows / self.bh - r }
    }

    fn gl_block_squares(&self, blk: (i32, i32)) -> Vec<(i32, i32)> {
        (blk.1 * self.bh..(blk.1 + 1) * self.bh).flat_map(|y| (blk.0 * self.bw..(blk.0 + 1) * self.bw).map(move |x| (x, y))).collect()
    }

    /// Gunline deployment (see the module notes). Returns a summary for the log.
    pub(crate) fn gunline_place(&mut self, p: &Params, team: u8) -> String {
        let t = (team - 1) as usize;
        let lanes = (self.cols / self.bw).max(1);
        let guns: Vec<u32> = self.reserve.iter().filter(|u| u.team == team && u.kind == Kind::Artillery).map(|u| u.id).collect();
        let held = if team == 2 && guns.len() > 1 { (2 + super::ai_rand_below(3)).min(guns.len() - 1) } else { 0 };
        let mut to_place: Vec<u32> = guns[held.min(guns.len())..].to_vec();
        let lane = super::ai_rand_below(lanes as usize) as i32;
        let prim = 1 + super::ai_rand_below(2) as i32;
        self.gl[t] = (lane, 0, 0, false);
        let mut how = format!("Gunline: battery lane {lane}, primary row {prim}, {held} gun(s) held back");
        let (mut vl, mut vr) = (lane, prim);
        for _vote in 0..6 {
            for r in [vr, 3 - vr] {
                let blk = (vl, self.gl_block_row(team, r));
                let sq = self.gl_block_squares(blk);
                to_place.retain(|&id| !self.place_first(p, id, &sq));
            }
            if to_place.is_empty() {
                break;
            }
            // guns left over: a fresh lane + row vote
            vl = super::ai_rand_below(lanes as usize) as i32;
            vr = 1 + super::ai_rand_below(2) as i32;
            how += &format!("; overflow vote lane {vl} row {vr}");
        }
        // foot and horse: every one deploys, on random free squares of rows 1-2
        let mut rest: Vec<u32> = self.reserve.iter().filter(|u| u.team == team && u.kind != Kind::Artillery).map(|u| u.id).collect();
        let mut squares: Vec<(i32, i32)> = self.row_squares(team, 1).into_iter().chain(self.row_squares(team, 2)).collect();
        for i in (1..rest.len()).rev() {
            rest.swap(i, super::ai_rand_below(i + 1));
        }
        // horse first: it needs a free column, infantry fills single squares around it
        let is_horse = |b: &Self, id: u32| b.reserve.iter().any(|u| u.id == id && u.kind == Kind::Cavalry);
        let (mut horse, foot): (Vec<u32>, Vec<u32>) = rest.into_iter().partition(|&id| is_horse(self, id));
        horse.extend(foot);
        let rest = horse;
        for id in rest {
            for i in (1..squares.len()).rev() {
                squares.swap(i, super::ai_rand_below(i + 1));
            }
            self.place_first(p, id, &squares);
        }
        how
    }

    /// Gunline reinforcement: a reserve gun enters at once, in the battery's lane (row voted),
    /// or after a fresh lane + row vote when that lane has no slot. Foot/horse: default policy.
    pub(crate) fn gunline_reinforce_one(&mut self, p: &Params, team: u8) -> Option<bool> {
        let t = (team - 1) as usize;
        let lanes = (self.cols / self.bw).max(1);
        let gun = self.reserve.iter().find(|u| u.team == team && u.kind == Kind::Artillery).map(|u| u.id)?;
        let slots = self.deploy_slots(p, gun);
        if slots.is_empty() {
            return Some(false);
        }
        let lane_ok = |b: &Self, l: i32| slots.iter().any(|q| b.block_of(q.0, q.1).0 == l);
        let mut lane = self.gl[t].0;
        if lane < 0 || !lane_ok(self, lane) {
            let open: Vec<i32> = (0..lanes).filter(|&l| lane_ok(self, l)).collect();
            lane = open[super::ai_rand_below(open.len())];
        }
        let row = 1 + super::ai_rand_below(2) as i32;
        let pick = |r: i32| slots.iter().copied().find(|q| self.block_of(q.0, q.1) == (lane, self.gl_block_row(team, r)));
        let q = match pick(row).or_else(|| pick(3 - row)).or_else(|| slots.iter().copied().find(|q| self.block_of(q.0, q.1).0 == lane)) {
            Some(q) => q,
            None => return Some(false),
        };
        self.ai_note(|| format!("Gunline reserve gun #{gun} enters lane {lane} (row vote {row})"));
        Some(self.deploy(p, gun, q.0, q.1).is_ok())
    }

    pub(crate) fn ai_step_gunline(&mut self, p: &Params) -> bool {
        let team = self.active;
        let t = (team - 1) as usize;
        if self.gl[t].0 < 0 {
            // deployed by hand or another path: adopt the lane holding most guns
            let lanes = (self.cols / self.bw).max(1);
            let best = (0..lanes).max_by_key(|&l| self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && self.block_of(u.x, u.y).0 == l).count()).unwrap_or(0);
            self.gl[t].0 = best;
        }
        let seen_foe = self.units.iter().any(|v| v.team != team);
        if !self.gl[t].3 && (seen_foe || self.turn > OPENING_TURNS) {
            self.gl[t].3 = true;
            let why = if seen_foe { "enemy sighted" } else { "opening over" };
            self.ai_note(|| format!("Gunline: {why}, guns spread over the lanes"));
        }
        self.gunline_counter_battery(p) || self.gunline_gun_fire(p) || self.swarm_volley(p) || self.gunline_hold_line(p) || self.gunline_lane_check(p) || (self.gl[t].3 && self.gunline_spread(p)) || self.gunline_bombard(p)
    }

    /// Does our line hold? True while we still have foot or horse and no enemy foot or horse
    /// is close enough to threaten our guns (infantry within 2 blocks, cavalry within 3).
    fn gl_line_holds(&self) -> bool {
        let team = self.active;
        if !self.units.iter().any(|u| u.team == team && u.kind != Kind::Artillery) {
            return false;
        }
        let own: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery).map(|u| self.block_of(u.x, u.y)).collect();
        if own.is_empty() {
            return false;
        }
        let reach = |b: (i32, i32)| own.iter().map(|o| (o.0 - b.0).abs().max((o.1 - b.1).abs())).min().unwrap_or(99);
        !self.units.iter().any(|v| {
            v.team != team
                && match v.kind {
                    Kind::Cavalry => reach(self.block_of(v.x, v.y)) <= 3,
                    Kind::Infantry => reach(self.block_of(v.x, v.y)) <= 2,
                    Kind::Artillery => false,
                }
        })
    }

    /// Counter-battery while the line holds: each lane that remembers enemy guns firing shells
    /// the enemy base line (their row 1) with heavy 3-gun volleys. Successive volleys alternate
    /// between row 1 and row 2 (the parity also flips each turn). A sighted enemy gun in the
    /// target block is shot directly; otherwise the volley is blind. Stops when the lane goes
    /// silent (no suspected guns left).
    fn gunline_counter_battery(&mut self, p: &Params) -> bool {
        if !self.gl_line_holds() {
            return false;
        }
        let team = self.active;
        let foe = 3 - team;
        let lanes = (self.cols / self.bw).max(1);
        for l in 0..lanes {
            if !self.gl_lane_has_guns(l) {
                continue;
            }
            let ready = self.gl_ready_in(p, l);
            if ready.is_empty() {
                continue;
            }
            // guns of this lane that already fired this turn decide the alternation
            let fired = self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && u.attacks > 0 && self.block_of(u.x, u.y).0 == l).count() as i64;
            let order = if (fired / 3 + self.turn as i64) % 2 == 0 { [1, 2] } else { [2, 1] };
            for r in order {
                let blk = (l, self.gl_block_row(foe, r));
                let ids: Vec<u32> = ready
                    .iter()
                    .filter(|&&i| {
                        let u = &self.units[i];
                        let (lo, hi) = Self::range(p, u);
                        let d = (self.block_of(u.x, u.y).1 - blk.1).abs();
                        d >= lo && d <= hi
                    })
                    .take(3)
                    .map(|&i| self.units[i].id)
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                let n = ids.len();
                let sighted = if self.block_seen(p, team, blk) { self.units.iter().find(|v| v.team != team && v.kind == Kind::Artillery && self.block_of(v.x, v.y) == blk).map(|v| v.id) } else { None };
                let ok = match sighted {
                    Some(tid) => {
                        self.ai_note(|| format!("Gunline counter-battery: {n} gun(s) volley enemy battery #{tid} on base line {blk:?} (lane {l})"));
                        self.do_volley(p, &ids, tid).is_ok()
                    }
                    None => {
                        self.ai_note(|| format!("Gunline counter-battery: {n} gun(s) blind at enemy base line {blk:?} (lane {l}, row {r})"));
                        self.do_blind_fire(p, &ids, blk).is_ok()
                    }
                };
                if ok {
                    return true;
                }
            }
        }
        false
    }

    /// Guns of `team` in lane `l` that can still fire this turn.
    fn gl_ready_in(&self, p: &Params, l: i32) -> Vec<usize> {
        let team = self.active;
        (0..self.units.len()).filter(|&i| self.units[i].team == team && self.units[i].kind == Kind::Artillery && self.ai_blk(i).0 == l && self.can_attack(p, i)).collect()
    }

    /// Does memory suspect enemy guns in lane `l` (fired from the fog, not yet gone silent)?
    fn gl_lane_has_guns(&self, l: i32) -> bool {
        let team = self.active;
        self.mem[(team - 1) as usize].suspected(l, self.turn).is_some() && !self.lane_silent(team, l)
    }

    /// Is lane `l` suspected empty? Nothing visible in it, and either enemies are visible in
    /// another lane, or memory believes both enemy rows there are under half full (shelled
    /// without any sign of life).
    fn gl_lane_suspect_empty(&self, l: i32) -> bool {
        let team = self.active;
        let foe = 3 - team;
        let lane_of = |v: &Unit| self.block_of(v.x, v.y).0;
        // a lane with suspected enemy guns is never empty: it is shelled until it goes silent
        if self.gl_lane_has_guns(l) || self.units.iter().any(|v| v.team != team && lane_of(v) == l) {
            return false;
        }
        let elsewhere = self.units.iter().any(|v| v.team != team && lane_of(v) != l);
        let r1 = self.block_occ(team, (l, self.gl_block_row(foe, 1)));
        let r2 = self.block_occ(team, (l, self.gl_block_row(foe, 2)));
        elsewhere || (r1 < OCC_PICK && r2 < OCC_PICK)
    }

    /// Suspect-empty lane: the guns there get one entropy vote per turn, plan 1 shift lane
    /// (toward the lane with the most sighted enemies, then the highest belief), plan 2 keep
    /// up the blind fire. A shift moves the guns one lane sideways, one gun per step.
    fn gunline_lane_check(&mut self, p: &Params) -> bool {
        let team = self.active;
        let foe = 3 - team;
        let lanes = (self.cols / self.bw).max(1);
        for l in 0..lanes {
            let movers: Vec<usize> = (0..self.units.len())
                .filter(|&i| {
                    let u = &self.units[i];
                    u.team == team && u.kind == Kind::Artillery && self.ai_blk(i).0 == l && u.attacks == 0 && u.traveled == 0 && self.travel_left(p, i) > 0
                })
                .collect();
            if movers.is_empty() {
                continue;
            }
            // counter-battery: this lane is quiet (no suspected guns) but memory holds another
            // lane where enemy guns fired from the fog: shift toward it, no vote needed
            if !self.gl_lane_has_guns(l) {
                let gun_lanes: Vec<i32> = (0..lanes).filter(|&c| c != l && self.gl_lane_has_guns(c)).collect();
                if !gun_lanes.is_empty() {
                    let near = gun_lanes.iter().map(|&c| (c - l).abs()).min().unwrap();
                    let tied: Vec<i32> = gun_lanes.into_iter().filter(|&c| (c - l).abs() == near).collect();
                    let goal = tied[super::ai_rand_below(tied.len())];
                    if self.gl_shift_one(p, &movers, l, goal) {
                        return true;
                    }
                    continue;
                }
            }
            if !self.gl_lane_suspect_empty(l) {
                continue;
            }
            let fresh = !super::cached_vote_seen((team, 0x4000_0000 | l as u32, self.turn));
            let shift = super::cached_vote((team, 0x4000_0000 | l as u32, self.turn));
            if fresh {
                let plan = if shift { "plan 1: shift lane" } else { "plan 2: keep the battery firing blind" };
                self.ai_note(|| format!("Gunline: lane {l} suspected empty; entropy vote -> {plan}"));
            }
            if !shift {
                continue;
            }
            // where to: most sighted enemies, then the fullest believed enemy rows; ties by entropy
            let score = |b: &Self, c: i32| -> (bool, usize, i32) {
                let seen = b.units.iter().filter(|v| v.team != team && b.block_of(v.x, v.y).0 == c).count();
                let belief = b.block_occ(team, (c, b.gl_block_row(foe, 1))) + b.block_occ(team, (c, b.gl_block_row(foe, 2)));
                (b.gl_lane_has_guns(c), seen, (belief * 100.0) as i32)
            };
            let others: Vec<i32> = (0..lanes).filter(|&c| c != l && !self.gl_lane_suspect_empty(c)).collect();
            let others = if others.is_empty() { (0..lanes).filter(|&c| c != l).collect() } else { others };
            let best = match others.iter().map(|&c| score(self, c)).max() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<i32> = others.iter().copied().filter(|&c| score(self, c) == best).collect();
            let goal = tied[super::ai_rand_below(tied.len())];
            if self.gl_shift_one(p, &movers, l, goal) {
                return true;
            }
        }
        false
    }

    /// Move one of `movers` (guns in lane `l`) a lane sideways toward lane `goal`.
    fn gl_shift_one(&mut self, p: &Params, movers: &[usize], l: i32, goal: i32) -> bool {
        let t = (self.active - 1) as usize;
        if !self.gl_may_shift() {
            return false;
        }
        let dir = (goal - l).signum();
        for &i in movers {
            let ub = self.ai_blk(i);
            let id = self.units[i].id;
            let to: Vec<(i32, i32)> = self.ai_dests(p, i).into_iter().filter(|d| d.0 == (ub.0 + dir, ub.1)).map(|d| d.2).collect();
            if let Some(&pos) = to.first() {
                if self.gl[t].0 == l {
                    self.gl[t].0 = l + dir;
                }
                let why = if self.gl_lane_has_guns(goal) { "enemy guns remembered there" } else { "lane suspected empty" };
                self.ai_note(|| format!("Gunline gun #{id} shifts from lane {l} toward lane {goal} ({why})"));
                let ok = self.do_move(p, id, pos.0, pos.1).is_ok();
                if ok {
                    self.gl[t].2 = self.turn + 1;
                }
                return ok;
            }
        }
        false
    }

    /// Spotted enemies: each lane's guns fire one full volley at a block picked by logic.
    /// 1) infantry one block from reaching us (it can step in and fire next turn);
    /// 2) cavalry two blocks from reaching us (it rides 2 and fires);
    /// 3) no immediate threat: the densest enemy block the guns can hit.
    fn gunline_gun_fire(&mut self, p: &Params) -> bool {
        let team = self.active;
        let lanes = (self.cols / self.bw).max(1);
        let pool = self.pool().max(0) as usize;
        if pool == 0 {
            return false;
        }
        let own: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team == team).map(|u| self.block_of(u.x, u.y)).collect();
        let reach = |b: (i32, i32)| own.iter().map(|o| (o.0 - b.0).abs().max((o.1 - b.1).abs())).min().unwrap_or(99);
        for l in 0..lanes {
            let ready = self.gl_ready_in(p, l);
            if ready.is_empty() {
                continue;
            }
            // enemy blocks these guns can hit -> (guns that reach it, a target id)
            let mut blocks: Vec<((i32, i32), Vec<u32>, u32)> = vec![];
            for &i in &ready {
                let gid = self.units[i].id;
                for j in self.targets(p, i) {
                    let b = self.block_of(self.units[j].x, self.units[j].y);
                    let tid = self.units[j].id;
                    match blocks.iter_mut().find(|e| e.0 == b) {
                        Some(e) => {
                            if !e.1.contains(&gid) {
                                e.1.push(gid);
                            }
                        }
                        None => blocks.push((b, vec![gid], tid)),
                    }
                }
            }
            if blocks.is_empty() {
                continue;
            }
            let has = |b: &Self, blk: (i32, i32), k: Kind| b.units.iter().any(|v| v.team != team && v.kind == k && b.block_of(v.x, v.y) == blk);
            let men = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|v| v.team != team && b.block_of(v.x, v.y) == blk).count();
            // threat rank: 0 = cavalry within 3 blocks, 1 = infantry within 2, 2 = no threat
            let rank = |b: &Self, blk: (i32, i32)| -> (u8, i32) {
                let d = reach(blk);
                if has(b, blk, Kind::Cavalry) && d <= 3 {
                    (0, d)
                } else if has(b, blk, Kind::Infantry) && d <= 2 {
                    (1, d)
                } else {
                    (2, 0)
                }
            };
            let key = |b: &Self, e: &((i32, i32), Vec<u32>, u32)| {
                let (r, d) = rank(b, e.0);
                (r, d, -(men(b, e.0) as i32))
            };
            let best = blocks.iter().map(|e| key(self, e)).min().unwrap();
            let tied: Vec<usize> = (0..blocks.len()).filter(|&k| key(self, &blocks[k]) == best).collect();
            let k = tied[super::ai_rand_below(tied.len())];
            let (blk, mut ids, tid) = blocks.swap_remove(k);
            ids.truncate(pool);
            let why = match best.0 {
                0 => "logic 2: cavalry within two blocks of reaching us",
                1 => "logic 1: infantry one block from reaching us",
                _ => "logic 3: densest enemy block in the lane",
            };
            let n = ids.len();
            self.ai_note(|| format!("Gunline: {n} gun(s) volley block {blk:?} ({why})"));
            if self.do_volley(p, &ids, tid).is_ok() {
                return true;
            }
        }
        false
    }

    /// Blind fire: each lane's guns shell the unseen block of their lane they believe fullest
    /// (shelling lowers a block's belief, so rows 1 and 2 take turns); equal beliefs go to an
    /// entropy vote.
    fn gunline_bombard(&mut self, p: &Params) -> bool {
        if !self.fogged {
            return false;
        }
        let team = self.active;
        let lanes = (self.cols / self.bw).max(1);
        let nby = self.rows / self.bh;
        for l in 0..lanes {
            let ready = self.gl_ready_in(p, l);
            if ready.is_empty() {
                continue;
            }
            let ids: Vec<u32> = ready.iter().map(|&i| self.units[i].id).collect();
            // unseen blocks of this lane every ready gun can reach
            let cands: Vec<((i32, i32), i32)> = (0..nby)
                .map(|by| (l, by))
                .filter(|&blk| !self.block_seen(p, team, blk))
                .filter(|&blk| {
                    ready.iter().all(|&i| {
                        let u = &self.units[i];
                        let (lo, hi) = Self::range(p, u);
                        let d = (self.block_of(u.x, u.y).1 - blk.1).abs();
                        d >= lo && d <= hi
                    })
                })
                .map(|blk| (blk, (self.block_occ(team, blk) * 1000.0) as i32))
                .collect();
            // nothing believed occupied in reach (short-range guns): the farthest unseen block
            let fwd = |by: i32| if team == 1 { by } else { -by };
            let cands: Vec<((i32, i32), i32)> = if cands.iter().any(|c| c.1 > 0) {
                cands.into_iter().filter(|c| c.1 > 0).collect()
            } else {
                cands.iter().max_by_key(|c| fwd(c.0 .1)).map(|&(b, _)| vec![(b, 0)]).unwrap_or_default()
            };
            let best = match cands.iter().map(|c| c.1).max() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<(i32, i32)> = cands.iter().filter(|c| c.1 == best).map(|c| c.0).collect();
            let blk = tied[super::ai_rand_below(tied.len())];
            let n = ids.len();
            let pct = best / 10;
            let vote = if tied.len() > 1 { format!(", entropy vote among {} equal blocks", tied.len()) } else { String::new() };
            self.ai_note(|| format!("Gunline super volley: {n} gun(s) blind at block {blk:?} (belief {pct}%{vote})"));
            if self.do_blind_fire(p, &ids, blk).is_ok() {
                return true;
            }
        }
        false
    }
    /// Screen blocks: in each lane that holds our guns, the block one row in front of the
    /// battery's front row (team rows 3-4). With no guns on the field, the plain rows 3-4 line.
    fn gl_screen_blocks(&self) -> Vec<(i32, i32)> {
        let team = self.active;
        let lanes = (self.cols / self.bw).max(1);
        let nby = self.rows / self.bh;
        let mut out: Vec<(i32, i32)> = vec![];
        for l in 0..lanes {
            let front = self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && self.block_of(u.x, u.y).0 == l).map(|u| self.row_of(team, u.y)).max();
            if let Some(f) = front {
                let b = self.gl_block_row(team, (f + 1).clamp(3, 4));
                if (0..nby).contains(&b) {
                    out.push((l, b));
                }
            }
        }
        if out.is_empty() {
            for l in 0..lanes {
                for r in 3..=4 {
                    out.push((l, self.gl_block_row(team, r)));
                }
            }
        }
        out
    }

    /// Foot and horse hold the screen in front of the guns (`gl_screen_blocks`), least crowded
    /// screen block first. A unit already on the screen stays put; one off it walks toward the
    /// nearest screen block.
    fn gunline_hold_line(&mut self, p: &Params) -> bool {
        let team = self.active;
        let screen = self.gl_screen_blocks();
        let dist = |b: (i32, i32)| screen.iter().map(|s| (s.0 - b.0).abs().max((s.1 - b.1).abs())).min().unwrap_or(0);
        let mut order: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind != Kind::Artillery && u.attacks == 0 && u.traveled == 0 && self.travel_left(p, i) > 0 && !screen.contains(&self.block_of(u.x, u.y))
            })
            .collect();
        order.sort_by_key(|&i| -self.row_of(team, self.units[i].y)); // front-most first
        for i in order {
            let id = self.units[i].id;
            let here = self.block_of(self.units[i].x, self.units[i].y);
            let load = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|u| u.team == team && b.block_of(u.x, u.y) == blk).count();
            let dests = self.ai_dests(p, i);
            let line: Vec<((i32, i32), (i32, i32))> = dests.iter().filter(|d| screen.contains(&d.0)).map(|d| (d.0, d.2)).collect();
            let pos = if !line.is_empty() {
                let best = line.iter().map(|d| load(self, d.0)).min().unwrap();
                let tied: Vec<(i32, i32)> = line.iter().filter(|d| load(self, d.0) == best).map(|d| d.1).collect();
                tied[super::ai_rand_below(tied.len())]
            } else {
                // walk toward the screen: the reachable step that brings the unit closest to it
                let cur = dist(here);
                match dests.iter().filter(|d| dist(d.0) < cur).min_by_key(|d| dist(d.0)) {
                    Some(d) => d.2,
                    None => continue,
                }
            };
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }
        false
    }

    /// Lane-shift cooldown: once the battery has shifted, it may shift again on the same turn
    /// (so a group can move together) or two turns later, never on the turn between. Stops the
    /// lane-to-lane ping-pong. `gl[t].2` holds the turn of the last shift + 1 (0 = never).
    fn gl_may_shift(&self) -> bool {
        let last = self.gl[(self.active - 1) as usize].2;
        last == 0 || self.turn + 1 == last || self.turn >= last + 1
    }

    /// Spread phase: a gun in the most crowded lane side-steps toward the emptiest one until
    /// the lanes hold equal numbers (difference of at most 1).
    fn gunline_spread(&mut self, p: &Params) -> bool {
        let team = self.active;
        if !self.gl_may_shift() {
            return false;
        }
        let lanes = (self.cols / self.bw).max(1);
        let count = |b: &Self, l: i32| b.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && b.block_of(u.x, u.y).0 == l).count() as i32;
        let counts: Vec<i32> = (0..lanes).map(|l| count(self, l)).collect();
        let (hi, lo) = (*counts.iter().max().unwrap_or(&0), *counts.iter().min().unwrap_or(&0));
        if hi - lo < 2 {
            return false;
        }
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            let ub = self.ai_blk(i);
            if counts[ub.0 as usize] != hi {
                continue;
            }
            let id = u.id;
            // a neighbouring lane with fewer guns, same row
            let opts: Vec<(i32, (i32, i32))> = self.ai_dests(p, i).into_iter().filter(|d| d.0 .1 == ub.1 && (d.0 .0 - ub.0).abs() == 1 && counts[d.0 .0 as usize] < hi - 1 && !self.gl_lane_suspect_empty(d.0 .0)).map(|d| (counts[d.0 .0 as usize], d.2)).collect();
            let best = match opts.iter().map(|o| o.0).min() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<(i32, i32)> = opts.iter().filter(|o| o.0 == best).map(|o| o.1).collect();
            let pos = tied[super::ai_rand_below(tied.len())];
            self.ai_note(|| format!("Gunline gun #{id} shifts lane to even out the battery"));
            let ok = self.do_move(p, id, pos.0, pos.1).is_ok();
            if ok {
                self.gl[(team - 1) as usize].2 = self.turn + 1;
            }
            return ok;
        }
        false
    }
}
