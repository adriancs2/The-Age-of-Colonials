//! Map units: battalions (general + tooth + tail + embedded explorers) and lone explorer groups.

use super::map::Tile;
use super::params::EngineParams;
use super::sim;

pub type UnitId = u32;
pub type SideId = usize;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum FigKind {
    General,
    Infantry,
    Cavalry,
    Artillery,
}

impl FigKind {
    pub fn slots(self) -> u32 {
        match self {
            FigKind::Infantry => 1,
            FigKind::Cavalry | FigKind::Artillery => 2,
            FigKind::General => 0,
        }
    }
    pub fn sim_kind(self) -> sim::Kind {
        match self {
            FigKind::Cavalry => sim::Kind::Cavalry,
            FigKind::Artillery => sim::Kind::Artillery,
            _ => sim::Kind::Infantry,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Figure {
    pub kind: FigKind,
    pub level: u8,
    pub hp: i32,
    pub max_hp: i32,
    /// First-line ammunition (pouch or limber), in charges.
    pub ammo: i32,
    /// Haversack rations (tooth only).
    pub haversack: i32,
    /// Unique figure id within a world (0 = untagged).
    pub tag: u32,
    /// Experience counters: enemy figures destroyed, and HP of damage taken and survived.
    pub kills: u32,
    pub hurt: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stance {
    Engage,
    Hold,
    Avoid,
    Ignore,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RetreatAt {
    Never,
    Light,
    Moderate,
    Heavy,
}

impl RetreatAt {
    pub fn fraction(self, p: &EngineParams) -> f32 {
        match self {
            RetreatAt::Never => 2.0,
            RetreatAt::Light => p.retreat_light / 100.0,
            RetreatAt::Moderate => p.retreat_moderate / 100.0,
            RetreatAt::Heavy => p.retreat_heavy / 100.0,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum OrderKind {
    Move { path: Vec<Tile> },
    MoveAndHold { path: Vec<Tile>, hold_days: Option<u32> },
    Hold,
    Garrison { city: usize },
    Patrol { waypoints: Vec<Tile>, next: usize },
    Intercept { target: UnitId, max_days: u32 },
    Retreat { to: Tile },
    Explore { center: Tile, radius: i32 },
    /// Battalion: detach `n` embedded explorers as a lone group that explores around `center`.
    DetachExplorers { n: u32, center: Tile, radius: i32 },
    /// Lone explorers: walk to the battalion and re-embed on its tile.
    Rejoin { battalion: UnitId },
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Order {
    pub kind: OrderKind,
    pub stance: Stance,
    pub retreat: RetreatAt,
    pub issued_turn: u32,
}

impl Order {
    pub fn new(kind: OrderKind, stance: Stance, retreat: RetreatAt) -> Order {
        Order { kind, stance, retreat, issued_turn: 0 }
    }
    pub fn hold() -> Order {
        Order::new(OrderKind::Hold, Stance::Hold, RetreatAt::Moderate)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct BatStats {
    pub days_away: u32,
    pub longest_sortie: u32,
    pub sorties: u32,
    pub battles: u32,
    pub starving_days: u32,
    pub deserted: u32,
    pub heal_started: Option<u32>,
    pub heal_days: Vec<u32>,
    /// (day, wagon food R, reserve C) for the first sortie.
    pub curve: Vec<(u32, i32, i32)>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Battalion {
    pub id: UnitId,
    pub side: SideId,
    pub home: usize,
    pub name: String,
    pub tile: Tile,
    /// Movement points accumulated towards the next tile.
    pub mp: f32,
    pub figures: Vec<Figure>,
    /// Current planned route (tiles still to enter).
    pub route: Vec<Tile>,
    pub tail: u32,
    /// Explorers embedded in the battalion (radar): travel, eat and detect with it.
    pub explorers: u32,
    /// Wagon food (R) and wagon powder reserve (C).
    pub food: i32,
    pub powder: i32,
    pub starve: u32,
    pub order: Order,
    pub moved_today: bool,
    #[serde(default)]
    pub turn_tiles_moved: u32,
    pub held_days: u32,
    pub mobilised: bool,
    /// Wagons (tail figures) to raise when the battalion leaves a city; None = the default.
    /// Set by the player in the battalion editor ("packing").
    #[serde(default)]
    pub pack_tail: Option<u32>,
    pub routed_day: Option<u32>,
    pub stats: BatStats,
    /// The commanding general (his combat figure is the `General` figure in `figures`).
    pub general: GeneralInfo,
}

impl Battalion {
    /// Soldier slots used (infantry 1, cavalry 2, artillery 2; general, tail and explorers excluded).
    pub fn slots_used(&self) -> u32 {
        self.figures.iter().map(|f| f.kind.slots()).sum()
    }
    pub fn has_general(&self) -> bool {
        self.figures.iter().any(|f| f.kind == FigKind::General)
    }
    pub fn count(&self, k: FigKind) -> u32 {
        self.figures.iter().filter(|f| f.kind == k).count() as u32
    }
    pub fn tooth(&self) -> u32 {
        self.figures.len() as u32
    }
    pub fn hp(&self) -> i32 {
        self.figures.iter().map(|f| f.hp).sum()
    }
    pub fn max_hp(&self) -> i32 {
        self.figures.iter().map(|f| f.max_hp).sum()
    }
    pub fn hp_frac(&self) -> f32 {
        self.hp() as f32 / self.max_hp().max(1) as f32
    }
    /// Combat strength estimate: HP-weighted offense (used by AI and intel).
    pub fn strength(&self) -> f32 {
        self.figures
            .iter()
            .map(|f| {
                let w = match f.kind {
                    FigKind::Cavalry => 1.6,
                    FigKind::Artillery => 1.5,
                    _ => 1.0,
                };
                w * f.hp as f32 / f.max_hp.max(1) as f32
            })
            .sum()
    }
    pub fn first_line_cap(f: &Figure, p: &EngineParams) -> i32 {
        match f.kind {
            FigKind::Infantry => p.pouch_inf as i32,
            FigKind::Cavalry => p.pouch_cav as i32,
            FigKind::Artillery => p.limber_art as i32,
            FigKind::General => 0,
        }
    }
    /// Out of powder: reserve empty and average first line below 25%.
    pub fn out_of_powder(&self, p: &EngineParams) -> bool {
        let (have, cap) = self.figures.iter().fold((0, 0), |a, f| (a.0 + f.ammo, a.1 + Self::first_line_cap(f, p)));
        self.powder <= 0 && cap > 0 && (have as f32) < 0.25 * cap as f32
    }
}

/// Standard figure stats from the battle simulator parameters.
pub fn make_figure(kind: FigKind, level: u8, sp: &sim::Params, p: &EngineParams) -> Figure {
    let key = match kind {
        FigKind::Cavalry => "cav",
        FigKind::Artillery => "art",
        _ => "inf",
    };
    let _ = key;
    let hp = fig_stats(kind, level, sp).0.max(1);
    let mut f = Figure { kind, level, hp, max_hp: hp, ammo: 0, haversack: 0, tag: 0, kills: 0, hurt: 0 };
    f.ammo = Battalion::first_line_cap(&f, p);
    f.haversack = (daily_ration(kind, true, p) * p.haversack_days) as i32;
    f
}

/// Highest soldier level (L5-L7 only through experience).
pub const MAX_FIG_LEVEL: u8 = 7;

/// L5-L7 stats (hp, offense, defense) per arm, extending the BATTLE_BALANCE.md L1-L4 progression.
pub const EXT_STATS: [[(i32, i32, i32); 3]; 3] = [
    // infantry: L4 7/4/1 ->
    [(8, 4, 2), (9, 5, 2), (10, 5, 3)],
    // cavalry: L4 11/7/1 ->
    [(12, 7, 2), (13, 8, 2), (15, 8, 3)],
    // artillery: L4 6/8/0 ->
    [(7, 8, 1), (8, 9, 1), (9, 10, 1)],
];

/// (hp, offense, defense) of a figure of `kind` at `level` (1..=7). Generals fight as infantry.
pub fn fig_stats(kind: FigKind, level: u8, sp: &sim::Params) -> (i32, i32, i32) {
    let l = level.clamp(1, MAX_FIG_LEVEL);
    let (key, row) = match kind {
        FigKind::Cavalry => ("cav", 1),
        FigKind::Artillery => ("art", 2),
        _ => ("inf", 0),
    };
    if l <= 4 {
        (sp.i(&format!("{key}_lv{l}_hp")), sp.i(&format!("{key}_lv{l}_off")), sp.i(&format!("{key}_lv{l}_def")))
    } else {
        EXT_STATS[row][(l - 5) as usize]
    }
}

/// Experience thresholds (kills, hurt in infantry HP scale) to reach `level` (2..=7).
pub fn xp_threshold(level: u8, p: &EngineParams) -> (u32, u32) {
    let (k, h) = match level {
        2 => (p.xp_kills_l2, p.xp_hurt_l2),
        3 => (p.xp_kills_l3, p.xp_hurt_l3),
        4 => (p.xp_kills_l4, p.xp_hurt_l4),
        5 => (p.xp_kills_l5, p.xp_hurt_l5),
        6 => (p.xp_kills_l6, p.xp_hurt_l6),
        _ => (p.xp_kills_l7, p.xp_hurt_l7),
    };
    (k as u32, h as u32)
}

/// Apply experience level-ups (one or more levels) to a figure. Returns levels gained.
/// Hurt thresholds scale with the arm's L1 HP relative to infantry (cavalry 6/4, artillery 3/4).
pub fn apply_experience(f: &mut Figure, sp: &sim::Params, p: &EngineParams) -> u8 {
    if f.kind == FigKind::General {
        return 0;
    }
    let scale = fig_stats(f.kind, 1, sp).0 as f32 / fig_stats(FigKind::Infantry, 1, sp).0.max(1) as f32;
    let mut gained = 0;
    while f.level < MAX_FIG_LEVEL {
        let (k, h) = xp_threshold(f.level + 1, p);
        if f.kills >= k && f.hurt as f32 >= h as f32 * scale {
            let old = fig_stats(f.kind, f.level, sp).0;
            f.level += 1;
            let new = fig_stats(f.kind, f.level, sp).0;
            let delta = ((new - old) as f32 * f.max_hp as f32 / old.max(1) as f32).round() as i32;
            f.max_hp += delta.max(0);
            f.hp += delta.max(0);
            gained += 1;
        } else {
            break;
        }
    }
    gained
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenUpgrade {
    /// Battalion march distance per day.
    Travel,
    /// Battle leadership pool (moves per turn).
    Leadership,
    /// Soldier slots he can command.
    Command,
    /// Maximum travel distance from supporting friendly city.
    Range,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct GeneralInfo {
    pub name: String,
    pub level: u8,
    /// Arm he was promoted from (booster for that arm); General = academy / scenario officer.
    pub origin: FigKind,
    pub xp: u32,
    pub xp_total: u32,
    /// Upgrades bought: [travel, leadership, command].
    pub upg: [u8; 3],
    pub emergency: bool,
    /// XP earned towards the next level (decision N3: levels by experience, not spent).
    pub lvl_xp: u32,
    /// City whose Fort trains him this turn (decision N3: +1 level per turn of Fort training).
    pub fort_training: Option<usize>,
    /// Travel distance range upgrades bought with General XP.
    #[serde(default)]
    pub travel_range_level: u32,
}

impl GeneralInfo {
    pub fn new(name: String, level: u8, origin: FigKind) -> Self {
        GeneralInfo { name, level: level.clamp(1, MAX_FIG_LEVEL), origin, xp: 0, xp_total: 0, upg: [0; 3], emergency: false, lvl_xp: 0, fort_training: None, travel_range_level: 0 }
    }
    /// XP needed to rise from the current level by experience (`gen_level_xp` x level).
    pub fn level_xp_need(&self, p: &EngineParams) -> u32 {
        (p.gen_level_xp * self.level as f32) as u32
    }
    /// Apply experience level-ups (up to L7). Returns levels gained.
    pub fn level_up_by_xp(&mut self, p: &EngineParams) -> u8 {
        let mut n = 0;
        while self.level < MAX_FIG_LEVEL && self.lvl_xp >= self.level_xp_need(p) {
            self.lvl_xp -= self.level_xp_need(p);
            self.level += 1;
            n += 1;
        }
        n
    }
    /// Current upgrade level for a given upgrade track.
    pub fn upgrade_level(&self, u: GenUpgrade) -> u32 {
        match u {
            GenUpgrade::Travel => self.upg[0] as u32,
            GenUpgrade::Leadership => self.upg[1] as u32,
            GenUpgrade::Command => self.upg[2] as u32,
            GenUpgrade::Range => self.travel_range_level,
        }
    }
    /// Max soldier slots: 36 at L4, +/- 6 per level, + 4 per Command upgrade.
    pub fn slot_cap(&self, p: &EngineParams) -> u32 {
        (p.gen_slots_l4 + p.gen_slots_per_level * (self.level as f32 - 4.0) + p.gen_slots_per_upg * self.upg[2] as f32).max(6.0) as u32
    }
    /// Battle leadership of his battalion (before nation and morale modifiers).
    pub fn leadership(&self, p: &EngineParams) -> f32 {
        (p.battle_leadership + p.gen_lead_per_level * (self.level as f32 - 4.0) + p.gen_lead_per_upg * self.upg[1] as f32).max(3.0)
    }
    /// March speed multiplier from Travel upgrades.
    pub fn travel_mult(&self, p: &EngineParams) -> f32 {
        1.0 + p.gen_travel_per_upg * self.upg[0] as f32
    }
    /// Extra travel distance range (tiles) from General Range XP upgrades.
    pub fn travel_range_bonus(&self, p: &EngineParams) -> u32 {
        (self.travel_range_level as f32 * p.travel_range_per_xp_upgrade).max(0.0) as u32
    }
    pub fn upgrade_cost(&self, u: GenUpgrade, p: &EngineParams) -> Option<u32> {
        let n = self.upgrade_level(u);
        if n as f32 >= p.gen_upg_max {
            None
        } else {
            let base = match u {
                GenUpgrade::Range => p.general_xp_range_cost,
                _ => p.gen_upg_cost,
            };
            Some((base * (n as f32 + 1.0)) as u32)
        }
    }
    /// Spend XP on an upgrade. Err when maxed or not enough XP.
    pub fn upgrade(&mut self, u: GenUpgrade, p: &EngineParams) -> Result<(), String> {
        let c = self.upgrade_cost(u, p).ok_or("upgrade track at maximum")?;
        if self.xp < c {
            return Err(format!("needs {c} XP, has {}", self.xp));
        }
        self.xp -= c;
        match u {
            GenUpgrade::Travel => self.upg[0] += 1,
            GenUpgrade::Leadership => self.upg[1] += 1,
            GenUpgrade::Command => self.upg[2] += 1,
            GenUpgrade::Range => self.travel_range_level += 1,
        }
        Ok(())
    }
    /// Spend XP on a travel distance range upgrade.
    pub fn upgrade_travel_range(&mut self, p: &EngineParams) -> Result<(), String> {
        self.upgrade(GenUpgrade::Range, p)
    }
    pub fn gain_xp(&mut self, x: u32) {
        self.xp += x;
        self.xp_total += x;
        self.lvl_xp += x;
    }
}

/// Rations per day for a tooth figure.
pub fn daily_ration(kind: FigKind, marching: bool, p: &EngineParams) -> f32 {
    match (kind, marching) {
        (FigKind::Cavalry, true) => p.food_per_cav_march,
        (FigKind::Cavalry, false) => p.food_per_cav_camp,
        (FigKind::Artillery, true) => p.food_per_art_march,
        (FigKind::Artillery, false) => p.food_per_art_camp,
        _ => p.food_per_soldier,
    }
}

/// Lone explorer group (detached or independent).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct ExplorerGroup {
    pub id: UnitId,
    pub side: SideId,
    pub home: usize,
    pub tile: Tile,
    pub mp: f32,
    pub n: u32,
    pub route: Vec<Tile>,
    pub food: i32,
    pub starve: u32,
    pub order: Order,
    #[serde(default)]
    pub turn_tiles_moved: u32,
}

/// Ships are not modelled yet.
// TODO(engine): ships (Sail / Blockade / Escort) on water tiles, cargo convoys by sea.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct ShipStub;
