//! Style 11 "Marshal": a planning AI built on exact expected values of the sim's own rules.
//!
//! Each call re-plans from the current state (results are random, so the plan is redone after
//! every action) and takes one action:
//!
//! 1. **Manoeuvre first.** Units may fire after moving but not move after firing, so every unit
//!    that can still travel is scored at its current block and at every reachable block; the
//!    single biggest improvement is played. A block's score weighs:
//!    - the best shot available from it this turn (only as much as the leadership pool allows),
//!    - how far it is from a firing position next turn (scaled by the current posture),
//!    - the damage the enemy can expect to deal there on its next turn (each enemy that can reach
//!      it, limited by the enemy's leadership pool, shared by the soldiers in that block),
//!    - arm-specific doctrine: guns want open straight lanes, a screen in front and no enemy foot
//!      or horse next to them; infantry screens the guns; cavalry hunts guns.
//! 2. **Then concentrate fire.** For every enemy block, the shooters able to reach it are ranked
//!    and every group size is valued with the real volley bonus, accuracy spread, falloff,
//!    defense, powder and overkill. The group with the best value (per leadership point when the
//!    pool is short) fires as one coordinated volley.
//!
//! Posture comes from the balance of forces: ahead = press, behind with more guns = let the guns
//! work, and pressure rises as the turn limit approaches so a winning side does not settle for a
//! draw.
use super::super::*;
use super::traits::AI_TRAITS;
use std::collections::HashMap;

/// Plans Marshal weighs every turn: its own scorer (-1) and every other script (style ids).
const PLANS: [i32; 8] = [-1, 1, 2, 3, 5, 6, 7, 10];
/// Simulated futures per plan (the same random draws are used for every plan).
const ROLLOUTS: u64 = 2;
/// Material bonus (per rollout) for keeping last turn's plan, against flip-flopping.
const STICK: f32 = 4.0;

/// What a unit is worth to its side: offense, defense and staying power, weighted by arm.
fn unit_value(p: &Params, u: &Unit) -> f32 {
    let (mhp, off, def) = Battle::stats(p, u.team, u.kind);
    let arm = match u.kind {
        Kind::Artillery => 1.6,
        Kind::Cavalry => 1.25,
        Kind::Infantry => 1.0,
    };
    arm * ((off + u.off_mod).max(1) as f32 + 0.5 * (def + u.def_mod).max(0) as f32 + 0.15 * mhp.max(1) as f32)
}

fn bdist(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
}

thread_local! {
    /// Tuning multipliers [aggression, caution, gap pull, fire share] (tests search over them).
    /// Tests: model every opponent as Aggressor, as if its script were unknown (like a human).
    pub(crate) static MX_BLIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static MX_W: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([1.0, 1.0, 1.0, 1.0]) };
}

/// Shared per-call context.
struct Ctx {
    team: u8,
    pool: i32,
    /// share of a shot each ready unit can count on (leadership pool / units able to fire)
    shot_share: f32,
    /// enemy attacks per enemy unit next turn (their leadership pool / their units, max 1)
    enemy_scale: f32,
    /// 0.4 (hold) .. 2+ (press hard)
    aggr: f32,
    /// my units per block
    occ: HashMap<(i32, i32), i32>,
}

impl Battle {
    /// Expected damage of one shot by `a` standing in block `ab` on `v` in block `vb`, averaged
    /// over the accuracy roll exactly as `do_volley` rolls it.
    pub(crate) fn mx_shot(p: &Params, a: &Unit, ab: (i32, i32), v: &Unit, vb: (i32, i32), acc_bonus: f32, dmg_mult: f32) -> f32 {
        let melee = !Self::has_powder(p, a);
        if melee && a.kind == Kind::Artillery {
            return 0.0;
        }
        let mut base = Self::damage(p, a, v) as f32;
        if melee {
            base = (base - p.get("bayonet_off_penalty")).max(p.get("min_damage"));
        }
        let k = a.kind.key();
        let (lo, hi) = (p.get(&format!("{k}_acc_min")), p.get(&format!("{k}_acc_max")));
        let fall = p.get("acc_falloff") * (bdist(ab, vb) - 1).max(0) as f32;
        const N: usize = 8;
        let mut sum = 0.0;
        for n in 0..N {
            let r = lo + (hi.max(lo) - lo) * (n as f32 + 0.5) / N as f32 - fall + a.acc_mod as f32 + acc_bonus;
            sum += round_up(base * dmg_mult * (r / 100.0).max(0.0)) as f32;
        }
        sum / N as f32
    }

