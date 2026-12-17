//! Styles 2-9: one weighted scorer (i_step_traits) driven by a row of the AI_TRAITS table.
//! Ported from the early battle_ai_lab; kept for comparison.
use super::super::*;

impl Battle {
    pub(crate) fn ai_step_traits(&mut self, p: &Params, tr: &AiTraits) -> bool {
        let team = self.active;
        let fwd = if team == 1 { 1 } else { -1 };
        let mine: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team).collect();
        if !self.units.iter().any(|u| u.team != team) {
            // no enemy in sight (fog): nothing to score against - searching is the commander's
            // own trait (see `ai_scout`), not a side effect of an empty gap score
            return false;
        }
        let enemy_near = mine.iter().any(|&i| {
            let ib = self.ai_blk(i);
            (0..self.units.len()).any(|j| {
                if self.units[j].team == team {
                    return false;
                }
                let jb = self.ai_blk(j);
                (ib.0 - jb.0).abs() + (ib.1 - jb.1).abs() <= tr.hold_dist
            })
        });
        let mut best: Option<(f32, bool, usize, usize, (i32, i32))> = None;
        let mut consider = |s: f32, is_atk: bool, i: usize, j: usize, pos: (i32, i32)| {
            if best.as_ref().map(|b| s > b.0).unwrap_or(true) {
                best = Some((s, is_atk, i, j, pos));
            }
        };
        for &i in &mine {
            let u = &self.units[i];
            let maxhp = Self::stats(p, team, u.kind).0.max(1) as f32;
            let cb = self.ai_blk(i);
            let t_now = self.ai_threat(p, team, u.kind, cb);
            let wounded = (u.hp as f32) < tr.retreat_threshold * maxhp && t_now > 0.0;
            for j in self.targets(p, i) {
                let t = &self.units[j];
                let (thp, toff, _) = Self::stats(p, t.team, t.kind);
                let tmax = thp.max(1) as f32;
                let ed = Self::ai_exp_dmg(p, u.kind, team, cb, t.kind, t.team, self.ai_blk(j));
                let mut tv = toff as f32 / tmax;
                if t.kind == Kind::Artillery {
                    tv *= 1.0 + tr.artillery_priority;
                }
                let eff = ed.min(t.hp as f32);
                let kill = if ed >= t.hp as f32 { toff as f32 * 0.5 } else { 0.0 };
                let mut s = 1.0 + eff * tv * (1.0 + tr.focus_fire * (1.0 - t.hp as f32 / tmax)) + tr.focus_fire * kill;
                if wounded {
                    s *= 0.5;
                }
                consider(s, true, i, j, (0, 0));
            }
            let ds = self.ai_dests(p, i);
            if ds.is_empty() {
                continue;
            }
            let g_now = self.ai_gap(p, i, cb);
            let la_now = if u.kind == Kind::Artillery { self.ai_lanes(p, i, cb) } else { 0 };
            let can_strike_after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0 && self.moves_left(p, i) >= 2 && u.attacks == 0;
            let near_art = |at: (i32, i32)| {
                (0..self.units.len())
                    .filter(|&j| self.units[j].team != team && self.units[j].kind == Kind::Artillery)
                    .map(|j| {
                        let jb = self.ai_blk(j);
                        (jb.0 - at.0).abs() + (jb.1 - at.1).abs()
                    })
                    .min()
            };
            let screens = |at: (i32, i32)| mine.iter().any(|&k| k != i && self.units[k].kind == Kind::Artillery && self.ai_blk(k) == (at.0, at.1 - fwd));
            for (db, c, pos) in ds {
                let g_new = self.ai_gap(p, i, db);
                let approach = (g_now - g_new) as f32;
                let enables = g_new == 0 && can_strike_after;
                let mut adv = tr.aggression * (approach * 0.6 + if enables { 0.8 } else { 0.0 });
                if tr.hold > 0.0 && u.kind != Kind::Cavalry && !enemy_near && approach > 0.0 {
                    adv *= 1.0 - tr.hold;
                }
                if u.kind == Kind::Cavalry && !enables && approach > 0.0 {
                    adv *= 1.0 - tr.cavalry_reserve;
                }
                let t_new = self.ai_threat(p, team, u.kind, db);
                let mut s = adv - tr.caution * (t_new - t_now) / u.hp.max(1) as f32 - 0.05 * c as f32;
                if u.kind == Kind::Artillery {
                    s += tr.art_lanes * 0.5 * (self.ai_lanes(p, i, db) - la_now) as f32;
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
                    consider(s, false, i, 0, pos);
                }
            }
        }
        if let Some((_, is_atk, i, j, pos)) = best {
            if is_atk {
                return self.try_ai_attack(p, i, j, tr.volley_attack_percentage);
            } else {
                let id = self.units[i].id;
                return self.do_move(p, id, pos.0, pos.1).is_ok();
            }
        }
        false
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
pub(crate) struct AiTraits {
    pub(crate) aggression: f32,
    pub(crate) caution: f32,
    pub(crate) focus_fire: f32,
    pub(crate) artillery_priority: f32,
    pub(crate) cavalry_raid: f32,
    pub(crate) cavalry_reserve: f32,
    pub(crate) art_lanes: f32,
    pub(crate) screen: f32,
    pub(crate) hold: f32,
    pub(crate) hold_dist: i32,
    pub(crate) retreat_threshold: f32,
    pub(crate) volley_attack_percentage: f32,
}

pub(crate) const T0: AiTraits = AiTraits {
    aggression: 1.0,
    caution: 0.3,
    focus_fire: 0.5,
    artillery_priority: 0.0,
    cavalry_raid: 0.0,
    cavalry_reserve: 0.0,
    art_lanes: 0.5,
    screen: 0.0,
    hold: 0.0,
    hold_dist: 3,
    retreat_threshold: 0.0,
    volley_attack_percentage: 65.0,
};

/// Rows for styles 2-9 (index = style - 2). Rows 4 (Artillery), 8 (Reservist) and 9 (GunDrop)
/// are retired and never played; they stay only so the style numbers keep their meaning.
pub(crate) const AI_TRAITS: [AiTraits; 8] = [
    AiTraits { aggression: 1.6, caution: 0.0, focus_fire: 0.3, volley_attack_percentage: 50.0, ..T0 },
    AiTraits { aggression: 0.6, caution: 0.6, focus_fire: 0.8, cavalry_reserve: 0.8, art_lanes: 1.0, screen: 0.6, hold: 1.0, hold_dist: 3, volley_attack_percentage: 90.0, ..T0 },
    AiTraits { aggression: 0.7, caution: 0.5, artillery_priority: 0.5, art_lanes: 1.6, screen: 1.5, volley_attack_percentage: 80.0, ..T0 },
    AiTraits { aggression: 1.1, caution: 0.2, artillery_priority: 1.5, cavalry_raid: 2.0, volley_attack_percentage: 55.0, ..T0 },
    AiTraits { aggression: 0.6, caution: 1.5, focus_fire: 0.6, retreat_threshold: 0.5, cavalry_reserve: 0.5, volley_attack_percentage: 75.0, ..T0 },
    AiTraits { aggression: 1.0, caution: 0.3, focus_fire: 2.0, volley_attack_percentage: 95.0, ..T0 },
    AiTraits { aggression: 0.9, caution: 0.5, focus_fire: 0.8, volley_attack_percentage: 70.0, ..T0 },
    AiTraits { aggression: 1.0, caution: 0.4, focus_fire: 0.8, art_lanes: 1.0, volley_attack_percentage: 75.0, ..T0 },
];
