//! Player city on the main map: placed buildings, stockpile, population and ticks.
//! Uses the runtime `EconParams` (see economy.rs, docs/ECONOMY.md).
use crate::economy::{spec, BuildingKind, EconParams, Land, Resource, Stock, MAX_LEVEL, RESOURCE_KEYS, STAFF_PRIORITY};

#[derive(Clone, Debug)]
pub struct Placed {
    pub kind: BuildingKind,
    pub level: u8,
    pub gx: i32,
    pub gy: i32,
    pub own: Land,
    pub neighbours: Vec<Land>,
}

impl Placed {
    pub fn land_mod(&self, p: &EconParams) -> f32 {
        match spec(self.kind).produces {
            Some(r) => p.land_modifier(r, self.own, &self.neighbours),
            None => 1.0,
        }
    }
}

/// Per-tick accounting for the city.
#[derive(Clone, Debug, Default)]
pub struct CityLedger {
    pub production: Stock,
    pub consumption: Stock,
    pub upkeep: Stock,
    pub net: Stock,
    pub workforce: f32,
    pub workers_needed: f32,
    /// Per building (same order as `City::buildings`): staffing ratio and output per tick.
    pub staffing: Vec<f32>,
    pub output: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct City {
    pub tick: u32,
    pub pop: f32,
    pub stock: Stock,
    pub buildings: Vec<Placed>,
    pub last_migration: f32,
}

fn fmt_cost(c: &Stock) -> String {
    let v: Vec<String> = c.iter().enumerate().filter(|(_, v)| **v > 0.0).map(|(i, v)| if *v < 10.0 && v.fract() != 0.0 { format!("{:.1} {}", v, RESOURCE_KEYS[i]) } else { format!("{:.0} {}", v, RESOURCE_KEYS[i]) }).collect();
    if v.is_empty() { "free".into() } else { v.join(", ") }
}

pub fn cost_label(c: &Stock) -> String {
    fmt_cost(c)
}

impl City {
    pub fn new(p: &EconParams) -> Self {
        City { tick: 0, pop: p.start_pop, stock: p.start_stock, buildings: vec![], last_migration: 0.0 }
    }

    pub fn hall(&self) -> Option<&Placed> {
        self.buildings.iter().find(|b| b.kind == BuildingKind::CityHall)
    }

    pub fn ch_level(&self) -> u8 {
        self.hall().map(|h| h.level).unwrap_or(0)
    }

    pub fn radius(&self, p: &EconParams) -> i32 {
        p.radius(self.ch_level().max(1))
    }

    pub fn at(&self, gx: i32, gy: i32) -> Option<usize> {
        self.buildings.iter().position(|b| b.gx == gx && b.gy == gy)
    }

    pub fn capacity(&self, p: &EconParams) -> f32 {
        self.buildings.iter().filter(|b| b.kind == BuildingKind::Housing).map(|b| p.housing_cap[b.level.min(MAX_LEVEL) as usize]).sum::<f32>().max(0.0)
    }

    fn afford(&self, c: &Stock) -> bool {
        self.stock.iter().zip(c).all(|(s, c)| s + 1e-3 >= *c)
    }

    fn missing(&self, c: &Stock) -> String {
        let v: Vec<String> = (0..5).filter(|&i| self.stock[i] + 1e-3 < c[i]).map(|i| format!("{:.0} {}", c[i] - self.stock[i], RESOURCE_KEYS[i])).collect();
        format!("Not enough resources (need {} more)", v.join(", "))
    }

