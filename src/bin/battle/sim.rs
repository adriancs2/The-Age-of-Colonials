//! Battle rules: parameters, units, movement, combat, greedy AI. No rendering here.
use std::collections::VecDeque;
/// HashMap with a fixed hasher: iteration order is the same every run, so a seeded battle
/// replays exactly (std's default hasher is randomly keyed per process).
pub type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>>;

mod ai;
mod memory;
pub use memory::Memory;
#[allow(unused_imports)]
pub use ai::{ai_style_name, ai_style_valid, marshal_plan_name, AI_STYLES, AI_STYLE_IDS};

pub const PARAMS_FILE: &str = "battle_params.ini";

/// (key, default, help). Every rule number lives here so it can be tuned at runtime.
pub const DEFAULTS: &[(&str, f32, &str)] = &[
    ("blocks_x", 3.0, "map blocks across"),
    ("blocks_y", 9.0, "map blocks along"),
    ("block_w", 3.0, "squares per block (X)"),
    ("block_h", 2.0, "squares per block (Y)"),
    ("t1_leadership", 9.0, "T1 leadership attacks / turn"),
    ("t1_infantry", 12.0, "T1 infantry"),
    ("t1_cavalry", 6.0, "T1 cavalry"),
    ("t1_artillery", 6.0, "T1 artillery"),
    ("t1_level", 4.0, "T1 soldier level 1-4"),
    ("t1_gunpowder", 4.0, "T1 gunpowder level 1-4"),
    ("t1_powder", 600.0, "T1 total gunpowder (C): one army reserve every shot draws from, never refilled"),
    ("t1_food", 250.0, "T1 total food: every soldier eats 1 per turn; an army whose food runs out loses"),
    ("t1_ai", 1.0, "T1 controlled by AI (0/1)"),
    ("t1_ai_style", 10.0, "T1 AI script (1 Greedy, 2 Aggressor, 3 Gunline, 5 Flanker, 6 Attrition, 7 Opportunist, 10 General, 11 Marshal, 12 Rabble, 13 Swarm)"),
    ("t1_volley_attack_percentage", -1.0, "T1 AI volley % (-1 = profile default, 0-100 = override)"),
    ("t2_leadership", 9.0, "T2 leadership attacks / turn"),
    ("t2_infantry", 12.0, "T2 infantry"),
    ("t2_cavalry", 6.0, "T2 cavalry"),
    ("t2_artillery", 6.0, "T2 artillery"),
    ("t2_level", 4.0, "T2 soldier level 1-4"),
    ("t2_gunpowder", 4.0, "T2 gunpowder level 1-4"),
    ("t2_powder", 600.0, "T2 total gunpowder (C): one army reserve every shot draws from, never refilled"),
    ("t2_food", 250.0, "T2 total food: every soldier eats 1 per turn; an army whose food runs out loses"),
    ("t2_ai", 1.0, "T2 controlled by AI (0/1)"),
    ("t2_ai_style", 10.0, "T2 AI script (1 Greedy, 2 Aggressor, 3 Gunline, 5 Flanker, 6 Attrition, 7 Opportunist, 10 General, 11 Marshal, 12 Rabble, 13 Swarm)"),
    ("t2_volley_attack_percentage", -1.0, "T2 AI volley % (-1 = profile default, 0-100 = override)"),
    ("inf_lv1_hp", 4.0, "infantry L1 HP"),
    ("inf_lv1_off", 2.0, "infantry L1 offense"),
    ("inf_lv1_def", 0.0, "infantry L1 defense"),
    ("inf_lv2_hp", 5.0, "infantry L2 HP"),
    ("inf_lv2_off", 3.0, "infantry L2 offense"),
    ("inf_lv2_def", 0.0, "infantry L2 defense"),
    ("inf_lv3_hp", 6.0, "infantry L3 HP"),
    ("inf_lv3_off", 3.0, "infantry L3 offense"),
    ("inf_lv3_def", 1.0, "infantry L3 defense"),
    ("inf_lv4_hp", 7.0, "infantry L4 HP"),
    ("inf_lv4_off", 4.0, "infantry L4 offense"),
    ("inf_lv4_def", 1.0, "infantry L4 defense"),
    ("cav_lv1_hp", 6.0, "cavalry L1 HP"),
    ("cav_lv1_off", 4.0, "cavalry L1 offense"),
    ("cav_lv1_def", 0.0, "cavalry L1 defense"),
    ("cav_lv2_hp", 7.0, "cavalry L2 HP"),
    ("cav_lv2_off", 5.0, "cavalry L2 offense"),
    ("cav_lv2_def", 0.0, "cavalry L2 defense"),
    ("cav_lv3_hp", 9.0, "cavalry L3 HP"),
    ("cav_lv3_off", 6.0, "cavalry L3 offense"),
    ("cav_lv3_def", 0.0, "cavalry L3 defense"),
    ("cav_lv4_hp", 11.0, "cavalry L4 HP"),
    ("cav_lv4_off", 7.0, "cavalry L4 offense"),
    ("cav_lv4_def", 1.0, "cavalry L4 defense"),
    ("art_lv1_hp", 3.0, "artillery L1 HP"),
    ("art_lv1_off", 4.0, "artillery L1 offense"),
    ("art_lv1_def", 0.0, "artillery L1 defense"),
    ("art_lv2_hp", 4.0, "artillery L2 HP"),
    ("art_lv2_off", 5.0, "artillery L2 offense"),
    ("art_lv2_def", 0.0, "artillery L2 defense"),
    ("art_lv3_hp", 5.0, "artillery L3 HP"),
    ("art_lv3_off", 6.0, "artillery L3 offense"),
    ("art_lv3_def", 0.0, "artillery L3 defense"),
    ("art_lv4_hp", 6.0, "artillery L4 HP"),
    ("art_lv4_off", 8.0, "artillery L4 offense"),
    ("art_lv4_def", 0.0, "artillery L4 defense"),
    ("min_damage", 1.0, "minimum damage per attack"),
    ("inf_budget", 3.0, "infantry action budget"),
    ("inf_travel", 1.0, "infantry max travel (blocks)"),
    ("inf_attacks", 1.0, "infantry max attacks"),
    ("inf_range", 1.0, "infantry musket range"),
    ("inf_attack_after_move", 1.0, "inf may attack after travel"),
    ("inf_move_after_attack", 0.0, "inf may travel after attack"),
    ("cav_budget", 4.0, "cavalry action budget"),
    ("cav_travel", 2.0, "cavalry max travel (blocks)"),
    ("cav_attacks", 1.0, "cavalry max attacks"),
    ("cav_range", 1.0, "cavalry attack range"),
    ("cav_attack_after_move", 1.0, "cav may attack after travel"),
    ("cav_move_after_attack", 0.0, "cav may travel after attack"),
    ("art_budget", 1.0, "artillery action budget"),
    ("art_travel", 1.0, "artillery max travel (blocks)"),
    ("art_attacks", 1.0, "artillery max attacks"),
    ("art_min_range", 2.0, "artillery minimum range"),
    ("art_range_g1", 6.0, "artillery max range, gunpowder 1"),
    ("art_range_g2", 7.0, "artillery max range, gunpowder 2"),
    ("art_range_g3", 8.0, "artillery max range, gunpowder 3"),
    ("art_range_g4", 9.0, "artillery max range, gunpowder 4"),
    ("art_attack_after_move", 1.0, "art may attack after travel"),
    ("art_move_after_attack", 0.0, "art may travel after attack"),
    ("diagonal", 0.0, "0 = 4-way/Manhattan, 1 = 8-way/Chebyshev"),
    ("travel_costs_pool", 0.0, "1 = travel spends leadership pool, 0 = only attacks spend pool"),
    ("move_by_block", 1.0, "1 = travel block to block, 0 = by square"),
    ("range_in_blocks", 1.0, "1 = attack ranges counted in blocks"),
    ("block_attack", 1.0, "1 = attack hits the target's whole block"),
    ("overflow", 1.0, "1 = excess damage carries to next soldier"),
    ("art_splash", 0.0, "1 = artillery hits everyone in the block"),
    ("art_straight", 2.0, "artillery line of fire: 2 = forward only (own block column / lane), 1 = own column or row (also sideways), 0 = any direction"),
    ("inf_acc_min", 0.0, "infantry accuracy roll min % (<=0 = miss)"),
    ("inf_acc_max", 110.0, "infantry accuracy roll max %"),
    ("cav_acc_min", 0.0, "cavalry accuracy roll min % (<=0 = miss)"),
    ("cav_acc_max", 120.0, "cavalry accuracy roll max %"),
    ("art_acc_min", 80.0, "artillery accuracy roll min % (<=0 = miss)"),
    ("art_acc_max", 120.0, "artillery accuracy roll max %"),
    ("art_slot_spread", 1.0, "1 = guns' summed output (dmg x accuracy) lands point by point on random squares of the block; points on empty squares are lost"),
    ("acc_falloff", 5.0, "accuracy % lost per extra block of distance"),
    ("art_ranging_step", 20.0, "artillery ranging: accuracy % added per earlier turn a gun fired at the same block (0 = off)"),
    ("art_ranging_turns", 3.0, "artillery ranging: turns of fire on one block to reach full precision"),
    ("art_ranging_forget", 2.0, "artillery ranging: a block's aim is forgotten after this many turns without firing at it; moving the gun forgets all"),
    ("art_ranging_cap", 1.0, "1 = ranged roll capped at art_acc_max before distance falloff; 0 = final accuracy capped at art_acc_max after it"),
    ("volley_acc_bonus", 12.0, "volley accuracy % bonus coeff * ln(n) for n>=2"),
    ("volley_dmg_bonus", 0.25, "volley damage mult bonus coeff * ln(n) for n>=2"),
    ("volley_bonus_cap", 0.60, "max volley bonus fraction (+cap dmg, +100*cap% acc)"),
    // gunpowder consumption (same table as the engine's EngineParams powder_* / pouch_* / limber_art)
    ("use_food", 1.0, "1 = armies eat food each turn and lose when it runs out"),
    ("use_powder", 1.0, "1 = every firearm attack spends charges from the unit's pouch/limber"),
    ("powder_per_inf_attack", 1.0, "C per infantry musket attack"),
    ("powder_per_cav_attack", 1.0, "C per cavalry carbine attack"),
    ("powder_per_art_shot", 10.0, "C per artillery shot"),
    ("pouch_inf", 40.0, "C carried per infantry unit"),
    ("pouch_cav", 40.0, "C carried per cavalry unit (carbines)"),
    ("limber_art", 300.0, "C carried per gun (limber)"),
    ("bayonet_off_penalty", 1.0, "offense penalty for bayonet/sabre melee when out of powder"),
    ("volley_sound_mode", 2.0, "volley sound: 0=one (art>cav>inf), 1=all at once, 2=all staggered"),
    ("volley_sound_gap_ms", 120.0, "volley sound mode 2: delay between shots (ms)"),
    ("fog_of_war", 1.0, "fog: 1 = enemies farther than fog_range blocks are hidden (AI too)"),
    ("fog_range", 2.0, "fog: vision range in blocks from any own unit"),
    ("t1_see_enemy", 0.0, "fog: 1 = human T1 sees enemy units in the fog"),
    ("t2_see_enemy", 0.0, "fog: 1 = human T2 sees enemy units in the fog"),
    ("ai_attack_delay_ms", 1000.0, "AI: minimum gap after each attack / volley (ms); the AI also waits for its animations to finish"),
    ("ai_move_delay_ms", 500.0, "AI: minimum gap after each move (ms); the AI also waits for running animations to finish"),
    ("direct_hits", 1.0, "1 = each infantry/cavalry hits one random soldier with full damage"),
    ("random_spread", 1.0, "1 = each damage point hits a random soldier in the block"),
    ("deploy_rows", 6.0, "max deployment depth (squares)"),
    ("max_turns", 200.0, "turn limit before a draw"),
    ("wounded_dmg_floor", 1.0, "damage x (floor + (1-floor) x health share): 1 = off, 0.5 = half-strength unit deals 75%, 0 = fully proportional"),
    ("battle_log", 0.0, "desktop: 1 = save each battle's log to battle_logs/ (date-time file name)"),
    ("place_cost", 0.0, "reserve: leadership cost to place a reserve unit in battle"),
    ("place_acts_immediately", 1.0, "reserve: 1 = a placed unit may act the same turn"),
    ("place_per_turn", 0.0, "reserve: max placements per turn (0 = unlimited)"),
    ("reserve_max_frac", 1.0, "reserve: max share of a team kept in reserve (1 = no cap)"),
    ("reserve_frac", 0.2, "reserve: share of inf+cav auto placement keeps back"),
    ("no_place_adjacent_enemy", 0.0, "reserve: 1 = no placement in/next to an enemy block"),
    ("reserve_commit_loss", 0.25, "reserve: auto reinforce commits inf/cav at this loss share"),
];

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Params {
    pub vals: Vec<f32>,
}

impl Params {
    pub fn defaults() -> Self {
        Params { vals: DEFAULTS.iter().map(|d| d.1).collect() }
    }
    pub fn index(k: &str) -> Option<usize> {
        // open-addressed FNV table built once; the first entry of a repeated key wins, as before
        const SZ: usize = 4096;
        static T: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
        let h = |k: &str| k.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let slot = |k: &str| { let v = h(k); ((v ^ (v >> 32)) as usize) & (SZ - 1) };
        let t = T.get_or_init(|| {
            let mut t = vec![u16::MAX; SZ];
            for (i, d) in DEFAULTS.iter().enumerate() {
                let mut j = slot(d.0);
                while t[j] != u16::MAX && DEFAULTS[t[j] as usize].0 != d.0 {
                    j = (j + 1) & (SZ - 1);
                }
                if t[j] == u16::MAX {
                    t[j] = i as u16;
                }
            }
            t
        });
        let mut j = slot(k);
        loop {
            let i = t[j];
            if i == u16::MAX {
                return None;
            }
            if DEFAULTS[i as usize].0 == k {
                return Some(i as usize);
            }
            j = (j + 1) & (SZ - 1);
        }
    }
    pub fn get(&self, k: &str) -> f32 {
        Self::index(k).map(|i| self.vals[i]).unwrap_or(0.0)
    }
    pub fn i(&self, k: &str) -> i32 {
        self.get(k).round() as i32
    }
    /// `get` of the concatenated `parts`, built on the stack (no allocation).
    pub fn cat(&self, parts: &[&str]) -> f32 {
        let mut buf = [0u8; 64];
        let mut n = 0;
        for s in parts {
            buf[n..n + s.len()].copy_from_slice(s.as_bytes());
            n += s.len();
        }
        std::str::from_utf8(&buf[..n]).map(|k| self.get(k)).unwrap_or(0.0)
    }
    pub fn cati(&self, parts: &[&str]) -> i32 {
        self.cat(parts).round() as i32
    }
    pub fn dig(n: i32) -> &'static str {
        ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][n.clamp(0, 9) as usize]
    }
    pub fn set(&mut self, k: &str, v: f32) -> bool {
        match Self::index(k) {
            Some(i) if v.is_finite() => {
                self.vals[i] = v;
                true
            }
            _ => false,
        }
    }
    pub fn load() -> Self {
        Self::from_text(&std::fs::read_to_string(PARAMS_FILE).unwrap_or_default())
    }
    /// Defaults overridden by every `key = value` line of a params file's text.
    pub fn from_text(s: &str) -> Self {
        let mut p = Self::defaults();
        for (k, v) in s.lines().filter_map(|l| l.split_once('=')) {
            if let Ok(v) = v.trim().parse::<f32>() {
                p.set(k.trim(), v);
            }
        }
        p
    }
    pub fn to_text(&self) -> String {
        let mut s = String::from("# The Age of Colonials - battle simulator parameters\n");
        for (i, d) in DEFAULTS.iter().enumerate() {
            s += &format!("{} = {}\n", d.0, self.vals[i]);
        }
        s
    }
    pub fn save(&self) {
        if let Err(e) = std::fs::write(PARAMS_FILE, self.to_text()) {
            eprintln!("cannot save {PARAMS_FILE}: {e}");
        }
    }
    pub fn team(&self, team: u8, k: &str) -> i32 {
        self.cati(&["t", Self::dig(team as i32), "_", k])
    }
    pub fn level(&self, team: u8) -> i32 {
        self.team(team, "level").clamp(1, 4)
    }
}

/// How a coordinated attack sounds (`volley_sound_mode`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VolleySound {
    /// One sound per volley, the heaviest arm present: artillery > cavalry > infantry.
    One,
    /// One sound per attacking unit, all mixed at the same instant.
    AllAtOnce,
    /// One sound per attacking unit, started `volley_sound_gap_ms` apart, overlapping.
    Staggered,
}

