//! Human play-time study: wall-clock time a real player needs to go from a fresh
//! city (City Hall L1) to the City Hall L2 upgrade. See docs/HUMAN_TIME.md.
//!
//! Pure module (no macroquad). Uses only public `crate::economy` items; the sim's
//! decision loop is re-implemented here (instrumented) so every build / upgrade /
//! recruit / City Hall action can be logged with its tick. `economy.rs` is untouched.
//!
//! Model:
//!   total = Σ_actions (mouse travel + thinking + decision) + ticks × next_tick_cycle
//!
//! HCI sources (constants below):
//! - Fitts's law, Shannon form MT = a + b·log2(D/W + 1) (MacKenzie 1992; ISO 9241-9).
//!   Mouse: a ≈ 0.1 s, b ≈ 0.1–0.15 s/bit. We use a = 0.10, b = 0.15 (conservative).
//! - Keystroke-Level Model (Card, Moran & Newell 1980/1983): K = 0.2 s (click, average
//!   skilled), P = 1.1 s (generic point), H = 0.4 s, M = 1.35 s.
//! - Hick–Hyman law (Hick 1952; Hyman 1953): RT = a + b·log2(N + 1), a ≈ 0.2 s, b ≈ 0.15 s/bit
//!   (novice); practice lowers b (we use 0.08 for experienced players).
//! - Reading: ~0.25 s per eye fixation (Rayner 1998), one fixation per number scanned.

#![allow(dead_code)]

use crate::economy::{
    cost_to_level, count_of, housing_capacity, ledger, migration, spec, standard_city, unit_cost, Army,
    BuildingKind, Ledger, Resource, Stock, Unit, ALL_BUILDINGS, CITY_HALL_COST, CITY_HALL_POP_REQ, HOUSING_CAP,
    MAX_LEVEL, PRODUCERS, SIM_DEFICIT_HORIZON, SIM_INVEST_WAIT, SIM_MAX_EXTRA, TYPICAL_LAND_MOD,
};

// ---------------------------------------------------------------------------
// HCI constants
// ---------------------------------------------------------------------------

/// Fitts intercept (s) and slope (s/bit) for a mouse.
pub const FITTS_A: f32 = 0.10;
pub const FITTS_B: f32 = 0.15;
/// KLM operators (s).
pub const KLM_K: f32 = 0.20;
pub const KLM_P: f32 = 1.10;
pub const KLM_H: f32 = 0.40;
pub const KLM_M: f32 = 1.35;
/// Hick–Hyman intercept and slopes (s, s/bit).
pub const HICK_A: f32 = 0.20;
pub const HICK_B_NOVICE: f32 = 0.15;
pub const HICK_B_EXPERT: f32 = 0.08;
/// One eye fixation when reading a number / label (s).
pub const FIXATION: f32 = 0.25;
/// UI feedback latency after a click (animation, redraw) (s).
pub const SYSTEM_RESPONSE: f32 = 0.10;

// ---------------------------------------------------------------------------
// Screen geometry (planned UI, 1400×860 window, zoom 1)
// ---------------------------------------------------------------------------

pub const WINDOW: (f32, f32) = (1400.0, 860.0);
/// Toolbar / build-menu buttons: 100×34 px (effective width = smaller side).
pub const BUTTON: (f32, f32) = (100.0, 34.0);
/// Map tile (isometric diamond) 96×48 px; effective width 48.
pub const TILE: (f32, f32) = (96.0, 48.0);
/// Info-panel [Upgrade] button: same size as a toolbar button.
/// Average distances (px):
/// toolbar (top strip) -> a city tile near map centre
pub const D_TOOLBAR_TO_MAP: f32 = 480.0;
/// building on map -> [Upgrade] in the info panel (right side)
pub const D_MAP_TO_PANEL: f32 = 420.0;
/// map -> [Next tick] (bottom-right of the resource bar)
pub const D_MAP_TO_NEXT: f32 = 650.0;
/// build menu entry to entry (choosing inside an open menu)
pub const D_MENU_ITEM: f32 = 150.0;
/// Number of building types the build menu offers (all but City Hall).
pub const BUILD_MENU_CHOICES: u32 = 12;
/// Resources on the resource bar (+ population).
pub const RESOURCE_BAR_ITEMS: u32 = 6;