    /// Placement check without side effects. `land(x, y)` reads the map.
    pub fn check_build<F: Fn(i32, i32) -> Option<Land>>(&self, p: &EconParams, k: BuildingKind, gx: i32, gy: i32, land: F) -> Result<(Land, Vec<Land>), String> {
        let own = land(gx, gy).ok_or("Outside the map")?;
        let mut nb = Vec::with_capacity(8);
        for dy in -1..=1 {
            for dx in -1..=1 {
                if (dx, dy) != (0, 0) {
                    if let Some(l) = land(gx + dx, gy + dy) {
                        nb.push(l);
                    }
                }
            }
        }
        if self.at(gx, gy).is_some() {
            return Err("Tile is occupied".into());
        }
        match self.hall() {
            None if k != BuildingKind::CityHall => return Err("Place the City Hall first".into()),
            Some(_) if k == BuildingKind::CityHall => return Err("Only one City Hall per city".into()),
            Some(h) => {
                let r = p.radius(h.level);
                if (gx - h.gx).abs().max((gy - h.gy).abs()) > r {
                    return Err(format!("Outside the city radius ({r})"));
                }
            }
            None => {}
        }
        if own == Land::Mountain && spec(k).produces.map_or(true, |r| !matches!(r, Resource::Metal | Resource::Gold)) {
            return Err("Only mines can be built on mountains".into());
        }
        if !p.can_build_on(k, own, &nb) {
            let why = match k {
                _ if matches!(own, Land::Ocean | Land::Coast) => "Cannot build on water".to_string(),
                BuildingKind::Port => "A Port needs a water neighbour".to_string(),
                _ => format!("Bad land for a {} (no {} source here)", spec(k).name, spec(k).produces.map(|r| RESOURCE_KEYS[r.idx()]).unwrap_or("")),
            };
            return Err(why);
        }
        let c = p.cost_to_level(k, 1);
        if !self.afford(&c) {
            return Err(self.missing(&c));
        }
        Ok((own, nb))
    }

    pub fn build<F: Fn(i32, i32) -> Option<Land>>(&mut self, p: &EconParams, k: BuildingKind, gx: i32, gy: i32, land: F) -> Result<(), String> {
        let (own, neighbours) = self.check_build(p, k, gx, gy, land)?;
        let c = p.cost_to_level(k, 1);
        for i in 0..5 {
            self.stock[i] -= c[i];
        }
        self.buildings.push(Placed { kind: k, level: 1, gx, gy, own, neighbours });
        Ok(())
    }

    /// Why the building at index `i` cannot be upgraded now (None = it can).
    pub fn upgrade_block(&self, p: &EconParams, i: usize) -> Option<String> {
        let b = &self.buildings[i];
        if b.level >= MAX_LEVEL {
            return Some("Already at max level".into());
        }
        let to = b.level + 1;
        if b.kind == BuildingKind::CityHall {
            let req = p.city_hall_pop_req[to as usize];
            if self.pop + 1e-3 < req {
                return Some(format!("Needs population {req:.0} (have {:.0})", self.pop));
            }
        } else if b.level >= self.ch_level() {
            return Some("Capped at the City Hall level".into());
        }
        let c = p.cost_to_level(b.kind, to);
        if !self.afford(&c) {
            return Some(self.missing(&c));
        }
        None
    }

    pub fn upgrade(&mut self, p: &EconParams, gx: i32, gy: i32) -> Result<u8, String> {
        let i = self.at(gx, gy).ok_or("No building there")?;
        if let Some(e) = self.upgrade_block(p, i) {
            return Err(e);
        }
        let b = &mut self.buildings[i];
        b.level += 1;
        let c = p.cost_to_level(b.kind, b.level);
        for k in 0..5 {
            self.stock[k] -= c[k];
        }
        Ok(self.buildings[i].level)
    }

    pub fn ledger(&self, p: &EconParams) -> CityLedger {
        let civ = self.pop.max(0.0);
        let workforce = civ * p.workforce_share;
        let n = self.buildings.len();
        let mut order: Vec<usize> = (0..n).collect();
        let rank = |k: BuildingKind| STAFF_PRIORITY.iter().position(|&x| x == k).unwrap_or(STAFF_PRIORITY.len());
        order.sort_by_key(|&i| rank(self.buildings[i].kind));
        let mut l = CityLedger { workforce, staffing: vec![1.0; n], output: vec![0.0; n], ..Default::default() };
        let mut left = workforce;
        for &i in &order {
            let b = &self.buildings[i];
            let need = p.workers_needed(b.kind, b.level);
            l.workers_needed += need;
            l.staffing[i] = if need <= 0.0 { 1.0 } else { (left / need).clamp(0.0, 1.0) };
            left = (left - need).max(0.0);
        }
        for (i, b) in self.buildings.iter().enumerate() {
            if let Some((r, v)) = p.output(b.kind, b.level, b.land_mod(p), l.staffing[i]) {
                l.production[r.idx()] += v;
                l.output[i] = v;
            }
            let up = p.bp(b.kind).upkeep_per_level;
            for k in 0..5 {
                l.upkeep[k] += up[k] * b.level as f32;
            }
        }
        l.production[Resource::Gold.idx()] += p.tax_per_civilian * civ;
        for k in 0..5 {
            l.consumption[k] = p.per_civilian[k] * civ;
            l.net[k] = l.production[k] - l.consumption[k] - l.upkeep[k];
        }
        l
    }

