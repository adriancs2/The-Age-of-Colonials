//! Style 11 "Marshal": tactical candidate-plan generator with hardware-entropy voting.
//!
//! Instead of borrowing or simulating other AI scripts, Marshal analyses detectable battlefield
//! situations, precomputes a shortlist of concrete, multi-step tactical plans (`Plan 1`, `Plan 2`,
//! `Plan 3`, ...), and uses hardware entropy (`rand_below`) to vote on which valid plan to run:
//!
//! 1. **Situation Calculators (`Situation`):** Inspect visible enemies, fog-of-war battle memory
//!    (suspected unseen gun lanes, occupancy beliefs, recent sightings), force/gun ratios,
//!    powder reserves, and food urgency.
//! 2. **Candidate Plan Generators:** Each tactical calculator proposes concrete multi-action plans
//!    (`Move` sequences followed by trimmed `Volley` / `BlindFire` / `Deploy` actions) whenever its
//!    trigger conditions hold:
//!    - *Converging Volley Plans* (distinct target blocks: dense formations, killable blocks, guns)
//!    - *Cavalry Raid & Wing Flank Plans* (ride down exposed guns or sweep safe columns)
//!    - *Battery Alignment & Infantry Screen Plans* (shift idle guns to active lanes, screen guns)
//!    - *Measured Advance / Echelon Plans* (advance along low-danger lanes into next-turn range)
//!    - *Hold & Skirmish / Withdraw Plans* (let superior guns work, pull wounded units back)
//!    - *Endgame Hunt / All-Out Press Plans* (close on real remaining guns or press when food is low)
//! 3. **Hardware-Entropy Vote:** Among the precomputed good candidate plans, hardware entropy draws
//!    one plan, records its human-readable steps in the log (and HUD label), and executes its steps
//!    in order (re-planning automatically after the sequence finishes or if fog reveals contact).
use super::super::*;

/// Turns of food left at which Marshal triggers All-Out Press plans (if ours runs out first).
const FOOD_URGENT: i32 = 4;
/// Gun hunt: starts when the enemy has at most this many foot/horse left by the kill count
/// (or from HUNT_TURN) and no more than one is in sight.
const HUNT_SCREEN_LEFT: i32 = 4;
const HUNT_TURN: u32 = 7;
const HUNT_MEMORY: u32 = 3;
/// Enemy units seen within this many turns count as still eating (food estimate).
const EATER_SEEN_TURNS: u32 = 6;
/// Blind-fire powder rationing, in cannon shots per own gun still held in reserve: below
/// POWDER_GUESS no occupancy guesses (evidence only), below POWDER_DRY no blind fire at all.
pub(crate) const POWDER_GUESS: i32 = 3;
pub(crate) const POWDER_DRY: i32 = 1;
/// A volley expected to deal more than ENOUGH x the health left in the block is trimmed to
/// the fewest shooters still expected to deal that much.
const ENOUGH: f32 = 2.1;
/// Max candidate plans kept in the voting pool per planning cycle.
const MAX_CANDIDATE_PLANS: usize = 15;

/// Short display names for Marshal's tactical plan families (shown on the AI-vs-AI HUD).
pub const MARSHAL_PLAN_NAMES: &[&str] = &[
    "March Out",
    "Counter-Battery",
    "Converging Volley",
    "Cavalry Raid",
    "Flank Sweep",
    "Battery & Screen",
    "Echelon Advance",
    "Hold & Skirmish",
    "Gun Hunt",
    "All-Out Press",
    "Evade & Regroup",
];

pub fn marshal_plan_name(kind: i32) -> &'static str {
    if kind < 0 {
        return "Planning";
    }
    MARSHAL_PLAN_NAMES.get(kind as usize).copied().unwrap_or("Tactical Plan")
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlanKind {
    MarchOut = 0,
    CounterBattery = 1,
    ConvergingVolley = 2,
    CavalryRaid = 3,
    FlankSweep = 4,
    BatteryScreen = 5,
    EchelonAdvance = 6,
    HoldSkirmish = 7,
    GunHunt = 8,
    AllOutPress = 9,
    /// Strategist only (see `st_evasions`).
    Evade = 10,
}

/// One concrete step inside a precomputed tactical plan.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum MxStep {
    Move(u32, i32, i32),
    Volley(Vec<u32>, u32),
    Deploy(u32, i32, i32),
}

/// A coherent multi-step candidate plan proposed by a situation calculator.
#[derive(Clone, Debug)]
struct CandidatePlan {
    kind: PlanKind,
    label: String,
    steps: Vec<MxStep>,
    priority_tier: u8, // 1 = urgent/tactical strike, 2 = manoeuvre/positioning, 3 = fallback
}

impl CandidatePlan {
    fn describe(&self, b: &Battle) -> String {
        let parts: Vec<String> = self
            .steps
            .iter()
            .map(|st| match st {
                MxStep::Move(id, x, y) => {
                    let k = b.any_unit(*id).map(|u| &u.kind.name()[..3]).unwrap_or("u");
                    let blk = b.block_of(*x, *y);
                    format!("{k}#{id}->({},{})", blk.0, blk.1)
                }
                MxStep::Volley(ids, tid) => {
                    let tb = b.idx(*tid).map(|j| b.ai_blk(j)).unwrap_or((0, 0));
                    let who: Vec<String> = ids
                        .iter()
                        .map(|id| {
                            let k = b.any_unit(*id).map(|u| &u.kind.name()[..3]).unwrap_or("u");
                            format!("{k}#{id}")
                        })
                        .collect();
                    format!("volley [{}]@({},{})", who.join("+"), tb.0, tb.1)
                }
                MxStep::Deploy(id, x, y) => {
                    let k = b.any_unit(*id).map(|u| &u.kind.name()[..3]).unwrap_or("u");
                    let blk = b.block_of(*x, *y);
                    format!("deploy {k}#{id}@({},{})", blk.0, blk.1)
                }
            })
            .collect();
        format!("{} ({})", self.label, parts.join(" then "))
    }
}

/// Detectable battlefield situation metrics computed fresh before generating candidate plans.
struct Situation {
    team: u8,
    foe: u8,
    fwd: i32,
    pool: i32,
    mine: Vec<usize>,
    foes: Vec<usize>,
    foe_visible_guns: usize,
    power_ratio: f32,
    food_urgent: bool,
    gun_advantage: bool,
    outnumbered: bool,
    enemy_screen_broken: bool,
    occ_own: HashMap<(i32, i32), i32>,
    enemy_blocks: Vec<(i32, i32)>,
}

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

fn bdist(p: &Params, a: (i32, i32), b: (i32, i32)) -> i32 {
    let (dx, dy) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
    if p.i("diagonal") != 0 { dx.max(dy) } else { dx + dy }
}

impl Battle {
    /// Expected damage of one shot by `a` standing in block `ab` on `v` in block `vb`, averaged
    /// over the accuracy roll and accounting for nation artillery modifiers.
    pub(crate) fn mx_shot(&self, p: &Params, a: &Unit, ab: (i32, i32), v: &Unit, vb: (i32, i32), acc_bonus: f32, dmg_mult: f32) -> f32 {
        let melee = !Self::has_powder(p, a);
        if melee && a.kind == Kind::Artillery {
            return 0.0;
        }
        if melee {
            let n = &self.nat[(a.team - 1) as usize];
            let frac = if v.kind == Kind::Artillery { n.melee_art_pct } else { n.melee_pct.min(99) } as f32 / 100.0;
            return ((Self::damage(p, a, v) as f32 * frac * dmg_mult + 0.5).floor() as i32).max(1) as f32;
        }
        let base = Self::damage(p, a, v) as f32;
        let art_mult = if a.kind == Kind::Artillery {
            1.0 + self.nat[(a.team - 1) as usize].art_dmg_pct as f32 / 100.0
        } else {
            1.0
        };
        let k = a.kind.key();
        let (lo, hi) = (p.cat(&[k, "_acc_min"]), p.cat(&[k, "_acc_max"]));
        let fall = p.get("acc_falloff") * (bdist(p, ab, vb) - 1).max(0) as f32;
        const N: usize = 8;
        let mut sum = 0.0;
        for n in 0..N {
            let r = lo + (hi.max(lo) - lo) * (n as f32 + 0.5) / N as f32 - fall + a.acc_mod as f32 + acc_bonus;
            sum += round_up(base * dmg_mult * art_mult * (r / 100.0).max(0.0)) as f32;
        }
        sum / N as f32
    }

    /// Enemy (of `team`) units standing in block `b`.
    fn mx_victims(&self, team: u8, b: (i32, i32)) -> Vec<usize> {
        (0..self.units.len())
            .filter(|&k| {
                let u = &self.units[k];
                u.team != team && squares_at(u.kind, u.x, u.y).any(|(sx, sy)| self.block_of(sx, sy) == b)
            })
            .collect()
    }

