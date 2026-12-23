//! Style 10 "General": occupancy-aware volley planner + one-ply tactical scorer.
use super::super::*;

impl Battle {
    /// Expected damage of shooter `i` from block `ab` into enemy block `tb`, accounting for
    /// `art_slot_spread` (occupied squares / block squares for artillery vs direct_hits for
    /// infantry/cavalry), artillery ranging bonus on `tb`, volley bonuses, and nation traits.
    fn gen_shooter_dmg(&self, p: &Params, i: usize, ab: (i32, i32), tb: (i32, i32), victims: &[usize], acc_bonus: f32, dmg_mult: f32) -> f32 {
        if victims.is_empty() {
            return 0.0;
        }
        let u = &self.units[i];
        let ranged = if u.kind == Kind::Artillery && ab == self.ai_blk(i) {
            self.ranging_bonus(p, u.id, tb)
        } else {
            0.0
        };
        let slot_spread = p.i("art_slot_spread") != 0;
        let splash = p.i("art_splash") != 0;
        let blk_squares = (self.bw * self.bh).max(1) as f32;
        let occ_squares: f32 = victims.iter().map(|&v| self.units[v].kind.len() as f32).sum::<f32>().min(blk_squares);
        let mean_raw: f32 = victims
            .iter()
            .map(|&v| self.mx_shot(p, u, ab, &self.units[v], tb, acc_bonus + ranged, dmg_mult))
            .sum::<f32>()
            / victims.len() as f32;
        if u.kind == Kind::Artillery {
            if splash {
                mean_raw * victims.len() as f32
            } else if slot_spread {
                mean_raw * (occ_squares / blk_squares)
            } else {
                mean_raw
            }
        } else {
            mean_raw
        }
    }

    /// Total expected damage of a volley group `[(idx, from_blk)]` into `tb`.
    fn gen_group_dmg(&self, p: &Params, group: &[(usize, (i32, i32))], tb: (i32, i32), victims: &[usize]) -> f32 {
        if group.is_empty() || victims.is_empty() {
            return 0.0;
        }
        let (acc_b, dm) = Self::volley_bonuses(p, group.len());
        group.iter().map(|&(i, ab)| self.gen_shooter_dmg(p, i, ab, tb, victims, acc_b, dm)).sum()
    }

    /// Combined threat at block `db` for `kind`: visible enemy threat plus suspected unseen guns
    /// from battle memory (discounted if `db` is adjacent to an enemy gun, since `art_min_range`
    /// prevents that gun from firing at adjacent blocks).
    fn gen_danger(&self, p: &Params, team: u8, kind: Kind, db: (i32, i32)) -> f32 {
        let vis = self.ai_threat(p, team, kind, db);
        let mem = if super::mem_off() { 0.0 } else { self.mem_danger(p, team, db) * 4.5 };
        vis + mem
    }

    /// Is any enemy in `tb` currently spotting one of our artillery pieces (within `fog_range`)?
    fn gen_spots_our_guns(&self, p: &Params, team: u8, tb: (i32, i32)) -> bool {
        let r = p.i("fog_range").max(0);
        self.units.iter().any(|u| {
            u.team == team && u.kind == Kind::Artillery && {
                let gb = self.block_of(u.x, u.y);
                (gb.0 - tb.0).abs().max((gb.1 - tb.1).abs()) <= r
            }
        })
    }