impl VolleySound {
    pub fn from_params(p: &Params) -> Self {
        match p.i("volley_sound_mode") {
            0 => VolleySound::One,
            1 => VolleySound::AllAtOnce,
            _ => VolleySound::Staggered,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Infantry,
    Cavalry,
    Artillery,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Infantry => "inf",
            Kind::Cavalry => "cav",
            Kind::Artillery => "art",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Infantry => "infantry",
            Kind::Cavalry => "cavalry",
            Kind::Artillery => "artillery",
        }
    }
    /// Squares occupied along Y.
    pub fn len(self) -> i32 {
        if self == Kind::Infantry {
            1
        } else {
            2
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Unit {
    pub id: u32,
    pub team: u8,
    pub kind: Kind,
    pub hp: i32,
    pub x: i32,
    pub y: i32, // top-most occupied square
    pub traveled: i32,
    pub attacks: i32,
    pub spent: i32,
    /// Per-unit modifiers (0 in tactical play; the strategic engine uses them for figure levels,
    /// general boosters, nation modifiers and the bayonet penalty).
    pub off_mod: i32,
    pub def_mod: i32,
    pub acc_mod: i32,
    /// Gunpowder charges left in the pouch / limber; -1 = unlimited (powder not tracked).
    #[serde(default = "unlimited_ammo")]
    pub ammo: i32,
}

fn unlimited_ammo() -> i32 {
    -1
}

#[derive(Clone)]
pub struct Battle {
    pub cols: i32,
    pub rows: i32,
    pub bw: i32, // squares per block (X)
    pub bh: i32, // squares per block (Y)
    pub by_block: bool,
    pub range_blocks: bool,
    pub units: Vec<Unit>,
    pub turn: u32,
    pub active: u8,
    pub pool: [i32; 2],
    pub winner: Option<u8>, // 1, 2, or 0 = draw
    /// Why the battle ended (shown in the result dialog).
    pub win_reason: String,
    /// Army gunpowder reserve per team (C); -1 = unlimited. Every unit's `ammo` mirrors it.
    pub powder: [i32; 2],
    /// Starting reserve per team, for the HUD.
    pub powder_start: [i32; 2],
    /// Army food per team; -1 = not tracked. Each soldier eats 1 at the end of its side's turn.
    pub food: [i32; 2],
    pub food_start: [i32; 2],
    /// Soldiers per food ration per team: 1 normally, 2 for the Natives (they live off the land).
    pub eat_per: [i32; 2],
    /// Each team's nation traits (see `nation_traits`).
    pub nat: [NationTraits; 2],
    /// Charges one artillery shot costs (for the out-of-powder defeat check).
    art_cost: i32,
    /// Log index when each team's reserve first fell below one gun shot.
    powder_low_at: [Option<usize>; 2],
    pub log: Vec<String>,
    /// Units held off the field (x = y = -1). Empty unless the deployment phase was used.
    pub reserve: Vec<Unit>,
    /// Pre-battle deployment phase: units may be placed in block rows 1-2 or sent back.
    pub deploying: bool,
    /// Per team: place reserves into row 1 automatically during the battle (ai_step).
    pub auto_reinforce: [bool; 2],
    /// Reserve placements made this turn, per team.
    pub placed_turn: [i32; 2],
    /// Last turn auto reinforce placed a unit, per team (it places at most one per turn).
    auto_turn: [u32; 2],
    /// Units each team started with (field + reserve), for the commit-loss check.
    start_count: [usize; 2],
    /// Marshal AI: (turn, active tactical plan kind) per team, shown on the HUD.
    pub ai_plan: [(u32, i32); 2],
    /// Marshal AI: remaining queued steps of the currently voted multi-step candidate plan.
    pub(crate) mx_queue: [Vec<ai::MxStep>; 2],
    /// Strategist (style 14) per team: what it believes about the enemy's script.
    pub(crate) st: [ai::StState; 2],
    /// Block where each team last actually saw an enemy, kept across turns of fog for the
    /// Marshal blind-fire doctrine (see `ai::ai_blind_target`).
    last_contact: [Option<(i32, i32)>; 2],
    /// Marshal master strategy per team, voted once per battle by entropy: 0 = not voted yet,
    /// 1 = screen 1 block away from the guns (a gap block in front), 2 = stay close to the guns.
    pub(crate) mx_master: [u8; 2],
    /// Rabble (style 12): each soldier's lifelong personality, (team, unit id, trait).
    pub(crate) rabble_trait: Vec<(u8, u32, u8)>,
    /// Rabble: this turn's state per soldier, (team, unit id, turn, state).
    pub(crate) rabble_mood: Vec<(u8, u32, u32, u8)>,
    /// Gunline (style 3) per team: phases, votes and bombardment state (see ai/gunline.rs).
    pub(crate) gl: [GlState; 2],
    /// Artillery ranging, per gun and target block: (gun id, block, turns fired there, last turn).
    pub(crate) ranging: Vec<(u32, (i32, i32), u8, u32)>,
    /// Fog view: a copy that holds only what one team can see; actions taken on it are
    /// recorded in `acts` so they can be replayed on the real battle.
    fogged: bool,
    acts: Vec<Act>,
    /// Per-team memory of what each side learned in the fog (see memory.rs).
    pub mem: [Memory; 2],
    /// Write per-side perspective logs (`views`); on only for the real battle in the window.
    pub record: bool,
    /// Perspective logs: what team 1 / team 2 could know.
    pub views: [Vec<String>; 2],
    view_mark: usize,
    /// The current volley is blind fire: the shooters do not see what it hit.
    blind_volley: bool,
    /// Write the AI's reasons (`[AI]` lines) to the log; on only for the real battle.
    pub explain: bool,
    /// Units the AI decided to hold this turn (Marshal's checks), cleared at end of turn.
    pub(crate) ai_hold: Vec<u32>,
}

/// Flat (hp, off, def) modifiers a nation's soldiers carry into every battle, layered on top of
/// the base per-level stats. Differentiates nations without multiplying out the whole stat
/// table; unrecognized/no nation = no modifier. A design starting point, tuned by feel rather
/// than history, free to retune once there's play experience to go on.
pub fn nation_mods(key: Option<&str>) -> (i32, i32, i32) {
    let n = nation_traits(key);
    (n.hp, n.off, n.def)
}

/// Everything a nation brings to a battle. Flat hp / off / def apply to every soldier; the rest
/// are special traits. Map-game traits (naval, leadership, travel) will join this profile later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NationTraits {
    pub hp: i32,
    pub off: i32,
    pub def: i32,
    /// Extra artillery damage, percent (guns only; before accuracy).
    pub art_dmg_pct: i32,
    /// Bayonet / saber damage without powder, percent of normal: vs infantry and cavalry, and
    /// vs gun crews. Always below 100% vs foot and horse, so firearms stay the stronger attack.
    pub melee_pct: i32,
    pub melee_art_pct: i32,
    /// Soldiers per food ration (2 = two soldiers share one).
    pub eat_per: i32,
    /// Wounded soldiers recover 1 HP every `heal_every` turns (0 = never).
    pub heal_every: u32,
}

impl NationTraits {
    pub const NONE: NationTraits = NationTraits { hp: 0, off: 0, def: 0, art_dmg_pct: 0, melee_pct: 50, melee_art_pct: 80, eat_per: 1, heal_every: 0 };
}

/// Nation profiles. A design starting point, tuned by feel rather than history; retune once
/// there's play experience (and an AI tournament with nations on) to go on.
pub fn nation_traits(key: Option<&str>) -> NationTraits {
    let n = NationTraits::NONE;
    match key.unwrap_or("") {
        "spain" => NationTraits { off: 1, def: 1, ..n },          // tercio discipline
        "portugal" => NationTraits { def: 1, ..n },               // fortified colonial garrisons
        "britain" => NationTraits { off: 1, ..n },                // volley-fire doctrine
        "france" => NationTraits { hp: 1, art_dmg_pct: 15, ..n }, // large armies, the best guns
        "dutch" => NationTraits { off: -1, def: 2, ..n },         // fortification over offense
        "denmark-norway" => NationTraits { off: 1, ..n },         // naval infantry
        // Carolean cold-steel charges
        "sweden" => NationTraits { off: 2, def: -1, melee_pct: 75, melee_art_pct: 100, ..n },
        "prussia" => NationTraits { off: 2, def: 1, ..n },        // Frederician drill
        // huge manpower, stubborn defense, massed guns, blunt infantry attack
        "russia" => NationTraits { hp: 2, off: -1, def: 2, art_dmg_pct: 10, ..n },
        // skirmishers: close-quarters fighting, live off the land, recover in the field
        "natives" => NationTraits { def: -1, melee_pct: 75, melee_art_pct: 100, eat_per: 2, heal_every: 2, ..n },
        _ => n,
    }
}

/// Gunline (style 3) state per team.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct GlState {
    /// Phase-1 salvo pattern voted by entropy: 0 = not yet, 1 = alternate rows every turn,
    /// 2 = two turns on a row, then the other row.
    pub pattern: u8,
    /// Enemy row (1 or 2) of the phase-1 salvo for the current turn, and that turn.
    pub row: u8,
    pub row_turn: u32,
    /// Phase-1 bombardment rounds fired so far (one per turn).
    pub rounds: u32,
    /// Phase 2 (advance) started.
    pub phase2: bool,
    /// Advance voted by entropy: 0 = not yet, 1 = fast, 2 = slow (one row per turn).
    pub advance: u8,
    /// Phase-2 baseline bombardment: enemy row, turns in a row on it, last turn counted.
    pub base_row: u8,
    pub base_turns: u8,
    pub base_turn: u32,
}
/// An action recorded on a fog view (see `Battle::fog_view`).
#[derive(Clone, Debug)]
pub enum Act {
    Move(u32, i32, i32),
    Volley(Vec<u32>, u32),
    Deploy(u32, i32, i32),
    BlindFire(Vec<u32>, (i32, i32)),
}

fn squares_at(kind: Kind, x: i32, y: i32) -> impl Iterator<Item = (i32, i32)> {
    (0..kind.len()).map(move |d| (x, y + d))
}

impl Battle {
    pub fn new(p: &Params) -> Self {
        let cols = (p.i("blocks_x") * p.i("block_w")).clamp(1, 60);
        let rows = (p.i("blocks_y") * p.i("block_h")).clamp(4, 120);
        let bw = p.i("block_w").max(1);
        let bh = p.i("block_h").max(1);
        let by_block = p.i("move_by_block") != 0;
        let range_blocks = p.i("range_in_blocks") != 0;
        let mut b = Battle { cols, rows, bw, bh, by_block, range_blocks, units: vec![], turn: 1, active: 1, pool: [0, 0], winner: None, win_reason: String::new(), powder: [-1; 2], powder_start: [-1; 2], food: [-1; 2], food_start: [-1; 2], eat_per: [1; 2], nat: [NationTraits::NONE; 2], art_cost: Self::powder_cost(p, Kind::Artillery), powder_low_at: [None; 2], log: vec![], reserve: vec![], deploying: false, auto_reinforce: [false; 2], placed_turn: [0; 2], auto_turn: [0; 2], start_count: [0; 2], ai_plan: [(0, -1); 2], mx_queue: [vec![], vec![]], st: Default::default(), last_contact: [None, None], mx_master: [0, 0], rabble_trait: vec![], rabble_mood: vec![], gl: [GlState::default(); 2], ranging: vec![], fogged: false, acts: vec![], mem: Default::default(), record: false, views: Default::default(), view_mark: 0, blind_volley: false, explain: false, ai_hold: vec![] };
        let depth = p.i("deploy_rows").clamp(1, rows / 2);
        let mut id = 1;
        for team in [1u8, 2] {
            let mut placed: Vec<Unit> = vec![];
            // back to front: artillery, cavalry, infantry (infantry ends in the front rank)
            for (kind, k) in [(Kind::Artillery, "artillery"), (Kind::Cavalry, "cavalry"), (Kind::Infantry, "infantry")] {
                let mut n = p.team(team, k).max(0);
                'fill: for y in 0..depth {
                    for x in 0..cols {
                        if n == 0 {
                            break 'fill;
                        }
                        if y + kind.len() > depth {
                            continue;
                        }
                        // a unit must sit inside a single block (also after team 2 is mirrored)
                        if by_block && (y % bh + kind.len() > bh || (rows - y - kind.len()) % bh + kind.len() > bh) {
                            continue;
                        }
                        let free = squares_at(kind, x, y).all(|(sx, sy)| !placed.iter().any(|u| squares_at(u.kind, u.x, u.y).any(|q| q == (sx, sy))));
                        if free {
                            placed.push(Unit { id: 0, team, kind, hp: 0, x, y, traveled: 0, attacks: 0, spent: 0, off_mod: 0, def_mod: 0, acc_mod: 0, ammo: Self::pouch(p, kind) });
                            n -= 1;
                        }
                    }
                }
                if n > 0 {
                    b.log.push(format!("Team {team}: {n} {} did not fit the deployment zone", kind.name()));
                }
            }
            for mut u in placed {
                if team == 2 {
                    u.y = rows - u.y - u.kind.len();
                }
                u.id = id;
                id += 1;
                u.hp = Self::stats(p, team, u.kind).0.max(1);
                b.units.push(u);
            }
        }
        b.pool = [p.team(1, "leadership").max(0), p.team(2, "leadership").max(0)];
        b.reset_powder(p);
        b.start_count = [1u8, 2].map(|t| b.units.iter().filter(|u| u.team == t).count());
        b.check_victory();
        b.log.push("Battle begins. Team 1 (blue) to move.".into());
        b
    }

    /// Apply a nation's flat modifiers to every one of `team`'s units, on-field and in reserve.
    /// Call once right after the roster is built (fresh `Battle::new`), before any damage.
    pub fn apply_nation(&mut self, team: u8, key: Option<&str>) {
        let n = nation_traits(key);
        let (hp, off, def) = (n.hp, n.off, n.def);
        self.nat[(team - 1) as usize] = n;
        self.eat_per[(team - 1) as usize] = n.eat_per;
        for u in self.units.iter_mut().chain(self.reserve.iter_mut()).filter(|u| u.team == team) {
            u.hp = (u.hp + hp).max(1);
            u.off_mod += off;
            u.def_mod += def;
        }
    }

    pub fn idx(&self, id: u32) -> Option<usize> {
        self.units.iter().position(|u| u.id == id)
    }
    pub fn unit_at(&self, x: i32, y: i32) -> Option<usize> {
        self.units.iter().position(|u| u.x == x && y >= u.y && y < u.y + u.kind.len())
    }
    /// Block coordinates of a square.
    pub fn block_of(&self, x: i32, y: i32) -> (i32, i32) {
        (x.div_euclid(self.bw), y.div_euclid(self.bh))
    }
    fn fits(&self, kind: Kind, x: i32, y: i32, ignore: u32) -> bool {
        if self.by_block && self.block_of(x, y) != self.block_of(x, y + kind.len() - 1) {
            return false; // footprint may not straddle two blocks
        }
        squares_at(kind, x, y).all(|(sx, sy)| {
            sx >= 0 && sy >= 0 && sx < self.cols && sy < self.rows && self.unit_at(sx, sy).map(|i| self.units[i].id == ignore).unwrap_or(true)
        })
    }
    /// Free alignment (block movement): can a 2-square unit (horse, gun) of `team` stand at
    /// (x, y) once the friendly infantry in that column step to other free squares of the same
    /// block? Returns the infantry moves (unit index, new square), assigned at random among the
    /// free squares, or None when the column holds anything else or the block lacks room.
    pub(crate) fn realign_moves(&self, kind: Kind, team: u8, x: i32, y: i32, mover: u32, shuffle: bool) -> Option<Vec<(usize, (i32, i32))>> {
        if !self.by_block || kind.len() < 2 || x < 0 || y < 0 || x >= self.cols || y + kind.len() - 1 >= self.rows {
            return None;
        }
        let b = self.block_of(x, y);
        if b != self.block_of(x, y + kind.len() - 1) {
            return None;
        }
        let col: Vec<(i32, i32)> = squares_at(kind, x, y).collect();
        let mut movers = vec![];
        for &(sx, sy) in &col {
            if let Some(j) = self.unit_at(sx, sy) {
                let v = &self.units[j];
                if v.id == mover {
                    continue;
                }
                if v.team != team || v.kind != Kind::Infantry {
                    return None;
                }
                movers.push(j);
            }
        }
        if movers.is_empty() {
            return None; // nothing to shuffle (it either fits already or is off the board)
        }
        let mut free: Vec<(i32, i32)> = vec![];
        for fy in b.1 * self.bh..(b.1 + 1) * self.bh {
            for fx in b.0 * self.bw..(b.0 + 1) * self.bw {
                if !col.contains(&(fx, fy)) && self.unit_at(fx, fy).map(|j| self.units[j].id == mover).unwrap_or(true) {
                    free.push((fx, fy));
                }
            }
        }
        if free.len() < movers.len() {
            return None;
        }
        Some(
            movers
                .into_iter()
                .map(|j| {
                    let k = if shuffle { rand_below(free.len()) } else { 0 };
                    (j, free.swap_remove(k))
                })
                .collect(),
        )
    }