pub fn fitts(d: f32, w: f32) -> f32 {
    FITTS_A + FITTS_B * (d / w + 1.0).log2()
}

pub fn hick(n: u32, b: f32) -> f32 {
    HICK_A + b * ((n + 1) as f32).log2()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skill {
    Novice,
    Experienced,
}

/// Breakdown of one UI flow.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flow {
    pub clicks: u32,
    pub travels: u32,
    /// Fitts pointer time + clicks (K) + system response.
    pub motor: f32,
    /// Mental preparation (M) + reading / checking.
    pub thinking: f32,
    /// Hick–Hyman choice + tile search.
    pub decision: f32,
}

impl Flow {
    pub fn total(&self) -> f32 {
        self.motor + self.thinking + self.decision
    }
}

/// Place a building: [Build] menu -> choose type -> move to tile -> click -> read result.
pub fn flow_build(s: Skill) -> Flow {
    let w = BUTTON.1;
    let travel = fitts(D_TOOLBAR_TO_MAP, w) // map -> [Build]
        + fitts(D_MENU_ITEM, w)               // -> building entry
        + fitts(D_TOOLBAR_TO_MAP, TILE.1); // -> tile
    let clicks = 3;
    let motor = travel + clicks as f32 * KLM_K + clicks as f32 * SYSTEM_RESPONSE;
    match s {
        Skill::Novice => Flow {
            clicks,
            travels: 3,
            motor,
            // M before acting, read cost tooltip (5 numbers), read result (resource bar delta)
            thinking: KLM_M + 5.0 * FIXATION + RESOURCE_BAR_ITEMS as f32 * FIXATION,
            // which building + where (scan ~8 candidate tiles for land bonus)
            decision: hick(BUILD_MENU_CHOICES, HICK_B_NOVICE) + 8.0 * FIXATION,
        },
        Skill::Experienced => Flow {
            clicks,
            travels: 3,
            motor,
            thinking: KLM_M + 2.0 * FIXATION,
            decision: hick(BUILD_MENU_CHOICES, HICK_B_EXPERT) + 3.0 * FIXATION,
        },
    }
}

/// Upgrade a building: click building -> read info panel -> click [Upgrade] -> check.
pub fn flow_upgrade(s: Skill) -> Flow {
    let travel = fitts(D_TOOLBAR_TO_MAP, TILE.1) + fitts(D_MAP_TO_PANEL, BUTTON.1);
    let clicks = 2;
    let motor = travel + clicks as f32 * (KLM_K + SYSTEM_RESPONSE);
    match s {
        Skill::Novice => Flow {
            clicks,
            travels: 2,
            motor,
            // M + read panel (level, output, upkeep, 5-number cost) + check bar
            thinking: KLM_M + 10.0 * FIXATION + RESOURCE_BAR_ITEMS as f32 * FIXATION,
            decision: hick(2, HICK_B_NOVICE) + 4.0 * FIXATION, // which building to upgrade
        },
        Skill::Experienced => Flow {
            clicks,
            travels: 2,
            motor,
            thinking: KLM_M + 3.0 * FIXATION,
            decision: hick(2, HICK_B_EXPERT),
        },
    }
}

/// Recruit a unit (Fort panel): same shape as an upgrade.
pub fn flow_recruit(s: Skill) -> Flow {
    flow_upgrade(s)
}

/// City Hall upgrade: upgrade flow + checking the population requirement and the big cost.
pub fn flow_city_hall(s: Skill) -> Flow {
    let mut f = flow_upgrade(s);
    f.thinking += match s {
        Skill::Novice => KLM_M + 8.0 * FIXATION,
        Skill::Experienced => 3.0 * FIXATION,
    };
    f
}

