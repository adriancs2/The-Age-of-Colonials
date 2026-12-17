//! City Hall budget: income and expenses of one city for the coming turn, per resource, with
//! itemized details (each building, route, training order...). Read-only: it projects what the
//! engine will do over the next `days` days. Stocks never go negative: a resource that runs out
//! stops at 0 and the row says what happens then (e.g. starvation).

use super::campaign::RouteKind;
use super::economy::{self as eco, BuildingKind, STAFF_PRIORITY, TYPICAL_LAND_MOD};
use super::units::FigKind;
use super::world::{BuildAction, World};

/// One itemized line: label and amount for the whole turn (always >= 0; the section says + or -).
#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub amount: f32,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

impl Section {
    fn new(title: &str) -> Self {
        Section { title: title.into(), items: vec![] }
    }
    fn add(&mut self, label: impl Into<String>, amount: f32) {
        if amount > 0.005 {
            self.items.push(Item { label: label.into(), amount });
        }
    }
    pub fn total(&self) -> f32 {
        self.items.iter().map(|i| i.amount).sum()
    }
}

/// One row of the report (population or a resource).
#[derive(Clone, Debug)]
pub struct Row {
    pub key: &'static str,
    pub stock: f32,
    pub income: Vec<Section>,
    pub expense: Vec<Section>,
    /// Stock at the end of the turn, never below 0.
    pub next: f32,
    /// What happens when the stock runs out (None = it does not).
    pub warning: Option<String>,
}

impl Row {
    pub fn income_total(&self) -> f32 {
        self.income.iter().map(|s| s.total()).sum()
    }
    pub fn expense_total(&self) -> f32 {
        self.expense.iter().map(|s| s.total()).sum()
    }
}

#[derive(Clone, Debug)]
pub struct CityBudget {
    pub city: usize,
    pub name: String,
    pub days: u32,
    /// population, gold, wood, metal, food, goods
    pub rows: Vec<Row>,
}

/// Resource index -> row order in the report (after population).
const ORDER: [usize; 5] = [2, 0, 1, 3, 4];
const KEYS: [&str; 5] = ["wood", "metal", "gold", "food", "goods"];

fn kind_name(k: BuildingKind) -> &'static str {
    eco::spec(k).name
}

/// Workers each building gets (same rule as the economy ledger: staffing priority order).
fn staffing(e: &eco::SimCity) -> Vec<f32> {
    let b = &e.buildings;
    let civ = (e.pop - e.army.drafted()).max(0.0);
    let mut left = civ * eco::WORKFORCE_SHARE;
    let rank = |k: BuildingKind| STAFF_PRIORITY.iter().position(|&x| x == k).unwrap_or(STAFF_PRIORITY.len());
    let mut order: Vec<usize> = (0..b.len()).collect();
    order.sort_by_key(|&i| rank(b[i].0));
    let mut staff = vec![1.0f32; b.len()];
    for i in order {
        let r = eco::degrade_rank(b[i].0);
        if r > 0 && r <= e.degraded {
            staff[i] = 0.0;
            continue;
        }
        let need = eco::workers_needed(b[i].0, b[i].1) as f32;
        staff[i] = eco::staffing_ratio(left, need);
        left = (left - need).max(0.0);
    }
    staff
}

fn fig_name(k: FigKind) -> &'static str {
    match k {
        FigKind::Infantry => "infantry",
        FigKind::Cavalry => "cavalry",
        FigKind::Artillery => "artillery",
        FigKind::General => "general",
    }
}