    fn dist_sq(p: &Params, a: (i32, i32), b: (i32, i32)) -> i32 {
        let (dx, dy) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        if p.i("diagonal") != 0 {
            dx.max(dy)
        } else {
            dx + dy
        }
    }
    /// Minimum distance between two footprints: in blocks when ranges are counted
    /// in blocks (0 = same block), otherwise between their nearest squares.
    fn dist_fp(&self, p: &Params, k1: Kind, x1: i32, y1: i32, k2: Kind, x2: i32, y2: i32) -> i32 {
        if self.range_blocks {
            return squares_at(k1, x1, y1)
                .flat_map(|a| squares_at(k2, x2, y2).map(move |b| (a, b)))
                .map(|(a, b)| Self::dist_sq(p, self.block_of(a.0, a.1), self.block_of(b.0, b.1)))
                .min()
                .unwrap_or(i32::MAX);
        }
        squares_at(k1, x1, y1).flat_map(|a| squares_at(k2, x2, y2).map(move |b| Self::dist_sq(p, a, b))).min().unwrap_or(i32::MAX)
    }
    pub fn dist(&self, p: &Params, a: usize, b: usize) -> i32 {
        let (u, v) = (&self.units[a], &self.units[b]);
        self.dist_fp(p, u.kind, u.x, u.y, v.kind, v.x, v.y)
    }

