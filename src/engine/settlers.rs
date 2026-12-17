//! Settlers (designer add-on 2026-12): a unit that founds cities.
//!
//! - Game start (settler scenario): each side has one Settler and a small battalion, no city.
//! - A Settler founds a city on its own tile: land (no sea, no mountain), at least
//!   `city_min_dist` from every city centre. The new city is City Hall L1 with the documented
//!   L1 starting set; the Settler's people become its citizens.
//! - City Halls of level `settler_min_ch`+ produce Settlers (people + wood, food, gold).
//! - A Settler caught alone (enemy battalion on or next to it, no friendly battalion on its
//!   tile) is lost. A side with no city and no Settler is out (survival rule).

use super::campaign::{port_site_at, sea_tiles_within};
use super::economy::{SimCity, Stock};
use super::map::{cheb, Terrain, Tile};
use super::units::{SideId, UnitId};
use super::world::{ReportKind, World};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Settler {
    pub id: UnitId,
    pub side: SideId,
    pub tile: Tile,
    pub mp: f32,
    /// People who will become the new city's citizens.
    pub pop: f32,
    pub route: Vec<Tile>,
    /// Where it is going (None = stays).
    pub target: Option<Tile>,
    /// Found the city on arrival at `target`.
    pub found_on_arrival: bool,
    /// Turns the AI has been searching (forces a decision).
    pub age_turns: u32,
    #[serde(default)]
    pub turn_tiles_moved: u32,
}

impl World {
    pub fn settler(&self, id: UnitId) -> Option<&Settler> {
        self.settlers.iter().find(|s| s.id == id)
    }

    pub fn add_settler(&mut self, side: SideId, tile: Tile, pop: f32) -> UnitId {
        let id = self.new_id();
        self.settlers.push(Settler { id, side, tile, mp: 0.0, pop, route: vec![], target: None, found_on_arrival: false, age_turns: 0, turn_tiles_moved: 0 });
        id
    }

    /// Radius a newly founded (City Hall L1) city covers.
    pub fn found_radius(&self) -> i32 {
        self.radius_by_ch[1]
    }

    /// Can a city be founded at `t`? Land only (no sea, no mountain), inside the map,
    /// at least `city_min_dist` from every existing city centre.
    pub fn site_valid(&self, t: Tile) -> Result<(), String> {
        if !self.map.inside(t) {
            return Err("outside the map".into());
        }
        match self.map.at(t) {
            Terrain::DeepOcean | Terrain::CoastShallows => return Err("cannot found on water".into()),
            Terrain::Mountain => return Err("cannot found on a mountain".into()),
            _ => {}
        }
        let min = self.p.city_min_dist as i32;
        if let Some(c) = self.cities.iter().find(|c| cheb(c.tile, t) < min) {
            return Err(format!("too close to {} (min {min} tiles)", c.name));
        }
        Ok(())
    }

    /// Site score for the AI: land resources inside the L1 radius (food, wood, metal/gold
    /// sources), a coastal bonus when the radius covers sea next to land (a Port site), and a
    /// small penalty per tile of distance from `from`. Deterministic.
    pub fn site_score(&self, t: Tile, from: Tile) -> f32 {
        if self.site_valid(t).is_err() {
            return f32::NEG_INFINITY;
        }
        let r = self.found_radius();
        let (mut food, mut wood, mut ore, mut land) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for dy in -r..=r {
            for dx in -r..=r {
                let n = (t.0 + dx, t.1 + dy);
                if !self.map.inside(n) {
                    continue;
                }
                match self.map.at(n) {
                    Terrain::Grassland => food += 1.0,
                    Terrain::River => {
                        food += 1.0;
                        ore += 0.5
                    }
                    Terrain::Forest => wood += 1.0,
                    Terrain::Hills | Terrain::Mountain => ore += 1.0,
                    Terrain::Desert | Terrain::Tundra | Terrain::Arctic => {}
                    _ => continue,
                }
                land += 1.0;
            }
        }
        // balanced land is worth more than one resource only
        let mut s = food.min(60.0) + 1.5 * wood.min(25.0) + 2.0 * ore.min(20.0) + 0.1 * land;
        if port_site_at(&self.map, t, r).is_some() && sea_tiles_within(&self.map, t, r) >= 3 {
            s += 25.0;
        }
        s - 1.5 * cheb(t, from) as f32
    }