    /// Expected value of `shooters` `(unit_idx, firing_block)` firing together at block `tb`,
    /// accurately modelling `art_slot_spread` (occupied squares out of `bw * bh`), `direct_hits`,
    /// `art_splash`, volley bonuses, kill probability, and target worth.
    pub(crate) fn mx_volley_value(&self, p: &Params, team: u8, shooters: &[(usize, (i32, i32))], tb: (i32, i32)) -> f32 {
        let victims = self.mx_victims(team, tb);
        if victims.is_empty() || shooters.is_empty() {
            return 0.0;
        }
        let (acc_b, dm) = Self::volley_bonuses(p, shooters.len());
        let n = victims.len() as f32;
        let splash = p.i("art_splash") != 0;
        let slot_spread = p.i("art_slot_spread") != 0;
        let blk_squares = (self.bw * self.bh).max(1) as f32;
        let mut dmg = vec![0.0f32; victims.len()];
        for &(s, sb) in shooters {
            let a = &self.units[s];
            for (m, &v) in victims.iter().enumerate() {
                let d = self.mx_shot(p, a, sb, &self.units[v], tb, acc_b, dm);
                if a.kind == Kind::Artillery && splash {
                    dmg[m] += d;
                } else if a.kind == Kind::Artillery && slot_spread {
                    // each point lands on a random square of the block; 2-square units catch twice as many
                    let fp_squares = self.units[v].kind.len() as f32;
                    dmg[m] += d * (fp_squares / blk_squares);
                } else {
                    dmg[m] += d / n;
                }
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

    /// Effective expected damage delivered to enemies in block `tb` by `shooters` (accounts for `art_slot_spread`).
    fn mx_expected_block_dmg(&self, p: &Params, team: u8, shooters: &[(usize, (i32, i32))], tb: (i32, i32)) -> f32 {
        let victims = self.mx_victims(team, tb);
        if victims.is_empty() || shooters.is_empty() {
            return 0.0;
        }
        let (acc_b, dm) = Self::volley_bonuses(p, shooters.len());
        let slot_spread = p.i("art_slot_spread") != 0;
        let blk_squares = (self.bw * self.bh).max(1) as f32;
        let occ_squares: f32 = victims.iter().map(|&v| self.units[v].kind.len() as f32).sum::<f32>().min(blk_squares);
        let mut tot = 0.0;
        for &(s, sb) in shooters {
            let a = &self.units[s];
            let mean_raw: f32 = victims
                .iter()
                .map(|&v| self.mx_shot(p, a, sb, &self.units[v], tb, acc_b, dm))
                .sum::<f32>()
                / victims.len() as f32;
            if a.kind == Kind::Artillery && slot_spread {
                tot += mean_raw * (occ_squares / blk_squares);
            } else {
                tot += mean_raw;
            }
        }
        tot
    }

    /// Fewest shooters of `group` `(unit_idx, firing_block, moves_in_first)` still expected to
    /// deal `ENOUGH x` the health left in block `tb`; returns indices into `group`.
    pub(crate) fn mx_trim(&self, p: &Params, team: u8, group: &[(usize, (i32, i32), bool)], tb: (i32, i32)) -> Vec<usize> {
        let victims = self.mx_victims(team, tb);
        let all: Vec<usize> = (0..group.len()).collect();
        if victims.is_empty() || group.len() < 2 {
            return all;
        }
        let hp: i32 = victims.iter().map(|&v| self.units[v].hp.max(0)).sum();
        let need = ENOUGH * hp as f32;
        let single_val = |k: usize| -> f32 {
            let (s, sb, _) = group[k];
            self.mx_expected_block_dmg(p, team, &[(s, sb)], tb)
        };
        let mut order = all.clone();
        order.sort_by(|&a, &b| {
            group[a]
                .2
                .cmp(&group[b].2)
                .then(single_val(b).partial_cmp(&single_val(a)).unwrap_or(std::cmp::Ordering::Equal))
        });
        for n in 1..order.len() {
            let sub: Vec<(usize, (i32, i32))> = order[..n].iter().map(|&k| (group[k].0, group[k].1)).collect();
            if self.mx_expected_block_dmg(p, team, &sub, tb) >= need {
                let mut keep = order[..n].to_vec();
                keep.sort();
                return keep;
            }
        }
        all
    }

    /// Turns of food left for `team` and (estimated) for its enemy, when ours runs out no later
    /// than theirs and within FOOD_URGENT turns.
    pub(crate) fn mx_food_urgent(&self, p: &Params, team: u8) -> Option<(i32, i32)> {
        let (a, f) = ((team - 1) as usize, (2 - team) as usize);
        if self.food[a] < 0 {
            return None;
        }
        let own = self.food[a] / self.food_per_turn(team).max(1);
        if own > FOOD_URGENT {
            return None;
        }
        let foe = 3 - team;
        let brought = p.team(foe, "infantry") + p.team(foe, "cavalry") + p.team(foe, "artillery");
        let kills: i32 = self.mem[a].kills.iter().sum();
        let visible = self.units.iter().chain(self.reserve.iter()).filter(|u| u.team == foe).count() as i32;
        let recent = self.mem[a].seen.iter().filter(|s| self.turn.saturating_sub(s.turn) <= EATER_SEEN_TURNS).count() as i32;
        let reserve_guess = (brought - kills - recent).clamp(0, (brought as f32 * p.get("reserve_frac").clamp(0.0, 1.0)).ceil() as i32);
        let eaters = (brought - kills).min(recent + reserve_guess).max(visible).max(1);
        let per = self.eat_per[f].max(1);
        let foe_left = if self.food[f] < 0 { i32::MAX } else { self.food[f] / ((eaters + per - 1) / per) };
        (own < foe_left || (own == foe_left && team == 1)).then_some((own, foe_left))
    }

    /// Compute the current battlefield situation from active side's visible state + memory.
    fn mx_situation(&self, p: &Params) -> Situation {
        let team = self.active;
        let foe = 3 - team;
        let fwd = if team == 1 { 1 } else { -1 };
        let mine: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == team).collect();
        let foes: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team != team).collect();
        let own_guns = mine.iter().filter(|&&i| self.units[i].kind == Kind::Artillery).count();
        let foe_visible_guns = foes.iter().filter(|&&j| self.units[j].kind == Kind::Artillery).count();

        let lanes = (self.cols / self.bw).max(1);
        let suspected_guns: f32 = if super::mem_off() {
            0.0
        } else {
            (0..lanes)
                .filter_map(|c| self.mem[(team - 1) as usize].suspected(c, self.turn).map(|x| x.0))
                .sum()
        };
        let est_foe_guns = (foe_visible_guns as f32).max(suspected_guns);

        let power = |ids: &[usize]| -> f32 {
            ids.iter()
                .map(|&k| {
                    let u = &self.units[k];
                    unit_value(p, u) * u.hp.max(1) as f32 / Self::stats(p, u.team, u.kind).0.max(1) as f32
                })
                .sum()
        };
        let my_pow = power(&mine);
        let foe_pow = power(&foes) + (est_foe_guns - foe_visible_guns as f32).max(0.0) * 14.0;
        let power_ratio = if foe_pow <= 0.1 { 2.0 } else { my_pow / foe_pow };

        let food_urgent = self.mx_food_urgent(p, team).is_some();
        let gun_advantage = (own_guns as f32) > est_foe_guns + 0.4;
        let outnumbered = power_ratio < 0.85;

        let t = (team - 1) as usize;
        let visible_ic = foes.iter().filter(|&&j| self.units[j].kind != Kind::Artillery).count() as i32;
        let brought_ic = p.team(foe, "infantry") + p.team(foe, "cavalry");
        let left_ic = brought_ic - self.mem[t].kills[0] - self.mem[t].kills[1];
        let enemy_screen_broken = visible_ic <= 1 && (left_ic <= HUNT_SCREEN_LEFT || self.turn >= HUNT_TURN);

        let mut occ_own: HashMap<(i32, i32), i32> = HashMap::default();
        for &i in &mine {
            *occ_own.entry(self.ai_blk(i)).or_insert(0) += 1;
        }
        let mut enemy_blocks: Vec<(i32, i32)> = foes.iter().map(|&j| self.ai_blk(j)).collect();
        enemy_blocks.sort();
        enemy_blocks.dedup();

        Situation {
            team,
            foe,
            fwd,
            pool: self.pool(),
            mine,
            foes,
            foe_visible_guns,
            power_ratio,
            food_urgent,
            gun_advantage,
            outnumbered,
            enemy_screen_broken,
            occ_own,
            enemy_blocks,
        }
    }

    /// Combined threat at block `blk` for a unit of `team`/`kind`: visible enemy threat plus
    /// unseen gun danger from battle memory.
    pub(crate) fn mx_total_danger(&self, p: &Params, team: u8, kind: Kind, blk: (i32, i32)) -> f32 {
        let vis = self.ai_threat(p, team, kind, blk);
        let mem = if super::mem_off() { 0.0 } else { self.mem_danger(p, team, blk) * 5.5 };
        vis + mem
    }

    /// Is a move of unit `i` to `(x, y)` safe against suspected unseen guns?
    fn mx_move_safe(&self, p: &Params, sit: &Situation, i: usize, x: i32, y: i32, will_fire: bool) -> bool {
        if super::mem_off() || sit.food_urgent {
            return true;
        }
        let u = &self.units[i];
        if u.kind == Kind::Artillery {
            return self.targets(p, i).is_empty();
        }
        let cb = self.ai_blk(i);
        let to = self.block_of(x, y);
        let dng = self.mem_danger(p, sit.team, to);
        let now = self.mem_danger(p, sit.team, cb);
        if dng >= 1.0 && dng > now + 0.25 && !will_fire {
            let raid = u.kind == Kind::Cavalry && self.mx_gun_near(sit.team, to, 1).is_some();
            if !raid {
                return false;
            }
        }
        true
    }

    // =========================================================================================
    // Turn Entry Points
    // =========================================================================================

    /// Phase 1 (`ai_step` before blind-fire fallback): handle opening reserve march-out and
    /// opening counter-battery preparation; otherwise defer directly to the candidate planner.
    pub(crate) fn mx_march_out(&mut self, p: &Params) -> bool {
        if self.winner.is_some() {
            return false;
        }
        if self.is_strategist(p, self.active) {
            self.st_new_turn(p);
        }
        // If we already have queued steps from an active multi-step plan, run the next step!
        if self.mx_step_queued(p) {
            return true;
        }
        // When reserves are waiting in rows 1-2, generate reserve march-out / clear-entry plans.
        let a = (self.active - 1) as usize;
        if self.auto_reinforce[a] && self.reserve.iter().any(|u| u.team == self.active) {
            let mut plans = vec![];
            self.plan_march_out(p, &mut plans);
            if !plans.is_empty() && self.mx_vote_and_step(p, plans) {
                return true;
            }
        }
        false
    }

    /// Main Marshal decision loop:
    /// 1. If a multi-step plan voted earlier in this turn still has valid steps queued, execute the next step.
    /// 2. Otherwise, run all situation calculators to build candidate plans, use hardware entropy
    ///    to vote on one plan from the list, queue its remaining steps, and execute step 1.
    pub(crate) fn ai_step_marshal(&mut self, p: &Params) -> bool {
        if self.winner.is_some() {
            return false;
        }
        if self.mx_step_queued(p) {
            return true;
        }
        let sit = self.mx_situation(p);
        if sit.mine.is_empty() {
            return false;
        }
        let travel_costs = p.i("travel_costs_pool") != 0;
        if sit.pool <= 0 && travel_costs {
            return false;
        }

        // Master strategy, voted once per battle by Marshal's entropy; the logic only builds
        // the two options: plan 1 screen 1 block away from the guns (a gap block between guns
        // and screen, so enemy foot/horse halt 3+ blocks from the guns, out of sight), plan 2
        // stay close to the guns (screen in the block right in front). MX_MASTER=1/2 forces one.
        let t = (self.active - 1) as usize;
        if self.mx_master[t] == 0 {
            let forced = std::env::var("MX_MASTER").ok().and_then(|v| v.parse::<u8>().ok()).filter(|&v| v == 1 || v == 2);
            let pick = forced.unwrap_or_else(|| 1 + ai_rand_below(2) as u8);
            self.mx_master[t] = pick;
            if forced.is_none() {
                super::note_decision(self.active, true, true);
            }
            let team = self.active;
            self.ai_note(|| {
                format!(
                    "T{team} [AI] master strategy entropy vote: plan 1 screen 1 block away from the guns | plan 2 stay close to the guns -> plan {pick}{}",
                    if forced.is_some() { " (forced)" } else { "" }
                )
            });
        }

        let mut candidates: Vec<CandidatePlan> = vec![];

        // Run all situation calculators to populate candidate tactical plans:
        if !super::mem_off() {
            self.plan_gun_lane_response(p, &sit, &mut candidates);
            if std::env::var("MX_NOSPOT").is_err() {
                self.plan_spotter_denial(p, &sit, &mut candidates);
            }
        }
        self.plan_cavalry_raids(p, &sit, &mut candidates);
        self.plan_converging_volleys(p, &sit, &mut candidates);
        self.plan_in_place_volleys(p, &sit, &mut candidates);
        self.plan_gun_hunt(p, &sit, &mut candidates);
        self.plan_battery_and_screen(p, &sit, &mut candidates);
        self.plan_flank_sweeps(p, &sit, &mut candidates);
        self.plan_echelon_advance(p, &sit, &mut candidates);
        self.plan_hold_and_withdraw(p, &sit, &mut candidates);
        if sit.food_urgent {
            self.plan_all_out_press(p, &sit, &mut candidates);
        }

        for n in super::take_pending_notes() {
            self.ai_note(|| n);
        }
        if candidates.is_empty() {
            return false;
        }

        // Keep only the highest-urgency tier present so passive plans don't dilute urgent strikes,
        // deduplicate identical step sequences, and cap the candidate list for hardware-entropy voting.
        // Strategist weighs every tier by rollout (urgent tiers first), so it keeps them all.
        let strategist = self.is_strategist(p, self.active);
        let cap = if strategist { super::strategist::MAX_PLANS } else { MAX_CANDIDATE_PLANS };
        if strategist {
            candidates.sort_by_key(|c| c.priority_tier);
        } else {
            let best_tier = candidates.iter().map(|c| c.priority_tier).min().unwrap_or(3);
            candidates.retain(|c| c.priority_tier <= best_tier);
        }
        let mut unique: Vec<CandidatePlan> = Vec::with_capacity(cap);
        for c in candidates {
            if !unique.iter().any(|u| u.steps == c.steps) {
                unique.push(c);
                if unique.len() >= cap {
                    break;
                }
            }
        }

        if strategist {
            for (label, steps) in self.st_evasions(p) {
                unique.push(CandidatePlan { kind: PlanKind::Evade, label, steps, priority_tier: 3 });
            }
        }
        self.mx_vote_and_step(p, unique)
    }

    /// Execute the next queued step of the currently voted plan, or clear the queue if invalidated
    /// (e.g. target destroyed, blocked in fog, or out of pool).
    pub(crate) fn mx_step_queued(&mut self, p: &Params) -> bool {
        let a = (self.active - 1) as usize;
        while !self.mx_queue[a].is_empty() {
            let step = self.mx_queue[a].remove(0);
            if self.mx_exec_step(p, step) {
                return true;
            }
            // A failed/invalidated step cancels the remainder of that micro-plan so Marshal re-plans fresh.
            self.mx_queue[a].clear();
        }
        false
    }

    /// Vote among `candidates` using hardware entropy (`rand_below`), log all candidate plans and
    /// the entropy choice, queue the chosen plan's steps, and execute its first step.
    fn mx_vote_and_step(&mut self, p: &Params, candidates: Vec<CandidatePlan>) -> bool {
        if candidates.is_empty() {
            return false;
        }
        let rollout = candidates.len() > 1 && self.is_strategist(p, self.active);
        let mut scores = String::new();
        let pick_ix = if candidates.len() == 1 {
            0
        } else if rollout {
            let plans: Vec<Vec<MxStep>> = candidates.iter().map(|c| c.steps.clone()).collect();
            let (pick, how) = self.st_pick(p, &plans);
            scores = how;
            pick
        } else {
            ai_rand_below(candidates.len())
        };
        let chosen = &candidates[pick_ix];
        let a = (self.active - 1) as usize;
        // tally: the plan vote itself, and the scored choice inside the chosen plan if it had one
        // (gun lane shift "need", foot/horse gun-lane response "logic" / "entropy")
        super::note_decision(self.active, false, candidates.len() > 1);
        if chosen.label.contains("gun-lane vote") {
            // already counted when the stay-or-shift vote was cast
        } else if chosen.label.contains("entropy") {
            super::note_decision(self.active, true, true);
        } else if chosen.label.contains("logic") || chosen.label.contains(" need ") {
            super::note_decision(self.active, true, false);
        }
        self.ai_plan[a] = (self.turn, chosen.kind as i32);

        if self.explain {
            let summary: Vec<String> = candidates
                .iter()
                .enumerate()
                .map(|(idx, pl)| format!("plan {}: {}", idx + 1, pl.describe(self)))
                .collect();
            let method = if rollout {
                format!("rollout search picked plan {} of {}; {scores}", pick_ix + 1, candidates.len())
            } else if candidates.len() > 1 {
                format!("entropy vote picked plan {} of {}", pick_ix + 1, candidates.len())
            } else {
                "only candidate -> plan 1".to_string()
            };
            self.ai_note(|| format!("planner [{method}]: {}", summary.join(" | ")));
        }

        self.mx_queue[a] = chosen.steps.clone();
        self.mx_step_queued(p)
    }

    fn mx_exec_step(&mut self, p: &Params, step: MxStep) -> bool {
        match step {
            MxStep::Move(id, x, y) => self.do_move(p, id, x, y).is_ok(),
            MxStep::Volley(ids, tid) => self.do_volley(p, &ids, tid).is_ok(),
            MxStep::Deploy(id, x, y) => self.deploy(p, id, x, y).is_ok(),
        }
    }

    // =========================================================================================
    // Situation Calculators & Candidate Plan Generators
    // =========================================================================================

    /// Calculator 0: Reserve March-Out & Entry Clearing.
    /// Generates candidate deployments (spreading across least-crowded blocks, or placing guns
    /// into target/counter-battery lanes).
    fn plan_march_out(&self, p: &Params, out: &mut Vec<CandidatePlan>) {
        let team = self.active;
        let t = (team - 1) as usize;
        let fwd_y = |y: i32| if team == 1 { y } else { -y };

        // First: foot and horse reserves. Offer up to 2 least-crowded entry columns for entropy variety.
        let ic_res: Vec<&Unit> = self.reserve.iter().filter(|u| u.team == team && u.kind != Kind::Artillery && !self.st_waits(u.id)).collect();
        if let Some(u) = ic_res.first() {
            let slots = self.deploy_slots(p, u.id);
            if !slots.is_empty() {
                let mut by_blk: Vec<(f32, (i32, i32), (i32, i32))> = vec![];
                for &(x, y) in &slots {
                    let blk = self.block_of(x, y);
                    let crowd = self.units.iter().filter(|v| v.team == team && self.block_of(v.x, v.y) == blk).count() as f32;
                    let sc = -crowd + 0.01 * fwd_y(y) as f32 + self.st_wave_pull(blk.0);
                    if let Some(existing) = by_blk.iter_mut().find(|b| b.1 == blk) {
                        if sc > existing.0 {
                            *existing = (sc, blk, (x, y));
                        }
                    } else {
                        by_blk.push((sc, blk, (x, y)));
                    }
                }
                by_blk.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let best_sc = by_blk[0].0;
                for &(_sc, blk, (x, y)) in by_blk.iter().filter(|b| b.0 >= best_sc - 1.05).take(3) {
                    // Chain an immediate forward step if possible so row 1 stays clear!
                    let mut steps = vec![MxStep::Deploy(u.id, x, y)];
                    let mut sim_copy = self.quiet_copy();
                    if sim_copy.deploy(p, u.id, x, y).is_ok() {
                        if let Some(idx) = sim_copy.idx(u.id) {
                            let next_moves: Vec<((i32, i32), i32, (i32, i32))> = sim_copy
                                .ai_dests(p, idx)
                                .into_iter()
                                .filter(|&(_db, _c, pos)| sim_copy.row_of(team, pos.1) > 1)
                                .collect();
                            if let Some(&(_db, _c, pos)) = next_moves.first() {
                                steps.push(MxStep::Move(u.id, pos.0, pos.1));
                            }
                        }
                    }
                    out.push(CandidatePlan {
                        kind: PlanKind::MarchOut,
                        label: format!("March out reserve {}#{} via lane {}", &u.kind.name()[..3], u.id, blk.0),
                        steps,
                        priority_tier: 1,
                    });
                }
                return;
            } else if let Some((id, pos)) = self.mx_find_clear_entry_move(p, false) {
                out.push(CandidatePlan {
                    kind: PlanKind::MarchOut,
                    label: format!("Clear row 1 with #{id} for waiting reserves"),
                    steps: vec![MxStep::Move(id, pos.0, pos.1)],
                    priority_tier: 1,
                });
                return;
            }
        }

        // Second: reserve artillery enters last, choosing lanes with visible targets or suspected enemy guns.
        let gun_res: Vec<&Unit> = self.reserve.iter().filter(|u| u.team == team && u.kind == Kind::Artillery).collect();
        if let Some(u) = gun_res.first() {
            let slots = self.deploy_slots(p, u.id);
            if !slots.is_empty() {
                let mut scored: Vec<(f32, (i32, i32), (i32, i32))> = vec![];
                for &(x, y) in &slots {
                    let blk = self.block_of(x, y);
                    let crowd = self.units.iter().filter(|v| v.team == team && self.block_of(v.x, v.y) == blk).count() as f32;
                    let seen = self.targets_from(p, team, u.kind, x, y).len() as f32;
                    let lane = if super::mem_off() {
                        0.0
                    } else {
                        self.mem[t]
                            .suspected(blk.0, self.turn)
                            .map(|(g, row)| {
                                let tmp = Unit { x, y, ..(*u).clone() };
                                let (lo, hi) = Self::range(p, &tmp);
                                let d = (row - blk.1).abs();
                                if d >= lo && d <= hi { g } else { 0.0 }
                            })
                            .unwrap_or(0.0)
                    };
                    let gunned = self.units.iter().any(|v| v.team == team && v.kind == Kind::Artillery && self.block_of(v.x, v.y) == blk);
                    let sc = 10.0 * seen + 3.0 * lane.min(1.0) - if gunned { 2.0 } else { 0.0 } - 0.1 * crowd;
                    if let Some(ex) = scored.iter_mut().find(|b| b.1 == blk) {
                        if sc > ex.0 {
                            *ex = (sc, blk, (x, y));
                        }
                    } else {
                        scored.push((sc, blk, (x, y)));
                    }
                }
                scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let top = scored[0].0;
                for &(_sc, blk, (x, y)) in scored.iter().filter(|s| s.0 >= top - 2.5).take(2) {
                    out.push(CandidatePlan {
                        kind: PlanKind::MarchOut,
                        label: format!("Deploy reserve art#{} into battery lane {}", u.id, blk.0),
                        steps: vec![MxStep::Deploy(u.id, x, y)],
                        priority_tier: 1,
                    });
                }
            } else if let Some((id, pos)) = self.mx_find_clear_entry_move(p, true) {
                out.push(CandidatePlan {
                    kind: PlanKind::MarchOut,
                    label: format!("Clear row 1 with #{id} for reserve artillery"),
                    steps: vec![MxStep::Move(id, pos.0, pos.1)],
                    priority_tier: 1,
                });
            }
        }
    }

    /// Calculator 1: Cavalry Gun Raids.
    /// Detects enemy artillery (visible now or spotted within last 2 turns) guarded by `<= 1` foot/horse.
    /// Precomputes full `Move -> Carbine Volley` sequences.
    fn plan_cavalry_raids(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if sit.pool <= 0 {
            return;
        }
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind != Kind::Cavalry || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 || !self.can_attack(p, i) {
                continue;
            }
            if self.targets(p, i).iter().any(|&t| self.units[t].kind == Kind::Artillery) {
                continue; // Already in range of a gun; volley calculator handles firing at it.
            }
            for (db, cost, pos) in self.ai_dests(p, i) {
                if self.moves_left(p, i) <= cost {
                    continue;
                }
                let Some((gid, gb)) = self.mx_gun_near(sit.team, db, 1) else { continue };
                let guards = self
                    .units
                    .iter()
                    .filter(|v| {
                        v.team != sit.team && v.kind != Kind::Artillery && {
                            let vb = self.block_of(v.x, v.y);
                            (vb.0 - db.0).abs().max((vb.1 - db.1).abs()) <= 1
                        }
                    })
                    .count();
                if guards > 1 {
                    continue;
                }
                let mut steps = vec![MxStep::Move(u.id, pos.0, pos.1)];
                // If the gun is visible right now, chain the immediate carbine strike!
                if self.idx(gid).is_some() {
                    steps.push(MxStep::Volley(vec![u.id], gid));
                }
                out.push(CandidatePlan {
                    kind: PlanKind::CavalryRaid,
                    label: format!("Cavalry raid on enemy art#{gid} at ({},{})", gb.0, gb.1),
                    steps,
                    priority_tier: 1,
                });
                if out.len() >= 3 {
                    return;
                }
            }
        }
    }

