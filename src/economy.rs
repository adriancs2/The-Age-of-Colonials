//! Economy model for The Age of Colonials.
//!
//! Pure data + functions: no macroquad, no rendering. See docs/ECONOMY.md.
//!
//! Anchor ("reference standard"): a Level-4 city of 20,000 people with 4 standard
//! battalions in peacetime equilibrium (every resource net >= 0, close to 0).
//!
//! Master formula (per tick, per production building):
//!
//!   output = BASE_RATE[res] × LEVEL_MULT[level] × land_mod × staffing × (1 + research)
//!
//! All tunables are `const` tables in this file. 1 tick = 1 game day.

#![allow(dead_code)]

// ---------------------------------------------------------------------------
// Land & resources
// ---------------------------------------------------------------------------

/// Decoupled terrain kind (the game maps its `Terrain` onto this).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Land {
    Grassland,
    Hills,
    River,
    Forest,
    Mountain,
    Desert,
    Ocean,
    Coast,
    Tundra,
    Arctic,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Wood,
    Metal,
    Gold,
    Food,
    Goods,
}

pub const RESOURCES: [Resource; 5] = [
    Resource::Wood,
    Resource::Metal,
    Resource::Gold,
    Resource::Food,
    Resource::Goods,
];

impl Resource {
    pub fn idx(self) -> usize {
        self as usize
    }
}

/// Amounts indexed by `Resource::idx()`: [wood, metal, gold, food, goods].
pub type Stock = [f32; 5];

/// Relative worth of one unit of each resource (used only for ROI/payback math).
pub const RESOURCE_VALUE: Stock = [1.0, 1.5, 3.0, 0.8, 2.0];

/// Base output per tick at L1, 100% staffing, land ×1.0.
pub const BASE_RATE: Stock = [10.0, 5.0, 5.0, 10.0, 5.0];

/// Land tiles that count as a source for a resource (own tile or neighbours).
pub fn source_lands(r: Resource) -> &'static [Land] {
    match r {
        Resource::Wood => &[Land::Forest],
        Resource::Metal => &[Land::Mountain, Land::Hills],
        Resource::Gold => &[Land::Mountain, Land::Hills, Land::River],
        Resource::Food => &[Land::Grassland, Land::River],
        Resource::Goods => &[], // commerce ignores land
    }
}

/// Max neighbours (of 8) that count toward the land bonus.
pub const MAX_COUNTED_NEIGHBOURS: usize = 3;
/// Building NOT on a source tile, indexed by matching neighbours (0..=3).
pub const LAND_NEAR_ONLY: [f32; 4] = [0.0, 0.3, 0.4, 0.5];
/// Building ON a source tile, indexed by matching neighbours (0..=3).
pub const LAND_IN_SOURCE: [f32; 4] = [1.0, 1.3, 1.4, 1.5];
/// Typical land modifier assumed by the anchor solver and simulation.
pub const TYPICAL_LAND_MOD: f32 = 1.3;

/// Extra multiplier for the building's own tile (harsh climates).
pub fn own_tile_factor(r: Resource, own: Land) -> f32 {
    match (r, own) {
        (Resource::Food, Land::Desert) => 0.5,
        (Resource::Food, Land::Tundra) => 0.5,
        (Resource::Food, Land::Arctic) => 0.25,
        (_, Land::Arctic) => 0.75,
        _ => 1.0,
    }
}

/// Land modifier for a raw-material building. 0.0 = useless (placement refused).
pub fn land_modifier(r: Resource, own: Land, neighbours: &[Land]) -> f32 {
    if r == Resource::Goods {
        return 1.0;
    }
    let src = source_lands(r);
    let n = neighbours
        .iter()
        .filter(|l| src.contains(l))
        .count()
        .min(MAX_COUNTED_NEIGHBOURS);
    let base = if src.contains(&own) {
        LAND_IN_SOURCE[n]
    } else {
        LAND_NEAR_ONLY[n]
    };
    base * own_tile_factor(r, own)
}

/// Same, reading the map through a closure. Off-map tiles are ignored.
pub fn land_modifier_at<F: Fn(i32, i32) -> Option<Land>>(r: Resource, x: i32, y: i32, f: F) -> f32 {
    let own = match f(x, y) {
        Some(l) => l,
        None => return 0.0,
    };
    let mut nb = Vec::with_capacity(8);
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            if let Some(l) = f(x + dx, y + dy) {
                nb.push(l);
            }
        }
    }
    land_modifier(r, own, &nb)
}

// ---------------------------------------------------------------------------
// Buildings
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingKind {
    CityHall,
    Housing,
    Farm,
    Mill,
    MetalMine,
    GoldMine,
    Commerce,
    Fort,
    PowderMill,
    WarCollege,
    Tavern,
    Port,
    Culture,
}

/// Also the build priority order used by the simulation.
pub const ALL_BUILDINGS: [BuildingKind; 13] = [
    BuildingKind::CityHall,
    BuildingKind::Farm,
    BuildingKind::Mill,
    BuildingKind::MetalMine,
    BuildingKind::Commerce,
    BuildingKind::GoldMine,
    BuildingKind::Housing,
    BuildingKind::Fort,
    BuildingKind::PowderMill,
    BuildingKind::WarCollege,
    BuildingKind::Tavern,
    BuildingKind::Port,
    BuildingKind::Culture,
];

pub const PRODUCERS: [BuildingKind; 5] = [
    BuildingKind::Farm,
    BuildingKind::Mill,
    BuildingKind::MetalMine,
    BuildingKind::GoldMine,
    BuildingKind::Commerce,
];

pub struct BuildingSpec {
    pub name: &'static str,
    pub produces: Option<Resource>,
    /// Workers needed per level.
    pub workers_per_level: u32,
    /// Cost to build at L1: [wood, metal, gold, food, goods].
    pub build_cost: Stock,
    /// Upkeep per tick per level.
    pub upkeep_per_level: Stock,
    /// Tiles occupied.
    pub footprint: u32,
}

// Designer decision N1 (2026-12): no gold upkeep. Gold pays only for producing things
// (construction, upgrades, training, roads, ships, promotions, purchases); buildings are
// maintained with wood, metal and goods.
const UPKEEP_PRODUCER: Stock = [0.5, 0.1, 0.0, 0.0, 0.0];
const UPKEEP_MILITARY: Stock = [0.5, 0.3, 0.0, 0.0, 0.0];

pub fn spec(k: BuildingKind) -> BuildingSpec {
    use BuildingKind::*;
    use Resource as R;
    let (name, produces, workers_per_level, build_cost, upkeep_per_level, footprint) = match k {
        CityHall => ("City Hall", None, 0, [0.0; 5], [1.0, 0.2, 0.0, 0.0, 0.0], 4),
        Housing => ("Housing", None, 0, [300.0, 0.0, 0.0, 0.0, 0.0], [0.5, 0.0, 0.0, 0.0, 0.0], 1),
        Farm => ("Farm", Some(R::Food), 100, [250.0, 0.0, 0.0, 0.0, 0.0], UPKEEP_PRODUCER, 1),
        Mill => ("Mill", Some(R::Wood), 100, [200.0, 50.0, 0.0, 0.0, 0.0], UPKEEP_PRODUCER, 1),
        MetalMine => ("Metal Mine", Some(R::Metal), 100, [400.0, 0.0, 100.0, 0.0, 0.0], UPKEEP_PRODUCER, 1),
        GoldMine => ("Gold Mine", Some(R::Gold), 100, [400.0, 200.0, 0.0, 0.0, 0.0], UPKEEP_PRODUCER, 1),
        Commerce => ("Commerce", Some(R::Goods), 100, [400.0, 200.0, 200.0, 0.0, 0.0], UPKEEP_PRODUCER, 1),
        Fort => ("Fort", None, 50, [800.0, 600.0, 400.0, 400.0, 0.0], UPKEEP_MILITARY, 4),
        PowderMill => ("Powder Mill", None, 50, [600.0, 600.0, 400.0, 0.0, 200.0], UPKEEP_MILITARY, 1),
        WarCollege => ("War College", None, 50, [800.0, 400.0, 600.0, 0.0, 400.0], UPKEEP_MILITARY, 1),
        Tavern => ("Tavern", None, 25, [400.0, 100.0, 200.0, 200.0, 100.0], [0.5, 0.0, 0.0, 0.5, 0.0], 1),
        Port => ("Port", None, 50, [1000.0, 400.0, 300.0, 0.0, 200.0], UPKEEP_MILITARY, 2),
        Culture => ("Cultural Building", None, 50, [600.0, 100.0, 300.0, 0.0, 400.0], [0.5, 0.0, 0.0, 0.0, 2.0], 1),
    };
    BuildingSpec { name, produces, workers_per_level, build_cost, upkeep_per_level, footprint }
}