    /// Enemy (of `team`) units standing in block `b`.
    fn mx_victims(&self, team: u8, b: (i32, i32)) -> Vec<usize> {
        (0..self.units.len()).filter(|&k| self.units[k].team != team && self.ai_blk(k) == b).collect()
    }

    /// Expected value of `shooters` (unit, block it fires from) firing together at block `tb`:
    /// damage share and kill chance of every soldier there, weighted by what he is worth.
    pub(crate) fn mx_volley_value(&self, p: &Params, team: u8, shooters: &[(usize, (i32, i32))], tb: (i32, i32)) -> f32 {
        let victims = self.mx_victims(team, tb);
        if victims.is_empty() || shooters.is_empty() {
            return 0.0;
        }
        let (acc_b, dm) = Self::volley_bonuses(p, shooters.len());
        let n = victims.len() as f32;
        let splash = p.i("art_splash") != 0;
        let mut dmg = vec![0.0f32; victims.len()];
        for &(s, sb) in shooters {
            let a = &self.units[s];
            for (m, &v) in victims.iter().enumerate() {
                let d = Self::mx_shot(p, a, sb, &self.units[v], tb, acc_b, dm);
                // muskets/carbines hit one random soldier, gun shot spreads over the block
                dmg[m] += if a.kind == Kind::Artillery && splash { d } else { d / n };
            }
        }
        let mut val = 0.0;
        for (m, &v) in victims.iter().enumerate() {
            let u = &self.units[v];
            let hp = u.hp.max(1) as f32;
            let maxhp = Self::stats(p, u.team, u.kind).0.max(1) as f32;
            let r = dmg[m] / hp;
            let p_kill = if r >= 1.0 { 0.75 + 0.25 * (r - 1.0).min(1.0) } else { 0.6 * r * r };
            val += unit_value(p, u) * (0.6 * dmg[m].min(hp) / maxhp + p_kill);
        }
        val
    }

    /// Can `u` standing in block `from` fire at block `to`? (range in blocks, straight guns)
    fn mx_in_range(p: &Params, u: &Unit, from: (i32, i32), to: (i32, i32)) -> bool {
        let (lo, hi) = Self::range(p, u);
        let d = bdist(from, to);
        let lane = u.kind != Kind::Artillery || p.i("art_straight") == 0 || from.0 == to.0 || from.1 == to.1;
        d >= lo && d <= hi && lane
    }

    /// Damage `u` can expect at block `at` during the enemy's next turn. Soldiers in one block
    /// share the hits only partly (sqrt): a block attack spreads over all of them, and a crowded
    /// block lets every enemy in reach pour one big volley into it.
    fn mx_danger(&self, p: &Params, c: &Ctx, u: &Unit, at: (i32, i32), occupants: i32) -> f32 {
        let mut t = 0.0;
        for (j, e) in self.units.iter().enumerate() {
            if e.team == c.team {
                continue;
            }
            let eb = self.ai_blk(j);
            let d = bdist(eb, at);
            let (lo, hi) = Self::range(p, e);
            let reach = match e.kind {
                Kind::Artillery => {
                    let lane = p.i("art_straight") == 0 || eb.0 == at.0 || eb.1 == at.1;
                    lane && hi >= lo && d >= lo && d <= hi + Self::travel_max(p, e.kind)
                }
                _ => hi >= lo && d <= Self::travel_max(p, e.kind) + hi,
            };
            if reach {
                let from = if e.kind == Kind::Artillery { eb } else { at };
                t += Self::mx_shot(p, e, from, u, at, 0.0, 1.0);
            }
        }
        t * c.enemy_scale / (occupants.max(1) as f32).sqrt()
    }

