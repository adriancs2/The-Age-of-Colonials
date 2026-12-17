//! Nations and their small modifiers (economy, trade, logistics, combat, morale, naval).
//! Values are multipliers around 1.0 (or additive bonuses around 0) and are scaled by
//! `EngineParams::nation_mod_scale`. Overridable in engine_params.ini as
//! `nation.<key>.<field> = value` (e.g. `nation.spain.gold_mult = 1.2`).

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nation {
    Spain,
    Portugal,
    Britain,
    France,
    Dutch,
    Natives,
}

pub const NATIONS: [Nation; 6] = [Nation::Spain, Nation::Portugal, Nation::Britain, Nation::France, Nation::Dutch, Nation::Natives];

impl Nation {
    pub fn key(self) -> &'static str {
        match self {
            Nation::Spain => "spain",
            Nation::Portugal => "portugal",
            Nation::Britain => "britain",
            Nation::France => "france",
            Nation::Dutch => "dutch",
            Nation::Natives => "natives",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Nation::Spain => "Spain",
            Nation::Portugal => "Portugal",
            Nation::Britain => "Great Britain",
            Nation::France => "France",
            Nation::Dutch => "Dutch Republic",
            Nation::Natives => "Native",
        }
    }
    /// Natives field no artillery: their cavalry fires carbines and infantry carry guns.
    pub fn has_artillery(self) -> bool {
        self != Nation::Natives
    }
    /// The five European major powers (playable colonisers).
    pub fn is_major_power(self) -> bool {
        self != Nation::Natives
    }
    pub fn idx(self) -> usize {
        self as usize
    }
}

macro_rules! mods {
    ($( $f:ident : $help:expr ;)*) => {
        #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
        pub struct NationMods { $( pub $f: f32, )* }
        impl NationMods {
            pub const FIELDS: &'static [(&'static str, &'static str)] = &[ $( (stringify!($f), $help), )* ];
            pub fn get(&self, k: &str) -> Option<f32> { match k { $( stringify!($f) => Some(self.$f), )* _ => None } }
            pub fn set(&mut self, k: &str, v: f32) -> bool { match k { $( stringify!($f) => { self.$f = v; true } )* _ => false } }
            /// Neutral modifiers (all multipliers 1, bonuses 0).
            pub fn neutral() -> Self { let mut m = NationMods { $( $f: 1.0, )* }; m.lead_bonus = 0.0; m.inf_acc = 0.0; m.cav_acc = 0.0; m.art_acc = 0.0; m }
            /// Scale the deviation from neutral by `s` (0 = neutral).
            pub fn scaled(&self, s: f32) -> Self {
                let n = Self::neutral();
                NationMods { $( $f: n.$f + (self.$f - n.$f) * s, )* }
            }
        }
    };
}

mods! {
    gold_mult: "gold mine output multiplier";
    trade_mult: "gold received from trade (motherland and foreign) multiplier";
    port_cap_mult: "naval: Port capacity per trip multiplier";
    ship_speed_mult: "naval: trip speed multiplier (shorter trips)";
    march_mult: "logistics: battalion march speed multiplier";
    food_mult: "logistics: field rations eaten multiplier";
    road_cost_mult: "road building cost multiplier";
    train_cost_mult: "Fort training gold/metal cost multiplier";
    lead_bonus: "morale: battle leadership bonus (moves per turn)";
    inf_hp_mult: "combat: infantry HP multiplier (rounded)";
    cav_hp_mult: "combat: cavalry HP multiplier (rounded)";
    art_hp_mult: "combat: artillery HP multiplier (rounded)";
    inf_acc: "combat: infantry accuracy % bonus";
    cav_acc: "combat: cavalry accuracy % bonus";
    art_acc: "combat: artillery accuracy % bonus";
}

/// Historical defaults (see docs/ENGINE_SIM.md, "Nation modifiers").
pub fn default_mods(n: Nation) -> NationMods {
    let mut m = NationMods::neutral();
    match n {
        // silver of Potosí and Zacatecas, tercio infantry, costly bureaucracy
        Nation::Spain => {
            m.gold_mult = 1.15;
            m.inf_hp_mult = 1.10;
            m.trade_mult = 0.95;
            m.train_cost_mult = 1.05;
        }
        // carracks and feitorias: trading-post empire, small armies
        Nation::Portugal => {
            m.trade_mult = 1.10;
            m.port_cap_mult = 1.10;
            m.ship_speed_mult = 1.10;
            m.inf_hp_mult = 0.95;
        }
        // Royal Navy and disciplined musketry, little bullion in North America
        Nation::Britain => {
            m.port_cap_mult = 1.15;
            m.ship_speed_mult = 1.05;
            m.inf_acc = 3.0;
            m.gold_mult = 0.90;
        }
        // Vauban and Gribeauval artillery, élan of the officer corps, light gold
        Nation::France => {
            m.lead_bonus = 1.0;
            m.art_acc = 3.0;
            m.trade_mult = 0.90;
            m.gold_mult = 0.90;
            m.train_cost_mult = 1.05;
        }
        // VOC/WIC capital, polder engineering, Maurice of Nassau's drill reforms
        Nation::Dutch => {
            m.trade_mult = 1.15;
            m.port_cap_mult = 1.05;
            m.road_cost_mult = 0.85;
            m.inf_acc = 3.0;
            m.inf_hp_mult = 0.95;
        }
        // placeholder: fast and frugal on the march, light horse, no motherland
        Nation::Natives => {
            m.march_mult = 1.15;
            m.food_mult = 0.85;
            m.cav_acc = 5.0;
            m.trade_mult = 0.8;
        }
    }
    m
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct NationTable {
    pub mods: Vec<NationMods>,
}

impl Default for NationTable {
    fn default() -> Self {
        NationTable { mods: NATIONS.iter().map(|&n| default_mods(n)).collect() }
    }
}

impl NationTable {
    pub fn get(&self, n: Nation) -> &NationMods {
        &self.mods[n.idx()]
    }
    /// Defaults overridden by `nation.<key>.<field> = v` lines.
    pub fn from_ini(text: &str) -> Self {
        let mut t = Self::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            let Some((k, v)) = line.split_once('=') else { continue };
            let Ok(v) = v.trim().parse::<f32>() else { continue };
            let mut parts = k.trim().split('.');
            if parts.next() != Some("nation") {
                continue;
            }
            let (Some(n), Some(f)) = (parts.next(), parts.next()) else { continue };
            if let Some(nat) = NATIONS.iter().find(|x| x.key() == n) {
                t.mods[nat.idx()].set(f, v);
            }
        }
        t
    }
    pub fn to_ini(&self) -> String {
        let mut s = String::from("\n# Nation modifiers (nation.<nation>.<field>)\n");
        for n in NATIONS {
            for (f, h) in NationMods::FIELDS {
                s += &format!("# {h}\nnation.{}.{f} = {}\n", n.key(), self.get(n).get(f).unwrap_or(0.0));
            }
        }
        s
    }
}