pub const MAX_LEVEL: u8 = 4;

/// Chosen output multiplier per level (index 0 unused).
pub const LEVEL_MULT: [f32; 5] = [0.0, 1.0, 1.8, 3.0, 4.6];
/// The user's original example (L1..L4), kept for comparison only.
pub const USER_LEVEL_MULT: [f32; 5] = [0.0, 1.0, 10.0, 50.0, 200.0];
/// Cost to bring a building TO level L = build_cost × UPGRADE_COST_MULT[L].
pub const UPGRADE_COST_MULT: [f32; 5] = [0.0, 1.0, 2.5, 6.0, 13.0];

/// People housed by one Housing tile at level L.
pub const HOUSING_CAP: [f32; 5] = [0.0, 100.0, 250.0, 500.0, 1000.0];
/// Reference population per City Hall level (= 20 Housing tiles at that level).
pub const POP_TARGET: [f32; 5] = [0.0, 2000.0, 5000.0, 10000.0, 20000.0];
/// Standard battalions per City Hall level (1 per 5,000 people, L1 has militia only).
pub const BATTALIONS: [u32; 5] = [0, 0, 1, 2, 4];
/// Cultural buildings in the standard set per level.
pub const CULTURE_COUNT: [u32; 5] = [0, 1, 1, 2, 2];

/// City Hall upgrade TO level L: cost and population requirement (90% of previous target).
pub const CITY_HALL_COST: [Stock; 5] = [
    [0.0; 5],
    [0.0; 5],
    [3000.0, 1000.0, 1000.0, 0.0, 500.0],
    [12000.0, 5000.0, 5000.0, 0.0, 3000.0],
    [40000.0, 15000.0, 15000.0, 0.0, 10000.0],
];
pub const CITY_HALL_POP_REQ: [f32; 5] = [0.0, 0.0, 1800.0, 4500.0, 9000.0];

/// Cost to raise building `k` from `to - 1` to `to` (to = 1 means build).
pub fn cost_to_level(k: BuildingKind, to: u8) -> Stock {
    let to = to.min(MAX_LEVEL) as usize;
    if k == BuildingKind::CityHall {
        return CITY_HALL_COST[to];
    }
    let m = UPGRADE_COST_MULT[to];
    let mut c = spec(k).build_cost;
    for v in c.iter_mut() {
        *v *= m;
    }
    c
}

/// Non-City-Hall buildings can never exceed the City Hall level.
pub fn can_upgrade(k: BuildingKind, current: u8, city_hall_level: u8) -> bool {
    if current >= MAX_LEVEL {
        return false;
    }
    k == BuildingKind::CityHall || current < city_hall_level
}

/// Placement: water never; Port needs water neighbour; producers need land_mod > 0.
pub fn can_build_on(k: BuildingKind, own: Land, neighbours: &[Land]) -> bool {
    if matches!(own, Land::Ocean | Land::Coast) {
        return false;
    }
    match k {
        BuildingKind::Port => neighbours.iter().any(|l| matches!(l, Land::Ocean | Land::Coast)),
        _ => match spec(k).produces {
            Some(r) => land_modifier(r, own, neighbours) > 0.0,
            None => true,
        },
    }
}

// ---------------------------------------------------------------------------
// Production, workforce, population
// ---------------------------------------------------------------------------

/// Staff multiplier per level (workers = workers_per_level × WORKER_MULT[level]).
/// Grows faster than LEVEL_MULT so bigger cities employ their larger population.
pub const WORKER_MULT: [f32; 5] = [0.0, 0.8, 1.3, 2.0, 4.0];

pub fn workers_needed(k: BuildingKind, level: u8) -> u32 {
    (spec(k).workers_per_level as f32 * WORKER_MULT[level.min(MAX_LEVEL) as usize]).round() as u32
}

pub fn staffing_ratio(assigned: f32, needed: f32) -> f32 {
    if needed <= 0.0 {
        1.0
    } else {
        (assigned / needed).clamp(0.0, 1.0)
    }
}

/// Master production formula. Returns (resource, amount per tick).
pub fn output(k: BuildingKind, level: u8, land_mod: f32, staffing: f32, research: f32) -> Option<(Resource, f32)> {
    let r = spec(k).produces?;
    let lm = if r == Resource::Goods { 1.0 } else { land_mod };
    let v = BASE_RATE[r.idx()] * LEVEL_MULT[level.min(MAX_LEVEL) as usize] * lm * staffing * (1.0 + research);
    Some((r, v))
}

/// Value-weighted payback in ticks for upgrading to `to` (marginal output only).
pub fn payback_ticks(k: BuildingKind, to: u8, mult: &[f32; 5]) -> f32 {
    let r = match spec(k).produces {
        Some(r) => r,
        None => return f32::INFINITY,
    };
    let cost: f32 = cost_to_level(k, to).iter().zip(RESOURCE_VALUE.iter()).map(|(c, v)| c * v).sum();
    let prev = if to <= 1 { 0.0 } else { mult[to as usize - 1] };
    let gain = BASE_RATE[r.idx()] * TYPICAL_LAND_MOD * (mult[to as usize] - prev) * RESOURCE_VALUE[r.idx()];
    cost / gain
}

/// Share of civilians (non-drafted people) who work.
pub const WORKFORCE_SHARE: f32 = 0.6;
/// Civilian consumption per person per tick: [wood (fuel), metal (tools), gold, food, goods].
pub const PER_CIVILIAN: Stock = [0.010, 0.002, 0.0, 0.011, 0.004];
/// Gold tax per civilian per tick. Designer decision N1: no tax (gold only from gold mines and
/// trade). Kept as a tunable (0) for the city editor.
pub const TAX_PER_CIVILIAN: f32 = 0.0;
/// Gold surplus per person per tick the standard set must produce (investment budget for
/// construction, training and roads; it replaces the old tax-minus-upkeep balance).
pub const GOLD_INVEST_PER_POP: f32 = 0.005;

/// Migration per tick = (BASE + PER_POP × pop) × (1 + CULTURE × culture_levels), capped by free housing.
pub const MIGRATION_BASE: f32 = 2.0;
pub const MIGRATION_PER_POP: f32 = 0.003;
pub const CULTURE_BONUS_PER_LEVEL: f32 = 0.25;
/// Population lost per tick while the granary is empty (slow decline, decision N1).
pub const STARVATION_RATE: f32 = 0.002;

// --- food shortage (decision N1): sectors stop one by one, farms last ---

/// Production sectors in the order they stop working during a food shortage. Farms never stop
/// (they are the last line), military buildings keep working (war effort first).
pub const DEGRADE_ORDER: [&[BuildingKind]; 5] = [
    &[BuildingKind::Culture, BuildingKind::Tavern], // luxury
    &[BuildingKind::Commerce],
    &[BuildingKind::GoldMine],
    &[BuildingKind::MetalMine],
    &[BuildingKind::Mill],
];
/// Ticks of continuous shortage before the next sector stops.
pub const DEGRADE_DAYS: u32 = 10;
/// Ticks with food in the granary before the last stopped sector works again.
pub const RECOVER_DAYS: u32 = 5;

/// Sector rank (1-based) of a building in `DEGRADE_ORDER`, 0 = never stops.
pub fn degrade_rank(k: BuildingKind) -> u8 {
    DEGRADE_ORDER.iter().position(|g| g.contains(&k)).map(|i| i as u8 + 1).unwrap_or(0)
}

pub fn housing_capacity(housing_levels: &[u8]) -> f32 {
    housing_levels.iter().map(|&l| HOUSING_CAP[l.min(MAX_LEVEL) as usize]).sum()
}

pub fn migration(pop: f32, capacity: f32, culture_levels: u32, food_stock: f32) -> f32 {
    if food_stock <= 0.0 {
        return -pop * STARVATION_RATE;
    }
    let free = (capacity - pop).max(0.0);
    let rate = (MIGRATION_BASE + MIGRATION_PER_POP * pop) * (1.0 + CULTURE_BONUS_PER_LEVEL * culture_levels as f32);
    rate.min(free)
}

