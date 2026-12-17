use super::economy::{BuildingKind, SimCity};
use super::logistics as lg;
use super::world::BuildAction;
use super::map::{cheb, Terrain};
use super::*;

fn p() -> EngineParams {
    EngineParams::default()
}

/// Flat world with one city per side at the map ends.
fn flat(w: i32, h: i32) -> (World, usize, usize) {
    let mut wd = World::new(Map::filled(w, h, Terrain::Grassland), p(), 7);
    let a = wd.add_side("Blue", false);
    let b = wd.add_side("Red", false);
    let ca = wd.add_city(a, "B1", (0, h / 2), SimCity::new());
    let cb = wd.add_city(b, "R1", (w - 1, h / 2), SimCity::new());
    (wd, ca, cb)
}

fn mv(to: Tile, stance: Stance) -> Order {
    Order::new(OrderKind::Move { path: vec![to] }, stance, RetreatAt::Moderate)
}

#[test]
fn range_table_matches_logistics_doc() {
    let p = p();
    // LOGISTICS.md 3.2, marching, haversack excluded
    for (t, days) in [(2, 10), (3, 15), (4, 18), (6, 25), (8, 29), (10, 33), (12, 36), (16, 41), (24, 48)] {
        assert_eq!(lg::range_days(t, true, &p), days, "T = {t}");
    }
    assert_eq!(lg::range_days(6, false, &p), 30); // camped
    assert_eq!(lg::powder_reserve(6, &p), 2400);
    assert_eq!(lg::tooth_demand(24, 3, 3, 1, true, &p), 43.0);
    assert_eq!(lg::tooth_demand(24, 3, 3, 1, false, &p), 37.0);
}

#[test]
fn explorer_radius_table() {
    let p = p();
    let want = [2, 4, 4, 5, 6, 6, 6, 7, 7, 8, 8, 8];
    for (e, r) in want.iter().enumerate() {
        assert_eq!(lg::detection_radius(e as u32, &p), *r, "E = {e}");
    }
    // the designer's radar checkpoints
    for (e, r) in [(0, 2), (1, 4), (4, 6), (9, 8)] {
        assert_eq!(lg::detection_radius(e, &p), r);
    }
}

#[test]
fn embedded_explorers_give_battalion_radar() {
    let (mut w, ca, cb) = flat(30, 9);
    let a = w.add_battalion(0, ca, (5, 4));
    let b = w.add_battalion(1, cb, (12, 4)); // 7 tiles apart, outside city sight
    for (e, seen) in [(0, false), (1, false), (4, false), (9, true)] {
        w.bat_mut(a).unwrap().explorers = e;
        w.sides[0].intel.ghosts.clear();
        w.run_day();
        assert_eq!(w.sides[0].intel.ghosts.contains_key(&b), seen, "E = {e}");
    }
    // 6 tiles: seen from E = 4 on
    w.bat_mut(b).unwrap().tile = (11, 4);
    w.bat_mut(a).unwrap().explorers = 4;
    w.sides[0].intel.ghosts.clear();
    w.run_day();
    assert!(w.sides[0].intel.ghosts.contains_key(&b));
}

#[test]
fn detach_and_reembed_explorers() {
    let (mut w, ca, _) = flat(30, 9);
    let a = w.add_battalion(0, ca, (8, 4));
    w.bat_mut(a).unwrap().explorers = 4;
    assert_eq!(w.radius_of_bat(w.bat(a).unwrap()), 6);
    w.set_order(a, Order::new(OrderKind::DetachExplorers { n: 2, center: (14, 4), radius: 3 }, Stance::Hold, RetreatAt::Never)).unwrap();
    w.end_turn(TurnLength::Days(1));
    w.close_report();
    assert_eq!(w.bat(a).unwrap().explorers, 2);
    assert_eq!(w.radius_of_bat(w.bat(a).unwrap()), 4);
    assert_eq!(w.explorers.len(), 1);
    let g = w.explorers[0].id;
    assert_eq!(w.explorers[0].n, 2);
    w.set_order(g, Order::new(OrderKind::Rejoin { battalion: a }, Stance::Avoid, RetreatAt::Never)).unwrap();
    w.end_turn(TurnLength::Days(5));
    assert!(w.explorers.is_empty(), "group re-embedded");
    assert_eq!(w.bat(a).unwrap().explorers, 4);
}

#[test]
fn determinism_same_seed_same_result() {
    let cfg = ScenarioCfg { warmup: Some(2500), ..Default::default() };
    let mut pp = p();
    pp.max_days = 250.0;
    let run = |seed: u64| {
        let mut w = World::scenario(seed, pp.clone(), &cfg);
        while w.metrics.end_day.is_none() {
            w.end_turn(TurnLength::Auto);
            w.close_report();
        }
        let bats: Vec<(UnitId, Tile, usize, i32)> = w.battalions.iter().map(|b| (b.id, b.tile, b.figures.len(), b.food)).collect();
        (w.day, w.log.iter().map(|r| r.text.clone()).collect::<Vec<_>>(), w.battles.clone(), bats, w.cities.iter().map(|c| (c.side, c.econ.stock.map(|x| x as i64))).collect::<Vec<_>>())
    };
    let a = run(3);
    let b = run(3);
    assert_eq!(a, b);
    let c = run(4);
    assert_ne!(a.1, c.1, "different seeds differ");
}

#[test]
fn battle_auto_resolve_is_deterministic_and_cavalry_uses_powder() {
    let pp = p();
    let mut w = World::new(Map::filled(5, 5, Terrain::Grassland), pp.clone(), 1);
    let s = w.add_side("a", false);
    let c = w.add_city(s, "c", (0, 0), SimCity::new());
    let x = w.add_battalion(s, c, (1, 1));
    let y = w.add_battalion(s, c, (2, 2));
    let side = |w: &World, id| battle::SideSetup { figures: w.bat(id).unwrap().figures.clone(), leadership: 9, first_turn_leadership: 9, retreat_at: 2.0, mods: vec![] };
    let o1 = battle::resolve(side(&w, x), side(&w, y), [1, 1], 42, &pp);
    let o2 = battle::resolve(side(&w, x), side(&w, y), [1, 1], 42, &pp);
    assert_eq!((o1.winner, o1.losses, o1.rounds), (o2.winner, o2.losses, o2.rounds));
    assert!(o1.losses[0] + o1.losses[1] > 0);
    // cavalry only: carbines consume 1 charge per attack
    let cav: Vec<Figure> = (0..6).map(|_| w.figure(FigKind::Cavalry, 1)).collect();
    let mk = |f: Vec<Figure>| battle::SideSetup { figures: f, leadership: 9, first_turn_leadership: 9, retreat_at: 2.0, mods: vec![] };
    let o = battle::resolve(mk(cav.clone()), mk(cav.clone()), [1, 1], 5, &pp);
    assert!(o.charges_used[0] > 0 && o.charges_used[1] > 0);
    // guns with empty limbers cannot fire at all
    let mut guns: Vec<Figure> = (0..3).map(|_| w.figure(FigKind::Artillery, 1)).collect();
    for g in guns.iter_mut() {
        g.ammo = 0;
    }
    let o = battle::resolve(mk(guns), mk(cav), [1, 1], 5, &pp);
    assert_eq!(o.charges_used[0], 0);
}

#[test]
fn march_until_hungry_matches_formula() {
    let mut pp = p();
    pp.base_travel_range = 200.0;
    let mut w = World::new(Map::filled(120, 3, Terrain::Grassland), pp.clone(), 1);
    let s = w.add_side("a", false);
    let c = w.add_city(s, "c", (0, 1), SimCity::new());
    let id = w.add_battalion(s, c, (5, 1));
    {
        let b = w.bat_mut(id).unwrap();
        b.mobilised = true;
        b.tail = 6;
        b.food = 6 * 280;
        b.powder = lg::powder_reserve(6, &pp);
    }
    w.set_order(id, mv((119, 1), Stance::Ignore)).unwrap();
    let mut fed = 0;
    for _ in 0..40 {
        w.run_day();
        if w.bat(id).unwrap().starve > 0 {
            break;
        }
        fed += 1;
    }
    assert_eq!(fed, 25 + 3, "25 wagon days + 3 haversack days");
    // starvation: HP loss every 2 ticks, desertion from tick 5 (tail first)
    for _ in 0..5 {
        w.run_day();
    }
    let b = w.bat(id).unwrap();
    assert!(b.stats.deserted > 0);
    assert!(b.tail < 6);
    assert!(b.figures.iter().all(|f| f.hp >= 1));
}

