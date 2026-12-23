//! Battle AI: style table, dispatcher and the shared attack helper. One file per script:
//! greedy (1), traits (2, 3, 5, 6, 7), general (10), marshal (11); eval = shared helpers,
//! deploy = auto placement / reinforce.
use super::*;

mod deploy;
mod eval;
mod greedy;
mod marshal;
mod general;
mod gunline;
mod rabble;
mod strategist;
mod swarm;
mod traits;

use traits::AI_TRAITS;
pub use marshal::marshal_plan_name;
pub(crate) use marshal::MxStep;
pub(crate) use strategist::StState;

// ---------------------------------------------------------------------------------------------
// AI battle script profiles (ported from battle_ai_lab.rs + General)
// ---------------------------------------------------------------------------------------------
pub const AI_STYLES: &[&str] = &[
    "SimAI",
    "Greedy",
    "Aggressor",
    "Gunline",
    "Artillery",
    "Flanker",
    "Attrition",
    "Opportunist",
    "Reservist",
    "GunDrop",
    "General",
    "Marshal",
    "Rabble",
    "Swarm",
    "Strategist",
];

/// Scripts that can still be picked, in picker order. The numbers stay fixed so saved settings
/// keep pointing at the same script; SimAI (0), Artillery (4), Reservist (8) and GunDrop (9) were
/// retired as near-copies of Greedy, Gunline and the baseline scorer. A saved number outside this
/// list falls back to "Random" on the setup screen.
pub const AI_STYLE_IDS: &[usize] = &[1, 2, 3, 5, 6, 7, 10, 11, 12, 13, 14];

thread_local! {
    /// Marshal decision tally per team: [plan picked by logic (one candidate), plan picked by
    /// entropy vote, inner choice by logic, inner choice by entropy]. Inner choices are the
    /// scored sub-decisions (blind-fire target, gun lane shift, foot/horse gun-lane response).
    static DECISIONS: std::cell::Cell<[[u32; 4]; 2]> = const { std::cell::Cell::new([[0; 4]; 2]) };
}

/// Count one Marshal decision for `team`. `inner`: a scored sub-decision (else a plan vote).
pub(crate) fn note_decision(team: u8, inner: bool, entropy: bool) {
    if strategist::in_rollout() {
        return;
    }
    let k = (inner as usize) * 2 + entropy as usize;
    DECISIONS.with(|c| {
        let mut v = c.get();
        v[((team.clamp(1, 2)) - 1) as usize][k] += 1;
        c.set(v);
    });
}

thread_local! {
    /// Gun stay-or-shift votes already cast this turn: (team, gun id, turn) -> shift won.
    /// One vote per gun per turn, so re-planning within a turn does not re-roll it.
    static GUN_VOTES: std::cell::RefCell<Vec<((u8, u32, u32), bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Notes from planners that only borrow the battle, flushed into the log by the caller.
    static PENDING_NOTES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

type Votes = Vec<((u8, u32, u32), bool)>;

/// The votes cast so far this turn: Strategist sets them aside while it plays battles forward, so
/// a vote cast in an imagined battle never decides the real one.
fn votes_get() -> Votes {
    GUN_VOTES.with(|v| v.borrow().clone())
}

fn votes_set(x: Votes) {
    GUN_VOTES.with(|v| *v.borrow_mut() = x);
}

/// Marshal gun in a salvo exchange with a better lane on offer: plan 1 stay and keep firing,
/// plan 2 shift lane. The logic built both plans; hardware entropy votes (once per gun per
/// turn). Returns true when the shift won.
pub(crate) fn gun_stay_or_shift_vote(team: u8, gun: u32, turn: u32) -> (bool, bool) {
    GUN_VOTES.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|e| e.0 .2 + 1 >= turn); // forget old turns
        if let Some(e) = v.iter().find(|e| e.0 == (team, gun, turn)) {
            return (e.1, false);
        }
        let shift = ai_rand_below(2) == 1;
        v.push(((team, gun, turn), shift));
        note_decision(team, true, true);
        (shift, true)
    })
}

/// A Marshal two-way entropy vote cast once per `key` (team, subject id, turn) and reused when
/// the planner runs again in the same turn. Not tallied here: the chosen plan's label
/// ("entropy vote") is tallied when the plan is voted in.
pub(crate) fn cached_vote(key: (u8, u32, u32)) -> bool {
    GUN_VOTES.with(|v| {
        let mut v = v.borrow_mut();
        let k = (key.0, key.1 | 0x8000_0000, key.2); // own id space, apart from gun-lane votes
        v.retain(|e| e.0 .2 + 1 >= key.2);
        if let Some(e) = v.iter().find(|e| e.0 == k) {
            return e.1;
        }
        let r = ai_rand_below(2) == 1;
        v.push((k, r));
        r
    })
}

