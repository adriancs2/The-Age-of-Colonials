//! Campaign economy and personnel on top of the world: Fort training, generals (promotion,
//! experience, upgrades), soldier experience, emergency drafts, trade routes (ports and
//! roads), road building and the gold rules (designer decisions of 2026-12, see
//! docs/ENGINE_SIM.md and docs/ENGINE_DECISIONS.md).

use super::economy::{self as eco, BuildingKind, Stock, RESOURCE_VALUE};
use super::map::{cheb, Tile};
use super::units::*;
use super::world::{ReportKind, World};
use super::{mix, Rng};
use std::collections::{BTreeSet, VecDeque};

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

/// One line of a Fort training queue.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct TrainOrder {
    pub kind: FigKind,
    pub level: u8,
    pub n: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    /// Own port <-> the nation's motherland: exports raw goods for gold, buys manufactures.
    Motherland,
    /// Own port -> a port of another nation at peace: exports for gold.
    Foreign,
    /// Own port -> own port: cargo transfer.
    SeaCargo,
    /// Own city -> own city along a road: overland cargo transfer.
    RoadCargo,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Route {
    pub id: u32,
    pub side: usize,
    pub kind: RouteKind,
    pub from: usize,
    /// Destination city (None = motherland).
    pub to: Option<usize>,
    /// Resources shipped out each trip: (resource index, wanted amount; 0 = as much as fits).
    pub cargo: Vec<(usize, f32)>,
    /// Motherland purchases each trip: (resource index, amount).
    pub buy: Vec<(usize, f32)>,
    /// Days of a full cycle (load, travel, unload, return).
    pub trip_days: u32,
    /// Days left in the current cycle.
    pub timer: u32,
    /// Cargo on board, delivered at the end of the cycle.
    pub in_transit: Stock,
    /// Gold paid to the origin at the end of the cycle.
    pub gold_due: f32,
    pub trips: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct RoadProject {
    pub id: u32,
    pub side: usize,
    pub from: usize,
    pub to: usize,
    pub path: Vec<Tile>,
    /// Index of the next tile to build.
    pub next: usize,
    /// Build days accumulated on the next tile.
    pub progress: f32,
}

pub const RES_NAMES: [&str; 5] = ["wood", "metal", "gold", "food", "goods"];

fn unit_of(k: FigKind) -> eco::Unit {
    match k {
        FigKind::Infantry => eco::Unit::Infantry,
        FigKind::Cavalry => eco::Unit::Cavalry,
        FigKind::Artillery => eco::Unit::Artillery,
        FigKind::General => eco::Unit::General,
    }
}

fn army_add(a: &mut eco::Army, k: FigKind, d: i32) {
    let f = |x: &mut u32| *x = (*x as i32 + d).max(0) as u32;
    match k {
        FigKind::Infantry => f(&mut a.infantry),
        FigKind::Cavalry => f(&mut a.cavalry),
        FigKind::Artillery => f(&mut a.artillery),
        FigKind::General => f(&mut a.generals),
    }
}

impl World {
    // -----------------------------------------------------------------------
    // Gold rules
    // -----------------------------------------------------------------------

    /// Can the city pay `cost` from its available (unreserved) stock? At 0 gold nothing that
    /// costs gold can be done (decision 5).
    pub fn can_pay(&self, c: usize, cost: &Stock) -> bool {
        let av = self.available(c);
        (0..5).all(|k| cost[k] <= 0.0 || av[k] + 1e-3 >= cost[k])
    }
    fn pay(&mut self, c: usize, cost: &Stock) {
        for k in 0..5 {
            self.cities[c].econ.stock[k] = (self.cities[c].econ.stock[k] - cost[k]).max(0.0);
        }
    }

    /// After the city's economy tick: apply the nation's gold mine modifier. There is no tax and
    /// no gold upkeep (decision N1): gold comes only from gold mines and trade.
    pub(crate) fn gold_adjust(&mut self, c: usize) {
        let l = self.cities[c].econ.ledger(false);
        let gm = self.mods(self.cities[c].side).gold_mult;
        let st = &mut self.cities[c].econ.stock[2];
        *st = (*st + l.production[2] * (gm - 1.0)).max(0.0);
    }

    /// Gold mine output per day of a city (after the nation modifier).
    pub fn mine_gold(&self, c: usize) -> f32 {
        self.cities[c].econ.ledger(false).production[2] * self.mods(self.cities[c].side).gold_mult
    }

    /// Daily gold balance of a city as the engine applies it (mines; nothing drains gold).
    pub fn gold_net(&self, c: usize) -> f32 {
        let l = self.cities[c].econ.ledger(false);
        l.net[2] + l.production[2] * (self.mods(self.cities[c].side).gold_mult - 1.0)
    }

    // -----------------------------------------------------------------------
    // Fort training
    // -----------------------------------------------------------------------

    /// Recruit cost of one figure trained at `level` (ECONOMY.md unit cost x level multiplier x
    /// nation modifier on gold and metal). Population is drafted on top (10 people).
    pub fn train_cost(&self, side: usize, kind: FigKind, level: u8) -> Stock {
        let m = match level {
            0 | 1 => 1.0,
            2 => self.p.train_cost_l2,
            3 => self.p.train_cost_l3,
            _ => self.p.train_cost_l4,
        };
        let nm = self.mods(side).train_cost_mult;
        let mut c = eco::unit_cost(unit_of(kind));
        for (k, v) in c.iter_mut().enumerate() {
            *v *= m * if k == 1 || k == 2 { nm } else { 1.0 };
        }
        c
    }

    /// Highest level the city's Fort can train (0 = no Fort).
    pub fn max_train_level(&self, c: usize) -> u8 {
        (self.cities[c].fort_level() as f32).min(self.p.train_max_level) as u8
    }

    /// Queue `n` recruits of `kind` at `level` in a city's Fort (human or city manager).
    pub fn order_training(&mut self, side: usize, c: usize, kind: FigKind, level: u8, n: u32) -> Result<(), String> {
        if self.cities.get(c).map(|x| x.side) != Some(side) {
            return Err("not your city".into());
        }
        if kind == FigKind::General {
            return Err("generals are promoted from soldiers, not trained".into());
        }
        let max = self.max_train_level(c);
        if max == 0 {
            return Err("the city has no Fort".into());
        }
        if level == 0 || level > max {
            return Err(format!("the Fort trains up to L{max}"));
        }
        if kind == FigKind::Artillery && !self.side_has_artillery(side) {
            return Err("this nation fields no artillery".into());
        }
        if kind == FigKind::Artillery && self.cities[c].building_level(BuildingKind::PowderMill) == 0 {
            return Err("artillery needs a Powder Mill".into());
        }
        if n == 0 {
            return Ok(());
        }
        match self.cities[c].train_queue.iter_mut().find(|o| o.kind == kind && o.level == level) {
            Some(o) => o.n += n,
            None => self.cities[c].train_queue.push(TrainOrder { kind, level, n }),
        }
        Ok(())
    }

    /// Daily Fort output: `fort_train_per_level` x Fort level figures from the queue, each paid
    /// when it starts (gold, metal... and 10 people). A recruit the city cannot pay waits.
    pub(crate) fn fort_training(&mut self) {
        for c in 0..self.cities.len() {
            if self.cities[c].train_queue.is_empty() {
                self.cities[c].train_progress = 0.0;
                continue;
            }
            let side = self.cities[c].side;
            let cap = self.p.fort_train_per_level * self.cities[c].fort_level() as f32;
            // idle capacity is not banked
            self.cities[c].train_progress = (self.cities[c].train_progress + cap).min(cap.max(1.0));
            let mut done = 0;
            while self.cities[c].train_progress >= 1.0 {
                let Some(o) = self.cities[c].train_queue.first().cloned() else { break };
                let cost = self.train_cost(side, o.kind, o.level);
                let civ = self.cities[c].econ.pop - self.cities[c].econ.army.drafted();
                if !self.can_pay(c, &cost) || civ - eco::PEOPLE_PER_FIGURE < self.p.train_min_pop {
                    break;
                }
                self.pay(c, &cost);
                for k in 0..5 {
                    self.metrics.sides[side].train_cost[k] += cost[k];
                }
                self.metrics.sides[side].trained += 1;
                army_add(&mut self.cities[c].econ.army, o.kind, 1);
                let f = self.figure_for(side, o.kind, o.level);
                self.cities[c].depot.push(f);
                self.cities[c].train_progress -= 1.0;
                done += 1;
                let q = &mut self.cities[c].train_queue;
                q[0].n -= 1;
                if q[0].n == 0 {
                    q.remove(0);
                }
            }
            self.cities[c].train_progress = self.cities[c].train_progress.min(cap.max(1.0));
            if done > 0 && self.cities[c].train_queue.is_empty() {
                let (n, t) = (self.cities[c].name.clone(), self.cities[c].tile);
                self.report(3, Some(side), ReportKind::Training, Some(t), format!("{n}: Fort training queue completed"));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Generals
    // -----------------------------------------------------------------------

    /// Promote a depot soldier of city `c` (by figure tag, or the best soldier when None) to
    /// general of a new battalion standing in the city. Consumes the soldier; costs the
    /// ECONOMY.md promotion (gold, goods). `name` None = suggested name.
    pub fn promote_general(&mut self, side: usize, c: usize, tag: Option<u32>, name: Option<String>) -> Result<UnitId, String> {
        if self.cities.get(c).map(|x| x.side) != Some(side) {
            return Err("not your city".into());
        }
        let depot = &self.cities[c].depot;
        let idx = match tag {
            Some(t) => depot.iter().position(|f| f.tag == t).ok_or("no such soldier in the depot")?,
            None => (0..depot.len()).max_by_key(|&i| (depot[i].level, depot[i].kills, depot[i].kind == FigKind::Infantry, std::cmp::Reverse(i))).ok_or("no soldier in the depot")?,
        };
        let cost = eco::unit_cost(eco::Unit::General);
        if !self.can_pay(c, &cost) {
            return Err("cannot pay the promotion".into());
        }
        self.pay(c, &cost);
        let f = self.cities[c].depot.remove(idx);
        army_add(&mut self.cities[c].econ.army, f.kind, -1);
        army_add(&mut self.cities[c].econ.army, FigKind::General, 1);
        let name = name.unwrap_or_else(|| self.suggest_general_name(side));
        let g = GeneralInfo::new(name.clone(), f.level, f.kind);
        let tile = self.cities[c].tile;
        let id = self.add_battalion_with(side, c, tile, g, vec![]);
        self.metrics.sides[side].promotions += 1;
        let cn = self.cities[c].name.clone();
        self.report(3, Some(side), ReportKind::Promotion, Some(tile), format!("{cn}: {name} (L{}, from {:?}) promoted general", f.level, f.kind));
        Ok(id)
    }

    /// Battalion editor: move up to `n` soldiers of `kind` (best level first) from the depot of
    /// the city the battalion stands in into the battalion, within its general's slot cap.
    /// Returns how many moved.
    pub fn depot_to_battalion(&mut self, bat: UnitId, kind: FigKind, n: u32) -> Result<u32, String> {
        if kind == FigKind::General {
            return Err("generals are promoted, not assigned".into());
        }
        let b = self.bat(bat).ok_or("no such battalion")?;
        let (side, home, tile) = (b.side, b.home, b.tile);
        let c = self.friendly_city_at(side, tile).ok_or("the battalion must stand in one of your cities")?;
        let cap = b.general.slot_cap(&self.p);
        let mut used = b.slots_used();
        let mut moved = 0;
        while moved < n && used + kind.slots() <= cap {
            let depot = &self.cities[c].depot;
            let Some(i) = (0..depot.len()).filter(|&i| depot[i].kind == kind).max_by_key(|&i| (depot[i].level, depot[i].kills)) else { break };
            let f = self.cities[c].depot.remove(i);
            if home != c {
                army_add(&mut self.cities[c].econ.army, kind, -1);
                if let Some(h) = self.cities.get_mut(home).filter(|h| h.side == side) {
                    army_add(&mut h.econ.army, kind, 1);
                }
            }
            used += kind.slots();
            if let Some(b) = self.bat_mut(bat) {
                b.figures.push(f);
            }
            moved += 1;
        }
        if moved == 0 {
            return Err(if used + kind.slots() > cap { "the battalion is full (general's slot cap)".into() } else { format!("no {kind:?} in the depot") });
        }
        Ok(moved)
    }

    /// Battalion editor: send up to `n` soldiers of `kind` (lowest level first) from a battalion
    /// back to the depot of the city it stands in. Returns how many moved.
    pub fn battalion_to_depot(&mut self, bat: UnitId, kind: FigKind, n: u32) -> Result<u32, String> {
        if kind == FigKind::General {
            return Err("the general stays with his battalion".into());
        }
        let b = self.bat(bat).ok_or("no such battalion")?;
        let (side, home, tile) = (b.side, b.home, b.tile);
        let c = self.friendly_city_at(side, tile).ok_or("the battalion must stand in one of your cities")?;
        let mut moved = 0;
        while moved < n {
            let Some(b) = self.bat_mut(bat) else { break };
            let Some(i) = (0..b.figures.len()).filter(|&i| b.figures[i].kind == kind).min_by_key(|&i| (b.figures[i].level, b.figures[i].kills)) else { break };
            let f = b.figures.remove(i);
            if home != c {
                if let Some(h) = self.cities.get_mut(home).filter(|h| h.side == side) {
                    army_add(&mut h.econ.army, kind, -1);
                }
                army_add(&mut self.cities[c].econ.army, kind, 1);
            }
            self.cities[c].depot.push(f);
            moved += 1;
        }
        if moved == 0 {
            return Err(format!("no {kind:?} in the battalion"));
        }
        Ok(moved)
    }

    /// Merge battalion `from` into `into` (same side, same tile): soldiers move up to the slot cap
    /// of `into`'s general; leftovers go to the depot of a city they stand in. The emptied
    /// battalion's general steps down into the depot as a soldier of his arm (or is lost in the
    /// field) and his embedded explorers and wagons join `into`.
    pub fn merge_battalions(&mut self, into: UnitId, from: UnitId) -> Result<(), String> {
        let (a, b) = (self.bat(into).ok_or("no such battalion")?, self.bat(from).ok_or("no such battalion")?);
        if a.side != b.side || a.tile != b.tile || into == from {
            return Err("battalions must be of one side on one tile".into());
        }
        let cap = a.general.slot_cap(&self.p);
        let mut used = a.slots_used();
        let city = self.friendly_city_at(b.side, b.tile);
        let fb = self.bat_mut(from).map(|x| std::mem::take(&mut x.figures)).unwrap_or_default();
        let (ex, food, powder, tail, gen, home_b, side) = {
            let x = self.bat(from).unwrap_or_else(|| unreachable!());
            (x.explorers, x.food, x.powder, x.tail, x.general.clone(), x.home, x.side)
        };
        let home_a = self.bat(into).map(|x| x.home).unwrap_or(home_b);
        let mut moved = vec![];
        let mut rest = vec![];
        for f in fb {
            if f.kind != FigKind::General && used + f.kind.slots() <= cap {
                used += f.kind.slots();
                moved.push(f);
            } else {
                rest.push(f);
            }
        }
        // army bookkeeping when homes differ
        for f in &moved {
            if home_a != home_b {
                if let Some(c) = self.cities.get_mut(home_b).filter(|c| c.side == side) {
                    army_add(&mut c.econ.army, f.kind, -1);
                }
                if let Some(c) = self.cities.get_mut(home_a).filter(|c| c.side == side) {
                    army_add(&mut c.econ.army, f.kind, 1);
                }
            }
        }
        if let Some(x) = self.bat_mut(into) {
            x.figures.extend(moved);
            x.explorers += ex;
            x.food += food;
            x.powder += powder;
            x.tail += tail;
        }
        for mut f in rest {
            if f.kind == FigKind::General {
                f.kind = if gen.origin == FigKind::General { FigKind::Infantry } else { gen.origin };
                if let Some(c) = self.cities.get_mut(home_b).filter(|c| c.side == side) {
                    army_add(&mut c.econ.army, FigKind::General, -1);
                    army_add(&mut c.econ.army, f.kind, 1);
                }
                f.max_hp = fig_stats(f.kind, f.level, &self.sp).0.max(1);
                f.hp = f.hp.min(f.max_hp);
            }
            match city {
                Some(c) if c == home_b => self.cities[c].depot.push(f),
                _ => {
                    // no depot here: the figure stays as a small battalion? keep it simple: it joins
                    // the depot of its home city if that city is still ours, else it is lost
                    if self.cities.get(home_b).is_some_and(|c| c.side == side) {
                        self.cities[home_b].depot.push(f);
                    } else {
                        self.lose_figure(home_b, side, f.kind);
                    }
                }
            }
        }
        self.battalions.retain(|x| x.id != from);
        Ok(())
    }
    /// Spend a general's XP on an upgrade.
    pub fn general_upgrade(&mut self, bat: UnitId, u: GenUpgrade) -> Result<(), String> {
        let p = self.p.clone();
        let b = self.bat_mut(bat).ok_or("no such battalion")?;
        b.general.upgrade(u, &p)
    }

    /// Spend a general's XP to increase his battalion's max travel distance range.
    pub fn upgrade_battalion_travel_range(&mut self, bat: UnitId) -> Result<(), String> {
        self.general_upgrade(bat, GenUpgrade::Range)
    }

    /// Highest general level a city's Fort can train (decision N3: the Fort level, capped by
    /// `gen_fort_max_level`).
    pub fn fort_general_max(&self, c: usize) -> u8 {
        (self.cities[c].fort_level() as f32).min(self.p.gen_fort_max_level) as u8
    }

    /// Gold to train a general one level up at the Fort (`gen_fort_gold` x the new level).
    pub fn general_training_cost(&self, level: u8) -> Stock {
        [0.0, 0.0, self.p.gen_fort_gold * (level as f32 + 1.0), 0.0, 0.0]
    }

    /// Order one turn of Fort training for a battalion's general (decision N3). He must stand in
    /// a friendly city with a Fort that trains above his level; the gold is paid now. At the end
    /// of the turn he rises one level if he is still in that city.
    pub fn order_general_training(&mut self, bat: UnitId) -> Result<(), String> {
        let b = self.bat(bat).ok_or("no such battalion")?;
        let (side, tile, level) = (b.side, b.tile, b.general.level);
        if b.general.fort_training.is_some() {
            return Err("already in training".into());
        }
        let c = self.friendly_city_at(side, tile).ok_or("the general must be in a friendly city")?;
        let max = self.fort_general_max(c);
        if max == 0 {
            return Err("the city has no Fort".into());
        }
        if level >= max {
            return Err(format!("the Fort trains generals up to L{max}"));
        }
        let cost = self.general_training_cost(level);
        if !self.can_pay(c, &cost) {
            return Err("cannot pay the training".into());
        }
        self.pay(c, &cost);
        if let Some(b) = self.bat_mut(bat) {
            b.general.fort_training = Some(c);
            b.order = Order::new(OrderKind::Hold, b.order.stance, b.order.retreat);
            b.route.clear();
        }
        Ok(())
    }

    /// End of a turn: generals in Fort training rise one level if they stayed in the city.
    pub(crate) fn finish_general_training(&mut self) {
        let mut msgs = vec![];
        for i in 0..self.battalions.len() {
            let Some(c) = self.battalions[i].general.fort_training.take() else { continue };
            let b = &self.battalions[i];
            if self.friendly_city_at(b.side, b.tile) == Some(c) {
                let b = &mut self.battalions[i];
                b.general.level = (b.general.level + 1).min(MAX_FIG_LEVEL);
                msgs.push((b.side, b.tile, format!("{} completed Fort training: now L{}", b.general.name, b.general.level)));
            } else {
                msgs.push((b.side, b.tile, format!("{} left the Fort: training lost", b.general.name)));
            }
        }
        for (s, t, m) in msgs {
            self.report(3, Some(s), ReportKind::Promotion, Some(t), m);
        }
    }

    /// The AI's / auto-spend rule: buy the cheapest affordable upgrade, preferring Command while
    /// the battalion is full, then Leadership, Range, and Travel.
    pub fn auto_upgrade_general(&mut self, bat: UnitId) {
        for _ in 0..4 {
            let Some(b) = self.bat(bat) else { return };
            let full = b.slots_used() + 2 > b.general.slot_cap(&self.p);
            let order = if full {
                [GenUpgrade::Command, GenUpgrade::Leadership, GenUpgrade::Range, GenUpgrade::Travel]
            } else {
                [GenUpgrade::Leadership, GenUpgrade::Range, GenUpgrade::Travel, GenUpgrade::Command]
            };
            let mut bought = false;
            for u in order {
                if self.general_upgrade(bat, u).is_ok() {
                    bought = true;
                    break;
                }
            }
            if !bought {
                return;
            }
        }
    }

    /// After a battle: soldier experience level-ups, field promotion of a new general where the
    /// general fell, general XP.
    pub(crate) fn after_battle(&mut self, sub: u8, att: &[UnitId], def: &[UnitId], winner: Option<usize>, strength: [f32; 2]) {
        let p = self.p.clone();
        let sp = self.sp.clone();
        let seed = mix(self.seed ^ 0x6E4E ^ ((self.day as u64) << 12) ^ sub as u64);
        let mut fallen: Vec<(usize, usize)> = vec![];
        for (side_idx, ids) in [att, def].into_iter().enumerate() {
            for &id in ids {
                let mut ups = 0;
                let mut promoted = None;
                {
                    let Some(b) = self.bat_mut(id) else { continue };
                    for f in b.figures.iter_mut() {
                        ups += apply_experience(f, &sp, &p) as u32;
                    }

                    // the general falls by chance, or with his last soldiers
                    let soldiers = b.figures.iter().filter(|f| f.kind != FigKind::General).count();
                    let mut rng = Rng::new(mix(seed ^ id as u64));
                    let pr = p.gen_fall_base + if winner.is_some() && winner != Some(side_idx) { p.gen_fall_defeat } else { 0.0 };
                    if soldiers == 0 || rng.f01() < pr {
                        b.figures.retain(|f| f.kind != FigKind::General);
                        fallen.push((b.home, b.side));
                    }
                    if !b.figures.is_empty() && !b.has_general() {
                        // field promotion: the best soldier takes command
                        let i = (0..b.figures.len()).max_by_key(|&i| (b.figures[i].level, b.figures[i].kind == FigKind::Infantry, b.figures[i].kills, std::cmp::Reverse(i))).unwrap_or(0);
                        let f = &mut b.figures[i];
                        promoted = Some((f.kind, f.level, b.side, b.home));
                        f.kind = FigKind::General;
                        f.ammo = 0;
                    }
                }
                let ratio = strength[1 - side_idx] / strength[side_idx].max(0.1);
                let xp = battle_xp(winner.map(|w| w == side_idx), ratio, &p);
                if let Some(b) = self.bat_mut(id) {
                    if !b.figures.is_empty() {
                        b.general.gain_xp(xp);
                    }
                }
                if ups > 0 {
                    let side = self.bat(id).map(|b| b.side).unwrap_or(0);
                    self.metrics.sides[side].level_ups += ups;
                }
                if let Some((kind, level, side, home)) = promoted {
                    let name = self.suggest_general_name(side);
                    if let Some(c) = self.cities.get_mut(home) {
                        if c.side == side {
                            army_add(&mut c.econ.army, kind, -1);
                            army_add(&mut c.econ.army, FigKind::General, 1);
                        }
                    }
                    let t = self.bat(id).map(|b| b.tile);
                    if let Some(b) = self.bat_mut(id) {
                        b.general = GeneralInfo::new(name.clone(), level, kind);
                        b.general.gain_xp(xp);
                    }
                    self.metrics.sides[side].field_promotions += 1;
                    self.report(sub, Some(side), ReportKind::Promotion, t, format!("The general fell; {name} (L{level} {:?}) takes command in the field", kind));
                }
            }
        }
        for (home, side) in fallen {
            self.metrics.sides[side].casualties += 1;
            self.lose_figure(home, side, FigKind::General);
        }
    }

    // -----------------------------------------------------------------------
    // Emergency draft (decision 6)
    // -----------------------------------------------------------------------

    /// Is an undefended city of `side` under attack (enemy battalion on or next to its centre,
    /// no friendly battalion on or next to it)?
    pub fn city_under_attack(&self, c: usize) -> bool {
        let side = self.cities[c].side;
        let t = self.cities[c].tile;
        let enemy = self.battalions.iter().any(|b| b.side != side && !b.figures.is_empty() && cheb(b.tile, t) <= 1);
        let friend = self.battalions.iter().any(|b| b.side == side && !b.figures.is_empty() && cheb(b.tile, t) <= 1);
        enemy && !friend
    }

    /// Draft an emergency battalion in every undefended city under attack: depot soldiers plus
    /// `draft_per_ch x CH` low-rank recruits (infantry:cavalry:artillery = 7:2:1 at random) from
    /// the population. The general is a converted soldier (L2) if the city had soldiers, else a
    /// civilian (L1).
    pub(crate) fn emergency_drafts(&mut self, sub: u8) {
        for c in 0..self.cities.len() {
            if !self.city_under_attack(c) {
                continue;
            }
            if self.cities[c].draft_day.is_some_and(|d| self.day < d + self.p.draft_cooldown as u32) {
                continue;
            }
            self.emergency_draft(c, sub);
        }
    }

    /// Draft in city `c` now. Returns the new battalion (None when nobody can be drafted).
    pub fn emergency_draft(&mut self, c: usize, sub: u8) -> Option<UnitId> {
        let side = self.cities[c].side;
        let tile = self.cities[c].tile;
        let ch = self.cities[c].econ.ch.max(1) as f32;
        let civ = self.cities[c].econ.pop - self.cities[c].econ.army.drafted();
        let room = ((civ - self.p.train_min_pop * 0.5) / eco::PEOPLE_PER_FIGURE).max(0.0) as u32;
        let n = ((self.p.draft_per_ch * ch) as u32).min(room);
        let had_soldiers = !self.cities[c].depot.is_empty();
        if n == 0 && !had_soldiers {
            return None;
        }
        self.cities[c].draft_day = Some(self.day);
        let mut rng = Rng::new(mix(self.seed ^ 0xD4AF7 ^ ((self.day as u64) << 16) ^ ((sub as u64) << 8) ^ c as u64));
        let mut soldiers: Vec<Figure> = std::mem::take(&mut self.cities[c].depot);
        // the general: a converted soldier (best one) or a civilian
        let general = if had_soldiers {
            let i = (0..soldiers.len()).max_by_key(|&i| (soldiers[i].level, soldiers[i].kind == FigKind::Infantry, std::cmp::Reverse(i))).unwrap_or(0);
            let f = soldiers.remove(i);
            army_add(&mut self.cities[c].econ.army, f.kind, -1);
            let lvl = (self.p.gen_emergency_soldier as u8).max(f.level.min(4));
            GeneralInfo { emergency: true, ..GeneralInfo::new(self.suggest_general_name(side), lvl, f.kind) }
        } else {
            self.cities[c].econ.pop -= eco::PEOPLE_PER_FIGURE;
            GeneralInfo { emergency: true, ..GeneralInfo::new(self.suggest_general_name(side), self.p.gen_emergency_civ as u8, FigKind::General) }
        };
        army_add(&mut self.cities[c].econ.army, FigKind::General, 1);
        let mut kinds = [0u32; 3];
        for _ in 0..n {
            let k = draft_kind(&mut rng, &self.p);
            let k = if k == FigKind::Artillery && !self.side_has_artillery(side) { FigKind::Cavalry } else { k };
            kinds[match k {
                FigKind::Infantry => 0,
                FigKind::Cavalry => 1,
                _ => 2,
            }] += 1;
            army_add(&mut self.cities[c].econ.army, k, 1);
            let f = self.figure_for(side, k, 1);
            soldiers.push(f);
        }
        self.metrics.sides[side].drafted += n;
        let gname = general.name.clone();
        let id = self.add_battalion_with(side, c, tile, general, soldiers);
        if let Some(b) = self.bat_mut(id) {
            b.order = Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Never);
            b.name = format!("{}-militia", b.name);
        }
        let cn = self.cities[c].name.clone();
        self.report(sub, Some(side), ReportKind::Captured, Some(tile), format!("{cn} under attack: emergency draft of {n} ({} inf, {} cav, {} art) under {gname}", kinds[0], kinds[1], kinds[2]));
        self.events_this_turn += 1;
        Some(id)
    }

    // -----------------------------------------------------------------------
    // Ports and trade routes
    // -----------------------------------------------------------------------

    /// Port site of a city (decision N5): a land tile inside the City Hall radius next to a sea
    /// tile that is also inside the radius. None = inland city (no Port, roads only).
    pub fn port_site(&self, c: usize) -> Option<Tile> {
        port_site_at(&self.map, self.cities[c].tile, self.city_radius(c))
    }

    /// A city can use a Port when it has a port site (sea inside its radius).
    pub fn coastal(&self, c: usize) -> bool {
        self.port_site(c).is_some()
    }

    /// Usable Port level (0 when the city has no Port or no water).
    pub fn usable_port(&self, c: usize) -> u8 {
        if self.coastal(c) {
            self.cities[c].port_level()
        } else {
            0
        }
    }

    /// (units per resource type per trip, resource types per route) for a Port level.
    pub fn port_capacity(&self, level: u8) -> (f32, usize) {
        let p = &self.p;
        match level {
            0 => (0.0, 0),
            1 => (p.port_cap_l1, p.port_types_l1 as usize),
            2 => (p.port_cap_l2, p.port_types_l2 as usize),
            3 => (p.port_cap_l3, p.port_types_l3 as usize),
            _ => (p.port_cap_l4, p.port_types_l4 as usize),
        }
    }

    /// Sea routes using a city's Port (as origin or destination).
    pub fn port_routes(&self, c: usize) -> usize {
        self.routes.iter().filter(|r| r.kind != RouteKind::RoadCargo && (r.from == c || r.to == Some(c))).count()
    }
    pub fn road_routes_from(&self, c: usize) -> usize {
        self.routes.iter().filter(|r| r.kind == RouteKind::RoadCargo && r.from == c).count()
    }

    /// Effective capacity per type and type count of a route.
    pub fn route_capacity(&self, r: &Route) -> (f32, usize) {
        match r.kind {
            RouteKind::RoadCargo => (self.p.road_cap, self.p.road_types as usize),
            RouteKind::Motherland => {
                let (c, t) = self.port_capacity(self.usable_port(r.from));
                (c * self.mods(r.side).port_cap_mult, t)
            }
            _ => {
                let lv = self.usable_port(r.from).min(r.to.map(|t| self.usable_port(t)).unwrap_or(0));
                let (c, t) = self.port_capacity(lv);
                (c * self.mods(r.side).port_cap_mult, t)
            }
        }
    }

    fn sea_trip_days(&self, side: usize, a: usize, b: usize) -> u32 {
        let d = cheb(self.cities[a].tile, self.cities[b].tile) as f32 * 1.4;
        (2.0 * (d / (self.p.ship_tiles_per_day * self.mods(side).ship_speed_mult) + self.p.port_load_days)).ceil().max(1.0) as u32
    }

    /// Open a route. Sea routes need a usable Port at both ends with a free route slot (Port level
    /// = number of routes); Motherland needs only the own Port; Foreign needs peace; RoadCargo
    /// needs a finished road between the cities.
    pub fn open_route(&mut self, side: usize, kind: RouteKind, from: usize, to: Option<usize>, cargo: Vec<(usize, f32)>, buy: Vec<(usize, f32)>) -> Result<u32, String> {
        if self.cities.get(from).map(|c| c.side) != Some(side) {
            return Err("not your city".into());
        }
        if cargo.iter().chain(buy.iter()).any(|x| x.0 >= 5) {
            return Err("bad resource".into());
        }
        let n_types = cargo.len().max(buy.len());
        let trip_days = match kind {
            RouteKind::Motherland => {
                if to.is_some() {
                    return Err("motherland routes have no destination city".into());
                }
                if self.sides[side].nation == super::nations::Nation::Natives {
                    return Err("no motherland".into());
                }
                let lv = self.usable_port(from);
                if lv == 0 || self.port_routes(from) >= lv as usize {
                    return Err("no free Port route".into());
                }
                if buy.iter().any(|b| b.0 == 2) || cargo.iter().any(|b| b.0 == 2) {
                    return Err("gold is the currency".into());
                }
                (self.p.motherland_trip_days / self.mods(side).ship_speed_mult).ceil() as u32
            }
            RouteKind::Foreign | RouteKind::SeaCargo => {
                let t = to.ok_or("destination needed")?;
                let ts = self.cities.get(t).map(|c| c.side).ok_or("no such city")?;
                if kind == RouteKind::SeaCargo && ts != side {
                    return Err("cargo routes link two ports of the same nation".into());
                }
                if kind == RouteKind::Foreign && (ts == side || !self.peace.contains(&(side.min(ts), side.max(ts)))) {
                    return Err("trade routes need a port of another nation at peace".into());
                }
                if t == from {
                    return Err("same city".into());
                }
                for c in [from, t] {
                    let lv = self.usable_port(c);
                    if lv == 0 || self.port_routes(c) >= lv as usize {
                        return Err(format!("{}: no free Port route", self.cities[c].name));
                    }
                }
                self.sea_trip_days(side, from, t)
            }
            RouteKind::RoadCargo => {
                let t = to.ok_or("destination needed")?;
                if self.cities.get(t).map(|c| c.side) != Some(side) || t == from {
                    return Err("road routes link two own cities".into());
                }
                if self.road_routes_from(from) >= self.p.road_routes_per_city as usize {
                    return Err("no free road route".into());
                }
                let len = self.road_distance(from, t).ok_or("no road between the cities")?;
                (2.0 * len as f32 / self.p.road_wagon_speed + 1.0).ceil() as u32
            }
        };
        let id = self.new_id();
        let mut r = Route { id, side, kind, from, to, cargo, buy, trip_days: trip_days.max(1), timer: 0, in_transit: [0.0; 5], gold_due: 0.0, trips: 0 };
        let (_, types) = self.route_capacity(&r);
        if n_types > types {
            return Err(format!("this route carries at most {types} resource types"));
        }
        r.timer = 0;
        self.routes.push(r);
        Ok(id)
    }

    pub fn close_route(&mut self, id: u32) -> bool {
        let n = self.routes.len();
        self.routes.retain(|r| r.id != id);
        self.routes.len() != n
    }

    fn motherland_buys(&self, r: usize) -> f32 {
        [self.p.mb_wood, self.p.mb_metal, 0.0, self.p.mb_food, self.p.mb_goods][r]
    }
    fn motherland_sells(&self, r: usize) -> f32 {
        [self.p.ms_wood, self.p.ms_metal, 0.0, self.p.ms_food, self.p.ms_goods][r]
    }

    /// Daily route cycle: at the end of a cycle the cargo and gold are delivered, then the next
    /// shipment is loaded (only what the origin has; purchases only with gold in hand).
    pub(crate) fn trade_day(&mut self) {
        let mut i = 0;
        while i < self.routes.len() {
            if self.routes[i].timer > 0 {
                self.routes[i].timer -= 1;
                if self.routes[i].timer > 0 {
                    i += 1;
                    continue;
                }
            }
            let r = self.routes[i].clone();
            // deliver
            let dest = match r.kind {
                RouteKind::Motherland => Some(r.from),
                RouteKind::Foreign => r.to,
                _ => r.to,
            };
            if let Some(d) = dest {
                for k in 0..5 {
                    self.cities[d].econ.stock[k] += r.in_transit[k];
                }
            }
            if r.gold_due > 0.0 {
                self.cities[r.from].econ.stock[2] += r.gold_due;
                self.metrics.sides[r.side].trade_gold += r.gold_due;
            }
            self.metrics.sides[r.side].cargo_moved += r.in_transit.iter().sum::<f32>();
            // still valid?
            let valid = self.cities[r.from].side == r.side
                && r.to.is_none_or(|t| self.cities[t].side == r.side || r.kind == RouteKind::Foreign)
                && match r.kind {
                    RouteKind::RoadCargo => r.to.and_then(|t| self.road_distance(r.from, t)).is_some(),
                    _ => self.route_capacity(&r).0 > 0.0,
                };
            if !valid {
                let (cn, t) = (self.cities[r.from].name.clone(), self.cities[r.from].tile);
                self.report(3, Some(r.side), ReportKind::Trade, Some(t), format!("{cn}: route {} closed (port, road or city lost)", r.id));
                self.routes.remove(i);
                continue;
            }
            // load the next shipment
            let (cap, _) = self.route_capacity(&r);
            let mut load = [0.0f32; 5];
            let spare = self.surplus(r.from, self.p.trade_keep_days);
            for &(k, want) in &r.cargo {
                let want = if want <= 0.0 { cap } else { want.min(cap) };
                let have = spare[k];
                load[k] = want.min(have).floor();
                self.cities[r.from].econ.stock[k] -= load[k];
            }
            let mut gold = 0.0;
            let mut carried = [0.0f32; 5];
            let tm = self.mods(r.side).trade_mult;
            match r.kind {
                RouteKind::Motherland => {
                    for k in 0..5 {
                        gold += load[k] * self.motherland_buys(k) * tm;
                    }
                    for &(k, want) in &r.buy {
                        let price = self.motherland_sells(k) / tm.max(0.1);
                        let afford = (self.available(r.from)[2].max(0.0) / price.max(1e-3)).floor();
                        let n = want.min(cap).min(afford).max(0.0);
                        self.cities[r.from].econ.stock[2] -= n * price;
                        carried[k] += n;
                    }
                }
                RouteKind::Foreign => {
                    let t = r.to.unwrap_or(r.from);
                    let mut bill = 0.0;
                    for k in 0..5 {
                        bill += load[k] * RESOURCE_VALUE[k] * self.p.foreign_price;
                    }
                    let pay = bill.min(self.cities[t].econ.stock[2]);
                    let f = if bill > 0.0 { pay / bill } else { 0.0 };
                    for k in 0..5 {
                        let sold = (load[k] * f).floor();
                        self.cities[r.from].econ.stock[k] += load[k] - sold; // unsold stays home
                        carried[k] = sold;
                    }
                    self.cities[t].econ.stock[2] -= pay;
                    gold = pay * tm;
                }
                _ => carried = load,
            }
            let rr = &mut self.routes[i];
            rr.in_transit = carried;
            rr.gold_due = gold;
            rr.timer = rr.trip_days;
            rr.trips += 1;
            i += 1;
        }
    }

    // -----------------------------------------------------------------------
    // Roads
    // -----------------------------------------------------------------------

    /// Cost of one road tile for a side (wood, gold).
    pub fn road_tile_cost(&self, side: usize) -> Stock {
        let m = self.mods(side).road_cost_mult;
        [self.p.road_wood * m, 0.0, self.p.road_gold * m, 0.0, 0.0]
    }

    /// Plan a road between two own cities. Built tile by tile from `from`, each tile paid when
    /// work on it starts and taking `road_days_per_tile x terrain cost` days.
    pub fn plan_road(&mut self, side: usize, from: usize, to: usize) -> Result<u32, String> {
        for c in [from, to] {
            if self.cities.get(c).map(|x| x.side) != Some(side) {
                return Err("roads link two own cities".into());
            }
        }
        if from == to {
            return Err("same city".into());
        }
        if self.road_distance(from, to).is_some() {
            return Err("already connected".into());
        }
        if self.road_projects.iter().any(|r| (r.from == from && r.to == to) || (r.from == to && r.to == from)) {
            return Err("already planned".into());
        }
        let (a, b) = (self.cities[from].tile, self.cities[to].tile);
        let mut path = self.map.find_path(a, b, &|_| 0.0).ok_or("no land path")?;
        path.insert(0, a);
        path.retain(|t| !self.map.road(*t));
        let id = self.new_id();
        self.road_projects.push(RoadProject { id, side, from, to, path, next: 0, progress: 0.0 });
        Ok(id)
    }

    /// Total cost and build days of a planned road (for the UI).
    pub fn road_estimate(&self, side: usize, from: usize, to: usize) -> Option<(Stock, f32)> {
        let (a, b) = (self.cities.get(from)?.tile, self.cities.get(to)?.tile);
        let mut path = self.map.find_path(a, b, &|_| 0.0)?;
        path.insert(0, a);
        let c = self.road_tile_cost(side);
        let tiles: Vec<&Tile> = path.iter().filter(|t| !self.map.road(**t)).collect();
        let n = tiles.len() as f32;
        let days: f32 = tiles.iter().map(|t| self.p.road_days_per_tile * self.map.at(**t).move_cost()).sum();
        Some(([c[0] * n, 0.0, c[2] * n, 0.0, 0.0], days))
    }

    pub(crate) fn road_day(&mut self) {
        let mut done = vec![];
        for i in 0..self.road_projects.len() {
            let r = self.road_projects[i].clone();
            if self.cities[r.from].side != r.side {
                continue;
            }
            let Some(&t) = r.path.get(r.next) else {
                done.push(i);
                continue;
            };
            // enemy battalions on the tile stop the work
            if self.battalions.iter().any(|b| b.side != r.side && cheb(b.tile, t) <= 1) {
                continue;
            }
            if r.progress == 0.0 {
                let cost = self.road_tile_cost(r.side);
                if !self.can_pay(r.from, &cost) {
                    continue;
                }
                self.pay(r.from, &cost);
            }
            let need = self.p.road_days_per_tile * self.map.at(t).move_cost();
            let rp = &mut self.road_projects[i];
            rp.progress += 1.0;
            if rp.progress >= need {
                rp.progress = 0.0;
                rp.next += 1;
                self.map.set_road(t, true);
                self.metrics.sides[r.side].road_tiles += 1;
                if rp.next >= rp.path.len() {
                    done.push(i);
                }
            }
        }
        for &i in done.iter().rev() {
            let r = self.road_projects.remove(i);
            let (a, b) = (self.cities[r.from].name.clone(), self.cities[r.to].name.clone());
            let t = self.cities[r.to].tile;
            self.report(3, Some(r.side), ReportKind::Built, Some(t), format!("Road {a} - {b} completed"));
            self.events_this_turn += 1;
        }
    }

    /// Length (tiles) of the road connection between two cities, if any (BFS over road tiles).
    pub fn road_distance(&self, a: usize, b: usize) -> Option<u32> {
        let (ta, tb) = (self.cities.get(a)?.tile, self.cities.get(b)?.tile);
        if !self.map.road(ta) || !self.map.road(tb) {
            return None;
        }
        let mut seen: BTreeSet<Tile> = BTreeSet::new();
        let mut q: VecDeque<(Tile, u32)> = VecDeque::new();
        q.push_back((ta, 0));
        seen.insert(ta);
        while let Some((t, d)) = q.pop_front() {
            if t == tb {
                return Some(d);
            }
            for n in self.map.neighbours(t) {
                if self.map.road(n) && seen.insert(n) {
                    q.push_back((n, d + 1));
                }
            }
        }
        None
    }

    /// Resources a city can spare: stock above `days` of its own consumption and upkeep.
    pub fn surplus(&self, c: usize, days: f32) -> Stock {
        let l = self.cities[c].econ.ledger(false);
        let av = self.available(c);
        let mut s = [0.0; 5];
        for k in 0..5 {
            let use_ = l.consumption[k] + l.building_upkeep[k] + l.army_upkeep[k];
            s[k] = (av[k] - use_ * days - 200.0).max(0.0);
        }
        s
    }
}

/// General XP from a battle outcome (decision N2). `won`: Some(true) victory, Some(false)
/// defeat, None draw. `ratio` = enemy strength / own strength at the start. A victory against
/// the odds multiplies the XP by `1 + gen_xp_underdog x (ratio - 1)` (capped); an easy victory
/// against a much weaker enemy gives less (down to x0.5).
pub fn battle_xp(won: Option<bool>, ratio: f32, p: &super::params::EngineParams) -> u32 {
    match won {
        Some(true) => {
            let m = if ratio >= 1.0 { (1.0 + p.gen_xp_underdog * (ratio - 1.0)).min(p.gen_xp_underdog_cap) } else { ratio.max(0.5) };
            (p.gen_xp_win * m).round() as u32
        }
        Some(false) => p.gen_xp_loss as u32,
        None => p.gen_xp_draw as u32,
    }
}

fn is_sea(m: &super::map::Map, t: Tile) -> bool {
    matches!(m.at(t), super::map::Terrain::DeepOcean | super::map::Terrain::CoastShallows)
}

/// First (row-major) land tile within Chebyshev radius `r` of `center` that touches a sea tile
/// also within the radius: where a Port may be built.
pub fn port_site_at(m: &super::map::Map, center: Tile, r: i32) -> Option<Tile> {
    for dy in -r..=r {
        for dx in -r..=r {
            let t = (center.0 + dx, center.1 + dy);
            if !m.inside(t) || is_sea(m, t) || !m.at(t).passable() {
                continue;
            }
            if m.neighbours(t).any(|n| cheb(n, center) <= r && is_sea(m, n)) {
                return Some(t);
            }
        }
    }
    None
}

/// Sea tiles inside a radius (offshore water a coastal city covers).
pub fn sea_tiles_within(m: &super::map::Map, center: Tile, r: i32) -> u32 {
    let mut n = 0;
    for dy in -r..=r {
        for dx in -r..=r {
            let t = (center.0 + dx, center.1 + dy);
            if m.inside(t) && is_sea(m, t) {
                n += 1;
            }
        }
    }
    n
}

/// Draw the arm of one drafted figure with the 7:2:1 ratio (params `draft_inf/cav/art`).
pub fn draft_kind(rng: &mut Rng, p: &super::params::EngineParams) -> FigKind {
    let tot = (p.draft_inf + p.draft_cav + p.draft_art).max(1e-3);
    let x = rng.f01() * tot;
    if x < p.draft_inf {
        FigKind::Infantry
    } else if x < p.draft_inf + p.draft_cav {
        FigKind::Cavalry
    } else {
        FigKind::Artillery
    }
}