#[test]
fn economy_only_city_hall_l2_timing() {
    // regression against the documented economy (decision N1: no tax, no gold upkeep)
    let pp = p();
    let mut w = World::new(Map::filled(20, 20, Terrain::Grassland), pp, 1);
    let s = w.add_side("a", false);
    let c = w.add_city(s, "c", (10, 10), SimCity::new());
    w.cities[c].auto_build = true; // the documented economy runs with its governor
    let mut turns = 0;
    while w.cities[c].ch2_day.is_none() && turns < 60 {
        let t = w.end_turn(TurnLength::Auto);
        assert!(t.days == 30 || w.cities[c].ch2_day.is_some(), "peace turns are monthly");
        w.close_report();
        turns += 1;
    }
    let d = w.cities[c].ch2_day.unwrap();
    assert!((715..=727).contains(&d), "City Hall L2 on day {d}");
    assert_eq!(turns, 25);
    assert_eq!(Some(d), super::economy::simulate(2000).ch_reached[2]);
}

#[test]
fn conflict_same_tile_and_swap_fight() {
    // same destination tile, both Ignore-stance movers (no stop on contact): battle anyway
    let (mut w, ca, cb) = flat(30, 9);
    let a = w.add_battalion(0, ca, (13, 4));
    let b = w.add_battalion(1, cb, (15, 4));
    w.set_order(a, mv((14, 4), Stance::Ignore)).unwrap();
    w.set_order(b, mv((14, 4), Stance::Ignore)).unwrap();
    w.run_day();
    assert_eq!(w.battles.len(), 1);
    // swap: A->B while B->A with Ignore stance
    let (mut w, ca, cb) = flat(30, 9);
    let a = w.add_battalion(0, ca, (14, 4));
    let b = w.add_battalion(1, cb, (15, 4));
    w.set_order(a, mv((16, 4), Stance::Ignore)).unwrap();
    w.set_order(b, mv((13, 4), Stance::Ignore)).unwrap();
    w.run_day();
    assert!(!w.battles.is_empty());
}

#[test]
fn conflict_hold_does_not_start_battles_engage_does() {
    let (mut w, ca, cb) = flat(30, 9);
    w.add_battalion(0, ca, (14, 4));
    w.add_battalion(1, cb, (15, 4));
    for _ in 0..3 {
        w.run_day();
    }
    assert!(w.battles.is_empty(), "two Hold battalions side by side never fight");
    let id = w.battalions[0].id;
    w.set_order(id, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Moderate)).unwrap();
    w.run_day();
    assert_eq!(w.battles.len(), 1);
}

#[test]
fn conflict_avoid_can_evade_and_zoc_stops() {
    let mut evaded = 0;
    for seed in 0..20 {
        let (mut w, ca, cb) = flat(30, 9);
        w.seed = seed;
        let a = w.add_battalion(0, ca, (14, 4));
        let b = w.add_battalion(1, cb, (15, 4));
        w.bat_mut(b).unwrap().explorers = 9; // much better radar: evasion p = 0.9
        w.set_order(a, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Moderate)).unwrap();
        w.set_order(b, Order::new(OrderKind::Hold, Stance::Avoid, RetreatAt::Moderate)).unwrap();
        w.run_day();
        if w.metrics.interceptions_evaded > 0 {
            evaded += 1;
        }
    }
    assert!(evaded >= 12, "evaded {evaded}/20");
    // zone of control: entering a tile next to an enemy ends the sub-step's movement
    let (mut w, ca, cb) = flat(30, 9);
    w.p.base_travel_range = 200.0;
    let a = w.add_battalion(0, ca, (10, 4));
    w.add_battalion(1, cb, (12, 2));
    w.set_order(a, mv((20, 4), Stance::Ignore)).unwrap();
    w.run_day();
    let x = w.bat(a).unwrap().tile.0;
    assert!(x <= 12, "slowed by ZoC: at {x}");
}

#[test]
fn friendly_stack_limit() {
    let (mut w, ca, _) = flat(30, 9);
    let mut ids = vec![];
    for k in 0..4 {
        ids.push(w.add_battalion(0, ca, (10, 2 + k)));
    }
    for &id in &ids {
        w.set_order(id, mv((11, 4), Stance::Hold)).unwrap();
    }
    for _ in 0..3 {
        w.run_day();
    }
    let on = w.battalions.iter().filter(|b| b.tile == (11, 4)).count();
    assert_eq!(on as f32, w.p.stack_limit);
}

#[test]
fn healing_only_in_friendly_cities() {
    let (mut w, ca, _) = flat(30, 9);
    let field = w.add_battalion(0, ca, (15, 4));
    let home = w.add_battalion(0, ca, (0, 4));
    for id in [field, home] {
        for f in w.bat_mut(id).unwrap().figures.iter_mut() {
            f.hp = 1;
        }
    }
    let field_hp = w.bat(field).unwrap().hp();
    let home_hp = w.bat(home).unwrap().hp();
    let gain = |w: &World, fort: u8| -> i32 { w.bat(home).unwrap().figures.iter().map(|f| lg::heal_amount(f.max_hp, fort, &w.p)).sum() };
    let g0 = gain(&w, 0);
    w.run_day();
    assert_eq!(w.bat(field).unwrap().hp(), field_hp, "no healing in the field");
    assert_eq!(w.bat(home).unwrap().hp(), home_hp + g0, "15% of max HP (min 1) per figure per tick in a city");
    // decision 9: a figure at 1 HP is back to full within a week, at any level
    let p = p();
    for lv in 1..=7u8 {
        for k in [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery] {
            let max = fig_stats(k, lv, &w.sp).0;
            let days = (max - 1 + lg::heal_amount(max, 0, &p) - 1) / lg::heal_amount(max, 0, &p);
            assert!(days <= 7, "{k:?} L{lv}: {days} days");
        }
    }
    // Fort L3: 25% per tick
    w.cities[ca].econ.buildings.push((BuildingKind::Fort, 3));
    let before = w.bat(home).unwrap().hp();
    let g3 = gain(&w, 3);
    w.run_day();
    let want: i32 = w.bat(home).unwrap().figures.iter().map(|f| f.max_hp).sum::<i32>().min(before + g3);
    assert!(g3 > g0);
    assert_eq!(w.bat(home).unwrap().hp(), want);
}
#[test]
fn pending_build_reserve_cancel_refund() {
    let (mut w, ca, _) = flat(20, 9);
    let stock = w.cities[ca].econ.stock;
    let cost = super::economy::cost_to_level(BuildingKind::Farm, 1);
    let id = w.plan_build(0, ca, BuildAction::Build(BuildingKind::Farm)).unwrap();
    assert_eq!(w.cities[ca].econ.stock, stock, "reserved, not paid");
    let av = w.available(ca);
    for i in 0..5 {
        assert!((av[i] - (stock[i] - cost[i])).abs() < 1e-3);
    }
    // cannot double-spend reserved stock
    let mut n = 1;
    while w.plan_build(0, ca, BuildAction::Build(BuildingKind::Farm)).is_ok() {
        n += 1;
        assert!(n < 100);
    }
    assert!((0..5).all(|i| w.available(ca)[i] >= -1e-3));
    // undo the last plan, cancel the first: reservations released
    assert!(w.undo());
    assert!(w.cancel_build(id));
    assert_eq!(w.builds.len(), n - 2);
    while let Some(b) = w.builds.first().map(|b| b.id) {
        w.cancel_build(b);
    }
    assert_eq!(w.available(ca), stock);
    assert_eq!(w.plan_build(1, ca, BuildAction::Build(BuildingKind::Farm)), Err("not your city".into()));
    // commit pays; a build whose stock vanished is dropped and refunded (reservation released)
    let farms = w.cities[ca].econ.buildings.iter().filter(|b| b.0 == BuildingKind::Farm).count();
    w.plan_build(0, ca, BuildAction::Build(BuildingKind::Farm)).unwrap();
    w.end_turn(TurnLength::Days(1));
    assert_eq!(w.cities[ca].econ.buildings.iter().filter(|b| b.0 == BuildingKind::Farm).count(), farms + 1);
    w.close_report();
    w.plan_build(0, ca, BuildAction::Build(BuildingKind::Farm)).unwrap();
    w.cities[ca].econ.stock = [0.0; 5];
    w.end_turn(TurnLength::Days(1));
    assert!(w.builds.is_empty());
    assert!(w.log.iter().any(|r| r.kind == ReportKind::BuildFailed));
    assert!(w.set_order(1, Order::hold()).is_err(), "no orders outside planning");
}

#[test]
fn mobilisation_and_war_costs() {
    let (mut w, ca, _) = flat(40, 9);
    w.p.base_travel_range = 200.0;
    w.cities[ca].econ.stock = [5000.0; 5];
    let a = w.add_battalion(0, ca, (0, 4));
    w.set_order(a, mv((30, 4), Stance::Hold)).unwrap();
    let gold0 = w.cities[ca].econ.stock[2];
    w.end_turn(TurnLength::Days(10));
    let b = w.bat(a).unwrap();
    assert!(b.mobilised);
    assert_eq!(b.tail, 6);
    assert!(b.food < 6 * 280 && b.food > 0);
    let m = &w.metrics.sides[0];
    assert!((m.mobilise_cost[2] - 120.0).abs() < 1e-3, "tail gold 6 x 20");
    assert!((m.mobilise_cost[0] - 240.0).abs() < 1e-3, "wagons 6 x 40 wood");
    assert_eq!(m.war_gold, 0.0, "no gold upkeep at war (decision N4)");
    assert!(m.war_food > 0.0, "war costs food");
    assert!(w.cities[ca].econ.stock[2] < gold0, "the wagons are produced with gold");
    // LOGISTICS.md 7.1 per battalion figures: food only
    let (food, gold) = lg::field_cost_per_battalion(6, 4, &w.p);
    assert!((food - 11.25).abs() < 0.01 && gold == 0.0);
}