/// One [Next tick] cycle: (point) + click + glance at resource bar.
pub fn flow_next_tick(s: Skill) -> Flow {
    match s {
        // Novice returns from the map each time and reads every number.
        Skill::Novice => Flow {
            clicks: 1,
            travels: 1,
            motor: fitts(D_MAP_TO_NEXT, BUTTON.1) + KLM_K + SYSTEM_RESPONSE,
            thinking: KLM_M + RESOURCE_BAR_ITEMS as f32 * FIXATION,
            decision: 0.0,
        },
        // Expert parks the cursor on [Next tick]: K + glance (2 fixations), no M (chunked).
        Skill::Experienced => Flow {
            clicks: 1,
            travels: 0,
            motor: KLM_K + SYSTEM_RESPONSE,
            thinking: 2.0 * FIXATION,
            decision: 0.0,
        },
    }
}

// ---------------------------------------------------------------------------
// Instrumented simulation (copy of economy::SimCity::act, logging actions)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Build(BuildingKind),
    Upgrade(BuildingKind),
    Recruit(Unit),
    CityHall,
}

#[derive(Clone, Copy, Debug)]
pub struct LoggedAction {
    /// Number of [Next tick] presses before this action (= tick it happens on).
    pub tick: u32,
    pub act: Act,
    /// Extra producer bought because saving was too slow.
    pub invest: bool,
}

#[derive(Clone, Copy, Debug)]
enum A {
    Build(BuildingKind),
    Upgrade(usize),
    Recruit(Unit),
    CityHall,
}

struct Sim {
    tick: u32,
    ch: u8,
    b: Vec<(BuildingKind, u8)>,
    pop: f32,
    stock: Stock,
    army: Army,
}

/// Buildings the economy sim starts with besides the City Hall (a human must place these).
pub fn starting_set() -> Vec<BuildingKind> {
    use BuildingKind::*;
    let mut v = vec![Farm, Mill, Mill, MetalMine, GoldMine, Commerce];
    v.extend(std::iter::repeat(Housing).take(10));
    v
}