    /// General's occupancy-aware planned volley (handles both converging volleys with movers and
    /// coordinated in-place volleys).
    ///
    /// Core rules derived from damage delivery mechanics:
    /// - Sparse blocks (`occ_squares <= 3` of 6): direct-hit infantry/cavalry deal 100% focused
    ///   damage for 1 powder, whereas artillery loses 50-83% to empty squares for 10 powder.
    ///   Prioritize foot/horse first and trim out unnecessary guns.
    /// - Crowded blocks (`occ_squares >= 4` of 6): artillery achieves 67-100% slot efficiency
    ///   with zero return-fire risk. Prioritize guns first, and only send movers (especially
    ///   cavalry) adjacent if the combined volley actually kills/cripples the block so they
    ///   don't die to a full counter-volley.
    /// - Always trim overkill shooters so leadership pool and gunpowder are preserved.
    pub(crate) fn gen_planned_volley(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool < 2 || p.i("block_attack") == 0 {
            return false;
        }
        let pct = self.effective_volley_pct(p, 100.0);
        if pct <= 0.0 || (pct < 100.0 && ai_rand01() * 100.0 >= pct) {
            return false;
        }
        let blk_squares = (self.bw * self.bh).max(1) as f32;
        let mut blocks: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team != team).map(|u| self.block_of(u.x, u.y)).collect();
        blocks.sort();
        blocks.dedup();
        if blocks.is_empty() {
            return false;
        }