#[test]
fn params_ini_roundtrip() {
    let mut a = p();
    a.tail_default = 8.0;
    a.powder_per_cav_attack = 1.0;
    let b = EngineParams::from_ini(&a.to_ini());
    assert_eq!(a, b);
    let c = EngineParams::from_ini("tail_default = 4 # comment\nbogus = 3\n");
    assert_eq!(c.tail_default, 4.0);
}

#[test]
fn ascii_map_roundtrip() {
    let m = Map::generate(30, 20, 9);
    let n = Map::from_ascii(&m.to_ascii()).unwrap();
    assert_eq!(m.tiles, n.tiles);
    assert_eq!(Map::generate(30, 20, 9).tiles, m.tiles);
}

// ---------------------------------------------------------------------------
// Designer decisions 2026-12: training, generals, experience, trade, roads, nations
// ---------------------------------------------------------------------------

/// Coastal flat world: ocean in column 0, one city per side, rich stocks, no tax.
fn coast() -> (World, usize, usize) {
    let mut map = Map::filled(40, 11, Terrain::Grassland);
    for y in 0..11 {
        map.set((0, y), Terrain::DeepOcean);
        map.set((39, y), Terrain::DeepOcean);
    }
    let mut wd = World::new(map, p(), 11);
    let a = wd.add_side("Blue", false);
    let b = wd.add_side("Red", false);
    let mut e = SimCity::new();
    e.auto_recruit = false;
    e.stock = [20000.0, 20000.0, 20000.0, 20000.0, 20000.0];
    e.pop = 5000.0;
    let ca = wd.add_city(a, "B1", (2, 5), e.clone());
    let cb = wd.add_city(b, "R1", (37, 5), e);
    (wd, ca, cb)
}

fn set_building(w: &mut World, c: usize, k: BuildingKind, lv: u8) {
    w.cities[c].econ.buildings.retain(|b| b.0 != k);
    if lv > 0 {
        w.cities[c].econ.buildings.push((k, lv));
    }
}

#[test]
fn trade_route_capacity_per_port_level() {
    for lv in 1..=4u8 {
        let (mut w, ca, _) = coast();
        set_building(&mut w, ca, BuildingKind::Port, lv);
        assert!(w.coastal(ca));
        let (cap, types) = w.port_capacity(lv);
        assert_eq!(types, lv as usize, "L{lv} carries {lv} resource types");
        if lv > 1 {
            assert!(cap > w.port_capacity(lv - 1).0, "capacity grows with the level");
        }
        // Port level = number of routes
        let mut n = 0;
        while w.open_route(0, RouteKind::Motherland, ca, None, vec![(0, 0.0)], vec![]).is_ok() {
            n += 1;
            assert!(n < 10);
        }
        assert_eq!(n, lv as usize);
        // too many types for the level is refused
        w.routes.clear();
        let many: Vec<(usize, f32)> = [0usize, 1, 3, 4, 0].iter().take(lv as usize + 1).map(|&k| (k, 0.0)).collect();
        assert!(w.open_route(0, RouteKind::Motherland, ca, None, many, vec![]).is_err());
        // one motherland trip: wood shipped at full capacity, paid in gold on return
        let id = w.open_route(0, RouteKind::Motherland, ca, None, vec![(0, 0.0)], vec![]).unwrap();
        let tm = w.mods(0).trade_mult;
        let cap_eff = cap * w.mods(0).port_cap_mult;
        let gold0 = w.cities[ca].econ.stock[2];
        let r = w.routes.iter().find(|r| r.id == id).unwrap().clone();
        w.trade_day();
        let wood_out = w.routes[0].in_transit; // nothing carried home for an export
        assert_eq!(wood_out, [0.0; 5]);
        let due = w.routes[0].gold_due;
        assert!((due - cap_eff.floor() * w.p.mb_wood * tm).abs() < 1.0, "L{lv}: due {due}");
        for _ in 0..r.trip_days {
            w.trade_day();
        }
        assert!(w.cities[ca].econ.stock[2] >= gold0 + due - 1.0);
    }
    // no Port, or an inland city: no routes
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::Port, 0);
    assert!(w.open_route(0, RouteKind::Motherland, ca, None, vec![(0, 0.0)], vec![]).is_err());
    // cargo between two ports of the same nation; trade needs peace with the other nation
    let (mut w, ca, cb) = coast();
    set_building(&mut w, ca, BuildingKind::Port, 2);
    set_building(&mut w, cb, BuildingKind::Port, 2);
    assert!(w.open_route(0, RouteKind::SeaCargo, ca, Some(cb), vec![(3, 0.0)], vec![]).is_err(), "cargo only between own ports");
    assert!(w.open_route(0, RouteKind::Foreign, ca, Some(cb), vec![(3, 0.0)], vec![]).is_err(), "at war");
    w.peace.insert((0, 1));
    let red_gold = w.cities[cb].econ.stock[2];
    w.open_route(0, RouteKind::Foreign, ca, Some(cb), vec![(3, 0.0)], vec![]).unwrap();
    w.trade_day();
    assert!(w.cities[cb].econ.stock[2] < red_gold, "the foreign port pays");
    // motherland purchase: manufactured goods for gold
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::Port, 1);
    let g0 = w.cities[ca].econ.stock[2];
    w.open_route(0, RouteKind::Motherland, ca, None, vec![], vec![(4, 100.0)]).unwrap();
    w.trade_day();
    assert!((g0 - w.cities[ca].econ.stock[2] - 100.0 * w.p.ms_goods / w.mods(0).trade_mult).abs() < 1.0);
    assert_eq!(w.routes[0].in_transit[4], 100.0);
}

#[test]
fn roads_build_speed_up_and_carry_cargo() {
    let (mut w, ca, _) = coast();
    let c2 = w.add_city(0, "B2", (14, 5), w.cities[ca].econ.clone());
    assert!(w.open_route(0, RouteKind::RoadCargo, c2, Some(ca), vec![(2, 0.0)], vec![]).is_err(), "no road yet");
    let (cost, days) = w.road_estimate(0, ca, c2).unwrap();
    assert!(cost[0] > 0.0 && cost[2] > 0.0 && days > 0.0);
    let wood0 = w.cities[ca].econ.stock[0];
    w.plan_road(0, ca, c2).unwrap();
    let mut d = 0;
    while !w.road_projects.is_empty() && d < 100 {
        w.road_day();
        d += 1;
    }
    assert!(w.road_projects.is_empty(), "road finished");
    assert_eq!(d as f32, days.ceil(), "build time = days per tile x terrain");
    assert!(w.cities[ca].econ.stock[0] < wood0);
    assert_eq!(w.road_distance(ca, c2), Some(12));
    assert_eq!(w.map.cost((8, 5)), w.p.road_move_cost, "roads are faster");
    // inland gold city ships gold to the port city
    let g_from = w.cities[c2].econ.stock[2];
    let g_to = w.cities[ca].econ.stock[2];
    let id = w.open_route(0, RouteKind::RoadCargo, c2, Some(ca), vec![(2, 0.0), (3, 100.0)], vec![]).unwrap();
    let trip = w.routes.iter().find(|r| r.id == id).unwrap().trip_days;
    for _ in 0..=trip {
        w.trade_day();
    }
    assert!((g_from - w.cities[c2].econ.stock[2]) >= w.p.road_cap - 1.0);
    assert!((w.cities[ca].econ.stock[2] - g_to - w.p.road_cap).abs() < 1.0);
    // a battalion marches faster along the road than the same march without roads
    let fast = w.add_battalion(0, ca, (3, 5));
    w.set_order(fast, mv((13, 5), Stance::Ignore)).unwrap();
    let mut q = w.clone();
    q.map.roads.iter_mut().for_each(|r| *r = false);
    for _ in 0..2 {
        w.run_day();
        q.run_day();
    }
    // decision N6: full x2 on roads (10 tiles instead of 5 in 2 days)
    assert_eq!(q.bat(fast).unwrap().tile.0, 3 + 5);
    assert_eq!(w.bat(fast).unwrap().tile.0, 3 + 10);
}
#[test]
fn bankruptcy_blocks_everything_that_costs_gold() {
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::Fort, 2);
    set_building(&mut w, ca, BuildingKind::Port, 1);
    set_building(&mut w, ca, BuildingKind::Tavern, 1);
    w.cities[ca].econ.stock[2] = 0.0;
    // training is queued but never starts
    w.order_training(0, ca, FigKind::Infantry, 1, 5).unwrap();
    w.fort_training();
    assert!(w.cities[ca].depot.is_empty());
    assert_eq!(w.cities[ca].train_queue[0].n, 5);
    // buildings with a gold cost
    assert!(w.plan_build(0, ca, BuildAction::Build(BuildingKind::Fort)).is_err());
    // promotion, explorers
    let f = w.figure(FigKind::Infantry, 1);
    w.cities[ca].depot.push(f);
    assert!(w.promote_general(0, ca, None, None).is_err());
    assert!(!w.recruit_explorer(ca));
    // trade purchases
    w.open_route(0, RouteKind::Motherland, ca, None, vec![], vec![(4, 100.0)]).unwrap();
    w.trade_day();
    assert_eq!(w.routes[0].in_transit[4], 0.0);
    // roads stall
    let c2 = w.add_city(0, "B2", (14, 5), w.cities[ca].econ.clone());
    w.plan_road(0, ca, c2).unwrap();
    for _ in 0..5 {
        w.road_day();
    }
    assert_eq!(w.road_projects[0].next, 0);
    // a build that costs no gold still works (a gold mine)
    assert!(w.plan_build(0, ca, BuildAction::Build(BuildingKind::GoldMine)).is_ok());
    // with gold the queue moves
    w.cities[ca].econ.stock[2] = 1000.0;
    w.fort_training();
    assert_eq!(w.cities[ca].depot.len(), 1 + 2, "Fort L2 trains 2 a day");
}

