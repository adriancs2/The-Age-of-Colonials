//! Style 3 "Gunline": batteries of 3 guns per lane, a steady line, then a voted advance.
//!
//! - Deployment: guns go 3 to a lane (one block each), the lanes and the primary row (1 = own
//!   edge, or 2) picked by hardware entropy. Team 2 (moving second) first keeps 2-4 guns back
//!   so the enemy's turn-1 strike cannot find them; they enter on its own first turn, into the
//!   lane holding the fewest guns. Foot and horse all deploy (horse first, it needs a column).
//! - Phase 1, bombardment (at least `BOMBARD_ROUNDS` rounds): each lane's guns fire one salvo a
//!   turn at the enemy's row 1 or row 2 in their lane. Entropy votes the pattern once per
//!   battle: 1) alternate rows every turn, 2) two turns on a row, then the other row. A lane
//!   with remembered enemy guns is shelled on their row instead. Foot and horse hold rows 3-4.
//!   Spotted enemies are answered by logic first: infantry one block from reaching us, cavalry
//!   two blocks, otherwise the densest block the guns can hit.
//! - Phase 2, advance: the guns even out over all lanes; entropy votes the advance once:
//!   1) fast (as far as each unit can go), 2) slow (one row a turn, as a line). Every action is
//!   then an entropy vote among the plans possible at that moment:
//!   plan 1 volley at the nearest block holding enemies;
//!   plan 2 baseline bombardment (row 1 or 2 voted, then each turn persist or change voted,
//!          at most 2 turns on one row; lanes with remembered enemy guns shell their row);
//!   plans 3-5 move + coordinated volley at block X / Y / Z (the densest visible blocks).
//!   Units left over advance.
use super::super::*;

/// Phase-1 salvo rounds before the advance.
const BOMBARD_ROUNDS: u32 = 4;
/// Turn by which phase 2 starts even if the guns could not fire 4 rounds.
const PHASE2_LATEST: u32 = 7;

impl Battle {
    /// Block-row index of `team`'s row `r` (row 1 = that team's own edge).
    fn gl_block_row(&self, team: u8, r: i32) -> i32 {
        if team == 1 { r - 1 } else { self.rows / self.bh - r }
    }

    fn gl_block_squares(&self, blk: (i32, i32)) -> Vec<(i32, i32)> {
        (blk.1 * self.bh..(blk.1 + 1) * self.bh).flat_map(|y| (blk.0 * self.bw..(blk.0 + 1) * self.bw).map(move |x| (x, y))).collect()
    }

    fn gl_lanes(&self) -> i32 {
        (self.cols / self.bw).max(1)
    }