impl Sim {
    fn new() -> Self {
        let mut b = vec![(BuildingKind::CityHall, 1)];
        b.extend(starting_set().into_iter().map(|k| (k, 1)));
        Sim { tick: 0, ch: 1, b, pop: 1000.0, stock: [1500.0, 500.0, 500.0, 500.0, 200.0], army: Army::default() }
    }
    fn levels(&self, k: BuildingKind) -> Vec<u8> {
        self.b.iter().filter(|x| x.0 == k).map(|x| x.1).collect()
    }
    fn ledger(&self) -> Ledger {
        ledger(&self.b, self.pop, &self.army, TYPICAL_LAND_MOD, false)
    }
    fn afford(&self, c: &Stock) -> bool {
        self.stock.iter().zip(c).all(|(s, c)| s >= c)
    }
    fn pay(&mut self, c: &Stock) {
        for i in 0..5 {
            self.stock[i] -= c[i];
        }
    }
    fn steady(&self, b: &[(BuildingKind, u8)], army: &Army) -> Ledger {
        let cap: f32 = b.iter().filter(|x| x.0 == BuildingKind::Housing).map(|x| HOUSING_CAP[x.1 as usize]).sum();
        ledger(b, cap.max(self.pop), army, TYPICAL_LAND_MOD, false)
    }
    fn apply(&self, a: A) -> (Vec<(BuildingKind, u8)>, Army, u8, Stock) {
        let mut b = self.b.clone();
        let mut army = self.army;
        let mut ch = self.ch;
        let cost = match a {
            A::Build(k) => {
                b.push((k, 1));
                cost_to_level(k, 1)
            }
            A::Upgrade(i) => {
                b[i].1 += 1;
                cost_to_level(b[i].0, b[i].1)
            }
            A::Recruit(u) => {
                match u {
                    Unit::Infantry => army.infantry += 1,
                    Unit::Cavalry => army.cavalry += 1,
                    Unit::Artillery => army.artillery += 1,
                    _ => {
                        army.infantry -= 1;
                        army.generals += 1;
                    }
                }
                unit_cost(u)
            }
            A::CityHall => {
                ch += 1;
                if let Some(x) = b.iter_mut().find(|x| x.0 == BuildingKind::CityHall) {
                    x.1 = ch;
                }
                CITY_HALL_COST[ch as usize]
            }
        };
        (b, army, ch, cost)
    }
    fn safe_h(&self, b: &[(BuildingKind, u8)], army: &Army, h: f32) -> bool {
        let before = self.steady(&self.b, &self.army);
        let after = self.steady(b, army);
        (0..5).all(|i| after.net[i] >= 0.0 || after.net[i] >= before.net[i] - 1e-3 || self.stock[i] + after.net[i] * h >= 0.0)
    }
    fn candidates(&self) -> Vec<A> {
        let target = standard_city(self.ch);
        let mut v = Vec::new();
        let econ: Vec<BuildingKind> =
            ALL_BUILDINGS.iter().copied().filter(|k| spec(*k).produces.is_some() || *k == BuildingKind::Housing).collect();
        let other: Vec<BuildingKind> =
            ALL_BUILDINGS.iter().copied().filter(|k| !econ.contains(k) && *k != BuildingKind::CityHall).collect();
        for group in [econ, other] {
            for &k in &group {
                if (self.levels(k).len() as u32) < count_of(&target.counts, k) {
                    v.push(A::Build(k));
                }
            }
            for &k in &group {
                let lowest = self.b.iter().enumerate().filter(|(_, b)| b.0 == k && b.1 < self.ch).min_by_key(|(_, b)| b.1);
                if let Some((i, _)) = lowest {
                    v.push(A::Upgrade(i));
                }
            }
        }
        let t = target.army;
        let a = self.army;
        if a.infantry + a.generals < t.infantry + t.generals {
            v.push(A::Recruit(Unit::Infantry));
        } else if a.generals < t.generals && a.infantry > 0 {
            v.push(A::Recruit(Unit::General));
        }
        if a.cavalry < t.cavalry {
            v.push(A::Recruit(Unit::Cavalry));
        }
        if a.artillery < t.artillery {
            v.push(A::Recruit(Unit::Artillery));
        }
        if self.ch < MAX_LEVEL && self.pop >= CITY_HALL_POP_REQ[self.ch as usize + 1] {
            v.push(A::CityHall);
        }
        v
    }
    fn log(&self, a: A, invest: bool) -> LoggedAction {
        let act = match a {
            A::Build(k) => Act::Build(k),
            A::Upgrade(i) => Act::Upgrade(self.b[i].0),
            A::Recruit(u) => Act::Recruit(u),
            A::CityHall => Act::CityHall,
        };
        LoggedAction { tick: self.tick, act, invest }
    }
    fn act(&mut self) -> Option<LoggedAction> {
        let mut blocked: Option<Stock> = None;
        for a in self.candidates() {
            let (b, army, ch, cost) = self.apply(a);
            if !self.safe_h(&b, &army, SIM_DEFICIT_HORIZON) {
                continue;
            }
            if self.afford(&cost) {
                let rec = self.log(a, false);
                self.pay(&cost);
                self.b = b;
                self.army = army;
                self.ch = ch;
                return Some(rec);
            }
            blocked = Some(cost);
            break;
        }
        if let Some(cost) = blocked {
            let l = self.ledger();
            let mut worst: Option<(BuildingKind, f32)> = None;
            for k in PRODUCERS {
                let r = spec(k).produces.unwrap().idx();
                let short = cost[r] - self.stock[r];
                if short <= 0.0 {
                    continue;
                }
                let t = short / l.net[r].max(0.01);
                if t > SIM_INVEST_WAIT && worst.map_or(true, |w| t > w.1) {
                    worst = Some((k, t));
                }
            }
            if let Some((k, _)) = worst {
                let extra = self.levels(k).len() as i64 - count_of(&standard_city(self.ch).counts, k) as i64;
                let (b, army, _, c) = self.apply(A::Build(k));
                let idle = l.workforce - l.workers_needed;
                if extra < SIM_MAX_EXTRA as i64
                    && idle >= crate::economy::workers_needed(k, self.ch) as f32
                    && self.afford(&c)
                    && self.safe_h(&b, &army, 0.0)
                {
                    let rec = self.log(A::Build(k), true);
                    self.pay(&c);
                    self.b = b;
                    return Some(rec);
                }
            }
        }
        None
    }
    fn step(&mut self) -> Option<LoggedAction> {
        let rec = self.act();
        let l = self.ledger();
        for i in 0..5 {
            self.stock[i] = (self.stock[i] + l.net[i]).max(0.0);
        }
        let culture: u32 = self.levels(BuildingKind::Culture).iter().map(|&l| l as u32).sum();
        let cap = housing_capacity(&self.levels(BuildingKind::Housing));
        let d = migration(self.pop, cap, culture, self.stock[Resource::Food.idx()]);
        self.pop = (self.pop + d).max(0.0);
        self.tick += 1;
        rec
    }
}

