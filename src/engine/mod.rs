//! Headless strategic engine for The Age of Colonials.
//!
//! Pure data + functions, deterministic from a seed. Implements docs/TURN_PHASES.md
//! (planning / commit / execution / report) and docs/LOGISTICS.md (tooth and tail,
//! rations, powder, healing, explorers). Battles are auto-resolved with the tactical
//! simulator in `src/bin/battle/sim.rs` (rules unchanged; per-unit modifiers default to 0).
//! Campaign economy, personnel, trade and roads live in `campaign`.

#[path = "../economy.rs"]
pub mod economy;
#[path = "../bin/battle/sim.rs"]
pub mod sim;

pub mod ai;
pub mod battle;
pub mod budget;
pub mod campaign;
pub mod fog;
pub mod logistics;
pub mod map;
pub mod names;
pub mod nations;
pub mod params;
pub mod settlers;
pub mod units;
pub mod world;

#[cfg(test)]
mod tests;

pub use campaign::{RoadProject, Route, RouteKind, TrainOrder};
pub use map::{Map, Terrain, Tile};
pub use nations::{Nation, NationMods, NationTable};
pub use params::EngineParams;
pub use settlers::Settler;
pub use units::*;
pub use world::*;

/// Deterministic xorshift64* RNG used everywhere in the engine.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(mix(seed) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
    pub fn f01(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// splitmix64 finaliser: hash a seed (or a combination of seeds).
pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
