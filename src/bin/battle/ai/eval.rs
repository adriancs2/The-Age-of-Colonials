//! Shared AI evaluation helpers: block of a unit, reachable destinations per block, gap to a
//! firing position, artillery lanes, expected damage and threat at a block.
use super::super::*;
use std::collections::HashMap;

impl Battle {
    pub(crate) fn ai_blk(&self, i: usize) -> (i32, i32) {
        self.block_of(self.units[i].x, self.units[i].y)
    }

    pub(crate) fn ai_dests(&self, p: &Params, i: usize) -> Vec<((i32, i32), i32, (i32, i32))> {
        let (ux, uy) = (self.units[i].x, self.units[i].y);
        let mut best: HashMap<(i32, i32), (i32, i32, (i32, i32))> = HashMap::new();
        for ((x, y), c) in self.reachable(p, i) {
            let bl = self.block_of(x, y);
            let key = (c, (x - ux).abs() + (y - uy).abs());
            let e = best.entry(bl).or_insert((key.0, key.1, (x, y)));
            if (key.0, key.1) < (e.0, e.1) {
                *e = (key.0, key.1, (x, y));
            }
        }
        let mut v: Vec<_> = best.into_iter().map(|(bl, (c, _, pos))| (bl, c, pos)).collect();
        v.sort();
        v
    }

    pub(crate) fn ai_gap(&self, p: &Params, i: usize, at: (i32, i32)) -> i32 {
        let u = &self.units[i];
        let (lo, hi) = Self::range(p, u);
        let mut best = i32::MAX;
        for j in 0..self.units.len() {
            if self.units[j].team == u.team {
                continue;
            }
            let eb = self.ai_blk(j);
            let d = (eb.0 - at.0).abs() + (eb.1 - at.1).abs();
            let mut g = if d < lo { lo - d } else { (d - hi).max(0) };
            if u.kind == Kind::Artillery && p.i("art_straight") != 0 && eb.0 != at.0 && eb.1 != at.1 {
                g += 1;
            }
            best = best.min(g);
        }
        if best == i32::MAX { 0 } else { best }
    }

    pub(crate) fn ai_lanes(&self, p: &Params, i: usize, at: (i32, i32)) -> i32 {
        let u = &self.units[i];
        let (lo, hi) = Self::range(p, u);
        (0..self.units.len())
            .filter(|&j| self.units[j].team != u.team)
            .filter(|&j| {
                let eb = self.ai_blk(j);
                let d = (eb.0 - at.0).abs() + (eb.1 - at.1).abs();
                (eb.0 == at.0 || eb.1 == at.1) && d >= lo && d <= hi
            })
            .count() as i32
    }

    pub(crate) fn ai_exp_dmg(p: &Params, ak: Kind, ateam: u8, ab: (i32, i32), dk: Kind, dteam: u8, db: (i32, i32)) -> f32 {
        let (_, off, _) = Self::stats(p, ateam, ak);
        let (_, _, def) = Self::stats(p, dteam, dk);
        let base = (off - def).max(p.i("min_damage")) as f32;
        let d = (ab.0 - db.0).abs() + (ab.1 - db.1).abs();
        let fall = p.get("acc_falloff") * (d - 1).max(0) as f32;
        let lo = p.get(&format!("{}_acc_min", ak.key())) - fall;
        let hi = p.get(&format!("{}_acc_max", ak.key())) - fall;
        let span = (hi - lo).max(1.0);
        if hi <= 0.0 {
            return 0.0;
        }
        let pos_lo = lo.max(0.0);
        let hit_p = ((hi - pos_lo) / span).clamp(0.0, 1.0);
        let mean_acc = 0.5 * (pos_lo + hi) / 100.0;
        hit_p * (base * mean_acc).max(1.0)
    }

    pub(crate) fn ai_threat(&self, p: &Params, team: u8, kind: Kind, at: (i32, i32)) -> f32 {
        let mut t = 0.0;
        for j in 0..self.units.len() {
            let e = &self.units[j];
            if e.team == team {
                continue;
            }
            let eb = self.ai_blk(j);
            let d = (eb.0 - at.0).abs() + (eb.1 - at.1).abs();
            let ok = match e.kind {
                Kind::Infantry => d <= p.i("inf_travel") + p.i("inf_range"),
                Kind::Cavalry => d <= p.i("cav_travel") + p.i("cav_range"),
                Kind::Artillery => {
                    let (lo, hi) = Self::range(p, e);
                    (eb.0 == at.0 || eb.1 == at.1) && d >= lo && d <= hi
                }
            };
            if ok {
                let strike = if e.kind == Kind::Artillery { eb } else { at };
                t += Self::ai_exp_dmg(p, e.kind, e.team, strike, kind, team, at);
            }
        }
        t
    }
}
