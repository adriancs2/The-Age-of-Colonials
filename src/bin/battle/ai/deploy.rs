//! AI placement: auto placement in the deployment phase and auto reinforce from the reserve.
use super::super::*;

impl Battle {
    /// Squares of `team`'s deployment `row`, front-most first.
    pub(crate) fn row_squares(&self, team: u8, row: i32) -> Vec<(i32, i32)> {
        let mut ys: Vec<i32> = (0..self.rows).filter(|&y| self.row_of(team, y) == row).collect();
        if team == 1 {
            ys.reverse(); // team 1 faces +y
        }
        ys.iter().flat_map(|&y| (0..self.cols).map(move |x| (x, y))).collect()
    }
    /// First valid head square for `id` among `cands`, sorted by `key`.
    pub(crate) fn place_best<K: Ord>(&mut self, p: &Params, id: u32, cands: &[(i32, i32)], key: impl Fn(&Self, (i32, i32)) -> K) -> bool {
        let mut c: Vec<(i32, i32)> = cands.to_vec();
        c.sort_by_key(|&q| key(self, q));
        for (x, y) in c {
            if self.deploy_check(p, id, x, y).is_ok() {
                self.deploy(p, id, x, y).ok();
                self.log.pop();
                return true;
            }
        }
        false
    }

    /// Auto placement (deployment phase) for `team`: weakest `reserve_frac` of inf+cav stay
    /// in reserve; guns default to row 1, one per lane (lanes with most enemies in line first,
    /// centre if none), spilling extra guns beyond one-per-lane into row 2; infantry screens
    /// row 2 in front of the guns; cavalry on the wings of row 1.
    pub fn auto_place(&mut self, p: &Params, team: u8) -> Result<String, String> {
        if !self.deploying {
            return Err("auto placement is for the deployment phase".into());
        }
        let ids: Vec<u32> = self.units.iter().filter(|u| u.team == team).map(|u| u.id).collect();
        for id in ids {
            self.undeploy(id).ok();
            self.log.pop();
        }
        let mut pool: Vec<Unit> = self.reserve.iter().filter(|u| u.team == team).cloned().collect();
        let total = pool.len();
        let mut ic: Vec<&Unit> = pool.iter().filter(|u| u.kind != Kind::Artillery).collect();
        ic.sort_by_key(|u| (u.hp, u.id));
        let n_res = ((p.get("reserve_frac").clamp(0.0, 1.0) * ic.len() as f32).round() as usize).min(Self::reserve_cap(p, total));
        let keep: Vec<u32> = ic.iter().take(n_res).map(|u| u.id).collect();
        pool.retain(|u| !keep.contains(&u.id));
        let mid = (self.cols - 1) as f32 / 2.0;
        let centre = move |x: i32| ((x as f32 - mid).abs() * 10.0) as i32;
        // guns: lanes with the most enemies in range, then centre
        let row1 = self.row_squares(team, 1);
        let row2 = self.row_squares(team, 2);
        // (with fog of war the enemy deployment is unseen, so only spread and centre count)
        let fog = Self::fog_on(p);
        let lanes = self.cols.div_euclid(self.bw).max(1);
        for u in pool.iter().filter(|u| u.kind == Kind::Artillery) {
            let k = u.kind;
            let key = move |b: &Self, (x, y): (i32, i32)| {
                let guns = b.units.iter().filter(|v| v.team == team && v.kind == Kind::Artillery && b.block_of(v.x, 0).0 == b.block_of(x, 0).0).count() as i32;
                let seen = if fog { 0 } else { b.targets_from(p, team, k, x, y).len() as i32 };
                (-seen * 10 + guns * 6, centre(x))
            };
            // one gun per lane in row 1 first; once every lane has one, extra guns spill into row 2
            let row1_lanes = self
                .units
                .iter()
                .filter(|v| v.team == team && v.kind == Kind::Artillery && self.row_of(team, v.y) == 1)
                .map(|v| v.x.div_euclid(self.bw))
                .collect::<std::collections::HashSet<_>>()
                .len() as i32;
            let (first, second) = if row1_lanes < lanes { (&row1, &row2) } else { (&row2, &row1) };
            if !self.place_best(p, u.id, first, key) {
                self.place_best(p, u.id, second, key);
            }
        }
        // infantry: row 2, in front of the guns first, then the centre
        let gun_x: Vec<i32> = self.units.iter().filter(|v| v.team == team && v.kind == Kind::Artillery).map(|v| v.x).collect();
        let gun_bx: Vec<i32> = gun_x.iter().map(|&x| x.div_euclid(self.bw)).collect();
        for u in pool.iter().filter(|u| u.kind == Kind::Infantry) {
            let (gx, gb) = (gun_x.clone(), gun_bx.clone());
            let bw = self.bw;
            let key = move |_: &Self, (x, _y): (i32, i32)| (!gx.contains(&x) as i32, !gb.contains(&x.div_euclid(bw)) as i32, centre(x));
            if !self.place_best(p, u.id, &row2, key.clone()) {
                self.place_best(p, u.id, &row1, key);
            }
        }
        // cavalry: wing columns of row 1, then row 2, then outward-in anywhere
        for u in pool.iter().filter(|u| u.kind == Kind::Cavalry) {
            let wing = move |_: &Self, (x, _y): (i32, i32)| -centre(x);
            if !self.place_best(p, u.id, &row1, wing) {
                self.place_best(p, u.id, &row2, wing);
            }
        }
        let placed = self.units.iter().filter(|u| u.team == team).count();
        let res = self.reserve.iter().filter(|u| u.team == team).count();
        let m = format!("T{team} auto placement: {placed} deployed, {res} in reserve");
        self.log.push(m.clone());
        Ok(m)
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

    fn reinforce_one(&mut self, p: &Params, team: u8, committed: &mut bool) -> bool {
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