pub struct ActionLog {
    pub actions: Vec<LoggedAction>,
    /// Tick reported by economy::simulate() convention (tick count after the step).
    pub l2_tick: u32,
    /// [Next tick] presses made before the City Hall upgrade click.
    pub next_tick_presses: u32,
}

/// Run the instrumented sim until City Hall L2 (or max_ticks).
pub fn action_log_to_l2(max_ticks: u32) -> ActionLog {
    let mut s = Sim::new();
    let mut actions = Vec::new();
    while s.tick < max_ticks {
        if let Some(r) = s.step() {
            let done = r.act == Act::CityHall;
            actions.push(r);
            if done {
                return ActionLog { actions, l2_tick: s.tick, next_tick_presses: r.tick };
            }
        }
    }
    ActionLog { actions, l2_tick: s.tick, next_tick_presses: s.tick }
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ReportRow {
    pub label: String,
    pub tick: u32,
    pub builds: u32,
    pub upgrades: u32,
    pub other_actions: u32,
    pub clicks: u32,
    /// Cumulative seconds on [Next tick] cycles.
    pub tick_s: f32,
    /// Cumulative seconds on actions (incl. initial setup placements).
    pub action_s: f32,
    pub total_s: f32,
}

pub fn action_time(a: &Act, s: Skill) -> Flow {
    match a {
        Act::Build(_) => flow_build(s),
        Act::Upgrade(_) => flow_upgrade(s),
        Act::Recruit(_) => flow_recruit(s),
        Act::CityHall => flow_city_hall(s),
    }
}

/// Cumulative rows at every `step` ticks and at the L2 upgrade. Row 0 = setup: placing the
/// 16 starting buildings (the sim's start set) on an empty map with only a City Hall.
pub fn report(s: Skill, step: u32) -> Vec<ReportRow> {
    let log = action_log_to_l2(5000);
    let nt = flow_next_tick(s);
    let setup = starting_set().len() as u32;
    let bf = flow_build(s);
    let mut rows = Vec::new();
    let row = |label: String, tick: u32, upto: &[LoggedAction]| {
        let builds = setup + upto.iter().filter(|a| matches!(a.act, Act::Build(_))).count() as u32;
        let upgrades = upto.iter().filter(|a| matches!(a.act, Act::Upgrade(_))).count() as u32;
        let other = upto.len() as u32 + setup - builds - upgrades;
        let action_s = setup as f32 * bf.total() + upto.iter().map(|a| action_time(&a.act, s).total()).sum::<f32>();
        let action_clicks = setup * bf.clicks + upto.iter().map(|a| action_time(&a.act, s).clicks).sum::<u32>();
        let tick_s = tick as f32 * nt.total();
        ReportRow {
            label,
            tick,
            builds,
            upgrades,
            other_actions: other,
            clicks: action_clicks + tick * nt.clicks,
            tick_s,
            action_s,
            total_s: tick_s + action_s,
        }
    };
    let mut t = 0;
    while t < log.next_tick_presses {
        let upto: Vec<_> = log.actions.iter().copied().filter(|a| a.tick <= t).collect();
        rows.push(row(format!("tick {}", t), t, &upto));
        t += step;
    }
    rows.push(row("City Hall L2".to_string(), log.next_tick_presses, &log.actions));
    rows
}

/// Total seconds to L2 for a skill level, with [Next tick] advancing `ticks_per_click` ticks
/// (1 = manual stepping). Used for the recommendations.
pub fn total_with_batching(s: Skill, ticks_per_click: u32) -> f32 {
    let log = action_log_to_l2(5000);
    let mut ticks = log.next_tick_presses;
    // Actions interrupt batches: each action costs at most one extra press (stop/realign).
    let presses = (ticks + ticks_per_click - 1) / ticks_per_click + if ticks_per_click > 1 { log.actions.len() as u32 } else { 0 };
    ticks = presses;
    let setup = starting_set().len() as f32 * flow_build(s).total();
    setup + log.actions.iter().map(|a| action_time(&a.act, s).total()).sum::<f32>() + ticks as f32 * flow_next_tick(s).total()
}

/// Wall-clock to L2 with auto-advance at `ticks_per_sec`: game time + action time (paused while acting).
pub fn total_with_autotick(s: Skill, ticks_per_sec: f32) -> f32 {
    let log = action_log_to_l2(5000);
    let setup = starting_set().len() as f32 * flow_build(s).total();
    setup + log.actions.iter().map(|a| action_time(&a.act, s).total()).sum::<f32>() + log.next_tick_presses as f32 / ticks_per_sec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitts_values() {
        assert!((fitts(0.0, 34.0) - FITTS_A).abs() < 1e-6);
        let t = fitts(D_TOOLBAR_TO_MAP, TILE.1);
        assert!(t > 0.5 && t < 0.8, "{t}");
    }

    #[test]
    fn hick_12_choices() {
        let t = hick(12, HICK_B_NOVICE);
        assert!((t - (0.2 + 0.15 * 13f32.log2())).abs() < 1e-5);
    }

    #[test]
    fn expert_faster_than_novice() {
        for f in [flow_build, flow_upgrade, flow_city_hall, flow_next_tick] {
            assert!(f(Skill::Experienced).total() < f(Skill::Novice).total());
        }
    }

    #[test]
    fn instrumented_sim_matches_economy() {
        let log = action_log_to_l2(5000);
        let r = crate::economy::simulate(5000);
        assert_eq!(Some(log.l2_tick), r.ch_reached[2]);
        assert_eq!(log.actions.last().unwrap().act, Act::CityHall);
    }

    #[test]
    fn report_is_monotonic_and_prints() {
        for s in [Skill::Novice, Skill::Experienced] {
            let rows = report(s, 100);
            for w in rows.windows(2) {
                assert!(w[1].total_s >= w[0].total_s);
            }
            let last = rows.last().unwrap();
            println!("{:?}: flows build {:?}\n upgrade {:?}\n ch {:?}\n tick {:?}", s, flow_build(s), flow_upgrade(s), flow_city_hall(s), flow_next_tick(s));
            for r in &rows {
                println!(
                    "{:>13} t={:>4} builds={:>3} upg={:>2} other={:>2} clicks={:>5} tick_s={:>7.1} act_s={:>6.1} total={:>7.1}s ({:.1} min)",
                    r.label, r.tick, r.builds, r.upgrades, r.other_actions, r.clicks, r.tick_s, r.action_s, r.total_s, r.total_s / 60.0
                );
            }
            assert!(last.label == "City Hall L2");
            for n in [1, 5, 10, 25] {
                println!("  batch {n}: {:.1} min", total_with_batching(s, n) / 60.0);
            }
            for tps in [1.0, 2.0, 4.0, 10.0] {
                println!("  auto {tps}/s: {:.1} min", total_with_autotick(s, tps) / 60.0);
            }
        }
        let log = action_log_to_l2(5000);
        for a in &log.actions {
            println!("{:>4} {:?}{}", a.tick, a.act, if a.invest { " (invest)" } else { "" });
        }
    }
}