    fn gl_guns_in_lane(&self, team: u8, l: i32) -> usize {
        self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && self.block_of(u.x, u.y).0 == l).count()
    }

    /// Gunline deployment: 3 guns per lane (see the module notes). Returns a log summary.
    pub(crate) fn gunline_place(&mut self, p: &Params, team: u8) -> String {
        let t = (team - 1) as usize;
        let lanes = self.gl_lanes();
        let guns: Vec<u32> = self.reserve.iter().filter(|u| u.team == team && u.kind == Kind::Artillery).map(|u| u.id).collect();
        let held = if team == 2 && guns.len() > 1 { (2 + super::ai_rand_below(3)).min(guns.len() - 1) } else { 0 };
        let mut to_place: Vec<u32> = guns[held.min(guns.len())..].to_vec();
        self.gl[t] = GlState::default();
        // lane order by entropy (a shuffle); each lane takes one block of 3 guns
        let mut order: Vec<i32> = (0..lanes).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, super::ai_rand_below(i + 1));
        }
        let prim = 1 + super::ai_rand_below(2) as i32;
        let mut used = vec![];
        for &l in &order {
            if to_place.is_empty() {
                break;
            }
            for r in [prim, 3 - prim] {
                let sq = self.gl_block_squares((l, self.gl_block_row(team, r)));
                let mut placed = 0;
                let mut left = vec![];
                for id in to_place.drain(..).collect::<Vec<_>>() {
                    if placed < 3 && self.place_first(p, id, &sq) {
                        placed += 1;
                    } else {
                        left.push(id);
                    }
                }
                to_place = left;
                if placed > 0 {
                    used.push(l);
                    break; // this lane has its battery; next lane
                }
            }
        }
        // foot and horse: every one deploys, horse first, on random free squares of rows 1-2
        let mut rest: Vec<u32> = self.reserve.iter().filter(|u| u.team == team && u.kind != Kind::Artillery).map(|u| u.id).collect();
        for i in (1..rest.len()).rev() {
            rest.swap(i, super::ai_rand_below(i + 1));
        }
        let is_horse = |b: &Self, id: u32| b.reserve.iter().any(|u| u.id == id && u.kind == Kind::Cavalry);
        let (mut horse, foot): (Vec<u32>, Vec<u32>) = rest.into_iter().partition(|&id| is_horse(self, id));
        horse.extend(foot);
        let mut squares: Vec<(i32, i32)> = self.row_squares(team, 1).into_iter().chain(self.row_squares(team, 2)).collect();
        for id in horse {
            for i in (1..squares.len()).rev() {
                squares.swap(i, super::ai_rand_below(i + 1));
            }
            self.place_first(p, id, &squares);
        }
        format!("Gunline: 3 guns per lane in lanes {used:?}, primary row {prim}, {held} gun(s) held back")
    }

    /// Gunline reinforcement: a reserve gun enters at once, in the lane holding the fewest guns
    /// (row voted). Foot/horse: the default policy.
    pub(crate) fn gunline_reinforce_one(&mut self, p: &Params, team: u8) -> Option<bool> {
        let gun = self.reserve.iter().find(|u| u.team == team && u.kind == Kind::Artillery).map(|u| u.id)?;
        let slots = self.deploy_slots(p, gun);
        if slots.is_empty() {
            return Some(false);
        }
        let lanes: Vec<i32> = (0..self.gl_lanes()).filter(|&l| slots.iter().any(|q| self.block_of(q.0, q.1).0 == l)).collect();
        let fewest = lanes.iter().map(|&l| self.gl_guns_in_lane(team, l)).min().unwrap_or(0);
        let tied: Vec<i32> = lanes.into_iter().filter(|&l| self.gl_guns_in_lane(team, l) == fewest).collect();
        let lane = tied[super::ai_rand_below(tied.len())];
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
        let t = (self.active - 1) as usize;
        if !self.gl[t].phase2 && (self.gl[t].rounds >= BOMBARD_ROUNDS || self.turn > PHASE2_LATEST) {
            self.gl[t].phase2 = true;
            let n = self.gl[t].rounds;
            self.ai_note(|| format!("Gunline: {n} bombardment round(s) done, phase 2: guns spread, troops advance"));
        }
        if !self.gl[t].phase2 {
            return self.gunline_gun_fire(p) || self.swarm_volley(p) || self.gunline_hold_line(p) || self.gunline_salvo(p);
        }
        if self.gl[t].advance == 0 {
            let a = 1 + super::ai_rand_below(2) as u8;
            self.gl[t].advance = a;
            let what = if a == 1 { "1) fast advance" } else { "2) slow steady advance, one row a turn" };
            self.ai_note(|| format!("Gunline: entropy votes {what}"));
        }
        self.gunline_spread(p) || self.gunline_plan_vote(p) || self.gunline_advance(p)
    }

    /// Guns of the active team in lane `l` that can still fire this turn.
    fn gl_ready_in(&self, p: &Params, l: i32) -> Vec<usize> {
        let team = self.active;
        (0..self.units.len()).filter(|&i| self.units[i].team == team && self.units[i].kind == Kind::Artillery && self.ai_blk(i).0 == l && self.can_attack(p, i)).collect()
    }

    /// Remembered enemy guns in lane `l` (fired from the fog, not gone silent): their block row.
    fn gl_gun_row(&self, l: i32) -> Option<i32> {
        let team = self.active;
        if self.lane_silent(team, l) {
            return None;
        }
        self.mem[(team - 1) as usize].suspected(l, self.turn).map(|(_, row)| row)
    }

    /// Fire the guns in `ready` at block row `by` of lane `l`, or at the farthest block in range
    /// short of it: blind fire into the fog, a volley when enemies stand there.
    fn gl_fire_lane(&mut self, p: &Params, ready: &[usize], l: i32, by: i32, why: &str) -> bool {
        let team = self.active;
        let ids: Vec<u32> = ready.iter().map(|&i| self.units[i].id).collect();
        let step = if team == 1 { -1 } else { 1 };
        let own_edge = self.gl_block_row(team, 1);
        let mut row = by;
        while row != own_edge {
            let in_range = ids.iter().all(|&id| {
                let u = &self.units[self.idx(id).unwrap()];
                let (lo, hi) = Self::range(p, u);
                let d = (self.block_of(u.x, u.y).1 - row).abs();
                d >= lo && d <= hi
            });
            if in_range {
                let n = ids.len();
                self.ai_note(|| format!("Gunline: {n} gun(s) salvo at block ({l},{row}) ({why})"));
                return self.do_blind_fire(p, &ids, (l, row)).is_ok();
            }
            row += step;
        }
        false
    }

    /// Phase 1: each lane's guns fire at the enemy's row 1 or 2 by the voted pattern; lanes with
    /// remembered enemy guns shell their row. One bombardment round counted per turn.
    fn gunline_salvo(&mut self, p: &Params) -> bool {
        let team = self.active;
        let foe = 3 - team;
        let t = (team - 1) as usize;
        let lanes = self.gl_lanes();
        if !(0..lanes).any(|l| !self.gl_ready_in(p, l).is_empty()) {
            return false;
        }
        if self.gl[t].row_turn != self.turn {
            let turn = self.turn;
            let s = &mut self.gl[t];
            let note = if s.pattern == 0 {
                s.pattern = 1 + super::ai_rand_below(2) as u8;
                s.row = 1 + super::ai_rand_below(2) as u8;
                let what = if s.pattern == 1 { "1) alternate row 1 / row 2 every turn" } else { "2) two turns on a row, then the other" };
                Some(format!("Gunline: entropy votes bombardment pattern {what}, starting on row {}", s.row))
            } else {
                // alternate: switch every turn; pairs: switch after every second round
                if s.pattern == 1 || s.rounds % 2 == 0 {
                    s.row = 3 - s.row;
                }
                None
            };
            s.row_turn = turn;
            s.rounds += 1;
            if let Some(n) = note {
                self.ai_note(|| n);
            }
        }
        let row = self.gl[t].row as i32;
        for l in 0..lanes {
            let ready = self.gl_ready_in(p, l);
            if ready.is_empty() {
                continue;
            }
            let (by, why) = match self.gl_gun_row(l) {
                Some(gr) => (gr, "remembered enemy guns".to_string()),
                None => (self.gl_block_row(foe, row), format!("bombardment, enemy row {row}")),
            };
            if self.gl_fire_lane(p, &ready, l, by, &why) {
                return true;
            }
        }
        false
    }

    /// Spotted enemies (phase 1): each lane's guns volley the block picked by logic:
    /// 1) infantry one block from reaching us, 2) cavalry two blocks from reaching us (first),
    /// 3) no immediate threat: the densest enemy block they can hit.
    fn gunline_gun_fire(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool == 0 {
            return false;
        }
        let own: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team == team).map(|u| self.block_of(u.x, u.y)).collect();
        let reach = |b: (i32, i32)| own.iter().map(|o| (o.0 - b.0).abs().max((o.1 - b.1).abs())).min().unwrap_or(99);
        for l in 0..self.gl_lanes() {
            let ready = self.gl_ready_in(p, l);
            let mut blocks = self.gl_hittable(p, &ready);
            if blocks.is_empty() {
                continue;
            }
            let has = |b: &Self, blk: (i32, i32), k: Kind| b.units.iter().any(|v| v.team != team && v.kind == k && b.block_of(v.x, v.y) == blk);
            let men = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|v| v.team != team && b.block_of(v.x, v.y) == blk).count() as i32;
            let key = |b: &Self, blk: (i32, i32)| -> (u8, i32, i32) {
                let d = reach(blk);
                if has(b, blk, Kind::Cavalry) && d <= 3 {
                    (0, d, -men(b, blk))
                } else if has(b, blk, Kind::Infantry) && d <= 2 {
                    (1, d, -men(b, blk))
                } else {
                    (2, 0, -men(b, blk))
                }
            };
            let best = blocks.iter().map(|e| key(self, e.0)).min().unwrap();
            let tied: Vec<usize> = (0..blocks.len()).filter(|&k| key(self, blocks[k].0) == best).collect();
            let (blk, mut ids, tid) = blocks.swap_remove(tied[super::ai_rand_below(tied.len())]);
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

    /// Visible enemy blocks the units `who` can hit now: (block, shooter ids, a target id).
    fn gl_hittable(&self, p: &Params, who: &[usize]) -> Vec<((i32, i32), Vec<u32>, u32)> {
        let mut blocks: Vec<((i32, i32), Vec<u32>, u32)> = vec![];
        for &i in who {
            let sid = self.units[i].id;
            for j in self.targets(p, i) {
                let b = self.block_of(self.units[j].x, self.units[j].y);
                let tid = self.units[j].id;
                match blocks.iter_mut().find(|e| e.0 == b) {
                    Some(e) => {
                        if !e.1.contains(&sid) {
                            e.1.push(sid);
                        }
                    }
                    None => blocks.push((b, vec![sid], tid)),
                }
            }
        }
        blocks
    }

    /// Phase 2: build the plans possible right now and let entropy pick one.
    fn gunline_plan_vote(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool == 0 {
            return false;
        }
        let able: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team && self.can_attack(p, i)).collect();
        // plan 1: volley at the nearest enemy block (every unit that can hit it now)
        let own: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team == team).map(|u| self.block_of(u.x, u.y)).collect();
        let near = |b: (i32, i32)| own.iter().map(|o| (o.0 - b.0).abs() + (o.1 - b.1).abs()).min().unwrap_or(99);
        let hit = self.gl_hittable(p, &able);
        let plan1 = hit.iter().min_by_key(|e| (near(e.0), -(e.1.len() as i32))).cloned();
        // plan 2: baseline bombardment by guns that are ready
        let plan2 = (0..self.gl_lanes()).any(|l| !self.gl_ready_in(p, l).is_empty());
        // plans 3-5: move + coordinated volley at the densest visible blocks
        let coord = self.gl_coordinated(p);
        let mut plans: Vec<(u8, String)> = vec![];
        if let Some(e) = &plan1 {
            plans.push((1, format!("plan 1: volley nearest block {:?} ({} shooters)", e.0, e.1.len())));
        }
        if plan2 {
            plans.push((2, "plan 2: baseline bombardment".into()));
        }
        for (k, c) in coord.iter().enumerate() {
            let tag = ["X", "Y", "Z"][k];
            plans.push((3 + k as u8, format!("plan {}: move {} + coordinated volley at block {tag} {:?}", 3 + k, c.1.len(), c.0)));
        }
        if plans.is_empty() {
            return false;
        }
        let (which, label) = plans[super::ai_rand_below(plans.len())].clone();
        if plans.len() > 1 {
            let all: Vec<&str> = plans.iter().map(|x| x.1.as_str()).collect();
            self.ai_note(|| format!("Gunline entropy vote [{}] -> {label}", all.join(" | ")));
        }
        match which {
            1 => {
                let (_, mut ids, tid) = plan1.unwrap();
                ids.truncate(pool);
                self.do_volley(p, &ids, tid).is_ok()
            }
            2 => self.gunline_baseline(p),
            k => {
                let (blk, movers, shooters) = coord[(k - 3) as usize].clone();
                self.gl_run_coordinated(p, blk, movers, shooters)
            }
        }
    }

    /// Up to three coordinated attacks: (target block, movers with their squares, shooters
    /// already in range), for the visible enemy blocks holding the most men where at least one
    /// foot/horse unit can move in and two or more shooters take part.
    fn gl_coordinated(&self, p: &Params) -> Vec<((i32, i32), Vec<(u32, (i32, i32))>, Vec<u32>)> {
        let team = self.active;
        let mut blocks: Vec<((i32, i32), i32)> = vec![];
        for v in self.units.iter().filter(|v| v.team != team) {
            let b = self.block_of(v.x, v.y);
            match blocks.iter_mut().find(|e| e.0 == b) {
                Some(e) => e.1 += 1,
                None => blocks.push((b, 1)),
            }
        }
        blocks.sort_by_key(|e| -e.1);
        let mut out = vec![];
        for (blk, _) in blocks {
            let in_blk = |b: &Self, j: usize| b.block_of(b.units[j].x, b.units[j].y) == blk;
            let shooters: Vec<u32> = (0..self.units.len())
                .filter(|&i| self.units[i].team == team && self.can_attack(p, i) && self.targets(p, i).iter().any(|&j| in_blk(self, j)))
                .map(|i| self.units[i].id)
                .collect();
            let mut taken: Vec<(i32, i32)> = vec![];
            let mut movers = vec![];
            for i in 0..self.units.len() {
                let u = &self.units[i];
                if u.team != team || u.kind == Kind::Artillery || u.traveled > 0 || u.attacks > 0 || shooters.contains(&u.id) || !self.can_attack(p, i) {
                    continue;
                }
                let mut opts: Vec<((i32, i32), i32)> = self
                    .reachable(p, i)
                    .into_iter()
                    .filter(|(q, _)| !taken.contains(q) && self.targets_from(p, team, u.kind, q.0, q.1).iter().any(|&j| in_blk(self, j)))
                    .collect();
                opts.sort_by_key(|o| (o.1, o.0));
                if let Some(&(q, _)) = opts.first() {
                    taken.push(q);
                    movers.push((u.id, q));
                }
            }
            if !movers.is_empty() && movers.len() + shooters.len() >= 2 {
                out.push((blk, movers, shooters));
                if out.len() == 3 {
                    break;
                }
            }
        }
        out
    }

    /// Move the movers in, then every unit that now reaches the block fires as one volley.
    fn gl_run_coordinated(&mut self, p: &Params, blk: (i32, i32), movers: Vec<(u32, (i32, i32))>, shooters: Vec<u32>) -> bool {
        let team = self.active;
        let mut ids = shooters;
        let mut moved = false;
        for (id, q) in movers {
            if self.do_move(p, id, q.0, q.1).is_ok() {
                ids.push(id);
                moved = true;
            }
        }
        let tid = match self.units.iter().find(|v| v.team != team && self.block_of(v.x, v.y) == blk) {
            Some(v) => v.id,
            None => return moved,
        };
        ids.retain(|&id| self.idx(id).map(|i| self.can_attack(p, i) && self.targets(p, i).iter().any(|&j| self.block_of(self.units[j].x, self.units[j].y) == blk)).unwrap_or(false));
        ids.truncate(self.pool().max(0) as usize);
        if ids.is_empty() {
            return moved;
        }
        self.do_volley(p, &ids, tid).is_ok() || moved
    }

    /// Plan 2: baseline bombardment. The enemy row (1 or 2) is voted once; every later turn a
    /// vote picks persist or change, and after 2 turns on one row it changes regardless. Lanes
    /// with remembered enemy guns shell their row instead.
    fn gunline_baseline(&mut self, p: &Params) -> bool {
        let team = self.active;
        let foe = 3 - team;
        let t = (team - 1) as usize;
        if self.gl[t].base_turn != self.turn {
            let turn = self.turn;
            let s = &mut self.gl[t];
            let note = if s.base_row == 0 {
                s.base_row = 1 + super::ai_rand_below(2) as u8;
                s.base_turns = 0;
                format!("baseline row vote -> row {}", s.base_row)
            } else if s.base_turns >= 2 {
                s.base_row = 3 - s.base_row;
                s.base_turns = 0;
                format!("2 turns on one row: forced shift to row {}", s.base_row)
            } else if super::ai_rand_below(2) == 0 {
                s.base_row = 3 - s.base_row;
                s.base_turns = 0;
                format!("persist/change vote -> change to row {}", s.base_row)
            } else {
                format!("persist/change vote -> persist on row {}", s.base_row)
            };
            s.base_turns += 1;
            s.base_turn = turn;
            self.ai_note(|| format!("Gunline: {note}"));
        }
        let row = self.gl[t].base_row as i32;
        for l in 0..self.gl_lanes() {
            let ready = self.gl_ready_in(p, l);
            if ready.is_empty() {
                continue;
            }
            let (by, why) = match self.gl_gun_row(l) {
                Some(gr) => (gr, "remembered enemy guns".to_string()),
                None => (self.gl_block_row(foe, row), format!("baseline, enemy row {row}")),
            };
            if self.gl_fire_lane(p, &ready, l, by, &why) {
                return true;
            }
        }
        false
    }

    /// Phase 2 advance by foot and horse that have not acted: fast = the farthest forward square
    /// it can reach, slow = exactly one block row forward. Units already in reach hold.
    fn gunline_advance(&mut self, p: &Params) -> bool {
        let team = self.active;
        let t = (team - 1) as usize;
        let fwd = |y: i32| if team == 1 { y } else { -y };
        let fast = self.gl[t].advance == 1;
        let mut order: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind != Kind::Artillery && u.traveled == 0 && u.attacks == 0 && self.travel_left(p, i) > 0 && self.targets_from(p, team, u.kind, u.x, u.y).is_empty()
            })
            .collect();
        order.sort_by_key(|&i| -fwd(self.units[i].y)); // front-most first
        for i in order {
            let ub = self.ai_blk(i);
            let id = self.units[i].id;
            let dests = self.ai_dests(p, i);
            let ahead: Vec<((i32, i32), (i32, i32))> = dests.iter().filter(|d| fwd(d.0 .1) > fwd(ub.1)).map(|d| (d.0, d.2)).collect();
            let pick: Vec<(i32, i32)> = if fast {
                let far = match ahead.iter().map(|d| fwd(d.0 .1)).max() {
                    Some(f) => f,
                    None => continue,
                };
                ahead.iter().filter(|d| fwd(d.0 .1) == far).map(|d| d.1).collect()
            } else {
                ahead.iter().filter(|d| fwd(d.0 .1) - fwd(ub.1) == 1).map(|d| d.1).collect()
            };
            if pick.is_empty() {
                continue;
            }
            let pos = pick[super::ai_rand_below(pick.len())];
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }
        false
    }

    /// Phase 1: foot and horse take post in own rows 3-4 (least crowded block first) and hold.
    fn gunline_hold_line(&mut self, p: &Params) -> bool {
        let team = self.active;
        let mut order: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind != Kind::Artillery && u.attacks == 0 && u.traveled == 0 && self.travel_left(p, i) > 0 && !(3..=4).contains(&self.row_of(team, u.y))
            })
            .collect();
        order.sort_by_key(|&i| -self.row_of(team, self.units[i].y)); // front-most first
        for i in order {
            let id = self.units[i].id;
            let cur = self.row_of(team, self.units[i].y);
            let load = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|u| u.team == team && b.block_of(u.x, u.y) == blk).count();
            let dests = self.ai_dests(p, i);
            let line: Vec<((i32, i32), (i32, i32))> = dests.iter().filter(|d| (3..=4).contains(&self.row_of(team, d.2 .1))).map(|d| (d.0, d.2)).collect();
            let pos = if !line.is_empty() {
                let best = line.iter().map(|d| load(self, d.0)).min().unwrap();
                let tied: Vec<(i32, i32)> = line.iter().filter(|d| load(self, d.0) == best).map(|d| d.1).collect();
                tied[super::ai_rand_below(tied.len())]
            } else if cur < 3 {
                match dests.iter().filter(|d| { let r = self.row_of(team, d.2 .1); r > cur && r < 3 }).max_by_key(|d| self.row_of(team, d.2 .1)) {
                    Some(d) => d.2,
                    None => continue,
                }
            } else {
                match dests.iter().filter(|d| self.row_of(team, d.2 .1) < cur).min_by_key(|d| (self.row_of(team, d.2 .1) - 4).abs()) {
                    Some(d) => d.2,
                    None => continue,
                }
            };
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }
        false
    }

    /// Phase 2: a gun in the most crowded lane side-steps toward an emptier one until the lanes
    /// hold equal numbers (difference of at most 1).
    fn gunline_spread(&mut self, p: &Params) -> bool {
        let team = self.active;
        let lanes = self.gl_lanes();
        let counts: Vec<i32> = (0..lanes).map(|l| self.gl_guns_in_lane(team, l) as i32).collect();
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
            let opts: Vec<(i32, (i32, i32))> = self.ai_dests(p, i).into_iter().filter(|d| d.0 .1 == ub.1 && (d.0 .0 - ub.0).abs() == 1 && counts[d.0 .0 as usize] < hi - 1).map(|d| (counts[d.0 .0 as usize], d.2)).collect();
            let best = match opts.iter().map(|o| o.0).min() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<(i32, i32)> = opts.iter().filter(|o| o.0 == best).map(|o| o.1).collect();
            let pos = tied[super::ai_rand_below(tied.len())];
            self.ai_note(|| format!("Gunline gun #{id} shifts lane to even out the guns"));
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }
        false
    }
}