    /// One tick: production - consumption - upkeep, then migration.
    pub fn step(&mut self, p: &EconParams) {
        let l = self.ledger(p);
        for k in 0..5 {
            self.stock[k] = (self.stock[k] + l.net[k]).max(0.0);
        }
        let culture: u32 = self.buildings.iter().filter(|b| b.kind == BuildingKind::Culture).map(|b| b.level as u32).sum();
        let d = p.migration(self.pop, self.capacity(p), culture, self.stock[Resource::Food.idx()]);
        self.pop = (self.pop + d).max(0.0);
        self.last_migration = d;
        self.tick += 1;
    }

    pub fn json(&self, p: &EconParams) -> String {
        let l = self.ledger(p);
        let st = |s: &Stock| {
            let v: Vec<String> = (0..5).map(|i| format!("\"{}\":{:.2}", RESOURCE_KEYS[i], s[i])).collect();
            format!("{{{}}}", v.join(","))
        };
        let bs: Vec<String> = self
            .buildings
            .iter()
            .enumerate()
            .map(|(i, b)| {
                format!(
                    "{{\"kind\":\"{}\",\"level\":{},\"gx\":{},\"gy\":{},\"land\":\"{:?}\",\"land_mod\":{:.2},\"workers\":{:.0},\"staffing\":{:.3},\"output\":{:.3},\"produces\":\"{}\"}}",
                    b.kind.key(), b.level, b.gx, b.gy, b.own, b.land_mod(p), p.workers_needed(b.kind, b.level), l.staffing[i], l.output[i],
                    spec(b.kind).produces.map(|r| RESOURCE_KEYS[r.idx()]).unwrap_or("")
                )
            })
            .collect();
        let hall = self.hall().map(|h| format!("[{},{}]", h.gx, h.gy)).unwrap_or("null".into());
        format!(
            "{{\"tick\":{},\"pop\":{:.2},\"capacity\":{:.0},\"migration\":{:.3},\"workforce\":{:.1},\"workers_needed\":{:.0},\"city_hall_level\":{},\"city_hall\":{},\"radius\":{},\"stock\":{},\"net\":{},\"production\":{},\"upkeep\":{},\"consumption\":{},\"buildings\":[{}]}}",
            self.tick, self.pop, self.capacity(p), self.last_migration, l.workforce, l.workers_needed, self.ch_level(), hall, self.radius(p),
            st(&self.stock), st(&l.net), st(&l.production), st(&l.upkeep), st(&l.consumption), bs.join(",")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_tick_upgrade() {
        let p = EconParams::default();
        let mut c = City::new(&p);
        let land = |x: i32, _y: i32| if x > 20 { Some(Land::Ocean) } else if x < 3 { Some(Land::Forest) } else { Some(Land::Grassland) };
        assert!(c.build(&p, BuildingKind::Farm, 5, 5, land).is_err());
        c.build(&p, BuildingKind::CityHall, 5, 5, land).unwrap();
        assert!(c.build(&p, BuildingKind::CityHall, 6, 5, land).is_err());
        assert!(c.build(&p, BuildingKind::Farm, 5, 5, land).is_err());
        c.build(&p, BuildingKind::Farm, 6, 5, land).unwrap();
        assert!(c.build(&p, BuildingKind::Mill, 7, 5, land).is_err()); // no forest
        c.build(&p, BuildingKind::Mill, 2, 5, land).unwrap();
        c.build(&p, BuildingKind::Housing, 5, 6, land).unwrap();
        let food = c.stock[3];
        c.step(&p);
        assert_eq!(c.tick, 1);
        assert!(c.stock[3] != food);
        assert!(c.upgrade(&p, 6, 5).is_err()); // capped by city hall level 1
        assert!(c.upgrade(&p, 5, 5).is_err()); // pop requirement
    }
}