#[test]
fn fort_training_levels_population_and_cost() {
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::Fort, 0);
    assert!(w.order_training(0, ca, FigKind::Infantry, 1, 1).is_err(), "no Fort");
    set_building(&mut w, ca, BuildingKind::Fort, 2);
    assert!(w.order_training(0, ca, FigKind::Infantry, 3, 1).is_err(), "Fort L2 trains up to L2");
    assert!(w.order_training(0, ca, FigKind::General, 1, 1).is_err(), "generals are promoted");
    set_building(&mut w, ca, BuildingKind::Fort, 4);
    w.order_training(0, ca, FigKind::Cavalry, 4, 2).unwrap();
    let (pop, gold) = (w.cities[ca].econ.pop, w.cities[ca].econ.stock[2]);
    w.fort_training();
    assert_eq!(w.cities[ca].depot.len(), 2);
    assert!(w.cities[ca].depot.iter().all(|f| f.level == 4 && f.kind == FigKind::Cavalry));
    let cost = w.train_cost(0, FigKind::Cavalry, 4);
    assert!((gold - w.cities[ca].econ.stock[2] - 2.0 * cost[2]).abs() < 0.01);
    assert_eq!(w.cities[ca].econ.army.cavalry, 2);
    // population is drafted (10 per figure): civilians drop although pop stays
    assert_eq!(w.cities[ca].econ.pop, pop);
    assert_eq!(w.cities[ca].econ.army.drafted(), 20.0);
    // explorers cost the same population as a soldier
    assert_eq!(w.p.explorer_pop, super::economy::PEOPLE_PER_FIGURE);
}

#[test]
fn emergency_draft_ratio_is_7_2_1() {
    let p = p();
    let mut rng = Rng::new(5);
    let mut n = [0u32; 3];
    let total = 20000;
    for _ in 0..total {
        match campaign::draft_kind(&mut rng, &p) {
            FigKind::Infantry => n[0] += 1,
            FigKind::Cavalry => n[1] += 1,
            _ => n[2] += 1,
        }
    }
    for (k, want) in [0.7f32, 0.2, 0.1].iter().enumerate() {
        let got = n[k] as f32 / total as f32;
        assert!((got - want).abs() < 0.015, "share {k}: {got}");
    }
}

#[test]
fn emergency_general_from_soldier_or_civilians() {
    // no soldiers in the city: a civilian L1 general
    let (mut w, ca, cb) = coast();
    let enemy = w.add_battalion(1, cb, (3, 5));
    assert!(w.city_under_attack(ca));
    let pop = w.cities[ca].econ.pop;
    w.emergency_drafts(0);
    let m = w.battalions.iter().find(|b| b.side == 0).expect("militia drafted");
    assert!(m.general.emergency);
    assert_eq!(m.general.level, w.p.gen_emergency_civ as u8);
    assert_eq!(m.general.origin, FigKind::General);
    let drafted = (w.p.draft_per_ch * w.cities[ca].econ.ch as f32) as usize;
    assert_eq!(m.tooth() as usize, drafted + 1);
    assert_eq!(w.cities[ca].econ.pop, pop - 10.0);
    assert!(!w.city_under_attack(ca), "now defended");
    // cooldown: no second draft right away
    w.battalions.retain(|b| b.side != 0);
    w.emergency_drafts(0);
    assert!(w.battalions.iter().all(|b| b.side != 0));
    let _ = enemy;
    // soldiers in the depot: one becomes an L2 general, the rest fight
    let (mut w, ca, cb) = coast();
    w.add_battalion(1, cb, (3, 5));
    for k in [FigKind::Cavalry, FigKind::Infantry, FigKind::Infantry] {
        let f = w.figure(k, 1);
        w.cities[ca].depot.push(f);
    }
    w.cities[ca].econ.army.infantry = 2;
    w.cities[ca].econ.army.cavalry = 1;
    let id = w.emergency_draft(ca, 0).unwrap();
    let m = w.bat(id).unwrap();
    assert_eq!(m.general.level, w.p.gen_emergency_soldier as u8);
    assert!(m.general.level > w.p.gen_emergency_civ as u8);
    assert_eq!(m.general.origin, FigKind::Infantry);
    assert!(w.cities[ca].depot.is_empty());
    assert_eq!(m.tooth() as usize, 1 + 2 + drafted);
}

#[test]
fn soldier_experience_levels_up_to_7() {
    let w = World::new(Map::filled(3, 3, Terrain::Grassland), p(), 1);
    let mut f = make_figure(FigKind::Infantry, 4, &w.sp, &w.p);
    assert_eq!(apply_experience(&mut f, &w.sp, &w.p), 0);
    let (k5, h5) = xp_threshold(5, &w.p);
    f.kills = k5;
    f.hurt = h5 - 1;
    assert_eq!(apply_experience(&mut f, &w.sp, &w.p), 0, "both counters needed");
    f.hurt = h5;
    let hp4 = f.max_hp;
    assert_eq!(apply_experience(&mut f, &w.sp, &w.p), 1);
    assert_eq!(f.level, 5);
    assert_eq!(f.max_hp, hp4 + (EXT_STATS[0][0].0 - fig_stats(FigKind::Infantry, 4, &w.sp).0));
    f.kills = 1000;
    f.hurt = 1000;
    apply_experience(&mut f, &w.sp, &w.p);
    assert_eq!(f.level, MAX_FIG_LEVEL);
    // stats increase monotonically through L7 for every arm
    for k in [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery] {
        for lv in 2..=7u8 {
            let (a, b) = (fig_stats(k, lv - 1, &w.sp), fig_stats(k, lv, &w.sp));
            assert!(b.0 >= a.0 && b.1 >= a.1 && b.2 >= a.2 && b != a, "{k:?} L{lv}");
        }
        // cavalry needs proportionally more hurt (more HP)
        let mut c = make_figure(k, 4, &w.sp, &w.p);
        c.kills = k5;
        c.hurt = h5;
        let up = apply_experience(&mut c, &w.sp, &w.p);
        assert_eq!(up == 1, k != FigKind::Cavalry, "{k:?}");
    }
}

#[test]
fn battles_track_kills_and_hurt() {
    let (mut w, ca, cb) = flat(30, 9);
    let a = w.add_battalion(0, ca, (14, 4));
    w.add_battalion(1, cb, (15, 4));
    w.set_order(a, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Never)).unwrap();
    w.run_day();
    assert!(!w.battles.is_empty());
    let kills: u32 = w.battalions.iter().flat_map(|b| b.figures.iter()).map(|f| f.kills).sum();
    let hurt: u32 = w.battalions.iter().flat_map(|b| b.figures.iter()).map(|f| f.hurt).sum();
    assert!(kills > 0 && hurt > 0, "kills {kills} hurt {hurt}");
    assert!(w.battalions.iter().all(|b| b.general.xp_total >= w.p.gen_xp_loss as u32), "{:?}", w.battalions.iter().map(|b| (&b.name, b.general.xp_total, b.tooth())).collect::<Vec<_>>());
}

