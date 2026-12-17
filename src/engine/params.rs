//! Every engine tunable in one struct, loadable from `engine_params.ini` (key = value).
//! Names follow docs/LOGISTICS.md section 9 and docs/TURN_PHASES.md.

pub const PARAMS_FILE: &str = "engine_params.ini";

macro_rules! params {
    ($( $name:ident : $def:expr , $help:expr ;)*) => {
        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
        pub struct EngineParams { $( pub $name: f32, )* }
        impl Default for EngineParams {
            fn default() -> Self { EngineParams { $( $name: $def, )* } }
        }
        impl EngineParams {
            /// (key, help, value) for every parameter, in declaration order.
            pub fn entries(&self) -> Vec<(&'static str, &'static str, f32)> {
                vec![ $( (stringify!($name), $help, self.$name), )* ]
            }
            pub fn set(&mut self, key: &str, v: f32) -> bool {
                if !v.is_finite() { return false; }
                match key { $( stringify!($name) => { self.$name = v; true } )* _ => false }
            }
            pub fn get(&self, key: &str) -> Option<f32> {
                match key { $( stringify!($name) => Some(self.$name), )* _ => None }
            }
        }
    };
}

params! {
    // --- LOGISTICS.md section 9 ---
    ration_food: 0.15, "food per ration R (20 R = 3 food)";
    food_per_soldier: 1.0, "R per tick, infantry and general";
    food_per_cav_camp: 2.0, "R per tick, cavalry camped (grazing)";
    food_per_cav_march: 3.0, "R per tick, cavalry marching (fodder)";
    food_per_art_camp: 2.0, "R per tick, artillery camped";
    food_per_art_march: 3.0, "R per tick, artillery marching";
    food_per_tail_camp: 3.0, "R per tick, tail figure camped";
    food_per_tail_march: 4.0, "R per tick, tail figure marching";
    food_per_explorer: 2.0, "R per tick, explorer (mounted)";
    haversack_days: 3.0, "ticks of own ration carried by each tooth figure";
    tail_default: 6.0, "tail figures per battalion";
    tail_max: 12.0, "soft cap on tail figures";
    tail_capacity: 300.0, "cargo per tail figure";
    tail_food_share: 280.0, "cargo of food per tail figure (rest is powder)";
    charges_per_cargo: 20.0, "C per cargo";
    powder_per_volley: 1.0, "C per infantry attack";
    powder_per_art_shot: 10.0, "C per artillery attack";
    powder_per_cav_attack: 1.0, "C per cavalry attack (designer: cavalry fires carbines)";
    pouch_inf: 40.0, "C first line per infantry figure";
    pouch_cav: 40.0, "C first line per cavalry figure (carbines)";
    limber_art: 300.0, "C first line per gun";
    charges_per_metal: 40.0, "C per metal";
    charges_per_goods: 40.0, "C per goods (each C costs 1/40 metal + 1/40 goods)";
    tail_recruit_gold: 20.0, "gold per tail figure raised";
    tail_recruit_wood: 40.0, "wood per tail figure raised (wagons)";
    unfed_acc_per_day: 3.0, "accuracy % lost per consecutive unfed day (decision N4)";
    unfed_acc_max: 15.0, "cap of the unfed accuracy penalty";
    unfed_off_day: 3.0, "offense -1 every this many unfed days (max -2)";
    unfed_lead_first: 0.9, "leadership multiplier on the first unfed day";
    unfed_lead_per_day: 0.05, "leadership multiplier lost per further unfed day";
    unfed_lead_min: 0.6, "floor of the unfed leadership multiplier";
    starve_hp_interval: 2.0, "every N starving ticks each figure loses 1 HP (floor 1)";
    desert_after: 5.0, "starving ticks before desertion";
    nopowder_morale_mult: 0.75, "leadership multiplier when out of powder";
    bayonet_off_penalty: 1.0, "offense penalty for infantry/cavalry attacking at range 0 without powder (decision D10)";
    heal_frac: 0.15, "fraction of max HP healed per tick in a friendly city (min 1 HP)";
    heal_fort_frac: 0.10, "extra fraction of max HP per tick with Fort L3+";
    heal_fort_level: 3.0, "Fort level for the heal bonus";
    explorer_pop: 10.0, "people per explorer figure (same as a soldier)";
    explorer_food_upkeep: 0.30, "food per explorer per tick in peace";
    explorer_cost_gold: 100.0, "explorer recruit gold";
    explorer_cost_food: 50.0, "explorer recruit food";
    explorer_cost_goods: 30.0, "explorer recruit goods";
    tavern_explorer_cap: 2.0, "explorers per Tavern level";
    explorer_radius_base: 2.0, "detection tiles with E = 0";
    explorer_radius_k: 2.0, "r = base + floor(k*sqrt(E))";
    radius_max: 8.0, "detection radius cap";
    sight_cost_open: 1.0, "sight budget per open tile";
    sight_cost_rough: 2.0, "sight budget per forest/hills tile";
    sight_cost_mountain: 3.0, "sight budget per mountain tile";
    hill_sight_bonus: 1.0, "radius bonus for an observer on hills";
    mountain_sight_bonus: 2.0, "radius bonus for an observer on a mountain";
    forest_conceal_div: 2.0, "enemies in forest detected at r / div";
    engage_range: 1.0, "tiles to initiate or intercept";
    ambush_enabled: 0.0, "1 = ambush rule active (designer: put aside, default off)";
    ambush_leadership_bonus: 50.0, "% leadership for the ambusher on turn 1";
    ambush_lead_substeps: 2.0, "sub-steps the attacker must have seen the defender first for an ambush (decision D1)";
    explorer_move: 2.0, "x infantry travel";
    explorer_carry: 20.0, "R carried by a lone explorer figure";
    // --- TURN_PHASES.md ---
    days_campaign: 5.0, "days per turn while at war / units abroad";
    days_peace: 30.0, "days per turn in peace";
    until_event_max: 60.0, "max days of an until-event turn";
    substeps: 4.0, "sub-steps per day";
    march_tiles_per_day: 2.5, "battalion movement points per day (grassland tiles)";
    stack_limit: 3.0, "friendly battalions per tile";
    entrench_leadership_bonus: 2.0, "leadership for a defender that held >= 1 day";
    city_defense_leadership_bonus: 3.0, "leadership for a defender inside its own city";
    evade_base: 0.5, "evasion roll base probability";
    evade_per_detect: 0.1, "evasion per tile of detection radius advantage";
    evade_min: 0.1, "evasion floor";
    evade_max: 0.9, "evasion cap";
    retreat_light: 25.0, "% losses for RetreatAt::Light";
    retreat_moderate: 40.0, "% losses for RetreatAt::Moderate";
    retreat_heavy: 60.0, "% losses for RetreatAt::Heavy";
    pursuit_kill_per_cav: 0.34, "figures killed in pursuit per winning cavalry figure";
    intel_max_age: 30.0, "days before a ghost is dropped";
    strength_err_e0: 0.40, "strength estimate error with no explorers";
    strength_err_e1: 0.20, "strength estimate error with 1-2 explorers";
    strength_err_e3: 0.10, "strength estimate error with 3+ explorers";
    battle_leadership: 9.0, "battle leadership pool of one battalion";
    battle_leadership_per_extra: 3.0, "leadership added per extra battalion in a merged battle";
    battle_max_rounds: 40.0, "auto-resolve round cap (then a draw)";
    replace_per_day: 2.0, "lost figures a city re-recruits per day for battalions standing in it";
    war_chest_gold: 600.0, "gold per battalion the city governor keeps untouched at war (decision D3)";
    // --- economy in the campaign (designer decisions 2026-12) ---
    trade_keep_days: 60.0, "routes ship only stock above this many days of the city's own use";
    // --- Fort training ---
    fort_train_per_level: 1.0, "figures the Fort trains per day per Fort level";
    train_max_level: 4.0, "highest level the Fort can train (also capped by Fort level)";
    train_cost_l2: 1.5, "recruit cost multiplier for an L2 recruit (x ECONOMY.md unit cost)";
    train_cost_l3: 2.25, "recruit cost multiplier for L3";
    train_cost_l4: 3.5, "recruit cost multiplier for L4";
    train_min_pop: 1000.0, "civilians a city always keeps (no training or draft below)";
    // --- generals ---
    gen_slots_l4: 36.0, "soldier slots of a standard L4 general (inf 1, cav 2, art 2)";
    gen_slots_per_level: 6.0, "slots per general level above / below 4";
    gen_slots_per_upg: 4.0, "slots per Command upgrade";
    gen_lead_per_level: 1.0, "battle leadership per general level above / below 4";
    gen_lead_per_upg: 1.0, "battle leadership per Leadership upgrade";
    gen_travel_per_upg: 0.1, "march speed fraction per Travel upgrade";
    gen_upg_max: 5.0, "max upgrades per track";
    gen_upg_cost: 40.0, "XP for the first upgrade of a track (x n for the n-th)";
    // --- travel distance limit ---
    base_travel_range: 8.0, "base max tiles a battalion can travel per Execution Phase";
    travel_range_per_city_hall: 3.0, "extra travel tiles per Execution Phase per City Hall level above 1";
    travel_range_per_fort: 2.0, "extra travel tiles per Execution Phase per Fort level in supporting city";
    travel_range_per_xp_upgrade: 2.0, "extra travel tiles per Execution Phase per General Range XP upgrade";
    general_xp_range_cost: 40.0, "XP for the first General Range upgrade (x n for the n-th)";
    gen_xp_win: 25.0, "general XP for a victory at even odds (decision N2)";
    gen_xp_loss: 8.0, "general XP for a defeat";
    gen_xp_draw: 12.0, "general XP for a drawn battle";
    gen_xp_underdog: 3.0, "victory XP multiplier per unit of (enemy / own strength - 1)";
    gen_xp_underdog_cap: 8.0, "cap of the outnumbered-victory XP multiplier";
    gen_level_xp: 60.0, "XP earned (not spent) per general level by experience (x current level)";
    gen_fort_max_level: 4.0, "highest general level Fort training reaches (also capped by Fort level)";
    gen_fort_gold: 250.0, "gold per Fort training turn (x the new level)";
    gen_xp_day: 1.0, "general XP per day on campaign (outside friendly cities)";
    gen_start_level: 4.0, "level of the scenario's starting generals";
    gen_emergency_soldier: 2.0, "level of an emergency general converted from a soldier";
    gen_emergency_civ: 1.0, "level of an emergency general drafted from civilians";
    gen_fall_base: 0.03, "chance a general falls in any battle (he commands from behind the line)";
    gen_fall_defeat: 0.12, "extra chance he falls when his side is defeated";
    gen_boost_acc: 15.0, "accuracy % for figures of the general's origin arm (inf / cav / art)";
    // --- soldier experience (kills AND hurt reach the row; hurt scaled by type HP / infantry HP) ---
    xp_kills_l2: 1.0, "kills to reach L2 by experience";
    xp_kills_l3: 2.0, "kills to reach L3";
    xp_kills_l4: 3.0, "kills to reach L4";
    xp_kills_l5: 5.0, "kills to reach L5 (experience only)";
    xp_kills_l6: 8.0, "kills to reach L6 (experience only)";
    xp_kills_l7: 12.0, "kills to reach L7 (experience only)";
    xp_hurt_l2: 2.0, "HP of damage taken and survived to reach L2 (infantry scale)";
    xp_hurt_l3: 4.0, "hurt to reach L3";
    xp_hurt_l4: 6.0, "hurt to reach L4";
    xp_hurt_l5: 10.0, "hurt to reach L5";
    xp_hurt_l6: 15.0, "hurt to reach L6";
    xp_hurt_l7: 22.0, "hurt to reach L7";
    // --- emergency draft (undefended city under attack) ---
    draft_per_ch: 8.0, "figures drafted per City Hall level";
    draft_cooldown: 15.0, "days before a city can draft again";
    draft_inf: 7.0, "draft ratio infantry";
    draft_cav: 2.0, "draft ratio cavalry";
    draft_art: 1.0, "draft ratio artillery";
    // --- ports and trade ---
    port_cap_l1: 500.0, "units per resource type per trip, Port L1";
    port_cap_l2: 1000.0, "units per resource type per trip, Port L2";
    port_cap_l3: 1500.0, "units per resource type per trip, Port L3";
    port_cap_l4: 2500.0, "units per resource type per trip, Port L4";
    port_types_l1: 1.0, "resource types per route, Port L1";
    port_types_l2: 2.0, "resource types per route, Port L2";
    port_types_l3: 3.0, "resource types per route, Port L3";
    port_types_l4: 4.0, "resource types per route, Port L4";
    ship_tiles_per_day: 4.0, "ship speed for routes between two ports (one way)";
    port_load_days: 2.0, "loading days added to every trip";
    motherland_trip_days: 40.0, "days of a round trip to the motherland";
    mb_wood: 0.5, "motherland buys wood (gold per unit)";
    mb_metal: 1.0, "motherland buys metal";
    mb_food: 0.4, "motherland buys food";
    mb_goods: 1.2, "motherland buys goods";
    ms_wood: 1.2, "motherland sells wood (gold per unit)";
    ms_metal: 2.2, "motherland sells metal (tools, arms)";
    ms_food: 1.0, "motherland sells food";
    ms_goods: 3.0, "motherland sells manufactured goods";
    foreign_price: 0.6, "foreign port pays this x ECONOMY.md resource value in gold";
    // --- roads ---
    road_wood: 30.0, "wood per road tile";
    road_gold: 5.0, "gold per road tile";
    road_days_per_tile: 2.0, "build days per road tile (x terrain cost)";
    road_move_cost: 0.5, "movement cost on a road tile (grassland = 1)";
    road_cap: 250.0, "units per resource type per wagon trip";
    road_types: 2.0, "resource types per road route";
    road_wagon_speed: 6.0, "road tiles per day of a cargo convoy";
    road_routes_per_city: 2.0, "road cargo routes a city can send";
    // --- nations ---
    nation_mod_scale: 1.0, "scale of nation modifiers (0 = all nations equal)";
    // --- city auto-manager AI ---
    ai_gold_reserve: 1500.0, "gold the city manager keeps after spending on training";
    ai_train_level: 2.0, "level the AI trains (capped by Fort level)";
    ai_extra_bats: 1.0, "battalions per city beyond ECONOMY.md BATTALIONS[CH] the AI aims for";
    ai_new_bat_figs: 18.0, "depot soldiers before the AI promotes a general for a new battalion";
    capture_days: 1.0, "days an undefended city must be occupied to fall";
    // --- scripted AI ---
    ai_engage_ratio: 1.2, "attack if own strength >= ratio x enemy estimate";
    ai_avoid_ratio: 0.8, "avoid if own strength < ratio x enemy estimate";
    ai_depart_hp: 0.85, "min HP fraction to leave a city";
    ai_depart_figs: 0.5, "min figures (vs standard) to leave a city";
    ai_supply_margin: 3.0, "extra days of food kept for the way home";
    ai_explorers_per_bat: 2.0, "embedded explorers the AI keeps per battalion";
    ai_lone_explorers: 1.0, "lone explorers the AI keeps per side";
    ai_min_battalions: 1.0, "battalions the AI keeps home as garrison when it has more than this";
    // --- settlers (designer add-on 2026-12) ---
    settler_pop: 400.0, "people a Settler takes from the city (they become the new city's citizens)";
    settler_wood: 400.0, "wood per Settler (tools, first houses)";
    settler_food: 300.0, "food per Settler";
    settler_gold: 200.0, "gold per Settler";
    settler_min_ch: 1.0, "City Hall level needed to produce Settlers";
    settler_min_pop: 1200.0, "civilians a city needs left after producing a Settler";
    settler_move: 1.0, "Settler march speed (x infantry)";
    city_min_dist: 8.0, "minimum Chebyshev distance between city centres";
    start_settler_pop: 1000.0, "people in each side's starting Settler";
    start_bat_inf: 12.0, "infantry of the small starting battalion (settler start)";
    start_bat_cav: 2.0, "cavalry of the starting battalion";
    start_bat_art: 1.0, "artillery of the starting battalion";
    ai_settle_max_turns: 6.0, "turns an AI settler may search before founding where it stands";
    ai_max_cities: 4.0, "cities the AI expands to with Settlers";
    ai_settle_guard_days: 180.0, "days a side's only battalion guards its first city (no opening rush)";
    // --- scenario ---
    warmup_days: 3000.0, "economy days simulated before the campaign starts";
    max_days: 1500.0, "campaign day cap (then a draw)";
}

impl EngineParams {
    pub fn to_ini(&self) -> String {
        let mut s = String::from("# The Age of Colonials - strategic engine parameters (see docs/ENGINE_SIM.md)\n");
        for (k, h, v) in self.entries() {
            s += &format!("# {h}\n{k} = {v}\n");
        }
        s
    }
    pub fn from_ini(text: &str) -> Self {
        let mut p = Self::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            if let Some((k, v)) = line.split_once('=') {
                if let Ok(v) = v.trim().parse::<f32>() {
                    p.set(k.trim(), v);
                }
            }
        }
        p
    }
    /// Load `engine_params.ini` from the working directory (defaults when missing).
    pub fn load() -> Self {
        std::fs::read_to_string(PARAMS_FILE).map(|s| Self::from_ini(&s)).unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::write(PARAMS_FILE, self.to_ini())
    }
}
