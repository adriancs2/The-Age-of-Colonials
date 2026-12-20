//! Style 13 "Swarm": a mindless human wave. No thinking moves, only a drill:
//! - volley: every unit that can reach an enemy block fires at it together, picking the block
//!   the most shooters can hit (the biggest volley bonus);
//! - phase 1, advance: every foot and horse unit marches exactly one block forward each turn
//!   (horse keeps the infantry's pace so the line arrives as one wave), spreading into the lane
//!   with the fewest of its own men, so the gaps left by the dead are filled from behind;
//! - phase 2, rush: once a block of the wave reaches firing position (next to an enemy block),
//!   horse behind it rides at full speed into that block to join the volley, but only while the
//!   block holds 3 men or fewer and leadership is left to fire this turn (the infantry there
//!   shuffle to open a column, see `realign_moves`); otherwise up to the block behind, on standby;
//! - guns never advance: they fire at what the wave spots, blind at the enemy's back rows when
//!   nothing is in sight (until powder drops under 30% of the start: then sighted targets
//!   only), and only side-step into another lane when their own lane is empty.
//! No retreat, no morale, no reserves. Logic decides everything; a hardware-entropy vote is
//! used only to break a true tie (equal volley size, equally empty lanes).
use super::super::*;
use super::BlindFire;

impl Battle {
    pub(crate) fn ai_step_swarm(&mut self, p: &Params) -> bool {
        self.swarm_rush(p) || self.swarm_volley(p) || self.swarm_advance(p) || self.swarm_guns(p)
    }

    /// Own blocks holding foot or horse with a visible enemy block in musket reach (the
    /// next block or the same one): the wave's firing positions.
    fn swarm_positions(&self) -> Vec<(i32, i32)> {
        let team = self.active;
        let foe_blocks: Vec<(i32, i32)> = self.units.iter().filter(|v| v.team != team).map(|v| self.block_of(v.x, v.y)).collect();
        let mut out: Vec<(i32, i32)> = vec![];
        for u in self.units.iter().filter(|u| u.team == team && u.kind != Kind::Artillery) {
            let b = self.block_of(u.x, u.y);
            if !out.contains(&b) && foe_blocks.iter().any(|f| (f.0 - b.0).abs() + (f.1 - b.1).abs() <= 1) {
                out.push(b);
            }
        }
        out
    }