    /// Calculator 2: Converging Combined-Arms Volleys (`Move` movers into range + trimmed `Volley`).
    /// Generates distinct candidate plans across different viable enemy target blocks (e.g., dense
    /// infantry block vs. exposed flank cavalry vs. enemy battery) so hardware entropy can choose
    /// which sector to crush without telegraphing a deterministic target priority.
    fn plan_converging_volleys(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        let pool = sit.pool.max(0) as usize;
        if pool < 2 || p.i("block_attack") == 0 || sit.enemy_blocks.is_empty() {
            return;
        }
        let mut block_plans: Vec<(f32, CandidatePlan)> = vec![];

        for &tb in &sit.enemy_blocks {
            let hits = |b: &Self, v: &[usize]| {
                v.iter().any(|&t| {
                    let e = &b.units[t];
                    e.team != sit.team && squares_at(e.kind, e.x, e.y).any(|(sx, sy)| b.block_of(sx, sy) == tb)
                })
            };
            let mut cand: Vec<(f32, usize, (i32, i32), Option<(i32, i32)>)> = vec![];
            let mut taken: Vec<(i32, i32)> = vec![];

            for &i in &sit.mine {
                let u = &self.units[i];
                if !self.can_attack(p, i) {
                    continue;
                }
                if hits(self, &self.targets(p, i)) {
                    let ub = self.ai_blk(i);
                    cand.push((self.mx_volley_value(p, sit.team, &[(i, ub)], tb), i, ub, None));
                    continue;
                }
                let after = p.cati(&[u.kind.key(), "_attack_after_move"]) != 0;
                // Artillery has budget 1 (cannot move and fire); foot/horse can move in and fire.
                if u.kind == Kind::Artillery || u.attacks > 0 || !after || self.travel_left(p, i) <= 0 || self.moves_left(p, i) < 2 {
                    continue;
                }
                let ml = self.moves_left(p, i);
                let sq = self
                    .reachable(p, i)
                    .into_iter()
                    .filter(|&((x, y), c)| {
                        ml > c
                            && !taken.contains(&(x, y))
                            && self.mx_move_safe(p, sit, i, x, y, true)
                            && hits(self, &self.targets_from(p, sit.team, u.kind, x, y))
                    })
                    .min_by_key(|&((x, y), c)| {
                        let db = self.block_of(x, y);
                        let crowd = *sit.occ_own.get(&db).unwrap_or(&0);
                        (c, crowd.max(2), x, y)
                    });
                if let Some(((x, y), _)) = sq {
                    let db = self.block_of(x, y);
                    let hp = u.hp.max(1) as f32;
                    let danger = self.mx_total_danger(p, sit.team, u.kind, db) / hp;
                    let val = self.mx_volley_value(p, sit.team, &[(i, db)], tb) - 0.35 * danger;
                    if val > 0.05 || sit.food_urgent {
                        cand.push((val, i, db, Some((x, y))));
                        taken.push((x, y));
                    }
                }
            }

            cand.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            cand.truncate(pool);
            // Require at least 2 shooters with at least 1 unit converging into range.
            if cand.len() < 2 || !cand.iter().any(|c| c.3.is_some()) {
                continue;
            }

            // Trim overkill shooters so Marshal saves attacks and powder for a second target block!
            let sh: Vec<(usize, (i32, i32), bool)> = cand.iter().map(|c| (c.1, c.2, c.3.is_some())).collect();
            let keep = self.mx_trim(p, sit.team, &sh, tb);
            let trimmed: Vec<_> = keep.into_iter().map(|k| cand[k]).collect();
            if !trimmed.iter().any(|c| c.3.is_some()) {
                // After trimming, in-place shooters alone suffice -> let `plan_in_place_volleys` handle it cleanly.
                continue;
            }

            let group: Vec<(usize, (i32, i32))> = trimmed.iter().map(|c| (c.1, c.2)).collect();
            let val = self.mx_volley_value(p, sit.team, &group, tb);
            let mover_risk: f32 = trimmed
                .iter()
                .filter(|c| c.3.is_some())
                .map(|c| 0.35 * self.mx_total_danger(p, sit.team, self.units[c.1].kind, c.2) / self.units[c.1].hp.max(1) as f32)
                .sum();
            let net = val - mover_risk;
            if net <= 0.4 && !sit.food_urgent {
                continue;
            }
            let Some(&target_idx) = self.mx_victims(sit.team, tb).first() else { continue };
            let target_id = self.units[target_idx].id;

            let mut steps = vec![];
            for &(_, idx, _, mv) in &trimmed {
                if let Some((x, y)) = mv {
                    steps.push(MxStep::Move(self.units[idx].id, x, y));
                }
            }
            let shooter_ids: Vec<u32> = trimmed.iter().map(|c| self.units[c.1].id).collect();
            steps.push(MxStep::Volley(shooter_ids, target_id));

            let victims_n = self.mx_victims(sit.team, tb).len();
            let has_gun = self.mx_victims(sit.team, tb).iter().any(|&v| self.units[v].kind == Kind::Artillery);
            let tag = if has_gun {
                "enemy battery"
            } else if victims_n >= 3 {
                "dense formation"
            } else {
                "vanguard block"
            };
            block_plans.push((
                net + victims_n as f32 * 1.5,
                CandidatePlan {
                    kind: PlanKind::ConvergingVolley,
                    label: format!("Converge {} units on {} ({},{})", trimmed.len(), tag, tb.0, tb.1),
                    steps,
                    priority_tier: 1,
                },
            ));
        }

        block_plans.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(top_score) = block_plans.first().map(|x| x.0) {
            // Keep up to 3 genuinely strong target-block volley plans so entropy votes among real tactical options.
            for (sc, pl) in block_plans.into_iter().filter(|(s, _)| *s >= top_score * 0.60).take(3) {
                let _ = sc;
                out.push(pl);
            }
        }
    }