#[test]
fn general_slots_upgrades_and_booster() {
    let p = p();
    let g4 = GeneralInfo::new("x".into(), 4, FigKind::General);
    assert_eq!(g4.slot_cap(&p), 36);
    assert_eq!(GeneralInfo::new("x".into(), 1, FigKind::Infantry).slot_cap(&p), 18);
    assert_eq!(GeneralInfo::new("x".into(), 7, FigKind::Infantry).slot_cap(&p), 54);
    let mut g = GeneralInfo::new("x".into(), 2, FigKind::Cavalry);
    assert!(g.upgrade(GenUpgrade::Command, &p).is_err(), "no XP");
    g.gain_xp(1000);
    let (s0, l0, t0) = (g.slot_cap(&p), g.leadership(&p), g.travel_mult(&p));
    g.upgrade(GenUpgrade::Command, &p).unwrap();
    g.upgrade(GenUpgrade::Leadership, &p).unwrap();
    g.upgrade(GenUpgrade::Travel, &p).unwrap();
    assert_eq!(g.slot_cap(&p), s0 + p.gen_slots_per_upg as u32);
    assert_eq!(g.leadership(&p), l0 + p.gen_lead_per_upg);
    assert!(g.travel_mult(&p) > t0);
    assert_eq!(g.xp, 1000 - 3 * p.gen_upg_cost as u32);
    // the n-th upgrade costs n x base; tracks cap at gen_upg_max
    g.upgrade(GenUpgrade::Command, &p).unwrap();
    assert_eq!(g.xp, 1000 - 5 * p.gen_upg_cost as u32);
    let mut big = GeneralInfo::new("y".into(), 4, FigKind::General);
    big.gain_xp(100_000);
    let mut n = 0;
    while big.upgrade(GenUpgrade::Command, &p).is_ok() {
        n += 1;
    }
    assert_eq!(n as f32, p.gen_upg_max);
    // promotion: consumes a depot soldier, the general keeps his origin and level; the
    // depot then fills his battalion only up to his slot cap
    let (mut w, ca, _) = coast();
    let mut vet = w.figure(FigKind::Cavalry, 3);
    vet.kills = 9;
    w.cities[ca].depot.push(vet);
    for _ in 0..40 {
        let f = w.figure(FigKind::Infantry, 1);
        w.cities[ca].depot.push(f);
    }
    let id = w.promote_general(0, ca, None, Some("Hernán Cortés".into())).unwrap();
    let b = w.bat(id).unwrap();
    assert_eq!((b.general.name.as_str(), b.general.level, b.general.origin), ("Hernán Cortés", 3, FigKind::Cavalry));
    assert_eq!(w.cities[ca].depot.len(), 40);
    w.spawn_battalions(ca);
    let b = w.bat(id).unwrap();
    assert!(b.slots_used() <= b.general.slot_cap(&w.p));
    assert_eq!(b.slots_used(), b.general.slot_cap(&w.p) * 24 / 36);
    // booster: the general's arm fights better (accuracy) - cavalry duel, booster on/off
    let sp = w.sp.clone();
    let _ = sp;
    let mut wins = [0, 0];
    for (k, boost) in [0.0f32, 30.0].iter().enumerate() {
        let mut q = p.clone();
        q.gen_boost_acc = *boost;
        for seed in 0..30u64 {
            let cav: Vec<Figure> = (0..6).map(|_| w.figure(FigKind::Cavalry, 1)).collect();
            let mods = vec![[0, 0, *boost as i32]; 6];
            let a = battle::SideSetup { figures: cav.clone(), leadership: 9, first_turn_leadership: 9, retreat_at: 2.0, mods };
            let d = battle::SideSetup { figures: cav, leadership: 9, first_turn_leadership: 9, retreat_at: 2.0, mods: vec![] };
            if battle::resolve(d, a, [1, 1], seed, &q).winner == Some(1) {
                wins[k] += 1;
            }
        }
    }
    assert!(wins[1] > wins[0], "boosted side wins more: {wins:?}");
}

#[test]
fn bayonet_penalty_weakens_attacks_without_powder() {
    let pp = p();
    let mut w = World::new(Map::filled(5, 5, Terrain::Grassland), pp.clone(), 1);
    let mut losses = [0u32, 0];
    for (k, pen) in [0.0f32, 1.0].iter().enumerate() {
        let mut q = pp.clone();
        q.bayonet_off_penalty = *pen;
        for seed in 0..40u64 {
            let mut dry: Vec<Figure> = (0..9).map(|_| w.figure(FigKind::Infantry, 2)).collect();
            for f in dry.iter_mut() {
                f.ammo = 0;
            }
            let wet: Vec<Figure> = (0..9).map(|_| w.figure(FigKind::Infantry, 2)).collect();
            let mk = |f: Vec<Figure>| battle::SideSetup { figures: f, leadership: 9, first_turn_leadership: 9, retreat_at: 2.0, mods: vec![] };
            losses[k] += battle::resolve(mk(dry), mk(wet), [2, 2], seed, &q).losses[1];
        }
    }
    assert!(losses[1] < losses[0], "bayonet penalty: enemy losses {losses:?}");
}

#[test]
fn general_names_per_nation() {
    use super::names::{pool, suggest_name};
    for n in super::nations::NATIONS {
        let p = pool(n);
        if n != Nation::Natives {
            assert!(p.first.len() >= 40 && p.last.len() >= 40, "{n:?}");
        }
        let a = suggest_name(n, 3, &[]);
        assert_eq!(a, suggest_name(n, 3, &[]), "deterministic");
        let b = suggest_name(n, 3, &[a.clone()]);
        assert_ne!(a, b, "avoids used names");
        assert!(a.contains(' '));
    }
    assert_ne!(suggest_name(Nation::Spain, 1, &[]), suggest_name(Nation::Dutch, 1, &[]));
    let (w, _, _) = coast();
    assert!(!w.suggest_general_name(0).is_empty());
}

#[test]
fn nation_modifiers_are_applied() {
    let (mut w, ca, _) = coast();
    w.sides[0].nation = Nation::Spain;
    w.sides[1].nation = Nation::Dutch;
    let es = w.figure_for(0, FigKind::Infantry, 4);
    let du = w.figure_for(1, FigKind::Infantry, 4);
    assert_eq!(es.max_hp, 8, "Spanish tercio: 7 x 1.10 rounds to 8");
    assert_eq!(du.max_hp, 7);
    // gold mines: Spain +15%
    let mut q = w.clone();
    q.p.nation_mod_scale = 0.0;
    let mine = q.mine_gold(ca);
    assert!(mine > 0.0);
    assert!((w.mine_gold(ca) - mine * 1.15).abs() < 0.01);
    let g0 = w.cities[ca].econ.stock[2];
    let g1 = q.cities[ca].econ.stock[2];
    w.gold_adjust(ca);
    q.gold_adjust(ca);
    assert!(w.cities[ca].econ.stock[2] - g0 > q.cities[ca].econ.stock[2] - g1);
    // scale 0 = neutral for every nation
    for n in super::nations::NATIONS {
        assert_eq!(w.nations.get(n).scaled(0.0), NationMods::neutral());
    }
    // trade: the Dutch earn more per trip than the Spanish
    let (mut w, ca, cb) = coast();
    w.sides[0].nation = Nation::Spain;
    w.sides[1].nation = Nation::Dutch;
    for c in [ca, cb] {
        set_building(&mut w, c, BuildingKind::Port, 1);
        w.open_route(w.cities[c].side, RouteKind::Motherland, c, None, vec![(0, 0.0)], vec![]).unwrap();
    }
    w.trade_day();
    assert!(w.routes[1].gold_due > w.routes[0].gold_due);
    // march speed: natives faster
    let (mut w, ca, _) = coast();
    w.p.base_travel_range = 200.0;
    w.sides[1].nation = Nation::Natives;
    let a = w.add_battalion(0, ca, (5, 3));
    let b = w.add_battalion(1, ca, (5, 8));
    w.set_order(a, mv((30, 3), Stance::Ignore)).unwrap();
    w.set_order(b, mv((30, 8), Stance::Ignore)).unwrap();
    for _ in 0..4 {
        w.run_day();
    }
    assert!(w.bat(b).unwrap().tile.0 > w.bat(a).unwrap().tile.0);
    // the ini override
    let t = NationTable::from_ini("nation.spain.gold_mult = 1.5\nnation.bogus.x = 1\n");
    assert_eq!(t.get(Nation::Spain).gold_mult, 1.5);
    assert_eq!(NationTable::from_ini(&NationTable::default().to_ini()), NationTable::default());
}

#[test]
fn survival_side_without_cities_loses() {
    let (mut w, ca, cb) = flat(20, 5);
    w.cities[cb].side = 0;
    w.run_day();
    assert_eq!(w.metrics.winner, Some(0));
    assert!(!w.sides[1].alive);
    let _ = ca;
}

// ---------------------------------------------------------------------------
// Designer answers N1-N6 and the Settler (2026-12)
// ---------------------------------------------------------------------------