    /// How good block `d` is for unit `i` (see the module doc).
    fn mx_pos_score(&self, p: &Params, c: &Ctx, i: usize, d: (i32, i32), cost: i32) -> f32 {
        let u = &self.units[i];
        let cb = self.ai_blk(i);
        let val = unit_value(p, u);
        let (maxhp, off, _) = Self::stats(p, u.team, u.kind);
        let hp = u.hp.max(1) as f32;
        let mut s = 0.0;

        // 1. fire this turn from here
        // moving spends action budget: a gun (budget 1) that moves cannot fire this turn
        let may_fire = if d == cb { self.can_attack(p, i) } else { u.attacks == 0 && c.pool > 0 && p.i(&format!("{}_attack_after_move", u.kind.key())) != 0 && self.moves_left(p, i) > cost };
        if may_fire {
            let mut best = 0.0f32;
            let mut seen: Vec<(i32, i32)> = vec![];
            for j in 0..self.units.len() {
                let jb = self.ai_blk(j);
                if self.units[j].team == c.team || seen.contains(&jb) || !Self::mx_in_range(p, u, d, jb) {
                    continue;
                }
                seen.push(jb);
                best = best.max(self.mx_volley_value(p, c.team, &[(i, d)], jb));
            }
            s += best * c.shot_share * MX_W.with(|w| w.get()[3]);
        }

        // 2. reach a firing position next turn
        let gap = self.ai_gap(p, i, d) as f32;
        s -= c.aggr * 0.3 * MX_W.with(|w| w.get()[2]) * (off.max(1) as f32) * gap;

        // 3. survive the enemy's turn
        let occ = *c.occ.get(&d).unwrap_or(&0) + if d == cb { 0 } else { 1 };
        let inc = self.mx_danger(p, c, u, d, occ);
        let caution = match u.kind {
            Kind::Artillery => 1.4,
            Kind::Cavalry => 0.9,
            Kind::Infantry => 0.7,
        } * (1.5 - 0.4 * c.aggr).max(0.35) * MX_W.with(|w| w.get()[1]);
        s -= caution * val * (0.8 * inc.min(hp) / maxhp.max(1) as f32 + if inc >= hp { 0.7 } else { 0.0 });
        // crowding: one enemy volley can wipe out a packed block, so packing is only worth it
        // out of the enemy's reach
        if occ >= 3 && inc > 0.0 {
            s -= 0.15 * val * (occ - 2) as f32;
        }

        // 4. doctrine
        let fwd = if c.team == 1 { 1 } else { -1 };
        match u.kind {
            Kind::Artillery => {
                s += 0.35 * self.ai_lanes(p, i, d) as f32;
                // enemy foot or horse next to the gun: it cannot fire at them and will be charged
                let pressed = self.units.iter().enumerate().any(|(j, e)| e.team != c.team && e.kind != Kind::Artillery && bdist(self.ai_blk(j), d) <= 1);
                if pressed {
                    s -= 0.8 * val;
                }
                let screened = self.units.iter().enumerate().any(|(k, w)| k != i && w.team == c.team && w.kind != Kind::Artillery && self.ai_blk(k) == (d.0, d.1 + fwd));
                if screened {
                    s += 0.25 * val;
                }
            }
            Kind::Infantry => {
                let screens = self.units.iter().enumerate().any(|(k, w)| k != i && w.team == c.team && w.kind == Kind::Artillery && self.ai_blk(k) == (d.0, d.1 - fwd));
                if screens {
                    s += 0.3 * val;
                }
            }
            Kind::Cavalry => {
                let near = self.units.iter().enumerate().filter(|(_, e)| e.team != c.team && e.kind == Kind::Artillery).map(|(j, _)| bdist(self.ai_blk(j), d)).min();
                if let Some(n) = near {
                    s -= 0.12 * n as f32;
                }
            }
        }
        s
    }