/// Has `cached_vote` already been cast for `key` (so a caller can log only the first time)?
#[allow(dead_code)]
pub(crate) fn cached_vote_seen(key: (u8, u32, u32)) -> bool {
    let k = (key.0, key.1 | 0x8000_0000, key.2);
    GUN_VOTES.with(|v| v.borrow().iter().any(|e| e.0 == k))
}

pub(crate) fn pending_note(s: String) {
    PENDING_NOTES.with(|n| n.borrow_mut().push(s));
}

pub(crate) fn take_pending_notes() -> Vec<String> {
    PENDING_NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// Read and reset the decision tally (headless tests).
#[allow(dead_code)]
pub(crate) fn take_decisions() -> [[u32; 4]; 2] {
    DECISIONS.with(|c| c.replace([[0; 4]; 2]))
}

/// A/B switch for tests: MX_GUNLINE_OLD set = style 3 plays the original traits-scored Gunline.
pub(crate) fn gunline_old() -> bool {
    std::env::var("MX_GUNLINE_OLD").is_ok()
}

/// Is `idx` a script that can still be played?
pub fn ai_style_valid(idx: i32) -> bool {
    idx >= 0 && AI_STYLE_IDS.contains(&(idx as usize))
}

pub fn ai_style_name(idx: i32) -> &'static str {
    let i = idx.clamp(0, (AI_STYLES.len() - 1) as i32) as usize;
    AI_STYLES[i]
}

/// Searching in the fog is a trait of the commander: when no enemy is in sight, these scripts
/// march their foot and horse forward to find him; the rest hold their ground (guns still fire
/// blind) and let the enemy come.
fn searches_in_fog(style: usize) -> bool {
    !matches!(style, 3 | 6) // Gunline and Attrition hold
}

/// Which blind-fire doctrine a style uses when fog hides every target in a gun's own lane
/// (see `Battle::ai_blind_bombard`).
#[derive(Clone, Copy)]
enum BlindFire {
    /// Peppers the nearest in-range row, just past minimum range: simple or risk-averse styles.
    FrontRow,
    /// Always shells the farthest in-range row: disciplined, methodical doctrines.
    BackRow,
    /// Shells one of the two farthest in-range rows at random: loose, improvised styles.
    RandomBackTwo,
    /// Marshal only: keeps shelling the block it last actually saw the enemy in, falling back
    /// to `BackRow` once that memory is stale or outside this gun's own lane.
    LastContact,
}

fn blind_fire_doctrine(style: usize) -> BlindFire {
    match style {
        3 | 6 | 10 => BlindFire::BackRow, // Gunline, Attrition, General
        5 | 7 => BlindFire::RandomBackTwo, // Flanker, Opportunist
        11 => BlindFire::LastContact,          // Marshal
        _ => BlindFire::FrontRow,          // Greedy, Aggressor
    }
}

thread_local! {
    /// A/B switch for benchmarks: MX_NOMEM set = the AI ignores battle memory (old behaviour).
    static NO_MEM: std::cell::Cell<bool> = std::cell::Cell::new(std::env::var("MX_NOMEM").is_ok());
}

/// The AI ignores battle memory (benchmark baseline, env MX_NOMEM).
pub(crate) fn mem_off() -> bool {
    NO_MEM.with(|c| c.get())
}

impl Battle {
    /// One AI action for the active team, dispatched by `t{1,2}_ai_style`.
    /// Returns false when nothing useful is left.
    /// With fog of war the script decides on what its side can see (see `fogged_ai`).
    pub fn ai_step(&mut self, p: &Params) -> bool {
        if self.winner.is_some() || self.deploying {
            return false;
        }
        let style = self.ai_style_of(p, self.active);
        if style == 11 {
            // Marshal's candidate-plan pipeline:
            // 1) march out reserves / continue any queued multi-step plan;
            // 2) on turns 1-2 open with counter-battery blind fire before guns move;
            // 3) generate candidate plans + hardware-entropy vote (`ai_step_marshal`),
            //    falling back to fog scouting (`ai_scout`) and memory blind fire (`ai_blind_bombard`).
            if !mem_off() && self.fogged_ai(p, |b| b.mx_march_out(p)) {
                return true;
            }
            if self.turn <= 2 && !mem_off() && self.fogged_ai(p, |b| b.ai_blind_bombard(p)) {
                return true;
            }
            return self.fogged_ai(p, |b| b.ai_step_marshal(p) || b.ai_scout(p) || b.ai_blind_bombard(p));
        }
        if (style == 3 && !gunline_old()) || style == 12 || style == 13 {
            // Gunline / Rabble / Swarm: no commander, so no scouting plan or doctrine; each unit fends for itself
            return self.fogged_ai(p, |b| b.ai_step_raw(p));
        }
        if style == 10 {
            // General opening (Turn 1-2): reinforce reserve guns into enemy gun lanes first,
            // then fire memory-based counter-battery volleys before scouts draw guns onto lone units.
            if self.turn <= 2 && !mem_off() {
                if self.auto_reinforce[(self.active - 1) as usize] && self.ai_reinforce(p) {
                    return true;
                }
                if self.fogged_ai(p, |b| b.ai_memory_counter_battery(p)) {
                    return true;
                }
            }
            // General scouts first and holds its guns until scouts have moved.
            return self.fogged_ai(p, |b| b.ai_step_raw(p) || b.ai_scout(p) || b.ai_blind_bombard(p));
        }
        self.fogged_ai(p, |b| b.ai_step_raw(p) || b.ai_blind_bombard(p) || b.ai_scout(p))
    }