// ---------------------------------------------------------------------------
// Army
// ---------------------------------------------------------------------------

/// People drafted per soldier figure (generals included: general + staff).
pub const PEOPLE_PER_FIGURE: f32 = 10.0;
pub const BATTALION_BASE_SLOTS: u32 = 36;
pub const SLOTS_PER_GENERAL_LEVEL: u32 = 6;
pub const MAX_GENERAL_LEVEL: u32 = 4;
/// Campaign upkeep multiplier beyond the city's borders.
pub const WAR_UPKEEP_MULT: f32 = 2.0;
pub const FORT_FIGURES_PER_LEVEL: u32 = 20;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Infantry,
    Cavalry,
    Artillery,
    General,
    Explorer,
    Warship,
    CargoShip,
}

/// Infantry-equivalent slots a figure takes in a battalion.
pub fn unit_slots(u: Unit) -> u32 {
    match u {
        Unit::Infantry => 1,
        Unit::Cavalry | Unit::Artillery => 2,
        _ => 0,
    }
}

/// Recruit cost per figure (people are drafted on top: 10 per soldier figure).
/// General = promotion of one infantry figure plus this cost.
pub fn unit_cost(u: Unit) -> Stock {
    match u {
        Unit::Infantry => [0.0, 20.0, 30.0, 0.0, 0.0],
        Unit::Cavalry => [0.0, 30.0, 80.0, 40.0, 0.0], // horses
        Unit::Artillery => [50.0, 150.0, 60.0, 0.0, 20.0], // needs Powder Mill
        Unit::General => [0.0, 0.0, 300.0, 0.0, 100.0],
        Unit::Explorer => [0.0, 0.0, 100.0, 50.0, 30.0], // Tavern
        Unit::Warship => [1500.0, 600.0, 600.0, 0.0, 200.0], // Port
        Unit::CargoShip => [1000.0, 200.0, 200.0, 0.0, 100.0], // Port
    }
}

/// Peacetime upkeep per figure per tick. War = × WAR_UPKEEP_MULT.
/// Decision N1: no gold wages; soldiers and explorers live on food (artillery also uses shot).
pub fn unit_upkeep(u: Unit) -> Stock {
    match u {
        Unit::Infantry => [0.0, 0.0, 0.0, 0.15, 0.0],
        Unit::Cavalry => [0.0, 0.0, 0.0, 0.35, 0.0], // horse fodder
        Unit::Artillery => [0.0, 0.3, 0.0, 0.20, 0.0], // shot & powder
        Unit::General => [0.0, 0.0, 0.0, 0.20, 0.0],
        Unit::Explorer => [0.0, 0.0, 0.0, 0.05, 0.0],
        Unit::Warship => [0.5, 0.2, 0.0, 0.0, 0.0],
        Unit::CargoShip => [0.3, 0.0, 0.0, 0.0, 0.0],
    }
}

