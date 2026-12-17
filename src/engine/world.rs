//! World state, turn phases (planning / commit / execution / report) and the day resolver.

use super::battle::{self, SideSetup};
use super::economy::{self as eco, BuildingKind, SimCity, Stock};
use super::fog::{self, Intel, Sighting};
use super::logistics as lg;
use super::campaign::{RoadProject, Route, TrainOrder};
use super::map::{cheb, Map, Tile};
use super::names;
use super::nations::{Nation, NationMods, NationTable};
use super::params::EngineParams;
use super::sim;
use super::units::*;
use super::{mix, Rng};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct City {
    pub id: usize,
    pub name: String,
    pub side: SideId,
    pub tile: Tile,
    pub econ: SimCity,
    /// Explorers idle in the city (not embedded, not lone).
    pub explorers: u32,
    pub occupied_days: u32,
    pub ch2_day: Option<u32>,
    /// Trained (or surviving) soldiers waiting in the city, not in a battalion.
    pub depot: Vec<Figure>,
    /// Fort training queue (front first).
    pub train_queue: Vec<TrainOrder>,
    /// Fractional Fort capacity carried over between days.
    pub train_progress: f32,
    /// Day of the last emergency draft.
    pub draft_day: Option<u32>,
    /// The economy governor builds and upgrades by itself (AI cities always; player toggle).
    pub auto_build: bool,
}

