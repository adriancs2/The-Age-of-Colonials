//! Style 12 "Rabble": a leaderless, disorganised levy (an emergency draft or a paid gang
//! with low spirit). There is no commander: no army plan, no volleys, no coordination.
//!
//! Every soldier (gun crews too) is given a personality by hardware entropy the first time
//! the band acts, and keeps it for the whole battle:
//! - Reckless: fires at whatever is closest to hand, charges in, never retreats;
//! - Coward: hangs back and breaks easily when enemies come close or the band thins;
//! - Clueless: has no idea what he is doing: wanders, idles, fires blind even with the
//!   enemy in plain sight;
//! - Smart: knows when to attack (the weakest target in reach) and when to run (outnumbered
//!   up close, or a gun with foot/horse next to it).
//!
//! Like Marshal, the logic builds each soldier's plans for the turn from his personality,
//! each with a weight, and a hardware-entropy draw picks one. Soldiers act one at a time in
//! a random order; a soldier that moved may still fire afterwards (by the same kind of vote).
use super::super::*;
use super::BlindFire;

const RECKLESS: u8 = 0;
const COWARD: u8 = 1;
const CLUELESS: u8 = 2;
const SMART: u8 = 3;
const TRAIT_NAMES: [&str; 4] = ["reckless", "coward", "clueless", "smart"];
/// Personality odds out of 100 (a rabble: few smart heads).
const TRAIT_ODDS: [usize; 4] = [30, 30, 25, 15];

// per-turn state of a soldier
const FRESH: u8 = 0; // not acted yet this turn
const MOVED: u8 = 1; // moved, may still fire
const DONE: u8 = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Plan {
    Hold,
    /// fire at a random target in reach
    FireAny,
    /// fire at the weakest target in reach (smart)
    FireWeak,
    /// gun fires blind at a random back row, enemy in sight or not
    Blind,
    /// move to close the distance to the enemy
    Advance,
    /// move straight at the nearest enemy, even if already in reach (reckless)
    Charge,
    /// move anywhere at random
    Wander,
    /// move away from the enemy
    FallBack,
}

impl Battle {
    fn rabble_trait_of(&mut self, team: u8, id: u32) -> u8 {
        if let Some(e) = self.rabble_trait.iter().find(|e| e.0 == team && e.1 == id) {
            return e.2;
        }
        let mut r = super::ai_rand_below(100);
        let mut t = 0u8;
        for (k, &w) in TRAIT_ODDS.iter().enumerate() {
            if r < w {
                t = k as u8;
                break;
            }
            r -= w;
        }
        self.rabble_trait.push((team, id, t));
        let kind = self.units.iter().find(|u| u.id == id).map(|u| u.kind.key()).unwrap_or("?");
        self.ai_note(|| format!("rabble #{id} ({kind}) is {}", TRAIT_NAMES[t as usize]));
        t
    }

    fn rabble_state(&self, team: u8, id: u32) -> u8 {
        self.rabble_mood.iter().find(|e| e.0 == team && e.1 == id && e.2 == self.turn).map(|e| e.3).unwrap_or(FRESH)
    }

    fn rabble_set_state(&mut self, team: u8, id: u32, s: u8) {
        let turn = self.turn;
        self.rabble_mood.retain(|e| e.2 == turn && !(e.0 == team && e.1 == id));
        self.rabble_mood.push((team, id, turn, s));
    }