    /// Marshal's own one-step scorer (manoeuvre, then concentrated fire).
    pub(crate) fn mx_core_step(&mut self, p: &Params) -> bool {
        let team = self.active;
        let foe = if team == 1 { 2 } else { 1 };
        let mine: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team).collect();
        let foes: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team != team).collect();
        if mine.is_empty() || foes.is_empty() {
            return false;
        }
        let pool = self.pool();
        if pool <= 0 && p.i("travel_costs_pool") != 0 {
            return false;
        }

        // posture from the balance of forces
        let power = |ids: &[usize]| -> f32 {
            ids.iter().map(|&k| {
                let u = &self.units[k];
                unit_value(p, u) * u.hp as f32 / Self::stats(p, u.team, u.kind).0.max(1) as f32
            }).sum()
        };
        let guns = |ids: &[usize]| ids.iter().filter(|&&k| self.units[k].kind == Kind::Artillery).count();
        let ratio = power(&mine) / power(&foes).max(0.1);
        let mut aggr = if ratio > 1.25 { 1.0 } else if ratio > 0.95 { 0.7 } else { 0.45 };
        if guns(&mine) > guns(&foes) && ratio < 1.25 {
            aggr *= 0.7; // the guns outrange them: let the enemy come
        }
        aggr *= MX_W.with(|w| w.get()[0]);
        aggr += 1.5 * (self.turn as f32 / p.get("max_turns").max(1.0)).min(1.0);

        let ready = mine.iter().filter(|&&i| self.units[i].attacks == 0).count().max(1);
        let mut occ: HashMap<(i32, i32), i32> = HashMap::new();
        for &i in &mine {
            *occ.entry(self.ai_blk(i)).or_insert(0) += 1;
        }
        let c = Ctx {
            team,
            pool,
            shot_share: (pool as f32 / ready as f32).min(1.0),
            enemy_scale: (p.team(foe, "leadership").max(0) as f32 / foes.len() as f32).min(1.0),
            aggr,
            occ,
        };

        // 1. manoeuvre: biggest improvement of any unit that can still travel
        let mut best_move: Option<(f32, u32, (i32, i32))> = None;
        for &i in &mine {
            if self.travel_left(p, i) <= 0 {
                continue;
            }
            let cb = self.ai_blk(i);
            let stay = self.mx_pos_score(p, &c, i, cb, 0);
            for (db, cost, pos) in self.ai_dests(p, i) {
                if db == cb || (p.i("travel_costs_pool") != 0 && cost > pool) {
                    continue;
                }
                let gain = self.mx_pos_score(p, &c, i, db, cost) - stay - 0.02 * cost as f32;
                if gain > 0.12 && best_move.map(|b| gain > b.0).unwrap_or(true) {
                    best_move = Some((gain, self.units[i].id, pos));
                }
            }
        }
        if let Some((_, id, pos)) = best_move {
            return self.do_move(p, id, pos.0, pos.1).is_ok();
        }

        // 2. concentrate fire: best coordinated group on any enemy block
        if pool <= 0 {
            return false;
        }
        let able: Vec<usize> = mine.iter().copied().filter(|&i| self.can_attack(p, i)).collect();
        let mut blocks: Vec<(i32, i32)> = foes.iter().map(|&j| self.ai_blk(j)).collect();
        blocks.sort();
        blocks.dedup();
        let short = (pool as usize) < able.len();
        let mut best: Option<(f32, Vec<u32>, u32)> = None;
        for tb in blocks {
            let mut sh: Vec<(f32, usize)> = able
                .iter()
                .copied()
                .filter(|&i| self.targets(p, i).iter().any(|&t| self.ai_blk(t) == tb))
                .map(|i| (self.mx_volley_value(p, team, &[(i, self.ai_blk(i))], tb), i))
                .collect();
            if sh.is_empty() {
                continue;
            }
            sh.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            let target = self.mx_victims(team, tb)[0];
            let max_k = sh.len().min(pool as usize);
            for k in 1..=max_k {
                let group: Vec<(usize, (i32, i32))> = sh[..k].iter().map(|&(_, i)| (i, self.ai_blk(i))).collect();
                let v = self.mx_volley_value(p, team, &group, tb);
                let score = if short { v / k as f32 } else { v };
                if v > 0.01 && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, group.iter().map(|&(i, _)| self.units[i].id).collect(), self.units[target].id));
                }
            }
        }
        if let Some((_, ids, tid)) = best {
            return self.do_volley(p, &ids, tid).is_ok();
        }
        false
    }
}

impl Battle {
    /// One action of `plan` for the active team (no reinforcement unless `reinforce`).
    fn mx_plan_step(&mut self, p: &Params, plan: i32, reinforce: bool, force: bool) -> bool {
        super::FORCE_VOLLEY.with(|f| f.set(force));
        let r = self.mx_plan_step_inner(p, plan, reinforce);
        super::FORCE_VOLLEY.with(|f| f.set(false));
        r
    }

    fn mx_plan_step_inner(&mut self, p: &Params, plan: i32, reinforce: bool) -> bool {
        if reinforce && self.auto_reinforce[(self.active - 1) as usize] && self.ai_reinforce(p) {
            return true;
        }
        match plan {
            1 => self.ai_step_greedy(p),
            2..=9 => self.ai_step_traits(p, &AI_TRAITS[(plan - 2) as usize]),
            10 => self.ai_step_napoleon(p),
            _ => self.mx_core_step(p),
        }
    }

    /// Play the rest of the active team's turn with `plan`, then end the turn.
    fn mx_play_turn(&mut self, p: &Params, plan: i32, force: bool) {
        let mut guard = 0;
        while self.winner.is_none() && guard < 400 && self.mx_plan_step(p, plan, true, force) {
            guard += 1;
        }
        if self.winner.is_none() {
            self.end_turn(p);
        }
    }