    /// (max hp, offense, defense)
    pub fn stats(p: &Params, team: u8, kind: Kind) -> (i32, i32, i32) {
        let l = p.level(team);
        let k = kind.key();
        (p.cati(&[k, "_lv", Params::dig(l), "_hp"]), p.cati(&[k, "_lv", Params::dig(l), "_off"]), p.cati(&[k, "_lv", Params::dig(l), "_def"]))
    }
    /// Starting charges for a unit of `kind` (-1 = unlimited when powder is not tracked).
    pub fn pouch(p: &Params, kind: Kind) -> i32 {
        if p.i("use_powder") == 0 {
            return -1;
        }
        p.i(match kind {
            Kind::Infantry => "pouch_inf",
            Kind::Cavalry => "pouch_cav",
            Kind::Artillery => "limber_art",
        })
        .max(0)
    }
    /// Fill each army's gunpowder reserve from `t{n}_powder` (unlimited when powder is not tracked).
    pub fn reset_powder(&mut self, p: &Params) {
        self.art_cost = Self::powder_cost(p, Kind::Artillery);
        self.powder_low_at = [None; 2];
        for t in [1u8, 2] {
            let v = if p.i("use_powder") == 0 { -1 } else { p.team(t, "powder").max(0) };
            self.powder_start[(t - 1) as usize] = v;
            let f = if p.i("use_food") == 0 { -1 } else { p.team(t, "food").max(0) };
            self.food[(t - 1) as usize] = f;
            self.food_start[(t - 1) as usize] = f;
            self.set_powder(t, v);
        }
    }
    /// Food a team eats at the end of its turn: 1 per soldier (field and reserve), or 1 per two
    /// soldiers (rounded up) for the Natives.
    pub fn food_per_turn(&self, team: u8) -> i32 {
        let n = self.units.iter().chain(self.reserve.iter()).filter(|u| u.team == team).count() as i32;
        let per = self.eat_per[(team - 1) as usize].max(1);
        (n + per - 1) / per
    }
    /// Set a team's reserve; every one of its units (field and reserve) mirrors it in `ammo`.
    pub fn set_powder(&mut self, team: u8, v: i32) {
        let t = (team - 1) as usize;
        self.powder[t] = v;
        if v >= 0 && v < self.art_cost && self.powder_low_at[t].is_none() {
            self.powder_low_at[t] = Some(self.log.len());
        }
        for u in self.units.iter_mut().chain(self.reserve.iter_mut()).filter(|u| u.team == team) {
            u.ammo = v;
        }
    }
    /// Draw `c` charges from a team's reserve; false (and nothing drawn) if it cannot pay.
    fn spend_powder(&mut self, team: u8, c: i32) -> bool {
        let v = self.powder[(team - 1) as usize];
        if v < 0 {
            return true;
        }
        if v < c {
            return false;
        }
        self.set_powder(team, v - c);
        true
    }
    /// Charges one attack of `kind` consumes (infantry musket, cavalry carbine, artillery shot).
    pub fn powder_cost(p: &Params, kind: Kind) -> i32 {
        p.i(match kind {
            Kind::Infantry => "powder_per_inf_attack",
            Kind::Cavalry => "powder_per_cav_attack",
            Kind::Artillery => "powder_per_art_shot",
        })
        .max(0)
    }
    /// Can this unit still fire its firearm (musket / carbine / gun)?
    pub fn has_powder(p: &Params, u: &Unit) -> bool {
        u.ammo < 0 || u.ammo >= Self::powder_cost(p, u.kind)
    }
    pub fn range(p: &Params, u: &Unit) -> (i32, i32) {
        if !Self::has_powder(p, u) {
            // out of powder: guns are silent, foot and horse fall back to bayonet / sabre at close quarters
            return if u.kind == Kind::Artillery { (1, 0) } else { (if p.i("range_in_blocks") != 0 { 0 } else { 1 }, 1) };
        }
        match u.kind {
            Kind::Artillery => {
                let g = p.team(u.team, "gunpowder").clamp(1, 4);
                (p.i("art_min_range"), p.cati(&["art_range_g", Params::dig(g)]))
            }
            // in block mode a musket/carbine can also hit an enemy sharing the block (distance 0)
            k => (if p.i("range_in_blocks") != 0 { 0 } else { 1 }, p.cati(&[k.key(), "_range"]).max(1)),
        }
    }
    pub fn damage(p: &Params, a: &Unit, d: &Unit) -> i32 {
        let base = (Self::stats(p, a.team, a.kind).1 + a.off_mod - Self::stats(p, d.team, d.kind).2 - d.def_mod).max(p.i("min_damage"));
        // a worn-down unit fires fewer muskets: damage x (floor + (1 - floor) x health share).
        // Health share is against the level's base HP, capped at 1 (a nation's extra HP counts
        // as a buffer before the unit weakens).
        let floor = p.get("wounded_dmg_floor").clamp(0.0, 1.0);
        if floor >= 1.0 {
            return base;
        }
        let share = (a.hp.max(0) as f32 / Self::stats(p, a.team, a.kind).0.max(1) as f32).min(1.0);
        ((base as f32 * (floor + (1.0 - floor) * share) + 0.5).floor() as i32).max(p.i("min_damage")).max(1)
    }
    fn pool(&self) -> i32 {
        self.pool[(self.active - 1) as usize]
    }
    /// Max travel quota per turn for `kind`.
    pub fn travel_max(p: &Params, kind: Kind) -> i32 {
        p.cati(&[kind.key(), "_travel"]).max(0)
    }
    /// Squares or blocks the unit may still travel this turn.
    pub fn travel_left(&self, p: &Params, i: usize) -> i32 {
        let u = &self.units[i];
        let k = u.kind.key();
        if self.winner.is_some() || u.team != self.active || (u.attacks > 0 && p.cati(&[k, "_move_after_attack"]) == 0) {
            return 0;
        }
        let mut left = (p.cati(&[k, "_travel"]) - u.traveled).min(p.cati(&[k, "_budget"]) - u.spent);
        if p.i("travel_costs_pool") != 0 {
            left = left.min(self.pool());
        }
        left.max(0)
    }
    /// Attacks unit `i` still has this turn, accounting for per-unit limits and leadership pool.
    pub fn attacks_left(&self, p: &Params, i: usize) -> i32 {
        let u = &self.units[i];
        let k = u.kind.key();
        if self.winner.is_some() || u.team != self.active || (u.traveled > 0 && p.cati(&[k, "_attack_after_move"]) == 0) {
            return 0;
        }
        (p.cati(&[k, "_attacks"]) - u.attacks)
            .min(p.cati(&[k, "_budget"]) - u.spent)
            .min(self.pool())
            .max(0)
    }
    pub fn can_attack(&self, p: &Params, i: usize) -> bool {
        self.attacks_left(p, i) > 0
    }
    pub fn moves_left(&self, p: &Params, i: usize) -> i32 {
        let u = &self.units[i];
        (p.cati(&[u.kind.key(), "_budget"]) - u.spent).max(0)
    }
    /// Coordinated volley enhancement `(acc_bonus_pct, dmg_mult)` for `n` simultaneous shooters.
    pub fn volley_bonuses(p: &Params, n: usize) -> (f32, f32) {
        if n < 2 {
            return (0.0, 1.0);
        }
        let scale = (n as f32).ln();
        let cap = p.get("volley_bonus_cap").max(0.0);
        let acc_bonus = (p.get("volley_acc_bonus").max(0.0) * scale).min(cap * 100.0);
        let dmg_bonus = (p.get("volley_dmg_bonus").max(0.0) * scale).min(cap);
        (acc_bonus, 1.0 + dmg_bonus)
    }
    /// Reachable head positions -> travel cost.
    pub fn reachable(&self, p: &Params, i: usize) -> HashMap<(i32, i32), i32> {
        if self.by_block {
            return self.reachable_blocks(p, i);
        }
        let steps = self.travel_left(p, i);
        let u = &self.units[i];
        let enemy_in = |b: (i32, i32)| self.units.iter().any(|v| v.team != u.team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == b));
        let enters_enemy_block = |x: i32, y: i32| squares_at(u.kind, x, y).any(|(sx, sy)| enemy_in(self.block_of(sx, sy)));
        let mut out = HashMap::default();
        let mut q = VecDeque::new();
        let mut seen = HashMap::default();
        seen.insert((u.x, u.y), 0);
        q.push_back((u.x, u.y));
        let dirs: &[(i32, i32)] = if p.i("diagonal") != 0 {
            &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
        } else {
            &[(1, 0), (-1, 0), (0, 1), (0, -1)]
        };
        while let Some((x, y)) = q.pop_front() {
            let c = seen[&(x, y)];
            if c >= steps {
                continue;
            }
            for (dx, dy) in dirs {
                let n = (x + dx, y + dy);
                if !seen.contains_key(&n) && self.fits(u.kind, n.0, n.1, u.id) && !enters_enemy_block(n.0, n.1) {
                    seen.insert(n, c + 1);
                    out.insert(n, c + 1);
                    q.push_back(n);
                }
            }
        }
        out
    }
    /// Block movement: each travel step enters a neighbouring block (4-way, or 8-way with
    /// `diagonal`). Blocks holding enemies cannot be entered or passed through. The unit ends
    /// on any free slot of a destination block (cost = blocks travelled).
    fn reachable_blocks(&self, p: &Params, i: usize) -> HashMap<(i32, i32), i32> {
        let steps = self.travel_left(p, i);
        let u = &self.units[i];
        let (nbx, nby) = (self.cols / self.bw, self.rows / self.bh);
        let start = self.block_of(u.x, u.y);
        let enemy_in = |b: (i32, i32)| self.units.iter().any(|v| v.team != u.team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| self.block_of(sx, sy) == b));
        let dirs: &[(i32, i32)] = if p.i("diagonal") != 0 {
            &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
        } else {
            &[(1, 0), (-1, 0), (0, 1), (0, -1)]
        };
        let mut seen = HashMap::default();
        seen.insert(start, 0);
        let mut q = VecDeque::from([start]);
        while let Some(b) = q.pop_front() {
            let c = seen[&b];
            if c >= steps {
                continue;
            }
            for (dx, dy) in dirs {
                let n = (b.0 + dx, b.1 + dy);
                if n.0 < 0 || n.1 < 0 || n.0 >= nbx || n.1 >= nby || seen.contains_key(&n) || enemy_in(n) {
                    continue;
                }
                seen.insert(n, c + 1);
                q.push_back(n);
            }
        }
        let mut out = HashMap::default();
        for (b, c) in seen {
            if c == 0 {
                continue;
            }
            for y in b.1 * self.bh..(b.1 + 1) * self.bh {
                for x in b.0 * self.bw..(b.0 + 1) * self.bw {
                    if self.fits(u.kind, x, y, u.id) || self.realign_moves(u.kind, u.team, x, y, u.id, false).is_some() {
                        out.insert((x, y), c);
                    }
                }
            }
        }
        out
    }

    pub fn targets(&self, p: &Params, i: usize) -> Vec<usize> {
        if !self.can_attack(p, i) {
            return vec![];
        }
        let a = self.units[i].clone();
        self.targets_probe(p, &a)
    }

    /// Enemies a unit of `team`/`kind` standing at (x, y) would have in range
    /// (ignores moves, attacks, leadership and powder).
    pub fn targets_from(&self, p: &Params, team: u8, kind: Kind, x: i32, y: i32) -> Vec<usize> {
        let probe = Unit { id: 0, team, kind, hp: 1, x, y, traveled: 0, attacks: 0, spent: 0, off_mod: 0, def_mod: 0, acc_mod: 0, ammo: -1 };
        self.targets_probe(p, &probe)
    }

    fn targets_probe(&self, p: &Params, a: &Unit) -> Vec<usize> {
        let team = a.team;
        let (lo, hi) = Self::range(p, a);
        let straight = a.kind == Kind::Artillery && p.i("art_straight") != 0;
        let forward_only = p.i("art_straight") >= 2;
        (0..self.units.len())
            .filter(|&j| self.units[j].team != team)
            .filter(|&j| {
                // guns fire only along a straight line: same block column or same block row
                !straight || {
                    let v = &self.units[j];
                    squares_at(a.kind, a.x, a.y).any(|(ax, ay)| {
                        squares_at(v.kind, v.x, v.y).any(|(vx, vy)| {
                            let (pa, pv) = if self.range_blocks { (self.block_of(ax, ay), self.block_of(vx, vy)) } else { ((ax, ay), (vx, vy)) };
                            pa.0 == pv.0 || (!forward_only && pa.1 == pv.1)
                        })
                    })
                }
            })
            .filter(|&j| {
                let v = &self.units[j];
                let d = self.dist_fp(p, a.kind, a.x, a.y, v.kind, v.x, v.y);
                d >= lo && d <= hi
            })
            .collect()
    }

    pub fn do_move(&mut self, p: &Params, id: u32, x: i32, y: i32) -> Result<String, String> {
        let r = self.do_move_raw(p, id, x, y);
        if r.is_ok() {
            self.acts.push(Act::Move(id, x, y));
        }
        r
    }

    fn do_move_raw(&mut self, p: &Params, id: u32, x: i32, y: i32) -> Result<String, String> {
        let i =self.idx(id).ok_or("no such unit")?;
        let cost = *self.reachable(p, i).get(&(x, y)).ok_or("square not reachable")?;
        // free alignment: a horse or gun entering a block whose free squares are not stacked
        // in one column gets room as the infantry there shuffle within the block (no cost)
        if !self.fits(self.units[i].kind, x, y, id) {
            let (kind, team) = (self.units[i].kind, self.units[i].team);
            let moves = self.realign_moves(kind, team, x, y, id, true).ok_or("no room in that block")?;
            for (j, (nx, ny)) in moves {
                let (ox, oy) = (self.units[j].x, self.units[j].y);
                self.units[j].x = nx;
                self.units[j].y = ny;
                let m = format!("T{team} infantry #{} steps aside ({ox},{oy}) -> ({nx},{ny}) to make room", self.units[j].id);
                self.log.push(m.clone());
                if self.record {
                    let mut lines = [None, None];
                    lines[(team - 1) as usize] = Some(m);
                    self.view_tag(lines);
                }
            }
        }
        // a gun that moves loses all its ranging (its aim was set from where it stood)
        if self.units[i].kind == Kind::Artillery {
            self.ranging.retain(|r| r.0 != id);
        }
        let foe = 3 - self.units[i].team;
        let seen_before = self.record && self.sees(p, foe, &self.units[i]);
        let u = &mut self.units[i];
        u.x = x;
        u.y = y;
        u.traveled += cost;
        u.spent += cost;
        let pool_cost = if p.i("travel_costs_pool") != 0 { cost } else { 0 };
        self.pool[(self.active - 1) as usize] -= pool_cost;
        let m = if pool_cost > 0 {
            format!("T{} {} #{} marches to ({x},{y}) [-{pool_cost}]", u.team, u.kind.name(), u.id)
        } else {
            format!("T{} {} #{} marches to ({x},{y})", u.team, u.kind.name(), u.id)
        };
        let own = u.team;
        self.log.push(m.clone());
        if self.record {
            // the enemy learns of the march if it saw the unit before or after it
            let foe_sees = seen_before || self.sees(p, foe, &self.units[i]);
            let mut lines = [None, None];
            lines[(own - 1) as usize] = Some(m.clone());
            lines[(foe - 1) as usize] = foe_sees.then(|| m.clone());
            self.view_tag(lines);
        }
        Ok(m)
    }

    pub fn do_attack(&mut self, p: &Params, id: u32, target: u32) -> Result<String, String> {
        self.do_volley(p, &[id], target)
    }

    /// Concentrated fire: every selected unit that can reach the target's block (in range,
    /// with an attack and action budget left, and leadership attacks left in the pool) fires
    /// at it; the others are dropped and spend nothing. Damage is summed and handed out over
    /// the soldiers in the block (nearest first, overflow to the next). With `art_splash`,
    /// each gun's damage instead hits every soldier in the block.
    pub fn do_volley(&mut self, p: &Params, ids: &[u32], target: u32) -> Result<String, String> {
        let r = self.do_volley_raw(p, ids, target);
        if r.is_ok() {
            self.acts.push(Act::Volley(ids.to_vec(), target));
        }
        r
    }

    /// Artillery fires blind at a block it cannot see into: any gun in `ids` with the block in
    /// range (and in line) spends its shot. If enemies stand there it is a normal bombardment,
    /// otherwise the shot is wasted.
    /// Artillery ranging bonus (accuracy %) for gun `id` firing at block `blk` this turn:
    /// `art_ranging_step` per earlier turn it fired there, up to `art_ranging_turns` steps;
    /// a block not fired at for more than `art_ranging_forget` turns starts over.
    pub(crate) fn ranging_bonus(&self, p: &Params, id: u32, blk: (i32, i32)) -> f32 {
        let step = p.get("art_ranging_step").max(0.0);
        if step <= 0.0 {
            return 0.0;
        }
        let forget = p.i("art_ranging_forget").max(1) as u32;
        let turns = p.i("art_ranging_turns").max(0) as u8;
        self.ranging
            .iter()
            .find(|r| r.0 == id && r.1 == blk && self.turn.saturating_sub(r.3) <= forget)
            .map(|r| {
                // fired there earlier this turn already (re-fire in one turn): same count as then
                let n = if r.3 == self.turn { r.2.saturating_sub(1) } else { r.2 };
                step * n.min(turns) as f32
            })
            .unwrap_or(0.0)
    }

    /// Record that gun `id` fired at block `blk` this turn (once per turn counts).
    pub(crate) fn ranging_fired(&mut self, p: &Params, id: u32, blk: (i32, i32)) {
        let turn = self.turn;
        let forget = p.i("art_ranging_forget").max(1) as u32;
        // forget entries far older than any forget window, to keep the list small
        self.ranging.retain(|r| turn.saturating_sub(r.3) <= 8);
        match self.ranging.iter_mut().find(|r| r.0 == id && r.1 == blk) {
            Some(r) if r.3 == turn => {}
            Some(r) => {
                // still remembered: one more turn on this block; forgotten: start over
                r.2 = if turn - r.3 <= forget { r.2.saturating_add(1) } else { 1 };
                r.3 = turn;
            }
            None => self.ranging.push((id, blk, 1, turn)),
        }
    }
    /// May a gun in block `from` fire at block `to` under `art_straight`? 2 = forward only
    /// (same block column), 1 = same column or row, 0 = any direction. Range is checked apart.
    pub fn art_line_ok(p: &Params, from: (i32, i32), to: (i32, i32)) -> bool {
        match p.i("art_straight") {
            0 => true,
            1 => from.0 == to.0 || from.1 == to.1,
            _ => from.0 == to.0,
        }
    }

    pub fn do_blind_fire(&mut self, p: &Params, ids: &[u32], block: (i32, i32)) -> Result<String, String> {
        let active = self.active;
        let in_blk = |b: &Self, v: &Unit| squares_at(v.kind, v.x, v.y).any(|(sx, sy)| b.block_of(sx, sy) == block);
        if let Some(t) = self.units.iter().find(|v| v.team != active && in_blk(self, v)).map(|v| v.id) {
            self.blind_volley = true;
            let r = self.do_volley(p, ids, t);
            self.blind_volley = false;
            {
                // replay as blind fire (a fog view decided it), not as a volley at a seen unit
                if r.is_ok() {
                    self.acts.pop();
                    self.acts.push(Act::BlindFire(ids.to_vec(), block));
                    self.occ_fired(active, block);
                }
            }
            return r;
        }
        let probe_hits = |b: &Self, i: usize| -> bool {
            let a = &b.units[i];
            if a.kind != Kind::Artillery || !b.can_attack(p, i) {
                return false;
            }
            let (lo, hi) = Self::range(p, a);
            let ab = b.block_of(a.x, a.y);
            let straight = Self::art_line_ok(p, ab, block);
            let d = Self::dist_sq(p, ab, block);
            straight && d >= lo && d <= hi
        };
        let mut fired = vec![];
        for &id in ids {
            let Some(i) = self.idx(id) else { continue };
            if self.pool() <= 0 || !probe_hits(self, i) {
                continue;
            }
            if !self.spend_powder(active, Self::powder_cost(p, Kind::Artillery)) {
                continue;
            }
            self.ranging_fired(p, id, block); // the crew still adjusts its aim on the spot
            let u = &mut self.units[i];
            u.attacks += 1;
            u.spent += 1;
            fired.push(format!("Art#{}", u.id));
            self.pool[(active - 1) as usize] -= 1;
        }
        if fired.is_empty() {
            return Err("no selected gun can fire at that block".into());
        }
        self.acts.push(Act::BlindFire(ids.to_vec(), block));
        self.occ_fired(active, block);
        if !self.fogged {
            // shells landing where the other side can see: heard, even though they missed
            self.mem_heard_miss(p, 3 - active, block, fired.len() as i32);
        }
        let m = format!("T{active} {} fires blind into block ({},{}): no effect", fired.join("+"), block.0, block.1);
        self.log.push(m.clone());
        if self.record {
            // the gunners cannot see that the block was empty
            let mut lines = [None, None];
            lines[(active - 1) as usize] = Some(format!("T{active} {} fires blind into block ({},{}): effect unknown", fired.join("+"), block.0, block.1));
            self.view_tag(lines);
        }
        self.check_victory();
        Ok(m)
    }

    fn do_volley_raw(&mut self, p: &Params, ids: &[u32], target: u32) -> Result<String, String> {
        let j =self.idx(target).ok_or("no such target")?;
        let tgt_team = self.units[j].team;
        let blk = self.block_of(self.units[j].x, self.units[j].y);
        let block_mode = p.i("block_attack") != 0;

        // who actually fires
        let mut shooters: Vec<usize> = vec![];
        let mut dropped: Vec<u32> = vec![];
        for &id in ids {
            let Some(i) = self.idx(id) else { continue };
            if shooters.contains(&i) {
                continue;
            }
            let in_range = self.targets(p, i).iter().any(|&k| if block_mode { self.units[k].team == tgt_team && self.block_of(self.units[k].x, self.units[k].y) == blk } else { k == j });
            if in_range && (self.pool() as usize) > shooters.len() {
                shooters.push(i);
            } else {
                dropped.push(id);
            }
        }
        if shooters.is_empty() {
            return Err("no selected unit can fire at that block".into());
        }
        // firearms (musket / carbine / gun) draw from the army's gunpowder reserve, in order;
        // once it cannot pay, foot and horse go in with bayonet / sabre and guns stay silent
        let team = self.units[shooters[0]].team;
        let mut melee: Vec<bool> = vec![];
        let mut powder_used = 0;
        let mut kept: Vec<usize> = vec![];
        for &i in &shooters {
            let kind = self.units[i].kind;
            let c = Self::powder_cost(p, kind);
            if self.spend_powder(team, c) {
                if self.powder[(team - 1) as usize] >= 0 {
                    powder_used += c;
                }
                melee.push(false);
                kept.push(i);
            } else if kind != Kind::Artillery {
                melee.push(true);
                kept.push(i);
            } else {
                dropped.push(self.units[i].id);
            }
        }
        if kept.is_empty() {
            return Err("not enough gunpowder to fire".into());
        }
        let shooters = kept;
        // fog: which shooters the target side cannot see (only guns can fire from that far),
        // and what one such gun shot is expected to do, for the target side's memory
        let watch = !self.fogged && Self::fog_on(p);
        let hidden: Vec<bool> = shooters.iter().map(|&i| watch && !self.sees(p, tgt_team, &self.units[i])).collect();
        let (mut art_hi, mut n_hidden_art) = (0, 0);
        for (n, &i) in shooters.iter().enumerate() {
            if hidden[n] && self.units[i].kind == Kind::Artillery {
                art_hi = art_hi.max(Self::range(p, &self.units[i]).1);
                n_hidden_art += 1;
            }
        }

        // victims in the target block, nearest to the firing line first
        let a_team = self.units[shooters[0]].team;
        let mut victims: Vec<usize> = if block_mode {
            (0..self.units.len())
                .filter(|&k| self.units[k].team != a_team && squares_at(self.units[k].kind, self.units[k].x, self.units[k].y).any(|(sx, sy)| self.block_of(sx, sy) == blk))
                .collect()
        } else {
            vec![j]
        };
        let near = |v: &Unit| -> i32 {
            shooters
                .iter()
                .flat_map(|&s| {
                    let a = &self.units[s];
                    squares_at(v.kind, v.x, v.y).map(move |(sx, sy)| (sx - a.x).abs() + (sy - a.y).abs())
                })
                .min()
                .unwrap_or(0)
        };
        victims.sort_by_key(|&k| (near(&self.units[k]), self.units[k].hp, self.units[k].id));

        let mut pooled = 0; // damage shared with overflow
        let mut splash = 0; // damage hitting everyone
        let mut art_pts = 0; // gun damage points, each dropped on a random square of the block
        let mut arm_out = [0i32; 3]; // output by arm [infantry, cavalry, artillery], told to the victim
        let mut direct: Vec<usize> = vec![]; // infantry/cavalry hitting one random soldier each
        let mut direct_total = 0;
        let mut names: Vec<String> = vec![];
        let one_to_one = p.i("direct_hits") != 0;
        let mut misses: Vec<String> = vec![];
        let mut factor: Vec<f32> = vec![];
        // Coordinated attack: every unit that joins (infantry, cavalry and artillery alike) counts
        // toward the volley bonus, which grows with ln(n) up to volley_bonus_cap.
        let (acc_bonus, dmg_mult) = Self::volley_bonuses(p, shooters.len());
        let mut max_ranged = 0.0f32; // largest artillery ranging bonus in this volley (log)
        // Melee without powder: always hits (100%); half damage against foot and horse (at least
        // 1), 80% against gun crews, rounded half up; the volley damage bonus still applies.
        let melee_dmg = |b: &Self, a: usize, d: usize| -> i32 {
            let n = &b.nat[(b.units[a].team - 1) as usize];
            let frac = if b.units[d].kind == Kind::Artillery { n.melee_art_pct } else { n.melee_pct.min(99) } as f32 / 100.0;
            ((Self::damage(p, &b.units[a], &b.units[d]) as f32 * frac * dmg_mult + 0.5).floor() as i32).max(1)
        };
        for (n, &i) in shooters.iter().enumerate() {
            if melee[n] {
                factor.push(1.0);
                let u = &mut self.units[i];
                u.attacks += 1;
                u.spent += 1;
                names.push(format!("{}#{}", &u.kind.name()[..3], u.id));
                arm_out[arm_ix(self.units[i].kind)] += melee_dmg(self, i, j);
                if one_to_one {
                    direct.push(i);
                } else {
                    pooled += melee_dmg(self, i, j);
                }
                continue;
            }
            // accuracy roll: uniform between the type's min% and max%, minus falloff per
            // block beyond the first, plus coordinated volley accuracy bonus;
            // final damage = ceil(max damage * dmg_mult * accuracy), 0% or less = miss
            let dist = self.dist(p, i, j);
            let k = self.units[i].kind.key();
            let (lo, hi) = (p.get(&format!("{k}_acc_min")), p.get(&format!("{k}_acc_max")));
            let mut base = lo + (hi.max(lo) - lo) * rand01();
            let falloff = p.get("acc_falloff") * (dist - 1).max(0) as f32;
            // artillery ranging: earlier turns of fire on this block raise the roll (capped)
            let mut ranged = 0.0;
            if self.units[i].kind == Kind::Artillery {
                ranged = self.ranging_bonus(p, self.units[i].id, blk);
                if ranged > 0.0 {
                    max_ranged = max_ranged.max(ranged);
                    base += ranged;
                    if p.i("art_ranging_cap") != 0 {
                        base = base.min(hi.max(lo));
                    }
                }
            }
            let mut aimed = base - falloff;
            if ranged > 0.0 && p.i("art_ranging_cap") == 0 {
                aimed = aimed.min(hi.max(lo));
            }
            let roll = aimed + self.units[i].acc_mod as f32 + acc_bonus;
            if self.units[i].kind == Kind::Artillery {
                let gid = self.units[i].id;
                self.ranging_fired(p, gid, blk);
            }
            let f = (roll / 100.0).max(0.0);
            let hit = f > 0.0;
            if !hit {
                misses.push(format!("#{}", self.units[i].id));
            }
            factor.push(f);
            // each shooter's damage = its own offense minus the defense of the targeted soldier type
            // nation gun bonus (France, Russia): more damage per shot, accuracy unchanged
            let art_mult = if self.units[i].kind == Kind::Artillery { 1.0 + self.nat[(self.units[i].team - 1) as usize].art_dmg_pct as f32 / 100.0 } else { 1.0 };
            let d = round_up(Self::damage(p, &self.units[i], &self.units[j]) as f32 * dmg_mult * art_mult * f);
            arm_out[arm_ix(self.units[i].kind)] += d;
            if one_to_one && self.units[i].kind != Kind::Artillery {
                if hit {
                    direct.push(i);
                }
            } else if self.units[i].kind == Kind::Artillery && p.i("art_slot_spread") != 0 {
                art_pts += d;
            } else if self.units[i].kind == Kind::Artillery && p.i("art_splash") != 0 {
                splash += d;
            } else {
                pooled += d;
            }
            let u = &mut self.units[i];
            u.attacks += 1;
            u.spent += 1;
            names.push(format!("{}#{}", &u.kind.name()[..3], u.id));
        }
        self.pool[(self.active - 1) as usize] -= shooters.len() as i32;

        let mut taken: Vec<i32> = vec![0; victims.len()];
        for (n, &k) in victims.iter().enumerate() {
            if splash > 0 {
                self.units[k].hp -= splash;
                taken[n] += splash;
            }
        }
        // artillery: the guns' summed output lands one point at a time on a random square of the
        // target block; a point on a square where an enemy soldier stands hurts him, else it is lost
        let mut art_dealt = 0;
        if art_pts > 0 {
            let (bw, bh) = (p.i("block_w").max(1), p.i("block_h").max(1));
            let squares: Vec<(i32, i32)> = (blk.1 * bh..(blk.1 + 1) * bh).flat_map(|y| (blk.0 * bw..(blk.0 + 1) * bw).map(move |x| (x, y))).collect();
            for _ in 0..art_pts {
                let (sx, sy) = squares[rand_below(squares.len())];
                let hit = (0..victims.len()).find(|&n| {
                    let u = &self.units[victims[n]];
                    u.hp > 0 && squares_at(u.kind, u.x, u.y).any(|q| q == (sx, sy))
                });
                if let Some(n) = hit {
                    self.units[victims[n]].hp -= 1;
                    taken[n] += 1;
                    art_dealt += 1;
                }
            }
        }
        // muskets and sabres: each shooter picks one random soldier still standing and hits
        // him with its full damage (against that soldier's own defense)
        for &s in &direct {
            let alive: Vec<usize> = (0..victims.len()).filter(|&n| self.units[victims[n]].hp > 0).collect();
            if alive.is_empty() {
                break;
            }
            let n = alive[rand_below(alive.len())];
            let si = shooters.iter().position(|&x| x == s).unwrap_or(0);
            let d = if melee[si] { melee_dmg(self, s, victims[n]) } else { round_up(Self::damage(p, &self.units[s], &self.units[victims[n]]) as f32 * dmg_mult * factor[si]) };
            self.units[victims[n]].hp -= d;
            taken[n] += d;
            direct_total += d;
        }
        let mut left = pooled;
        if p.i("random_spread") != 0 {
            // one point at a time, each to a random soldier still standing in the block
            for _ in 0..pooled {
                let alive: Vec<usize> = (0..victims.len()).filter(|&n| self.units[victims[n]].hp > 0).collect();
                if alive.is_empty() {
                    break;
                }
                let n = alive[rand_below(alive.len())];
                self.units[victims[n]].hp -= 1;
                taken[n] += 1;
            }
            left = 0;
        }
        for (n, &k) in victims.iter().enumerate() {
            if left <= 0 {
                break;
            }
            let hp = self.units[k].hp;
            if hp <= 0 {
                continue; // already destroyed by splash
            }
            let take = if p.i("overflow") != 0 { left.min(hp) } else { left };
            self.units[k].hp -= take;
            taken[n] += take;
            left -= take;
            if p.i("overflow") == 0 {
                break;
            }
        }

        let parts: Vec<String> = victims
            .iter()
            .zip(&taken)
            .filter(|(_, &d)| d > 0)
            .map(|(&k, &d)| format!("#{} -{d}{}", self.units[k].id, if self.units[k].hp <= 0 { " destroyed" } else { "" }))
            .collect();
        let total = pooled + splash + direct_total + art_dealt;
        let verb = if shooters.len() > 1 {
            "volley".to_string()
        } else {
            match (self.units[shooters[0]].kind, melee[0]) {
                (Kind::Artillery, _) => "bombards".into(),
                (Kind::Cavalry, false) => "fires carbines at".into(),
                (Kind::Cavalry, true) => "sabre-charges (no powder)".into(),
                (Kind::Infantry, false) => "volleys at".into(),
                (Kind::Infantry, true) => "bayonet-charges (no powder)".into(),
            }
        };
        let volley_tag = if shooters.len() >= 2 && (acc_bonus > 0.0 || dmg_mult > 1.0) {
            format!(" [+{:.0}% acc, +{:.0}% dmg volley]", acc_bonus, (dmg_mult - 1.0) * 100.0)
        } else {
            String::new()
        };
        let volley_tag = if max_ranged > 0.0 { format!("{volley_tag} [ranged in +{max_ranged:.0}% acc]") } else { volley_tag };
        // damage share by arm, as the victims could tell from the wounds (musket ball, carbine,
        // round shot): disclosed to the target side, which keeps the last mix in memory
        let out_sum: i32 = arm_out.iter().sum();
        let mix = (out_sum > 0).then(|| arm_out.map(|v| (v as f32 * 100.0 / out_sum as f32).round() as i32));
        let mix_tag = mix.map(|m| format!(" [dmg by arm: inf {}% cav {}% art {}%]", m[0], m[1], m[2])).unwrap_or_default();
        if !self.fogged && mix.is_some() {
            self.mem[(tgt_team - 1) as usize].last_mix = mix;
        }
        let mut m = format!("T{a_team} {} {verb} block ({},{}) [{total} dmg]{volley_tag}{mix_tag}: {}", names.join("+"), blk.0, blk.1, if parts.is_empty() { "no effect".into() } else { parts.join(", ") });
        if powder_used > 0 {
            m += &format!(" [-{powder_used} C powder]");
        }
        if !misses.is_empty() {
            m += &format!(" (missed: {})", misses.join(" "));
        }
        if !dropped.is_empty() {
            m += &format!(" (out of range / no attacks: {})", dropped.iter().map(|d| format!("#{d}")).collect::<Vec<_>>().join(" "));
        }
        // memory: the shooter side counts kills it saw; the target side remembers unseen guns
        let mut mem_note = None;
        if !self.fogged {
            if !self.blind_volley {
                let dead: Vec<Unit> = victims.iter().filter(|&&k| self.units[k].hp <= 0).map(|&k| self.units[k].clone()).collect();
                for v in &dead {
                    self.mem_kill(a_team, v);
                }
            }
            // the target side sees or hears what is fired at it: enemy powder estimate
            self.mem[(tgt_team - 1) as usize].foe_powder_spent += powder_used;
            if n_hidden_art > 0 {
                let share = (total as f32 * n_hidden_art as f32 / shooters.len() as f32).round() as i32;
                mem_note = Some(self.mem_unseen_art(p, tgt_team, blk, share, n_hidden_art, art_hi));
            }
        }
        let foe_line = if self.record {
            let shown: Vec<String> = names.iter().zip(&hidden).map(|(n, &h)| if h { "art#?".to_string() } else { n.clone() }).collect();
            let who = if hidden.iter().all(|&h| h) { "unseen artillery".to_string() } else { shown.join("+") };
            Some(format!("T{a_team} {who} {verb} block ({},{}) [{total} dmg]{volley_tag}{mix_tag}: {}", blk.0, blk.1, if parts.is_empty() { "no effect".into() } else { parts.join(", ") }))
        } else {
            None
        };
        let own_line = if self.blind_volley { format!("T{a_team} {} fires blind into block ({},{}): effect unknown", names.join("+"), blk.0, blk.1) } else { m.clone() };
        self.units.retain(|u| u.hp > 0);
        self.log.push(m.clone());
        if let Some(fl) = foe_line {
            let mut lines = [None, None];
            lines[(a_team - 1) as usize] = Some(own_line);
            lines[(tgt_team - 1) as usize] = Some(fl);
            self.view_tag(lines);
        }
        if let Some(n) = mem_note {
            if self.record {
                self.log_side(tgt_team, n);
            }
        }
        self.check_victory();
        Ok(m)
    }
    /// Group march: every selected unit of the active team that can reach the target block
    /// takes a free slot in it (nearest first); the rest are dropped and spend nothing.
    pub fn do_group_move(&mut self, p: &Params, ids: &[u32], block: (i32, i32)) -> Result<String, String> {
        let mut moved: Vec<String> = vec![];
        let mut dropped: Vec<u32> = vec![];
        for &id in ids {
            let Some(i) = self.idx(id) else { continue };
            let u = &self.units[i];
            if self.block_of(u.x, u.y) == block {
                continue; // already there
            }
            let (ux, uy) = (u.x, u.y);
            let best = self
                .reachable(p, i)
                .into_iter()
                .filter(|&((x, y), _)| self.block_of(x, y) == block)
                .min_by_key(|&((x, y), c)| (c, (x - ux).abs() + (y - uy).abs(), y, x));
            match best {
                Some(((x, y), _)) => {
                    let m = self.do_move(p, id, x, y)?;
                    self.log.pop();
                    moved.push(m.split(" marches").next().unwrap_or("").trim_start_matches(|c: char| c != ' ').trim().to_string());
                }
                None => dropped.push(id),
            }
        }
        if moved.is_empty() {
            return Err("no selected unit can reach that block".into());
        }
        let mut m = format!("T{} group march to block ({},{}): {}", self.active, block.0, block.1, moved.join(", "));
        if !dropped.is_empty() {
            m += &format!(" (cannot reach / no room: {})", dropped.iter().map(|d| format!("#{d}")).collect::<Vec<_>>().join(" "));
        }
        self.log.push(m.clone());
        // each march was already told to the perspective logs one by one
        if self.record {
            self.view_mark = self.log.len();
        }
        Ok(m)
    }
    fn check_victory(&mut self) {
        if self.winner.is_some() {
            return;
        }
        if self.deploying {
            return;
        }
        // reserves still off the field keep their side in the battle
        let alive = |t: u8| self.units.iter().chain(self.reserve.iter()).any(|u| u.team == t);
        self.winner = match (alive(1), alive(2)) {
            (true, true) => None,
            (true, false) => Some(1),
            (false, true) => Some(2),
            (false, false) => Some(0),
        };
        if let Some(w) = self.winner {
            self.win_reason = if w == 0 { "Both armies were destroyed.".into() } else { format!("Every soldier of Team {} was killed.", 3 - w) };
        } else {
            // an army left with only guns and too little powder for one shot cannot fight on;
            // if both are stuck, the one whose powder ran out first loses
            let stuck = |t: u8| {
                let v = self.powder[(t - 1) as usize];
                v >= 0 && v < self.art_cost && !self.units.iter().chain(self.reserve.iter()).any(|u| u.team == t && u.kind != Kind::Artillery)
            };
            let loser = match (stuck(1), stuck(2)) {
                (true, false) => Some(1),
                (false, true) => Some(2),
                (true, true) => match (self.powder_low_at[0], self.powder_low_at[1]) {
                    (Some(a), Some(b)) if a < b => Some(1),
                    (Some(a), Some(b)) if b < a => Some(2),
                    _ => Some(0),
                },
                _ => None,
            };
            if let Some(l) = loser {
                if l == 0 {
                    self.winner = Some(0);
                    self.win_reason = "Both armies ran out of gunpowder with only artillery left.".into();
                } else {
                    self.winner = Some(3 - l);
                    self.win_reason = format!("Team {l} ran out of gunpowder with only artillery left.");
                }
            }
        }
        if let Some(w) = self.winner {
            self.log.push(if w == 0 { format!("A draw. {}", self.win_reason) } else { format!("Team {w} is victorious! {}", self.win_reason) });
        }
    }

    pub fn end_turn(&mut self, p: &Params) {
        if self.winner.is_some() {
            return;
        }
        // the side that just moved feeds every soldier it has (field and reserve)
        let done = self.active;
        let fi = (done - 1) as usize;
        if self.food[fi] >= 0 {
            let eaten = self.food_per_turn(done);
            self.food[fi] = (self.food[fi] - eaten).max(0);
            if self.food[fi] == 0 {
                self.winner = Some(3 - done);
                self.win_reason = format!("Team {done} ran out of food.");
                self.log.push(format!("Team {} is victorious! {}", 3 - done, self.win_reason));
                return;
            }
        }
        self.active = if self.active == 1 { 2 } else { 1 };
        if self.active == 1 {
            self.turn += 1;
        }
        self.pool[(self.active - 1) as usize] = p.team(self.active, "leadership").max(0);
        self.placed_turn[(self.active - 1) as usize] = 0;
        let a = self.active;
        for u in self.units.iter_mut().filter(|u| u.team == a) {
            u.traveled = 0;
            u.attacks = 0;
            u.spent = 0;
        }
        // field recovery (Natives): wounded soldiers on the field regain 1 HP every few turns
        let heal = self.nat[(a - 1) as usize].heal_every;
        if heal > 0 && self.turn % heal == 0 {
            let bonus = self.nat[(a - 1) as usize].hp;
            let mut healed = 0;
            for u in self.units.iter_mut().filter(|u| u.team == a) {
                let max = (Self::stats(p, a, u.kind).0 + bonus).max(1);
                if u.hp < max {
                    u.hp += 1;
                    healed += 1;
                }
            }
            if healed > 0 {
                self.log.push(format!("T{a}: {healed} wounded soldier(s) recover 1 HP"));
            }
        }
        if self.turn as i32 > p.i("max_turns") {
            self.winner = Some(0);
            self.win_reason = "The turn limit was reached.".into();
            self.log.push("Turn limit reached - a draw.".into());
        } else {
            self.log.push(format!("Turn {}: team {} to move", self.turn, self.active));
        }
        self.ai_hold.clear();
        self.mx_queue = [vec![], vec![]];
        self.acts.clear(); // actions are recorded for replay within a turn
        if !self.fogged {
            let mut notes = self.mem_sightings(p);
            if Self::fog_on(p) && matches!(self.ai_style_of(p, a), 11 | 3) {
                // Marshal and Gunline: a suspected gun lane that stayed silent all enemy turn is cleared
                notes.extend(self.mem_lane_silence(p, a).into_iter().map(|n| (a, n)));
            }
            if Self::fog_on(p) {
                // the side about to move: the enemy just had a turn, so it may have advanced
                self.occ_flow(a);
                self.occ_spot(p, 1);
                self.occ_spot(p, 2);
            }
            if self.record && Self::fog_on(p) {
                for (t, n) in notes {
                    self.log_side(t, n);
                }
                let s = self.mem[(a - 1) as usize].summary(self.turn);
                self.view_note(a, format!("T{a} {s}"));
                let o = self.occ_summary(a);
                self.view_note(a, format!("T{a} {o}"));
                let tl = self.truth_line(p, a);
                self.log_full_only(tl);
            }
        }
    }

}