    pub(crate) fn ai_step_rabble(&mut self, p: &Params) -> bool {
        let team = self.active;
        // give every soldier his personality up front (fixed for the battle)
        let ids: Vec<u32> = self.units.iter().filter(|u| u.team == team).map(|u| u.id).collect();
        for &id in &ids {
            self.rabble_trait_of(team, id);
        }
        let alive = ids.len() as i32;
        let start = (p.team(team, "infantry") + p.team(team, "cavalry") + p.team(team, "artillery")).max(1);
        let losses = (100 - alive * 100 / start).clamp(0, 100);
        loop {
            let pending: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team && self.rabble_state(team, self.units[i].id) != DONE).collect();
            if pending.is_empty() {
                return false;
            }
            let i = pending[super::ai_rand_below(pending.len())];
            let id = self.units[i].id;
            let moved = self.rabble_state(team, id) == MOVED;
            let tr = self.rabble_trait_of(team, id);
            let plans = self.rabble_plans(p, i, tr, moved, losses);
            self.rabble_set_state(team, id, DONE);
            let total: u32 = plans.iter().map(|x| x.1).sum();
            if total == 0 {
                continue;
            }
            let mut r = super::ai_rand_below(total as usize) as u32;
            let mut pick = plans[0].0;
            for &(pl, w) in &plans {
                if r < w {
                    pick = pl;
                    break;
                }
                r -= w;
            }
            if plans.len() > 1 {
                let opts: Vec<String> = plans.iter().map(|(pl, w)| format!("{pl:?} {w}")).collect();
                self.ai_note(|| format!("rabble #{id} ({}) entropy vote [{}] -> {pick:?}", TRAIT_NAMES[tr as usize], opts.join(", ")));
            }
            if self.rabble_do(p, i, pick) {
                let is_move = matches!(pick, Plan::Advance | Plan::Charge | Plan::Wander | Plan::FallBack);
                if is_move && !moved && pick != Plan::FallBack {
                    self.rabble_set_state(team, id, MOVED); // may still fire this turn
                }
                return true;
            }
        }
    }

    /// The soldier's candidate plans this turn with their weights (personality + situation).
    fn rabble_plans(&self, p: &Params, i: usize, tr: u8, moved: bool, losses: i32) -> Vec<(Plan, u32)> {
        let u = &self.units[i];
        let team = u.team;
        let gun = u.kind == Kind::Artillery;
        let can_fire = self.can_attack(p, i);
        let targets = can_fire && !self.targets(p, i).is_empty();
        let can_move = !gun || u.attacks == 0;
        let can_move = can_move && !moved && self.travel_left(p, i) > 0;
        let blind_ok = gun && can_fire && self.fogged && self.ai_blind_target(p, i, BlindFire::RandomBackTwo).is_some();
        let ub = self.ai_blk(i);
        let near = |reach: i32, foot_only: bool| {
            self.units
                .iter()
                .filter(|v| v.team != team && (!foot_only || v.kind != Kind::Artillery))
                .filter(|v| {
                    let b = self.block_of(v.x, v.y);
                    (b.0 - ub.0).abs().max((b.1 - ub.1).abs()) <= reach
                })
                .count() as u32
        };
        let foes_close = near(1, true);
        let friends_close = self
            .units
            .iter()
            .filter(|v| v.team == team && v.id != u.id && {
                let b = self.block_of(v.x, v.y);
                (b.0 - ub.0).abs().max((b.1 - ub.1).abs()) <= 1
            })
            .count() as u32;
        let mut v: Vec<(Plan, u32)> = vec![];
        let mut add = |pl: Plan, w: u32, ok: bool| {
            if ok && w > 0 {
                v.push((pl, w));
            }
        };
        if moved {
            // after a move: shoot or not
            match tr {
                RECKLESS => add(Plan::FireAny, 9, targets),
                SMART => add(Plan::FireWeak, 9, targets),
                COWARD => add(Plan::FireAny, 4, targets),
                _ => add(Plan::FireAny, 3, targets),
            }
            add(Plan::Hold, if tr == RECKLESS || tr == SMART { 1 } else { 3 }, true);
            return v;
        }
        match tr {
            RECKLESS => {
                add(Plan::FireAny, 6, targets);
                add(Plan::Charge, if gun { 1 } else { 3 }, can_move && (targets || foes_close == 0));
                add(Plan::Blind, 4, blind_ok && !targets);
                add(Plan::Advance, 5, can_move && !targets);
                add(Plan::Wander, 1, can_move);
            }
            COWARD => {
                let scared = foes_close > 0 || losses >= 30;
                add(Plan::FallBack, if scared { 6 + losses as u32 / 10 } else { 0 }, can_move);
                add(Plan::FireAny, if scared { 2 } else { 4 }, targets);
                add(Plan::Blind, 2, blind_ok && !targets);
                add(Plan::Hold, 3, true);
                add(Plan::Advance, if scared { 0 } else { 1 }, can_move && !targets);
            }
            CLUELESS => {
                add(Plan::Wander, 4, can_move);
                add(Plan::Hold, 3, true);
                add(Plan::FireAny, 2, targets);
                add(Plan::Blind, 3, blind_ok); // even with the enemy in plain sight
                add(Plan::Advance, 1, can_move);
                add(Plan::FallBack, 1, can_move);
            }
            _ => {
                // SMART: attack when it pays, run when it does not
                let outnumbered = foes_close >= friends_close + 2;
                let gun_pinned = gun && near(1, true) > 0; // guns cannot fire at the next block
                if (outnumbered || gun_pinned) && can_move {
                    add(Plan::FallBack, 6, true);
                    add(Plan::FireWeak, 2, targets);
                } else if targets {
                    add(Plan::FireWeak, 9, true);
                    add(Plan::FallBack, 1, can_move && losses >= 50);
                } else if gun {
                    add(Plan::Blind, 6, blind_ok);
                    add(Plan::Advance, 1, can_move);
                    add(Plan::Hold, 1, true);
                } else {
                    add(Plan::Advance, 6, can_move);
                    add(Plan::Hold, 1, true);
                }
            }
        }
        if v.is_empty() {
            v.push((Plan::Hold, 1));
        }
        v
    }

    /// Carry out one soldier's chosen plan. Returns true when something happened.
    fn rabble_do(&mut self, p: &Params, i: usize, plan: Plan) -> bool {
        let team = self.active;
        let id = self.units[i].id;
        let foes: Vec<(i32, i32)> = self.units.iter().filter(|v| v.team != team).map(|v| (v.x, v.y)).collect();
        let dist = |pos: (i32, i32)| foes.iter().map(|f| (f.0 - pos.0).abs().max((f.1 - pos.1).abs())).min().unwrap_or(0);
        let here = (self.units[i].x, self.units[i].y);
        match plan {
            Plan::Hold => false,
            Plan::FireAny | Plan::FireWeak => {
                let tg = self.targets(p, i);
                if tg.is_empty() {
                    return false;
                }
                let j = if plan == Plan::FireWeak {
                    *tg.iter().min_by_key(|&&j| (self.units[j].hp, self.units[j].id)).unwrap()
                } else {
                    tg[super::ai_rand_below(tg.len())]
                };
                let tid = self.units[j].id;
                self.do_attack(p, id, tid).is_ok()
            }
            Plan::Blind => match self.ai_blind_target(p, i, BlindFire::RandomBackTwo) {
                Some(blk) => {
                    self.ai_note(|| format!("rabble gun #{id} fires blind at block {blk:?}"));
                    self.do_blind_fire(p, &[id], blk).is_ok()
                }
                None => false,
            },
            Plan::Advance | Plan::Charge | Plan::Wander | Plan::FallBack => {
                let dests = self.ai_dests(p, i);
                if dests.is_empty() {
                    return false;
                }
                let back = |y: i32| if team == 1 { -y } else { y };
                let pos = match plan {
                    Plan::Wander => dests[super::ai_rand_below(dests.len())].2,
                    Plan::Charge => {
                        if foes.is_empty() {
                            return false;
                        }
                        match dests.iter().map(|d| d.2).min_by_key(|&q| dist(q)) {
                            Some(q) => q,
                            None => return false,
                        }
                    }
                    Plan::Advance => {
                        let cur = self.ai_gap(p, i, self.ai_blk(i));
                        let closer: Vec<(i32, i32)> = dests.iter().filter(|d| self.ai_gap(p, i, d.0) < cur).map(|d| d.2).collect();
                        if !closer.is_empty() {
                            closer[super::ai_rand_below(closer.len())]
                        } else {
                            // nothing in sight: push toward the enemy edge
                            let fwd: Vec<(i32, i32)> = dests.iter().map(|d| d.2).filter(|q| back(q.1) < back(here.1)).collect();
                            if fwd.is_empty() {
                                return false;
                            }
                            fwd[super::ai_rand_below(fwd.len())]
                        }
                    }
                    _ => {
                        let score = |q: (i32, i32)| dist(q) * 4 + back(q.1);
                        let best = match dests.iter().map(|d| d.2).max_by_key(|&q| score(q)) {
                            Some(q) => q,
                            None => return false,
                        };
                        if score(best) <= score(here) {
                            return false;
                        }
                        self.ai_note(|| format!("rabble #{id} falls back"));
                        best
                    }
                };
                if pos == here {
                    return false;
                }
                self.do_move(p, id, pos.0, pos.1).is_ok()
            }
        }
    }
}