    /// Material balance for 	eam: worth x health of every unit (field and reserve), mine minus
    /// theirs, with a decisive bonus for a won or lost battle.
    fn mx_material(&self, p: &Params, team: u8) -> f32 {
        let mut m: f32 = self
            .units
            .iter()
            .chain(self.reserve.iter())
            .map(|u| {
                let w = unit_value(p, u) * u.hp.max(0) as f32 / Self::stats(p, u.team, u.kind).0.max(1) as f32;
                if u.team == team { w } else { -w }
            })
            .sum();
        match self.winner {
            Some(w) if w == team => m += 1000.0,
            Some(0) | None => {}
            Some(_) => m -= 1000.0,
        }
        m
    }

    /// Choose this turn's plan: play each plan two rounds ahead (rest of this turn, the enemy's
    /// turn, a full turn of ours, the enemy's again) against the enemy's own script (Aggressor
    /// stands in for a human), over the same random draws, and keep the best average material.
    fn mx_choose_plan(&self, p: &Params) -> i32 {
        let team = self.active;
        let foe = if team == 1 { 2 } else { 1 };
        // a known script is simulated as written; a human (or a hidden script) is assumed to play
        // like Aggressor that masses every unit in reach into full volleys - the dangerous case
        let known = p.team(foe, "ai") != 0 && !MX_BLIND.with(|b| b.get());
        let foe_plan = if known {
            match self.ai_style_of(p, foe) as i32 {
                11 => -1,
                s => s,
            }
        } else {
            2 // Aggressor, but (foe_force) massing every unit in reach into full volleys
        };
        let foe_force = !known;
        let last = self.ai_plan[(team - 1) as usize].1;
        let saved = RNG_STATE.with(|s| s.get());
        let mut best = (f32::MIN, -1);
        for &plan in &PLANS {
            let mut tot = 0.0;
            for k in 0..ROLLOUTS {
                RNG_STATE.with(|s| s.set((saved ^ (k + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1));
                let mut b = self.clone();
                b.log.clear();
                b.mx_play_turn(p, plan, true);
                b.mx_play_turn(p, foe_plan, foe_force);
                b.mx_play_turn(p, plan, true);
                b.mx_play_turn(p, foe_plan, foe_force);
                tot += b.mx_material(p, team);
            }
            if plan == last {
                tot += STICK * ROLLOUTS as f32; // keep a working plan unless another is clearly better
            }
            if tot > best.0 {
                best = (tot, plan);
            }
        }
        RNG_STATE.with(|s| s.set(saved));
        best.1
    }

    /// Style 11: choose the plan once per turn, then play it step by step.
    pub(crate) fn ai_step_marshal(&mut self, p: &Params) -> bool {
        let a = (self.active - 1) as usize;
        if self.ai_plan[a].0 != self.turn {
            let plan = self.mx_choose_plan(p);
            self.ai_plan[a] = (self.turn, plan);
            let name = if plan < 0 { "Marshal (own)" } else { ai_style_name(plan) };
            self.log.push(format!("T{} Marshal plan this turn: {name}", self.active));
        }
        let plan = self.ai_plan[a].1;
        self.mx_plan_step(p, plan, false, true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::*;

    thread_local! {
        /// Focus-fire tally of the `me` side across duels: (attack orders, units in them).
        static FOCUS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    }

    /// Attack orders and the units in them for `team` in a battle log (`T1 inf#1+cav#2 volley ...`).
    fn focus_of(log: &[String], team: u8) -> (u32, u32) {
        let pre = format!("T{team} ");
        let mut r = (0, 0);
        for l in log.iter().filter(|l| l.starts_with(&pre) && l.contains(" block (") && l.contains(" dmg]")) {
            let names = l.split(' ').nth(1).unwrap_or("");
            r.0 += 1;
            r.1 += names.split('+').count() as u32;
        }
        r
    }

    /// Win / draw / loss of Marshal against `style` over `seeds` battles on each side.
    fn duel(style: i32, seeds: u64) -> (u32, u32, u32) {
        duel_of(11, style, seeds)
    }

    /// Win / draw / loss of style `me` against style `style`.
    fn duel_of(me: i32, style: i32, seeds: u64) -> (u32, u32, u32) {
        let (mut w, mut d, mut l) = (0, 0, 0);
        for seed in 0..seeds {
            for marshal_team in [1u8, 2] {
                let mut p = Params::defaults();
                // benchmarks run in the open unless MX_FOG is set
                p.set("fog_of_war", if std::env::var("MX_FOG").is_ok() { 1.0 } else { 0.0 });
                for t in [1, 2] {
                    p.set(&format!("t{t}_ai_style"), if t == marshal_team { me as f32 } else { style as f32 });
                    p.set(&format!("t{t}_ai"), 1.0);
                }
                seed_rng(seed * 7919 + 13);
                let mut b = Battle::new(&p);
                b.run_to_end(&p);
                let f = focus_of(&b.log, marshal_team);
                FOCUS.with(|c| {
                    let o = c.get();
                    c.set((o.0 + f.0, o.1 + f.1))
                });
                match b.winner {
                    Some(0) | None => d += 1,
                    Some(t) if t == marshal_team => w += 1,
                    _ => l += 1,
                }
            }
        }
        (w, d, l)
    }

    #[test]
    #[ignore] // cargo test --release --bin battle marshal_tournament -- --ignored --nocapture
    fn marshal_tournament() {
        super::MX_BLIND.with(|b| b.set(std::env::var("MX_BLIND").is_ok()));
        for s in super::AI_STYLE_IDS.iter().map(|&s| s as i32).filter(|&s| s != 11) {
            let n: u64 = std::env::var("MX_N").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
            FOCUS.with(|c| c.set((0, 0)));
            let (w, d, l) = duel(s, n);
            let (o, u) = FOCUS.with(|c| c.get());
            println!("Marshal vs {:<12} W {w:>3}  D {d:>3}  L {l:>3}   focus {:.2} units/order", ai_style_name(s), u as f32 / o.max(1) as f32);
        }
    }

    #[test]
    #[ignore] // round robin of all styles: wins of the row style against the column style
    fn style_matrix() {
        let n = AI_STYLES.len() as i32;
        print!("{:<12}", "");
        for s in 0..n {
            print!("{:>6}", &ai_style_name(s)[..5.min(ai_style_name(s).len())]);
        }
        println!("   total");
        for a in 0..n {
            print!("{:<12}", ai_style_name(a));
            let mut tot = 0;
            for b in 0..n {
                let (w, _, _) = if a == b { (0, 0, 0) } else { duel_of(a, b, 10) };
                tot += w;
                print!("{w:>6}");
            }
            println!("   {tot}");
        }
    }

    #[test]
    #[ignore] // weight search against the strongest styles
    fn marshal_search() {
        let opp = [2, 6, 7, 8, 10];
        let mut res = vec![];
        for a in [1.0, 1.6, 2.4] {
            for c in [1.0, 0.5, 0.2] {
                for g in [1.0, 2.0] {
                    for f in [1.0, 1.5] {
                        super::MX_W.with(|w| w.set([a, c, g, f]));
                        let (mut w, mut l) = (0, 0);
                        for &s in &opp {
                            let r = duel(s, 3);
                            w += r.0;
                            l += r.2;
                        }
                        println!("a {a} c {c} g {g} f {f}: W {w} L {l}");
                        res.push((w as i32 - l as i32, a, c, g, f));
                    }
                }
            }
        }
        res.sort_by(|x, y| y.0.cmp(&x.0));
        println!("best {:?}", &res[..5]);
    }

    #[test]
    #[ignore] // one battle, Marshal (T1) vs MX_OPP style, turn-by-turn trace
    fn marshal_trace() {
        let opp: f32 = std::env::var("MX_OPP").ok().and_then(|s| s.parse().ok()).unwrap_or(6.0);
        let mut p = Params::defaults();
        p.set("t1_ai_style", 11.0);
        p.set("t2_ai_style", opp);
        seed_rng(42);
        let mut b = Battle::new(&p);
        while b.winner.is_none() && b.turn < 40 {
            let n0 = b.log.len();
            b.ai_turn(&p);
            let cnt = |t: u8| b.units.iter().filter(|u| u.team == t).count();
            println!("--- turn {} T{} done: T1 {} units, T2 {} units", b.turn, if b.active == 1 { 2 } else { 1 }, cnt(1), cnt(2));
            for m in &b.log[n0..] {
                println!("   {m}");
            }
        }
    }

    #[test]
    fn marshal_beats_napoleon_and_greedy() {
        for s in [1, 10] {
            let (w, _, l) = duel(s, 2); // 4 battles: one seed alone is too noisy
            assert!(w >= l && w > 0, "Marshal vs {}: {w} wins, {l} losses", ai_style_name(s));
        }
    }
}