    /// Calculator 3: In-Place Coordinated Volleys (trimmed for overkill).
    /// Proposes immediate volleys from units already in range across viable target blocks.
    fn plan_in_place_volleys(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if sit.pool <= 0 || sit.enemy_blocks.is_empty() {
            return;
        }
        let able: Vec<usize> = sit.mine.iter().copied().filter(|&i| self.can_attack(p, i)).collect();
        if able.is_empty() {
            return;
        }
        let mut volley_opts: Vec<(f32, CandidatePlan)> = vec![];

        for &tb in &sit.enemy_blocks {
            let mut sh: Vec<(f32, usize)> = able
                .iter()
                .copied()
                .filter(|&i| {
                    self.targets(p, i).iter().any(|&t| {
                        let e = &self.units[t];
                        squares_at(e.kind, e.x, e.y).any(|(sx, sy)| self.block_of(sx, sy) == tb)
                    })
                })
                .map(|i| (self.mx_volley_value(p, sit.team, &[(i, self.ai_blk(i))], tb), i))
                .collect();
            if sh.is_empty() {
                continue;
            }
            sh.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            sh.truncate(sit.pool as usize);

            let raw_group: Vec<(usize, (i32, i32), bool)> = sh.iter().map(|&(_, i)| (i, self.ai_blk(i), false)).collect();
            let keep = self.mx_trim(p, sit.team, &raw_group, tb);
            let group: Vec<(usize, (i32, i32))> = keep.iter().map(|&k| (raw_group[k].0, raw_group[k].1)).collect();
            let val = self.mx_volley_value(p, sit.team, &group, tb);
            if val <= 0.05 {
                continue;
            }
            let Some(&target_idx) = self.mx_victims(sit.team, tb).first() else { continue };
            let ids: Vec<u32> = group.iter().map(|&(i, _)| self.units[i].id).collect();
            let tid = self.units[target_idx].id;

            volley_opts.push((
                val,
                CandidatePlan {
                    kind: if sit.gun_advantage || sit.outnumbered {
                        PlanKind::HoldSkirmish
                    } else {
                        PlanKind::ConvergingVolley
                    },
                    label: format!("Fire trimmed {}-unit volley on ({},{})", ids.len(), tb.0, tb.1),
                    steps: vec![MxStep::Volley(ids, tid)],
                    priority_tier: 1,
                },
            ));
        }

        volley_opts.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(top) = volley_opts.first().map(|x| x.0) {
            for (_, pl) in volley_opts.into_iter().filter(|(v, _)| *v >= top * 0.65).take(3) {
                out.push(pl);
            }
        }
    }