/// Battalion slot cap: 36 + 6 per general level (0..=4) → max 60.
pub fn battalion_slot_cap(general_level: u32) -> u32 {
    BATTALION_BASE_SLOTS + SLOTS_PER_GENERAL_LEVEL * general_level.min(MAX_GENERAL_LEVEL)
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Army {
    pub infantry: u32,
    pub cavalry: u32,
    pub artillery: u32,
    pub generals: u32,
}

/// Standard battalion: 1 general + 24 infantry + 3 cavalry + 3 artillery = 36 slots, 31 figures.
pub const STANDARD_BATTALION: Army = Army { infantry: 24, cavalry: 3, artillery: 3, generals: 1 };

impl Army {
    pub fn battalions(n: u32) -> Army {
        let b = STANDARD_BATTALION;
        Army { infantry: b.infantry * n, cavalry: b.cavalry * n, artillery: b.artillery * n, generals: b.generals * n }
    }
    fn parts(&self) -> [(Unit, u32); 4] {
        [
            (Unit::Infantry, self.infantry),
            (Unit::Cavalry, self.cavalry),
            (Unit::Artillery, self.artillery),
            (Unit::General, self.generals),
        ]
    }
    pub fn figures(&self) -> u32 {
        self.infantry + self.cavalry + self.artillery + self.generals
    }
    pub fn slots(&self) -> u32 {
        self.parts().iter().map(|(u, n)| unit_slots(*u) * n).sum()
    }
    pub fn drafted(&self) -> f32 {
        self.figures() as f32 * PEOPLE_PER_FIGURE
    }
    pub fn upkeep(&self, war: bool) -> Stock {
        let m = if war { WAR_UPKEEP_MULT } else { 1.0 };
        let mut s = [0.0; 5];
        for (u, n) in self.parts() {
            let up = unit_upkeep(u);
            for i in 0..5 {
                s[i] += up[i] * n as f32 * m;
            }
        }
        s
    }
    /// Total recruit cost (general counted as recruit-infantry + promotion).
    pub fn recruit_cost(&self) -> Stock {
        let mut s = [0.0; 5];
        for (u, n) in self.parts() {
            let mut c = unit_cost(u);
            if u == Unit::General {
                let inf = unit_cost(Unit::Infantry);
                for i in 0..5 {
                    c[i] += inf[i];
                }
            }
            for i in 0..5 {
                s[i] += c[i] * n as f32;
            }
        }
        s
    }
}

/// Research (offence/defence/range): level ≤ War College (or Powder Mill) level.
pub const RESEARCH_BONUS_PER_LEVEL: f32 = 0.05;
pub const ARTILLERY_BASE_RANGE: i32 = 4;
pub const ARTILLERY_RANGE_PER_LEVEL: i32 = 1;
/// Research cost to reach level L (gold, goods).
pub const RESEARCH_COST: [(f32, f32); 5] = [(0.0, 0.0), (500.0, 250.0), (1500.0, 750.0), (4000.0, 2000.0), (10000.0, 5000.0)];
pub const SHIPS_PER_PORT_LEVEL: u32 = 2;
pub const EXPLORERS_PER_TAVERN_LEVEL: u32 = 1;

// ---------------------------------------------------------------------------
// City accounting & the standard-set solver
// ---------------------------------------------------------------------------

/// Building counts, all at one level.
pub type Counts = Vec<(BuildingKind, u32)>;

pub fn count_of(c: &Counts, k: BuildingKind) -> u32 {
    c.iter().filter(|e| e.0 == k).map(|e| e.1).sum()
}

fn set_count(c: &mut Counts, k: BuildingKind, n: u32) {
    if let Some(e) = c.iter_mut().find(|e| e.0 == k) {
        e.1 = n;
    } else {
        c.push((k, n));
    }
}

/// Per-tick ledger of a city.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default)]
pub struct Ledger {
    pub production: Stock,
    pub consumption: Stock,
    pub building_upkeep: Stock,
    pub army_upkeep: Stock,
    pub net: Stock,
    pub workers_needed: f32,
    pub workforce: f32,
}

/// Default staffing priority (lower = staffed first). Players could reorder this.
pub const STAFF_PRIORITY: [BuildingKind; 12] = [
    BuildingKind::Farm,
    BuildingKind::Mill,
    BuildingKind::MetalMine,
    BuildingKind::GoldMine,
    BuildingKind::Commerce,
    BuildingKind::Fort,
    BuildingKind::PowderMill,
    BuildingKind::WarCollege,
    BuildingKind::Port,
    BuildingKind::Tavern,
    BuildingKind::Culture,
    BuildingKind::Housing,
];

fn staff_rank(k: BuildingKind) -> usize {
    STAFF_PRIORITY.iter().position(|&x| x == k).unwrap_or(STAFF_PRIORITY.len())
}

/// Ledger for buildings given as (kind, level) entries. Staffing by STAFF_PRIORITY.
pub fn ledger(buildings: &[(BuildingKind, u8)], pop: f32, army: &Army, land_mod: f32, war: bool) -> Ledger {
    ledger_inner(buildings, pop, army, land_mod, war, false, 0)
}

/// Same, with the first `degraded` sectors of `DEGRADE_ORDER` stopped by a food shortage
/// (no output, no workers; upkeep still due).
pub fn ledger_degraded(buildings: &[(BuildingKind, u8)], pop: f32, army: &Army, land_mod: f32, war: bool, degraded: u8) -> Ledger {
    ledger_inner(buildings, pop, army, land_mod, war, false, degraded)
}

/// `full_staff` = assume 100% staffing (used by the solver; staffing is checked separately).
fn ledger_inner(buildings: &[(BuildingKind, u8)], pop: f32, army: &Army, land_mod: f32, war: bool, full_staff: bool, degraded: u8) -> Ledger {
    let stopped = |k: BuildingKind| {
        let r = degrade_rank(k);
        r > 0 && r <= degraded
    };
    let civ = (pop - army.drafted()).max(0.0);
    let workforce = civ * WORKFORCE_SHARE;
    let all_need: f32 = buildings.iter().map(|b| workers_needed(b.0, b.1) as f32).sum();
    // Workers fill buildings in STAFF_PRIORITY order; a building left short runs at a partial ratio.
    let mut order: Vec<usize> = (0..buildings.len()).collect();
    order.sort_by_key(|&i| staff_rank(buildings[i].0));
    let mut staff = vec![1.0f32; buildings.len()];
    let mut left = workforce;
    for &i in &order {
        if stopped(buildings[i].0) {
            staff[i] = 0.0;
            continue;
        }
        let need = workers_needed(buildings[i].0, buildings[i].1) as f32;
        staff[i] = staffing_ratio(left, need);
        left = (left - need).max(0.0);
    }
    let mut l = Ledger { workers_needed: all_need, workforce, ..Default::default() };
    for (i, &(k, lv)) in buildings.iter().enumerate() {
        let s = if full_staff && !stopped(k) { 1.0 } else { staff[i] };
        if let Some((r, v)) = output(k, lv, land_mod, s, 0.0) {
            l.production[r.idx()] += v;
        }
        let up = spec(k).upkeep_per_level;
        for i in 0..5 {
            l.building_upkeep[i] += up[i] * lv as f32;
        }
    }
    l.production[Resource::Gold.idx()] += TAX_PER_CIVILIAN * civ;
    for i in 0..5 {
        l.consumption[i] = PER_CIVILIAN[i] * civ;
    }
    l.army_upkeep = army.upkeep(war);
    for i in 0..5 {
        l.net[i] = l.production[i] - l.consumption[i] - l.building_upkeep[i] - l.army_upkeep[i];
    }
    l
}

pub fn expand(counts: &Counts, level: u8) -> Vec<(BuildingKind, u8)> {
    counts.iter().flat_map(|&(k, n)| std::iter::repeat((k, level)).take(n as usize)).collect()
}

/// Non-producer part of the standard set at a level.
pub fn fixed_counts(level: u8, army: &Army) -> Counts {
    use BuildingKind::*;
    let lv = level as u32;
    let forts = ((army.figures() + FORT_FIGURES_PER_LEVEL * lv - 1) / (FORT_FIGURES_PER_LEVEL * lv)).max(1);
    let housing = (POP_TARGET[level as usize] / HOUSING_CAP[level as usize]).ceil() as u32;
    vec![
        (CityHall, 1),
        (Housing, housing),
        (Fort, forts),
        (PowderMill, if level >= 2 { 1 } else { 0 }),
        (WarCollege, if level >= 2 { 1 } else { 0 }),
        (Tavern, 1),
        (Port, 1),
        (Culture, CULTURE_COUNT[level as usize]),
    ]
}

/// Gold surplus per tick the standard set keeps for investment at a population.
pub fn gold_invest_target(pop: f32) -> f32 {
    GOLD_INVEST_PER_POP * pop
}

/// Solve producer counts so every resource net >= 0 (gold >= the investment target) for
/// (level, pop, army).
pub fn solve_set(level: u8, pop: f32, army: &Army, land_mod: f32) -> Counts {
    let mut c = fixed_counts(level, army);
    for k in PRODUCERS {
        set_count(&mut c, k, 0);
    }
    for _ in 0..50 {
        let l = ledger_inner(&expand(&c, level), pop, army, land_mod, false, true, 0);
        let mut changed = false;
        for k in PRODUCERS {
            let r = spec(k).produces.unwrap();
            let target = if r == Resource::Gold { gold_invest_target(pop) } else { 0.0 };
            if l.net[r.idx()] < target {
                let per = output(k, level, land_mod, 1.0, 0.0).unwrap().1;
                let add = ((target - l.net[r.idx()]) / per).ceil() as u32;
                let n = count_of(&c, k) + add;
                set_count(&mut c, k, n);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    c
}

pub struct StandardCity {
    pub level: u8,
    pub pop: f32,
    pub army: Army,
    pub counts: Counts,
}

pub fn standard_city(level: u8) -> StandardCity {
    let army = Army::battalions(BATTALIONS[level as usize]);
    let pop = POP_TARGET[level as usize];
    let counts = solve_set(level, pop, &army, TYPICAL_LAND_MOD);
    StandardCity { level, pop, army, counts }
}

impl StandardCity {
    pub fn ledger(&self, war: bool) -> Ledger {
        ledger(&expand(&self.counts, self.level), self.pop, &self.army, TYPICAL_LAND_MOD, war)
    }
    pub fn tiles(&self) -> u32 {
        self.counts.iter().map(|&(k, n)| spec(k).footprint * n).sum()
    }
}

// ---------------------------------------------------------------------------
// Land area & radius
// ---------------------------------------------------------------------------

/// Roads, squares and spacing on top of building footprints.
pub const ROAD_BUFFER: f32 = 1.25;
/// Share of the city square that is buildable (rest is sea, mountain, river...).
pub const USABLE_SHARE: f32 = 0.6;

/// City area = square of (2r+1)² tiles (Chebyshev distance, matches 8-neighbour rule).
pub fn required_area(building_tiles: u32) -> f32 {
    building_tiles as f32 * ROAD_BUFFER / USABLE_SHARE
}

pub fn radius_for_area(area: f32) -> i32 {
    ((area.sqrt() - 1.0) / 2.0).ceil().max(1.0) as i32
}

/// City radius at a City Hall level, derived from the standard set.
pub fn city_radius(ch_level: u8) -> i32 {
    let lv = ch_level.clamp(1, MAX_LEVEL);
    radius_for_area(required_area(standard_city(lv).tiles()))
}

// ---------------------------------------------------------------------------
// Simulation
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SimCity {
    pub tick: u32,
    pub ch: u8,
    pub buildings: Vec<(BuildingKind, u8)>,
    pub pop: f32,
    pub stock: Stock,
    pub army: Army,
    /// The governor recruits soldiers itself (economy simulation). The strategic engine turns
    /// this off: there soldiers come only from Fort training orders.
    pub auto_recruit: bool,
    /// Production sectors (`DEGRADE_ORDER`) currently stopped by a food shortage.
    pub degraded: u8,
    /// Consecutive ticks of food shortage (granary empty with demand unmet).
    pub short_days: u32,
    /// Consecutive ticks with food since the last shortage (recovery clock).
    pub fed_days: u32,
}

/// Invest in an extra producer when saving would take longer than this many ticks.
pub const SIM_INVEST_WAIT: f32 = 100.0;
/// Max extra producers per type beyond the standard set.
pub const SIM_MAX_EXTRA: u32 = 3;
/// Ticks of stock a temporary deficit may eat into.
pub const SIM_DEFICIT_HORIZON: f32 = 500.0;

/// One build step chosen by [`SimCity::plan_turn`].
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum PlanStep {
    Build(BuildingKind),
    /// Index into `SimCity::buildings`.
    Upgrade(usize),
    CityHall,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug)]
enum SimAction {
    Build(BuildingKind),
    Upgrade(usize),
    Recruit(Unit),
    CityHall,
}

pub struct SimResult {
    /// Tick at which City Hall reached level L (index = L).
    pub ch_reached: [Option<u32>; 5],
    /// Tick at which the anchor (L4, ≥ 99% of 20,000 pop, 4 battalions, all buildings L4) was reached.
    pub anchor_reached: Option<u32>,
    pub city: SimCity,
}

impl SimCity {
    pub fn new() -> Self {
        SimCity {
            tick: 0,
            ch: 1,
            buildings: {
                use BuildingKind::*;
                let mut b = vec![(CityHall, 1), (Farm, 1), (Mill, 1), (Mill, 1), (MetalMine, 1), (GoldMine, 1), (Commerce, 1)];
                b.extend(std::iter::repeat((Housing, 1)).take(10));
                b
            },
            pop: 1000.0,
            stock: [1500.0, 500.0, 500.0, 500.0, 200.0],
            army: Army::default(),
            auto_recruit: true,
            degraded: 0,
            short_days: 0,
            fed_days: 0,
        }
    }

    fn levels(&self, k: BuildingKind) -> Vec<u8> {
        self.buildings.iter().filter(|b| b.0 == k).map(|b| b.1).collect()
    }
    pub fn capacity(&self) -> f32 {
        housing_capacity(&self.levels(BuildingKind::Housing))
    }
    /// Current ledger (food-shortage degradation included).
    pub fn ledger(&self, war: bool) -> Ledger {
        ledger_degraded(&self.buildings, self.pop, &self.army, TYPICAL_LAND_MOD, war, self.degraded)
    }
    /// Is the city short of food (granary empty, demand not met)?
    pub fn starving(&self) -> bool {
        self.short_days > 0
    }
    fn afford(&self, c: &Stock) -> bool {
        self.stock.iter().zip(c).all(|(s, c)| s >= c)
    }
    fn pay(&mut self, c: &Stock) {
        for i in 0..5 {
            self.stock[i] -= c[i];
        }
    }

    /// One action per tick. Returns after the first pending item (saves up for it).
    /// Steady-state ledger: housing full (pop = capacity).
    fn steady(&self, b: &[(BuildingKind, u8)], army: &Army) -> Ledger {
        let cap: f32 = b.iter().filter(|x| x.0 == BuildingKind::Housing).map(|x| HOUSING_CAP[x.1 as usize]).sum();
        ledger(b, cap.max(self.pop), army, TYPICAL_LAND_MOD, false)
    }

    /// Outcome of an action: (buildings, army, city hall level, cost).
    fn apply(&self, a: SimAction) -> (Vec<(BuildingKind, u8)>, Army, u8, Stock) {
        let mut b = self.buildings.clone();
        let mut army = self.army;
        let mut ch = self.ch;
        let cost = match a {
            SimAction::Build(k) => {
                b.push((k, 1));
                cost_to_level(k, 1)
            }
            SimAction::Upgrade(i) => {
                b[i].1 += 1;
                cost_to_level(b[i].0, b[i].1)
            }
            SimAction::Recruit(u) => {
                match u {
                    Unit::Infantry => army.infantry += 1,
                    Unit::Cavalry => army.cavalry += 1,
                    Unit::Artillery => army.artillery += 1,
                    _ => {
                        army.infantry -= 1; // promotion
                        army.generals += 1;
                    }
                }
                unit_cost(u)
            }
            SimAction::CityHall => {
                ch += 1;
                if let Some(x) = b.iter_mut().find(|x| x.0 == BuildingKind::CityHall) {
                    x.1 = ch;
                }
                CITY_HALL_COST[ch as usize]
            }
        };
        (b, army, ch, cost)
    }

    /// Safe = in steady state every resource is >= 0, or no worse than before, or the stock
    /// covers the deficit for SIM_DEFICIT_HORIZON ticks (temporary deficit while growing).
    fn safe(&self, b: &[(BuildingKind, u8)], army: &Army) -> bool {
        self.safe_h(b, army, SIM_DEFICIT_HORIZON)
    }

    fn safe_h(&self, b: &[(BuildingKind, u8)], army: &Army, horizon: f32) -> bool {
        let before = self.steady(&self.buildings, &self.army);
        let after = self.steady(b, army);
        (0..5).all(|i| {
            after.net[i] >= 0.0 || after.net[i] >= before.net[i] - 1e-3 || self.stock[i] + after.net[i] * horizon >= 0.0
        })
    }

    fn candidates(&self) -> Vec<SimAction> {
        let target = standard_city(self.ch);
        let mut v = Vec::new();
        let econ: Vec<BuildingKind> = ALL_BUILDINGS.iter().copied().filter(|k| spec(*k).produces.is_some() || *k == BuildingKind::Housing).collect();
        let other: Vec<BuildingKind> = ALL_BUILDINGS.iter().copied().filter(|k| !econ.contains(k) && *k != BuildingKind::CityHall).collect();
        for group in [econ, other] {
            for &k in &group {
                if (self.levels(k).len() as u32) < count_of(&target.counts, k) {
                    v.push(SimAction::Build(k));
                }
            }
            for &k in &group {
                let lowest = self.buildings.iter().enumerate().filter(|(_, b)| b.0 == k && b.1 < self.ch).min_by_key(|(_, b)| b.1);
                if let Some((i, _)) = lowest {
                    v.push(SimAction::Upgrade(i));
                }
            }
        }
        let t = target.army;
        let a = self.army;
        if !self.auto_recruit {
            // no recruits
        } else if a.infantry + a.generals < t.infantry + t.generals {
            v.push(SimAction::Recruit(Unit::Infantry));
        } else if a.generals < t.generals && a.infantry > 0 {
            v.push(SimAction::Recruit(Unit::General));
        }
        if self.auto_recruit && a.cavalry < t.cavalry {
            v.push(SimAction::Recruit(Unit::Cavalry));
        }
        if self.auto_recruit && a.artillery < t.artillery {
            v.push(SimAction::Recruit(Unit::Artillery));
        }
        if self.ch < MAX_LEVEL && self.pop >= CITY_HALL_POP_REQ[self.ch as usize + 1] {
            v.push(SimAction::CityHall);
        }
        v
    }

    /// One action per tick: first safe, affordable candidate. If the first safe candidate is
    /// unaffordable and saving is slow, invest in an extra producer of the bottleneck.
    fn act(&mut self) {
        let mut blocked: Option<Stock> = None;
        for a in self.candidates() {
            let (b, army, ch, cost) = self.apply(a);
            if !self.safe(&b, &army) {
                continue;
            }
            if self.afford(&cost) {
                self.pay(&cost);
                self.buildings = b;
                self.army = army;
                self.ch = ch;
                return;
            }
            blocked = Some(cost);
            break; // save up for it
        }
        if let Some(cost) = blocked {
            let l = self.ledger(false);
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
                let (b, army, _, c) = self.apply(SimAction::Build(k));
                let idle = l.workforce - l.workers_needed;
                if extra < SIM_MAX_EXTRA as i64 && idle >= workers_needed(k, self.ch) as f32 && self.afford(&c) && self.safe_h(&b, &army, 0.0) {
                    self.pay(&c);
                    self.buildings = b;
                }
            }
        }
    }

    pub fn step(&mut self) {
        self.act();
        self.tick_economy();
    }

    /// Auto-planner for a player city: the governor's build/upgrade choices for one turn, in
    /// priority order, while `budget` covers them (stops to save up at the first safe but
    /// unaffordable choice, like the governor). Each building is upgraded at most once.
    pub fn plan_turn(&self, budget: Stock, max: usize) -> Vec<PlanStep> {
        let mut sim = self.clone();
        sim.stock = budget;
        let mut out = vec![];
        let mut upgraded: Vec<usize> = vec![];
        while out.len() < max {
            let mut picked = None;
            for a in sim.candidates() {
                match a {
                    SimAction::Recruit(_) => continue,
                    SimAction::Upgrade(i) if upgraded.contains(&i) => continue,
                    _ => {}
                }
                let (b, army, ch, cost) = sim.apply(a);
                if !sim.safe(&b, &army) {
                    continue;
                }
                if sim.afford(&cost) {
                    picked = Some((a, b, army, ch, cost));
                }
                break;
            }
            let Some((a, b, army, ch, cost)) = picked else { break };
            sim.pay(&cost);
            sim.buildings = b;
            sim.army = army;
            sim.ch = ch;
            out.push(match a {
                SimAction::Build(k) => PlanStep::Build(k),
                SimAction::Upgrade(i) => {
                    upgraded.push(i);
                    PlanStep::Upgrade(i)
                }
                _ => PlanStep::CityHall,
            });
        }
        out
    }

    /// The economy part of a tick (no governor action): ledger, food shortage, migration.
    pub fn tick_economy(&mut self) {
        let l = self.ledger(false);
        let f = Resource::Food.idx();
        let short = self.stock[f] + l.net[f] < 0.0;
        for i in 0..5 {
            self.stock[i] = (self.stock[i] + l.net[i]).max(0.0);
        }
        self.food_shortage(short);
        let culture: u32 = self.levels(BuildingKind::Culture).iter().map(|&l| l as u32).sum();
        let d = migration(self.pop, self.capacity(), culture, self.stock[f]);
        self.pop = (self.pop + d).max(0.0);
        self.tick += 1;
    }

    /// Food-shortage clock (decision N1): every `DEGRADE_DAYS` of continuous shortage one more
    /// sector of `DEGRADE_ORDER` stops; after `RECOVER_DAYS` with food the last one restarts.
    pub fn food_shortage(&mut self, short: bool) {
        if short {
            self.short_days += 1;
            self.fed_days = 0;
            if self.short_days % DEGRADE_DAYS == 0 && (self.degraded as usize) < DEGRADE_ORDER.len() {
                self.degraded += 1;
            }
        } else {
            self.short_days = 0;
            if self.degraded > 0 {
                self.fed_days += 1;
                if self.fed_days >= RECOVER_DAYS {
                    self.degraded -= 1;
                    self.fed_days = 0;
                }
            } else {
                self.fed_days = 0;
            }
        }
    }

    pub fn is_anchor(&self) -> bool {
        self.ch == MAX_LEVEL
            && self.pop >= 0.99 * POP_TARGET[4]
            && self.army == Army::battalions(BATTALIONS[4])
            && self.buildings.iter().all(|b| b.1 == MAX_LEVEL)
    }
}

/// Run a L1 start until the anchor state is reached (or max_ticks).
pub fn simulate(max_ticks: u32) -> SimResult {
    let mut c = SimCity::new();
    let mut reached = [None; 5];
    reached[1] = Some(0);
    let mut anchor = None;
    while c.tick < max_ticks {
        let before = c.ch;
        c.step();
        if c.ch != before {
            reached[c.ch as usize] = Some(c.tick);
        }
        if anchor.is_none() && c.is_anchor() {
            anchor = Some(c.tick);
            break;
        }
    }
    SimResult { ch_reached: reached, anchor_reached: anchor, city: c }
}

/// Ticks a stock lasts at a given net (None if net >= 0).
pub fn ticks_until_empty(stock: f32, net: f32) -> Option<f32> {
    if net >= 0.0 {
        None
    } else {
        Some(stock / -net)
    }
}

// ---------------------------------------------------------------------------
// Runtime parameters (editable in game, persisted to economy_params.ini)
// ---------------------------------------------------------------------------

impl BuildingKind {
    /// Index into `EconParams::buildings` (declaration order).
    pub fn bidx(self) -> usize {
        self as usize
    }
    /// Stable snake_case key used by the params file and the control API.
    pub fn key(self) -> &'static str {
        use BuildingKind::*;
        match self {
            CityHall => "city_hall",
            Housing => "housing",
            Farm => "farm",
            Mill => "mill",
            MetalMine => "metal_mine",
            GoldMine => "gold_mine",
            Commerce => "commerce",
            Fort => "fort",
            PowderMill => "powder_mill",
            WarCollege => "war_college",
            Tavern => "tavern",
            Port => "port",
            Culture => "culture",
        }
    }
    pub fn from_key(s: &str) -> Option<BuildingKind> {
        ALL_BUILDINGS.iter().copied().find(|k| k.key() == s || spec(*k).name.eq_ignore_ascii_case(s))
    }
}

pub const RESOURCE_KEYS: [&str; 5] = ["wood", "metal", "gold", "food", "goods"];

/// Per-building tunables.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct BuildingParams {
    pub workers_per_level: f32,
    pub build_cost: Stock,
    pub upkeep_per_level: Stock,
}