    /// Marshal: silent lanes hold no enemy guns, but foot or horse may be hiding in them to
    /// play for time while Marshal's food runs out. One unacted infantry / cavalry unit (left
    /// over after the plans ran) advances up a silent lane that still has unseen blocks, to
    /// bring them into sight, even while other enemies are visible elsewhere. It never steps
    /// next to a visible enemy foot/horse block, and prefers the move that reveals most.
    fn mx_scout_silent(&mut self, p: &Params) -> bool {
        let team = self.active;
        let lanes = (self.cols / self.bw).max(1);
        let by_max = self.rows / self.bh;
        let unseen_in = |b: &Self, c: i32| (0..by_max).filter(|&r| !b.block_seen(p, team, (c, r))).count() as i32;
        let silent: Vec<i32> = (0..lanes).filter(|&c| self.lane_silent(team, c) && unseen_in(self, c) > 0).collect();
        if silent.is_empty() {
            return false;
        }
        let fwd = |y: i32| if team == 1 { y } else { -y };
        let r = p.i("fog_range").max(0);
        let mut best: Option<((i32, i32), u32, (i32, i32))> = None;
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            let id = u.id;
            for (q, _) in self.reachable(p, i) {
                let qb = self.block_of(q.0, q.1);
                if !silent.contains(&qb.0) || fwd(q.1) <= fwd(u.y) {
                    continue;
                }
                let near_foe = self.units.iter().any(|v| v.team != team && v.kind != Kind::Artillery && {
                    let vb = self.block_of(v.x, v.y);
                    (vb.0 - qb.0).abs().max((vb.1 - qb.1).abs()) <= 1
                });
                if near_foe {
                    continue;
                }
                // unseen blocks this square would bring into sight
                let reveal = (0..lanes)
                    .flat_map(|c| (0..by_max).map(move |rr| (c, rr)))
                    .filter(|&(c, rr)| (c - qb.0).abs().max((rr - qb.1).abs()) <= r && !self.block_seen(p, team, (c, rr)))
                    .count() as i32;
                if reveal == 0 {
                    continue;
                }
                let score = (reveal, fwd(q.1));
                if best.map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, id, q));
                }
            }
        }
        match best {
            Some(((n, _), id, (x, y))) => {
                let c = self.block_of(x, y).0;
                self.ai_note(|| format!("scout #{id} searches silent lane {c} for evading foot/horse ({n} unseen block(s) brought into sight)"));
                self.do_move(p, id, x, y).is_ok()
            }
            None => false,
        }
    }

    /// Fog view with no enemy in sight: one infantry / cavalry unit that has not acted yet
    /// marches toward the enemy edge (guns stay to fire). Returns false when none can.
    fn ai_scout(&mut self, p: &Params) -> bool {
        let team = self.active;
        if self.fogged && self.ai_style_of(p, team) == 11 && !mem_off() && self.mx_scout_silent(p) {
            return true;
        }
        if !self.fogged || self.units.iter().any(|u| u.team != team) {
            return false;
        }
        if !searches_in_fog(self.ai_style_of(p, team)) {
            return false; // a holding commander waits for the enemy to show himself
        }
        let fwd = |y: i32| if team == 1 { y } else { -y };
        let mut best: Option<(i32, u32, (i32, i32))> = None;
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind == Kind::Artillery || u.attacks > 0 || u.traveled > 0 || self.travel_left(p, i) <= 0 {
                continue;
            }
            let (id, y0) = (u.id, fwd(u.y));
            // furthest forward square, keeping to the unit's own column when possible
            // cavalry keeps out of lanes where memory suspects unseen guns (unless General's
            // cavalry is already sitting in a shelled lane, in which case move out rather than freeze)
            let cav = u.kind == Kind::Cavalry;
            let style = self.ai_style_of(p, team);
            let cur_danger = if cav && !mem_off() { self.mem_danger(p, team, self.block_of(u.x, u.y)) } else { 0.0 };
            let safe = |q: &(i32, i32)| {
                if !cav || mem_off() {
                    return true;
                }
                let d = self.mem_danger(p, team, self.block_of(q.0, q.1));
                d < 1.0 || (style == 10 && cur_danger >= 1.0 && d <= cur_danger)
            };
            if let Some((q, _)) = self
                .reachable(p, i)
                .into_iter()
                .filter(|(q, _)| safe(q))
                .max_by_key(|&((x, y), _)| {
                    let d_pen = if cav && style == 10 && !mem_off() {
                        -(self.mem_danger(p, team, self.block_of(x, y)) * 10.0) as i32
                    } else {
                        0
                    };
                    (fwd(y), d_pen, -(x - u.x).abs(), -x)
                })
            {
                let gain = fwd(q.1) - y0;
                if gain > 0 && best.map(|b| (gain, std::cmp::Reverse(id)) > (b.0, std::cmp::Reverse(b.1))).unwrap_or(true) {
                    best = Some((gain, id, q));
                }
            }
        }
        match best {
            Some((_, id, (x, y))) => self.do_move(p, id, x, y).is_ok(),
            None => false,
        }
    }

    /// Fog fallback: a gun that can still fire but has no visible target in its own lane
    /// shells a row chosen by its style's blind-fire doctrine (`BlindFire`), one gun per call
    /// like the other AI actions, instead of standing idle until an enemy walks into view.
    pub(crate) fn ai_blind_bombard(&mut self, p: &Params) -> bool {
        let team = self.active;
        if !self.fogged {
            return false;
        }
        let style = self.ai_style_of(p, team);
        let doctrine = blind_fire_doctrine(style);
        // General and Marshal only fire blind on evidence (memory of unseen guns, or a last
        // contact); the others keep their doctrine but no longer shell blocks they can see empty
        let on_evidence = style == 10 || style == 11;
        // General powder guardrail: stop blind bombardment below 25% of starting powder
        // (unless food is urgent) so it saves charges for sighted targets.
        if style == 10 && !mem_off() && self.powder[(team - 1) as usize] >= 0 && self.powder_start[(team - 1) as usize] > 0 && self.mx_food_urgent(p, team).is_none() {
            if self.powder[(team - 1) as usize] * 4 < self.powder_start[(team - 1) as usize] {
                self.ai_note(|| "guns hold blind fire: powder under 25%, kept for visible targets".to_string());
                return false;
            }
        }
        // Marshal rations powder: with few shots per gun left it stops guessing, then stops
        // firing blind altogether, saving the last charges for guns it can see
        let (mut may_guess, mut may_blind) = (true, true);
        // (not when hunger is about to end the battle: unspent powder is worth nothing then)
        if style == 11 && !mem_off() && self.powder[(team - 1) as usize] >= 0 && self.mx_food_urgent(p, team).is_none() {
            let guns = self.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery).count() as i32;
            let shots = self.powder[(team - 1) as usize] / Self::powder_cost(p, Kind::Artillery).max(1);
            may_guess = shots >= guns * marshal::POWDER_GUESS;
            may_blind = shots >= guns * marshal::POWDER_DRY;
            if !may_blind {
                self.ai_note(|| format!("guns hold blind fire: powder for {shots} shot(s) for {guns} gun(s), kept for visible targets"));
                return false;
            }
        }
        if mem_off() {
            // A/B baseline: the old rule, first idle gun fires by its doctrine
            let Some(i) = (0..self.units.len()).find(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind == Kind::Artillery && self.can_attack(p, i) && self.targets(p, i).is_empty()
            }) else {
                return false;
            };
            let id = self.units[i].id;
            return match self.ai_blind_target(p, i, doctrine) {
                Some(blk) => self.do_blind_fire(p, &[id], blk).is_ok(),
                None => false,
            };
        }
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery || !self.can_attack(p, i) || !self.targets(p, i).is_empty() {
                continue;
            }
            let id = u.id;
            // a suspected gun block the occupancy memory already counts as shelled empty is skipped
            let lane = self.ai_memory_target(p, i).filter(|&b| !on_evidence || self.block_occ(team, b) >= super::memory::OCC_LEAVE);
            let tgt = match lane {
                Some(b) => {
                    let (g, r) = self.mem[(team - 1) as usize].suspected(b.0, self.turn).unwrap_or((0.0, 0));
                    let o = self.block_occ(team, b);
                    self.ai_note(|| format!("art#{id} blind fire at ({},{}): memory has ~{g:.1} unseen gun(s) in lane {} near row {r}, occupancy {:.0}%", b.0, b.1, b.0, o * 100.0));
                    Some(b)
                }
                // General / Marshal: the occupancy memory picks the block (below, as a volley)
                None if on_evidence => None,
                None => self.ai_blind_target(p, i, doctrine),
            };
            if lane.is_some() && style == 11 {
                note_decision(team, true, false); // evidence lane: the logic picks the block
            }
            if let Some(blk) = tgt {
                // General / Marshal: every idle gun that can reach the block joins one volley
                let ids: Vec<u32> = if on_evidence { self.idle_guns_reaching(p, blk) } else { vec![id] };
                if self.do_blind_fire(p, &ids, blk).is_ok() {
                    return true;
                }
            }
        }
        let _ = may_blind;
        if on_evidence && !may_guess {
            self.ai_note(|| "guns make no occupancy guesses: powder is low".to_string());
            return false;
        }
        on_evidence && self.ai_occ_volley(p)
    }

    /// General's Turn 1-2 counter-battery: fire a coordinated blind volley in any lane where
    /// battle memory has confirmed unseen enemy gun fire (`suspected` + `block_occ >= OCC_LEAVE`),
    /// even if a scout spotted a single sparse enemy unit in that lane.
    fn ai_memory_counter_battery(&mut self, p: &Params) -> bool {
        let team = self.active;
        if !self.fogged || mem_off() {
            return false;
        }
        if self.powder[(team - 1) as usize] >= 0
            && self.powder_start[(team - 1) as usize] > 0
            && self.powder[(team - 1) as usize] * 4 < self.powder_start[(team - 1) as usize]
        {
            return false;
        }
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery || !self.can_attack(p, i) {
                continue;
            }
            // If a crowded visible block (4+ squares) is already in this lane, let aimed fire handle it.
            let crowded_vis = self.targets(p, i).iter().any(|&t| {
                let tb = self.block_of(self.units[t].x, self.units[t].y);
                let occ: i32 = self
                    .units
                    .iter()
                    .filter(|v| v.team != team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == tb))
                    .map(|v| v.kind.len())
                    .sum();
                occ >= 4
            });
            if crowded_vis {
                continue;
            }
            let Some(blk) = self.ai_memory_target(p, i).filter(|&b| self.block_occ(team, b) >= super::memory::OCC_LEAVE) else {
                continue;
            };
            let ids: Vec<u32> = (0..self.units.len())
                .filter(|&k| {
                    let v = &self.units[k];
                    v.team == team && v.kind == Kind::Artillery && self.can_attack(p, k) && self.ai_blind_rows(p, k).iter().any(|r| r.0 == blk)
                })
                .map(|k| self.units[k].id)
                .collect();
            if !ids.is_empty() && self.do_blind_fire(p, &ids, blk).is_ok() {
                return true;
            }
        }
        false
    }

    /// Marshal's opening (turns 1-2) with no hit taken from unseen guns yet: the enemy guns
    /// have not shown themselves, so they still stand in their deployment rows. Marshal then
    /// brings in its held-back guns and fires every gun at those rows, even guns that could
    /// shoot at visible foot or horse (counter-battery first). Off with env MX_NOOPEN (tests).
    pub(crate) fn marshal_unshelled_opening(&self) -> bool {
        let t = (self.active - 1) as usize;
        self.turn <= 2 && self.mem[t].hits.is_empty() && !mem_off() && std::env::var("MX_NOOPEN").is_err()
    }

    /// Ids of the active side's guns that can still fire, have no visible target and can
    /// blind-fire into `blk`.
    fn idle_guns_reaching(&self, p: &Params, blk: (i32, i32)) -> Vec<u32> {
        let team = self.active;
        (0..self.units.len())
            .filter(|&i| {
                let u = &self.units[i];
                u.team == team && u.kind == Kind::Artillery && self.can_attack(p, i) && self.targets(p, i).is_empty() && self.ai_blind_rows(p, i).iter().any(|r| r.0 == blk)
            })
            .map(|i| self.units[i].id)
            .collect()
    }

    /// General / Marshal blind fire from the occupancy memory: every idle gun that can reach a
    /// block joins one volley at it. The held target is kept while its believed occupancy is
    /// at least OCC_LEAVE; otherwise a new block is drawn among those at OCC_PICK or more,
    /// weighted by occupancy, with hardware-entropy dice. Below that the guns hold fire.
    fn ai_occ_volley(&mut self, p: &Params) -> bool {
        use super::memory::{OCC_LEAVE, OCC_PICK};
        let team = self.active;
        // what is in sight now is known (the view holds only visible enemies)
        self.occ_spot(p, team);
        // Marshal's unshelled opening: guns with foot/horse in sight join the counter-battery too
        let opening = self.ai_style_of(p, team) == 11 && self.marshal_unshelled_opening();
        let mut cands: Vec<((i32, i32), Vec<u32>)> = vec![];
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.team != team || u.kind != Kind::Artillery || !self.can_attack(p, i) || (!opening && !self.targets(p, i).is_empty()) {
                continue;
            }
            let id = u.id;
            for (b, _) in self.ai_blind_rows(p, i) {
                match cands.iter_mut().find(|c| c.0 == b) {
                    Some(c) => c.1.push(id),
                    None => cands.push((b, vec![id])),
                }
            }
        }
        if cands.is_empty() {
            return false;
        }
        // no target lock: every volley re-picks the fullest-looking reachable block, so shelling
        // one row (-OCC_SHELL) rotates the next volley to the other row
        let _ = OCC_LEAVE;
        let pick = {
            let mut pool: Vec<(usize, f32)> = cands.iter().enumerate().map(|(k, c)| (k, self.block_occ(team, c.0))).filter(|&(_, o)| o >= OCC_PICK).collect();
            if pool.is_empty() && self.ai_style_of(p, team) == 11 && self.mx_food_urgent(p, team).is_some() {
                // hunger will end the battle: shell every reachable block, likeliest first
                // (a small floor so blocks believed empty still get a chance)
                pool = cands.iter().enumerate().map(|(k, c)| (k, self.block_occ(team, c.0).max(0.05))).collect();
                self.ai_note(|| "food is running out: guns shell blocks below the usual occupancy bar".to_string());
            }
            if pool.is_empty() {
                self.ai_note(|| format!("guns hold fire: no reachable block believed {:.0}%+ occupied", OCC_PICK * 100.0));
                return false;
            }
            // highest believed occupancy wins; equal blocks are split by entropy dice
            let best = pool.iter().map(|x| x.1).fold(0.0f32, f32::max);
            let top: Vec<usize> = pool.iter().filter(|x| x.1 >= best - 1e-4).map(|x| x.0).collect();
            let k = top[ai_rand_below(top.len())];
            if self.ai_style_of(p, team) == 11 {
                note_decision(team, true, top.len() > 1);
            }
            let c = cands[k].clone();
            let (b, o, n) = (c.0, self.block_occ(team, c.0), top.len());
            let row = self.enemy_row(team, b.1);
            self.ai_note(|| format!("guns pick ({},{}) enemy row {row}, believed occupancy {:.0}%, highest of reachable blocks ({n} tied, dice)", b.0, b.1, o * 100.0));
            c
        };
        self.do_blind_fire(p, &pick.1, pick.0).is_ok()
    }

    /// Blind-fire block for gun `i` from memory: the row where unseen guns are suspected in
    /// its own lane (nearest in-range unseen row to it).
    fn ai_memory_target(&self, p: &Params, i: usize) -> Option<(i32, i32)> {
        let u = &self.units[i];
        let col = self.block_of(u.x, u.y).0;
        let (_, row) = self.mem[(u.team - 1) as usize].suspected(col, self.turn)?;
        let rows: Vec<(i32, i32)> = self.ai_blind_rows(p, i).into_iter().map(|(b, _)| b).collect();
        if mem_off() || std::env::var("MX_ONEROW").is_ok() {
            return rows.into_iter().min_by_key(|b| (b.1 - row).abs());
        }
        // the suspected row is only the farthest one the guns could fire from: they may stand a
        // row nearer. Among the suspected row and its neighbour, shell the fuller-looking block
        // (shelling lowers it, so the next volley moves to the other row)
        // the neighbour row only while it still looks full: once shelled down it is skipped
        // (if the suspected row itself is out of reach, the gun should advance instead)
        let team = u.team;
        rows.into_iter()
            .filter(|b| b.1 == row || ((b.1 - row).abs() == 1 && self.block_occ(team, *b) >= super::memory::OCC_PICK))
            .max_by(|a, b| {
                let (oa, ob) = (self.block_occ(team, *a), self.block_occ(team, *b));
                oa.partial_cmp(&ob).unwrap_or(std::cmp::Ordering::Equal).then((b.1 - row).abs().cmp(&(a.1 - row).abs()))
            })
    }

    /// In-range rows a gun at `i` could blind-fire into, forward of its own position and kept
    /// to its own block column (always a legal lane, `art_straight` on or off); nearest first.
    pub(crate) fn ai_blind_rows(&self, p: &Params, i: usize) -> Vec<((i32, i32), i32)> {
        let u = &self.units[i];
        let ab = self.block_of(u.x, u.y);
        let (lo, hi) = Self::range(p, u);
        let by_max = self.rows / self.bh;
        let fwd = |by: i32| if u.team == 1 { by - ab.1 } else { ab.1 - by };
        let mut rows: Vec<((i32, i32), i32)> = (0..by_max)
            .filter(|&by| fwd(by) > 0)
            .filter(|&by| mem_off() || !self.block_seen(p, u.team, (ab.0, by))) // seen and empty: nothing to hit
            // a silent lane holds no enemy guns: no blind fire wasted into it (scouts search it)
            // unless hunger is about to end the battle
            .filter(|_| mem_off() || !self.lane_silent(u.team, ab.0) || self.mx_food_urgent(p, u.team).is_some())
            .filter_map(|by| {
                let d = (by - ab.1).abs();
                (d >= lo && d <= hi).then_some(((ab.0, by), d))
            })
            .collect();
        rows.sort_by_key(|&(_, d)| d);
        rows
    }

    /// Block a gun at `i` should blind-fire into, per its style's doctrine. `None` when no row
    /// is in range at all.
    fn ai_blind_target(&self, p: &Params, i: usize, doctrine: BlindFire) -> Option<(i32, i32)> {
        let rows = self.ai_blind_rows(p, i);
        let (nearest, farthest) = (rows.first()?.0, rows.last()?.0);
        Some(match doctrine {
            BlindFire::FrontRow => nearest,
            BlindFire::BackRow => farthest,
            BlindFire::RandomBackTwo => {
                let n = rows.len().min(2);
                rows[rows.len() - 1 - ai_rand_below(n)].0
            }
            BlindFire::LastContact => {
                let team = self.units[i].team;
                self.last_contact[(team - 1) as usize]
                    .filter(|c| c.0 == nearest.0)
                    .and_then(|c| rows.iter().min_by_key(|r| (r.0 .1 - c.1).abs()).map(|r| r.0))
                    .unwrap_or(farthest)
            }
        })
    }

    fn ai_step_raw(&mut self, p: &Params) -> bool {
        if self.auto_reinforce[(self.active - 1) as usize] && self.ai_reinforce(p) {
            return true;
        }
        let style = self.ai_style_of(p, self.active);
        // General uses its occupancy-aware, trimmed volley planner (models art_slot_spread vs
        // direct_hits, ranging bonus, powder efficiency, and post-volley mover survival).
        if style == 10 && self.gen_planned_volley(p) {
            return true;
        }
        if style == 1 {
            return self.ai_step_greedy(p);
        }
        if style == 10 {
            return self.ai_step_general(p);
        }
        if style == 11 {
            return self.ai_step_marshal(p);
        }
        if style == 3 && !gunline_old() {
            return self.ai_step_gunline(p);
        }
        if style == 12 {
            return self.ai_step_rabble(p);
        }
        if style == 13 {
            return self.ai_step_swarm(p);
        }
        self.ai_step_traits(p, &AI_TRAITS[style - 2])
    }

    /// The script a team plays; a retired or unknown number plays as General.
    pub(crate) fn ai_style_of(&self, p: &Params, team: u8) -> usize {
        let s = p.team(team, "ai_style");
        // Strategist (14) shares all of Marshal's behaviour; only its plan choice differs
        if s == 14 { 11 } else if ai_style_valid(s) { s as usize } else { 10 }
    }

    /// Planned volley (General and Marshal): for every visible enemy block, gather the units
    /// that can hit it this turn - already in range, or after a move (cavalry up to 2 blocks,
    /// infantry 1; guns only from where they stand) - value the whole group with the real volley
    /// bonus, minus the danger at the squares the movers end on. Among blocks where such a group
    /// (3+ shooters, at least one moving in, worth firing) exists, it strikes the one holding the
    /// most enemy soldiers - a block volley hits every soldier in it - with the group value
    /// breaking ties. The movers step in, then everyone fires as one volley.
    #[allow(dead_code)]
    pub(crate) fn ai_planned_volley(&mut self, p: &Params) -> bool {
        let team = self.active;
        let pool = self.pool().max(0) as usize;
        if pool < 3 || p.i("block_attack") == 0 {
            return false;
        }
        let mut blocks: Vec<(i32, i32)> = self.units.iter().filter(|u| u.team != team).map(|u| self.block_of(u.x, u.y)).collect();
        blocks.sort();
        blocks.dedup();
        // (score, group [(idx, firing block, move-to square)], target id, target block)
        let mut best: Option<(f32, Vec<(usize, (i32, i32), Option<(i32, i32)>)>, u32, (i32, i32))> = None;
        for tb in blocks {
            let hits = |b: &Self, v: &[usize]| v.iter().any(|&t| b.units[t].team != team && b.block_of(b.units[t].x, b.units[t].y) == tb);
            let mut cand: Vec<(f32, usize, (i32, i32), Option<(i32, i32)>)> = vec![]; // (value, idx, from block, move-to square)
            let mut taken: Vec<(i32, i32)> = vec![];
            for i in 0..self.units.len() {
                let u = &self.units[i];
                if u.team != team || !self.can_attack(p, i) {
                    continue;
                }
                if hits(self, &self.targets(p, i)) {
                    let ub = self.block_of(u.x, u.y);
                    cand.push((self.mx_volley_value(p, team, &[(i, ub)], tb), i, ub, None));
                    continue;
                }
                let after = p.i(&format!("{}_attack_after_move", u.kind.key())) != 0;
                if u.attacks > 0 || !after || self.travel_left(p, i) <= 0 || self.moves_left(p, i) < 2 {
                    continue;
                }
                let (kind, ml) = (u.kind, self.moves_left(p, i));
                let sq = self
                    .reachable(p, i)
                    .into_iter()
                    .filter(|&((x, y), c)| ml > c && !taken.contains(&(x, y)) && hits(self, &self.targets_from(p, team, kind, x, y)))
                    .min_by_key(|&((x, y), c)| (c, x, y));
                if let Some(((x, y), _)) = sq {
                    let db = self.block_of(x, y);
                    let hp = u.hp.max(1) as f32;
                    let danger = self.ai_threat(p, team, kind, db) / hp;
                    cand.push((self.mx_volley_value(p, team, &[(i, db)], tb) - 0.5 * danger, i, db, Some((x, y))));
                    taken.push((x, y));
                }
            }
            cand.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            cand.truncate(pool);
            if cand.len() < 3 || !cand.iter().any(|c| c.3.is_some()) {
                continue;
            }
            let group: Vec<(usize, (i32, i32))> = cand.iter().map(|c| (c.1, c.2)).collect();
            let danger: f32 = cand
                .iter()
                .filter(|c| c.3.is_some())
                .map(|c| 0.5 * self.ai_threat(p, team, self.units[c.1].kind, c.2) / self.units[c.1].hp.max(1) as f32)
                .sum();
            let score = self.mx_volley_value(p, team, &group, tb) - danger;
            let Some(target) = self.units.iter().find(|v| v.team != team && self.block_of(v.x, v.y) == tb).map(|v| v.id) else { continue };
            // target the densest block (most enemy soldiers in it); the group's value only breaks ties
            let dense = self.units.iter().filter(|v| v.team != team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == tb)).count() as f32;
            let worth = score > 0.5; // the volley must still be worth firing
            let score = dense * 1000.0 + score;
            if worth && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, cand.iter().map(|c| (c.1, c.2, c.3)).collect(), target, tb));
            }
        }
        let Some((_, mut group, target, tb)) = best else { return false };
        if self.ai_style_of(p, team) == 11 && !mem_off() {
            // Marshal: no super volley on a weak block. Keep the fewest shooters still expected
            // to finish it; the rest keep their leadership point (and stay where they are).
            let sh: Vec<(usize, (i32, i32), bool)> = group.iter().map(|g| (g.0, g.1, g.2.is_some())).collect();
            let keep = self.mx_trim(p, team, &sh, tb);
            if keep.len() < group.len() {
                let n0 = group.len();
                group = keep.iter().map(|&k| group[k]).collect();
                let n = group.len();
                self.ai_note(|| format!("planned volley on block ({},{}) trimmed from {n0} to {n} shooter(s): enough to finish it, the rest keep their attack", tb.0, tb.1));
            }
        }
        let movers: Vec<(u32, (i32, i32))> = group.iter().filter_map(|g| g.2.map(|sq| (self.units[g.0].id, sq))).collect();
        let ids: Vec<u32> = group.iter().map(|g| self.units[g.0].id).collect();
        for (id, (x, y)) in movers {
            self.do_move(p, id, x, y).ok();
        }
        if self.idx(target).is_none() {
            return true; // moved; the plan is redone next step
        }
        self.do_volley(p, &ids, target).is_ok()
    }

    pub(crate) fn effective_volley_pct(&self, p: &Params, profile_pct: f32) -> f32 {
        let ov = p.get(&format!("t{}_volley_attack_percentage", self.active));
        if ov >= 0.0 { ov.clamp(0.0, 100.0) } else { profile_pct.clamp(0.0, 100.0) }
    }

    pub(crate) fn try_ai_attack(&mut self, p: &Params, i: usize, j: usize, profile_pct: f32) -> bool {
        let id = self.units[i].id;
        let tid = self.units[j].id;
        let tgt_team = self.units[j].team;
        let blk = self.block_of(self.units[j].x, self.units[j].y);
        let block_mode = p.i("block_attack") != 0;
        let pool = self.pool().max(0) as usize;
        if pool >= 2 {
            let mut others: Vec<usize> = (0..self.units.len())
                .filter(|&k| {
                    k != i
                        && self.units[k].team == self.active
                        && self.targets(p, k).iter().any(|&t| {
                            if block_mode {
                                self.units[t].team == tgt_team && self.block_of(self.units[t].x, self.units[t].y) == blk
                            } else {
                                t == j
                            }
                        })
                })
                .collect();
            others.sort_by_key(|&k| self.units[k].id);
            let mut shooter_ids = vec![id];
            for k in others {
                if shooter_ids.len() >= pool {
                    break;
                }
                shooter_ids.push(self.units[k].id);
            }
            let victims_hp: i32 = if block_mode {
                self.units
                    .iter()
                    .filter(|v| v.team != self.active && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == blk))
                    .map(|v| v.hp)
                    .sum()
            } else {
                self.units[j].hp
            };
            if victims_hp <= 3 && shooter_ids.len() > 2 {
                shooter_ids.truncate(2);
            }
            if shooter_ids.len() >= 2 {
                let pct = self.effective_volley_pct(p, profile_pct);
                let fire_volley = pct >= 100.0 || (pct > 0.0 && ai_rand01() * 100.0 < pct);
                if fire_volley {
                    return self.do_volley(p, &shooter_ids, tid).is_ok();
                }
            }
        }
        self.do_attack(p, id, tid).is_ok()
    }

    pub fn ai_turn(&mut self, p: &Params) {
        while self.ai_step(p) {}
        self.end_turn(p);
    }

    pub fn run_to_end(&mut self, p: &Params) {
        while self.winner.is_none() {
            self.ai_turn(p);
        }
    }
}