/// Fog of war: a team sees enemies within `fog_range` blocks (Chebyshev, footprint to
/// footprint) of any of its units on the field. The AI decides on a fog view.
impl Battle {
    pub fn fog_on(p: &Params) -> bool {
        p.i("fog_of_war") != 0
    }
    /// Block distance (max of |dx|, |dy|) between two footprints.
    fn block_gap(&self, a: &Unit, b: &Unit) -> i32 {
        squares_at(a.kind, a.x, a.y)
            .flat_map(|q| squares_at(b.kind, b.x, b.y).map(move |r| (q, r)))
            .map(|(q, r)| {
                let (bq, br) = (self.block_of(q.0, q.1), self.block_of(r.0, r.1));
                (bq.0 - br.0).abs().max((bq.1 - br.1).abs())
            })
            .min()
            .unwrap_or(i32::MAX)
    }
    /// Can `team` see unit `v`? Own units and everything with fog off are always seen.
    pub fn sees(&self, p: &Params, team: u8, v: &Unit) -> bool {
        if !Self::fog_on(p) || v.team == team {
            return true;
        }
        let r = p.i("fog_range").max(0);
        self.units.iter().any(|u| u.team == team && self.block_gap(u, v) <= r)
    }
    /// Copy of the battle as `team` sees it: hidden enemy units are removed. Actions taken on
    /// the copy are recorded for `replay`.
    pub fn fog_view(&self, p: &Params, team: u8) -> Battle {
        let mut v = self.clone();
        if let Some(blk) = self.units.iter().find(|u| u.team != team && self.sees(p, team, u)).map(|u| self.block_of(u.x, u.y)) {
            v.last_contact[(team - 1) as usize] = Some(blk);
        }
        v.units.retain(|u| self.sees(p, team, u));
        v.fogged = true;
        v.record = false;
        v.views = Default::default();
        v.acts.clear();
        v
    }
    /// Replays actions decided on a fog view. A march blocked by an enemy hidden in the fog
    /// halts the side (returns false); other failures are skipped.
    pub(crate) fn replay(&mut self, p: &Params, acts: &[Act]) -> bool {
        let mut any = false;
        for a in acts {
            let ok = match a {
                Act::Move(id, x, y) => {
                    if self.do_move(p, *id, *x, *y).is_err() {
                        self.log.push(format!("T{} #{id} halts: enemy contact in the fog", self.active));
                        // Re-plan fresh on the next step now that hidden contact has been found.
                        self.mx_queue[(self.active - 1) as usize].clear();
                        return any;
                    }
                    true
                }
                Act::Volley(ids, t) => self.do_volley(p, ids, *t).is_ok(),
                Act::Deploy(id, x, y) => self.deploy(p, *id, *x, *y).is_ok(),
                Act::BlindFire(ids, block) => self.do_blind_fire(p, ids, *block).is_ok(),
            };
            any |= ok;
        }
        any
    }
    /// Runs `f` for the active team on its fog view (fog on) and replays what it did, or
    /// directly on the battle (fog off, or already a view).
    pub(crate) fn fogged_ai(&mut self, p: &Params, f: impl FnOnce(&mut Battle) -> bool) -> bool {
        if !Self::fog_on(p) || self.fogged {
            return f(self);
        }
        let mut v = self.fog_view(p, self.active);
        let n0 = v.log.len();
        let r = f(&mut v);
        // keep the AI's own notes (e.g. Marshal's plan of the turn) in the real log
        for l in v.log[n0.min(v.log.len())..].iter().filter(|l| l.contains("Marshal plan") || l.contains(" [AI] ")) {
            self.log.push(l.clone());
        }
        self.ai_hold = v.ai_hold.clone();
        self.ai_plan = v.ai_plan;
        self.mx_queue = v.mx_queue;
        self.st = v.st;
        self.auto_turn = v.auto_turn;
        self.last_contact = v.last_contact;
        self.mx_master = v.mx_master;
        self.rabble_trait = v.rabble_trait;
        self.rabble_mood = v.rabble_mood;
        self.gl = v.gl;
        r && self.replay(p, &v.acts)
    }
}

/// Deployment phase and reserves (docs/BATTLE.md, "Deployment and reserves").
/// Row 1 = the block row at a team's own edge, row 2 = the one in front of it.
impl Battle {
    /// Deployment row (1 = own edge) of square row `y` for `team`.
    pub fn row_of(&self, team: u8, y: i32) -> i32 {
        let by = y.div_euclid(self.bh);
        if team == 1 {
            by + 1
        } else {
            self.rows / self.bh - by
        }
    }
    fn ridx(&self, id: u32) -> Option<usize> {
        self.reserve.iter().position(|u| u.id == id)
    }
    pub fn any_unit(&self, id: u32) -> Option<&Unit> {
        self.units.iter().chain(self.reserve.iter()).find(|u| u.id == id)
    }
    fn reserve_cap(p: &Params, total: usize) -> usize {
        (p.get("reserve_max_frac").clamp(0.0, 1.0) * total as f32 + 1e-4).floor() as usize
    }

    /// Start the pre-battle deployment phase: every unit goes to its team's reserve.
    pub fn begin_deployment(&mut self) {
        let mut all: Vec<Unit> = self.units.drain(..).chain(self.reserve.drain(..)).collect();
        all.sort_by_key(|u| u.id);
        for mut u in all {
            u.x = -1;
            u.y = -1;
            self.reserve.push(u);
        }
        self.deploying = true;
        self.winner = None;
        self.log.push("Deployment: place units in rows 1-2 (row 1 = your edge); the rest stay in reserve.".into());
    }

    /// End the deployment phase and begin the battle.
    pub fn finish_deployment(&mut self, p: &Params) -> Result<String, String> {
        if !self.deploying {
            return Err("not in deployment".into());
        }
        for t in [1u8, 2] {
            let total = self.units.iter().chain(self.reserve.iter()).filter(|u| u.team == t).count();
            let res = self.reserve.iter().filter(|u| u.team == t).count();
            if res > Self::reserve_cap(p, total) {
                return Err(format!("Team {t} keeps {res} in reserve, max {}", Self::reserve_cap(p, total)));
            }
            self.start_count[(t - 1) as usize] = total;
        }
        self.deploying = false;
        self.turn = 1;
        self.active = 1;
        self.placed_turn = [0; 2];
        self.auto_turn = [0; 2];
        self.pool = [p.team(1, "leadership").max(0), p.team(2, "leadership").max(0)];
        self.reset_powder(p);
        for u in self.units.iter_mut() {
            u.traveled = 0;
            u.attacks = 0;
            u.spent = 0;
        }
        self.check_victory();
        let m = format!("Battle begins ({} / {} in reserve). Team 1 (blue) to move.", self.reserve.iter().filter(|u| u.team == 1).count(), self.reserve.iter().filter(|u| u.team == 2).count());
        self.log.push(m.clone());
        Ok(m)
    }