    /// Calculator 4: Verified Endgame Gun Hunt.
    /// Once the enemy foot/horse screen is broken, marches foot and horse directly to 1 block
    /// away from **verified** enemy guns (visible now, spotted within `HUNT_MEMORY` turns, or
    /// confirmed remaining by `brought_art - kills_art > 0`). Never chases phantom ghost guns
    /// once all enemy artillery has been destroyed!
    fn plan_gun_hunt(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if std::env::var("MX_NOHUNT").is_ok() || !sit.enemy_screen_broken {
            return;
        }
        let t = (sit.team - 1) as usize;
        let brought_art = p.team(sit.foe, "artillery");
        let left_art = (brought_art - self.mem[t].kills[2]).max(sit.foe_visible_guns as i32);
        if left_art <= 0 {
            return; // Every enemy gun is confirmed destroyed: do not chase stale lane echoes!
        }

        let mut guns: Vec<(i32, i32)> = sit
            .foes
            .iter()
            .filter(|&&j| self.units[j].kind == Kind::Artillery)
            .map(|&j| self.ai_blk(j))
            .collect();
        guns.extend(
            self.mem[t]
                .seen
                .iter()
                .filter(|s| s.kind == Kind::Artillery && self.turn.saturating_sub(s.turn) <= HUNT_MEMORY)
                .map(|s| s.block),
        );
        if guns.is_empty() && !super::mem_off() {
            for col in 0..(self.cols / self.bw).max(1) {
                if let Some((_, row)) = self.mem[t].suspected(col, self.turn) {
                    guns.push((col, row));
                }
            }
        }
        if guns.is_empty() {
            return;
        }

        let near = |b: (i32, i32)| guns.iter().map(|&g| (b.0 - g.0).abs().max((b.1 - g.1).abs())).min().unwrap_or(99);
        let mut hunters: Vec<(i32, u32, (i32, i32), (i32, i32))> = vec![];

        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            if !self.targets(p, i).is_empty() {
                continue; // Already has a target in range (gun or last enemy soldier): shoot it!
            }
            let here = near(self.ai_blk(i));
            let mut best_sq: Option<(i32, i32, (i32, i32), (i32, i32))> = None;
            for (db, cost, pos) in self.ai_dests(p, i) {
                let d = near(db);
                let dist = if d == 0 { 1 } else { d };
                if dist < here || (here == 0 && dist == 1) {
                    if best_sq.map(|b| (dist, cost) < (b.0, b.1)).unwrap_or(true) {
                        best_sq = Some((dist, cost, db, pos));
                    }
                }
            }
            if let Some((dist, _, db, pos)) = best_sq {
                hunters.push((dist, u.id, db, pos));
            }
        }