#[test]
fn n1_no_gold_drain_from_people_or_soldiers() {
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::GoldMine, 0);
    w.cities[ca].econ.buildings.retain(|b| b.0 != BuildingKind::GoldMine);
    for _ in 0..3 {
        let id = w.add_battalion(0, ca, (2, 5));
        w.bat_mut(id).unwrap().explorers = 2;
    }
    w.cities[ca].explorers = 3;
    w.cities[ca].econ.army = super::economy::Army::battalions(3);
    // the governor cannot build (no wood, metal or goods), so gold could only move by upkeep
    for k in [0, 1, 4] {
        w.cities[ca].econ.stock[k] = 0.0;
    }
    let g0 = w.cities[ca].econ.stock[2];
    for _ in 0..10 {
        w.run_day();
    }
    assert_eq!(w.cities[ca].econ.stock[2], g0, "no gold mine, no trade: gold unchanged although 3 battalions and explorers live in the city");
    assert_eq!(w.gold_net(ca), 0.0);
}

#[test]
fn n2_outcome_xp_and_outnumbered_bonus() {
    let p = p();
    let even = campaign::battle_xp(Some(true), 1.0, &p);
    let loss = campaign::battle_xp(Some(false), 1.0, &p);
    let draw = campaign::battle_xp(None, 1.0, &p);
    assert!(even > draw && draw > loss && loss > 0, "{even} {draw} {loss}");
    let two_to_one = campaign::battle_xp(Some(true), 2.0, &p);
    assert_eq!(two_to_one, (p.gen_xp_win * (1.0 + p.gen_xp_underdog)).round() as u32, "massive bonus when outnumbered 2:1");
    assert!(campaign::battle_xp(Some(true), 3.0, &p) > two_to_one);
    assert!(campaign::battle_xp(Some(true), 100.0, &p) <= (p.gen_xp_win * p.gen_xp_underdog_cap) as u32 + 1, "capped");
    assert!(campaign::battle_xp(Some(true), 0.25, &p) < even, "an easy victory teaches less");
    assert_eq!(campaign::battle_xp(Some(false), 3.0, &p), loss, "a defeat is a defeat");
    // in a real battle: the winner gets more than the loser
    let (mut w, ca, cb) = flat(30, 9);
    let a = w.add_battalion(0, ca, (14, 4));
    let b = w.add_battalion(1, cb, (15, 4));
    w.bat_mut(b).unwrap().figures.truncate(10);
    w.set_order(a, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Never)).unwrap();
    w.run_day();
    let rec = &w.battles[0];
    if let Some(win) = rec.winner {
        let (wid, lid) = (rec.units[win][0], rec.units[1 - win][0]);
        let xw = w.bat(wid).map(|x| x.general.xp_total).unwrap_or(0);
        if let Some(l) = w.bat(lid) {
            assert!(xw > l.general.xp_total);
        }
    }
    // general levels by experience (XP earned, not spent)
    let mut g = GeneralInfo::new("x".into(), 1, FigKind::Infantry);
    g.gain_xp(p.gen_level_xp as u32);
    assert_eq!(g.level_up_by_xp(&p), 1);
    assert_eq!(g.level, 2);
    assert_eq!(g.xp, p.gen_level_xp as u32, "spendable XP is kept");
}

#[test]
fn n3_fort_trains_a_general_one_level_per_turn() {
    let (mut w, ca, _) = coast();
    set_building(&mut w, ca, BuildingKind::Fort, 3);
    let f = w.figure(FigKind::Infantry, 1);
    w.cities[ca].depot.push(f);
    let id = w.promote_general(0, ca, None, None).unwrap();
    assert_eq!(w.bat(id).unwrap().general.level, 1, "no level bonus on promotion");
    let gold = w.cities[ca].econ.stock[2];
    w.order_general_training(id).unwrap();
    assert!(w.order_general_training(id).is_err(), "one training per turn");
    assert!((gold - w.cities[ca].econ.stock[2] - w.general_training_cost(1)[2]).abs() < 0.01);
    w.end_turn(TurnLength::Days(5));
    w.close_report();
    assert_eq!(w.bat(id).unwrap().general.level, 2);
    w.order_general_training(id).unwrap();
    w.end_turn(TurnLength::Days(5));
    w.close_report();
    assert_eq!(w.bat(id).unwrap().general.level, 3);
    assert!(w.order_general_training(id).is_err(), "Fort L3 trains up to L3");
    // outside the city: refused; leaving during the turn loses it
    set_building(&mut w, ca, BuildingKind::Fort, 4);
    w.order_general_training(id).unwrap();
    w.bat_mut(id).unwrap().tile = (20, 5);
    w.end_turn(TurnLength::Days(1));
    w.close_report();
    assert_eq!(w.bat(id).unwrap().general.level, 3);
    assert!(w.order_general_training(id).is_err());
}

#[test]
fn n4_unfed_units_fight_worse() {
    let p = p();
    assert_eq!(lg::unfed_penalty(0, &p), (0, 0.0, 1.0));
    let mut last = (0, 0.0, 1.0);
    for d in 1..15 {
        let x = lg::unfed_penalty(d, &p);
        assert!(x.0 >= last.0 && x.1 >= last.1 && x.2 <= last.2, "grows with days");
        last = x;
    }
    assert!(last.0 <= 2 && last.1 <= p.unfed_acc_max && last.2 >= p.unfed_lead_min, "moderate");
    // an unfed battalion loses more often against an identical fed one
    let mut wins = [0, 0];
    for (k, days) in [0u32, 8].iter().enumerate() {
        for seed in 0..24u64 {
            let (mut w, ca, cb) = flat(30, 9);
            w.seed = seed;
            let a = w.add_battalion(0, ca, (14, 4));
            let b = w.add_battalion(1, cb, (15, 4));
            w.bat_mut(b).unwrap().starve = *days;
            w.set_order(a, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Moderate)).unwrap();
            w.run_day();
            if w.battles.first().and_then(|r| r.winner) == Some(1) {
                wins[k] += 1;
            }
        }
    }
    assert!(wins[1] < wins[0], "unfed defender wins less: {wins:?}");
}

#[test]
fn n5_port_needs_sea_inside_the_radius() {
    // sea in column 0, city 2 tiles inland: port site inside the radius on the coast
    let (w, ca, _) = coast();
    let site = w.port_site(ca).expect("coastal city");
    let r = w.city_radius(ca);
    assert!(cheb(site, w.cities[ca].tile) <= r && w.map.at(site).passable());
    assert!(w.map.neighbours(site).any(|n| !w.map.at(n).passable() && cheb(n, w.cities[ca].tile) <= r));
    // sea just outside the radius: no port (no "radius + 1" allowance any more)
    let mut map = Map::filled(40, 11, Terrain::Grassland);
    for y in 0..11 {
        map.set((0, y), Terrain::DeepOcean);
    }
    let mut w2 = World::new(map, p(), 1);
    let s = w2.add_side("a", false);
    let r1 = w2.radius_by_ch[2];
    let c = w2.add_city(s, "c", (r1 + 1, 5), w.cities[ca].econ.clone());
    assert!(!w2.coastal(c), "sea at distance r+1 is outside");
    set_building(&mut w2, c, BuildingKind::Port, 2);
    assert_eq!(w2.usable_port(c), 0);
    let c2 = w2.add_city(s, "d", (r1, 1), w.cities[ca].econ.clone());
    assert!(w2.coastal(c2), "sea at distance r is inside");
    // generated campaigns: both capitals cover offshore sea
    for seed in 1..8 {
        let w = World::scenario(seed, p(), &ScenarioCfg { warmup: Some(800), settler_start: false, ..Default::default() });
        for side in 0..2 {
            let c = w.capital_of(side).unwrap();
            assert!(w.coastal(c), "seed {seed} side {side}");
        }
    }
}

#[test]
fn n6_multi_tile_moves_and_path_contact() {
    // a road column passes 2 tiles per sub-step but still stops next to an enemy on the way
    let (mut w, ca, cb) = flat(40, 9);
    w.p.base_travel_range = 200.0;
    for x in 0..40 {
        w.map.set_road((x, 4), true);
    }
    let a = w.add_battalion(0, ca, (5, 4));
    // beside the road at x = 12: tile 11 is passed in the middle of a 2-tile sub-step
    w.bat_mut(a).unwrap().tile = (8, 4);
    let e = w.add_battalion(1, cb, (12, 5));
    w.set_order(a, mv((30, 4), Stance::Ignore)).unwrap();
    w.set_order(e, Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Never)).unwrap();
    w.run_day();
    assert_eq!(w.battles.first().map(|b| b.tile), Some((11, 4)), "contact on the first tile next to the enemy, not past it");
    // no enemy: full road speed, 5 tiles per day
    let (mut w, ca, _) = flat(40, 9);
    w.p.base_travel_range = 200.0;
    for x in 0..40 {
        w.map.set_road((x, 4), true);
    }
    let a = w.add_battalion(0, ca, (5, 4));
    w.set_order(a, mv((30, 4), Stance::Ignore)).unwrap();
    w.run_day();
    assert_eq!(w.bat(a).unwrap().tile.0, 10);
    // two road columns rushing at each other cannot pass through: they meet and fight
    let (mut w, ca, cb) = flat(40, 9);
    w.p.base_travel_range = 200.0;
    for x in 0..40 {
        w.map.set_road((x, 4), true);
    }
    let a = w.add_battalion(0, ca, (10, 4));
    let b = w.add_battalion(1, cb, (17, 4));
    w.set_order(a, mv((30, 4), Stance::Ignore)).unwrap();
    w.set_order(b, mv((1, 4), Stance::Ignore)).unwrap();
    w.run_day();
    let (xa, xb) = (w.bat(a).map(|b| b.tile.0).unwrap_or(99), w.bat(b).map(|b| b.tile.0).unwrap_or(-99));
    assert!(xa <= xb || !w.battles.is_empty(), "no passing through: {xa} {xb}");
    assert!(!w.battles.is_empty(), "they fought");
}