/// All economy tunables as runtime values. `Default` = the `const` tables above.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct EconParams {
    pub base_rate: Stock,
    pub level_mult: [f32; 5],
    pub upgrade_cost_mult: [f32; 5],
    pub worker_mult: [f32; 5],
    pub housing_cap: [f32; 5],
    pub city_hall_cost: [Stock; 5],
    pub city_hall_pop_req: [f32; 5],
    /// City radius (Chebyshev tiles) per City Hall level.
    pub city_radius: [f32; 5],
    pub land_near_only: [f32; 4],
    pub land_in_source: [f32; 4],
    pub workforce_share: f32,
    pub per_civilian: Stock,
    pub tax_per_civilian: f32,
    pub migration_base: f32,
    pub migration_per_pop: f32,
    pub culture_bonus_per_level: f32,
    pub starvation_rate: f32,
    pub start_stock: Stock,
    pub start_pop: f32,
    pub buildings: Vec<BuildingParams>,
}

impl Default for EconParams {
    fn default() -> Self {
        let mut radius = [0.0; 5];
        for l in 1..=MAX_LEVEL {
            radius[l as usize] = city_radius(l) as f32;
        }
        // ALL_BUILDINGS is priority order; store by declaration order (bidx).
        let mut kinds = ALL_BUILDINGS;
        kinds.sort_by_key(|k| k.bidx());
        EconParams {
            base_rate: BASE_RATE,
            level_mult: LEVEL_MULT,
            upgrade_cost_mult: UPGRADE_COST_MULT,
            worker_mult: WORKER_MULT,
            housing_cap: HOUSING_CAP,
            city_hall_cost: CITY_HALL_COST,
            city_hall_pop_req: CITY_HALL_POP_REQ,
            city_radius: radius,
            land_near_only: LAND_NEAR_ONLY,
            land_in_source: LAND_IN_SOURCE,
            workforce_share: WORKFORCE_SHARE,
            per_civilian: PER_CIVILIAN,
            tax_per_civilian: TAX_PER_CIVILIAN,
            migration_base: MIGRATION_BASE,
            migration_per_pop: MIGRATION_PER_POP,
            culture_bonus_per_level: CULTURE_BONUS_PER_LEVEL,
            starvation_rate: STARVATION_RATE,
            start_stock: [1500.0, 500.0, 500.0, 500.0, 200.0],
            start_pop: 1000.0,
            buildings: kinds
                .iter()
                .map(|&k| {
                    let s = spec(k);
                    BuildingParams { workers_per_level: s.workers_per_level as f32, build_cost: s.build_cost, upkeep_per_level: s.upkeep_per_level }
                })
                .collect(),
        }
    }
}