        // Track how many enemy blocks are crowded (4+ squares) so guns prefer saving powder
        // when better high-occupancy targets exist on the field.
        let crowded_blocks = blocks
            .iter()
            .filter(|&&tb| {
                let sq: i32 = self
                    .units
                    .iter()
                    .filter(|v| v.team != team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == tb))
                    .map(|v| v.kind.len())
                    .sum();
                sq >= 4
            })
            .count();

        let low_powder = self.powder[(team - 1) as usize] >= 0
            && self.powder_start[(team - 1) as usize] > 0
            && self.powder[(team - 1) as usize] * 10 < self.powder_start[(team - 1) as usize] * 3;

        // (score, trimmed_group [(idx, from_blk, move_sq)], target_id, target_blk)
        let mut best: Option<(f32, Vec<(usize, (i32, i32), Option<(i32, i32)>)>, u32, (i32, i32))> = None;

        for &tb in &blocks {
            let victims: Vec<usize> = (0..self.units.len())
                .filter(|&v| {
                    let u = &self.units[v];
                    u.team != team && squares_at(u.kind, u.x, u.y).any(|(sx, sy)| self.block_of(sx, sy) == tb)
                })
                .collect();
            if victims.is_empty() {
                continue;
            }
            let total_hp: i32 = victims.iter().map(|&v| self.units[v].hp.max(0)).sum();
            let occ_squares: i32 = victims.iter().map(|&v| self.units[v].kind.len()).sum::<i32>().min(self.bw * self.bh);
            let occ_frac = occ_squares as f32 / blk_squares;
            let sparse = occ_squares <= 3;
            let has_enemy_guns = victims.iter().any(|&v| self.units[v].kind == Kind::Artillery);
            let spots_guns = self.gen_spots_our_guns(p, team, tb);

            let hits = |b: &Self, v: &[usize]| v.iter().any(|&t| b.units[t].team != team && b.block_of(b.units[t].x, b.units[t].y) == tb);

            // Gather all units that can hit `tb` in place or after moving.
            // (priority, idx, from_blk, move_sq, single_dmg, mover_risk)
            let mut cands: Vec<(f32, usize, (i32, i32), Option<(i32, i32)>, f32, f32)> = vec![];
            let mut taken: Vec<(i32, i32)> = vec![];

            for i in 0..self.units.len() {
                let u = &self.units[i];
                if u.team != team || !self.can_attack(p, i) {
                    continue;
                }
                if hits(self, &self.targets(p, i)) {
                    let ub = self.ai_blk(i);
                    let d1 = self.gen_shooter_dmg(p, i, ub, tb, &victims, 0.0, 1.0);
                    if d1 <= 0.05 {
                        continue;
                    }
                    // Arm efficiency priority:
                    // - On crowded blocks (4-6 squares): artillery first (safe + high slot efficiency)
                    // - On sparse blocks (1-3 squares): foot/horse first (100% direct hit + 1 powder)
                    let mut prio = d1;
                    if u.kind == Kind::Artillery {
                        if sparse && !has_enemy_guns {
                            prio *= 0.45;
                            if low_powder || crowded_blocks > 0 {
                                prio *= 0.5;
                            }
                        } else {
                            prio *= 1.35; // safe long-range fire on dense blocks or enemy guns
                        }
                    } else {
                        prio *= 1.15; // in-place foot/horse already committed: prefer using them
                    }
                    cands.push((prio, i, ub, None, d1, 0.0));
                    continue;
                }

                let after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0;
                if u.attacks > 0 || !after || self.travel_left(p, i) <= 0 || self.moves_left(p, i) < 2 {
                    continue;
                }
                let (kind, ml) = (u.kind, self.moves_left(p, i));
                let hp = u.hp.max(1) as f32;
                // Pick the safest reachable firing square (lowest combined threat + travel cost)
                let sq = self
                    .reachable(p, i)
                    .into_iter()
                    .filter(|&((x, y), c)| ml > c && !taken.contains(&(x, y)) && hits(self, &self.targets_from(p, team, kind, x, y)))
                    .min_by(|&((x1, y1), c1), &((x2, y2), c2)| {
                        let d1 = self.gen_danger(p, team, kind, self.block_of(x1, y1));
                        let d2 = self.gen_danger(p, team, kind, self.block_of(x2, y2));
                        d1.partial_cmp(&d2).unwrap_or(std::cmp::Ordering::Equal).then((c1, x1, y1).cmp(&(c2, x2, y2)))
                    });
                if let Some(((x, y), _)) = sq {
                    let db = self.block_of(x, y);
                    let d1 = self.gen_shooter_dmg(p, i, db, tb, &victims, 0.0, 1.0);
                    if d1 <= 0.05 {
                        continue;
                    }
                    let risk = self.gen_danger(p, team, kind, db) / hp;
                    let mut prio = d1 - 0.8 * risk;
                    if !sparse {
                        // On crowded blocks, prefer artillery/in-place shooters over risking movers
                        prio *= 0.85;
                    }
                    cands.push((prio, i, db, Some((x, y)), d1, risk));
                    taken.push((x, y));
                }
            }

            if cands.len() < 2 {
                continue;
            }

            // Sort by arm-efficiency priority descending and cap to pool
            cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            cands.truncate(pool);

            // Trim overkill: keep the fewest shooters (in arm-efficiency order) needed to
            // reliably destroy the block. If the sub-group is mostly artillery (slot spread
            // variance), use a slightly higher margin (1.95x) than direct-hit foot/horse (1.55x).
            let mut chosen_len = cands.len();
            for n in 1..cands.len() {
                let sub: Vec<(usize, (i32, i32))> = cands[..n].iter().map(|c| (c.1, c.2)).collect();
                let exp_d = self.gen_group_dmg(p, &sub, tb, &victims);
                let art_cnt = sub.iter().filter(|&&(i, _)| self.units[i].kind == Kind::Artillery).count();
                let margin = if art_cnt * 2 > n { 1.95 } else { 1.55 };
                if exp_d >= margin * total_hp as f32 {
                    chosen_len = n;
                    break;
                }
            }
            cands.truncate(chosen_len);

            // Need at least 2 shooters for a volley (single-unit attacks are handled by ai_step_general)
            if cands.len() < 2 {
                continue;
            }

            // If a lone mover (especially cavalry) is stepping into high danger on a crowded block
            // that this volley will NOT wipe or heavily cripple, drop risky movers first.
            let group_all: Vec<(usize, (i32, i32))> = cands.iter().map(|c| (c.1, c.2)).collect();
            let total_exp_dmg = self.gen_group_dmg(p, &group_all, tb, &victims);
            let wipe_ratio = (total_exp_dmg / total_hp.max(1) as f32).min(1.0);

            // Discount the danger from enemies inside `tb` proportionally to `wipe_ratio`
            // (dead enemies don't shoot back!).
            let tb_off: f32 = victims
                .iter()
                .filter(|&&v| self.units[v].kind != Kind::Artillery)
                .map(|&v| Self::stats(p, self.units[v].team, self.units[v].kind).1 as f32)
                .sum();
            let mut mover_risk_sum = 0.0f32;
            let mut suicidal_mover = false;
            for c in &cands {
                if c.3.is_some() {
                    let u = &self.units[c.1];
                    let hp = u.hp.max(1) as f32;
                    let raw_d = self.gen_danger(p, team, u.kind, c.2);
                    let survived_d = (raw_d - tb_off * wipe_ratio * 0.65).max(0.0);
                    let eff_risk = survived_d / hp;
                    // Don't sacrifice a healthy cavalry just to chip a crowded block that survives
                    if u.kind == Kind::Cavalry && eff_risk > 1.35 && wipe_ratio < 0.75 && !has_enemy_guns {
                        suicidal_mover = true;
                    }
                    mover_risk_sum += eff_risk;
                }
            }
            if suicidal_mover {
                // Try firing without the risky movers if 2+ in-place shooters remain
                let inplace: Vec<_> = cands.iter().filter(|c| c.3.is_none()).cloned().collect();
                if inplace.len() >= 2 {
                    cands = inplace;
                    mover_risk_sum = 0.0;
                } else {
                    continue;
                }
            }

            let final_group: Vec<(usize, (i32, i32))> = cands.iter().map(|c| (c.1, c.2)).collect();
            let val = self.mx_volley_value(p, team, &final_group, tb);

            // Add ranging bonus value for guns already ranged in on `tb`
            let ranging_val: f32 = cands
                .iter()
                .filter(|c| c.3.is_none() && self.units[c.1].kind == Kind::Artillery)
                .map(|c| self.ranging_bonus(p, self.units[c.1].id, tb) * 0.04)
                .sum();

            // Powder efficiency penalty if burning artillery on a 1-2 square sparse non-gun block
            let art_in_volley = cands.iter().filter(|c| self.units[c.1].kind == Kind::Artillery).count() as f32;
            let powder_pen = if sparse && !has_enemy_guns && art_in_volley > 0.0 {
                art_in_volley * (1.0 - occ_frac) * if low_powder { 4.0 } else { 1.5 }
            } else {
                0.0
            };

            // Spotter denial & wipe bonus
            let spot_bonus = if spots_guns { 3.5 * wipe_ratio } else { 0.0 };
            let wipe_bonus = if wipe_ratio >= 0.95 { 2.5 } else { 0.0 };

            let score = val + ranging_val + spot_bonus + wipe_bonus - 1.2 * mover_risk_sum - powder_pen;
            let Some(target) = victims.first().map(|&v| self.units[v].id) else { continue };

            if score > 0.6 && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                let grp = cands.iter().map(|c| (c.1, c.2, c.3)).collect();
                best = Some((score, grp, target, tb));
            }
        }

        let Some((_, group, target, _tb)) = best else { return false };
        let movers: Vec<(u32, (i32, i32))> = group.iter().filter_map(|g| g.2.map(|sq| (self.units[g.0].id, sq))).collect();
        let ids: Vec<u32> = group.iter().map(|g| self.units[g.0].id).collect();
        for (id, (x, y)) in movers {
            self.do_move(p, id, x, y).ok();
        }
        if self.idx(target).is_none() {
            return true;
        }
        self.do_volley(p, &ids, target).is_ok()
    }

    /// The "General" AI (occupancy-aware volley planner + one-ply tactical scorer).
    pub(crate) fn ai_step_general(&mut self, p: &Params) -> bool {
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

        let mut ally_in_blk: HashMap<(i32, i32), i32> = HashMap::default();
        for &i in &mine {
            *ally_in_blk.entry(self.ai_blk(i)).or_insert(0) += 1;
        }
        let mut foe_occ_sq: HashMap<(i32, i32), i32> = HashMap::default();
        for &j in &foes {
            *foe_occ_sq.entry(self.ai_blk(j)).or_insert(0) += self.units[j].kind.len();
        }
        let blk_squares = (self.bw * self.bh).max(1) as f32;
        let slot_spread = p.i("art_slot_spread") != 0;

        let my_pow: f32 = mine.iter().map(|&i| self.units[i].hp as f32 + Self::stats(p, team, self.units[i].kind).1 as f32).sum();
        let foe_pow: f32 = foes.iter().map(|&j| self.units[j].hp as f32 + Self::stats(p, self.units[j].team, self.units[j].kind).1 as f32).sum();
        // Keep General aggressive even when ahead on artillery so infantry press forward
        let aggr_bias: f32 = if my_pow < foe_pow * 0.92 {
            1.25
        } else {
            1.05
        };

        let score_attack = |i: usize, ab: (i32, i32), j: usize| -> f32 {
            let u = &self.units[i];
            let t = &self.units[j];
            let tb = self.ai_blk(j);
            let (thp, toff, _) = Self::stats(p, t.team, t.kind);
            let tmax = thp.max(1) as f32;
            let mut ed = Self::ai_exp_dmg(p, u.kind, team, ab, t.kind, t.team, tb);
            if u.kind == Kind::Artillery {
                let ranged = if ab == self.ai_blk(i) { self.ranging_bonus(p, u.id, tb) } else { 0.0 };
                ed *= 1.0 + ranged / 120.0;
                if slot_spread {
                    let occ = (*foe_occ_sq.get(&tb).unwrap_or(&1)).min(self.bw * self.bh) as f32;
                    ed *= occ / blk_squares;
                }
            }
            if ed <= 0.01 {
                return 0.0;
            }
            let eff = ed.min(t.hp as f32);
            let overkill = (ed - t.hp as f32).max(0.0);
            let mut tv = (toff as f32 * 1.2 + 1.0) / tmax;
            if t.kind == Kind::Artillery {
                tv *= 1.75;
            } else if t.kind == Kind::Cavalry {
                tv *= 1.3;
            }
            let kill_p = (ed / t.hp.max(1) as f32).min(1.0);
            let kill_bonus = if ed >= t.hp as f32 { toff as f32 * 0.9 + 0.7 } else { kill_p * toff as f32 * 0.35 };
            let wound_mult = 1.0 + 0.9 * (1.0 - t.hp as f32 / tmax);
            let spot_bonus = if self.gen_spots_our_guns(p, team, tb) { 1.4 } else { 0.0 };
            (1.2 + eff * tv * wound_mult + kill_bonus + spot_bonus - overkill * 0.2).max(0.1)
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
            let raw_t_now = self.gen_danger(p, team, u.kind, cb);
            let t_now = raw_t_now / allies_here.sqrt();
            let can_retreat_after = p.i(&format!("{}_move_after_attack", u.kind.key())) != 0
                && self.travel_left(p, i) > 0
                && self.moves_left(p, i) >= 2
                && pool >= 2;
            let wounded = (u.hp as f32) < 0.40 * maxhp && t_now > 0.5;
            let targets_now = self.targets(p, i);

            for &j in &targets_now {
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
            // Don't waste an artillery's entire turn moving if it already has a visible target,
            // or if its own lane has suspected unseen enemy guns (let blind fire shoot counter-battery),
            // or on turns 1-2 under fog when opening bombardment is active.
            if u.kind == Kind::Artillery {
                let has_suspected_here = !super::mem_off() && self.mem[(team - 1) as usize].suspected(cb.0, self.turn).is_some();
                if !targets_now.is_empty() || has_suspected_here || (self.fogged && self.turn <= 2) {
                    continue;
                }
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
                let raw_t_new = self.gen_danger(p, team, u.kind, db);
                let t_new = raw_t_new / allies_dest.sqrt();

                let mut best_followup_atk: f32 = 0.0;
                if can_atk_after_move && self.moves_left(p, i) > c && pool > pool_cost {
                    let (lo, hi) = Self::range(p, u);
                    for &j in &foes {
                        let jb = self.ai_blk(j);
                        let d = (jb.0 - db.0).abs() + (jb.1 - db.1).abs();
                        let lane_ok = u.kind != Kind::Artillery || Self::art_line_ok(p, db, jb);
                        if d >= lo && d <= hi && lane_ok {
                            best_followup_atk = best_followup_atk.max(score_attack(i, db, j));
                        }
                    }
                }

                let g_new = self.ai_gap(p, i, db);
                let approach = (g_now - g_new) as f32;
                let moving_back = (db.1 - cb.1) * fwd < 0;
                let moving_fwd = (db.1 - cb.1) * fwd > 0;

                // Artillery with full-board range shouldn't march forward into enemy sight,
                // nor step into a lane with heavier danger than where it already stands.
                if u.kind == Kind::Artillery && moving_fwd && g_now == 0 {
                    continue;
                }

                let mut s = if u.attacks > 0 {
                    let threat_saved = (t_now - t_new) / u.hp.max(1) as f32;
                    if threat_saved > 0.05 {
                        1.4 * threat_saved + 0.35 * (allies_dest - allies_here).max(0.0)
                    } else {
                        -1.0
                    }
                } else {
                    let mut val = if u.kind == Kind::Artillery {
                        0.0
                    } else {
                        aggr_bias * (approach * 0.65) + best_followup_atk * 0.68
                    };
                    let surv_w = match u.kind {
                        Kind::Artillery => 1.60,
                        Kind::Cavalry => 0.90,
                        Kind::Infantry => 0.55,
                    };
                    val -= surv_w * (t_new - t_now) / u.hp.max(1) as f32;
                    // Don't let healthy infantry retreat backwards out of the fight
                    if u.kind == Kind::Infantry && !wounded && moving_back {
                        val -= 1.2;
                    }
                    if raw_t_new > 0.0 && allies_dest >= 2.0 && allies_dest <= 3.0 {
                        val += 0.14 * (allies_dest - 1.0);
                    }
                    // Avoid over-stacking non-attacking foot/horse into a known multi-gun lane
                    if u.kind != Kind::Artillery && best_followup_atk <= 0.01 && allies_dest >= 3.0 {
                        let lane_guns = if super::mem_off() { 0.0 } else { self.mem_danger(p, team, db) };
                        if lane_guns >= 1.5 {
                            val -= 0.45 * (allies_dest - 2.0) * lane_guns.min(3.0);
                        }
                    }
                    if u.kind == Kind::Artillery {
                        let la_dest = self.ai_lanes(p, i, db);
                        let la_gain = (la_dest - la_now) as f32;
                        let mem_gain = if !super::mem_off() && la_now == 0 {
                            let cur_sus = self.mem[(team - 1) as usize].suspected(cb.0, self.turn).map(|x| x.0).unwrap_or(0.0);
                            let dst_sus = self.mem[(team - 1) as usize].suspected(db.0, self.turn).map(|x| x.0).unwrap_or(0.0);
                            (dst_sus - cur_sus).max(0.0) * 0.45
                        } else {
                            0.0
                        };
                        // Only shift an idle gun laterally if it stays in the back rows and gains real targets
                        if !moving_fwd && !moving_back {
                            val += 0.75 * la_gain + mem_gain;
                        } else if g_now > 0 && approach > 0.0 {
                            val += 0.55 * approach;
                        }
                    }
                    if u.kind == Kind::Infantry && approach >= 0.0 {
                        // Only reward screening when not stepping backwards or stalling
                        val += 0.25 * (screens_art(db) as i32 - screens_art(cb) as i32) as f32;
                    }
                    if u.kind == Kind::Cavalry {
                        if let (Some(a), Some(n)) = (near_art(cb), near_art(db)) {
                            val += 0.45 * (a - n) as f32;
                        }
                    }
                    if wounded {
                        val += 1.5 * (t_now - t_new) / u.hp.max(1) as f32 - 0.5 * approach.max(0.0);
                    }
                    if uoff >= 4 && t_new < t_now && !moving_back {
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
                return self.try_ai_attack(p, i, j, 100.0);
            } else {
                let id = self.units[i].id;
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        false
    }
}