#[test]
fn settlers_found_cities_and_expand() {
    let mut map = Map::filled(50, 15, Terrain::Grassland);
    map.set((10, 3), Terrain::Mountain);
    map.set((10, 4), Terrain::DeepOcean);
    let mut w = World::new(map, p(), 3);
    let a = w.add_side("Blue", false);
    let _b = w.add_side("Red", false);
    let s = w.add_settler(a, (10, 3), 800.0);
    assert!(w.found_city(s, None).is_err(), "not on a mountain");
    w.settlers[0].tile = (10, 4);
    assert!(w.found_city(s, None).is_err(), "not on water");
    w.settlers[0].tile = (10, 8);
    let c = w.found_city(s, Some("Nueva".into())).unwrap();
    assert!(w.settlers.is_empty());
    assert_eq!(w.cities[c].econ.ch, 1);
    assert_eq!(w.cities[c].econ.pop, 800.0, "settlers become citizens");
    // minimum distance between cities
    let s2 = w.add_settler(a, (10 + w.p.city_min_dist as i32 - 1, 8), 500.0);
    assert!(w.found_city(s2, None).is_err(), "too close");
    w.settlers[0].tile = (10 + w.p.city_min_dist as i32, 8);
    assert!(w.found_city(s2, None).is_ok());
    // production: needs City Hall L2 and people
    assert!(w.build_settler(c).is_err(), "City Hall L1");
    w.cities[c].econ.ch = 2;
    assert!(w.build_settler(c).is_err(), "too few people");
    w.cities[c].econ.pop = 4000.0;
    w.cities[c].econ.stock = [5000.0; 5];
    let id = w.build_settler(c).unwrap();
    assert_eq!(w.cities[c].econ.pop, 4000.0 - w.p.settler_pop);
    assert_eq!(w.settler(id).unwrap().pop, w.p.settler_pop);
    assert!((w.cities[c].econ.stock[2] - (5000.0 - w.p.settler_gold)).abs() < 0.01);
    // walking and founding on arrival
    w.order_settler(id, (40, 8), true).unwrap();
    for _ in 0..20 {
        w.run_day();
    }
    assert!(w.cities.iter().any(|x| x.tile == (40, 8)), "founded on arrival");
    // caught alone by an enemy: lost; survival = no city and no settler
    let lone = w.add_settler(1, (30, 2), 500.0);
    w.add_battalion(0, c, (31, 2));
    w.run_day();
    assert!(w.settler(lone).is_none(), "caught");
    assert!(!w.sides[1].alive, "Red had no city and no settler left");
}

#[test]
fn settler_start_ai_site_choice_is_deterministic() {
    let cfg = ScenarioCfg::default();
    assert!(cfg.settler_start);
    let run = |seed: u64| {
        let mut w = World::scenario(seed, p(), &cfg);
        assert!(w.cities.is_empty() && w.settlers.len() == 2 && w.battalions.len() == 2);
        for _ in 0..8 {
            w.end_turn(TurnLength::Days(5));
            w.close_report();
        }
        w.cities.iter().map(|c| (c.side, c.tile)).collect::<Vec<_>>()
    };
    let a = run(5);
    assert_eq!(a, run(5));
    assert_eq!(a.len(), 2, "both sides founded a capital: {a:?}");
    // the AI's site is valid and scores at least as well as the start tile
    let w = World::scenario(5, p(), &cfg);
    let s = w.settlers[0].clone();
    let best = w.best_site(s.tile, 6, &[]).unwrap();
    assert!(w.site_valid(best).is_ok());
    assert!(w.site_score(best, s.tile) >= w.site_score(s.tile, s.tile));
}

#[test]
fn determinism_legacy_city_start() {
    let cfg = ScenarioCfg { warmup: Some(2500), settler_start: false, ..Default::default() };
    let mut pp = p();
    pp.max_days = 150.0;
    let run = |seed: u64| {
        let mut w = World::scenario(seed, pp.clone(), &cfg);
        while w.metrics.end_day.is_none() {
            w.end_turn(TurnLength::Auto);
            w.close_report();
        }
        (w.day, w.log.iter().map(|r| r.text.clone()).collect::<Vec<_>>())
    };
    assert_eq!(run(3), run(3));
}

#[test]
fn natives_field_no_artillery() {
    let (mut w, ca, _cb) = flat(30, 9);
    w.sides[0].nation = crate::engine::nations::Nation::Natives;
    let a = w.add_battalion(0, ca, (14, 4));
    let b = w.battalions.iter().find(|b| b.id == a).unwrap();
    assert_eq!(b.count(FigKind::Artillery), 0, "natives get no guns");
    assert_eq!(b.count(FigKind::Cavalry), 6, "the 3 gun slots become carbine cavalry");
    let err = w.order_training(0, ca, FigKind::Artillery, 1, 1);
    assert!(matches!(&err, Err(e) if e.contains("Fort") || e.contains("artillery")), "{err:?}");
    let t = w.order_training(0, ca, FigKind::Infantry, 1, 0);
    if t.is_ok() {
        assert_eq!(err.unwrap_err(), "this nation fields no artillery");
    }
    assert!(w.side_has_artillery(1));
}

#[test]
fn travel_range_limit_and_upgrades() {
    let (mut w, ca, cb) = flat(48, 9);
    // B1 at (0, 4), R1 at (47, 4), CH L1, no Fort, no General XP upgrades
    let bat = w.add_battalion(0, ca, (0, 4));
    let base = w.p.base_travel_range as u32;
    assert_eq!(base, 8);
    assert_eq!(w.battalion_travel_origin(bat), Some((0, 4)));
    assert_eq!(w.battalion_max_travel_range(bat), base);
    assert_eq!(w.battalion_remaining_travel(bat), base);

    let far_tile = (base as i32 + 12, 4);
    assert_eq!(w.tile_distance_from_origin(bat, far_tile), Some(base + 12));

    // Planning Phase accepts far-away Move / MoveAndHold / Patrol / Intercept orders beyond per-turn limit
    assert!(w.set_order(bat, mv(far_tile, Stance::Engage)).is_ok());
    assert!(w.set_order(bat, Order::new(OrderKind::MoveAndHold { path: vec![far_tile], hold_days: Some(2) }, Stance::Hold, RetreatAt::Moderate)).is_ok());
    assert!(w.set_order(bat, Order::new(OrderKind::Patrol { waypoints: vec![(4, 4), far_tile], next: 0 }, Stance::Engage, RetreatAt::Moderate)).is_ok());
    w.sides[0].intel.ghosts.insert(999, super::fog::Sighting { unit: 999, tile: far_tile, day: 0, strength: (30.0, 30.0), explorer_only: false });
    assert!(w.set_order(bat, Order::new(OrderKind::Intercept { target: 999, max_days: 10 }, Stance::Engage, RetreatAt::Moderate)).is_ok());

    // City Hall upgrade increases max travel range (+3 per level above 1)
    w.cities[ca].econ.ch = 2;
    let ch2_range = base + w.p.travel_range_per_city_hall as u32;
    assert_eq!(w.battalion_max_travel_range(bat), ch2_range);

    // Fort level increases max travel range (+2 per Fort level)
    set_building(&mut w, ca, BuildingKind::Fort, 2);
    let fort2_range = ch2_range + 2 * w.p.travel_range_per_fort as u32;
    assert_eq!(w.battalion_max_travel_range(bat), fort2_range);

    // General XP Range upgrade requires XP and increases travel range (+2 per upgrade)
    assert!(w.upgrade_battalion_travel_range(bat).is_err(), "cannot upgrade range without XP");
    let cost1 = w.p.general_xp_range_cost as u32;
    let cost2 = cost1 * 2;
    assert_eq!(cost1, 40);
    w.bat_mut(bat).unwrap().general.gain_xp(cost1 + cost2);
    w.upgrade_battalion_travel_range(bat).unwrap();
    assert_eq!(w.bat(bat).unwrap().general.travel_range_level, 1);
    assert_eq!(w.bat(bat).unwrap().general.xp, cost2);
    w.general_upgrade(bat, GenUpgrade::Range).unwrap();
    assert_eq!(w.bat(bat).unwrap().general.travel_range_level, 2);
    assert_eq!(w.bat(bat).unwrap().general.xp, 0);

    let upgraded_range = fort2_range + 2 * w.p.travel_range_per_xp_upgrade as u32;
    assert_eq!(w.battalion_max_travel_range(bat), upgraded_range);
    assert_eq!(upgraded_range, 8 + 3 + 4 + 4);

    // Upgraded battalion travels up to `upgraded_range` tiles in ONE Execution Phase
    w.set_order(bat, mv((40, 4), Stance::Ignore)).unwrap();
    w.end_turn(TurnLength::Days(1));
    assert_eq!(w.bat(bat).unwrap().tile, (upgraded_range as i32, 4));
    assert_eq!(w.bat(bat).unwrap().turn_tiles_moved, upgraded_range);
    assert_eq!(w.battalion_remaining_travel(bat), 0);
    w.close_report();
    assert_eq!(w.battalion_remaining_travel(bat), upgraded_range);

    // Nearest friendly city switches travel-range origin
    let c2 = w.add_city(0, "B2", (20, 4), SimCity::new());
    w.bat_mut(bat).unwrap().tile = (19, 4);
    assert_eq!(w.battalion_travel_origin(bat), Some(w.cities[c2].tile));
    let _ = cb;
}