pub const PARAMS_FILE: &str = "economy_params.ini";

impl EconParams {
    /// Visit every editable value: (group, key, value). Unused level-0 slots are skipped.
    pub fn visit(&mut self, f: &mut dyn FnMut(&str, String, &mut f32)) {
        let lv = |f: &mut dyn FnMut(&str, String, &mut f32), g: &str, name: &str, a: &mut [f32; 5]| {
            for (l, v) in a.iter_mut().enumerate().skip(1) {
                f(g, format!("{name}.l{l}"), v);
            }
        };
        let st = |f: &mut dyn FnMut(&str, String, &mut f32), g: &str, name: &str, a: &mut Stock| {
            for (i, v) in a.iter_mut().enumerate() {
                f(g, format!("{name}.{}", RESOURCE_KEYS[i]), v);
            }
        };
        let g = "Production";
        st(f, g, "base_rate", &mut self.base_rate);
        lv(f, g, "level_mult", &mut self.level_mult);
        lv(f, g, "upgrade_cost_mult", &mut self.upgrade_cost_mult);
        lv(f, g, "worker_mult", &mut self.worker_mult);
        let g = "Land modifiers";
        for (i, v) in self.land_near_only.iter_mut().enumerate() {
            f(g, format!("land_near_only.n{i}"), v);
        }
        for (i, v) in self.land_in_source.iter_mut().enumerate() {
            f(g, format!("land_in_source.n{i}"), v);
        }
        let g = "Population";
        lv(f, g, "housing_cap", &mut self.housing_cap);
        f(g, "workforce_share".into(), &mut self.workforce_share);
        st(f, g, "per_civilian", &mut self.per_civilian);
        f(g, "tax_per_civilian".into(), &mut self.tax_per_civilian);
        f(g, "migration_base".into(), &mut self.migration_base);
        f(g, "migration_per_pop".into(), &mut self.migration_per_pop);
        f(g, "culture_bonus_per_level".into(), &mut self.culture_bonus_per_level);
        f(g, "starvation_rate".into(), &mut self.starvation_rate);
        let g = "City Hall";
        for l in 2..=MAX_LEVEL as usize {
            st(f, g, &format!("city_hall_cost.l{l}"), &mut self.city_hall_cost[l]);
        }
        lv(f, g, "city_hall_pop_req", &mut self.city_hall_pop_req);
        lv(f, g, "city_radius", &mut self.city_radius);
        let g = "Starting state";
        st(f, g, "start_stock", &mut self.start_stock);
        f(g, "start_pop".into(), &mut self.start_pop);
        for (i, b) in self.buildings.iter_mut().enumerate() {
            let k = ALL_BUILDINGS.iter().copied().find(|k| k.bidx() == i).unwrap();
            let g = spec(k).name;
            let key = k.key();
            f(g, format!("{key}.workers_per_level"), &mut b.workers_per_level);
            st(f, g, &format!("{key}.build_cost"), &mut b.build_cost);
            st(f, g, &format!("{key}.upkeep_per_level"), &mut b.upkeep_per_level);
        }
    }