impl City {
    pub fn fort_level(&self) -> u8 {
        self.econ.buildings.iter().filter(|b| b.0 == BuildingKind::Fort).map(|b| b.1).max().unwrap_or(0)
    }
    pub fn building_level(&self, k: BuildingKind) -> u8 {
        self.econ.buildings.iter().filter(|b| b.0 == k).map(|b| b.1).max().unwrap_or(0)
    }
    pub fn port_level(&self) -> u8 {
        self.building_level(BuildingKind::Port)
    }
    pub fn tavern_level(&self) -> u8 {
        self.econ.buildings.iter().filter(|b| b.0 == BuildingKind::Tavern).map(|b| b.1).max().unwrap_or(0)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Side {
    pub id: SideId,
    pub name: String,
    pub ai: bool,
    pub alive: bool,
    pub intel: Intel,
    /// Enemy unit -> global sub-step index since which it has been continuously detected.
    pub seen_since: BTreeMap<UnitId, u32>,
    /// Override for the AI's embedded explorers per battalion (experiments).
    pub embed_override: Option<u32>,
    pub nation: Nation,
    /// Battalions raised so far (names).
    pub raised: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum BuildAction {
    Build(BuildingKind),
    Upgrade(usize),
    CityHall,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct PendingBuild {
    pub id: u32,
    pub side: SideId,
    pub city: usize,
    pub action: BuildAction,
    pub reserved: Stock,
    pub priority: u32,
    pub retry: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Planning,
    Executing { day: u32, sub: u8 },
    Report,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum TurnLength {
    /// Campaign (5) or peace (30) days, chosen automatically (TURN_PHASES.md 6).
    Auto,
    Days(u32),
    /// Run until an event (battle, sighting, build, city hall level) or `until_event_max`.
    UntilEvent,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    Battle,
    Sighted,
    Lost,
    OrderDone,
    OrderFailed,
    Built,
    BuildFailed,
    Economy,
    Logistics,
    Captured,
    Explorer,
    Training,
    Trade,
    Promotion,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Report {
    pub day: u32,
    pub sub: u8,
    /// Side the despatch is addressed to (None = both).
    pub side: Option<SideId>,
    pub kind: ReportKind,
    pub at: Option<Tile>,
    pub text: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct BattleRecord {
    pub day: u32,
    pub tile: Tile,
    pub attacker: SideId,
    pub units: [Vec<UnitId>; 2],
    pub fielded: [u32; 2],
    pub losses: [u32; 2],
    /// Index into `units` of the winner (0 = attacker), None = draw.
    pub winner: Option<usize>,
    pub ambush: bool,
    /// Embedded explorers per side at the time of the battle.
    pub explorers: [u32; 2],
    pub rounds: u32,
    pub charges: [i32; 2],
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SideMetrics {
    pub casualties: u32,
    pub deserted: u32,
    pub war_gold: f32,
    pub war_food: f32,
    pub mobilise_cost: Stock,
    pub train_cost: Stock,
    pub trained: u32,
    pub drafted: u32,
    pub trade_gold: f32,
    pub cargo_moved: f32,
    pub road_tiles: u32,
    pub promotions: u32,
    pub field_promotions: u32,
    pub level_ups: u32,
    pub sightings: u32,
    pub sight_dist_sum: u32,
    pub bankrupt_days: u32,
    pub explorers_lost: u32,
    pub general_level_ups: u32,
    /// City-days with a food shortage (granary empty) and the most sectors stopped at once.
    pub starving_city_days: u32,
    pub max_degraded: u8,
    /// Battalion-days unfed (no food at all) in the field.
    pub unfed_days: u32,
    pub settlers_built: u32,
    pub cities_founded: u32,
    pub settlers_lost: u32,
    /// (day, gold, food) every 30 days, summed over the side's cities.
    pub stock_curve: Vec<(u32, f32, f32)>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub sides: Vec<SideMetrics>,
    pub sorties: Vec<u32>,
    pub heal_days: Vec<u32>,
    pub curves: Vec<Vec<(u32, i32, i32)>>,
    pub interceptions_evaded: u32,
    pub winner: Option<SideId>,
    pub end_day: Option<u32>,
}

/// Outcome of a battle fought in the tactical battle program (see `resolve_pending_battle_tactical`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct TacticalResult {
    /// Some(true) = the attacker won, Some(false) = the defender won, None = draw.
    pub att_won: Option<bool>,
    /// Surviving soldiers [infantry, cavalry, artillery] of [attacker, defender].
    pub survivors: [[u32; 3]; 2],
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct World {
    pub map: Map,
    pub p: EngineParams,
    pub sp: sim::Params,
    pub seed: u64,
    pub day: u32,
    pub turn: u32,
    pub phase: Phase,
    pub sides: Vec<Side>,
    pub cities: Vec<City>,
    pub battalions: Vec<Battalion>,
    pub explorers: Vec<ExplorerGroup>,
    pub settlers: Vec<super::settlers::Settler>,
    pub builds: Vec<PendingBuild>,
    pub log: Vec<Report>,
    pub battles: Vec<BattleRecord>,
    pub metrics: Metrics,
    pub radius_by_ch: [i32; 5],
    pub nations: NationTable,
    pub routes: Vec<Route>,
    pub road_projects: Vec<RoadProject>,
    /// Pairs of sides at peace (min, max); all other pairs are at war.
    pub peace: BTreeSet<(SideId, SideId)>,
    pub(crate) next_id: u32,
    pub(crate) next_tag: u32,
    undo: Vec<(Vec<(UnitId, Order)>, Vec<PendingBuild>)>,
    redo: Vec<(Vec<(UnitId, Order)>, Vec<PendingBuild>)>,
    pub(crate) events_this_turn: u32,
    /// Battalion tiles at the start of the current sub-step (swap detection).
    sub_starts: BTreeMap<UnitId, Tile>,
    /// When set, `contacts` pauses and stores a `PendingBattle` instead of auto-resolving
    /// whenever this side is involved in a contact battle.
    pub pause_on_battle_for: Option<SideId>,
    pub pending_battle: Option<PendingBattle>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct PendingBattle {
    pub sub: u8,
    pub nth: u64,
    pub init_id: UnitId,
    pub att_side: SideId,
    pub def_side: SideId,
    pub members: Vec<UnitId>,
    pub tile: Tile,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExecStage {
    Economy,
    Moving,
    Done,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum ExecStep {
    EconomyDone,
    Moved { any_moved: bool },
    Paused(PendingBattle),
    Finished(TurnSummary),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct TurnExec {
    pub len: TurnLength,
    pub days_total: u32,
    pub days_done: u32,
    pub first_day: u32,
    pub first_log: usize,
    pub first_battles: usize,
    pub sub: u8,
    pub day_started: bool,
    pub battled: BTreeSet<(UnitId, UnitId)>,
    pub stage: ExecStage,
    pub round: u32,
    #[serde(default)]
    pub(crate) contacts_pending: bool,
    #[serde(default)]
    pub(crate) pending_sub: u8,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum StepStatus {
    Paused(PendingBattle),
    Finished(TurnSummary),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct TurnSummary {
    pub turn: u32,
    pub first_day: u32,
    pub days: u32,
    pub reports: std::ops::Range<usize>,
    pub battles: u32,
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ScenarioCfg {
    pub w: i32,
    pub h: i32,
    pub cities_per_side: usize,
    pub ai: [bool; 2],
    /// Explorers embedded per battalion for each side (None = AI default).
    pub embed: [Option<u32>; 2],
    /// Start cities from an economy warm-up of this many days (None = params.warmup_days).
    pub warmup: Option<u32>,
    pub nations: [Nation; 2],
    /// true = each side starts with a Settler and a small battalion (no city); false = the
    /// legacy start with warmed-up cities.
    pub settler_start: bool,
}

impl Default for ScenarioCfg {
    fn default() -> Self {
        ScenarioCfg { w: 48, h: 28, cities_per_side: 2, ai: [true, true], embed: [None, None], warmup: None, nations: [Nation::Spain, Nation::Britain], settler_start: true }
    }
}

thread_local! {
    static WARM: std::cell::RefCell<BTreeMap<u32, SimCity>> = const { std::cell::RefCell::new(BTreeMap::new()) };
}

/// A city economy after `days` of the documented economy simulation (cached).
pub fn warmed_city(days: u32) -> SimCity {
    WARM.with(|w| {
        if let Some(c) = w.borrow().get(&days) {
            return c.clone();
        }
        let mut c = SimCity::new();
        for _ in 0..days {
            c.step();
        }
        w.borrow_mut().insert(days, c.clone());
        c
    })
}

impl World {
    /// Empty world on a map (no sides or cities yet).
    pub fn new(map: Map, p: EngineParams, seed: u64) -> World {
        let mut radius_by_ch = [1; 5];
        for (l, r) in radius_by_ch.iter_mut().enumerate().skip(1) {
            *r = eco::city_radius(l as u8);
        }
        World {
            map: {
                let mut m = map;
                m.road_cost = p.road_move_cost;
                m
            },
            p,
            sp: sim::Params::defaults(),
            seed,
            day: 0,
            turn: 1,
            phase: Phase::Planning,
            sides: vec![],
            cities: vec![],
            battalions: vec![],
            explorers: vec![],
            settlers: vec![],
            builds: vec![],
            log: vec![],
            battles: vec![],
            metrics: Metrics::default(),
            radius_by_ch,
            nations: NationTable::default(),
            routes: vec![],
            road_projects: vec![],
            peace: BTreeSet::new(),
            next_id: 1,
            next_tag: 1,
            undo: vec![],
            redo: vec![],
            events_this_turn: 0,
            sub_starts: BTreeMap::new(),
            pause_on_battle_for: None,
            pending_battle: None,
        }
    }

    pub fn add_side(&mut self, name: &str, ai: bool) -> SideId {
        let id = self.sides.len();
        self.sides.push(Side { id, name: name.into(), ai, alive: true, intel: Intel { side: id, ..Default::default() }, seen_since: BTreeMap::new(), embed_override: None, nation: [Nation::Spain, Nation::Britain, Nation::France, Nation::Dutch, Nation::Portugal][id % 5], raised: 0 });
        self.metrics.sides.push(SideMetrics::default());
        id
    }

    pub fn add_city(&mut self, side: SideId, name: &str, tile: Tile, econ: SimCity) -> usize {
        let id = self.cities.len();
        let ch2 = if econ.ch >= 2 { Some(0) } else { None };
        self.cities.push(City { id, name: name.into(), side, tile, econ, explorers: 0, occupied_days: 0, ch2_day: ch2, depot: vec![], train_queue: vec![], train_progress: 0.0, draft_day: None, auto_build: self.sides.get(side).map(|s| s.ai).unwrap_or(true) });
        id
    }

    pub fn new_id(&mut self) -> UnitId {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn figure(&mut self, kind: FigKind, level: u8) -> Figure {
        let mut f = make_figure(kind, level, &self.sp, &self.p);
        f.tag = self.next_tag;
        self.next_tag += 1;
        f
    }

    /// Whether a side's nation fields artillery (Natives do not).
    pub fn side_has_artillery(&self, side: SideId) -> bool {
        self.sides.get(side).map(|s| s.nation.has_artillery()).unwrap_or(true)
    }

    /// Nation modifiers of a side (scaled by `nation_mod_scale`).
    pub fn mods(&self, side: SideId) -> NationMods {
        let n = self.sides.get(side).map(|s| s.nation).unwrap_or(Nation::Spain);
        self.nations.get(n).scaled(self.p.nation_mod_scale)
    }

    /// A new figure of a side: standard stats with the nation's HP modifier.
    pub fn figure_for(&mut self, side: SideId, kind: FigKind, level: u8) -> Figure {
        // nations without artillery (Natives) get carbine cavalry in place of a gun
        let kind = if kind == FigKind::Artillery && !self.side_has_artillery(side) { FigKind::Cavalry } else { kind };
        let mut f = self.figure(kind, level);
        let m = self.mods(side);
        let mult = match kind {
            FigKind::Cavalry => m.cav_hp_mult,
            FigKind::Artillery => m.art_hp_mult,
            _ => m.inf_hp_mult,
        };
        let hp = ((f.max_hp as f32 * mult).round() as i32).max(1);
        f.max_hp = hp;
        f.hp = hp;
        f
    }

    /// Suggest an unused general name for a side (the UI lets the player edit it).
    pub fn suggest_general_name(&self, side: SideId) -> String {
        let used: Vec<String> = self.battalions.iter().map(|b| b.general.name.clone()).collect();
        let n = self.sides.get(side).map(|s| s.nation).unwrap_or(Nation::Spain);
        names::suggest_name(n, mix(self.seed ^ ((self.next_id as u64) << 20) ^ side as u64), &used)
    }

    /// Standard battalion (1 general + 24 inf + 3 cav + 3 art) standing in a city, not mobilised.
    pub fn add_battalion(&mut self, side: SideId, home: usize, tile: Tile) -> UnitId {
        let mut figs = vec![];
        for (k, n) in [(FigKind::Infantry, 24), (FigKind::Cavalry, 3), (FigKind::Artillery, 3)] {
            for _ in 0..n {
                let f = self.figure_for(side, k, 1);
                figs.push(f);
            }
        }
        let name = self.suggest_general_name(side);
        let g = GeneralInfo::new(name, self.p.gen_start_level as u8, FigKind::General);
        self.add_battalion_with(side, home, tile, g, figs)
    }

    /// A battalion led by `general` with the given soldiers (a General figure is added).
    pub fn add_battalion_with(&mut self, side: SideId, home: usize, tile: Tile, general: GeneralInfo, soldiers: Vec<Figure>) -> UnitId {
        let mut figs = vec![self.figure_for(side, FigKind::General, general.level)];
        figs.extend(soldiers.into_iter().filter(|f| f.kind != FigKind::General));
        let id = self.new_id();
        self.sides[side].raised += 1;
        let n = self.sides[side].raised;
        self.battalions.push(Battalion {
            id,
            side,
            home,
            name: format!("{}-{}", self.sides[side].name, n),
            tile,
            mp: 0.0,
            figures: figs,
            route: vec![],
            tail: 0,
            explorers: 0,
            food: 0,
            powder: 0,
            starve: 0,
            order: Order::hold(),
            moved_today: false,
            turn_tiles_moved: 0,
            held_days: 0,
            mobilised: false,
            pack_tail: None,
            routed_day: None,
            stats: BatStats::default(),
            general,
        });
        id
    }

    pub fn add_explorers(&mut self, side: SideId, home: usize, tile: Tile, n: u32, order: Order) -> UnitId {
        let id = self.new_id();
        let food = (self.p.explorer_carry as u32 * n) as i32;
        self.explorers.push(ExplorerGroup { id, side, home, tile, mp: 0.0, n, route: vec![], food, starve: 0, order, turn_tiles_moved: 0 });
        id
    }

    /// Two-side scenario on a generated map: capitals at the west and east ends.
    pub fn scenario(seed: u64, p: EngineParams, cfg: &ScenarioCfg) -> World {
        let map = Map::generate(cfg.w, cfg.h, seed);
        let mut w = World::new(map, p, seed);
        let a = w.add_side("Blue", cfg.ai[0]);
        let b = w.add_side("Red", cfg.ai[1]);
        w.sides[a].nation = cfg.nations[0];
        w.sides[b].nation = cfg.nations[1];
        let mut warm = warmed_city(cfg.warmup.unwrap_or(w.p.warmup_days as u32));
        // from now on soldiers come only from Fort training orders (decision 3)
        warm.auto_recruit = false;
        let mut rng = Rng::new(seed ^ 0xC17E);
        if cfg.settler_start {
            // designer add-on: one Settler + a small battalion per side, no city yet
            let mut starts = vec![];
            for (side, x0) in [(a, 4), (b, cfg.w - 5)] {
                let jitter = (rng.below(3) as i32 - 1, rng.below(5) as i32 - 2);
                let t = w.nearest_land((x0 + 2 * (side as i32 * -2 + 1) + jitter.0, cfg.h / 2 + jitter.1));
                w.settler_start(side, t);
                w.sides[side].embed_override = cfg.embed[side];
                starts.push(t);
            }
            w.carve_corridor(starts[0], starts[1]);
            return w;
        }
        for (side, x0) in [(a, 4), (b, cfg.w - 5)] {
            for k in 0..cfg.cities_per_side {
                let xt = if side == a { x0 + (k as i32) * cfg.w / 5 } else { x0 - (k as i32) * cfg.w / 5 };
                let yt = if k == 0 { cfg.h / 2 } else if k % 2 == 1 { cfg.h / 4 } else { 3 * cfg.h / 4 };
                let jitter = (rng.below(5) as i32 - 2, rng.below(5) as i32 - 2);
                let t = w.nearest_land((xt + jitter.0, yt + jitter.1));
                // clear the city tile so it is passable grassland
                w.map.set(t, super::map::Terrain::Grassland);
                let name = format!("{}{}", if side == a { "B" } else { "R" }, k + 1);
                let c = w.add_city(side, &name, t, warm.clone());
                w.cities[c].explorers = 2;
            }
            w.sides[side].embed_override = cfg.embed[side];
        }
        // connect capitals with a guaranteed land corridor (generated maps can split)
        let (ca, cb) = (w.cities[0].tile, w.cities[cfg.cities_per_side].tile);
        w.carve_corridor(ca, cb);
        for c in 1..w.cities.len() {
            let (from, to) = (w.cities[c].tile, w.capital_of(w.cities[c].side).map(|i| w.cities[i].tile).unwrap_or(ca));
            w.carve_corridor(from, to);
        }
        // decision N5: capitals are coastal ports, so their radius must cover some sea
        for side in [a, b] {
            if let Some(c) = w.capital_of(side) {
                let (t, r) = (w.cities[c].tile, w.city_radius(c));
                w.ensure_coast(t, r);
            }
        }
        for c in 0..w.cities.len() {
            w.init_city_army(c);
        }
        w
    }

    /// Make sure a city centre at `t` with radius `r` covers offshore sea next to land (a Port
    /// site): if not, flood a short stretch of coast on the side of the nearest map edge.
    pub fn ensure_coast(&mut self, t: Tile, r: i32) {
        if super::campaign::port_site_at(&self.map, t, r).is_some() {
            return;
        }
        let (w, h) = (self.map.w, self.map.h);
        let dists = [(t.0, (-1, 0)), (w - 1 - t.0, (1, 0)), (t.1, (0, -1)), (h - 1 - t.1, (0, 1))];
        let d: (i32, i32) = dists.iter().min_by_key(|x| x.0).map(|x| x.1).unwrap_or((-1, 0));
        let side = (d.1.abs(), d.0.abs());
        for k in -1..=1 {
            for depth in [r, r - 1] {
                let s = (t.0 + d.0 * depth + side.0 * k, t.1 + d.1 * depth + side.1 * k);
                if self.map.inside(s) && s != t {
                    self.map.set(s, super::map::Terrain::CoastShallows);
                }
            }
        }
    }

    /// Scenario start: the warmed-up city's army becomes battalions (one per general, standard
    /// composition, starting generals at `gen_start_level`); leftover soldiers wait in the depot.
    pub fn init_city_army(&mut self, c: usize) {
        let side = self.cities[c].side;
        let tile = self.cities[c].tile;
        let a = self.cities[c].econ.army;
        let mut left = [a.infantry, a.cavalry, a.artillery];
        for _ in 0..a.generals {
            let want = [24u32, 3, 3];
            let mut figs = vec![];
            for (k, kind) in [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery].into_iter().enumerate() {
                let n = want[k].min(left[k]);
                left[k] -= n;
                for _ in 0..n {
                    let f = self.figure_for(side, kind, 1);
                    figs.push(f);
                }
            }
            let name = self.suggest_general_name(side);
            let g = GeneralInfo::new(name, self.p.gen_start_level as u8, FigKind::General);
            self.add_battalion_with(side, c, tile, g, figs);
        }
        for (k, kind) in [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery].into_iter().enumerate() {
            for _ in 0..left[k] {
                let f = self.figure_for(side, kind, 1);
                self.cities[c].depot.push(f);
            }
        }
    }

    fn carve_corridor(&mut self, a: Tile, b: Tile) {
        if self.map.find_path(a, b, &|_| 0.0).is_some() {
            return;
        }
        let mut t = a;
        while t != b {
            t = (t.0 + (b.0 - t.0).signum(), t.1 + (b.1 - t.1).signum());
            if !self.map.at(t).passable() {
                self.map.set(t, super::map::Terrain::Grassland);
            }
        }
    }

    fn nearest_land(&self, t: Tile) -> Tile {
        let t = (t.0.clamp(2, self.map.w - 3), t.1.clamp(2, self.map.h - 3));
        for r in 0..self.map.w.max(self.map.h) {
            for dy in -r..=r {
                for dx in -r..=r {
                    let n = (t.0 + dx, t.1 + dy);
                    if self.map.inside(n) && cheb(n, t) == r && self.map.at(n).passable() && self.map.at(n) != super::map::Terrain::Mountain {
                        return n;
                    }
                }
            }
        }
        t
    }

    // -----------------------------------------------------------------------
    // Queries
    // -----------------------------------------------------------------------

    pub fn city_radius(&self, c: usize) -> i32 {
        self.radius_by_ch[self.cities[c].econ.ch.clamp(1, 4) as usize]
    }
    pub fn capital_of(&self, side: SideId) -> Option<usize> {
        self.cities.iter().find(|c| c.side == side).map(|c| c.id)
    }
    /// Friendly city whose radius contains the tile.
    pub fn friendly_city_at(&self, side: SideId, t: Tile) -> Option<usize> {
        self.cities.iter().filter(|c| c.side == side && cheb(c.tile, t) <= self.city_radius(c.id)).min_by_key(|c| (cheb(c.tile, t), c.id)).map(|c| c.id)
    }
    pub fn nearest_friendly_city(&self, side: SideId, t: Tile) -> Option<usize> {
        self.cities.iter().filter(|c| c.side == side).min_by_key(|c| (cheb(c.tile, t), c.id)).map(|c| c.id)
    }
    pub fn bat(&self, id: UnitId) -> Option<&Battalion> {
        self.battalions.iter().find(|b| b.id == id)
    }
    pub fn bat_mut(&mut self, id: UnitId) -> Option<&mut Battalion> {
        self.battalions.iter_mut().find(|b| b.id == id)
    }
    pub fn radius_of_bat(&self, b: &Battalion) -> i32 {
        lg::detection_radius(b.explorers, &self.p)
    }
    /// Friendly city serving as the battalion's travel-range origin (friendly city containing
    /// the battalion, else nearest friendly city preferring `b.home` on ties, else `b.home`).
    pub fn battalion_travel_origin_city(&self, bat_id: UnitId) -> Option<usize> {
        let b = self.bat(bat_id)?;
        if let Some(c) = self.friendly_city_at(b.side, b.tile) {
            return Some(c);
        }
        if let Some(c) = self.cities.iter().filter(|c| c.side == b.side).min_by_key(|c| (cheb(c.tile, b.tile), c.id != b.home, c.id)).map(|c| c.id) {
            return Some(c);
        }
        self.cities.get(b.home).filter(|c| c.side == b.side).map(|c| c.id)
    }
    /// Home city or nearest friendly city tile from which the battalion's travel range is measured.
    /// Returns `None` if the side currently owns no friendly cities (e.g. before founding a capital).
    pub fn battalion_travel_origin(&self, bat_id: UnitId) -> Option<Tile> {
        self.battalion_travel_origin_city(bat_id).map(|c| self.cities[c].tile)
    }
    /// Maximum travel distance in tiles a battalion can march per Execution Phase.
    /// Sums `base_travel_range` + City Hall bonus + Fort bonus + General Range XP bonus + nation bonus.
    pub fn battalion_max_travel_range(&self, bat_id: UnitId) -> u32 {
        let Some(b) = self.bat(bat_id) else { return 0 };
        let origin_city = self.battalion_travel_origin_city(bat_id);
        let home_city = self.cities.get(b.home).filter(|c| c.side == b.side).map(|c| c.id);
        let ch = [origin_city, home_city].into_iter().flatten().map(|c| self.cities[c].econ.ch).max().unwrap_or(1);
        let fort = [origin_city, home_city].into_iter().flatten().map(|c| self.cities[c].fort_level()).max().unwrap_or(0);
        let base = self.p.base_travel_range.max(0.0);
        let ch_bonus = (ch.saturating_sub(1) as f32) * self.p.travel_range_per_city_hall.max(0.0);
        let fort_bonus = (fort as f32) * self.p.travel_range_per_fort.max(0.0);
        let xp_bonus = b.general.travel_range_bonus(&self.p) as f32;
        let nation_bonus = ((self.mods(b.side).march_mult - 1.0).max(0.0) * 20.0).round();
        (base + ch_bonus + fort_bonus + xp_bonus + nation_bonus).round().max(0.0) as u32
    }
    /// Remaining tiles this battalion can travel in the current Execution Phase.
    pub fn battalion_remaining_travel(&self, bat_id: UnitId) -> u32 {
        let Some(b) = self.bat(bat_id) else { return 0 };
        self.battalion_max_travel_range(bat_id).saturating_sub(b.turn_tiles_moved)
    }
    /// Chebyshev distance in tiles from the battalion's travel origin to `tile`.
    pub fn tile_distance_from_origin(&self, bat_id: UnitId, tile: Tile) -> Option<u32> {
        self.battalion_travel_origin(bat_id).map(|origin| cheb(origin, tile).max(0) as u32)
    }
    /// Whether `tile` is within `battalion_max_travel_range` tiles from its travel origin.
    /// Returns `true` when the side has no friendly cities yet (e.g. settler start).
    pub fn is_tile_within_travel_range(&self, bat_id: UnitId, tile: Tile) -> bool {
        match self.tile_distance_from_origin(bat_id, tile) {
            Some(dist) => dist <= self.battalion_max_travel_range(bat_id),
            None => self.bat(bat_id).is_some(),
        }
    }
    pub fn reserved(&self, city: usize) -> Stock {
        let mut r = [0.0; 5];
        for b in self.builds.iter().filter(|b| b.city == city) {
            for i in 0..5 {
                r[i] += b.reserved[i];
            }
        }
        r
    }
    /// Stock minus reservations (what the resource bar shows as available).
    pub fn available(&self, city: usize) -> Stock {
        let r = self.reserved(city);
        let s = self.cities[city].econ.stock;
        [s[0] - r[0], s[1] - r[1], s[2] - r[2], s[3] - r[3], s[4] - r[4]]
    }
    pub(crate) fn report(&mut self, sub: u8, side: Option<SideId>, kind: ReportKind, at: Option<Tile>, text: String) {
        self.log.push(Report { day: self.day, sub, side, kind, at, text });
    }

    // -----------------------------------------------------------------------
    // Planning phase
    // -----------------------------------------------------------------------

    fn snapshot(&self) -> (Vec<(UnitId, Order)>, Vec<PendingBuild>) {
        let mut o: Vec<(UnitId, Order)> = self.battalions.iter().map(|b| (b.id, b.order.clone())).collect();
        o.extend(self.explorers.iter().map(|e| (e.id, e.order.clone())));
        (o, self.builds.clone())
    }
    fn restore(&mut self, s: (Vec<(UnitId, Order)>, Vec<PendingBuild>)) {
        for (id, o) in s.0 {
            if let Some(b) = self.battalions.iter_mut().find(|b| b.id == id) {
                b.order = o;
                b.route.clear();
            } else if let Some(e) = self.explorers.iter_mut().find(|e| e.id == id) {
                e.order = o;
                e.route.clear();
            }
        }
        self.builds = s.1;
    }
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(s) => {
                let cur = self.snapshot();
                self.redo.push(cur);
                self.restore(s);
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(s) => {
                let cur = self.snapshot();
                self.undo.push(cur);
                self.restore(s);
                true
            }
            None => false,
        }
    }
    fn push_undo(&mut self) {
        let s = self.snapshot();
        self.undo.push(s);
        self.redo.clear();
    }

    /// Give a persistent order to a battalion or explorer group (planning phase only).
    /// Far-away destinations beyond the per-turn travel distance limit are accepted in Planning;
    /// units march up to their per-turn allowance each Execution Phase until arrival.
    pub fn set_order(&mut self, unit: UnitId, mut order: Order) -> Result<(), String> {
        if self.phase != Phase::Planning {
            return Err("orders can only be changed during planning".into());
        }
        order.issued_turn = self.turn;
        self.push_undo();
        if let Some(b) = self.battalions.iter_mut().find(|b| b.id == unit) {
            if b.order != order {
                b.route.clear();
            }
            b.order = order;
            return Ok(());
        }
        if let Some(e) = self.explorers.iter_mut().find(|e| e.id == unit) {
            if e.order != order {
                e.route.clear();
            }
            e.order = order;
            return Ok(());
        }
        self.undo.pop();
        Err(format!("no unit {unit}"))
    }

    pub fn build_cost(&self, city: usize, a: BuildAction) -> Result<Stock, String> {
        let c = &self.cities[city].econ;
        match a {
            BuildAction::Build(k) => Ok(eco::cost_to_level(k, 1)),
            BuildAction::Upgrade(i) => {
                let (k, lv) = *c.buildings.get(i).ok_or("no such building")?;
                if !eco::can_upgrade(k, lv, c.ch) {
                    return Err("cannot upgrade beyond the City Hall level".into());
                }
                Ok(eco::cost_to_level(k, lv + 1))
            }
            BuildAction::CityHall => {
                if c.ch >= eco::MAX_LEVEL {
                    return Err("City Hall at max level".into());
                }
                Ok(eco::CITY_HALL_COST[c.ch as usize + 1])
            }
        }
    }

    /// Plan a building: its cost is reserved immediately (not yet paid).
    pub fn plan_build(&mut self, side: SideId, city: usize, action: BuildAction) -> Result<u32, String> {
        if self.phase != Phase::Planning {
            return Err("not in planning".into());
        }
        if self.cities.get(city).map(|c| c.side) != Some(side) {
            return Err("not your city".into());
        }
        let cost = self.build_cost(city, action)?;
        let av = self.available(city);
        if (0..5).any(|i| av[i] + 1e-3 < cost[i]) {
            return Err("insufficient available stock (reserved by other orders?)".into());
        }
        self.push_undo();
        let id = self.new_id();
        let priority = self.builds.len() as u32;
        self.builds.push(PendingBuild { id, side, city, action, reserved: cost, priority, retry: false });
        Ok(id)
    }

    /// Cancel a pending build: the whole reservation is released.
    pub fn cancel_build(&mut self, id: u32) -> bool {
        if self.phase != Phase::Planning || !self.builds.iter().any(|b| b.id == id) {
            return false;
        }
        self.push_undo();
        self.builds.retain(|b| b.id != id);
        true
    }

    // -----------------------------------------------------------------------
    // Commit + execution
    // -----------------------------------------------------------------------

    fn bat_leaving_city(&self, i: usize) -> bool {
        let b = &self.battalions[i];
        let Some(c) = self.friendly_city_at(b.side, b.tile) else { return false };
        if b.general.fort_training.is_some() || self.battalion_max_travel_range(b.id) == 0 {
            return false;
        }
        self.goal_of_bat(i).is_some_and(|g| g != b.tile && self.friendly_city_at(b.side, g) != Some(c))
    }

    fn campaign_active(&self) -> bool {
        self.battalions.iter().enumerate().any(|(i, b)| {
            self.friendly_city_at(b.side, b.tile).is_none() || self.bat_leaving_city(i) || b.mobilised
        }) || self.sides.iter().any(|s| s.intel.ghosts.values().any(|g| g.day + 1 >= self.day && !g.explorer_only))
    }

    /// Days the next turn will last with turn length `len` (the most it can run).
    pub fn turn_days(&self, len: TurnLength) -> u32 {
        match len {
            TurnLength::Days(d) => d.max(1),
            TurnLength::Auto => {
                if self.campaign_active() {
                    self.p.days_campaign as u32
                } else {
                    self.p.days_peace as u32
                }
            }
            TurnLength::UntilEvent => self.p.until_event_max as u32,
        }
    }

    /// End Turn: commit (AI orders, pay builds), execute Economy -> Moving -> Report.
    pub fn end_turn(&mut self, len: TurnLength) -> TurnSummary {
        let mut exec = self.begin_turn(len);
        loop {
            match self.step_turn(&mut exec) {
                StepStatus::Finished(t) => return t,
                StepStatus::Paused(_) => {
                    self.resolve_pending_battle(&mut exec, 0, None, false);
                }
            }
        }
    }

    /// Close the despatches and return to planning.
    pub fn close_report(&mut self) {
        if self.phase == Phase::Report {
            self.phase = Phase::Planning;
            for b in &mut self.battalions {
                b.turn_tiles_moved = 0;
            }
            for s in &mut self.settlers {
                s.turn_tiles_moved = 0;
            }
            for e in &mut self.explorers {
                e.turn_tiles_moved = 0;
            }
        }
    }

    /// Begin a step-able Execution Phase (commits AI orders).
    /// Call `step_execution_frame` (or `step_turn`) repeatedly; it will pause on player battles
    /// if `pause_on_battle_for` is set.
    pub fn begin_turn(&mut self, len: TurnLength) -> TurnExec {
        if self.phase == Phase::Report {
            self.phase = Phase::Planning;
        }
        let first_log = self.log.len();
        let first_battles = self.battles.len();
        for s in 0..self.sides.len() {
            if self.sides[s].ai && self.sides[s].alive {
                super::ai::plan(self, s);
            }
        }
        self.undo.clear();
        self.redo.clear();
        let days_total = self.turn_days(len);
        let first_day = self.day;
        self.events_this_turn = 0;
        self.pending_battle = None;
        self.phase = Phase::Executing { day: self.day, sub: 0 };
        TurnExec {
            len,
            days_total,
            days_done: 0,
            first_day,
            first_log,
            first_battles,
            sub: 0,
            day_started: false,
            battled: BTreeSet::new(),
            stage: ExecStage::Economy,
            round: 0,
            contacts_pending: false,
            pending_sub: 0,
        }
    }

    fn turn_summary(&self, exec: &TurnExec) -> TurnSummary {
        TurnSummary {
            turn: self.turn,
            first_day: exec.first_day,
            days: exec.days_done,
            reports: exec.first_log..self.log.len(),
            battles: (self.battles.len() - exec.first_battles) as u32,
        }
    }

    /// Execute one frame of the Execution Phase in strict order:
    /// 1) `ExecStage::Economy`: commit builds, start-of-day orders, reset per-turn travel counters,
    ///    mobilise leaving battalions, run economy & consumption days FIRST -> `ExecStep::EconomyDone`.
    /// 2) `ExecStage::Moving`: one simultaneous 1-tile move round across all units of both nations
    ///    up to each unit's per-turn travel range, followed by drafts, detection, and battle contacts.
    ///    Returns `ExecStep::Paused(pb)` on player battle, `ExecStep::Moved { any_moved: true }` while
    ///    units are still moving, or `ExecStep::Finished(TurnSummary)` once all units stop moving.
    pub fn step_execution_frame(&mut self, exec: &mut TurnExec) -> ExecStep {
        match exec.stage {
            ExecStage::Done => ExecStep::Finished(TurnSummary {
                turn: self.turn.saturating_sub(1),
                first_day: exec.first_day,
                days: exec.days_done,
                reports: exec.first_log..self.log.len(),
                battles: (self.battles.len() - exec.first_battles) as u32,
            }),
            ExecStage::Economy => {
                self.commit_builds();
                self.events_this_turn = 0;
                self.start_of_day_orders();
                for b in &mut self.battalions {
                    b.turn_tiles_moved = 0;
                    b.moved_today = false;
                }
                for s in &mut self.settlers {
                    s.turn_tiles_moved = 0;
                }
                for e in &mut self.explorers {
                    e.turn_tiles_moved = 0;
                }
                exec.battled.clear();

                // Identify battalions leaving friendly cities or moving this turn so economy &
                // consumption account for mobilisation and marching rations before travel begins.
                let mut leaving_ids = BTreeSet::new();
                let mut moving_ids = BTreeSet::new();
                for i in 0..self.battalions.len() {
                    let b = &self.battalions[i];
                    let id = b.id;
                    let tile = b.tile;
                    let goal = self.goal_of_bat(i);
                    let has_goal = b.routed_day != Some(self.day)
                        && b.general.fort_training.is_none()
                        && goal.is_some_and(|g| g != tile)
                        && self.battalion_max_travel_range(id) > 0;
                    if has_goal {
                        moving_ids.insert(id);
                        if self.bat_leaving_city(i) {
                            leaving_ids.insert(id);
                        }
                    }
                }
                for i in 0..self.battalions.len() {
                    if leaving_ids.contains(&self.battalions[i].id) && !self.battalions[i].mobilised {
                        self.mobilise(i);
                    }
                }

                while exec.days_done < exec.days_total {
                    self.run_economy_day(&leaving_ids, &moving_ids, false);
                    self.day += 1;
                    exec.days_done += 1;
                    if self.metrics.end_day.is_some() {
                        break;
                    }
                    if exec.len == TurnLength::UntilEvent && self.events_this_turn > 0 {
                        break;
                    }
                    if exec.len == TurnLength::Auto
                        && exec.days_total > self.p.days_campaign as u32
                        && self.events_this_turn > 0
                        && exec.days_done >= 1
                    {
                        break;
                    }
                }
                exec.stage = ExecStage::Moving;
                exec.round = 0;
                exec.sub = 0;
                self.phase = Phase::Executing { day: self.day, sub: 0 };
                ExecStep::EconomyDone
            }
            ExecStage::Moving => {
                if let Some(pb) = self.pending_battle.clone() {
                    return ExecStep::Paused(pb);
                }
                if exec.contacts_pending {
                    let detected = self.detection(exec.pending_sub);
                    self.contacts(exec.pending_sub, &detected, &mut exec.battled);
                    if let Some(pb) = self.pending_battle.clone() {
                        return ExecStep::Paused(pb);
                    }
                    self.settler_losses(exec.pending_sub);
                    self.explorer_losses(exec.pending_sub, &detected);
                    self.rejoin_explorers(exec.pending_sub);
                    exec.contacts_pending = false;
                }

                let sub = (exec.round % 255) as u8;
                exec.sub = sub;
                self.phase = Phase::Executing { day: self.day, sub };
                let det = self.detection(sub);
                let any_moved = self.step_simultaneous_round(sub, &det);
                self.emergency_drafts(sub);
                let detected = self.detection(sub);
                self.contacts(sub, &detected, &mut exec.battled);
                if let Some(pb) = self.pending_battle.clone() {
                    exec.contacts_pending = true;
                    exec.pending_sub = sub;
                    exec.round += 1;
                    return ExecStep::Paused(pb);
                }
                self.settler_losses(sub);
                self.explorer_losses(sub, &detected);
                self.rejoin_explorers(sub);
                exec.round += 1;

                if !any_moved {
                    self.captures();
                    self.finish_general_training();
                    self.update_survival_and_victory();
                    self.phase = Phase::Report;
                    exec.stage = ExecStage::Done;
                    let t = self.turn_summary(exec);
                    self.turn += 1;
                    ExecStep::Finished(t)
                } else {
                    ExecStep::Moved { any_moved: true }
                }
            }
        }
    }

    /// Advance the Execution Phase until either a player battle interrupts or the turn completes.
    pub fn step_turn(&mut self, exec: &mut TurnExec) -> StepStatus {
        loop {
            match self.step_execution_frame(exec) {
                ExecStep::EconomyDone | ExecStep::Moved { .. } => continue,
                ExecStep::Paused(pb) => return StepStatus::Paused(pb),
                ExecStep::Finished(t) => return StepStatus::Finished(t),
            }
        }
    }

    /// Resolve the paused `pending_battle` with the player's chosen retreat rule (or withdrawal),
    /// then finish the paused sub-step's post-battle cleanup so `step_turn` can continue.
    /// Resolve the paused battle with the result of the tactical battle program instead of the
    /// auto-resolve: the winner and the surviving soldiers per arm are applied to the real figures
    /// (best hit points kept first); pursuit, retreats and reports follow as usual.
    pub fn resolve_pending_battle_tactical(&mut self, exec: &mut TurnExec, r: TacticalResult) {
        let Some(pb) = self.pending_battle.take() else { return };
        let detected = self.detection_quiet();
        self.fight_with(pb.sub, pb.nth, pb.init_id, pb.att_side, &pb.members, &detected, Some(&r));
        self.battalions.retain(|b| !b.figures.is_empty());
        self.settler_losses(pb.sub);
        self.explorer_losses(pb.sub, &detected);
        self.rejoin_explorers(pb.sub);
        exec.stage = ExecStage::Moving;
    }

    pub fn resolve_pending_battle(
        &mut self,
        exec: &mut TurnExec,
        player_side: SideId,
        retreat_override: Option<RetreatAt>,
        withdraw: bool,
    ) {
        let Some(pb) = self.pending_battle.take() else { return };
        if withdraw {
            for &id in &pb.members {
                if let Some(b) = self.bat_mut(id) {
                    if b.side == player_side {
                        b.order.retreat = RetreatAt::Light;
                    }
                }
            }
        } else if let Some(r) = retreat_override {
            for &id in &pb.members {
                if let Some(b) = self.bat_mut(id) {
                    if b.side == player_side {
                        b.order.retreat = r;
                    }
                }
            }
        }
        let detected = self.detection_quiet();
        self.fight(pb.sub, pb.nth, pb.init_id, pb.att_side, &pb.members, &detected);
        self.battalions.retain(|b| !b.figures.is_empty());
        self.settler_losses(pb.sub);
        self.explorer_losses(pb.sub, &detected);
        self.rejoin_explorers(pb.sub);
        exec.stage = ExecStage::Moving;
    }

    /// Observer circles `(tile, radius)` for a side (used by the UI for Fog-of-War shading).
    pub fn observer_circles(&self, side: SideId) -> Vec<(Tile, i32)> {
        self.observers(side).into_iter().map(|(t, r, _)| (t, r)).collect()
    }

    fn commit_builds(&mut self) {
        let mut builds = std::mem::take(&mut self.builds);
        builds.sort_by_key(|b| (b.priority, b.id));
        let mut keep = vec![];
        for b in builds {
            let ok = self.cities[b.city].side == b.side && self.build_cost(b.city, b.action).map(|c| (0..5).all(|i| self.cities[b.city].econ.stock[i] + 1e-3 >= c[i])).unwrap_or(false);
            if ok {
                let cost = self.build_cost(b.city, b.action).unwrap_or([0.0; 5]);
                let c = &mut self.cities[b.city].econ;
                for i in 0..5 {
                    c.stock[i] -= cost[i];
                }
                let name = match b.action {
                    BuildAction::Build(k) => {
                        c.buildings.push((k, 1));
                        format!("{} built", k.key())
                    }
                    BuildAction::Upgrade(i) => {
                        c.buildings[i].1 += 1;
                        format!("{} upgraded to L{}", c.buildings[i].0.key(), c.buildings[i].1)
                    }
                    BuildAction::CityHall => {
                        c.ch += 1;
                        let ch = c.ch;
                        if let Some(x) = c.buildings.iter_mut().find(|x| x.0 == BuildingKind::CityHall) {
                            x.1 = ch;
                        }
                        format!("City Hall raised to L{ch}")
                    }
                };
                let cn = self.cities[b.city].name.clone();
                let at = self.cities[b.city].tile;
                self.report(0, Some(b.side), ReportKind::Built, Some(at), format!("{cn}: {name}"));
                self.events_this_turn += 1;
            } else {
                let cn = self.cities[b.city].name.clone();
                self.report(0, Some(b.side), ReportKind::BuildFailed, None, format!("{cn}: build could not start, insufficient stock (refunded)"));
                if b.retry {
                    keep.push(b);
                }
            }
        }
        self.builds = keep;
    }

    /// One economy tick = one day: 4 movement sub-steps, then logistics and the city ledger.
    pub fn run_day(&mut self) {
        let subs = self.p.substeps.max(1.0) as u8;
        let prev_phase = self.phase;
        for b in self.battalions.iter_mut() {
            b.moved_today = false;
        }
        self.start_of_day_orders();
        let mut battled: BTreeSet<(UnitId, UnitId)> = BTreeSet::new();
        for sub in 0..subs {
            self.phase = Phase::Executing { day: self.day, sub };
            let detected = self.detection(sub);
            self.movement(sub, &detected);
            self.settler_movement();
            self.emergency_drafts(sub);
            let detected = self.detection_quiet();
            self.contacts(sub, &detected, &mut battled);
            self.settler_losses(sub);
            self.explorer_losses(sub, &detected);
            self.rejoin_explorers(sub);
        }
        self.end_of_day();
        self.day += 1;
        self.phase = prev_phase;
    }

    // --- detection ---

    /// Observers of a side: (tile, radius, explorers).
    fn observers(&self, side: SideId) -> Vec<(Tile, i32, u32)> {
        let mut v: Vec<(Tile, i32, u32)> = self.battalions.iter().filter(|b| b.side == side).map(|b| (b.tile, self.radius_of_bat(b), b.explorers)).collect();
        v.extend(self.explorers.iter().filter(|e| e.side == side).map(|e| (e.tile, lg::detection_radius(e.n, &self.p), e.n)));
        v.extend(self.cities.iter().filter(|c| c.side == side).map(|c| (c.tile, self.p.explorer_radius_base as i32 + self.city_radius(c.id), 0)));
        v
    }

    /// Per side: set of enemy unit ids currently detected.
    fn detection_quiet(&self) -> Vec<BTreeSet<UnitId>> {
        let mut out = vec![BTreeSet::new(); self.sides.len()];
        for (s, set) in out.iter_mut().enumerate() {
            let obs = self.observers(s);
            for b in self.battalions.iter().filter(|b| b.side != s) {
                if obs.iter().any(|&(t, r, _)| fog::detects(&self.map, t, r, b.tile, &self.p)) {
                    set.insert(b.id);
                }
            }
            for e in self.explorers.iter().filter(|e| e.side != s) {
                if obs.iter().any(|&(t, r, _)| fog::detects(&self.map, t, r, e.tile, &self.p)) {
                    set.insert(e.id);
                }
            }
        }
        out
    }

    /// Detection pass with intel updates and sighting despatches.
    fn detection(&mut self, sub: u8) -> Vec<BTreeSet<UnitId>> {
        let det = self.detection_quiet();
        let now = self.day * self.p.substeps.max(1.0) as u32 + sub as u32;
        for (s, set) in det.iter().enumerate() {
            self.sides[s].seen_since.retain(|id, _| set.contains(id));
            for &id in set {
                self.sides[s].seen_since.entry(id).or_insert(now);
            }
        }
        for s in 0..self.sides.len() {
            let obs = self.observers(s);
            for &id in &det[s] {
                let (tile, strength, explorer_only) = if let Some(b) = self.bat(id) {
                    (b.tile, b.tooth() as f32, false)
                } else if let Some(e) = self.explorers.iter().find(|e| e.id == id) {
                    (e.tile, e.n as f32, true)
                } else {
                    continue;
                };
                let best = obs.iter().filter(|o| fog::detects(&self.map, o.0, o.1, tile, &self.p)).map(|o| o.2).max().unwrap_or(0);
                let err = fog::strength_error(best, &self.p);
                let dist = obs.iter().map(|o| cheb(o.0, tile)).min().unwrap_or(0);
                let fresh = self.sides[s].intel.age(id, self.day).is_none_or(|a| a > 3);
                if fresh {
                    self.metrics.sides[s].sightings += 1;
                    self.metrics.sides[s].sight_dist_sum += dist as u32;
                    let what = if explorer_only { format!("{} scouts", strength as u32) } else { format!("a column of about {}-{} figures", (strength * (1.0 - err)).round(), (strength * (1.0 + err)).round()) };
                    self.report(sub, Some(s), ReportKind::Sighted, Some(tile), format!("Sighted {what} at {:?}, {dist} tiles out", tile));
                    self.events_this_turn += 1;
                }
                let day = self.day;
                self.sides[s].intel.ghosts.insert(id, Sighting { unit: id, tile, day, strength: (strength * (1.0 - err), strength * (1.0 + err)), explorer_only });
            }
        }
        det
    }

    // --- orders and movement ---

    fn start_of_day_orders(&mut self) {
        // detach embedded explorers
        let mut spawn: Vec<(SideId, usize, Tile, u32, Tile, i32, UnitId)> = vec![];
        for b in self.battalions.iter_mut() {
            if let OrderKind::DetachExplorers { n, center, radius } = b.order.kind.clone() {
                let k = n.min(b.explorers);
                if k > 0 {
                    b.explorers -= k;
                    spawn.push((b.side, b.home, b.tile, k, center, radius, b.id));
                }
                b.order = Order::new(OrderKind::Hold, b.order.stance, b.order.retreat);
                b.route.clear();
            }
        }
        for (side, home, tile, k, center, radius, bid) in spawn {
            let id = self.add_explorers(side, home, tile, k, Order::new(OrderKind::Explore { center, radius }, Stance::Avoid, RetreatAt::Never));
            self.report(0, Some(side), ReportKind::Explorer, Some(tile), format!("{k} explorers detached from battalion {bid} as group {id}"));
        }
    }

    fn goal_of_bat(&self, i: usize) -> Option<Tile> {
        let b = &self.battalions[i];
        match &b.order.kind {
            OrderKind::Move { path } | OrderKind::MoveAndHold { path, .. } => path.last().copied(),
            OrderKind::Garrison { city } => self.cities.get(*city).map(|c| c.tile),
            OrderKind::Patrol { waypoints, next } => waypoints.get(*next % waypoints.len().max(1)).copied(),
            OrderKind::Intercept { target, .. } => self.sides[b.side].intel.ghosts.get(target).map(|g| g.tile),
            OrderKind::Retreat { to } => Some(*to),
            _ => None,
        }
    }

    /// Resolve goal for battalion `i` in this movement round (applying stance reactions & rout check).
    fn resolve_bat_goal(&mut self, i: usize, det: &[BTreeSet<UnitId>]) -> Option<Tile> {
        let side = self.battalions[i].side;
        let stance = self.battalions[i].order.stance;
        let here = self.battalions[i].tile;
        let seen: Vec<(UnitId, Tile)> = self.battalions.iter().filter(|o| o.side != side && det[side].contains(&o.id)).map(|o| (o.id, o.tile)).collect();
        let mut goal = self.goal_of_bat(i);
        if self.battalions[i].routed_day == Some(self.day) && !matches!(self.battalions[i].order.kind, OrderKind::Retreat { .. }) {
            goal = None;
        }
        let near: Vec<&(UnitId, Tile)> = seen.iter().filter(|s| cheb(s.1, here) <= self.radius_of_bat(&self.battalions[i])).collect();
        let retreating = matches!(self.battalions[i].order.kind, OrderKind::Retreat { .. });
        if !near.is_empty() && !retreating {
            match stance {
                Stance::Engage if !self.battalions[i].out_of_powder(&self.p) => {
                    if let Some(t) = near.iter().min_by_key(|s| (cheb(s.1, here), s.0)) {
                        if cheb(t.1, here) > self.p.engage_range as i32 {
                            goal = Some(t.1);
                            self.battalions[i].route.clear();
                        } else {
                            goal = None; // in range: stay and fight
                        }
                    }
                }
                Stance::Hold => goal = None,
                _ => {}
            }
        }
        goal
    }

    /// Complete arrival orders for battalion `i` when `goal_of_bat(i) == Some(here)`.
    fn complete_bat_order(&mut self, i: usize, sub: u8) -> bool {
        let here = self.battalions[i].tile;
        let goal = self.goal_of_bat(i);
        let side = self.battalions[i].side;
        let mut done_msg = None;
        let mut patrol_advanced = false;
        {
            let b = &mut self.battalions[i];
            match &mut b.order.kind {
                OrderKind::Move { .. } | OrderKind::Retreat { .. } if goal == Some(here) => {
                    done_msg = Some(format!("{} reached {:?}", b.name, here));
                    b.order = Order::new(OrderKind::Hold, b.order.stance, b.order.retreat);
                }
                OrderKind::MoveAndHold { hold_days, .. } if goal == Some(here) => {
                    let hd = *hold_days;
                    done_msg = Some(format!("{} reached {:?} and holds", b.name, here));
                    b.order = Order::new(OrderKind::Hold, b.order.stance, b.order.retreat);
                    let _ = hd;
                }
                OrderKind::Patrol { waypoints, next } if goal == Some(here) => {
                    *next = (*next + 1) % waypoints.len().max(1);
                    b.route.clear();
                    patrol_advanced = true;
                }
                _ => {}
            }
        }
        if let Some(m) = done_msg {
            self.report(sub, Some(side), ReportKind::OrderDone, Some(here), m);
        }
        patrol_advanced
    }

    /// Execute ONE simultaneous 1-tile movement round across all battalions, settlers, and
    /// lone explorers of both nations, respecting each unit's per-Execution-Phase travel limit.
    /// Returns `true` if any unit moved at least 1 tile.
    fn step_simultaneous_round(&mut self, sub: u8, det: &[BTreeSet<UnitId>]) -> bool {
        let starts: Vec<(UnitId, SideId, Tile)> = self.battalions.iter().map(|b| (b.id, b.side, b.tile)).collect();
        self.sub_starts = starts.iter().map(|s| (s.0, s.2)).collect();
        let enemy_bats = |side: SideId| -> Vec<Tile> { starts.iter().filter(|s| s.1 != side).map(|s| s.2).collect() };
        let mut intents: Vec<Option<Tile>> = vec![None; self.battalions.len()];

        for i in 0..self.battalions.len() {
            let bat_id = self.battalions[i].id;
            let max_range = self.battalion_max_travel_range(bat_id);
            if self.battalions[i].turn_tiles_moved >= max_range {
                continue; // keep order/route intact for next Execution Phase
            }
            let mut goal = self.resolve_bat_goal(i, det);
            let here = self.battalions[i].tile;
            if goal == Some(here) {
                self.battalions[i].route.clear();
                if self.complete_bat_order(i, sub) {
                    goal = self.resolve_bat_goal(i, det);
                } else {
                    continue;
                }
            }
            let Some(goal) = goal else {
                self.battalions[i].route.clear();
                continue;
            };
            if goal == here {
                self.battalions[i].route.clear();
                continue;
            }
            let side = self.battalions[i].side;
            let stance = self.battalions[i].order.stance;
            let retreating = matches!(self.battalions[i].order.kind, OrderKind::Retreat { .. });
            let seen: Vec<(UnitId, Tile)> = self.battalions.iter().filter(|o| o.side != side && det[side].contains(&o.id)).map(|o| (o.id, o.tile)).collect();
            let avoid_tiles: Vec<Tile> = if stance == Stance::Avoid || retreating { seen.iter().map(|s| s.1).collect() } else { vec![] };
            let need_repath = self.battalions[i].route.last() != Some(&goal)
                || self.battalions[i].route.first().is_none_or(|n| cheb(*n, here) != 1)
                || (!avoid_tiles.is_empty() && self.battalions[i].route.iter().take(3).any(|t| avoid_tiles.iter().any(|a| cheb(*a, *t) <= 1)));
            if need_repath {
                let avoid = |t: Tile| -> f32 { avoid_tiles.iter().map(|a| if cheb(*a, t) <= 1 { 50.0 } else if cheb(*a, t) == 2 { 5.0 } else { 0.0 }).sum() };
                self.battalions[i].route = self.map.find_path(here, goal, &avoid).unwrap_or_default();
            }
            if let Some(&next) = self.battalions[i].route.first() {
                intents[i] = Some(next);
            }
        }

        // stack limit (friendly), priority by id
        let mut count: BTreeMap<(SideId, Tile), u32> = BTreeMap::new();
        for b in self.battalions.iter() {
            *count.entry((b.side, b.tile)).or_default() += 1;
        }
        for i in 0..self.battalions.len() {
            if let Some(t) = intents[i] {
                let side = self.battalions[i].side;
                let c = count.get(&(side, t)).copied().unwrap_or(0);
                if c as f32 >= self.p.stack_limit {
                    intents[i] = None;
                } else {
                    *count.entry((side, t)).or_default() += 1;
                    let here = self.battalions[i].tile;
                    if let Some(c0) = count.get_mut(&(side, here)) {
                        *c0 = c0.saturating_sub(1);
                    }
                }
            }
        }

        let mut any_moved = false;
        for i in 0..self.battalions.len() {
            if let Some(t) = intents[i] {
                let b = &mut self.battalions[i];
                b.tile = t;
                b.route.remove(0);
                b.moved_today = true;
                b.held_days = 0;
                b.turn_tiles_moved += 1;
                any_moved = true;
            }
        }

        for i in 0..self.battalions.len() {
            let here = self.battalions[i].tile;
            if self.goal_of_bat(i) == Some(here) {
                self.battalions[i].route.clear();
                self.complete_bat_order(i, sub);
            }
        }

        // Settlers advance simultaneously 1 tile up to base_travel_range * settler_move
        let max_settler_range = (self.p.base_travel_range * self.p.settler_move).round().max(1.0) as u32;
        for k in 0..self.settlers.len() {
            if self.settlers[k].turn_tiles_moved >= max_settler_range {
                continue;
            }
            let Some(goal) = self.settlers[k].target else { continue };
            let here = self.settlers[k].tile;
            if goal != here {
                if self.settlers[k].route.last() != Some(&goal) || self.settlers[k].route.first().is_none_or(|n| cheb(*n, here) != 1) {
                    self.settlers[k].route = self.map.find_path(here, goal, &|_| 0.0).unwrap_or_default();
                }
                if let Some(&next) = self.settlers[k].route.first() {
                    let s = &mut self.settlers[k];
                    s.tile = next;
                    s.route.remove(0);
                    s.turn_tiles_moved += 1;
                    any_moved = true;
                }
            }
        }
        let ready: Vec<UnitId> = self.settlers.iter().filter(|s| s.found_on_arrival && s.target == Some(s.tile)).map(|s| s.id).collect();
        for id in ready {
            if self.found_city(id, None).is_err() {
                if let Some(s) = self.settlers.iter_mut().find(|s| s.id == id) {
                    s.found_on_arrival = false;
                    s.target = None;
                }
            }
        }

        // Lone explorers advance simultaneously 1 tile up to base_travel_range * explorer_move
        let max_exp_range = (self.p.base_travel_range * self.p.explorer_move).round().max(1.0) as u32;
        for k in 0..self.explorers.len() {
            if self.explorers[k].turn_tiles_moved >= max_exp_range {
                continue;
            }
            let side = self.explorers[k].side;
            let here = self.explorers[k].tile;
            let goal = match self.explorers[k].order.kind.clone() {
                OrderKind::Explore { center, radius } => {
                    if self.explorers[k].route.is_empty() {
                        let mut rng = Rng::new(mix(self.seed ^ ((self.day as u64) << 20) ^ ((sub as u64) << 8) ^ self.explorers[k].id as u64));
                        let mut g = None;
                        for _ in 0..20 {
                            let t = (center.0 + rng.below((2 * radius + 1) as u64) as i32 - radius, center.1 + rng.below((2 * radius + 1) as u64) as i32 - radius);
                            if self.map.inside(t) && self.map.at(t).passable() && t != here {
                                g = Some(t);
                                break;
                            }
                        }
                        g
                    } else {
                        self.explorers[k].route.last().copied()
                    }
                }
                OrderKind::Move { path } | OrderKind::MoveAndHold { path, .. } => path.last().copied(),
                OrderKind::Retreat { to } => Some(to),
                OrderKind::Rejoin { battalion } => self.bat(battalion).map(|b| b.tile),
                OrderKind::Garrison { city } => self.cities.get(city).map(|c| c.tile),
                _ => None,
            };
            let Some(goal) = goal else { continue };
            if goal == here {
                self.explorers[k].route.clear();
                continue;
            }
            if self.explorers[k].route.last() != Some(&goal) || self.explorers[k].route.first().is_none_or(|n| cheb(*n, here) != 1) {
                let avoid_t = enemy_bats(side);
                let avoid = |t: Tile| -> f32 { avoid_t.iter().map(|a| if cheb(*a, t) <= 2 { 30.0 } else { 0.0 }).sum() };
                self.explorers[k].route = self.map.find_path(here, goal, &avoid).unwrap_or_default();
            }
            if let Some(&next) = self.explorers[k].route.first() {
                let e = &mut self.explorers[k];
                e.tile = next;
                e.route.remove(0);
                e.turn_tiles_moved += 1;
                any_moved = true;
            }
            if self.explorers[k].route.is_empty()
                && matches!(self.explorers[k].order.kind, OrderKind::Move { .. } | OrderKind::Retreat { .. })
                && self.explorers[k].tile == goal
            {
                self.explorers[k].order = Order::new(OrderKind::Hold, Stance::Avoid, RetreatAt::Never);
            }
        }

        any_moved
    }

    fn movement(&mut self, sub: u8, det: &[BTreeSet<UnitId>]) {
        let subs = self.p.substeps.max(1.0);
        let starts: Vec<(UnitId, SideId, Tile)> = self.battalions.iter().map(|b| (b.id, b.side, b.tile)).collect();
        self.sub_starts = starts.iter().map(|s| (s.0, s.2)).collect();
        let enemy_bats = |side: SideId| -> Vec<Tile> { starts.iter().filter(|s| s.1 != side).map(|s| s.2).collect() };
        // intents (from start-of-sub-step state)
        let mut intents: Vec<Option<Tile>> = vec![None; self.battalions.len()];
        let mut moving: Vec<bool> = vec![false; self.battalions.len()];
        for i in 0..self.battalions.len() {
            let side = self.battalions[i].side;
            let stance = self.battalions[i].order.stance;
            let here = self.battalions[i].tile;
            let seen: Vec<(UnitId, Tile)> = self.battalions.iter().filter(|o| o.side != side && det[side].contains(&o.id)).map(|o| (o.id, o.tile)).collect();
            let goal = self.resolve_bat_goal(i, det);
            let retreating = matches!(self.battalions[i].order.kind, OrderKind::Retreat { .. });
            let Some(goal) = goal else {
                self.battalions[i].route.clear();
                self.battalions[i].mp = 0.0;
                continue;
            };
            if goal == here {
                self.battalions[i].route.clear();
                continue;
            }
            let avoid_tiles: Vec<Tile> = if stance == Stance::Avoid || retreating { seen.iter().map(|s| s.1).collect() } else { vec![] };
            let need_repath = self.battalions[i].route.last() != Some(&goal)
                || self.battalions[i].route.first().is_none_or(|n| cheb(*n, here) != 1)
                || (!avoid_tiles.is_empty() && self.battalions[i].route.iter().take(3).any(|t| avoid_tiles.iter().any(|a| cheb(*a, *t) <= 1)));
            if need_repath {
                let avoid = |t: Tile| -> f32 { avoid_tiles.iter().map(|a| if cheb(*a, t) <= 1 { 50.0 } else if cheb(*a, t) == 2 { 5.0 } else { 0.0 }).sum() };
                self.battalions[i].route = self.map.find_path(here, goal, &avoid).unwrap_or_default();
            }
            let speed = self.p.march_tiles_per_day * if retreating { 1.25 } else { 1.0 } * self.mods(side).march_mult * self.battalions[i].general.travel_mult(&self.p);
            self.battalions[i].mp += speed / subs;
            moving[i] = true;
        }
        // Decision N6: a battalion may enter several tiles per sub-step when its movement points
        // allow (roads give the full x2). Movement runs in simultaneous one-tile rounds; after
        // every round contact is checked against the CURRENT positions of all enemies, so a
        // column cannot pass an enemy between checks (it stops next to it, or swaps with it and
        // the swap is detected by `contacts`).
        let mut last_from: Vec<Tile> = self.battalions.iter().map(|b| b.tile).collect();
        for _round in 0..16 {
            for i in 0..self.battalions.len() {
                intents[i] = None;
                if !moving[i] {
                    continue;
                }
                match self.battalions[i].route.first() {
                    Some(&next) if self.battalions[i].mp + 1e-4 >= self.map.cost(next) => {
                        intents[i] = Some(next);
                    }
                    _ => moving[i] = false,
                }
            }
            if intents.iter().all(|x| x.is_none()) {
                break;
            }
            // stack limit (friendly), priority by id
            let mut count: BTreeMap<(SideId, Tile), u32> = BTreeMap::new();
            for b in self.battalions.iter() {
                *count.entry((b.side, b.tile)).or_default() += 1;
            }
            for i in 0..self.battalions.len() {
                if let Some(t) = intents[i] {
                    let side = self.battalions[i].side;
                    let c = count.get(&(side, t)).copied().unwrap_or(0);
                    if c as f32 >= self.p.stack_limit {
                        intents[i] = None;
                        moving[i] = false;
                    } else {
                        *count.entry((side, t)).or_default() += 1;
                        let here = self.battalions[i].tile;
                        if let Some(c0) = count.get_mut(&(side, here)) {
                            *c0 = c0.saturating_sub(1);
                        }
                    }
                }
            }
            // simultaneous one-tile move
            for i in 0..self.battalions.len() {
                if let Some(t) = intents[i] {
                    let cost = self.map.cost(t);
                    last_from[i] = self.battalions[i].tile;
                    let b = &mut self.battalions[i];
                    b.mp -= cost;
                    b.tile = t;
                    b.route.remove(0);
                    b.moved_today = true;
                    b.held_days = 0;
                }
            }
            // contact along the path: zone of control against current enemy positions
            let now: Vec<(SideId, Tile, bool)> = self.battalions.iter().map(|b| (b.side, b.tile, !b.figures.is_empty())).collect();
            for i in 0..self.battalions.len() {
                if intents[i].is_none() {
                    continue;
                }
                let (side, t) = (now[i].0, now[i].1);
                if now.iter().any(|o| o.0 != side && o.2 && cheb(o.1, t) <= 1) {
                    self.battalions[i].mp = 0.0;
                    moving[i] = false;
                }
            }
        }
        // swap detection in `contacts` compares with the tile before each unit's last step
        self.sub_starts = self.battalions.iter().zip(last_from.iter()).map(|(b, t)| (b.id, *t)).collect();
        for b in self.battalions.iter_mut() {
            if b.route.is_empty() {
                b.mp = 0.0;
            }
            b.mp = b.mp.min(3.0); // no banking beyond one mountain tile
        }
        // order completion
        for i in 0..self.battalions.len() {
            self.complete_bat_order(i, sub);
        }
        // lone explorers (twice infantry speed)
        for k in 0..self.explorers.len() {
            let side = self.explorers[k].side;
            let here = self.explorers[k].tile;
            let goal = match self.explorers[k].order.kind.clone() {
                OrderKind::Explore { center, radius } => {
                    if self.explorers[k].route.is_empty() {
                        let mut rng = Rng::new(mix(self.seed ^ ((self.day as u64) << 20) ^ ((sub as u64) << 8) ^ self.explorers[k].id as u64));
                        let mut g = None;
                        for _ in 0..20 {
                            let t = (center.0 + rng.below((2 * radius + 1) as u64) as i32 - radius, center.1 + rng.below((2 * radius + 1) as u64) as i32 - radius);
                            if self.map.inside(t) && self.map.at(t).passable() && t != here {
                                g = Some(t);
                                break;
                            }
                        }
                        g
                    } else {
                        self.explorers[k].route.last().copied()
                    }
                }
                OrderKind::Move { path } | OrderKind::MoveAndHold { path, .. } => path.last().copied(),
                OrderKind::Retreat { to } => Some(to),
                OrderKind::Rejoin { battalion } => self.bat(battalion).map(|b| b.tile),
                OrderKind::Garrison { city } => self.cities.get(city).map(|c| c.tile),
                _ => None,
            };
            let Some(goal) = goal else { continue };
            if goal == here {
                self.explorers[k].route.clear();
                continue;
            }
            if self.explorers[k].route.last() != Some(&goal) || self.explorers[k].route.first().is_none_or(|n| cheb(*n, here) != 1) {
                let avoid_t = enemy_bats(side);
                let avoid = |t: Tile| -> f32 { avoid_t.iter().map(|a| if cheb(*a, t) <= 2 { 30.0 } else { 0.0 }).sum() };
                self.explorers[k].route = self.map.find_path(here, goal, &avoid).unwrap_or_default();
            }
            self.explorers[k].mp += self.p.march_tiles_per_day * self.p.explorer_move / subs;
            while let Some(&next) = self.explorers[k].route.first() {
                let c = self.map.cost(next);
                if self.explorers[k].mp + 1e-4 < c {
                    break;
                }
                let e = &mut self.explorers[k];
                e.mp -= c;
                e.tile = next;
                e.route.remove(0);
            }
            if self.explorers[k].route.is_empty() {
                self.explorers[k].mp = 0.0;
                if matches!(self.explorers[k].order.kind, OrderKind::Move { .. } | OrderKind::Retreat { .. }) && self.explorers[k].tile == goal {
                    self.explorers[k].order = Order::new(OrderKind::Hold, Stance::Avoid, RetreatAt::Never);
                }
            }
        }
    }

    // --- contacts and battles ---

    fn contacts(&mut self, sub: u8, det: &[BTreeSet<UnitId>], battled: &mut BTreeSet<(UnitId, UnitId)>) {
        let n = self.battalions.len();
        // edges: (initiator index, target index)
        let mut edges: Vec<(usize, usize)> = vec![];
        let er = self.p.engage_range as i32;
        let mut swaps: Vec<(usize, usize, Tile)> = vec![];
        for i in 0..n {
            for j in (i + 1)..n {
                let (a, b) = (&self.battalions[i], &self.battalions[j]);
                if a.side == b.side || a.figures.is_empty() || b.figures.is_empty() {
                    continue;
                }
                let key = (a.id.min(b.id), a.id.max(b.id));
                if battled.contains(&key) {
                    continue;
                }
                let d = cheb(a.tile, b.tile);
                let wants = |x: &Battalion, y: &Battalion| -> bool {
                    let engaging = x.order.stance == Stance::Engage || matches!(x.order.kind, OrderKind::Intercept { target, .. } if target == y.id);
                    engaging && det[x.side].contains(&y.id) && !x.out_of_powder(&self.p) && x.routed_day != Some(self.day) && !matches!(x.order.kind, OrderKind::Retreat { .. })
                };
                let swapped = self.sub_starts.get(&a.id) == Some(&b.tile) && self.sub_starts.get(&b.id) == Some(&a.tile) && d > 0;
                if swapped {
                    // crossing paths: contact on the edge, fought on the tile of the unit with more MP left
                    let t = if a.mp >= b.mp { a.tile } else { b.tile };
                    swaps.push((i, j, t));
                }
                if d == 0 || swapped {
                    edges.push(if wants(b, a) && !wants(a, b) { (j, i) } else { (i, j) });
                } else if d <= er {
                    if wants(a, b) {
                        edges.push((i, j));
                    } else if wants(b, a) {
                        edges.push((j, i));
                    }
                }
            }
        }
        for (i, j, t) in swaps {
            self.battalions[i].tile = t;
            self.battalions[j].tile = t;
        }
        // evasion for AvoidContact targets that are not on the same tile
        let mut evaded: BTreeSet<usize> = BTreeSet::new();
        let mut keep = vec![];
        for (ai, ti) in edges {
            let (att, tgt) = (&self.battalions[ai], &self.battalions[ti]);
            if tgt.order.stance == Stance::Avoid && att.tile != tgt.tile && det[tgt.side].contains(&att.id) {
                let pr = (self.p.evade_base + self.p.evade_per_detect * (self.radius_of_bat(tgt) - self.radius_of_bat(att)) as f32).clamp(self.p.evade_min, self.p.evade_max);
                let mut rng = Rng::new(mix(self.seed ^ mix(((self.day as u64) << 16) | ((sub as u64) << 8)) ^ ((att.id as u64) << 32) ^ tgt.id as u64));
                if rng.f01() < pr {
                    evaded.insert(ti);
                    continue;
                }
            }
            keep.push((ai, ti));
        }
        for &ti in &evaded {
            // step one tile away from all enemies
            let here = self.battalions[ti].tile;
            let side = self.battalions[ti].side;
            let enemies: Vec<Tile> = self.battalions.iter().filter(|b| b.side != side).map(|b| b.tile).collect();
            let best = self.map.neighbours(here).filter(|t| self.map.at(*t).passable()).max_by_key(|t| (enemies.iter().map(|e| cheb(*e, *t)).min().unwrap_or(99), std::cmp::Reverse(*t)));
            if let Some(t) = best {
                self.battalions[ti].tile = t;
            }
            self.metrics.interceptions_evaded += 1;
            let name = self.battalions[ti].name.clone();
            self.report(sub, Some(side), ReportKind::Battle, Some(here), format!("{name} evaded an enemy attack"));
        }
        if keep.is_empty() {
            return;
        }
        // merge contacts into battles (connected components over edges)
        let mut comp: Vec<usize> = (0..n).collect();
        fn root(c: &mut Vec<usize>, x: usize) -> usize {
            let mut r = x;
            while c[r] != r {
                r = c[r];
            }
            c[x] = r;
            r
        }
        for &(a, b) in &keep {
            let (ra, rb) = (root(&mut comp, a), root(&mut comp, b));
            if ra != rb {
                comp[ra.max(rb)] = ra.min(rb);
            }
        }
        let mut groups: BTreeMap<usize, (usize, Vec<usize>)> = BTreeMap::new();
        for &(a, b) in &keep {
            let r = root(&mut comp, a);
            let e = groups.entry(r).or_insert((a, vec![]));
            for x in [a, b] {
                if !e.1.contains(&x) {
                    e.1.push(x);
                }
            }
        }
        let ids: Vec<(usize, Vec<UnitId>, SideId)> = groups.values().map(|(init, mem)| (*init, mem.iter().map(|&m| self.battalions[m].id).collect(), self.battalions[*init].side)).collect();
        for (bi, (init, members, att_side)) in ids.into_iter().enumerate() {
            let init_id = self.battalions[init].id;
            for a in &members {
                for b in &members {
                    battled.insert(((*a).min(*b), (*a).max(*b)));
                }
            }
            if let Some(ps) = self.pause_on_battle_for {
                let involves_player = members.iter().any(|id| self.bat(*id).map(|b| b.side) == Some(ps));
                if involves_player {
                    let def_side = members.iter().filter_map(|id| self.bat(*id)).find(|b| b.side != att_side).map(|b| b.side).unwrap_or(0);
                    let tile = members.iter().filter_map(|id| self.bat(*id)).find(|b| b.side != att_side).map(|b| b.tile).unwrap_or((0, 0));
                    self.pending_battle = Some(PendingBattle {
                        sub,
                        nth: bi as u64,
                        init_id,
                        att_side,
                        def_side,
                        members,
                        tile,
                    });
                    return;
                }
            }
            self.fight(sub, bi as u64, init_id, att_side, &members, det);
        }
        self.battalions.retain(|b| !b.figures.is_empty());
    }

    fn fight(&mut self, sub: u8, nth: u64, init_id: UnitId, att_side: SideId, members: &[UnitId], det: &[BTreeSet<UnitId>]) {
        self.fight_with(sub, nth, init_id, att_side, members, det, None)
    }

    /// Survivors per side from a tactical result: per arm, the figures with the most hit points
    /// live; the general lives while his side has anyone left.
    fn tactical_survivors(figs: &[Figure], left: [u32; 3]) -> Vec<Figure> {
        let kinds = [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery];
        let mut out: Vec<Figure> = vec![];
        for (i, k) in kinds.iter().enumerate() {
            let mut v: Vec<&Figure> = figs.iter().filter(|f| f.kind == *k).collect();
            v.sort_by_key(|f| std::cmp::Reverse(f.hp));
            out.extend(v.into_iter().take(left[i] as usize).cloned());
        }
        if !out.is_empty() {
            out.extend(figs.iter().filter(|f| f.kind == FigKind::General).cloned());
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn fight_with(&mut self, sub: u8, nth: u64, init_id: UnitId, att_side: SideId, members: &[UnitId], det: &[BTreeSet<UnitId>], forced: Option<&TacticalResult>) {
        let att: Vec<UnitId> = members.iter().copied().filter(|id| self.bat(*id).map(|b| b.side) == Some(att_side)).collect();
        let def: Vec<UnitId> = members.iter().copied().filter(|id| self.bat(*id).map(|b| b.side) != Some(att_side)).collect();
        if att.is_empty() || def.is_empty() {
            return;
        }
        let def_side = self.bat(def[0]).map(|b| b.side).unwrap_or(0);
        let tile = self.bat(def[0]).map(|b| b.tile).unwrap_or((0, 0));
        // ambush: attackers see every defender, no defender sees any attacker
        // ambush (decision D1): the attackers saw every defender at least mbush_lead_substeps`r
        // before any defender saw an attacker (or no defender sees them at all)
        let now = self.day * self.p.substeps.max(1.0) as u32 + sub as u32;
        let since = |s: SideId, id: &UnitId| -> Option<u32> { if det[s].contains(id) { Some(self.sides[s].seen_since.get(id).copied().unwrap_or(now)) } else { None } };
        let att_saw: Option<u32> = def.iter().map(|d| since(att_side, d)).try_fold(0u32, |m, x| x.map(|x| m.max(x)));
        let def_saw: Option<u32> = att.iter().filter_map(|a| since(def_side, a)).min();
        let ambush = self.p.ambush_enabled > 0.5 && match (att_saw, def_saw) {
            (Some(_), None) => true,
            (Some(a), Some(d)) => d >= a + self.p.ambush_lead_substeps as u32,
            _ => false,
        };
        let p = self.p.clone();
        let setup = |w: &World, ids: &[UnitId], defending: bool| -> SideSetup {
            let bats: Vec<&Battalion> = ids.iter().filter_map(|id| w.bat(*id)).collect();
            let figures: Vec<Figure> = bats.iter().flat_map(|b| b.figures.iter().cloned()).collect();
            // per figure: general booster for his origin arm, nation accuracy
            let mut mods: Vec<[i32; 3]> = vec![];
            for b in &bats {
                let m = w.mods(b.side);
                let (uo, ua, _) = lg::unfed_penalty(b.starve, &p);
                for f in &b.figures {
                    let mut acc = match f.kind {
                        FigKind::Cavalry => m.cav_acc,
                        FigKind::Artillery => m.art_acc,
                        _ => m.inf_acc,
                    };
                    if f.kind == b.general.origin && f.kind != FigKind::General {
                        acc += p.gen_boost_acc;
                    }
                    acc -= ua;
                    mods.push([-uo, 0, acc.round() as i32]);
                }
            }
            let best = bats.iter().map(|b| b.general.leadership(&p) + w.mods(b.side).lead_bonus).fold(0.0f32, f32::max);
            let mut lead = best + p.battle_leadership_per_extra * (bats.len() as f32 - 1.0);
            // unfed troops (decision N4): leadership multiplier from the hungriest battalion
            let unfed = bats.iter().map(|b| lg::unfed_penalty(b.starve, &p).2).fold(1.0f32, f32::min);
            let nopowder = bats.iter().any(|b| b.out_of_powder(&p));
            let mult = unfed.min(if nopowder { p.nopowder_morale_mult } else { 1.0 });
            lead = (lead * mult).round();
            if defending {
                if bats.iter().any(|b| b.held_days >= 1 && !b.moved_today) {
                    lead += p.entrench_leadership_bonus;
                }
                if bats.iter().any(|b| w.friendly_city_at(b.side, b.tile).is_some()) {
                    lead += p.city_defense_leadership_bonus;
                }
            }
            let retreat_at = bats.iter().map(|b| b.order.retreat.fraction(&p)).fold(2.0f32, f32::min);
            SideSetup { figures, leadership: lead as i32, first_turn_leadership: lead as i32, retreat_at, mods }
        };
        let mut sa = setup(self, &att, false);
        let mut sd = setup(self, &def, true);
        if ambush {
            sa.first_turn_leadership = (sa.leadership as f32 * (1.0 + p.ambush_leadership_bonus / 100.0)).floor() as i32;
            sd.first_turn_leadership = sd.leadership / 2;
        }
        let lvl = |s: &SideSetup| s.figures.iter().map(|f| f.level).max().unwrap_or(1);
        let seed = mix(self.seed ^ mix(((self.day as u64) << 24) ^ ((sub as u64) << 16) ^ nth ^ ((init_id as u64) << 32)));
        let ex = [att.iter().filter_map(|i| self.bat(*i)).map(|b| b.explorers).sum(), def.iter().filter_map(|i| self.bat(*i)).map(|b| b.explorers).sum()];
        let strength = [att.iter().filter_map(|i| self.bat(*i)).map(|b| b.strength()).sum::<f32>(), def.iter().filter_map(|i| self.bat(*i)).map(|b| b.strength()).sum::<f32>()];
        let out = match forced {
            None => battle::resolve(sa, sd, [lvl_of(&att, self), lvl_of(&def, self)], seed, &p),
            Some(r) => {
                let survivors = [Self::tactical_survivors(&sa.figures, r.survivors[0]), Self::tactical_survivors(&sd.figures, r.survivors[1])];
                let losses = [sa.figures.len().saturating_sub(survivors[0].len()) as u32, sd.figures.len().saturating_sub(survivors[1].len()) as u32];
                battle::Outcome {
                    winner: r.att_won.map(|a| if a { 0 } else { 1 }),
                    losses,
                    withdrew: [false; 2],
                    rounds: 0,
                    charges_used: [0; 2],
                    fielded: [sa.figures.len() as u32, sd.figures.len() as u32],
                    survivors,
                }
            }
        };
        let _ = lvl;
        // write survivors back by figure tag
        let mut alive: BTreeMap<u32, Figure> = BTreeMap::new();
        for s in out.survivors.iter() {
            for f in s {
                alive.insert(f.tag, f.clone());
            }
        }
        let mut dead_by_city: Vec<(usize, SideId, FigKind)> = vec![];
        for id in att.iter().chain(def.iter()) {
            let Some(b) = self.bat_mut(*id) else { continue };
            let home = b.home;
            let side = b.side;
            let mut figs = vec![];
            for f in b.figures.drain(..) {
                match alive.get(&f.tag) {
                    Some(n) => figs.push(n.clone()),
                    None => dead_by_city.push((home, side, f.kind)),
                }
            }
            b.figures = figs;
            b.stats.battles += 1;
        }
        self.after_battle(sub, &att, &def, out.winner, strength);
        for (home, side, k) in dead_by_city {
            self.metrics.sides[side].casualties += 1;
            self.lose_figure(home, side, k);
        }
        let winner_side = out.winner.map(|w| if w == 0 { att_side } else { def_side });
        let loser_ids: Vec<UnitId> = match out.winner {
            Some(0) => def.clone(),
            Some(_) => att.clone(),
            None => vec![],
        };
        let winner_ids: Vec<UnitId> = match out.winner {
            Some(0) => att.clone(),
            Some(_) => def.clone(),
            None => vec![],
        };
        // pursuit by the winner's cavalry if engaging
        if !loser_ids.is_empty() {
            let pursuing = winner_ids.iter().filter_map(|i| self.bat(*i)).any(|b| b.order.stance == Stance::Engage);
            let cav: u32 = winner_ids.iter().filter_map(|i| self.bat(*i)).map(|b| b.count(FigKind::Cavalry)).sum();
            let mut kills = if pursuing { (cav as f32 * p.pursuit_kill_per_cav).ceil() as u32 } else { 0 };
            for id in &loser_ids {
                while kills > 0 {
                    let Some(b) = self.bat_mut(*id) else { break };
                    if b.figures.len() <= 1 {
                        break;
                    }
                    let idx = (0..b.figures.len()).filter(|&i| b.figures[i].kind != FigKind::General).min_by_key(|&i| (b.figures[i].hp, i)).unwrap_or(0);
                    let f = b.figures.remove(idx);
                    let (home, side) = (b.home, b.side);
                    kills -= 1;
                    self.metrics.sides[side].casualties += 1;
                    self.lose_figure(home, side, f.kind);
                }
            }
        }
        // losers withdraw towards the nearest friendly city
        for id in &loser_ids {
            let Some(b) = self.bat(*id) else { continue };
            let (side, t) = (b.side, b.tile);
            let to = self.nearest_friendly_city(side, t).map(|c| self.cities[c].tile);
            let day = self.day;
            let b = self.bat_mut(*id).unwrap_or_else(|| unreachable!());
            b.routed_day = Some(day);
            if let Some(to) = to {
                b.order = Order::new(OrderKind::Retreat { to }, Stance::Avoid, b.order.retreat);
                b.route.clear();
            }
        }
        // destroyed battalions: explorers escape home, baggage captured
        let mut captured = 0;
        for id in att.iter().chain(def.iter()) {
            let Some(b) = self.bat(*id) else { continue };
            if b.figures.is_empty() {
                let (side, home, ex, food, name) = (b.side, b.home, b.explorers, b.food, b.name.clone());
                captured += food;
                if let Some(c) = self.nearest_friendly_city(side, tile) {
                    self.cities[c].explorers += ex;
                } else {
                    self.metrics.sides[side].explorers_lost += ex;
                }
                let _ = home;
                self.report(sub, None, ReportKind::Battle, Some(tile), format!("{name} was destroyed"));
            }
        }
        if captured > 0 {
            if let Some(w) = winner_ids.first().copied() {
                if let Some(b) = self.bat_mut(w) {
                    b.food += captured;
                }
            }
        }
        let names = |w: &World, ids: &[UnitId]| ids.iter().map(|i| w.bat(*i).map(|b| b.name.clone()).unwrap_or(format!("#{i}"))).collect::<Vec<_>>().join("+");
        let text = format!(
            "Battle at {:?}{}: {} ({} fig) vs {} ({} fig); losses {}/{}; {}",
            tile,
            if ambush { " (ambush)" } else { "" },
            names(self, &att),
            out.fielded[0],
            names(self, &def),
            out.fielded[1],
            out.losses[0],
            out.losses[1],
            match winner_side {
                Some(s) => format!("{} victorious{}", self.sides[s].name, if out.withdrew.iter().any(|w| *w) { ", the enemy withdrew" } else { "" }),
                None => "drawn".into(),
            }
        );
        self.report(sub, None, ReportKind::Battle, Some(tile), text);
        self.events_this_turn += 1;
        self.battles.push(BattleRecord {
            day: self.day,
            tile,
            attacker: att_side,
            units: [att, def],
            fielded: out.fielded,
            losses: out.losses,
            winner: out.winner,
            ambush,
            explorers: ex,
            rounds: out.rounds,
            charges: out.charges_used,
        });
    }

    /// A figure died or deserted: removed from its city's army and population.
    pub(crate) fn lose_figure(&mut self, home: usize, side: SideId, k: FigKind) {
        if let Some(c) = self.cities.get_mut(home) {
            if c.side == side {
                let a = &mut c.econ.army;
                match k {
                    FigKind::Infantry => a.infantry = a.infantry.saturating_sub(1),
                    FigKind::Cavalry => a.cavalry = a.cavalry.saturating_sub(1),
                    FigKind::Artillery => a.artillery = a.artillery.saturating_sub(1),
                    FigKind::General => a.generals = a.generals.saturating_sub(1),
                }
                c.econ.pop = (c.econ.pop - eco::PEOPLE_PER_FIGURE).max(0.0);
            }
        }
    }

    fn explorer_losses(&mut self, sub: u8, det: &[BTreeSet<UnitId>]) {
        let mut lost = vec![];
        for e in &self.explorers {
            let er = lg::detection_radius(e.n, &self.p);
            let hunter = self.battalions.iter().find(|b| b.side != e.side && cheb(b.tile, e.tile) <= 1 && det[b.side].contains(&e.id) && self.radius_of_bat(b) >= er);
            if let Some(h) = hunter {
                lost.push((e.id, e.side, e.n, e.tile, h.name.clone()));
            }
        }
        for (id, side, n, t, by) in lost {
            self.explorers.retain(|e| e.id != id);
            self.metrics.sides[side].explorers_lost += n;
            self.report(sub, Some(side), ReportKind::Explorer, Some(t), format!("Explorer group {id} ({n}) caught by {by}"));
        }
    }

    fn rejoin_explorers(&mut self, sub: u8) {
        let mut merged = vec![];
        for e in &self.explorers {
            if let OrderKind::Rejoin { battalion } = e.order.kind {
                if let Some(b) = self.bat(battalion) {
                    if b.tile == e.tile && b.side == e.side {
                        merged.push((e.id, battalion, e.n, e.food.max(0)));
                    }
                }
            }
            // explorers back in a friendly city with a garrison order join the city pool
        }
        for (eid, bid, n, food) in merged {
            if let Some(b) = self.bat_mut(bid) {
                b.explorers += n;
                b.food += food;
                let side = b.side;
                let t = b.tile;
                self.explorers.retain(|e| e.id != eid);
                self.report(sub, Some(side), ReportKind::Explorer, Some(t), format!("{n} explorers re-embedded in battalion {bid}"));
            }
        }
    }

    // --- end of day: logistics, healing, economy ---

    fn end_of_day(&mut self) {
        let empty = BTreeSet::new();
        self.run_economy_day(&empty, &empty, true);
    }

    fn run_economy_day(&mut self, leaving_ids: &BTreeSet<UnitId>, moving_ids: &BTreeSet<UnitId>, run_captures: bool) {
        let p = self.p.clone();
        for i in 0..self.battalions.len() {
            let side = self.battalions[i].side;
            let tile = self.battalions[i].tile;
            let id = self.battalions[i].id;
            let leaving = leaving_ids.contains(&id);
            let in_city = if leaving { None } else { self.friendly_city_at(side, tile) };
            let will_move = self.battalions[i].moved_today || moving_ids.contains(&id);
            if !will_move {
                self.battalions[i].held_days += 1;
            }
            match in_city {
                Some(c) => {
                    if self.battalions[i].mobilised {
                        self.demobilise(i, c);
                    }
                    // heal, refill haversacks and pouches from the city
                    let fort = self.cities[c].fort_level();
                    let mut powder_c = 0;
                    let mut food_r = 0;
                    let b = &mut self.battalions[i];
                    let damaged = b.hp() < b.max_hp();
                    if damaged && b.stats.heal_started.is_none() {
                        b.stats.heal_started = Some(self.day);
                    }
                    for f in b.figures.iter_mut() {
                        f.hp = (f.hp + lg::heal_amount(f.max_hp, fort, &p)).min(f.max_hp);
                        let cap = Battalion::first_line_cap(f, &p);
                        powder_c += (cap - f.ammo).max(0);
                        f.ammo = cap;
                        let hv = (daily_ration(f.kind, true, &p) * p.haversack_days) as i32;
                        food_r += (hv - f.haversack).max(0);
                        f.haversack = hv;
                    }
                    b.starve = 0;
                    if b.hp() >= b.max_hp() {
                        if let Some(s) = b.stats.heal_started.take() {
                            let d = self.day + 1 - s;
                            b.stats.heal_days.push(d);
                            self.metrics.heal_days.push(d);
                        }
                    }
                    let st = &mut self.cities[c].econ.stock;
                    st[1] = (st[1] - powder_c as f32 / p.charges_per_metal).max(0.0);
                    st[4] = (st[4] - powder_c as f32 / p.charges_per_goods).max(0.0);
                    st[3] = (st[3] - food_r as f32 * p.ration_food).max(0.0);
                }
                None => {
                    if !self.battalions[i].mobilised {
                        self.mobilise(i);
                    }
                    let marching = will_move;
                    let fm = self.mods(side).food_mult;
                    let pn = if (fm - 1.0).abs() > 1e-6 { lg::scaled_rations(&p, fm) } else { p.clone() };
                    let r = lg::eat(&mut self.battalions[i], marching, &pn);
                    let xp = p.gen_xp_day as u32;
                    self.battalions[i].general.gain_xp(xp);
                    let b = &self.battalions[i];
                    let (home, name) = (b.home, b.name.clone());
                    if r.deserted_tooth + r.deserted_tail > 0 {
                        self.metrics.sides[side].deserted += r.deserted_tooth + r.deserted_tail;
                        self.report(3, Some(side), ReportKind::Logistics, Some(tile), format!("{name}: {} tail and {} soldiers deserted (starving)", r.deserted_tail, r.deserted_tooth));
                        // deserted soldiers are lost to the army and the population
                        let missing: Vec<FigKind> = vec![FigKind::Infantry; r.deserted_tooth as usize];
                        for k in missing {
                            self.lose_figure(home, side, k);
                        }
                    }
                    if r.starving {
                        self.metrics.sides[side].unfed_days += 1;
                    }
                    if r.starving && self.battalions[i].starve == 1 && r.deserted_tooth + r.deserted_tail == 0 {
                        self.report(3, Some(side), ReportKind::Logistics, Some(tile), format!("{name}: wagons and haversacks empty, the men go hungry"));
                    }
                    lg::refill(&mut self.battalions[i], &p);
                    let b = &mut self.battalions[i];
                    b.stats.days_away += 1;
                    if b.stats.sorties == 1 {
                        let (f, pw) = (b.food, b.powder);
                        b.stats.curve.push((b.stats.days_away, f, pw));
                    }
                }
            }
            if self.battalions[i].routed_day.is_some_and(|d| d < self.day) {
                self.battalions[i].routed_day = None;
            }
        }
        self.battalions.retain(|b| !b.figures.is_empty());
        // generals rise in level by experience (decision N3)
        for b in self.battalions.iter_mut() {
            let n = b.general.level_up_by_xp(&p);
            if n > 0 {
                self.metrics.sides[b.side].general_level_ups += n as u32;
            }
        }
        // lone explorers: carry 20 R each, forage on grassland/forest/river
        let mut gone = vec![];
        for e in self.explorers.iter_mut() {
            if let Some(c) = self.cities.iter().find(|c| c.side == e.side && cheb(c.tile, e.tile) <= self.radius_by_ch[c.econ.ch.clamp(1, 4) as usize]) {
                e.food = (p.explorer_carry as u32 * e.n) as i32;
                e.starve = 0;
                if matches!(e.order.kind, OrderKind::Garrison { .. } | OrderKind::Retreat { .. }) || matches!(e.order.kind, OrderKind::Hold) && e.tile == c.tile {
                    gone.push((e.id, c.id, e.n));
                }
                continue;
            }
            if self.map.at(e.tile).forage() {
                continue;
            }
            let need = (p.food_per_explorer * e.n as f32) as i32;
            if e.food >= need {
                e.food -= need;
                e.starve = 0;
            } else {
                e.food = 0;
                e.starve += 1;
                if e.starve >= p.desert_after as u32 {
                    e.n = e.n.saturating_sub(1);
                }
            }
        }
        for (eid, c, n) in gone {
            self.cities[c].explorers += n;
            self.explorers.retain(|e| e.id != eid);
        }
        self.explorers.retain(|e| e.n > 0);
        // economy: one tick per city, then the campaign ledger on top
        for c in 0..self.cities.len() {
            let before = self.cities[c].econ.ch;
            // the city governor builds only where auto-build is on (AI cities, or a player
            // city with the checkbox ticked); otherwise only the player's planned builds happen
            if self.cities[c].auto_build {
                self.cities[c].econ.step();
            } else {
                self.cities[c].econ.tick_economy();
            }
            self.gold_adjust(c);
            if self.cities[c].econ.ch != before {
                let (s, n, ch, t) = (self.cities[c].side, self.cities[c].name.clone(), self.cities[c].econ.ch, self.cities[c].tile);
                if ch >= 2 && self.cities[c].ch2_day.is_none() {
                    self.cities[c].ch2_day = Some(self.day + 1);
                }
                self.report(3, Some(s), ReportKind::Built, Some(t), format!("{n}: City Hall reached L{ch}"));
                self.events_this_turn += 1;
            }
        }
        self.campaign_ledger(moving_ids);
        self.fort_training();
        self.trade_day();
        self.road_day();
        if run_captures {
            self.captures();
        }
        self.spawn_all();
        for s in 0..self.sides.len() {
            let ma = self.p.intel_max_age as u32;
            let day = self.day;
            self.sides[s].intel.prune(day, ma);
        }
        if self.day % 30 == 0 {
            for s in 0..self.sides.len() {
                let (g, f) = self.cities.iter().filter(|c| c.side == s).fold((0.0, 0.0), |a, c| (a.0 + c.econ.stock[2], a.1 + c.econ.stock[3]));
                let day = self.day;
                self.metrics.sides[s].stock_curve.push((day, g, f));
            }
        }
        self.update_survival_and_victory();
    }

    fn update_survival_and_victory(&mut self) {
        // survival: a side with no city and no Settler is out
        for s in 0..self.sides.len() {
            let has = self.cities.iter().any(|c| c.side == s) || self.settlers.iter().any(|x| x.side == s);
            if self.sides[s].alive && !has {
                self.sides[s].alive = false;
                let n = self.sides[s].name.clone();
                self.report(3, None, ReportKind::Captured, None, format!("{n} has lost its last city"));
            }
        }
        let alive: Vec<SideId> = self.sides.iter().filter(|s| s.alive).map(|s| s.id).collect();
        if self.metrics.end_day.is_none() && ((self.sides.len() >= 2 && alive.len() <= 1) || self.day + 1 >= self.p.max_days as u32) {
            self.metrics.end_day = Some(self.day + 1);
            self.metrics.winner = if alive.len() == 1 { Some(alive[0]) } else { None };
            for b in &self.battalions {
                self.metrics.curves.push(b.stats.curve.clone());
            }
        }
    }

    /// City stock taken to raise `n` wagons (tail figures) and load them with food and powder.
    pub fn wagon_cost(&self, n: u32) -> Stock {
        let p = &self.p;
        let n = n as f32;
        let powder_per = lg::powder_reserve(1, p) as f32;
        [n * p.tail_recruit_wood, n * powder_per / p.charges_per_metal, n * p.tail_recruit_gold, n * p.tail_food_share * p.ration_food, n * powder_per / p.charges_per_goods]
    }

    /// What `n` wagons carry: (rations, powder charges, days of food for this battalion marching).
    pub fn wagon_load(&self, bat: UnitId, n: u32) -> (i32, i32, f32) {
        let food = (self.p.tail_food_share * n as f32) as i32;
        let powder = lg::powder_reserve(n, &self.p);
        let days = self.bat(bat).map(|b| {
            let mut x = b.clone();
            x.tail = n;
            let per_day = lg::battalion_demand(&x, true, &self.p).max(1);
            let hv: i32 = x.figures.iter().map(|f| f.haversack).sum();
            (food + hv) as f32 / per_day as f32
        });
        (food, powder, days.unwrap_or(0.0))
    }

    /// Raise the tail and load the wagons from the home (or nearest friendly) city.
    fn mobilise(&mut self, i: usize) {
        let p = self.p.clone();
        let side = self.battalions[i].side;
        let tile = self.battalions[i].tile;
        let home = self.battalions[i].home;
        let src = if self.cities.get(home).map(|c| c.side) == Some(side) { Some(home) } else { self.nearest_friendly_city(side, tile) };
        self.battalions[i].mobilised = true;
        self.battalions[i].stats.sorties += 1;
        self.battalions[i].stats.days_away = 0;
        let Some(c) = src else { return };
        let want = self.battalions[i].pack_tail.unwrap_or(p.tail_default as u32).min(p.tail_max as u32);
        let food_per = p.tail_food_share;
        let powder_per = lg::powder_reserve(1, &p);
        let per_cost = |n: u32| self.wagon_cost(n);
        let st = self.cities[c].econ.stock;
        let mut t = want;
        while t > 0 && (0..5).any(|k| st[k] < per_cost(t)[k]) {
            t -= 1;
        }
        let cost = per_cost(t);
        for k in 0..5 {
            self.cities[c].econ.stock[k] -= cost[k];
            self.metrics.sides[side].mobilise_cost[k] += cost[k];
        }
        self.cities[c].econ.pop = (self.cities[c].econ.pop - t as f32 * eco::PEOPLE_PER_FIGURE).max(0.0);
        let b = &mut self.battalions[i];
        b.tail = t;
        b.food = (food_per * t as f32) as i32;
        b.powder = powder_per * t as i32;
        let name = b.name.clone();
        let cn = self.cities[c].name.clone();
        let text = if t < want { format!("{name} marches from {cn} with only {t}/{want} wagons (stock short)") } else { format!("{name} mobilised at {cn}: {t} tail, {} R, {} C", food_per as i32 * t as i32, powder_per * t as i32) };
        self.report(3, Some(side), ReportKind::Logistics, Some(tile), text);
    }

    /// Back in a friendly city: disband the tail, return the cargo to the stock.
    fn demobilise(&mut self, i: usize, c: usize) {
        let p = self.p.clone();
        let b = &mut self.battalions[i];
        let (t, food, powder) = (b.tail, b.food, b.powder);
        let away = b.stats.days_away;
        b.stats.longest_sortie = b.stats.longest_sortie.max(away);
        b.tail = 0;
        b.food = 0;
        b.powder = 0;
        b.mobilised = false;
        self.metrics.sorties.push(away);
        let e = &mut self.cities[c].econ;
        e.pop += t as f32 * eco::PEOPLE_PER_FIGURE;
        e.stock[3] += food.max(0) as f32 * p.ration_food;
        e.stock[1] += powder.max(0) as f32 / p.charges_per_metal;
        e.stock[4] += powder.max(0) as f32 / p.charges_per_goods;
    }

    /// Extra campaign costs on top of each city's peace ledger (LOGISTICS.md 7).
    fn campaign_ledger(&mut self, moving_ids: &BTreeSet<UnitId>) {
        let p = self.p.clone();
        let mut charge: Vec<Stock> = vec![[0.0; 5]; self.cities.len()];
        for b in &self.battalions {
            let home = if self.cities.get(b.home).map(|c| c.side) == Some(b.side) { Some(b.home) } else { self.capital_of(b.side) };
            let Some(h) = home else { continue };
            let in_city = !b.mobilised && self.friendly_city_at(b.side, b.tile).is_some();
            // no gold upkeep (decisions N1/N4): embedded explorers eat from the granary in a city
            if in_city {
                charge[h][3] += b.explorers as f32 * p.explorer_food_upkeep;
                continue;
            }
            // in the field the tooth eats from the wagons: its peace ration is credited back
            let mut food = 0.0;
            for f in &b.figures {
                let u = match f.kind {
                    FigKind::Infantry => eco::Unit::Infantry,
                    FigKind::Cavalry => eco::Unit::Cavalry,
                    FigKind::Artillery => eco::Unit::Artillery,
                    FigKind::General => eco::Unit::General,
                };
                food += eco::unit_upkeep(u)[3];
            }
            charge[h][3] -= food;
            let marching = b.moved_today || moving_ids.contains(&b.id);
            self.metrics.sides[b.side].war_food += (lg::battalion_demand(b, marching, &p) as f32) * p.ration_food - food;
        }
        for (c, ch) in charge.iter_mut().enumerate() {
            ch[3] += self.cities[c].explorers as f32 * p.explorer_food_upkeep;
            let side = self.cities[c].side;
            let st = &mut self.cities[c].econ.stock;
            let ch = *ch;
            for k in 0..5 {
                st[k] = (st[k] - ch[k]).max(0.0);
            }
            let (gold, food) = (st[2], st[3]);
            if gold < 1.0 {
                self.metrics.sides[side].bankrupt_days += 1;
            }
            let e = &self.cities[c].econ;
            let (short, deg) = (e.starving() || (food <= 0.0 && ch[3] > 0.0), e.degraded);
            let m = &mut self.metrics.sides[side];
            if short {
                m.starving_city_days += 1;
            }
            m.max_degraded = m.max_degraded.max(deg);
        }
    }

    fn captures(&mut self) {
        let cap_days = self.p.capture_days.max(1.0) as u32;
        for c in 0..self.cities.len() {
            let side = self.cities[c].side;
            let t = self.cities[c].tile;
            let occupier = self.battalions.iter().find(|b| b.side != side && b.tile == t).map(|b| b.side);
            let defended = self.battalions.iter().any(|b| b.side == side && cheb(b.tile, t) <= 1);
            match occupier {
                Some(o) if !defended => {
                    self.cities[c].occupied_days += 1;
                    if self.cities[c].occupied_days >= cap_days {
                        let old = self.sides[side].name.clone();
                        let name = self.cities[c].name.clone();
                        self.cities[c].side = o;
                        self.cities[c].occupied_days = 0;
                        self.cities[c].econ.army = eco::Army::default();
                        self.cities[c].explorers = 0;
                        self.cities[c].depot.clear();
                        self.cities[c].train_queue.clear();
                        self.routes.retain(|r| r.from != c && r.to != Some(c));
                        self.road_projects.retain(|r| r.from != c && r.to != c);
                        self.builds.retain(|b| b.city != c);
                        let newn = self.sides[o].name.clone();
                        self.report(3, None, ReportKind::Captured, Some(t), format!("{name} ({old}) captured by {newn}"));
                        self.events_this_turn += 1;
                        // battalions homed there move their home to another city of their side
                        let cap = self.capital_of(side);
                        for b in self.battalions.iter_mut().filter(|b| b.home == c && b.side == side) {
                            if let Some(h) = cap {
                                b.home = h;
                            }
                        }
                        for e in self.explorers.iter_mut().filter(|e| e.home == c && e.side == side) {
                            if let Some(h) = cap {
                                e.home = h;
                            }
                        }
                    }
                }
                _ => self.cities[c].occupied_days = 0,
            }
        }
    }

    fn spawn_all(&mut self) {
        for c in 0..self.cities.len() {
            self.spawn_battalions(c);
        }
    }

    /// Depot soldiers top up the city's own battalions standing in it (standard 24:3:3 mix, up to
    /// the general's slot cap). New battalions are formed only by promoting a general.
    pub fn spawn_battalions(&mut self, c: usize) {
        let side = self.cities[c].side;
        let tile = self.cities[c].tile;
        if self.cities[c].depot.is_empty() {
            return;
        }
        let radius = self.city_radius(c);
        let ids: Vec<UnitId> = self.battalions.iter().filter(|b| b.home == c && b.side == side && cheb(b.tile, tile) <= radius && b.has_general()).map(|b| b.id).collect();
        for id in ids {
            loop {
                let Some(b) = self.bat(id) else { break };
                let cap = b.general.slot_cap(&self.p);
                let used = b.slots_used();
                // the arm furthest below its share of the 24:3:3 standard mix
                let share = [(FigKind::Infantry, 24.0f32), (FigKind::Cavalry, 6.0), (FigKind::Artillery, 6.0)];
                let mut order: Vec<(f32, FigKind)> = share.iter().map(|&(k, sl)| ((b.count(k) * k.slots()) as f32 / (sl * cap as f32 / 36.0).max(0.1), k)).collect();
                order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                let depot = &self.cities[c].depot;
                let pick = order.iter().filter(|o| o.0 < 1.0).find_map(|o| depot.iter().position(|f| f.kind == o.1 && used + f.kind.slots() <= cap));
                let Some(di) = pick else { break };
                let f = self.cities[c].depot.remove(di);
                if let Some(b) = self.bat_mut(id) {
                    b.figures.push(f);
                }
            }
        }
    }
    /// Recruit an explorer into a city's pool (cost as ECONOMY.md, population as a soldier).
    pub fn recruit_explorer(&mut self, c: usize) -> bool {
        let p = &self.p;
        let cap = (p.tavern_explorer_cap * self.cities[c].tavern_level() as f32) as u32;
        let side = self.cities[c].side;
        let have = self.cities[c].explorers
            + self.battalions.iter().filter(|b| b.home == c && b.side == side).map(|b| b.explorers).sum::<u32>()
            + self.explorers.iter().filter(|e| e.home == c && e.side == side).map(|e| e.n).sum::<u32>();
        let cost = [0.0, 0.0, p.explorer_cost_gold, p.explorer_cost_food, p.explorer_cost_goods];
        let av = self.available(c);
        if have >= cap || (0..5).any(|k| av[k] < cost[k]) || self.cities[c].econ.pop < p.explorer_pop * 20.0 {
            return false;
        }
        let pop = p.explorer_pop;
        let e = &mut self.cities[c].econ;
        for k in 0..5 {
            e.stock[k] -= cost[k];
        }
        e.pop -= pop;
        self.cities[c].explorers += 1;
        true
    }

    /// Embed explorers from the city pool into a battalion standing in that city.
    pub fn embed_from_city(&mut self, bat: UnitId, n: u32) -> u32 {
        let Some(b) = self.bat(bat) else { return 0 };
        let Some(c) = self.friendly_city_at(b.side, b.tile) else { return 0 };
        let k = n.min(self.cities[c].explorers);
        self.cities[c].explorers -= k;
        if let Some(b) = self.bat_mut(bat) {
            b.explorers += k;
        }
        k
    }

    /// ASCII snapshot of the map with unit markers (A/B battalions, a/b explorers, cities 1/2).
    pub fn ascii(&self, viewer: Option<SideId>) -> String {
        let mut g: Vec<Vec<char>> = (0..self.map.h).map(|y| (0..self.map.w).map(|x| self.map.at((x, y)).ch()).collect()).collect();
        let put = |g: &mut Vec<Vec<char>>, t: Tile, c: char| {
            if t.1 >= 0 && t.0 >= 0 && (t.1 as usize) < g.len() && (t.0 as usize) < g[0].len() {
                g[t.1 as usize][t.0 as usize] = c;
            }
        };
        for c in &self.cities {
            put(&mut g, c.tile, if c.side == 0 { '1' } else { '2' });
        }
        if let Some(v) = viewer {
            for s in self.sides[v].intel.ghosts.values() {
                put(&mut g, s.tile, '?');
            }
        }
        for e in &self.explorers {
            if viewer.is_none() || viewer == Some(e.side) {
                put(&mut g, e.tile, if e.side == 0 { 'a' } else { 'b' });
            }
        }
        for b in &self.battalions {
            if viewer.is_none() || viewer == Some(b.side) {
                put(&mut g, b.tile, if b.side == 0 { 'A' } else { 'B' });
            }
        }
        g.into_iter().map(|r| r.into_iter().collect::<String>() + "\n").collect()
    }
}

fn lvl_of(ids: &[UnitId], w: &World) -> u8 {
    ids.iter().filter_map(|i| w.bat(*i)).flat_map(|b| b.figures.iter().map(|f| f.level)).max().unwrap_or(1)
}