#[test]
fn travel_range_nation_bonus_and_retreat() {
    let (mut w, ca, cb) = flat(48, 9);
    let bat = w.add_battalion(0, ca, (30, 4));
    let base = w.p.base_travel_range as u32;

    // Retreat and Garrison to friendly city are accepted from any distance
    assert!(w.set_order(bat, Order::new(OrderKind::Retreat { to: w.cities[ca].tile }, Stance::Avoid, RetreatAt::Light)).is_ok());
    assert!(w.set_order(bat, Order::new(OrderKind::Garrison { city: ca }, Stance::Hold, RetreatAt::Moderate)).is_ok());

    // Natives get a scaled nation range bonus when nation_mod_scale > 0
    let nat_bat = w.add_battalion(1, cb, (47, 4));
    w.sides[1].nation = Nation::Natives;
    let nat_range = w.battalion_max_travel_range(nat_bat);
    assert!(nat_range > base, "Natives gain travel range bonus: {nat_range} vs {base}");
    w.p.nation_mod_scale = 0.0;
    assert_eq!(w.battalion_max_travel_range(nat_bat), base);
}

#[test]
fn execution_phase_economy_first_then_per_turn_travel_and_resume() {
    let (mut w, ca, _) = flat(48, 9);
    w.cities[ca].econ.stock = [5000.0; 5];
    let bat = w.add_battalion(0, ca, (0, 4));
    let far_dest = (20, 4);
    w.set_order(bat, mv(far_dest, Stance::Ignore)).unwrap();

    // Turn 1: Economy runs FIRST, before any movement happens
    let mut exec = w.begin_turn(TurnLength::Days(5));
    assert_eq!(exec.stage, ExecStage::Economy);
    match w.step_execution_frame(&mut exec) {
        ExecStep::EconomyDone => {}
        other => panic!("expected EconomyDone first, got {other:?}"),
    }
    assert_eq!(exec.stage, ExecStage::Moving);
    assert_eq!(w.day, 5, "economy days ran before movement");
    assert_eq!(w.bat(bat).unwrap().tile, (0, 4), "battalion has not moved during Economy stage");
    assert!(w.bat(bat).unwrap().mobilised, "leaving battalion was mobilised during Economy stage");
    assert!(w.bat(bat).unwrap().food < 6 * 280 && w.bat(bat).unwrap().food > 0, "food consumed before moving");
    assert_eq!(w.battalion_remaining_travel(bat), 8);

    // Moving stage: 8 simultaneous 1-tile steps, then stops without clearing order
    for step in 1..=8u32 {
        match w.step_execution_frame(&mut exec) {
            ExecStep::Moved { any_moved: true } => {}
            other => panic!("step {step}: expected Moved, got {other:?}"),
        }
        assert_eq!(w.bat(bat).unwrap().tile, (step as i32, 4));
        assert_eq!(w.bat(bat).unwrap().turn_tiles_moved, step);
        assert_eq!(w.battalion_remaining_travel(bat), 8 - step);
    }
    match w.step_execution_frame(&mut exec) {
        ExecStep::Finished(summary) => {
            assert_eq!(summary.turn, 1);
            assert_eq!(summary.days, 5);
        }
        other => panic!("expected Finished after hitting travel limit, got {other:?}"),
    }
    assert_eq!(exec.stage, ExecStage::Done);
    assert_eq!(w.bat(bat).unwrap().tile, (8, 4));
    assert_eq!(w.bat(bat).unwrap().order.kind, OrderKind::Move { path: vec![far_dest] }, "remaining destination must persist across turns");

    // Turn 2: automatically resumes marching along remaining route for 8 more tiles
    w.close_report();
    let mut exec2 = w.begin_turn(TurnLength::Days(5));
    assert!(matches!(w.step_execution_frame(&mut exec2), ExecStep::EconomyDone));
    let food_before_move_t2 = w.bat(bat).unwrap().food;
    assert!(food_before_move_t2 < 6 * 280);
    for _ in 0..8 {
        assert!(matches!(w.step_execution_frame(&mut exec2), ExecStep::Moved { any_moved: true }));
    }
    assert!(matches!(w.step_execution_frame(&mut exec2), ExecStep::Finished(_)));
    assert_eq!(w.bat(bat).unwrap().tile, (16, 4));
    assert_eq!(w.bat(bat).unwrap().order.kind, OrderKind::Move { path: vec![far_dest] });

    // Turn 3: finishes remaining 4 tiles and clears order upon arrival
    w.close_report();
    w.end_turn(TurnLength::Days(5));
    assert_eq!(w.bat(bat).unwrap().tile, far_dest);
    assert_eq!(w.bat(bat).unwrap().order.kind, OrderKind::Hold);
}

#[test]
fn execution_phase_simultaneous_movement_and_battle_trigger() {
    let (mut w, ca, cb) = flat(40, 9);
    let a = w.add_battalion(0, ca, (10, 4));
    let b = w.add_battalion(1, cb, (17, 4));
    w.set_order(a, mv((25, 4), Stance::Engage)).unwrap();
    w.set_order(b, mv((2, 4), Stance::Engage)).unwrap();
    w.pause_on_battle_for = Some(0);

    let mut exec = w.begin_turn(TurnLength::Auto);
    assert!(matches!(w.step_execution_frame(&mut exec), ExecStep::EconomyDone));

    // Both battalions move simultaneously 1 tile per round until within engage_range (1 tile)
    let mut paused = None;
    let mut move_rounds = 0;
    for _ in 0..10 {
        match w.step_execution_frame(&mut exec) {
            ExecStep::Moved { any_moved: true } => {
                move_rounds += 1;
                let xa = w.bat(a).unwrap().tile.0;
                let xb = w.bat(b).unwrap().tile.0;
                assert_eq!(xa - 10, 17 - xb, "both nations move simultaneously by 1 tile");
            }
            ExecStep::Paused(pb) => {
                paused = Some(pb);
                break;
            }
            other => panic!("unexpected step before battle: {other:?}"),
        }
    }
    let pb = paused.expect("battle must trigger when marching armies meet");
    assert!(move_rounds >= 2 && move_rounds <= 4);
    assert!(cheb(w.bat(a).unwrap().tile, w.bat(b).unwrap().tile) <= 1 || pb.tile == w.bat(b).unwrap().tile);

    w.resolve_pending_battle(&mut exec, 0, None, false);
    assert_eq!(exec.stage, ExecStage::Moving);
    assert_eq!(w.battles.len(), 1);

    // Finish turn cleanly after resolving battle
    for _ in 0..20 {
        if matches!(w.step_execution_frame(&mut exec), ExecStep::Finished(_)) {
            break;
        }
    }
    assert_eq!(exec.stage, ExecStage::Done);
    assert_eq!(w.phase, Phase::Report);
}

#[test]
fn settler_per_turn_travel_limit_and_multi_turn_founding() {
    let (mut w, _, _) = flat(30, 9);
    let sid = w.add_settler(0, (2, 4), 1000.0);
    w.order_settler(sid, (12, 4), true).unwrap();

    // Turn 1: Settler moves at most base_travel_range (8) tiles, preserves target & found_on_arrival
    w.end_turn(TurnLength::Days(5));
    let s = w.settler(sid).expect("settler has not arrived yet");
    assert_eq!(s.tile, (10, 4));
    assert_eq!(s.turn_tiles_moved, 8);
    assert_eq!(s.target, Some((12, 4)));
    assert!(s.found_on_arrival);
    w.close_report();

    // Turn 2: Settler walks remaining 2 tiles and founds city immediately on arrival
    w.end_turn(TurnLength::Days(5));
    assert!(w.settler(sid).is_none());
    assert!(w.cities.iter().any(|c| c.tile == (12, 4)));
}
