//! Style 14 "Strategist": Marshal's situation calculators and plan generators plus evasive plans
//! of its own, but instead of an equal-odds vote it plays every candidate plan forward and lets
//! hardware entropy vote only among the plans that come out almost equal, so it stays strong
//! without becoming a formula an opponent can learn.
//!
//! Every plan of a decision is tried in the same few guessed worlds (`World`): a copy of what this
//! side sees, with the enemies it knows must still be out there placed where its memory suspects
//! them, and the enemy played by a script drawn from its belief about who it is fighting. Both
//! sides then act under fog. The enemy's real hidden units, reserve and memory are removed from
//! the copies first (`st_forget`), so Strategist cannot cheat through the fog.
use super::super::*;
use super::MxStep;

/// Guessed worlds per decision; every candidate plan is played once in each.
const WORLDS: usize = 3;
/// Most Marshal-style candidate plans weighed per decision (evasive plans come on top).
pub(crate) const MAX_PLANS: usize = 6;
/// Plans scoring within this much of the best go to the entropy vote (a full-strength
/// infantry unit is worth about 5.5).
const NEAR_EQUAL: f32 = 0.6;
/// Weight of position: strength each side stands to lose to the threats around it.
const POSITION: f32 = 0.05;
/// Ids for enemies placed by guesswork, only ever in the copies.
const GUESS_ID: u32 = 60_000;

/// Scripts the enemy may be playing, with the belief held before anything was observed.
const MODELS: [(i32, f32); 10] = [(11, 0.28), (10, 0.12), (7, 0.1), (5, 0.1), (13, 0.1), (2, 0.08), (3, 0.08), (1, 0.06), (12, 0.04), (6, 0.04)];

/// What a turn looked like from our side: enemies in sight, their most advanced row, our
/// health, gun shots heard.
type Feat = [f32; 4];
/// Difference in each `Feat` entry that counts as clearly different.
const FEAT_SCALE: Feat = [2.0, 1.0, 8.0, 2.0];

