//! Style 10 "General" (formerly "Napoleon"): hand-tuned one-ply scorer (attacks, follow-up strikes, threat, gun lanes).
use super::super::*;
use std::collections::HashMap;

impl Battle {
    /// The "General" AI (one-ply scorer; Marshal, style 11, plans further).
    pub(crate) fn ai_step_napoleon(&mut self, p: &Params) -> bool {
        let team = self.active;
        let fwd = if team == 1 { 1 } else { -1 };
        let pool = self.pool();
        let travel_costs = p.i("travel_costs_pool") != 0;
        if pool <= 0 && travel_costs {
            return false;
        }
        let mine: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team).collect();
        let foes: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team != team).collect();
        if mine.is_empty() || foes.is_empty() {
            return false;
        }

        let mut ally_in_blk: HashMap<(i32, i32), i32> = HashMap::new();
        for &i in &mine {
            *ally_in_blk.entry(self.ai_blk(i)).or_insert(0) += 1;
        }
        let mut foe_in_blk: HashMap<(i32, i32), i32> = HashMap::new();
        for &j in &foes {
            *foe_in_blk.entry(self.ai_blk(j)).or_insert(0) += 1;
        }

        let my_pow: f32 = mine.iter().map(|&i| self.units[i].hp as f32 + Self::stats(p, team, self.units[i].kind).1 as f32).sum();
        let foe_pow: f32 = foes.iter().map(|&j| self.units[j].hp as f32 + Self::stats(p, self.units[j].team, self.units[j].kind).1 as f32).sum();
        let my_art = mine.iter().filter(|&&i| self.units[i].kind == Kind::Artillery).count();
        let foe_art = foes.iter().filter(|&&j| self.units[j].kind == Kind::Artillery).count();
        let aggr_bias: f32 = if my_art > foe_art && my_pow >= foe_pow * 0.9 {
            0.75
        } else if my_pow < foe_pow * 0.92 {
            1.15
        } else {
            0.95
        };

        let score_attack = |i: usize, ab: (i32, i32), j: usize| -> f32 {
            let u = &self.units[i];
            let t = &self.units[j];
            let tb = self.ai_blk(j);
            let (thp, toff, _) = Self::stats(p, t.team, t.kind);
            let tmax = thp.max(1) as f32;
            let ed = Self::ai_exp_dmg(p, u.kind, team, ab, t.kind, t.team, tb);
            if ed <= 0.01 {
                return 0.0;
            }
            let eff = ed.min(t.hp as f32);
            let overkill = (ed - t.hp as f32).max(0.0);
            let mut tv = (toff as f32 * 1.2 + 1.0) / tmax;
            if t.kind == Kind::Artillery {
                tv *= 1.65;
            } else if t.kind == Kind::Cavalry {
                tv *= 1.25;
            }
            let kill_p = (ed / t.hp.max(1) as f32).min(1.0);
            let kill_bonus = if ed >= t.hp as f32 { toff as f32 * 0.85 + 0.6 } else { kill_p * toff as f32 * 0.35 };
            let blk_cnt = *foe_in_blk.get(&tb).unwrap_or(&1) as f32;
            let focus_mult = if u.kind == Kind::Artillery { 1.0 } else { 1.0 + 0.35 / blk_cnt };
            let wound_mult = 1.0 + 0.9 * (1.0 - t.hp as f32 / tmax);
            (1.2 + eff * tv * wound_mult * focus_mult + kill_bonus - overkill * 0.25).max(0.1)
        };

        let mut best: Option<(f32, bool, usize, usize, (i32, i32))> = None;
        let mut consider = |s: f32, is_atk: bool, i: usize, j: usize, pos: (i32, i32)| {
            if best.as_ref().map(|b| s > b.0).unwrap_or(true) {
                best = Some((s, is_atk, i, j, pos));
            }
        };

        for &i in &mine {
            let u = &self.units[i];
            let (maxhp_i, uoff, _) = Self::stats(p, team, u.kind);
            let maxhp = maxhp_i.max(1) as f32;
            let cb = self.ai_blk(i);
            let allies_here = (*ally_in_blk.get(&cb).unwrap_or(&1)).max(1) as f32;
            let raw_t_now = self.ai_threat(p, team, u.kind, cb);
            let t_now = raw_t_now / allies_here.sqrt();
            let can_retreat_after = p.i(&format!("{}_move_after_attack", u.kind.key())) != 0
                && self.travel_left(p, i) > 0
                && self.moves_left(p, i) >= 2
                && pool >= 2;
            let wounded = (u.hp as f32) < 0.45 * maxhp && t_now > 0.5;

            for j in self.targets(p, i) {
                let mut s = score_attack(i, cb, j);
                if can_retreat_after {
                    s += 0.45;
                } else if wounded && u.kind != Kind::Artillery {
                    if Self::ai_exp_dmg(p, u.kind, team, cb, self.units[j].kind, self.units[j].team, self.ai_blk(j)) < self.units[j].hp as f32 {
                        s *= 0.65;
                    }
                }
                consider(s, true, i, j, (0, 0));
            }

            let ds = self.ai_dests(p, i);
            if ds.is_empty() {
                continue;
            }
            let g_now = self.ai_gap(p, i, cb);
            let la_now = if u.kind == Kind::Artillery { self.ai_lanes(p, i, cb) } else { 0 };
            let can_atk_after_move = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0 && u.attacks == 0;

            let near_art = |at: (i32, i32)| {
                foes.iter()
                    .filter(|&&j| self.units[j].kind == Kind::Artillery)
                    .map(|&j| {
                        let jb = self.ai_blk(j);
                        (jb.0 - at.0).abs() + (jb.1 - at.1).abs()
                    })
                    .min()
            };
            let screens_art = |at: (i32, i32)| {
                mine.iter().any(|&k| k != i && self.units[k].kind == Kind::Artillery && self.ai_blk(k) == (at.0, at.1 - fwd))
            };

            for (db, c, pos) in ds {
                let pool_cost = if travel_costs { c } else { 0 };
                if pool_cost > pool {
                    continue;
                }
                let allies_dest = (*ally_in_blk.get(&db).unwrap_or(&0) + if db == cb { 0 } else { 1 }).max(1) as f32;
                let raw_t_new = self.ai_threat(p, team, u.kind, db);
                let t_new = raw_t_new / allies_dest.sqrt();

                let mut best_followup_atk: f32 = 0.0;
                if can_atk_after_move && self.moves_left(p, i) > c && pool > pool_cost {
                    let (lo, hi) = Self::range(p, u);
                    for &j in &foes {
                        let jb = self.ai_blk(j);
                        let d = (jb.0 - db.0).abs() + (jb.1 - db.1).abs();
                        let lane_ok = u.kind != Kind::Artillery || p.i("art_straight") == 0 || jb.0 == db.0 || jb.1 == db.1;
                        if d >= lo && d <= hi && lane_ok {
                            best_followup_atk = best_followup_atk.max(score_attack(i, db, j));
                        }
                    }
                }

                let g_new = self.ai_gap(p, i, db);
                let approach = (g_now - g_new) as f32;

                let mut s = if u.attacks > 0 {
                    let threat_saved = (t_now - t_new) / u.hp.max(1) as f32;
                    if threat_saved > 0.05 {
                        1.4 * threat_saved + 0.35 * (allies_dest - allies_here).max(0.0)
                    } else {
                        -1.0
                    }
                } else {
                    let mut val = aggr_bias * (approach * 0.55) + best_followup_atk * 0.62;
                    let surv_w = match u.kind {
                        Kind::Artillery => 1.35,
                        Kind::Cavalry => 0.95,
                        Kind::Infantry => 0.72,
                    };
                    val -= surv_w * (t_new - t_now) / u.hp.max(1) as f32;
                    if raw_t_new > 0.0 && allies_dest >= 2.0 && allies_dest <= 4.0 {
                        val += 0.18 * (allies_dest - 1.0);
                    }
                    if u.kind == Kind::Artillery {
                        val += 0.9 * (self.ai_lanes(p, i, db) - la_now) as f32;
                    }
                    if u.kind == Kind::Infantry {
                        val += 0.45 * (screens_art(db) as i32 - screens_art(cb) as i32) as f32;
                    }
                    if u.kind == Kind::Cavalry {
                        if let (Some(a), Some(n)) = (near_art(cb), near_art(db)) {
                            val += 0.35 * (a - n) as f32;
                        }
                    }
                    if wounded {
                        val += 1.6 * (t_now - t_new) / u.hp.max(1) as f32 - 0.5 * approach.max(0.0);
                    }
                    if uoff >= 4 && t_new < t_now {
                        val += 0.15;
                    }
                    val
                };

                let eff_cost = if travel_costs { 1.0 + 0.45 * (c - 1).max(0) as f32 } else { 1.0 };
                s /= eff_cost;

                if s > 0.22 {
                    consider(s, false, i, 0, pos);
                }
            }
        }

        if let Some((_, is_atk, i, j, pos)) = best {
            if is_atk {
                return self.try_ai_attack(p, i, j, 90.0);
            } else {
                let id = self.units[i].id;
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        false
    }
}