    /// Phase 2: once a block of the wave is in firing position, horse behind it rides at
    /// full speed: into the firing block if it can reach it (to join the volley), otherwise
    /// up to the block right behind it, on standby.
    fn swarm_rush(&mut self, p: &Params) -> bool {
        let team = self.active;
        let fwd = |y: i32| if team == 1 { y } else { -y };
        if std::env::var("MX_SWARM_NORUSH").is_ok() {
            return false; // A/B switch: the earlier one-phase Swarm
        }
        let firing = self.swarm_positions();
        // rush only on a turn the volley can still fire (leadership left for the horse too),
        // so a packed block stands exposed for at most one enemy turn
        if firing.is_empty() || self.pool() < 2 {
            return false;
        }
        // own men per firing block: a block already holding 4+ is crowded enough
        let men_in = |b: &Self, blk: (i32, i32)| b.units.iter().filter(|u| u.team == team && b.block_of(u.x, u.y) == blk).count();
        let open: Vec<(i32, i32)> = firing.iter().copied().filter(|&f| men_in(self, f) <= 3).collect();
        let horse: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind == Kind::Cavalry && u.traveled == 0 && u.attacks == 0 && !firing.contains(&self.ai_blk(i)) && self.travel_left(p, i) > 0
            })
            .collect();
        // 1) join the volley: a firing block within reach
        for &i in &horse {
            let id = self.units[i].id;
            let reach: Vec<(i32, i32)> = self.reachable(p, i).into_keys().filter(|q| open.contains(&self.block_of(q.0, q.1))).collect();
            if let Some(pos) = Self::swarm_pick(&reach) {
                let fb = self.block_of(pos.0, pos.1);
                self.ai_note(|| format!("swarm horse #{id} rushes into firing block {fb:?} to join the volley"));
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        // 2) standby: close up behind the nearest firing block, never riding backwards
        for &i in &horse {
            let ub = self.ai_blk(i);
            let id = self.units[i].id;
            let standby: Vec<(i32, i32)> = firing.iter().map(|f| (f.0, f.1 - if team == 1 { 1 } else { -1 })).collect();
            if standby.contains(&ub) {
                continue;
            }
            let dist = |b: (i32, i32)| standby.iter().map(|s| (s.0 - b.0).abs() + (s.1 - b.1).abs()).min().unwrap_or(i32::MAX);
            let cur = dist(ub);
            if cur == i32::MAX {
                continue;
            }
            let opts: Vec<((i32, i32), (i32, i32))> = self
                .reachable(p, i)
                .into_keys()
                .map(|q| (self.block_of(q.0, q.1), q))
                .filter(|(b, _)| fwd(b.1) >= fwd(ub.1) && dist(*b) < cur && !firing.contains(b))
                .collect();
            let best = match opts.iter().map(|o| dist(o.0)).min() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<(i32, i32)> = opts.iter().filter(|o| dist(o.0) == best).map(|o| o.1).collect();
            if let Some(pos) = Self::swarm_pick(&tied) {
                let sb = self.block_of(pos.0, pos.1);
                self.ai_note(|| format!("swarm horse #{id} rides up to standby at {sb:?}"));
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        false
    }

    /// Pick uniformly among the tied best (hardware entropy only when there is a tie).
    fn swarm_pick<T: Copy>(best: &[T]) -> Option<T> {
        match best.len() {
            0 => None,
            1 => Some(best[0]),
            n => Some(best[super::ai_rand_below(n)]),
        }
    }

    /// Fire the largest volley available right now at one enemy block.
    pub(super) fn swarm_volley(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool == 0 {
            return false;
        }
        // enemy block -> (shooter ids, a target id in it)
        let mut by_block: Vec<((i32, i32), Vec<u32>, u32)> = vec![];
        for i in 0..self.units.len() {
            if self.units[i].team != team || !self.can_attack(p, i) {
                continue;
            }
            let sid = self.units[i].id;
            let mut seen: Vec<(i32, i32)> = vec![];
            for j in self.targets(p, i) {
                let tb = self.block_of(self.units[j].x, self.units[j].y);
                if seen.contains(&tb) {
                    continue;
                }
                seen.push(tb);
                let tid = self.units[j].id;
                match by_block.iter_mut().find(|e| e.0 == tb) {
                    Some(e) => e.1.push(sid),
                    None => by_block.push((tb, vec![sid], tid)),
                }
            }
        }
        let most = match by_block.iter().map(|e| e.1.len()).max() {
            Some(m) => m,
            None => return false,
        };
        let tied: Vec<usize> = (0..by_block.len()).filter(|&k| by_block[k].1.len() == most).collect();
        let k = match Self::swarm_pick(&tied) {
            Some(k) => k,
            None => return false,
        };
        let (tb, mut ids, tid) = by_block.swap_remove(k);
        ids.truncate(pool);
        if tied.len() > 1 {
            self.ai_note(|| format!("swarm: {} blocks tie at {most} shooters, entropy picks {tb:?}", tied.len()));
        }
        if p.i("block_attack") != 0 && ids.len() > 1 && self.do_volley(p, &ids, tid).is_ok() {
            return true;
        }
        self.do_attack(p, ids[0], tid).is_ok()
    }

    /// One foot or horse unit marches one block forward (front-most first, so the rear
    /// steps into the room the front leaves).
    fn swarm_advance(&mut self, p: &Params) -> bool {
        let team = self.active;
        let fwd = |y: i32| if team == 1 { y } else { -y };
        let lanes = (self.cols / self.bw).max(1);
        let mut order: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind != Kind::Artillery && u.traveled == 0 && u.attacks == 0 && self.travel_left(p, i) > 0
            })
            // a unit already in reach of the enemy holds its place to fire
            .filter(|&i| {
                let u = &self.units[i];
                self.targets_from(p, team, u.kind, u.x, u.y).is_empty()
            })
            .collect();
        order.sort_by_key(|&i| -fwd(self.units[i].y));
        // own men per lane (to spread the wave and fill gaps)
        let per_lane: Vec<i32> = (0..lanes).map(|c| self.units.iter().filter(|u| u.team == team && u.kind != Kind::Artillery && self.block_of(u.x, u.y).0 == c).count() as i32).collect();
        for i in order {
            let ub = self.ai_blk(i);
            let id = self.units[i].id;
            // exactly one block row forward, own lane or a neighbouring one
            let opts: Vec<((i32, i32), (i32, i32))> = self
                .ai_dests(p, i)
                .into_iter()
                .filter(|d| fwd(d.0 .1) - fwd(ub.1) == 1 && (d.0 .0 - ub.0).abs() <= 1)
                .map(|d| (d.0, d.2))
                .collect();
            if opts.is_empty() {
                continue; // blocked (enemy ahead or no room): hold and fire when able
            }
            // emptiest lane first; staying in lane breaks that before entropy does
            let key = |b: (i32, i32)| (per_lane[b.0 as usize] - if b.0 == ub.0 { 1 } else { 0 }, (b.0 - ub.0).abs());
            let best = opts.iter().map(|o| key(o.0)).min().unwrap();
            let tied: Vec<(i32, i32)> = opts.iter().filter(|o| key(o.0) == best).map(|o| o.1).collect();
            let pos = Self::swarm_pick(&tied).unwrap();
            if tied.len() > 1 {
                self.ai_note(|| format!("swarm #{id}: {} equal squares ahead, entropy picks {pos:?}", tied.len()));
            }
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }
        false
    }

    /// Guns: blind fire at the enemy's back rows when nothing is in sight (aimed fire is part
    /// of the volley step); side-step only when their own lane offers nothing at all.
    fn swarm_guns(&mut self, p: &Params) -> bool {
        let team = self.active;
        let t = (team - 1) as usize;
        // powder running low (under 30% of the start): no more blind rounds, guns keep what
        // is left for targets the wave has actually sighted
        let low_powder = self.powder[t] >= 0 && self.powder_start[t] > 0 && self.powder[t] * 10 < self.powder_start[t] * 3;
        for i in 0..self.units.len() {
            if low_powder {
                break;
            }
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery {
                continue;
            }
            let id = u.id;
            if self.fogged && self.can_attack(p, i) {
                if let Some(blk) = self.ai_blind_target(p, i, BlindFire::BackRow) {
                    self.ai_note(|| format!("swarm gun #{id} bombards block {blk:?}"));
                    if self.do_blind_fire(p, &[id], blk).is_ok() {
                        return true;
                    }
                }
            }
        }
        // a gun with nothing to shoot in its lane shifts sideways toward the enemy-held lanes
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            if !self.targets(p, i).is_empty() || (self.fogged && self.ai_blind_target(p, i, BlindFire::BackRow).is_some()) {
                continue;
            }
            let ub = self.ai_blk(i);
            let id = u.id;
            let foes_in = |b: &Self, c: i32| b.units.iter().filter(|v| v.team != team && b.block_of(v.x, v.y).0 == c).count();
            let opts: Vec<((i32, i32), (i32, i32))> = self.ai_dests(p, i).into_iter().filter(|d| d.0 .1 == ub.1 && d.0 .0 != ub.0).map(|d| (d.0, d.2)).collect();
            let best = match opts.iter().map(|o| foes_in(self, o.0 .0)).max() {
                Some(b) => b,
                None => continue,
            };
            let tied: Vec<(i32, i32)> = opts.iter().filter(|o| foes_in(self, o.0 .0) == best).map(|o| o.1).collect();
            if let Some(pos) = Self::swarm_pick(&tied) {
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        false
    }
}