/// Budget of city `c` for the next `days` days.
pub fn city_budget(w: &World, c: usize, days: u32) -> CityBudget {
    let city = &w.cities[c];
    let e = &city.econ;
    let side = city.side;
    let d = days.max(1) as f32;
    let mods = w.mods(side);
    let l = e.ledger(false);
    let staff = staffing(e);
    let civ = (e.pop - e.army.drafted()).max(0.0);

    let mut inc: Vec<Vec<Section>> = (0..5).map(|_| vec![Section::new("Colony building production"), Section::new("Trade income")]).collect();
    let mut exp: Vec<Vec<Section>> = (0..5)
        .map(|_| {
            vec![
                Section::new("Building upkeep"),
                Section::new("Population consumption"),
                Section::new("Garrison & explorers"),
                Section::new("New buildings planned (End Turn)"),
                Section::new("Fort training"),
                Section::new("Trade exports & purchases"),
            ]
        })
        .collect();

    // --- production, building by building
    let mut seen: Vec<(BuildingKind, u32)> = vec![];
    for (i, &(k, lv)) in e.buildings.iter().enumerate() {
        let n = match seen.iter_mut().find(|x| x.0 == k) {
            Some(x) => {
                x.1 += 1;
                x.1
            }
            None => {
                seen.push((k, 1));
                1
            }
        };
        if let Some((r, v)) = eco::output(k, lv, TYPICAL_LAND_MOD, staff[i], 0.0) {
            let r = r.idx();
            let mut v = v * d;
            let mut note = String::new();
            if r == 2 && (mods.gold_mult - 1.0).abs() > 1e-3 {
                v *= mods.gold_mult;
                note = format!(" (nation modifier x{:.2})", mods.gold_mult);
            }
            if staff[i] < 0.999 {
                note += &format!(" ({:.0}% staffed)", staff[i] * 100.0);
            }
            inc[r][0].add(format!("{} (L{lv}) #{n}{note}", kind_name(k)), v);
        }
    }

    // --- upkeep, grouped by building kind and level
    let mut groups: Vec<(BuildingKind, u8, u32)> = vec![];
    for &(k, lv) in &e.buildings {
        match groups.iter_mut().find(|g| g.0 == k && g.1 == lv) {
            Some(g) => g.2 += 1,
            None => groups.push((k, lv, 1)),
        }
    }
    for (k, lv, n) in groups {
        let up = eco::spec(k).upkeep_per_level;
        for r in 0..5 {
            let label = if n > 1 { format!("{} (L{lv}) x{n}", kind_name(k)) } else { format!("{} (L{lv})", kind_name(k)) };
            exp[r][0].add(label, up[r] * lv as f32 * n as f32 * d);
        }
    }

    // --- people, garrison, explorers
    for r in 0..5 {
        exp[r][1].add(format!("{civ:.0} civilians"), eco::PER_CIVILIAN[r] * civ * d);
        let a = l.army_upkeep[r] * d;
        exp[r][2].add(format!("City army: {} inf, {} cav, {} art, {} gen", e.army.infantry, e.army.cavalry, e.army.artillery, e.army.generals), a);
    }
    let in_city_explorers: u32 = city.explorers + w.battalions.iter().filter(|b| b.side == side && b.home == c && b.tile == city.tile).map(|b| b.explorers).sum::<u32>();
    exp[3][2].add(format!("{in_city_explorers} explorers' rations"), in_city_explorers as f32 * w.p.explorer_food_upkeep * d);

    // --- planned builds (paid at End Turn)
    for pb in w.builds.iter().filter(|b| b.city == c) {
        let label = match pb.action {
            BuildAction::Build(k) => format!("Build {}", kind_name(k)),
            BuildAction::Upgrade(i) => e.buildings.get(i).map(|b| format!("Upgrade {} -> L{}", kind_name(b.0), b.1 + 1)).unwrap_or("Upgrade".into()),
            BuildAction::CityHall => format!("City Hall -> L{}", e.ch + 1),
        };
        for r in 0..5 {
            exp[r][3].add(label.clone(), pb.reserved[r]);
        }
    }

    // --- Fort training: figures that start during the turn
    let mut trained = 0u32;
    let fort = city.fort_level();
    if fort > 0 {
        let mut slots = (w.p.fort_train_per_level * fort as f32 * d).floor() as u32;
        for o in &city.train_queue {
            let n = o.n.min(slots);
            if n == 0 {
                break;
            }
            slots -= n;
            trained += n;
            let cost = w.train_cost(side, o.kind, o.level);
            for r in 0..5 {
                exp[r][4].add(format!("Train {} L{} x{n}", fig_name(o.kind), o.level), cost[r] * n as f32);
            }
        }
    }

    // --- trade: deliveries and loads that happen during the turn
    let tm = mods.trade_mult;
    let mb = [w.p.mb_wood, w.p.mb_metal, 0.0, w.p.mb_food, w.p.mb_goods];
    let ms = [w.p.ms_wood, w.p.ms_metal, 0.0, w.p.ms_food, w.p.ms_goods];
    let spare = w.surplus(c, w.p.trade_keep_days);
    for r in w.routes.iter().filter(|r| r.from == c || r.to == Some(c)) {
        let (cap, _) = w.route_capacity(r);
        let outgoing = r.from == c;
        let label = match (r.kind, r.to) {
            (RouteKind::Motherland, _) => format!("Route #{} (motherland)", r.id),
            (_, Some(t)) => format!("Route #{} ({} -> {})", r.id, w.cities[r.from].name, w.cities.get(t).map(|x| x.name.as_str()).unwrap_or("?")),
            _ => format!("Route #{}", r.id),
        };
        // estimated load of one trip
        let mut load = [0.0f32; 5];
        for &(k, want) in &r.cargo {
            let want = if want <= 0.0 { cap } else { want.min(cap) };
            load[k] = want.min(spare[k].max(0.0)).floor();
        }
        let mut day = r.timer.max(1);
        let mut first = true;
        while day <= days {
            // delivery
            let (arrive, gold) = if first {
                (r.in_transit, r.gold_due)
            } else {
                let mut a = [0.0; 5];
                let mut g = 0.0;
                match r.kind {
                    RouteKind::Motherland => {
                        for k in 0..5 {
                            g += load[k] * mb[k] * tm;
                        }
                        for &(k, n) in &r.buy {
                            a[k] += n.min(cap);
                        }
                    }
                    RouteKind::Foreign => {}
                    _ => a = load,
                }
                (a, g)
            };
            let to_me = match r.kind {
                RouteKind::Motherland => outgoing,
                RouteKind::Foreign => false,
                _ => r.to == Some(c),
            };
            if to_me {
                for k in 0..5 {
                    let what = if r.kind == RouteKind::Motherland { "bought" } else { "cargo" };
                    inc[k][1].add(format!("{label}: {what} {} arrives day {day}", KEYS[k]), arrive[k]);
                }
            }
            if outgoing {
                let what = if first { "sales" } else { "sales (estimate)" };
                inc[2][1].add(format!("{label}: {what} paid day {day}"), gold);
                // next load leaves
                for k in 0..5 {
                    exp[k][5].add(format!("{label}: export {} {:.0} (day {day})", KEYS[k], load[k]), load[k]);
                }
                if r.kind == RouteKind::Motherland {
                    for &(k, n) in &r.buy {
                        let n = n.min(cap);
                        exp[2][5].add(format!("{label}: buy {n:.0} {} (day {day})", KEYS[k]), n * ms[k] / tm.max(0.1));
                    }
                }
            }
            first = false;
            day += r.trip_days.max(1);
        }
    }

    // --- rows (never below zero)
    let warn = |r: usize| -> String {
        match r {
            3 => "Granary empty: people starve (-0.2%/day) and production sectors stop one by one".into(),
            2 => "Treasury empty: builds, training and purchases that cost gold wait".into(),
            _ => format!("No {} left: builds, training and trade that need it wait", KEYS[r]),
        }
    };
    let mut rows: Vec<Row> = vec![];
    let mut food_out_day: Option<f32> = None;
    for &r in &ORDER {
        let row_inc = inc[r].clone();
        let row_exp = exp[r].clone();
        let (i, x): (f32, f32) = (row_inc.iter().map(|s| s.total()).sum(), row_exp.iter().map(|s| s.total()).sum());
        let raw = e.stock[r] + i - x;
        let warning = if raw < 0.0 {
            if r == 3 {
                let per_day = (x - i) / d;
                food_out_day = Some(if per_day > 0.0 { e.stock[r] / per_day } else { d });
            }
            Some(format!("{} (short by {:.0})", warn(r), -raw))
        } else {
            None
        };
        rows.push(Row { key: KEYS[r], stock: e.stock[r], income: row_inc, expense: row_exp, next: raw.max(0.0), warning });
    }

    // --- population
    let culture: u32 = e.buildings.iter().filter(|b| b.0 == BuildingKind::Culture).map(|b| b.1 as u32).sum();
    let cap = e.capacity();
    let mut pin = Section::new("Migration");
    let mut pout = vec![Section::new("Leaving / starvation"), Section::new("Drafted by the Fort")];
    let starve_days = food_out_day.map(|t| (d - t).max(0.0)).unwrap_or(0.0);
    let grow_days = d - starve_days;
    let mig = eco::migration(e.pop, cap, culture, e.stock[3].max(1.0));
    let free = (cap - e.pop).max(0.0);
    pin.add(format!("Settlers arriving (housing {:.0}/{:.0}, culture +{:.0}%)", e.pop, cap, culture as f32 * eco::CULTURE_BONUS_PER_LEVEL * 100.0), (mig.max(0.0) * grow_days).min(free));
    if starve_days > 0.0 {
        pout[0].add(format!("Starvation for {starve_days:.0} days"), e.pop * eco::STARVATION_RATE * starve_days);
    }
    pout[1].add(format!("{trained} recruits x {:.0} people", eco::PEOPLE_PER_FIGURE), trained as f32 * eco::PEOPLE_PER_FIGURE);
    let (pi, po) = (pin.total(), pout.iter().map(|s| s.total()).sum::<f32>());
    let pwarn = if starve_days > 0.0 { Some("Food runs out this turn: people starve".to_string()) } else if free <= 0.0 { Some("Housing is full: build Housing to grow".to_string()) } else { None };
    rows.insert(0, Row { key: "population", stock: e.pop, income: vec![pin], expense: pout, next: (e.pop + pi - po).max(0.0), warning: pwarn });

    CityBudget { city: c, name: city.name.clone(), days, rows }
}