        if hunters.is_empty() {
            return;
        }
        hunters.sort_by_key(|h| h.0);
        // Build up to 2 multi-unit hunt advance plans (closest hunters first, or wing split).
        let steps_a: Vec<MxStep> = hunters.iter().take(3).map(|&(_, id, _, pos)| MxStep::Move(id, pos.0, pos.1)).collect();
        out.push(CandidatePlan {
            kind: PlanKind::GunHunt,
            label: format!("Gun hunt: {} hunter(s) close on remaining enemy artillery (~{left_art} left)", steps_a.len()),
            steps: steps_a,
            priority_tier: 2,
        });
        if hunters.len() >= 2 {
            let steps_b: Vec<MxStep> = hunters.iter().rev().take(2).map(|&(_, id, _, pos)| MxStep::Move(id, pos.0, pos.1)).collect();
            out.push(CandidatePlan {
                kind: PlanKind::GunHunt,
                label: "Gun hunt: secondary column envelops enemy battery".to_string(),
                steps: steps_b,
                priority_tier: 2,
            });
        }
    }

    /// Calculator 4b: foot / horse standing in a lane where enemy guns (seen or remembered) can
    /// hit them, with no enemy foot or horse close by. Three options are scored over the next
    /// turns in expected volleys taken (times the guns in the lane):
    ///  - Advance up the lane to the block next to the guns (guns cannot fire at the next
    ///    block, and foot/horse fire there freely). Each stop on the way costs one volley if
    ///    the enemy sees it (within `fog_range` of the guns) or 1/k if it is a blind guess among
    ///    k rows. Cavalry (2 blocks a move) can skip the seen stop entirely.
    ///  - Step aside into a lane the guns do not reach: no loss, but the guns live on. Worth
    ///    more when the enemy is nearly out of powder (estimated from shots fired at us),
    ///    less when our food is about to run out.
    ///  - Hold: keeps taking fire (only taken when nothing else is possible).
    /// With own guns able to shell that battery (circumstance 2) the advance gets fire support
    /// and the logic decides. Without (circumstance 1), when advance and step-aside score
    /// within 10% the choice goes to a hardware-entropy vote.
    fn plan_gun_lane_response(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        // only once the lanes hold just enemy guns: while enemy foot/horse may still be out
        // there, the battle plans (volleys, echelon, screens) run the advance
        if !sit.enemy_screen_broken {
            return;
        }
        let team = sit.team;
        let foe = sit.foe;
        let lo = p.i("art_min_range").max(1);
        let hi_e = p.i(&format!("art_range_g{}", p.team(foe, "gunpowder").clamp(1, 4)));
        let fog = p.i("fog_range").max(0);
        let blind_k = (hi_e - fog).max(1) as f32;
        let fwd_row = |r: i32| if team == 1 { r } else { -r };
        // battery in lane `col` ahead of block row `row`: (guns, gun block row)
        let battery = |col: i32, row: i32| -> Option<(f32, i32)> {
            let vis: Vec<i32> = sit
                .foes
                .iter()
                .filter(|&&j| self.units[j].kind == Kind::Artillery)
                .map(|&j| self.ai_blk(j))
                .filter(|b| b.0 == col && fwd_row(b.1) > fwd_row(row))
                .map(|b| b.1)
                .collect();
            let mem = self.mem[(team - 1) as usize].suspected(col, self.turn).filter(|s| fwd_row(s.1) > fwd_row(row));
            if let Some(&r) = vis.iter().min_by_key(|&&r| (r - row).abs()) {
                Some(((vis.len() as f32).max(mem.map(|m| m.0).unwrap_or(0.0)), r))
            } else {
                mem
            }
        };
        // expected volleys taken standing `d` blocks from the guns
        let stop_loss = |d: i32, seen: bool| -> f32 {
            if d < lo || d > hi_e {
                0.0
            } else if seen || d <= fog {
                1.0
            } else {
                1.0 / blind_k
            }
        };
        let shots_left = self.foe_gun_shots_left(p, team);
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            let b = self.ai_blk(i);
            // a fight is on: the other calculators handle it
            if sit.foes.iter().any(|&j| self.units[j].kind != Kind::Artillery && bdist(p, self.ai_blk(j), b) <= 2) {
                continue;
            }
            let Some((g, grow)) = battery(b.0, b.1) else { continue };
            if g < 0.5 {
                continue;
            }
            let d0 = (grow - b.1).abs();
            // vision is symmetric: they see us only if we see one of theirs within fog range
            let seen_now = sit.foes.iter().any(|&j| {
                let vb = self.ai_blk(j);
                (vb.0 - b.0).abs().max((vb.1 - b.1).abs()) <= fog
            });
            let hold_loss = stop_loss(d0, seen_now);
            if hold_loss <= 0.0 {
                continue; // not under that battery's fire
            }
            let mv = if u.kind == Kind::Cavalry { 2 } else { 1 };
            let support = sit.mine.iter().any(|&k| {
                let a = &self.units[k];
                a.kind == Kind::Artillery && {
                    let ab = self.ai_blk(k);
                    let (alo, ahi) = Self::range(p, a);
                    let d = (grow - ab.1).abs();
                    ab.0 == b.0 && d >= alo && d <= ahi
                }
            });
            let dests = self.ai_dests(p, i);
            // advance: the furthest step up the lane toward the guns (never past the next block)
            let adv = dests
                .iter()
                .filter(|(db, _, _)| db.0 == b.0 && (grow - db.1).abs() >= 1 && (grow - db.1).abs() < d0)
                .min_by_key(|(db, _, _)| (grow - db.1).abs())
                .copied();
            let score_adv = adv.map(|(db, _, _)| {
                let mut d = (grow - db.1).abs();
                let mut loss = stop_loss(d, false);
                let mut turns = 1;
                while d > 1 {
                    d = (d - mv).max(1);
                    loss += stop_loss(d, false);
                    turns += 1;
                }
                let gain = 1.5 / (1.0 + 0.25 * (turns - 1) as f32) + if support { 2.0 } else { 0.0 };
                g * (gain - loss)
            });
            // step aside: a block in another lane out of reach of known batteries
            let aside = dests
                .iter()
                .filter(|(db, _, _)| {
                    db.0 != b.0
                        && battery(db.0, db.1).map(|(g2, r2)| g2 < 0.5 || stop_loss((r2 - db.1).abs(), false) <= 0.0).unwrap_or(true)
                        && !sit.foes.iter().any(|&j| self.units[j].kind != Kind::Artillery && bdist(p, self.ai_blk(j), *db) <= 1)
                })
                .max_by_key(|(db, _, _)| fwd_row(db.1))
                .copied();
            let score_aside = aside.map(|_| {
                let mut s = 0.5;
                if shots_left.map(|n| (n as f32) <= 2.0 * g).unwrap_or(false) {
                    s += g; // the guns are nearly dry: let them run out
                }
                if sit.food_urgent {
                    s -= g; // no time to wait
                }
                s
            });
            let score_hold = -g * hold_loss;
            let mut opts: Vec<(f32, &str, (i32, i32), PlanKind)> = vec![];
            if let (Some(s), Some((db, _, pos))) = (score_adv, adv) {
                opts.push((s, "advance on", pos, PlanKind::GunHunt));
                let _ = db;
            }
            if let (Some(s), Some((_, _, pos))) = (score_aside, aside) {
                opts.push((s, "step aside from", pos, PlanKind::HoldSkirmish));
            }
            if opts.is_empty() {
                continue; // hold (score_hold) is all that is left: nothing to plan
            }
            let best = opts.iter().map(|o| o.0).fold(f32::MIN, f32::max);
            let margin = 0.1 * best.abs().max(0.5);
            let tied: Vec<usize> = (0..opts.len()).filter(|&k| best - opts[k].0 <= margin).collect();
            let entropy = !support && tied.len() > 1;
            let k = if entropy { tied[ai_rand_below(tied.len())] } else { tied[0] };
            let (s, verb, pos, kind) = opts[k];
            let scores: Vec<String> = opts.iter().map(|o| format!("{} {:.2}", o.1, o.0)).collect();
            let how = if entropy { "tie, entropy vote" } else if support { "gun support: logic" } else { "logic" };
            out.push(CandidatePlan {
                kind,
                label: format!(
                    "{}#{} {verb} ~{g:.1} gun(s) at row {grow} ({how}; {}; hold {score_hold:.2}; {}; picked {s:.2})",
                    &u.kind.name()[..3],
                    u.id,
                    scores.join(", "),
                    if seen_now { "seen" } else { "blind fire" }
                ),
                steps: vec![MxStep::Move(u.id, pos.0, pos.1)],
                priority_tier: 2,
            });
        }
    }

    /// Calculator 4c: spotter denial. Vision is symmetric (fog_range blocks from any unit), so
    /// an enemy foot/horse unit we can see within fog range of one of our guns is spotting that
    /// gun for the enemy batteries, which sit back and shift lanes to fire aimed volleys at it.
    /// While enemy guns remain (by the kill count), the logic builds two plans per spotted gun:
    ///  - plan 1 kill the spotter: a volley on it by every unit that can hit it now;
    ///  - plan 2 move the gun out of the spotter's sight (no visible enemy foot/horse within
    ///    fog range of the new block), preferring a lane with no known enemy guns.
    /// The logic decides when one is clearly right (the volley is expected to kill: plan 1;
    /// nobody can hit the spotter: plan 2; the gun cannot get out of sight: plan 1); otherwise
    /// Marshal's entropy votes. Tier 1: a spotted gun is about to take an aimed battery volley.
    fn plan_spotter_denial(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        let team = sit.team;
        let t = (team - 1) as usize;
        let foe_guns_left = p.team(sit.foe, "artillery") - self.mem[t].kills[2];
        if foe_guns_left <= 0 {
            return;
        }
        let fog = p.i("fog_range").max(0);
        let cheb = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        let spotters_of = |blk: (i32, i32)| -> Vec<usize> {
            sit.foes.iter().copied().filter(|&j| self.units[j].kind != Kind::Artillery && cheb(self.ai_blk(j), blk) <= fog).collect()
        };
        let mut done_spotters: Vec<u32> = vec![];
        for &i in &sit.mine {
            let g = &self.units[i];
            if g.kind != Kind::Artillery {
                continue;
            }
            let gb = self.ai_blk(i);
            let spots = spotters_of(gb);
            if spots.is_empty() {
                continue;
            }
            // the spotter that our units can hit hardest
            let mut best_kill: Option<(f32, f32, usize, Vec<u32>)> = None; // (dmg, hp, spotter idx, shooter ids)
            for &j in &spots {
                let tb = self.ai_blk(j);
                let shooters: Vec<usize> = sit.mine.iter().copied().filter(|&k| self.targets(p, k).contains(&j)).collect();
                if shooters.is_empty() {
                    continue;
                }
                let sh: Vec<(usize, (i32, i32))> = shooters.iter().map(|&k| (k, self.ai_blk(k))).collect();
                let dmg = self.mx_expected_block_dmg(p, team, &sh, tb);
                let hp = self.mx_victims(team, tb).iter().map(|&v| self.units[v].hp.max(0)).sum::<i32>() as f32;
                if best_kill.as_ref().map(|b| dmg > b.0).unwrap_or(true) {
                    best_kill = Some((dmg, hp, j, shooters.iter().map(|&k| self.units[k].id).collect()));
                }
            }
            // a block out of every visible spotter's sight, not next to enemy foot/horse
            let lane_guns = |col: i32| -> f32 {
                let vis = sit.foes.iter().filter(|&&j| self.units[j].kind == Kind::Artillery && self.ai_blk(j).0 == col).count() as f32;
                vis.max(self.mem[t].suspected(col, self.turn).map(|s| s.0).unwrap_or(0.0))
            };
            let hide = if g.attacks == 0 && self.travel_left(p, i) > 0 {
                self.ai_dests(p, i)
                    .into_iter()
                    .filter(|(db, _, _)| *db != gb && spotters_of(*db).is_empty())
                    .min_by(|a, b| lane_guns(a.0 .0).partial_cmp(&lane_guns(b.0 .0)).unwrap_or(std::cmp::Ordering::Equal))
            } else {
                None
            };
            let kill_plan = best_kill.as_ref().filter(|b| !done_spotters.contains(&self.units[b.2].id));
            let (pick_kill, how) = match (kill_plan, hide) {
                (None, None) => continue,
                (Some(_), None) => (true, "logic: the gun cannot get out of sight"),
                (None, Some(_)) => (false, "logic: nobody can hit the spotter"),
                (Some(k), Some(_)) if k.0 >= k.1 => (true, "logic: the volley is expected to kill"),
                (Some(_), Some(_)) => (!super::cached_vote((team, g.id, self.turn)), "entropy vote"),
            };
            let sp_names: Vec<String> = spots.iter().map(|&j| format!("{}#{}", &self.units[j].kind.name()[..3], self.units[j].id)).collect();
            if pick_kill {
                let (dmg, hp, j, ids) = kill_plan.cloned().unwrap();
                done_spotters.push(self.units[j].id);
                out.push(CandidatePlan {
                    kind: PlanKind::ConvergingVolley,
                    label: format!(
                        "Spotter denial: art#{} at ({},{}) is seen by {}; plan 1 kill spotter {}#{} (exp {dmg:.0} dmg vs {hp:.0} hp) chosen [{how}]",
                        g.id, gb.0, gb.1, sp_names.join("+"), &self.units[j].kind.name()[..3], self.units[j].id
                    ),
                    steps: vec![MxStep::Volley(ids, self.units[j].id)],
                    priority_tier: 1,
                });
            } else {
                let (db, _, pos) = hide.unwrap();
                out.push(CandidatePlan {
                    kind: PlanKind::BatteryScreen,
                    label: format!(
                        "Spotter denial: art#{} at ({},{}) is seen by {}; plan 2 move out of sight to ({},{}) chosen [{how}]",
                        g.id, gb.0, gb.1, sp_names.join("+"), db.0, db.1
                    ),
                    steps: vec![MxStep::Move(g.id, pos.0, pos.1)],
                    priority_tier: 1,
                });
            }
        }
    }

    /// Calculator 5: Battery Lane Alignment & Infantry Gun-Screening.
    /// Detects idle guns with no targets in their column (and moves them into an active enemy or
    /// counter-battery column, or backs them away from adjacent enemy foot/horse), and pairs
    /// unacted infantry to step in front of unscreened friendly guns.
    fn plan_battery_and_screen(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        // 5a. Reposition pressed or blind-lane artillery (never move a gun that already has targets!).
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind != Kind::Artillery || self.travel_left(p, i) <= 0 || !self.targets(p, i).is_empty() {
                continue;
            }
            let cb = self.ai_blk(i);
            let pressed = sit.foes.iter().any(|&j| self.units[j].kind != Kind::Artillery && bdist(p, self.ai_blk(j), cb) <= 1);
            let cur_lanes = self.ai_lanes(p, i, cb);
            // lane need: suspected unseen guns still in a lane (memory clears a lane that went
            // silent for a whole enemy turn, so a cleared lane needs no support)
            // Only counted when the suspected gun row is within this gun's reach from `at`: a
            // battery one row beyond range is answered by stepping a row forward, not by shelling
            // the empty row in front of it.
            let (glo, ghi) = Self::range(p, u);
            let lane_need = |at: (i32, i32)| -> f32 {
                if super::mem_off() {
                    return 0.0;
                }
                match self.mem[(sit.team - 1) as usize].suspected(at.0, self.turn) {
                    Some((g, row)) => {
                        let d = (row - at.1).abs();
                        if d >= glo && d <= ghi { g } else { 0.0 }
                    }
                    None => 0.0,
                }
            };
            let cur_mem_lane = lane_need(cb);
            if !pressed && cur_lanes > 0 {
                continue; // Already aligned with a live target lane: stay planted to fire!
            }
            let mut best_dests: Vec<(f32, (i32, i32), (i32, i32))> = vec![];

            for (db, _cost, pos) in self.ai_dests(p, i) {
                let still_pressed = sit.foes.iter().any(|&j| self.units[j].kind != Kind::Artillery && bdist(p, self.ai_blk(j), db) <= 1);
                if still_pressed {
                    continue;
                }
                let new_lanes = self.ai_lanes(p, i, db);
                let mem_lane = lane_need(db);
                let gain = (new_lanes - cur_lanes) as f32 * 3.0 + (mem_lane - cur_mem_lane) * 2.0 + if pressed { 5.0 } else { 0.0 };
                // a gun already serving a suspected lane only shifts for a clearly needier one
                // (half a gun or more): moving costs a turn of fire
                if gain >= 1.0 || (gain > 0.0 && cur_mem_lane <= 0.0) {
                    best_dests.push((gain, db, pos));
                }
            }
            if best_dests.is_empty() {
                continue;
            }
            // the lane that needs the gun most wins; equal or nearly equal needs (within 10%)
            // are put to a hardware-entropy vote (e.g. shift left vs shift right)
            let best = best_dests.iter().map(|d| d.0).fold(0.0f32, f32::max);
            let mut top: Vec<(f32, (i32, i32), (i32, i32))> = best_dests.iter().copied().filter(|d| d.0 >= best * 0.9).collect();
            top.sort_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)));
            top.dedup_by_key(|d| d.1 .0); // one destination per lane
            let k = if top.len() > 1 { ai_rand_below(top.len()) } else { 0 };
            let (g, db, pos) = top[k];
            let vote = if top.len() > 1 {
                let lanes: Vec<String> = top.iter().map(|d| format!("lane {} ({:.1})", d.1 .0, d.0)).collect();
                format!(", entropy vote among {}", lanes.join(" / "))
            } else {
                String::new()
            };
            // In a salvo exchange (its lane holds reachable suspected guns, or took or traded
            // fire in the last 2 turns) and not pressed: the logic has built two plans,
            //   plan 1 stay in lane and continue the salvo exchange,
            //   plan 2 shift lane (the destination above);
            // hardware entropy votes between them, once per gun per turn.
            let mut vote = vote;
            let lane_hot = self.mem[(sit.team - 1) as usize]
                .lanes
                .get(cb.0.max(0) as usize)
                .map(|l| l.guns > 0.0 && !l.silent && self.turn.saturating_sub(l.turn) <= 2)
                .unwrap_or(false);
            if !pressed && (cur_mem_lane > 0.0 || lane_hot) {
                let (shift, fresh) = super::gun_stay_or_shift_vote(sit.team, u.id, self.turn);
                if fresh {
                    super::pending_note(format!(
                        "T{} [AI] art#{} gun-lane entropy vote: plan 1 stay in lane {} and continue the salvo exchange (need {:.1}) | plan 2 shift to lane {} (need +{g:.1}) -> plan {}",
                        sit.team,
                        u.id,
                        cb.0,
                        cur_mem_lane,
                        db.0,
                        if shift { 2 } else { 1 }
                    ));
                }
                if !shift {
                    continue; // stay: the gun keeps firing from its lane
                }
                vote += ", gun-lane vote: shift";
            }
            out.push(CandidatePlan {
                kind: PlanKind::BatteryScreen,
                label: format!("Shift idle art#{} to firing lane ({},{}) need {g:.1}{vote}", u.id, db.0, db.1),
                steps: vec![MxStep::Move(u.id, pos.0, pos.1)],
                priority_tier: 2,
            });
        }

        // 5b. Screen unscreened friendly artillery with nearby infantry. The screen's distance
        // follows the master strategy: 1 block away (gap block) or right in front of the gun.
        let gap = if self.mx_master[(sit.team - 1) as usize] == 1 { 2 } else { 1 };
        let by_max = self.rows / self.bh;
        let mut unscreened_guns: Vec<(i32, i32)> = sit
            .mine
            .iter()
            .filter(|&&i| self.units[i].kind == Kind::Artillery)
            .map(|&i| self.ai_blk(i))
            .filter(|&gb| {
                let front = (gb.0, gb.1 + sit.fwd * gap);
                !sit.mine.iter().any(|&k| self.units[k].kind != Kind::Artillery && self.ai_blk(k) == front)
            })
            .collect();
        unscreened_guns.sort();
        unscreened_guns.dedup();

        for gb in unscreened_guns {
            let screen_blk = (gb.0, gb.1 + sit.fwd * gap);
            if screen_blk.1 < 0 || screen_blk.1 >= by_max {
                continue;
            }
            for &i in &sit.mine {
                let u = &self.units[i];
                if u.kind != Kind::Infantry || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                    continue;
                }
                if self.ai_blk(i) == screen_blk {
                    continue;
                }
                if let Some(&(_, _, pos)) = self.ai_dests(p, i).iter().find(|&&(db, _, pos)| db == screen_blk && self.mx_move_safe(p, sit, i, pos.0, pos.1, false)) {
                    out.push(CandidatePlan {
                        kind: PlanKind::BatteryScreen,
                        label: format!("Screen battery at ({},{}) with inf#{}", gb.0, gb.1, u.id),
                        steps: vec![MxStep::Move(u.id, pos.0, pos.1)],
                        priority_tier: 2,
                    });
                    break;
                }
            }
        }
    }

    /// Calculator 6: Flank Sweeps.
    /// Identifies the side columns (`col 0` and `col max`) with low unseen-gun danger (`< 1.0`)
    /// and generates coordinated 2-unit wing advances (cavalry + supporting infantry) down an open flank.
    fn plan_flank_sweeps(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if (sit.gun_advantage && !sit.food_urgent && self.turn < 6) || sit.foes.is_empty() {
            return; // When holding a gun advantage early, let the enemy march into our guns!
        }
        let max_col = (self.cols / self.bw - 1).max(0);
        let wings = if max_col > 0 { vec![0, max_col] } else { vec![0] };

        for wing in wings {
            if !super::mem_off() && !sit.food_urgent {
                if let Some((g, _)) = self.mem[(sit.team - 1) as usize].suspected(wing, self.turn) {
                    if g >= 1.5 {
                        continue; // Heavy unseen battery in this wing: skip flank sweep here.
                    }
                }
            }
            let mut steps = vec![];
            for &i in &sit.mine {
                let u = &self.units[i];
                if u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                    continue;
                }
                if !self.targets(p, i).is_empty() {
                    continue;
                }
                let cb = self.ai_blk(i);
                if (cb.0 - wing).abs() > 1 {
                    continue;
                }
                let g_now = self.ai_gap(p, i, cb);
                let best = self
                    .ai_dests(p, i)
                    .into_iter()
                    .filter(|&(db, _, pos)| {
                        db.0 == wing
                            && (db.1 - cb.1) * sit.fwd > 0
                            && *sit.occ_own.get(&db).unwrap_or(&0) < 3
                            && self.mx_move_safe(p, sit, i, pos.0, pos.1, false)
                            && self.ai_gap(p, i, db) < g_now
                    })
                    .min_by_key(|&(db, cost, _)| (self.ai_gap(p, i, db), cost));
                if let Some((_, _, pos)) = best {
                    steps.push(MxStep::Move(u.id, pos.0, pos.1));
                    if steps.len() >= 2 {
                        break;
                    }
                }
            }
            if !steps.is_empty() {
                let side_name = if wing == 0 { "left wing (col 0)" } else { "right wing" };
                out.push(CandidatePlan {
                    kind: PlanKind::FlankSweep,
                    label: format!("Flank sweep down {side_name} ({} unit(s))", steps.len()),
                    steps,
                    priority_tier: 2,
                });
            }
        }
    }

    /// Calculator 7: Echelon Advance.
    /// Advances unacted infantry/cavalry toward firing range without over-stacking blocks (`< 3` per block)
    /// and avoiding high-threat kill zones. Produces up to 2 distinct column/unit advance plans.
    fn plan_echelon_advance(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if sit.foes.is_empty() {
            return;
        }
        // If we out-gun the enemy and are not ahead in total power or pressed by turn/food clock, hold line!
        if sit.gun_advantage && sit.power_ratio < 1.25 && !sit.food_urgent && self.turn < 10 {
            return;
        }

        let mut movers: Vec<(f32, u32, (i32, i32), (i32, i32))> = vec![];
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            if !self.targets(p, i).is_empty() {
                continue;
            }
            let cb = self.ai_blk(i);
            let g_now = self.ai_gap(p, i, cb);
            if g_now <= 0 {
                continue;
            }
            let hp = u.hp.max(1) as f32;
            let mut best: Option<(f32, (i32, i32), (i32, i32))> = None;
            for (db, cost, pos) in self.ai_dests(p, i) {
                if !self.mx_move_safe(p, sit, i, pos.0, pos.1, false) {
                    continue;
                }
                let crowd = *sit.occ_own.get(&db).unwrap_or(&0);
                if crowd >= 3 && !sit.food_urgent {
                    continue; // Avoid packing 3+ units into a cannonball soak target!
                }
                let g_new = self.ai_gap(p, i, db);
                if g_new >= g_now {
                    continue;
                }
                let danger = self.mx_total_danger(p, sit.team, u.kind, db) / hp;
                let sc = (g_now - g_new) as f32 * 1.4 - 0.55 * danger - 0.15 * crowd as f32 - 0.05 * cost as f32;
                if sc > 0.10 && best.map(|b| sc > b.0).unwrap_or(true) {
                    best = Some((sc, db, pos));
                }
            }
            if let Some((sc, db, pos)) = best {
                movers.push((sc, u.id, db, pos));
            }
        }

        if movers.is_empty() {
            return;
        }
        movers.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        // Plan A: lead echelon (top 2 safest advancing units in distinct blocks).
        let mut used_blks = vec![];
        let mut steps_a = vec![];
        for &(_, id, db, pos) in &movers {
            if !used_blks.contains(&db) {
                used_blks.push(db);
                steps_a.push(MxStep::Move(id, pos.0, pos.1));
                if steps_a.len() >= 2 {
                    break;
                }
            }
        }
        if !steps_a.is_empty() {
            out.push(CandidatePlan {
                kind: PlanKind::EchelonAdvance,
                label: format!("Echelon advance ({} unit(s) closing range)", steps_a.len()),
                steps: steps_a,
                priority_tier: 2,
            });
        }

        // Plan B: alternate column advance for entropy unpredictability.
        if movers.len() >= 3 {
            let steps_b: Vec<MxStep> = movers.iter().skip(1).take(2).map(|&(_, id, _, pos)| MxStep::Move(id, pos.0, pos.1)).collect();
            out.push(CandidatePlan {
                kind: PlanKind::EchelonAdvance,
                label: "Secondary echelon advance".to_string(),
                steps: steps_b,
                priority_tier: 2,
            });
        }
    }

    /// Calculator 8: Hold & Skirmish / Wounded Withdrawal.
    /// Pulls badly wounded front-line units (`< 50%` HP) out of high-threat blocks into safer rear blocks,
    /// or disperses overcrowded blocks (`>= 4` units) under enemy artillery fire.
    fn plan_hold_and_withdraw(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        if sit.food_urgent {
            return;
        }
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind == Kind::Artillery || self.travel_left(p, i) <= 0 {
                continue;
            }
            let cb = self.ai_blk(i);
            let maxhp = Self::stats(p, sit.team, u.kind).0.max(1) as f32;
            let now_dng = self.mx_total_danger(p, sit.team, u.kind, cb);
            let crowd = *sit.occ_own.get(&cb).unwrap_or(&1);
            let wounded = (u.hp as f32) < 0.5 * maxhp && now_dng > 1.5;
            let overpacked = crowd >= 4 && now_dng > 2.0;

            if !wounded && !overpacked {
                continue;
            }
            // Do not pull back before firing if the unit has a good shot right now!
            if self.can_attack(p, i) && !self.targets(p, i).is_empty() {
                continue;
            }

            let best = self
                .ai_dests(p, i)
                .into_iter()
                .filter(|&(db, _, _)| *sit.occ_own.get(&db).unwrap_or(&0) < 3)
                .map(|(db, _c, pos)| (self.mx_total_danger(p, sit.team, u.kind, db), db, pos))
                .filter(|&(d, _, _)| d + 1.5 < now_dng)
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

            if let Some((_, db, pos)) = best {
                let why = if wounded { "withdraw wounded" } else { "disperse crowded block for" };
                out.push(CandidatePlan {
                    kind: PlanKind::HoldSkirmish,
                    label: format!("Hold & Skirmish: {why} {}#{} to ({},{})", &u.kind.name()[..3], u.id, db.0, db.1),
                    steps: vec![MxStep::Move(u.id, pos.0, pos.1)],
                    priority_tier: 2,
                });
            }
        }
    }

    /// Calculator 9: All-Out Food-Clock Press.
    /// When our army will starve first within `FOOD_URGENT` turns, ignores lane caution and rushes
    /// every unacted combat unit forward toward the enemy.
    fn plan_all_out_press(&self, p: &Params, sit: &Situation, out: &mut Vec<CandidatePlan>) {
        let mut steps = vec![];
        for &i in &sit.mine {
            let u = &self.units[i];
            if u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            if !self.targets(p, i).is_empty() {
                continue;
            }
            let cb = self.ai_blk(i);
            let g_now = self.ai_gap(p, i, cb);
            let best = self
                .ai_dests(p, i)
                .into_iter()
                .filter(|&(db, _, _)| if !sit.foes.is_empty() { self.ai_gap(p, i, db) < g_now } else { (db.1 - cb.1) * sit.fwd > 0 })
                .min_by_key(|&(db, cost, _)| (self.ai_gap(p, i, db), cost));
            if let Some((_, _, pos)) = best {
                steps.push(MxStep::Move(u.id, pos.0, pos.1));
                if steps.len() >= 3 {
                    break;
                }
            }
        }
        if !steps.is_empty() {
            out.push(CandidatePlan {
                kind: PlanKind::AllOutPress,
                label: format!("All-Out Press: food critical, rushing {} unit(s) forward", steps.len()),
                steps,
                priority_tier: 1,
            });
        }
    }

    // =========================================================================================
    // Helpers for Entry Clearing & Nearby Gun Detection
    // =========================================================================================

    fn quiet_copy(&self) -> Self {
        let mut b = self.clone();
        b.explain = false;
        b.record = false;
        b
    }

    /// Find one unit move in row 1 (or row 2 if row 2 blocks row 1) that frees a deployment slot.
    fn mx_find_clear_entry_move(&self, p: &Params, guns: bool) -> Option<(u32, (i32, i32))> {
        let team = self.active;
        let slot = |b: &Self| {
            b.reserve
                .iter()
                .any(|u| u.team == team && (u.kind == Kind::Artillery) == guns && !b.deploy_slots(p, u.id).is_empty())
        };
        if !self.reserve.iter().any(|u| u.team == team && (u.kind == Kind::Artillery) == guns) || slot(self) {
            return None;
        }
        if let Some((_, id, pos)) = self.mx_entry_move(p, 1, &slot) {
            return Some((id, pos));
        }
        let unlocks = |b: &Self| b.mx_entry_move(p, 1, &slot).is_some();
        self.mx_entry_move(p, 2, &unlocks).map(|(_, id, pos)| (id, pos))
    }

    fn mx_entry_move(&self, p: &Params, row: i32, ok: &dyn Fn(&Self) -> bool) -> Option<(f32, u32, (i32, i32))> {
        let team = self.active;
        let mut best: Option<(f32, u32, (i32, i32))> = None;
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind == Kind::Artillery || u.attacks > 0 || self.travel_left(p, i) <= 0 || self.row_of(team, u.y) != row {
                continue;
            }
            let (id, kind, hp) = (u.id, u.kind, u.hp.max(1) as f32);
            for (db, cost, pos) in self.ai_dests(p, i) {
                if self.row_of(team, pos.1) <= row {
                    continue;
                }
                let mut b = self.quiet_copy();
                if b.do_move(p, id, pos.0, pos.1).is_err() || !ok(&b) {
                    continue;
                }
                let fires = b.idx(id).map(|k| b.can_attack(p, k) && !b.targets(p, k).is_empty()).unwrap_or(false);
                let risk = self.ai_threat(p, team, kind, db) / hp + if super::mem_off() { 0.0 } else { self.mem_danger(p, team, db) };
                let score = risk + 0.05 * cost as f32 - if fires { 0.5 } else { 0.0 };
                if best.map(|x| score < x.0).unwrap_or(true) {
                    best = Some((score, id, pos));
                }
            }
        }
        best
    }

    /// An enemy gun this side knows of (in sight now, or seen in the last 2 turns) within
    /// `reach` blocks of `blk`: `(gun_id, gun_block)`.
    fn mx_gun_near(&self, team: u8, blk: (i32, i32), reach: i32) -> Option<(u32, (i32, i32))> {
        let t = (team - 1) as usize;
        let foe = 3 - team;
        let brought_art = self.units.iter().filter(|v| v.team == foe && v.kind == Kind::Artillery).count() as i32;
        let seen_now = self
            .units
            .iter()
            .filter(|v| v.team != team && v.kind == Kind::Artillery)
            .map(|v| (v.id, self.block_of(v.x, v.y)));
        let remembered = self.mem[t]
            .seen
            .iter()
            .filter(move |s| s.kind == Kind::Artillery && self.turn.saturating_sub(s.turn) <= 2 && (brought_art > 0 || self.fogged))
            .map(|s| (s.id, s.block));
        seen_now
            .chain(remembered)
            .find(|&(_, b)| (b.0 - blk.0).abs().max((b.1 - blk.1).abs()) <= reach)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::*;

    thread_local! {
        /// Focus-fire tally of the `me` side across duels: (attack orders, units in them).
        static FOCUS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    }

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

    fn env_params(p: &mut Params) {
        if let Ok(v) = std::env::var("MX_SET") {
            for kv in v.split(',').filter(|s| !s.is_empty()) {
                if let Some((k, x)) = kv.split_once('=') {
                    p.set(k.trim(), x.trim().parse().expect("MX_SET value"));
                }
            }
        }
    }

    fn duel(style: i32, seeds: u64) -> (u32, u32, u32) {
        duel_of(11, style, seeds)
    }

    fn duel_of(me: i32, style: i32, seeds: u64) -> (u32, u32, u32) {
        let (mut w, mut d, mut l) = (0, 0, 0);
        for seed in 0..seeds {
            for marshal_team in [1u8, 2] {
                let mut p = Params::defaults();
                p.set("fog_of_war", if std::env::var("MX_FOG").is_ok() { 1.0 } else { 0.0 });
                env_params(&mut p);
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
        for s in super::AI_STYLE_IDS.iter().map(|&s| s as i32).filter(|&s| s != 11) {
            let n: u64 = std::env::var("MX_N").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
            FOCUS.with(|c| c.set((0, 0)));
            let (w, d, l) = duel(s, n);
            let (o, u) = FOCUS.with(|c| c.get());
            println!("Marshal vs {:<12} W {w:>3}  D {d:>3}  L {l:>3}   focus {:.2} units/order", ai_style_name(s), u as f32 / o.max(1) as f32);
        }
    }

    /// Headless battles with logs, set up like the window does (default params, deployment with
    /// auto placement, auto reinforce, nations). Env: MX_T1 / MX_T2 style ids (11 / 5),
    /// MX_N1 / MX_N2 nation keys (britain / france), MX_N battles (3), MX_SEED first seed (1),
    /// MX_DIR log folder (battle_logs/headless).
    /// cargo test --release --bin battle headless_battles -- --ignored --nocapture
    #[test]
    #[ignore]
    fn headless_battles() {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
        let s1: f32 = env("MX_T1", "11").parse().unwrap();
        let s2: f32 = env("MX_T2", "5").parse().unwrap();
        let (n1, n2) = (env("MX_N1", "britain"), env("MX_N2", "france"));
        let n: u64 = env("MX_N", "3").parse().unwrap();
        let seed0: u64 = env("MX_SEED", "1").parse().unwrap();
        let dir = std::path::PathBuf::from(env("MX_DIR", "battle_logs/headless"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Params::defaults();
        p.set("t1_ai_style", s1);
        p.set("t2_ai_style", s2);
        p.set("t1_ai", 1.0);
        p.set("t2_ai", 1.0);
        env_params(&mut p);
        let modes: Vec<bool> = if std::env::var("MX_PAIR").is_ok() {
            vec![false, true]
        } else {
            vec![std::env::var("MX_ENTROPY").is_ok()]
        };
        for entropy in modes {
            let tag = if entropy { "entropy" } else { "seed" };
            let (mut w1, mut w2, mut dr) = (0, 0, 0);
            let mut dec_tot = [[0u32; 4]; 2];
            for k in 0..n {
                let seed = seed0 + k;
                if entropy {
                    set_entropy(true);
                } else {
                    seed_rng(seed * 7919 + 13);
                }
                // every AI decision roll uses hardware entropy (all scripts); the seed only drives
                // the combat dice. MX_AISEED keeps the AI rolls on the seed too (reproducible runs)
                set_ai_entropy(std::env::var("MX_AISEED").is_err());
                let mut b = Battle::new(&p);
                b.apply_nation(1, Some(&n1));
                b.apply_nation(2, Some(&n2));
                b.begin_deployment();
                b.auto_place(&p, 1).ok();
                b.auto_place(&p, 2).ok();
                b.finish_deployment(&p).unwrap();
                b.auto_reinforce = [true, true];
                b.record = true;
                b.explain = true;
                super::super::take_decisions();
                b.run_to_end(&p);
                b.view_flush();
                let dec = super::super::take_decisions();
                for t in 0..2 {
                    for k in 0..4 {
                        dec_tot[t][k] += dec[t][k];
                    }
                }
                let dec_line = |t: usize| {
                    let d = dec[t];
                    format!("plans logic {} / entropy {}, inner choices logic {} / entropy {}", d[0], d[1], d[2], d[3])
                };
                let marshal_teams: Vec<usize> = [(0usize, s1), (1, s2)].iter().filter(|x| x.1 as i32 == 11).map(|x| x.0).collect();
                let dec_note = marshal_teams.iter().map(|&t| format!("T{} Marshal decisions: {}", t + 1, dec_line(t))).collect::<Vec<_>>().join("; ");
                let left = |t: u8, kd: Kind| b.units.iter().chain(b.reserve.iter()).filter(|u| u.team == t && u.kind == kd).count();
                let surv = |t: u8| format!("{} inf / {} cav / {} art", left(t, Kind::Infantry), left(t, Kind::Cavalry), left(t, Kind::Artillery));
                let res = match b.winner {
                    Some(1) => {
                        w1 += 1;
                        "team 1 won".to_string()
                    }
                    Some(2) => {
                        w2 += 1;
                        "team 2 won".to_string()
                    }
                    _ => {
                        dr += 1;
                        "draw".to_string()
                    }
                };
                let head = format!(
                    "# T1: AI {} ({n1})  vs  T2: AI {} ({n2}); default params; seed {seed}\n# result: {res} after {} turns: {}\n# survivors: T1 {}, T2 {}\n# powder left T1 {} T2 {}, food left T1 {} T2 {}\n# {dec_note}\n\n",
                    ai_style_name(s1 as i32),
                    ai_style_name(s2 as i32),
                    b.turn,
                    b.win_reason,
                    surv(1),
                    surv(2),
                    b.powder[0],
                    b.powder[1],
                    b.food[0],
                    b.food[1]
                );
                let stem = if entropy { format!("entropy{seed}") } else { format!("seed{seed}") };
                std::fs::write(dir.join(format!("{stem}.log")), format!("{head}{}\n", b.log.join("\n"))).unwrap();
                for t in [1u8, 2] {
                    let body = b.views[(t - 1) as usize].join("\n");
                    let fin = b.mem[(t - 1) as usize].summary(b.turn);
                    std::fs::write(dir.join(format!("{stem}_T{t}.log")), format!("# team {t} perspective\n{head}{body}\n# final {fin}\n")).unwrap();
                }
                println!("{tag} {seed}: {res} after {} turns ({}); T1 {} | T2 {}", b.turn, b.win_reason, surv(1), surv(2));
                if !dec_note.is_empty() {
                    println!("  {dec_note}");
                }
            }
            println!("TOTAL {tag}: T1 {} wins {w1}, T2 {} wins {w2}, draws {dr}", ai_style_name(s1 as i32), ai_style_name(s2 as i32));
            for t in 0..2usize {
                if (if t == 0 { s1 } else { s2 }) as i32 == 11 {
                    let d = dec_tot[t];
                    println!("DECISIONS T{} Marshal: plans logic {} / entropy {}, inner choices logic {} / entropy {}", t + 1, d[0], d[1], d[2], d[3]);
                }
            }
        }
    }

    #[test]
    fn marshal_beats_general_and_greedy() {
        for s in [1, 10] {
            let (w, _, l) = duel(s, 3);
            assert!(w >= l && w > 0, "Marshal vs {}: {w} wins, {l} losses", ai_style_name(s));
        }
    }

    #[test]
    fn marshal_generates_candidate_plans_and_entropy_votes_diversely() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 0.0);
        p.set("t1_ai_style", 11.0);
        p.set("t1_ai", 1.0);
        set_entropy(true);
        let mut chosen_first_actions = std::collections::HashSet::new();
        for _ in 0..15 {
            let mut b = Battle::new(&p);
            b.explain = true;
            assert!(b.ai_step(&p));
            assert!(b.log.iter().any(|l| l.contains("planner [")), "expected planner note in log: {:?}", b.log);
            if let Some(act_line) = b.log.last() {
                chosen_first_actions.insert(act_line.clone());
            }
        }
        assert!(chosen_first_actions.len() >= 2, "hardware entropy should vote across multiple candidate plans, got: {chosen_first_actions:?}");
    }
}