    /// (group, key, value) for every editable value.
    pub fn entries(&self) -> Vec<(String, String, f32)> {
        let mut c = self.clone();
        let mut v = vec![];
        c.visit(&mut |g, k, x| v.push((g.to_string(), k, *x)));
        v
    }

    pub fn get(&self, key: &str) -> Option<f32> {
        self.entries().into_iter().find(|e| e.1 == key).map(|e| e.2)
    }

    /// Set one value. Values must be finite and >= 0.
    pub fn set(&mut self, key: &str, value: f32) -> Result<(), String> {
        if !value.is_finite() || value < 0.0 {
            return Err(format!("{key}: must be a number >= 0"));
        }
        let mut found = false;
        self.visit(&mut |_, k, x| {
            if k == key {
                *x = value;
                found = true;
            }
        });
        if found { Ok(()) } else { Err(format!("unknown key {key}")) }
    }

    pub fn to_ini(&self) -> String {
        let mut s = String::from("# The Age of Colonials economy parameters (edit in game: [Variables])\n");
        let mut group = String::new();
        for (g, k, v) in self.entries() {
            if g != group {
                s.push_str(&format!("\n# {g}\n"));
                group = g;
            }
            s.push_str(&format!("{k} = {v}\n"));
        }
        s
    }

    /// Defaults overridden by any valid `key = value` lines.
    pub fn from_ini(text: &str) -> Self {
        let mut p = EconParams::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                if let Ok(v) = v.trim().parse::<f32>() {
                    let _ = p.set(k.trim(), v);
                }
            }
        }
        p
    }

    pub fn load() -> Self {
        std::fs::read_to_string(PARAMS_FILE).map(|t| Self::from_ini(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Err(e) = std::fs::write(PARAMS_FILE, self.to_ini()) {
            eprintln!("could not save {PARAMS_FILE}: {e}");
        }
    }

    pub fn bp(&self, k: BuildingKind) -> &BuildingParams {
        &self.buildings[k.bidx()]
    }

    pub fn land_modifier(&self, r: Resource, own: Land, neighbours: &[Land]) -> f32 {
        if r == Resource::Goods {
            return 1.0;
        }
        let src = source_lands(r);
        let n = neighbours.iter().filter(|l| src.contains(l)).count().min(MAX_COUNTED_NEIGHBOURS);
        let base = if src.contains(&own) { self.land_in_source[n] } else { self.land_near_only[n] };
        base * own_tile_factor(r, own)
    }

    /// Same rules as `can_build_on`, with this parameter set's land tables.
    pub fn can_build_on(&self, k: BuildingKind, own: Land, neighbours: &[Land]) -> bool {
        if matches!(own, Land::Ocean | Land::Coast) {
            return false;
        }
        match k {
            BuildingKind::Port => neighbours.iter().any(|l| matches!(l, Land::Ocean | Land::Coast)),
            _ => match spec(k).produces {
                Some(r) => self.land_modifier(r, own, neighbours) > 0.0,
                None => true,
            },
        }
    }

    pub fn cost_to_level(&self, k: BuildingKind, to: u8) -> Stock {
        let to = to.min(MAX_LEVEL) as usize;
        if k == BuildingKind::CityHall {
            return self.city_hall_cost[to];
        }
        let m = self.upgrade_cost_mult[to];
        let mut c = self.bp(k).build_cost;
        for v in c.iter_mut() {
            *v *= m;
        }
        c
    }

    pub fn workers_needed(&self, k: BuildingKind, level: u8) -> f32 {
        (self.bp(k).workers_per_level * self.worker_mult[level.min(MAX_LEVEL) as usize]).round()
    }

    pub fn output(&self, k: BuildingKind, level: u8, land_mod: f32, staffing: f32) -> Option<(Resource, f32)> {
        let r = spec(k).produces?;
        let lm = if r == Resource::Goods { 1.0 } else { land_mod };
        Some((r, self.base_rate[r.idx()] * self.level_mult[level.min(MAX_LEVEL) as usize] * lm * staffing))
    }

    pub fn radius(&self, ch_level: u8) -> i32 {
        self.city_radius[ch_level.clamp(1, MAX_LEVEL) as usize].round() as i32
    }

    pub fn migration(&self, pop: f32, capacity: f32, culture_levels: u32, food_stock: f32) -> f32 {
        if food_stock <= 0.0 {
            return -pop * self.starvation_rate;
        }
        let free = (capacity - pop).max(0.0);
        let rate = (self.migration_base + self.migration_per_pop * pop) * (1.0 + self.culture_bonus_per_level * culture_levels as f32);
        rate.min(free)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use Land::*;

    const NAMES: [&str; 5] = ["wood", "metal", "gold", "food", "goods"];

    #[test]
    fn user_wood_example() {
        let r = Resource::Wood;
        assert_eq!(land_modifier(r, Grassland, &[Forest]), 0.3);
        assert_eq!(land_modifier(r, Grassland, &[Forest, Forest]), 0.4);
        assert_eq!(land_modifier(r, Grassland, &[Forest; 8]), 0.5);
        assert_eq!(land_modifier(r, Forest, &[]), 1.0);
        assert_eq!(land_modifier(r, Forest, &[Forest]), 1.3);
        assert_eq!(land_modifier(r, Forest, &[Forest; 5]), 1.5);
        assert_eq!(land_modifier(r, Grassland, &[Grassland]), 0.0);
    }

    #[test]
    fn other_resources_and_placement() {
        assert_eq!(land_modifier(Resource::Metal, Hills, &[Mountain, Mountain]), 1.4);
        assert_eq!(land_modifier(Resource::Food, Desert, &[River, River]), 0.2);
        assert_eq!(land_modifier(Resource::Goods, Arctic, &[]), 1.0);
        assert!(!can_build_on(BuildingKind::Mill, Grassland, &[Grassland]));
        assert!(can_build_on(BuildingKind::Port, Grassland, &[Coast]));
        assert!(!can_build_on(BuildingKind::Housing, Coast, &[]));
        let f = |x: i32, y: i32| if (x, y) == (0, 0) || y == -1 { Some(Forest) } else { Some(Grassland) };
        assert_eq!(land_modifier_at(Resource::Wood, 0, 0, f), 1.5);
    }

    #[test]
    fn level_rules() {
        assert!(can_upgrade(BuildingKind::Mill, 1, 2));
        assert!(!can_upgrade(BuildingKind::Mill, 2, 2));
        assert!(!can_upgrade(BuildingKind::CityHall, 4, 4));
        for l in 2..=4u8 {
            assert!(payback_ticks(BuildingKind::Mill, l, &LEVEL_MULT) > payback_ticks(BuildingKind::Mill, l - 1, &LEVEL_MULT));
        }
        assert!(payback_ticks(BuildingKind::Mill, 4, &USER_LEVEL_MULT) < payback_ticks(BuildingKind::Mill, 1, &USER_LEVEL_MULT));
    }

    #[test]
    fn army_rules() {
        let b = STANDARD_BATTALION;
        assert_eq!(b.slots(), 36);
        assert_eq!(b.figures(), 31);
        assert_eq!(Army::battalions(4).drafted(), 1240.0);
        assert_eq!(battalion_slot_cap(0), 36);
        assert_eq!(battalion_slot_cap(4), 60);
        assert_eq!(battalion_slot_cap(9), 60);
    }

    #[test]
    fn anchor_equilibrium() {
        let s = standard_city(4);
        let l = s.ledger(false);
        for i in 0..5 {
            if i == 2 {
                continue;
            }
            assert!(l.net[i] >= 0.0, "{} net {}", NAMES[i], l.net[i]);
            let total = l.consumption[i] + l.building_upkeep[i] + l.army_upkeep[i];
            assert!(l.net[i] <= 0.2 * total + 1.0, "{} surplus too large: {} of {}", NAMES[i], l.net[i], total);
        }
        assert!(l.workers_needed <= l.workforce, "understaffed {} > {}", l.workers_needed, l.workforce);
        // decision N1: no tax, no gold upkeep; gold = mines only, all of it an investment surplus
        assert_eq!(l.consumption[2] + l.building_upkeep[2] + l.army_upkeep[2], 0.0, "no gold drain");
        let target = gold_invest_target(s.pop);
        let per_mine = output(BuildingKind::GoldMine, 4, TYPICAL_LAND_MOD, 1.0, 0.0).unwrap().1;
        assert!(l.net[2] >= target && l.net[2] < target + per_mine, "gold surplus {} vs target {}", l.net[2], target);
        assert_eq!(count_of(&s.counts, BuildingKind::Housing), 20);
    }

    #[test]
    fn all_levels_balanced() {
        for lv in 1..=4u8 {
            let s = standard_city(lv);
            let l = s.ledger(false);
            assert!(l.net.iter().all(|&n| n >= 0.0));
            assert!(l.workers_needed <= l.workforce, "L{} understaffed", lv);
        }
        for lv in 2..=4u8 {
            assert!(city_radius(lv) >= city_radius(lv - 1));
        }
    }

    #[test]
    fn print_report() {
        for lv in 1..=4u8 {
            let s = standard_city(lv);
            let l = s.ledger(false);
            let w = s.ledger(true);
            println!("=== L{} pop {} battalions {} figures {} drafted {}", lv, s.pop, BATTALIONS[lv as usize], s.army.figures(), s.army.drafted());
            println!("counts {:?}", s.counts);
            let tiles = s.tiles();
            let area = required_area(tiles);
            println!("tiles {} area {:.1} side {:.2} radius {} -> square {}", tiles, area, area.sqrt(), radius_for_area(area), (2 * radius_for_area(area) + 1).pow(2));
            println!("workers {} / workforce {:.0}", l.workers_needed, l.workforce);
            for i in 0..5 {
                println!(
                    "  {:<5} prod {:>7.1} civ {:>7.1} bld {:>6.1} army {:>5.1} | net peace {:>6.1} war {:>6.1}",
                    NAMES[i], l.production[i], l.consumption[i], l.building_upkeep[i], l.army_upkeep[i], l.net[i], w.net[i]
                );
            }
            println!("  army gold share {:.1}%", 100.0 * l.army_upkeep[2] / l.production[2]);
        }
        let b = Army::battalions(1);
        println!("battalion recruit cost {:?} upkeep {:?}", b.recruit_cost(), b.upkeep(false));
        // Specialised military city: anchor buildings, 12 battalions.
        let s = standard_city(4);
        let mil = ledger(&expand(&s.counts, 4), 20000.0, &Army::battalions(12), TYPICAL_LAND_MOD, false);
        println!("military city (12 bn) peace net {:?} workers {} / {:.0}", mil.net, mil.workers_needed, mil.workforce);
        for k in PRODUCERS {
            let row: Vec<String> = (1..=4u8).map(|l| format!("{:.0}|{:.1}", payback_ticks(k, l, &LEVEL_MULT), payback_ticks(k, l, &USER_LEVEL_MULT))).collect();
            println!("payback {:<11} {}", spec(k).name, row.join("  "));
        }
    }

    #[test]
    fn simulation_reaches_anchor() {
        let r = simulate(30_000);
        let c = &r.city;
        println!("CH reached {:?}, anchor at {:?}", r.ch_reached, r.anchor_reached);
        println!("pop {:.0} cap {:.0} army {:?} stock {:?}", c.pop, c.capacity(), c.army, c.stock);
        println!("buildings {:?}", c.buildings);
        let p = c.ledger(false);
        println!("sim city (incl. growth extras) peace net {:?}", p.net);
        // Anchor = standard set (extras demolished), treasury = what the sim saved up.
        let s = standard_city(4);
        let sp = s.ledger(false);
        let sw = s.ledger(true);
        println!("standard anchor peace net {:?}", sp.net);
        println!("standard anchor war   net {:?}", sw.net);
        println!(
            "war survival on sim stock: gold {:?} ticks, food {:?} ticks",
            ticks_until_empty(c.stock[2], sw.net[2]),
            ticks_until_empty(c.stock[3], sw.net[3])
        );
        assert!(r.anchor_reached.is_some(), "anchor not reached");
        assert!(p.net.iter().all(|&n| n >= 0.0));
        assert!(sw.net[3] < 0.0, "war should run a food deficit");
        assert!((sw.net[2] - sp.net[2]).abs() < 1e-3, "war costs no gold (decision N1)");
    }

    #[test]
    fn food_only_survival_and_shortage() {
        // no gold drain from population or soldiers
        let mut c = SimCity::new();
        c.auto_recruit = false;
        c.army = Army::battalions(2);
        c.pop = 5000.0;
        let l = c.ledger(true);
        assert_eq!(l.consumption[2] + l.army_upkeep[2] + l.building_upkeep[2], 0.0);
        assert!(l.army_upkeep[3] > 0.0, "soldiers eat");
        // degradation order: luxury, commerce, gold, metal, mill; farms never stop
        assert_eq!(degrade_rank(BuildingKind::Culture), 1);
        assert_eq!(degrade_rank(BuildingKind::Tavern), 1);
        assert_eq!(degrade_rank(BuildingKind::Commerce), 2);
        assert_eq!(degrade_rank(BuildingKind::GoldMine), 3);
        assert_eq!(degrade_rank(BuildingKind::MetalMine), 4);
        assert_eq!(degrade_rank(BuildingKind::Mill), 5);
        assert_eq!(degrade_rank(BuildingKind::Farm), 0);
        let b = vec![(BuildingKind::Farm, 2), (BuildingKind::Commerce, 2), (BuildingKind::GoldMine, 2), (BuildingKind::Mill, 2)];
        let full = ledger_degraded(&b, 5000.0, &Army::default(), 1.3, false, 0);
        let d2 = ledger_degraded(&b, 5000.0, &Army::default(), 1.3, false, 2);
        let d5 = ledger_degraded(&b, 5000.0, &Army::default(), 1.3, false, 5);
        assert!(full.production[4] > 0.0 && d2.production[4] == 0.0, "commerce stops at stage 2");
        assert!(d2.production[2] > 0.0 && d5.production[2] == 0.0, "gold mine stops at stage 3");
        assert_eq!(d5.production[0], 0.0);
        assert_eq!(d5.production[3], full.production[3], "farms keep working");
        // a starving city: sectors stop one by one and the population slowly declines
        let mut s = SimCity::new();
        s.auto_recruit = false;
        s.stock[3] = 0.0;
        s.buildings.retain(|b| b.0 != BuildingKind::Farm);
        let pop0 = s.pop;
        let mut stages = vec![];
        for _ in 0..(DEGRADE_DAYS * 6) {
            s.tick_economy();
            stages.push(s.degraded);
        }
        assert!(stages.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 1), "one sector at a time");
        assert_eq!(s.degraded as usize, DEGRADE_ORDER.len());
        assert_eq!(stages[DEGRADE_DAYS as usize - 2], 0);
        assert_eq!(stages[DEGRADE_DAYS as usize - 1], 1);
        let lost = 1.0 - s.pop / pop0;
        assert!(lost > 0.05 && lost < 0.15, "slow decline: {lost}");
        // recovery: food returns, sectors restart one by one, population grows again
        s.buildings.push((BuildingKind::Farm, 1));
        s.buildings.push((BuildingKind::Farm, 1));
        s.stock[3] = 5000.0;
        let p1 = s.pop;
        for _ in 0..(RECOVER_DAYS * DEGRADE_ORDER.len() as u32) {
            s.tick_economy();
        }
        assert_eq!(s.degraded, 0, "recovered");
        assert!(s.pop > p1, "population grows again");
    }

    #[test]
    fn params_roundtrip() {
        let d = EconParams::default();
        assert_eq!(d.bp(BuildingKind::Mill).build_cost, spec(BuildingKind::Mill).build_cost);
        assert_eq!(d.cost_to_level(BuildingKind::Farm, 3), cost_to_level(BuildingKind::Farm, 3));
        let mut p = d.clone();
        p.set("farm.build_cost.wood", 123.0).unwrap();
        p.set("level_mult.l2", 2.5).unwrap();
        assert!(p.set("nope", 1.0).is_err());
        assert!(p.set("level_mult.l2", -1.0).is_err());
        let q = EconParams::from_ini(&p.to_ini());
        assert_eq!(p, q);
        assert_eq!(q.get("farm.build_cost.wood"), Some(123.0));
    }
}