    /// Why unit `id` may not stand with its head at (x, y) as a deployment / reserve placement.
    pub fn deploy_check(&self, p: &Params, id: u32, x: i32, y: i32) -> Result<(), String> {
        let u = self.any_unit(id).ok_or("no such unit")?;
        let (team, kind) = (u.team, u.kind);
        if self.deploying {
            // pre-battle: any unit (reserve or already placed) into rows 1-2
        } else {
            if self.winner.is_some() {
                return Err("battle is over".into());
            }
            if self.ridx(id).is_none() {
                return Err("unit is not in reserve".into());
            }
            if team != self.active {
                return Err("not this team's turn".into());
            }
            let cap = p.i("place_per_turn");
            if cap > 0 && self.placed_turn[(team - 1) as usize] >= cap {
                return Err(format!("placement limit {cap} per turn reached"));
            }
            if self.pool() < p.i("place_cost").max(0) {
                return Err("not enough leadership to place".into());
            }
        }
        let max_row = if self.deploying { 2 } else { 1 };
        if !squares_at(kind, x, y).all(|(_, sy)| (1..=max_row).contains(&self.row_of(team, sy))) {
            return Err(if self.deploying { "deploy only in rows 1-2".into() } else { "reserves enter only on row 1".into() });
        }
        if !self.fits(kind, x, y, id) {
            return Err("square not free (or footprint crosses a block edge)".into());
        }
        if !self.deploying && p.i("no_place_adjacent_enemy") != 0 {
            let b = self.block_of(x, y);
            let near = self.units.iter().any(|v| v.team != team && squares_at(v.kind, v.x, v.y).any(|(sx, sy)| {
                let e = self.block_of(sx, sy);
                (e.0 - b.0).abs() <= 1 && (e.1 - b.1).abs() <= 1
            }));
            if near {
                return Err("enemy in or next to that block".into());
            }
        }
        Ok(())
    }

    /// Valid head squares for unit `id` (deployment rows or, in battle, row 1).
    pub fn deploy_slots(&self, p: &Params, id: u32) -> Vec<(i32, i32)> {
        let mut out = vec![];
        for y in 0..self.rows {
            for x in 0..self.cols {
                if self.deploy_check(p, id, x, y).is_ok() {
                    out.push((x, y));
                }
            }
        }
        out
    }

    /// Place (or, during deployment, reposition) unit `id` with its head at (x, y).
    pub fn deploy(&mut self, p: &Params, id: u32, x: i32, y: i32) -> Result<String, String> {
        let r = self.deploy_raw(p, id, x, y);
        if r.is_ok() {
            self.acts.push(Act::Deploy(id, x, y));
        }
        r
    }

    fn deploy_raw(&mut self, p: &Params, id: u32, x: i32, y: i32) -> Result<String, String> {
        self.deploy_check(p, id, x, y)?;
        let mut u = match self.ridx(id) {
            Some(r) => self.reserve.remove(r),
            None => {
                let i = self.idx(id).ok_or("no such unit")?;
                self.units.remove(i)
            }
        };
        u.x = x;
        u.y = y;
        u.traveled = 0;
        u.attacks = 0;
        u.spent = 0;
        let mut cost = 0;
        if !self.deploying {
            cost = p.i("place_cost").max(0);
            self.pool[(u.team - 1) as usize] -= cost;
            self.placed_turn[(u.team - 1) as usize] += 1;
            if p.i("place_acts_immediately") == 0 {
                u.spent = p.cati(&[u.kind.key(), "_budget"]).max(1);
            }
        }
        let m = format!("T{} {} #{} {} ({x},{y}){}", u.team, u.kind.name(), u.id, if self.deploying { "deployed at" } else { "enters the field at" }, if cost > 0 { format!(" [-{cost}]") } else { String::new() });
        self.units.push(u);
        self.log.push(m.clone());
        Ok(m)
    }

    /// Deployment phase only: send a placed unit back to reserve.
    pub fn undeploy(&mut self, id: u32) -> Result<String, String> {
        if !self.deploying {
            return Err("units can only be sent back to reserve before the battle".into());
        }
        let i = self.idx(id).ok_or("unit is not on the field")?;
        let mut u = self.units.remove(i);
        u.x = -1;
        u.y = -1;
        let m = format!("T{} {} #{} back to reserve", u.team, u.kind.name(), u.id);
        self.reserve.push(u);
        self.reserve.sort_by_key(|u| u.id);
        self.log.push(m.clone());
        Ok(m)
    }

}

thread_local! {
    /// RNG state (per thread; 0 = not seeded yet, seeded from the clock on first use).
    static RNG_STATE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// true (default): every roll (damage, accuracy, AI choices) draws fresh hardware entropy,
    /// so the same position never plays out predictably. `seed_rng` switches it off.
    static ENTROPY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static ENTROPY_CTR: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Platform entropy source used when RDRAND is absent (the browser build sets it).
    static ENTROPY_HOOK: std::cell::Cell<Option<fn() -> Option<u64>>> = const { std::cell::Cell::new(None) };
}

/// Install a platform entropy source for `hw_entropy_u64` (wasm: browser crypto).
#[allow(dead_code)]
pub(crate) fn set_entropy_hook(f: fn() -> Option<u64>) {
    ENTROPY_HOOK.with(|h| h.set(Some(f)));
}

/// Seed the battle RNG (used by the headless engine for deterministic auto-resolve, and by
/// tests): rolls become a reproducible xorshift sequence instead of hardware entropy.
#[allow(dead_code)]
pub fn seed_rng(seed: u64) {
    RNG_STATE.with(|s| s.set(seed | 1));
    ENTROPY.with(|e| e.set(false));
}

/// Switch hardware entropy on/off without reseeding (Marshal's look-ahead).
#[allow(dead_code)]
pub(crate) fn set_entropy(on: bool) {
    ENTROPY.with(|e| e.set(on));
}

fn arm_ix(k: Kind) -> usize {
    match k {
        Kind::Infantry => 0,
        Kind::Cavalry => 1,
        Kind::Artillery => 2,
    }
}

/// Is the RNG drawing hardware entropy (no `seed_rng` call on this thread)?
#[allow(dead_code)]
pub fn entropy_on() -> bool {
    ENTROPY.with(|e| e.get())
}

/// 64 fresh random bits: the CPU's hardware generator (RDRAND) where present; otherwise the
/// clock mixed with a counter through splitmix64 (wasm, CPUs without RDRAND).
fn hw_entropy_u64() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("rdrand") {
            let mut v = 0u64;
            for _ in 0..10 {
                // SAFETY: the rdrand feature was detected at runtime just above
                if unsafe { std::arch::x86_64::_rdrand64_step(&mut v) } == 1 {
                    return v;
                }
            }
        }
    }
    // wasm (battle.wasm): the browser's crypto.getRandomValues, installed by main.rs
    if let Some(v) = ENTROPY_HOOK.with(|h| h.get()).and_then(|f| f()) {
        return v;
    }
    let c = ENTROPY_CTR.with(|k| {
        let n = k.get().wrapping_add(1);
        k.set(n);
        n
    });
    // native without RDRAND: SipHash keyed by OS randomness (std seeds RandomState from the OS)
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(c);
        h.write_u64(clock_seed());
        return h.finish();
    }
    // last resort (wasm page without the crypto hook): clock mixed with the counter
    #[allow(unreachable_code)]
    let c = ENTROPY_CTR.with(|k| {
        let n = k.get().wrapping_add(1);
        k.set(n);
        n
    });
    let mut z = clock_seed() ^ c.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (&c as *const u64 as u64);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A clock reading to seed the RNG with, valid on every target this file is compiled into
/// (`battle`, `battle_ai_lab`, the engine's wasm-targeted `age_of_colonials`): plain
/// `std::time::SystemTime::now()` compiles everywhere but panics at runtime on
/// `wasm32-unknown-unknown` (no OS clock there), so wasm reads the JS clock through miniquad's
/// `date::now()` (this crate already depends on macroquad, which re-exports miniquad) instead.
#[cfg(not(target_arch = "wasm32"))]
fn clock_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1
}
#[cfg(target_arch = "wasm32")]
fn clock_seed() -> u64 {
    ((macroquad::miniquad::date::now() * 1e9) as u64) | 1
}