    /// Best site within `radius` of `from` (None if nothing valid).
    pub fn best_site(&self, from: Tile, radius: i32, avoid: &[Tile]) -> Option<Tile> {
        let mut best: Option<(f32, Tile)> = None;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let t = (from.0 + dx, from.1 + dy);
                let mut s = self.site_score(t, from);
                if !s.is_finite() || self.map.find_path(from, t, &|_| 0.0).is_none() && t != from {
                    continue;
                }
                // keep away from the enemy
                if let Some(d) = avoid.iter().map(|a| cheb(*a, t)).min() {
                    if d < 10 {
                        s -= 4.0 * (10 - d) as f32;
                    }
                }
                if best.is_none_or(|b| s > b.0 + 1e-4 || ((s - b.0).abs() <= 1e-4 && t < b.1)) {
                    best = Some((s, t));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Send a Settler towards a tile; `found` = found the city on arrival.
    pub fn order_settler(&mut self, id: UnitId, to: Tile, found: bool) -> Result<(), String> {
        let s = self.settlers.iter_mut().find(|s| s.id == id).ok_or("no such settler")?;
        s.target = Some(to);
        s.found_on_arrival = found;
        s.route.clear();
        Ok(())
    }

    /// Found a city with a Settler on its current tile. Returns the new city.
    pub fn found_city(&mut self, id: UnitId, name: Option<String>) -> Result<usize, String> {
        let s = self.settler(id).cloned().ok_or("no such settler")?;
        self.site_valid(s.tile)?;
        let mut econ = SimCity::new();
        econ.auto_recruit = false;
        econ.pop = s.pop.max(100.0);
        let n = self.cities.iter().filter(|c| c.side == s.side).count() + 1;
        let name = name.unwrap_or_else(|| format!("{}{}", self.sides[s.side].name.chars().next().unwrap_or('C'), n + self.metrics.sides[s.side].cities_founded as usize * 10));
        let c = self.add_city(s.side, &name, s.tile, econ);
        self.map.set(s.tile, Terrain::Grassland);
        self.settlers.retain(|x| x.id != id);
        self.metrics.sides[s.side].cities_founded += 1;
        // homeless battalions of the side take the new city as home
        let valid: Vec<bool> = self.battalions.iter().map(|b| self.cities.get(b.home).is_some_and(|h| h.side == b.side)).collect();
        for (b, ok) in self.battalions.iter_mut().zip(valid) {
            if b.side == s.side && !ok {
                b.home = c;
            }
        }
        let port = if self.coastal(c) { "coastal (Port possible)" } else { "inland" };
        self.report(3, Some(s.side), ReportKind::Built, Some(s.tile), format!("{name} founded at {:?} with {:.0} people, {port}", s.tile, s.pop));
        self.events_this_turn += 1;
        Ok(c)
    }

    /// Cost of one Settler (wood, food, gold; people on top).
    pub fn settler_cost(&self) -> Stock {
        [self.p.settler_wood, 0.0, self.p.settler_gold, self.p.settler_food, 0.0]
    }

    /// The City Hall produces a Settler (instantly, standing in the city centre).
    pub fn build_settler(&mut self, c: usize) -> Result<UnitId, String> {
        if (self.cities[c].econ.ch as f32) < self.p.settler_min_ch {
            return Err(format!("needs City Hall L{}", self.p.settler_min_ch));
        }
        let e = &self.cities[c].econ;
        let civ = e.pop - e.army.drafted();
        if civ - self.p.settler_pop < self.p.settler_min_pop {
            return Err("not enough people".into());
        }
        let cost = self.settler_cost();
        if !self.can_pay(c, &cost) {
            return Err("cannot pay the Settler".into());
        }
        for k in 0..5 {
            self.cities[c].econ.stock[k] = (self.cities[c].econ.stock[k] - cost[k]).max(0.0);
        }
        self.cities[c].econ.pop -= self.p.settler_pop;
        let (side, t) = (self.cities[c].side, self.cities[c].tile);
        let id = self.add_settler(side, t, self.p.settler_pop);
        self.metrics.sides[side].settlers_built += 1;
        let n = self.cities[c].name.clone();
        self.report(3, Some(side), ReportKind::Training, Some(t), format!("{n}: a Settler leaves the city"));
        Ok(id)
    }

    /// Settler movement for one sub-step (same multi-tile rule as battalions).
    pub(crate) fn settler_movement(&mut self) {
        let subs = self.p.substeps.max(1.0);
        for k in 0..self.settlers.len() {
            let Some(goal) = self.settlers[k].target else { continue };
            let here = self.settlers[k].tile;
            if goal != here {
                if self.settlers[k].route.last() != Some(&goal) || self.settlers[k].route.first().is_none_or(|n| cheb(*n, here) != 1) {
                    self.settlers[k].route = self.map.find_path(here, goal, &|_| 0.0).unwrap_or_default();
                }
                self.settlers[k].mp += self.p.march_tiles_per_day * self.p.settler_move / subs;
                while let Some(&next) = self.settlers[k].route.first() {
                    let c = self.map.cost(next);
                    if self.settlers[k].mp + 1e-4 < c {
                        break;
                    }
                    let s = &mut self.settlers[k];
                    s.mp -= c;
                    s.tile = next;
                    s.route.remove(0);
                    // an enemy next to it stops it
                    let side = s.side;
                    if self.battalions.iter().any(|b| b.side != side && cheb(b.tile, next) <= 1) {
                        self.settlers[k].mp = 0.0;
                        break;
                    }
                }
                if self.settlers[k].route.is_empty() {
                    self.settlers[k].mp = 0.0;
                }
                self.settlers[k].mp = self.settlers[k].mp.min(3.0);
            }
        }
        // found on arrival
        let ready: Vec<UnitId> = self.settlers.iter().filter(|s| s.found_on_arrival && s.target == Some(s.tile)).map(|s| s.id).collect();
        for id in ready {
            if self.found_city(id, None).is_err() {
                if let Some(s) = self.settlers.iter_mut().find(|s| s.id == id) {
                    s.found_on_arrival = false;
                    s.target = None;
                }
            }
        }
    }

    /// Settlers caught alone by an enemy battalion are lost.
    pub(crate) fn settler_losses(&mut self, sub: u8) {
        let mut lost = vec![];
        for s in &self.settlers {
            let enemy = self.battalions.iter().find(|b| b.side != s.side && !b.figures.is_empty() && cheb(b.tile, s.tile) <= 1);
            let escort = self.battalions.iter().any(|b| b.side == s.side && !b.figures.is_empty() && b.tile == s.tile);
            if let (Some(e), false) = (enemy, escort) {
                lost.push((s.id, s.side, s.tile, e.name.clone()));
            }
        }
        for (id, side, t, by) in lost {
            self.settlers.retain(|s| s.id != id);
            self.metrics.sides[side].settlers_lost += 1;
            self.report(sub, Some(side), ReportKind::Lost, Some(t), format!("Settler {id} caught by {by}"));
            self.events_this_turn += 1;
        }
    }

    /// Settler start: one Settler and a small, supplied battalion per side, no city.
    pub fn settler_start(&mut self, side: SideId, tile: Tile) -> (UnitId, UnitId) {
        let sid = self.add_settler(side, tile, self.p.start_settler_pop);
        let mut figs = vec![];
        for (k, n) in [(super::units::FigKind::Infantry, self.p.start_bat_inf), (super::units::FigKind::Cavalry, self.p.start_bat_cav), (super::units::FigKind::Artillery, self.p.start_bat_art)] {
            for _ in 0..n as u32 {
                let f = self.figure_for(side, k, 1);
                figs.push(f);
            }
        }
        let name = self.suggest_general_name(side);
        let g = super::units::GeneralInfo::new(name, self.p.gen_start_level as u8, super::units::FigKind::General);
        let bid = self.add_battalion_with(side, usize::MAX, tile, g, figs);
        let tail = 2u32;
        let powder = super::logistics::powder_reserve(tail, &self.p);
        let food = (self.p.tail_food_share * tail as f32) as i32;
        if let Some(b) = self.bat_mut(bid) {
            b.mobilised = true;
            b.tail = tail;
            b.food = food;
            b.powder = powder;
        }
        (sid, bid)
    }

    /// Population that a side's Settlers carry (for reports).
    pub fn settler_people(&self, side: SideId) -> f32 {
        self.settlers.iter().filter(|s| s.side == side).map(|s| s.pop).sum::<f32>()
    }
}
