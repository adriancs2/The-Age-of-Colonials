//! Detection (LOGISTICS.md 6.2-6.3) and per-side intel with last-known positions.

use super::map::{cheb, Map, Terrain, Tile};
use super::params::EngineParams;
use super::units::{SideId, UnitId};
use std::collections::BTreeMap;

fn sight_cost(t: Terrain, p: &EngineParams) -> f32 {
    match t {
        Terrain::Forest | Terrain::Hills => p.sight_cost_rough,
        Terrain::Mountain => p.sight_cost_mountain,
        _ => p.sight_cost_open,
    }
}

/// Effective radius of an observer on `at` with base radius r (hill/mountain bonus).
pub fn observer_radius(map: &Map, at: Tile, r: i32, p: &EngineParams) -> i32 {
    r + match map.at(at) {
        Terrain::Hills => p.hill_sight_bonus as i32,
        Terrain::Mountain => p.mountain_sight_bonus as i32,
        _ => 0,
    }
}

/// Sight flood fill: tile -> sight budget spent. A mountain tile is seen but stops the fill
/// unless the observer stands on a mountain.
pub fn vision(map: &Map, at: Tile, radius: i32, p: &EngineParams) -> BTreeMap<Tile, f32> {
    let r = observer_radius(map, at, radius, p) as f32;
    let on_mountain = map.at(at) == Terrain::Mountain;
    let mut seen: BTreeMap<Tile, f32> = BTreeMap::new();
    seen.insert(at, 0.0);
    let mut frontier = vec![at];
    while let Some(t) = frontier.pop() {
        let c = seen[&t];
        if t != at && map.at(t) == Terrain::Mountain && !on_mountain {
            continue;
        }
        for n in map.neighbours(t) {
            let nc = c + sight_cost(map.at(n), p);
            if nc <= r + 1e-4 && seen.get(&n).is_none_or(|&o| nc < o) {
                seen.insert(n, nc);
                frontier.push(n);
            }
        }
    }
    seen
}

/// Does an observer (radius r) detect a target on `target`? Forest conceals: only within
/// floor(r / div) (min 1) Chebyshev tiles.
pub fn detects(map: &Map, at: Tile, radius: i32, target: Tile, p: &EngineParams) -> bool {
    let d = cheb(at, target);
    let r = observer_radius(map, at, radius, p);
    if d > r {
        return false;
    }
    if map.at(target) == Terrain::Forest && d > ((r as f32 / p.forest_conceal_div).floor() as i32).max(1) {
        return false;
    }
    vision(map, at, radius, p).contains_key(&target)
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Sighting {
    pub unit: UnitId,
    pub tile: Tile,
    pub day: u32,
    /// Strength estimate range (figures).
    pub strength: (f32, f32),
    pub explorer_only: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Intel {
    pub side: SideId,
    pub ghosts: BTreeMap<UnitId, Sighting>,
}

impl Intel {
    pub fn age(&self, unit: UnitId, today: u32) -> Option<u32> {
        self.ghosts.get(&unit).map(|s| today.saturating_sub(s.day))
    }
    pub fn prune(&mut self, today: u32, max_age: u32) {
        self.ghosts.retain(|_, s| today.saturating_sub(s.day) <= max_age);
    }
}

/// Strength error band from the number of explorers of the observer.
pub fn strength_error(e: u32, p: &EngineParams) -> f32 {
    if e >= 3 {
        p.strength_err_e3
    } else if e >= 1 {
        p.strength_err_e1
    } else {
        p.strength_err_e0
    }
}