thread_local! {
    /// True while a rollout is running: Strategist then plays as plain Marshal (no nested search).
    static IN_ROLLOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn in_rollout() -> bool {
    IN_ROLLOUT.with(|c| c.get())
}

/// What Strategist carries from turn to turn.
#[derive(Clone, Default, Debug)]
pub(crate) struct StState {
    turn: u32,
    /// Decisions searched this turn.
    searches: u32,
    /// Chance of each script in `MODELS` being the enemy's.
    belief: Vec<f32>,
    /// What each script was expected to do in answer to this turn's plans.
    pred: Vec<(usize, Feat)>,
    pred_turn: u32,
    /// Infantry kept in reserve as a second wave (ids), until called in.
    wave: Vec<u32>,
    /// Lane the called wave enters by: the one whose enemy guns fell silent.
    wave_lane: Option<i32>,
}

struct World {
    b: Battle,
    q: Params,
    model: usize,
    base: f32,
}

/// What a unit is worth: offense, defense and staying power, weighted by arm.
fn worth(p: &Params, u: &Unit) -> f32 {
    let (mhp, off, def) = Battle::stats(p, u.team, u.kind);
    let arm = match u.kind {
        Kind::Artillery => 1.6,
        Kind::Cavalry => 1.25,
        Kind::Infantry => 1.0,
    };
    arm * ((off + u.off_mod).max(1) as f32 + 0.5 * (def + u.def_mod).max(0) as f32 + 0.15 * mhp.max(1) as f32)
}

/// Side strength: what every unit is worth, scaled by health left.
fn side_power(b: &Battle, p: &Params, team: u8) -> f32 {
    b.units
        .iter()
        .chain(b.reserve.iter())
        .filter(|u| u.team == team)
        .map(|u| worth(p, u) * (0.35 + 0.65 * u.hp.max(0) as f32 / Battle::stats(p, u.team, u.kind).0.max(1) as f32))
        .sum()
}

impl Battle {
    /// Is `team` played by Strategist (and not inside one of its own rollouts)?
    pub(crate) fn is_strategist(&self, p: &Params, team: u8) -> bool {
        p.team(team, "ai") != 0 && p.team(team, "ai_style") == 14 && !in_rollout()
    }

    /// Before the first action of the turn: learn from what the enemy just did.
    pub(crate) fn st_new_turn(&mut self, p: &Params) {
        let a = (self.active - 1) as usize;
        if self.st[a].turn != self.turn {
            self.st_observe(p);
            self.st_wave_call(p);
            self.st[a].turn = self.turn;
            self.st[a].searches = 0;
            self.st[a].pred.clear();
        }
    }

    pub(crate) fn st_set_wave(&mut self, team: u8, wave: Vec<u32>) {
        let s = &mut self.st[(team - 1) as usize];
        s.wave = wave;
        s.wave_lane = None;
    }

    /// Is reserve unit `id` part of a second wave that has not been called yet?
    pub(crate) fn st_waits(&self, id: u32) -> bool {
        self.st.iter().any(|s| s.wave.contains(&id))
    }

    /// Entry bonus of lane `col` for the active team (worth two men less crowding).
    pub(crate) fn st_wave_pull(&self, col: i32) -> f32 {
        if self.st[(self.active - 1) as usize].wave_lane == Some(col) { 2.0 } else { 0.0 }
    }

    /// Call the second wave in when it has a reason to come: the enemy guns of a lane went a
    /// whole turn without a shot while our men stood in their reach, the front line is thin, the
    /// enemy is at our deployment rows, or time runs out.
    fn st_wave_call(&mut self, p: &Params) {
        let team = self.active;
        let a = (team - 1) as usize;
        let n = self.st[a].wave.len();
        if n == 0 || self.turn < 2 {
            return;
        }
        let quiet: Vec<i32> = self.mem[a].lanes.iter().enumerate().filter(|(_, l)| l.quiet > 0 || l.silent).map(|(c, _)| c as i32).collect();
        let front = self.units.iter().filter(|u| u.team == team && u.kind != Kind::Artillery).count();
        let at_the_gates = self.units.iter().any(|u| u.team != team && u.kind != Kind::Artillery && self.row_of(team, u.y) <= 2);
        let why = if !quiet.is_empty() {
            "a lane fell silent"
        } else if front <= n + 2 {
            "the front line is thin"
        } else if at_the_gates {
            "the enemy is at our rows"
        } else if self.turn >= 7 || self.mx_food_urgent(p, team).is_some() {
            "time to commit"
        } else {
            return;
        };
        let lane = (!quiet.is_empty()).then(|| quiet[ai_rand_below(quiet.len())]);
        self.st[a].wave.clear();
        self.st[a].wave_lane = lane;
        let by = lane.map(|c| format!(", by lane {c}")).unwrap_or_default();
        self.ai_note(|| format!("second wave called in: {n} infantry ({why}{by})"));
    }

    /// Score each candidate (a list of steps) by rollout and pick by entropy among those almost
    /// as good as the best; returns its index and a note for the log.
    pub(crate) fn st_pick(&mut self, p: &Params, plans: &[Vec<MxStep>]) -> (usize, String) {
        let a = (self.active - 1) as usize;
        let votes = super::votes_get();
        IN_ROLLOUT.with(|x| x.set(true));
        let mut score = vec![0.0f32; plans.len()];
        let mut feats: Vec<Vec<(usize, Feat)>> = vec![vec![]; plans.len()];
        for _ in 0..WORLDS {
            let w = self.st_world(p, None);
            for (k, steps) in plans.iter().enumerate() {
                super::votes_set(votes.clone());
                let (s, f) = self.st_play(p, &w, steps);
                score[k] += s / WORLDS as f32;
                feats[k].push((w.model, f));
            }
        }
        let near = near_equal(&score);
        let pick = near[ai_rand_below(near.len())];
        if self.st[a].searches == 0 {
            // once a turn, see how every script would answer, to compare with what really comes
            for k in 0..MODELS.len() {
                if !feats[pick].iter().any(|f| f.0 == k) {
                    let w = self.st_world(p, Some(k));
                    super::votes_set(votes.clone());
                    let (_, f) = self.st_play(p, &w, &plans[pick]);
                    feats[pick].push((k, f));
                }
            }
        }
        IN_ROLLOUT.with(|x| x.set(false));
        super::votes_set(votes);
        let s = &mut self.st[a];
        s.pred.append(&mut feats[pick]);
        s.pred_turn = self.turn;
        s.searches += 1;
        let list: Vec<String> = score.iter().map(|s| format!("{s:+.1}")).collect();
        let how = if near.len() > 1 { format!("entropy vote among {} near-equal plans", near.len()) } else { "clear best".into() };
        (pick, format!("{how}, scores {}", list.join(" ")))
    }

    /// Enemy units `team` knows must still exist but cannot see: [inf, cav, art].
    fn st_hidden(&self, p: &Params, team: u8) -> [i32; 3] {
        let foe = 3 - team;
        let k = &self.mem[(team - 1) as usize].kills;
        let vis = |kd: Kind| self.units.iter().filter(|u| u.team == foe && u.kind == kd).count() as i32;
        [
            (p.team(foe, "infantry") - k[0] - vis(Kind::Infantry)).max(0),
            (p.team(foe, "cavalry") - k[1] - vis(Kind::Cavalry)).max(0),
            (p.team(foe, "artillery") - k[2] - vis(Kind::Artillery)).max(0),
        ]
    }

    /// Put one guess of the hidden enemies on the field, drawn from memory only.
    fn st_guess_hidden(&mut self, p: &Params, team: u8) {
        let foe = 3 - team;
        let t = (team - 1) as usize;
        let hid = self.st_hidden(p, team);
        let lanes = (self.cols / self.bw).max(1);
        let rows = self.rows / self.bh;
        let mut unseen: Vec<(i32, i32)> = vec![];
        for c in 0..lanes {
            for r in 0..rows {
                if !self.block_seen(p, team, (c, r)) {
                    unseen.push((c, r));
                }
            }
        }
        let mut id = GUESS_ID;
        for (kd, n) in [(Kind::Artillery, hid[2]), (Kind::Cavalry, hid[1]), (Kind::Infantry, hid[0])] {
            for _ in 0..n {
                let w: Vec<f32> = unseen
                    .iter()
                    .map(|&b| {
                        let er = self.enemy_row(team, b.1);
                        let mut w = match (kd, er) {
                            (Kind::Artillery, 1 | 2) => 0.5,
                            (Kind::Artillery, 3) => 0.1,
                            (Kind::Artillery, _) => 0.005,
                            (_, 1..=3) => 0.4,
                            (_, 4) => 0.2,
                            _ => 0.04,
                        };
                        if kd == Kind::Artillery {
                            if self.lane_silent(team, b.0) {
                                w *= 0.1;
                            }
                            if let Some((g, row)) = self.mem[t].suspected(b.0, self.turn) {
                                if (row - b.1).abs() <= 1 {
                                    w += g;
                                }
                            }
                        }
                        for s in self.mem[t].seen.iter().filter(|s| s.kind == kd) {
                            let age = self.turn.saturating_sub(s.turn);
                            let d = (s.block.0 - b.0).abs().max((s.block.1 - b.1).abs());
                            if age <= 3 && d <= 1 {
                                w += if d == 0 { 1.0 } else { 0.4 } / (1.0 + age as f32);
                            }
                        }
                        let crowd = self.units.iter().filter(|u| u.team == foe && self.block_of(u.x, u.y) == b).count() as f32;
                        w / (1.0 + crowd)
                    })
                    .collect();
                let tot: f32 = w.iter().sum();
                'tries: for _ in 0..6 {
                    let mut r = rand01() * tot;
                    let mut k = 0;
                    while k + 1 < w.len() && r > w[k] {
                        r -= w[k];
                        k += 1;
                    }
                    let Some(&b) = unseen.get(k) else { break };
                    for y in b.1 * self.bh..(b.1 + 1) * self.bh {
                        for x in b.0 * self.bw..(b.0 + 1) * self.bw {
                            if self.fits(kd, x, y, u32::MAX) {
                                let hp = (Self::stats(p, foe, kd).0 + self.nat[(foe - 1) as usize].hp).max(1);
                                let ammo = Self::pouch(p, kd);
                                self.units.push(Unit { id, team: foe, kind: kd, hp, x, y, traveled: 0, attacks: 0, spent: 0, off_mod: 0, def_mod: 0, acc_mod: 0, ammo });
                                id += 1;
                                break 'tries;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Remove what this side cannot know about the enemy from a copy.
    fn st_forget(&mut self, p: &Params, team: u8) {
        let foe = 3 - team;
        let f = (foe - 1) as usize;
        self.log.clear();
        self.explain = false;
        self.record = false;
        self.acts.clear();
        self.mx_queue = [vec![], vec![]];
        let own = (team - 1) as usize;
        let (wave, wave_lane) = (std::mem::take(&mut self.st[own].wave), self.st[own].wave_lane);
        self.st = Default::default();
        self.st[own].wave = wave; // our own plan: the imagined battle must not send it in early
        self.st[own].wave_lane = wave_lane;
        self.mx_master[f] = 0;
        self.gl[f] = Default::default();
        self.rabble_trait.retain(|r| r.0 == team);
        self.rabble_mood.retain(|r| r.0 == team);
        if !Self::fog_on(p) {
            return;
        }
        self.reserve.retain(|u| u.team == team);
        self.auto_reinforce[f] = false;
        self.last_contact[f] = None;
        let ids: Vec<u32> = self.units.iter().map(|u| u.id).collect();
        self.ranging.retain(|r| ids.contains(&r.0));
        // the enemy knows how many of ours fell, nothing more is assumed
        let mut kills = [0; 3];
        for (k, (name, kd)) in [("infantry", Kind::Infantry), ("cavalry", Kind::Cavalry), ("artillery", Kind::Artillery)].into_iter().enumerate() {
            let left = self.units.iter().chain(self.reserve.iter()).filter(|u| u.team == team && u.kind == kd).count() as i32;
            kills[k] = (p.team(team, name) - left).max(0);
        }
        self.mem[f] = Default::default();
        self.mem[f].kills = kills;
    }

    /// One guess of the real battle: hidden enemies placed from memory, the enemy script drawn
    /// from the belief (or `model`).
    fn st_world(&self, p: &Params, model: Option<usize>) -> World {
        let team = self.active;
        let foe = 3 - team;
        let mut b = self.clone();
        b.st_forget(p, team);
        if Self::fog_on(p) {
            b.st_guess_hidden(p, team);
            b.fogged = false;
        }
        let model = model.unwrap_or_else(|| {
            let w = &self.st[(team - 1) as usize].belief;
            let mut r = ai_rand01();
            for k in 0..MODELS.len() {
                r -= w.get(k).copied().unwrap_or(MODELS[k].1);
                if r <= 0.0 {
                    return k;
                }
            }
            0
        });
        let mut q = p.clone();
        q.set(&format!("t{foe}_ai"), 1.0);
        q.set(&format!("t{foe}_ai_style"), MODELS[model].0 as f32);
        q.set(&format!("t{team}_ai_style"), 11.0);
        let base = b.st_value(p, team);
        World { b, q, model, base }
    }

    /// Material balance plus position: strength about to be lost to the threats on each side.
    /// Units the other side cannot see count for less (only a blind shot can hit them).
    fn st_value(&self, p: &Params, team: u8) -> f32 {
        let mut v = side_power(self, p, team) - side_power(self, p, 3 - team);
        for i in 0..self.units.len() {
            let u = &self.units[i];
            let r = (self.ai_threat(p, u.team, u.kind, self.ai_blk(i)) / u.hp.max(1) as f32).min(1.0);
            let seen = if self.sees(p, 3 - u.team, u) { 1.0 } else { 0.3 };
            v += if u.team == team { -POSITION } else { POSITION } * worth(p, u) * r * seen;
        }
        v
    }

    fn st_feat(&self, p: &Params, team: u8) -> Feat {
        let mut f = [0.0; 4];
        for u in &self.units {
            if u.team == team {
                f[2] += u.hp.max(0) as f32;
            } else if self.sees(p, team, u) {
                f[0] += 1.0;
                f[1] = f32::max(f[1], self.enemy_row(team, self.block_of(u.x, u.y).1) as f32);
            }
        }
        f[2] += self.reserve.iter().filter(|u| u.team == team).map(|u| u.hp.max(0) as f32).sum::<f32>();
        f[3] = self.mem[(team - 1) as usize].foe_powder_spent as f32 / Self::powder_cost(p, Kind::Artillery).max(1) as f32;
        f
    }

    /// Compare what the enemy just did with what each script was expected to do.
    fn st_observe(&mut self, p: &Params) {
        let team = self.active;
        let a = (team - 1) as usize;
        if self.st[a].belief.is_empty() {
            self.st[a].belief = MODELS.iter().map(|m| m.1).collect();
        }
        if self.st[a].pred.is_empty() || self.st[a].pred_turn + 1 != self.turn {
            return;
        }
        let now = self.st_feat(p, team);
        let s = &mut self.st[a];
        for k in 0..MODELS.len() {
            let l: Vec<f32> = s
                .pred
                .iter()
                .filter(|x| x.0 == k)
                .map(|x| (-0.5 * (0..4).map(|i| ((x.1[i] - now[i]) / FEAT_SCALE[i]).powi(2)).sum::<f32>()).exp())
                .collect();
            if !l.is_empty() {
                s.belief[k] *= l.iter().sum::<f32>() / l.len() as f32 + 0.05;
            }
        }
        let tot: f32 = s.belief.iter().sum();
        for (k, w) in s.belief.iter_mut().enumerate() {
            *w = 0.95 * *w / tot + 0.05 * MODELS[k].1; // never fully certain
        }
        s.pred.clear();
        let top = (0..MODELS.len()).max_by(|&x, &y| s.belief[x].partial_cmp(&s.belief[y]).unwrap()).unwrap_or(0);
        let pct = s.belief[top] * 100.0;
        self.ai_note(|| format!("enemy plays most like {} ({pct:.0}% sure)", ai_style_name(MODELS[top].0)));
    }

    /// Evasive openings: whole groups moved out of danger instead of forward.
    pub(crate) fn st_evasions(&self, p: &Params) -> Vec<(String, Vec<MxStep>)> {
        let team = self.active;
        let t = (team - 1) as usize;
        let fog = p.i("fog_range").max(0);
        let back = |y: i32| if team == 1 { -y } else { y };
        let foe_guns = p.team(3 - team, "artillery") > self.mem[t].kills[2];
        let danger = |b: &Self, i: usize, blk: (i32, i32)| -> f32 {
            let u = &b.units[i];
            let mut d = b.mx_total_danger(p, team, u.kind, blk) / u.hp.max(1) as f32;
            if u.kind == Kind::Artillery && foe_guns {
                // a gun in sight of enemy foot or horse is about to be shelled
                let spotted = b.units.iter().any(|v| v.team != team && v.kind != Kind::Artillery && {
                    let vb = b.block_of(v.x, v.y);
                    (vb.0 - blk.0).abs().max((vb.1 - blk.1).abs()) <= fog
                });
                d += if spotted { 0.8 } else { 0.0 };
            }
            d
        };
        let mut out: Vec<(String, Vec<MxStep>)> = vec![];
        for (name, scope) in [("Fall back out of reach", 0), ("Sidestep the threatened lanes", 1), ("Save the wounded", 2), ("Hide the guns", 3)] {
            let mut b = self.clone();
            b.explain = false;
            b.record = false;
            let mut ids: Vec<(f32, u32)> = (0..b.units.len())
                .filter(|&i| {
                    let u = &b.units[i];
                    let full = Self::stats(p, team, u.kind).0.max(1) as f32;
                    u.team == team
                        && b.travel_left(p, i) > 0
                        && match scope {
                            2 => u.hp as f32 <= 0.6 * full,
                            3 => u.kind == Kind::Artillery,
                            _ => u.kind != Kind::Artillery,
                        }
                })
                .map(|i| (danger(&b, i, b.ai_blk(i)), b.units[i].id))
                .filter(|x| x.0 >= 0.35)
                .collect();
            ids.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut steps = vec![];
            for (now, id) in ids {
                let Some(i) = b.idx(id) else { continue };
                let here = b.ai_blk(i);
                let opts: Vec<(f32, (i32, i32))> = b
                    .ai_dests(p, i)
                    .into_iter()
                    .filter(|&(db, _, _)| match scope {
                        0 => back(db.1) > back(here.1),
                        1 => db.0 != here.0,
                        _ => true,
                    })
                    .filter(|&(db, _, _)| b.units.iter().filter(|u| u.team == team && b.block_of(u.x, u.y) == db).count() < 3)
                    .map(|(db, _, pos)| (danger(&b, i, db), pos))
                    .filter(|x| x.0 <= 0.6 * now)
                    .collect();
                let Some(best) = opts.iter().map(|o| o.0).reduce(f32::min) else { continue };
                let top: Vec<(i32, i32)> = opts.iter().filter(|o| o.0 <= best + 0.1).map(|o| o.1).collect();
                let (x, y) = top[ai_rand_below(top.len())];
                if b.do_move(p, id, x, y).is_ok() {
                    steps.push(MxStep::Move(id, x, y));
                }
            }
            if !steps.is_empty() && !out.iter().any(|o| o.1 == steps) {
                out.push((name.to_string(), steps));
            }
        }
        out
    }

    /// Play `steps` in a guessed world, let Marshal finish the turn, then the enemy answers.
    fn st_play(&self, p: &Params, w: &World, steps: &[MxStep]) -> (f32, Feat) {
        let team = self.active;
        let q = &w.q;
        let mut b = w.b.clone();
        b.mx_queue[(team - 1) as usize] = steps.to_vec();
        let mut done = 0;
        while b.winner.is_none() && done < steps.len() && b.fogged_ai(q, |v| v.mx_step_queued(q)) {
            done += 1;
        }
        let play_on = |b: &mut Self| {
            let mut guard = 0;
            while b.winner.is_none() && guard < 60 && b.ai_step(q) {
                guard += 1;
            }
        };
        play_on(&mut b);
        if b.winner.is_none() {
            b.end_turn(q);
            play_on(&mut b);
        }
        let mut s = b.st_value(p, team) - w.base;
        if b.winner == Some(3 - team) {
            s -= 200.0;
        } else if b.winner == Some(team) {
            s += 60.0;
        }
        (s, b.st_feat(p, team))
    }
}

/// Indices of the scores close enough to the best to be decided by vote.
fn near_equal(score: &[f32]) -> Vec<usize> {
    let best = score.iter().copied().fold(f32::MIN, f32::max);
    (0..score.len()).filter(|&k| score[k] >= best - NEAR_EQUAL).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strategist (team 1) against Marshal a few turns in, under fog.
    fn midgame(seed: u64) -> (Params, Battle) {
        let mut p = Params::defaults();
        for t in [1, 2] {
            p.set(&format!("t{t}_ai"), 1.0);
            p.set(&format!("t{t}_ai_style"), 11.0);
        }
        seed_rng(seed);
        let mut b = Battle::new(&p);
        for _ in 0..4 {
            b.ai_turn(&p);
        }
        p.set("t1_ai_style", 14.0);
        assert!(b.winner.is_none() && b.active == 1);
        (p, b)
    }

    #[test]
    fn only_near_equal_plans_reach_the_vote() {
        assert_eq!(near_equal(&[1.0, 5.0, 4.6, 4.3]), vec![1, 2]);
        assert_eq!(near_equal(&[-3.0]), vec![0]);
    }

    #[test]
    fn guessed_worlds_hold_no_real_hidden_enemy_information() {
        let (p, b) = midgame(5);
        let v = b.fog_view(&p, 1);
        let hidden: i32 = v.st_hidden(&p, 1).iter().sum();
        assert!(hidden > 0, "the test needs enemies out of sight");
        let visible: Vec<u32> = v.units.iter().filter(|u| u.team == 2).map(|u| u.id).collect();
        for _ in 0..5 {
            let w = v.st_world(&p, None).b;
            assert!(w.units.iter().filter(|u| u.team == 2).all(|u| visible.contains(&u.id) || u.id >= GUESS_ID));
            assert!(w.units.iter().any(|u| u.id >= GUESS_ID), "unseen enemies are guessed at");
            assert!(w.reserve.iter().all(|u| u.team == 1));
            assert!(w.mem[1].seen.is_empty() && w.mem[1].hits.is_empty());
        }
    }

    #[test]
    fn searching_does_not_touch_the_battle_or_the_gun_votes() {
        let (p, b) = midgame(7);
        let mut v = b.fog_view(&p, 1);
        let before = format!("{:?}{:?}{:?}", v.units, v.powder, v.log);
        super::super::votes_set(vec![((1, 3, v.turn), true)]);
        v.st_pick(&p, &[vec![], vec![]]);
        assert_eq!(before, format!("{:?}{:?}{:?}", v.units, v.powder, v.log));
        assert_eq!(super::super::votes_get(), vec![((1, 3, v.turn), true)]);
        assert!(!in_rollout());
    }

    #[test]
    fn evasive_plans_move_units_into_less_danger() {
        let mut found = 0;
        for seed in 1..12 {
            let (p, b) = midgame(seed);
            let v = b.fog_view(&p, 1);
            for (_, steps) in v.st_evasions(&p) {
                for s in &steps {
                    let MxStep::Move(id, x, y) = s else { panic!("evasions only move: {s:?}") };
                    let i = v.idx(*id).unwrap();
                    if v.units[i].kind != Kind::Artillery {
                        let d = |blk| v.mx_total_danger(&p, 1, v.units[i].kind, blk);
                        assert!(d(v.block_of(*x, *y)) < d(v.ai_blk(i)));
                    }
                    found += 1;
                }
            }
        }
        assert!(found > 0, "no evasive move in any test position");
    }

    #[test]
    fn second_wave_waits_in_reserve_until_a_lane_falls_silent() {
        let (mut p, _) = midgame(1);
        p.set("t1_ai_style", 11.0);
        p.set("t2_ai_style", 14.0);
        let mut b = loop {
            let mut b = Battle::new(&p);
            b.begin_deployment();
            b.auto_place(&p, 1).unwrap();
            b.auto_place(&p, 2).unwrap();
            if b.st[1].wave.len() >= 5 {
                b.finish_deployment(&p).unwrap();
                break b;
            }
        };
        b.auto_reinforce = [true, true];
        let wave = b.st[1].wave.clone();
        b.ai_turn(&p);
        b.ai_turn(&p); // team 2's first turn: everyone else marches in
        let waiting: Vec<u32> = b.reserve.iter().filter(|u| u.team == 2 && u.kind == Kind::Infantry).map(|u| u.id).collect();
        assert!(wave.iter().all(|id| waiting.contains(id)), "{wave:?} must still wait, reserve {waiting:?}");
        b.turn = 3;
        b.active = 2;
        for l in b.mem[1].lanes.iter_mut() {
            (l.quiet, l.silent) = (0, false);
        }
        b.mem[1].lanes[2].quiet = 1;
        b.st_wave_call(&p);
        assert!(b.st[1].wave.is_empty());
        assert_eq!(b.st[1].wave_lane, Some(2));
        assert!(b.st_wave_pull(2) > 0.0 && b.st_wave_pull(0) == 0.0);
    }

    #[test]
    fn belief_shifts_to_the_script_that_predicted_the_enemy() {
        let (p, b) = midgame(9);
        let mut v = b.fog_view(&p, 1);
        let now = v.st_feat(&p, 1);
        let far = [now[0] + 9.0, now[1] + 5.0, now[2] - 40.0, now[3] + 9.0];
        v.st[0].pred = (0..MODELS.len()).map(|k| (k, if k == 4 { now } else { far })).collect();
        v.st[0].pred_turn = v.turn - 1;
        v.st_observe(&p);
        assert!(v.st[0].belief[4] > 0.6, "{:?}", v.st[0].belief);
        assert!((v.st[0].belief.iter().sum::<f32>() - 1.0).abs() < 1e-3);
    }
}