/// Small xorshift RNG for damage spread (seeded from the clock once unless `seed_rng` was called).
pub fn rand_below(n: usize) -> usize {
    if ENTROPY.with(|e| e.get()) {
        return (hw_entropy_u64() % n.max(1) as u64) as usize;
    }
    let mut x = RNG_STATE.with(|s| s.get());
    if x == 0 {
        x = clock_seed();
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    RNG_STATE.with(|s| s.set(x));
    (x % n.max(1) as u64) as usize
}

pub fn rand01() -> f32 {
    rand_below(1_000_000) as f32 / 1_000_000.0
}

thread_local! {
    /// Every AI decision roll (all scripts: plan votes, gun-lane votes, ties, blind-fire
    /// doctrine, volley chance, deployment layout) draws hardware entropy even while the battle
    /// RNG is seeded; only the combat dice (accuracy, damage spread) keep the seeded sequence.
    static AI_HW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[allow(dead_code)]
pub fn set_ai_entropy(on: bool) {
    AI_HW.with(|m| m.set(on));
}

/// AI decision dice: hardware entropy when `set_ai_entropy(true)`, else the battle RNG.
pub fn ai_rand_below(n: usize) -> usize {
    if AI_HW.with(|m| m.get()) {
        return (hw_entropy_u64() % n.max(1) as u64) as usize;
    }
    rand_below(n)
}

/// Always hardware entropy, whatever the seeding (UI random pickers).
#[allow(dead_code)]
pub fn hw_below(n: usize) -> usize {
    (hw_entropy_u64() % n.max(1) as u64) as usize
}

pub fn ai_rand01() -> f32 {
    ai_rand_below(1_000_000) as f32 / 1_000_000.0
}

/// Round up (ceil); anything above 0 deals at least 1, 0 or less is a miss.
pub fn round_up(v: f32) -> i32 {
    // tiny epsilon so float noise like 3.0000002 doesn't become 4
    (v - 1e-4).max(0.0).ceil() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_unit(id: u32, team: u8, kind: Kind, hp: i32, x: i32, y: i32) -> Unit {
        Unit { id, team, kind, hp, x, y, traveled: 0, attacks: 0, spent: 0, off_mod: 0, def_mod: 0, acc_mod: 0, ammo: -1 }
    }

    #[test]
    fn strategist_votes_its_team_2_deployment_and_uses_both_rows() {
        let mut p = Params::defaults();
        for t in [1, 2] {
            p.set(&format!("t{t}_ai"), 1.0);
            p.set(&format!("t{t}_ai_style"), 14.0);
        }
        seed_rng(4);
        let (mut plans, mut row1, mut row2) = (std::collections::HashSet::new(), 0, 0);
        for _ in 0..120 {
            let mut b = Battle::new(&p);
            b.begin_deployment();
            b.auto_place(&p, 2).unwrap();
            let l = b.log.iter().find(|l| l.contains("Strategist vote")).expect("vote in the log").clone();
            plans.insert(l.split("vote: ").nth(1).unwrap().split(" (").next().unwrap().to_string());
            let field: Vec<&Unit> = b.units.iter().filter(|u| u.team == 2).collect();
            assert!(!field.is_empty());
            assert_eq!(field.len() + b.reserve.iter().filter(|u| u.team == 2).count(), 24);
            row1 += field.iter().filter(|u| b.row_of(2, u.y) == 1).count();
            row2 += field.iter().filter(|u| b.row_of(2, u.y) == 2).count();
        }
        assert_eq!(plans.len(), 5, "{plans:?}");
        assert!(row1 > 100 && row2 > 100, "neither row may be a safe bet: {row1} / {row2}");
    }

    #[test]
    fn hashed_parameter_lookup_matches_the_table() {
        for d in DEFAULTS {
            assert_eq!(Params::index(d.0), DEFAULTS.iter().position(|x| x.0 == d.0), "{}", d.0);
        }
        assert_eq!(Params::index("no_such_key"), None);
        let p = Params::defaults();
        assert_eq!(p.cat(&["inf", "_lv", Params::dig(4), "_hp"]), p.get("inf_lv4_hp"));
    }

    #[test]
    fn horse_entering_a_block_gets_a_column_from_free_alignment() {
        let p = Params::defaults();
        // block (0,1) = squares x 0-2, y 2-3: four infantry leave (0,3) and (1,2) free, no free column
        let units = vec![
            mk_unit(1, 1, Kind::Cavalry, 7, 0, 0),
            mk_unit(2, 1, Kind::Infantry, 7, 0, 2),
            mk_unit(3, 1, Kind::Infantry, 7, 1, 3),
            mk_unit(4, 1, Kind::Infantry, 7, 2, 2),
            mk_unit(5, 1, Kind::Infantry, 7, 2, 3),
            mk_unit(11, 2, Kind::Infantry, 7, 0, 17),
        ];
        let mut b = custom_battle(&p, units);
        assert!(b.reachable(&p, 0).contains_key(&(1, 2)), "the horse may enter the block via free alignment");
        b.do_move(&p, 1, 1, 2).expect("move with realignment");
        let mut squares = std::collections::HashSet::new();
        for u in &b.units {
            for s in squares_at(u.kind, u.x, u.y) {
                assert!(squares.insert(s), "two units on square {s:?}");
            }
        }
        assert_eq!((b.units[0].x, b.units[0].y), (1, 2));
        assert!(b.units[1..5].iter().all(|u| b.block_of(u.x, u.y) == (0, 1)), "infantry stay in their block");
        // a full block (five infantry + nothing to spare) still refuses the horse
        let units = vec![
            mk_unit(1, 1, Kind::Cavalry, 7, 0, 0),
            mk_unit(2, 1, Kind::Infantry, 7, 0, 2),
            mk_unit(3, 1, Kind::Infantry, 7, 1, 3),
            mk_unit(4, 1, Kind::Infantry, 7, 2, 2),
            mk_unit(5, 1, Kind::Infantry, 7, 2, 3),
            mk_unit(6, 1, Kind::Infantry, 7, 0, 3),
            mk_unit(11, 2, Kind::Infantry, 7, 0, 17),
        ];
        let b = custom_battle(&p, units);
        assert!(!b.reachable(&p, 0).keys().any(|q| b.block_of(q.0, q.1) == (0, 1)), "one free square is not room for a horse");
    }

    #[test]
    fn gunline_places_three_guns_per_lane_and_team_2_holds_two_to_four_back() {
        for _ in 0..10 {
            let mut p = Params::defaults();
            p.set("t1_ai", 1.0);
            p.set("t2_ai", 1.0);
            p.set("t1_ai_style", 3.0);
            p.set("t2_ai_style", 3.0);
            let mut b = Battle::new(&p);
            b.begin_deployment();
            b.auto_place(&p, 1).unwrap();
            b.auto_place(&p, 2).unwrap();
            let per_lane = |team: u8, l: i32| b.units.iter().filter(|u| u.team == team && u.kind == Kind::Artillery && b.block_of(u.x, u.y).0 == l).count();
            assert!((0..3).all(|l| per_lane(1, l) == 0 || per_lane(1, l) == 3), "team 1: 3 guns per lane");
            assert_eq!(b.units.iter().filter(|u| u.team == 1 && u.kind == Kind::Artillery).count(), 6);
            let held = b.reserve.iter().filter(|u| u.team == 2 && u.kind == Kind::Artillery).count();
            assert!((2..=4).contains(&held), "team 2 holds 2-4 guns back, held {held}");
            assert!((0..3).all(|l| per_lane(2, l) <= 3), "team 2: at most 3 guns per lane");
            assert!(b.units.iter().filter(|u| u.kind != Kind::Artillery).count() == 36, "all foot and horse deploy");
        }
    }

    #[test]
    fn artillery_ranging_builds_per_block_alternates_forgets_and_resets_on_move() {
        let p = Params::defaults();
        let units = vec![mk_unit(1, 1, Kind::Artillery, 6, 0, 0), mk_unit(11, 2, Kind::Infantry, 7, 0, 17)];
        let mut b = custom_battle(&p, units);
        let (r1, r2) = ((0, 8), (0, 7));
        // first shot at a block: no bonus; each later turn on it +20, up to 3 steps (+60)
        for (turn, want) in [(1u32, 0.0f32), (2, 20.0), (3, 40.0), (4, 60.0), (5, 60.0)] {
            b.turn = turn;
            assert_eq!(b.ranging_bonus(&p, 1, r1), want, "turn {turn}");
            b.ranging_fired(&p, 1, r1);
        }
        // alternating rows: each row keeps its own count (a gap of 2 turns is still remembered)
        b.ranging.clear();
        let mut got = vec![];
        for turn in 1..=7u32 {
            b.turn = turn;
            let blk = if turn % 2 == 1 { r1 } else { r2 };
            got.push(b.ranging_bonus(&p, 1, blk));
            b.ranging_fired(&p, 1, blk);
        }
        assert_eq!(got, vec![0.0, 0.0, 20.0, 20.0, 40.0, 40.0, 60.0]);
        // three turns without firing at a block (forget = 2): its aim is gone
        b.turn = 10;
        assert_eq!(b.ranging_bonus(&p, 1, r1), 0.0);
        // moving the gun forgets every block
        b.turn = 8;
        assert!(b.ranging_bonus(&p, 1, r1) > 0.0);
        b.pool = [9, 9];
        let to = b.reachable(&p, 0).into_keys().next().unwrap();
        b.do_move(&p, 1, to.0, to.1).unwrap();
        assert_eq!(b.ranging_bonus(&p, 1, r1), 0.0);
        assert_eq!(b.ranging_bonus(&p, 1, r2), 0.0);
    }

    #[test]
    fn guns_fire_forward_only_by_default_sideways_when_art_straight_is_1() {
        let mut p = Params::defaults();
        // gun in lane 0, an enemy two lanes over in the same block row (2 blocks: in range)
        let units = vec![mk_unit(1, 1, Kind::Artillery, 6, 0, 0), mk_unit(11, 2, Kind::Infantry, 7, 6, 0), mk_unit(12, 2, Kind::Infantry, 7, 0, 6)];
        let b = custom_battle(&p, units.clone());
        let tg: Vec<u32> = b.targets(&p, 0).iter().map(|&j| b.units[j].id).collect();
        assert_eq!(tg, vec![12], "forward only: the enemy ahead in its lane, not the one to the side");
        assert!(!b.clone().do_blind_fire(&p, &[1], (2, 0)).is_ok(), "no sideways blind fire either");
        p.set("art_straight", 1.0);
        let b = custom_battle(&p, units);
        let mut tg: Vec<u32> = b.targets(&p, 0).iter().map(|&j| b.units[j].id).collect();
        tg.sort();
        assert_eq!(tg, vec![11, 12], "art_straight 1: along the row as well");
    }

    fn custom_battle(p: &Params, units: Vec<Unit>) -> Battle {
        Battle {
            cols: p.i("blocks_x") * p.i("block_w"),
            rows: p.i("blocks_y") * p.i("block_h"),
            bw: p.i("block_w"),
            bh: p.i("block_h"),
            by_block: p.i("move_by_block") != 0,
            range_blocks: p.i("range_in_blocks") != 0,
            units,
            turn: 1,
            active: 1,
            pool: [p.team(1, "leadership"), p.team(2, "leadership")],
            winner: None,
            win_reason: String::new(),
            powder: [-1; 2],
            powder_start: [-1; 2],
            food: [-1; 2],
            food_start: [-1; 2],
            eat_per: [1; 2],
            nat: [NationTraits::NONE; 2],
            art_cost: Battle::powder_cost(p, Kind::Artillery),
            powder_low_at: [None; 2],
            log: vec![],
            reserve: vec![],
            deploying: false,
            auto_reinforce: [false; 2],
            placed_turn: [0; 2],
            auto_turn: [0; 2],
            start_count: [0; 2],
            ai_plan: [(0, -1); 2],
            st: Default::default(),
            mx_queue: [vec![], vec![]],
            last_contact: [None, None],
            mx_master: [0, 0],
            rabble_trait: vec![],
            rabble_mood: vec![],
            gl: [GlState::default(); 2],
            ranging: vec![],
            fogged: false,
            acts: vec![],
            mem: Default::default(),
            record: false,
            views: Default::default(),
            view_mark: 0,
            blind_volley: false,
            explain: false,
            ai_hold: vec![],
        }
    }

    #[test]
    fn volley_six_simultaneous_stronger_than_six_singles() {
        let mut p = Params::defaults();
        p.set("blocks_x", 3.0);
        p.set("blocks_y", 4.0);
        p.set("t1_level", 4.0);
        p.set("t2_level", 4.0);
        p.set("t1_leadership", 20.0);

        // Verify diminishing returns & cap on volley_bonuses
        assert_eq!(Battle::volley_bonuses(&p, 1), (0.0, 1.0));
        let (a2, d2) = Battle::volley_bonuses(&p, 2);
        let (a3, d3) = Battle::volley_bonuses(&p, 3);
        let (a4, d4) = Battle::volley_bonuses(&p, 4);
        let (a6, d6) = Battle::volley_bonuses(&p, 6);
        let (a200, d200) = Battle::volley_bonuses(&p, 200);
        assert!(a2 > 0.0 && a3 > a2 && a4 > a3 && a6 > a4);
        assert!(d2 > 1.0 && d3 > d2 && d4 > d3 && d6 > d4);
        // Diminishing marginal gain per added shooter: (1->2) > (2->3) > (4->6)/2
        assert!((d2 - 1.0) > (d3 - d2));
        assert!((d3 - d2) > (d6 - d4) / 2.0);
        assert!((a2 - 0.0) > (a3 - a2));
        // Capped at volley_bonus_cap (0.60 -> +60% acc, 1.60x dmg)
        assert!((a200 - 60.0).abs() < 1e-4);
        assert!((d200 - 1.60).abs() < 1e-4);

        let run_case = |simultaneous: bool, seed: u64| -> (i32, String) {
            seed_rng(seed);
            let mut units = vec![];
            for idx in 0..6 {
                units.push(mk_unit(idx + 1, 1, Kind::Infantry, 7, (idx % 3) as i32, (idx / 3) as i32));
            }
            for idx in 0..6 {
                units.push(mk_unit(10 + idx + 1, 2, Kind::Infantry, 7, (idx % 3) as i32, 2 + (idx / 3) as i32));
            }
            let mut b = custom_battle(&p, units);
            let hp_before: i32 = b.units.iter().filter(|u| u.team == 2).map(|u| u.hp).sum();
            let last_log = if simultaneous {
                b.do_volley(&p, &[1, 2, 3, 4, 5, 6], 11).unwrap()
            } else {
                let mut msg = String::new();
                for sid in 1..=6 {
                    let tid = b.units.iter().find(|u| u.team == 2).unwrap().id;
                    msg = b.do_attack(&p, sid, tid).unwrap();
                }
                msg
            };
            let hp_after: i32 = b.units.iter().filter(|u| u.team == 2).map(|u| u.hp).sum();
            (hp_before - hp_after, last_log)
        };

        let mut total_single = 0;
        let mut total_volley = 0;
        let trials = 50;
        for t in 1..=trials {
            let seed = 1000 + t * 7919;
            let (ds, _) = run_case(false, seed);
            let (dv, log) = run_case(true, seed);
            total_single += ds;
            total_volley += dv;
            if t == 1 {
                assert!(log.contains("volley"), "expected volley in log: {log}");
                assert!(log.contains("acc") && log.contains("dmg volley"), "expected bonus tag in log: {log}");
            }
        }
        assert!(total_volley > total_single * 3 / 2, "6-shot volley total ({total_volley}) should substantially exceed 6 singles ({total_single})");
    }

    #[test]
    fn mixed_arms_volley_counts_every_unit_and_cavalry_spends_carbine_powder() {
        let p = Params::defaults();
        // infantry + cavalry + artillery all join one coordinated attack
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 4, 0, 4),
            mk_unit(2, 1, Kind::Cavalry, 6, 1, 4),
            mk_unit(3, 1, Kind::Artillery, 3, 0, 0),
            mk_unit(11, 2, Kind::Infantry, 40, 0, 6),
        ];
        let mut b = custom_battle(&p, units);
        b.pool = [9, 9];
        b.reset_powder(&p);
        let log = b.do_volley(&p, &[1, 2, 3], 11).unwrap();
        assert!(log.contains("inf#1") && log.contains("cav#2") && log.contains("art#3"), "{log}");
        assert!(log.contains("acc") && log.contains("dmg volley"), "{log}");
        // every shot draws from the one army reserve; every unit mirrors it
        assert_eq!(b.powder[0], 600 - 12);
        assert!(b.units.iter().filter(|u| u.team == 1).all(|u| u.ammo == 588));
        assert!(log.contains("-12 C powder"), "{log}");
        // with the reserve empty a gun cannot fire; cavalry still sabre-charges
        b.end_turn(&p);
        b.end_turn(&p);
        b.set_powder(1, 0);
        let a = b.idx(3).unwrap();
        assert!(b.targets(&p, a).is_empty());
        let log = b.do_attack(&p, 2, 11).unwrap();
        assert!(log.contains("sabre-charges"), "{log}");
        assert_eq!(b.powder[0], 0);
    }

    #[test]
    fn melee_without_powder_hits_for_half_and_80_percent_on_guns() {
        let p = Params::defaults();
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 4, 0, 4),
            mk_unit(11, 2, Kind::Infantry, 40, 0, 6),
            mk_unit(12, 2, Kind::Artillery, 40, 3, 6),
        ];
        for (tgt, frac) in [(11u32, 0.5f32), (12, 0.8)] {
            let mut b = custom_battle(&p, units.clone());
            b.pool = [9, 9];
            b.reset_powder(&p);
            b.set_powder(1, 0);
            let (i, j) = (b.idx(1).unwrap(), b.idx(tgt).unwrap());
            if !b.targets(&p, i).contains(&j) {
                continue; // gun crew not in reach in this layout
            }
            let want = ((Battle::damage(&p, &b.units[i], &b.units[j]) as f32 * frac + 0.5).floor() as i32).max(1);
            let hp0 = b.units[j].hp;
            b.do_attack(&p, 1, tgt).unwrap();
            let j = b.idx(tgt).unwrap();
            assert_eq!(hp0 - b.units[j].hp, want, "melee never misses; target {tgt}");
        }
    }

    #[test]
    fn holding_scripts_wait_in_fog_searching_scripts_advance() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 1.0);
        p.set("fog_range", 1.0);
        for (style, moves) in [(6.0, false), (2.0, true), (10.0, true)] {
            p.set("t1_ai_style", style);
            let units = vec![mk_unit(1, 1, Kind::Infantry, 7, 0, 0), mk_unit(2, 1, Kind::Cavalry, 7, 3, 0), mk_unit(11, 2, Kind::Infantry, 7, 0, 17)];
            let mut b = custom_battle(&p, units);
            b.ai_turn(&p);
            let moved = b.units.iter().any(|u| u.team == 1 && u.y > 0);
            assert_eq!(moved, moves, "style {style}: searching in fog should be {moves}: {}", b.log.join(" | "));
        }
    }

    #[test]
    fn general_moves_cavalry_in_for_a_planned_volley() {
        let mut p = Params::defaults();
        p.set("blocks_y", 4.0);
        p.set("fog_of_war", 0.0);
        p.set("t1_ai_style", 10.0);
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 7, 0, 2),
            mk_unit(2, 1, Kind::Infantry, 7, 1, 2),
            mk_unit(3, 1, Kind::Cavalry, 11, 3, 0),
            mk_unit(4, 1, Kind::Cavalry, 11, 4, 0),
            mk_unit(11, 2, Kind::Infantry, 7, 0, 4),
            mk_unit(12, 2, Kind::Infantry, 7, 1, 4),
        ];
        let mut b = custom_battle(&p, units);
        b.pool = [9, 9];
        seed_rng(7);
        assert!(b.ai_step(&p));
        let log = b.log.join("\n");
        assert!(log.contains("marches"), "a horse unit should move in first: {log}");
        assert!(b.log.iter().any(|l| l.contains("volley") && l.contains("cav#")), "cavalry should join the volley: {log}");
        let fired = b.units.iter().filter(|u| u.team == 1 && u.attacks > 0).count();
        assert!(fired >= 3, "at least 3 shooters in the planned volley, got {fired}: {log}");
    }

    #[test]
    fn general_and_marshal_scout_before_firing_blind() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 1.0);
        p.set("fog_range", 1.0);
        for style in [10.0, 11.0] {
            p.set("t1_ai_style", style);
            let units = vec![mk_unit(1, 1, Kind::Artillery, 6, 0, 0), mk_unit(2, 1, Kind::Cavalry, 11, 3, 0), mk_unit(11, 2, Kind::Infantry, 7, 0, 17)];
            let mut b = custom_battle(&p, units);
            b.pool = [9, 9];
            b.reset_powder(&p);
            b.turn = 3; // past the opening, where Marshal fires counter-battery before scouting
            b.ai_turn(&p);
            let log = b.log.join(" | ");
            let march = b.log.iter().position(|l| l.contains("marches"));
            let blind = b.log.iter().position(|l| l.contains("fires blind"));
            assert!(march.is_some(), "style {style} should scout: {log}");
            if let (Some(m), Some(f)) = (march, blind) {
                assert!(m < f, "style {style}: guns fired blind before the scouts moved: {log}");
            }
        }
    }

    #[test]
    fn planned_volley_strikes_the_densest_block() {
        let mut p = Params::defaults();
        p.set("blocks_y", 4.0);
        p.set("fog_of_war", 0.0);
        p.set("t1_ai_style", 10.0);
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 7, 0, 2),
            mk_unit(2, 1, Kind::Infantry, 7, 3, 2),
            mk_unit(3, 1, Kind::Cavalry, 11, 1, 0),
            mk_unit(4, 1, Kind::Cavalry, 11, 4, 0),
            // block (0,2): three soldiers; block (1,2): one
            mk_unit(11, 2, Kind::Infantry, 7, 0, 4),
            mk_unit(12, 2, Kind::Infantry, 7, 1, 4),
            mk_unit(13, 2, Kind::Infantry, 7, 2, 4),
            mk_unit(14, 2, Kind::Infantry, 7, 3, 4),
        ];
        let mut b = custom_battle(&p, units);
        b.pool = [9, 9];
        seed_rng(3);
        assert!(b.ai_step(&p));
        let log = b.log.join("\n");
        let volley = b.log.iter().find(|l| l.contains(" volley ")).unwrap_or_else(|| panic!("no volley: {log}"));
        assert!(volley.contains("block (0,2)"), "should hit the 3-soldier block: {log}");
    }

    #[test]
    fn army_that_runs_out_of_food_loses() {
        let mut p = Params::defaults();
        p.set("t1_food", 5.0);
        let units = vec![mk_unit(1, 1, Kind::Infantry, 4, 0, 0), mk_unit(2, 1, Kind::Cavalry, 4, 1, 0), mk_unit(11, 2, Kind::Infantry, 40, 0, 16)];
        let mut b = custom_battle(&p, units);
        b.reset_powder(&p);
        b.end_turn(&p); // team 1 eats 2: 3 left
        assert_eq!((b.food[0], b.winner), (3, None));
        b.end_turn(&p); // team 2 eats 1
        assert_eq!(b.food[1], 249);
        b.end_turn(&p); // 1 left
        b.end_turn(&p);
        b.end_turn(&p); // 0: starved
        assert_eq!(b.winner, Some(2));
        assert!(b.win_reason.contains("food"), "{}", b.win_reason);

        // the Natives live off the land: two soldiers share one ration (rounded up)
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 4, 0, 0),
            mk_unit(2, 1, Kind::Infantry, 4, 1, 0),
            mk_unit(3, 1, Kind::Infantry, 4, 2, 0),
            mk_unit(11, 2, Kind::Infantry, 40, 0, 16),
        ];
        let mut b = custom_battle(&p, units);
        b.reset_powder(&p);
        b.apply_nation(1, Some("natives"));
        assert_eq!(b.food_per_turn(1), 2, "3 natives eat 2");
        b.end_turn(&p);
        assert_eq!(b.food[0], 3);
    }

    #[test]
    fn nation_traits_melee_heal_and_gun_damage() {
        let p = Params::defaults();
        // Sweden: bayonet at 75% instead of 50%, always below a full firearm hit
        let units = vec![mk_unit(1, 1, Kind::Infantry, 4, 0, 4), mk_unit(11, 2, Kind::Infantry, 40, 0, 6)];
        let mut b = custom_battle(&p, units);
        b.pool = [9, 9];
        b.reset_powder(&p);
        b.apply_nation(1, Some("sweden"));
        b.set_powder(1, 0);
        let (i, j) = (b.idx(1).unwrap(), b.idx(11).unwrap());
        let full = Battle::damage(&p, &b.units[i], &b.units[j]);
        let want = ((full as f32 * 0.75 + 0.5).floor() as i32).max(1);
        let hp0 = b.units[j].hp;
        b.do_attack(&p, 1, 11).unwrap();
        assert_eq!(hp0 - b.units[b.idx(11).unwrap()].hp, want);
        assert!(want <= full);

        // Natives: wounded soldiers recover 1 HP every 2 turns, never above full health
        let units = vec![mk_unit(1, 1, Kind::Infantry, 1, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 0, 16)];
        let mut b = custom_battle(&p, units);
        b.reset_powder(&p);
        b.apply_nation(1, Some("natives"));
        let hp0 = b.units[0].hp;
        for _ in 0..4 {
            b.end_turn(&p); // turns 2 and 3 begin for team 1
        }
        assert_eq!(b.units[0].hp, hp0 + 1, "one recovery on turn 2 (turn 3 is odd)");

        assert_eq!(nation_traits(Some("france")).art_dmg_pct, 15);
        assert!(nation_traits(Some("natives")).melee_pct < 100 && nation_traits(Some("sweden")).melee_pct < 100);
    }

    #[test]
    fn guns_only_army_out_of_powder_loses() {
        let p = Params::defaults();
        let units = vec![mk_unit(1, 1, Kind::Artillery, 4, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 0, 16)];
        let mut b = custom_battle(&p, units);
        b.reset_powder(&p);
        b.set_powder(1, 5);
        b.check_victory();
        assert_eq!(b.winner, Some(2));
        assert!(b.win_reason.contains("gunpowder"), "{}", b.win_reason);
    }

    #[test]
    fn artillery_needs_one_empty_block_gap() {
        let p = Params::defaults();
        assert_eq!(p.i("art_min_range"), 2);
        // block_h = 2: gun in block row 0 (y 0-1); enemies at block rows 1, 2 and 3
        for (ey, ok) in [(2, false), (3, false), (4, true), (6, true)] {
            let units = vec![mk_unit(1, 1, Kind::Artillery, 3, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 0, ey)];
            let mut b = custom_battle(&p, units);
            b.pool = [9, 9];
            let i = b.idx(1).unwrap();
            assert_eq!(!b.targets(&p, i).is_empty(), ok, "enemy at y={ey}");
            assert_eq!(b.do_attack(&p, 1, 11).is_ok(), ok, "enemy at y={ey}");
        }
    }

    #[test]
    fn fog_hides_far_enemies_and_guns_fire_blind() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 1.0);
        p.set("fog_range", 2.0);
        // gun in block row 0; enemy at block row 4 (y 8) = 4 blocks away: hidden, in gun range
        let units = vec![mk_unit(1, 1, Kind::Artillery, 3, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 0, 8), mk_unit(12, 2, Kind::Infantry, 40, 3, 4)];
        let mut b = custom_battle(&p, units);
        b.pool = [9, 9];
        assert!(!b.sees(&p, 1, &b.units[1].clone()), "4 blocks away is in the fog");
        assert!(b.sees(&p, 1, &b.units[2].clone()), "2 blocks away is seen");
        let v = b.fog_view(&p, 1);
        assert!(v.idx(11).is_none() && v.idx(12).is_some());
        // blind fire into the hidden enemy's block hits it; into an empty block only spends the shot
        let hp = b.units[1].hp;
        b.do_blind_fire(&p, &[1], (0, 4)).unwrap();
        // (with art_slot_spread every point may land on an empty square of the block: "no effect")
        let last = b.log.last().unwrap().clone();
        assert!(b.idx(11).map(|i| b.units[i].hp < hp).unwrap_or(true) || last.contains("missed") || last.contains("no effect"), "{last}");
        let mut b2 = custom_battle(&p, vec![mk_unit(1, 1, Kind::Artillery, 3, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 3, 16)]);
        b2.pool = [9, 9];
        assert!(b2.do_blind_fire(&p, &[1], (0, 5)).unwrap().contains("blind"));
        assert_eq!(b2.units[0].attacks, 1);
        // the AI decides on its fog view and still acts
        let mut b3 = custom_battle(&p, vec![mk_unit(1, 1, Kind::Infantry, 3, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 3, 16)]);
        b3.pool = [9, 9];
        b3.ai_turn(&p);
        assert!(b3.acts.is_empty(), "the real battle records nothing");
    }

    #[test]
    fn ai_blind_bombards_per_style_doctrine_and_replays_on_the_real_battle() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 1.0);
        p.set("fog_range", 2.0);
        // row numbers below assume a level-1 gun with level-1 powder (higher levels reach farther)
        p.set("t1_level", 1.0);
        p.set("t1_gunpowder", 1.0);
        // style 1 "Greedy" -> FrontRow (nearest in-range row it cannot see; rows 1-2 are in
        // sight and empty); style 3 "Gunline" -> its super volley falls back to the farthest row in range
        for (style, want_by) in [(1.0, 3), (3.0, 6)] {
            p.set("t1_ai_style", style);
            let units = vec![mk_unit(1, 1, Kind::Artillery, 3, 0, 0), mk_unit(11, 2, Kind::Infantry, 40, 3, 16)];
            let mut b = custom_battle(&p, units);
            b.pool = [9, 9];
            assert!(!b.sees(&p, 1, &b.units[1].clone()), "style {style}: enemy must be hidden in the fog");
            b.ai_turn(&p);
            assert_eq!(b.units[0].attacks, 1, "style {style}: the gun should have fired blind");
            let want = format!("blind into block (0,{want_by})");
            assert!(b.log.iter().any(|l| l.contains(&want)), "style {style}: expected `{want}` in log: {:?}", b.log);
        }
    }

    #[test]
    fn unseen_gun_hit_is_remembered_and_logged_per_side() {
        let mut p = Params::defaults();
        p.set("fog_of_war", 1.0);
        p.set("fog_range", 2.0);
        p.set("t1_ai_style", 11.0);
        // T2 gun at block row 8 hits T1 infantry at block row 1 (column 0): T1 cannot see the gun
        let units = vec![mk_unit(1, 1, Kind::Infantry, 40, 0, 2), mk_unit(11, 2, Kind::Artillery, 40, 0, 16)];
        let mut b = custom_battle(&p, units);
        b.record = true;
        b.active = 2;
        b.pool = [9, 9];
        assert!(!b.sees(&p, 1, &b.units[1].clone()));
        let mut hit = false;
        for _ in 0..20 {
            b.units.iter_mut().for_each(|u| {
                u.attacks = 0;
                u.spent = 0;
            });
            b.pool = [9, 9];
            if b.do_attack(&p, 11, 1).unwrap().contains("-") {
                hit = true;
                break;
            }
        }
        assert!(hit, "the gun should hit within 20 tries");
        let (g, row) = b.mem[0].suspected(0, b.turn).expect("lane 0 suspected");
        assert!(g >= 1.0 && row >= 3, "guns {g} row {row}");
        assert!(b.mem_danger(&p, 1, (0, 4)) >= 1.0, "lane 0 is dangerous for T1");
        b.view_flush();
        assert!(b.views[0].iter().any(|l| l.contains("unseen artillery")), "T1 view hides the gun: {:?}", b.views[0]);
        assert!(b.views[1].iter().any(|l| l.contains("art#11")), "T2 view names its gun: {:?}", b.views[1]);
        assert!(!b.views[0].iter().any(|l| l.contains("art#11") || l.contains("powder")), "no leak to T1: {:?}", b.views[0]);
        // ghost guns appear only in a fog view of T1
        let mut v = b.fog_view(&p, 1);
        let n = v.units.len();
        v.add_ghost_guns(&p, 1);
        assert!(v.units.len() > n && v.units.iter().any(|u| u.id >= memory::GHOST_ID));
        // T1 (Marshal) blind-fires its gun up lane 0 on that memory
        let mut c = b.clone();
        c.active = 1;
        c.units.push(mk_unit(2, 1, Kind::Artillery, 40, 0, 0));
        c.pool = [9, 9];
        assert!(c.fogged_ai(&p, |x| x.ai_blind_bombard(&p)), "Marshal fires at the remembered lane");
    }

    #[test]
    fn wounded_units_deal_less_damage_by_floor() {
        let mut p = Params::defaults();
        let a = mk_unit(1, 1, Kind::Infantry, 1, 0, 0);
        let mut full = a.clone();
        full.hp = Battle::stats(&p, 1, Kind::Infantry).0;
        let d = mk_unit(2, 2, Kind::Infantry, 10, 0, 4);
        let base = Battle::damage(&p, &full, &d);
        assert_eq!(Battle::damage(&p, &a, &d), base, "floor 1 (default) = no change");
        p.set("wounded_dmg_floor", 0.5);
        let mut half = full.clone();
        half.hp = full.hp / 2;
        let exp = ((base as f32 * (0.5 + 0.5 * half.hp as f32 / full.hp as f32)) + 0.5).floor() as i32;
        assert_eq!(Battle::damage(&p, &half, &d), exp.max(1));
        assert_eq!(Battle::damage(&p, &full, &d), base, "a fresh unit is unaffected");
        p.set("wounded_dmg_floor", 0.0);
        assert!(Battle::damage(&p, &a, &d) >= 1, "never below 1");
    }

    #[test]
    fn units_can_act_again_on_second_turn() {
        let p = Params::defaults();
        let mut b = Battle::new(&p);
        b.begin_deployment();
        b.auto_place(&p, 1).ok();
        b.auto_place(&p, 2).ok();
        b.finish_deployment(&p).unwrap();
        let mine: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].team == 1).collect();
        let before: Vec<(i32, i32)> = mine.iter().map(|&i| (b.travel_left(&p, i), b.attacks_left(&p, i))).collect();
        let i = *mine.iter().find(|&&i| !b.reachable(&p, i).is_empty()).expect("a unit that can move");
        let (x, y) = *b.reachable(&p, i).keys().next().unwrap();
        let id = b.units[i].id;
        b.do_move(&p, id, x, y).ok();
        b.end_turn(&p);
        b.end_turn(&p);
        let after: Vec<(i32, i32)> = (0..b.units.len()).filter(|&i| b.units[i].team == 1).map(|i| (b.travel_left(&p, i), b.attacks_left(&p, i))).collect();
        assert_eq!(before, after, "pool {:?} turn {} active {}", b.pool, b.turn, b.active);
    }

    #[test]
    fn auto_place_random_for_scripts_spread_for_marshal() {
        for _ in 0..20 {
            let mut p = Params::defaults();
            p.set("t1_ai", 1.0);
            p.set("t2_ai", 1.0);
            p.set("t1_ai_style", 5.0); // Flanker: random placement
            p.set("t2_ai_style", 11.0); // Marshal: engineered spread
            let mut b = Battle::new(&p);
            b.begin_deployment();
            b.auto_place(&p, 1).ok();
            b.auto_place(&p, 2).ok();
            for t in [1u8, 2] {
                let on: Vec<&Unit> = b.units.iter().filter(|u| u.team == t).collect();
                assert!(on.iter().all(|u| b.row_of(t, u.y) <= 2), "T{t} deploys in rows 1-2 only");
                let guns_on = on.iter().filter(|u| u.kind == Kind::Artillery).count() as i32;
                let guns_res = b.reserve.iter().filter(|u| u.team == t && u.kind == Kind::Artillery).count() as i32;
                assert_eq!(guns_on + guns_res, p.team(t, "artillery"), "no gun lost");
                if t == 1 {
                    assert_eq!(guns_on, p.team(t, "artillery"), "random placement deploys every gun");
                } else {
                    assert!(guns_on >= 1, "Marshal keeps at least one gun on the field");
                }
            }
            // Marshal: no block holds two guns while one of its 6 deployment blocks has none
            let guns: Vec<(i32, i32)> = b.units.iter().filter(|u| u.team == 2 && u.kind == Kind::Artillery).map(|u| b.block_of(u.x, u.y)).collect();
            let mut blocks = guns.clone();
            blocks.sort();
            blocks.dedup();
            assert_eq!(blocks.len(), guns.len().min(6), "Marshal spreads its guns: {guns:?}");
        }
    }

    #[test]
    fn cannot_enter_or_pass_enemy_block_even_single_infantry() {
        let mut p = Params::defaults();
        p.set("blocks_x", 3.0);
        p.set("blocks_y", 4.0);
        p.set("t1_leadership", 9.0);

        // Friendly inf (#1) and cav (#2) in block (1, 0), single enemy inf (#10) in block (1, 1)
        // Block (1, 1) has 5 free squares, yet must not be enterable or passable!
        let units = vec![
            mk_unit(1, 1, Kind::Infantry, 7, 3, 0),
            mk_unit(2, 1, Kind::Cavalry, 11, 4, 0),
            mk_unit(10, 2, Kind::Infantry, 7, 3, 2), // block (1, 1)
        ];
        let mut b = custom_battle(&p, units);

        let r_inf = b.reachable(&p, b.idx(1).unwrap());
        assert!(!r_inf.keys().any(|&(x, y)| b.block_of(x, y) == (1, 1)), "infantry must not enter enemy block");

        let r_cav = b.reachable(&p, b.idx(2).unwrap());
        assert!(!r_cav.keys().any(|&(x, y)| b.block_of(x, y) == (1, 1)), "cavalry must not enter enemy block");
        assert!(!r_cav.keys().any(|&(x, y)| b.block_of(x, y) == (1, 2)), "cavalry must not pass through enemy block");

        // Direct move into free square of enemy block (1,1) fails
        assert!(b.do_move(&p, 1, 4, 2).is_err());

        // Adjacent block (dist == 1) saber/cavalry & infantry strikes still work!
        assert!(b.targets(&p, b.idx(1).unwrap()).contains(&b.idx(10).unwrap()));
        assert!(b.targets(&p, b.idx(2).unwrap()).contains(&b.idx(10).unwrap()));
        assert!(b.do_attack(&p, 2, 10).is_ok());

        // Also check non-block mode (move_by_block = 0)
        p.set("move_by_block", 0.0);
        let units2 = vec![
            mk_unit(1, 1, Kind::Infantry, 7, 3, 1), // square right above block (1,1)
            mk_unit(10, 2, Kind::Infantry, 7, 5, 3), // far corner of block (1,1)
        ];
        let b2 = custom_battle(&p, units2);
        let r2 = b2.reachable(&p, b2.idx(1).unwrap());
        assert!(!r2.keys().any(|&(x, y)| b2.block_of(x, y) == (1, 1)), "non-block mode must not enter enemy block");
    }

    #[test]
    fn ai_volley_attack_percentage_triggers_coordinated_volley() {
        let mut p = Params::defaults();
        p.set("blocks_x", 3.0);
        p.set("blocks_y", 4.0);
        p.set("t1_level", 4.0);
        p.set("t2_level", 4.0);
        p.set("t1_leadership", 9.0);

        for style in [2.0, 10.0] {
            p.set("t1_ai_style", style);
            p.set("t1_volley_attack_percentage", 100.0);
            let units = vec![
                mk_unit(1, 1, Kind::Infantry, 7, 0, 0),
                mk_unit(2, 1, Kind::Infantry, 7, 1, 0),
                mk_unit(3, 1, Kind::Infantry, 7, 2, 0),
                mk_unit(10, 2, Kind::Infantry, 7, 0, 2),
                mk_unit(11, 2, Kind::Infantry, 7, 1, 2),
            ];
            let mut b = custom_battle(&p, units);
            seed_rng(42);
            assert!(b.ai_step(&p), "style {style} should act");
            let fired = b.units.iter().filter(|u| u.team == 1 && u.attacks > 0).count();
            assert_eq!(fired, 3, "style {style} with 100% volley should fire all 3 units in one volley");
            assert_eq!(b.pool[0], 6, "3 leadership spent for 3-unit volley");
            let last = b.log.last().unwrap();
            assert!(last.contains("volley"), "style {style} log should mention volley: {last}");

            // With 0%, AI fires individually
            p.set("t1_volley_attack_percentage", 0.0);
            let units0 = vec![
                mk_unit(1, 1, Kind::Infantry, 7, 0, 0),
                mk_unit(2, 1, Kind::Infantry, 7, 1, 0),
                mk_unit(3, 1, Kind::Infantry, 7, 2, 0),
                mk_unit(10, 2, Kind::Infantry, 7, 0, 2),
                mk_unit(11, 2, Kind::Infantry, 7, 1, 2),
            ];
            let mut b0 = custom_battle(&p, units0);
            seed_rng(42);
            assert!(b0.ai_step(&p));
            let fired0 = b0.units.iter().filter(|u| u.team == 1 && u.attacks > 0).count();
            assert_eq!(fired0, 1, "style {style} with 0% volley should fire 1 unit at a time");
            assert_eq!(b0.pool[0], 8, "1 leadership spent for single shot");
        }
    }

    #[test]
    fn quota_helpers_travel_max_and_attacks_left() {
        let mut p = Params::defaults();
        p.set("t1_leadership", 2.0);
        p.set("inf_attacks", 2.0);
        p.set("inf_budget", 3.0);
        assert_eq!(Battle::travel_max(&p, Kind::Infantry), 1);
        assert_eq!(Battle::travel_max(&p, Kind::Cavalry), 2);
        let mut u = mk_unit(1, 1, Kind::Infantry, 7, 0, 0);
        u.spent = 1;
        let b = custom_battle(&p, vec![u]);
        // min(inf_attacks - 0 = 2, inf_budget - 1 = 2, pool = 2) = 2
        assert_eq!(b.attacks_left(&p, 0), 2);
    }
}
