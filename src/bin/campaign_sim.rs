//! Headless campaign simulator: runs seeded AI-vs-AI campaigns on the strategic engine and
//! prints map snapshots and metric tables. See docs/ENGINE_SIM.md.
//!
//! cargo run --release --bin campaign_sim -- [--n 20] [--seed 1] [--snap 0] [--exp all|games|embed|range|econ|heal|drain]

use age_of_colonials::engine::economy::SimCity;
use age_of_colonials::engine::logistics as lg;
use age_of_colonials::engine::map::{Map, Terrain};
use age_of_colonials::engine::*;

thread_local! {
    static NATION_TABLE: std::cell::RefCell<NationTable> = std::cell::RefCell::new(NationTable::default());
    static SETTLER_START: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Scenario of the experiments: settler start (default) or `--start cities` (legacy).
fn base_cfg() -> ScenarioCfg {
    ScenarioCfg { settler_start: SETTLER_START.with(|s| s.get()), ..Default::default() }
}

struct Args {
    n: u64,
    seed: u64,
    snap: u32,
    exp: String,
}

fn args() -> Args {
    let mut a = Args { n: 20, seed: 1, snap: 0, exp: "all".into() };
    let v: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < v.len() {
        let val = v.get(i + 1).cloned().unwrap_or_default();
        match v[i].as_str() {
            "--n" => a.n = val.parse().unwrap_or(a.n),
            "--seed" => a.seed = val.parse().unwrap_or(a.seed),
            "--snap" => a.snap = val.parse().unwrap_or(0),
            "--exp" => a.exp = val,
            "--start" => SETTLER_START.with(|s| s.set(val != "cities")),
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    a
}

fn mean(v: &[f32]) -> f32 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f32>() / v.len() as f32
    }
}
fn pct(v: &[f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    s[((s.len() - 1) as f32 * q).round() as usize]
}

#[derive(Default)]
struct GameStats {
    days: Vec<f32>,
    turns: Vec<f32>,
    winners: [u32; 3],
    battles: Vec<f32>,
    battles_total: u32,
    trained: Vec<f32>,
    drafted: Vec<f32>,
    trade_gold: Vec<f32>,
    cargo: Vec<f32>,
    road_tiles: Vec<f32>,
    promotions: Vec<f32>,
    field_prom: Vec<f32>,
    level_ups: Vec<f32>,
    max_level: Vec<f32>,
    gen_xp: Vec<f32>,
    militia_battles: Vec<f32>,
    casualties: Vec<f32>,
    deserted: Vec<f32>,
    sorties: Vec<f32>,
    heal: Vec<f32>,
    starving_city_days: Vec<f32>,
    max_degraded: Vec<f32>,
    unfed_days: Vec<f32>,
    gen_level_ups: Vec<f32>,
    gen_level_end: Vec<f32>,
    settlers_built: Vec<f32>,
    founded: Vec<f32>,
    settlers_lost: Vec<f32>,
    first_city_day: Vec<f32>,
    cities_end: Vec<f32>,
    bankrupt: Vec<f32>,
    sight_dist: Vec<f32>,
    evaded: Vec<f32>,
    captures: Vec<f32>,
    gold_end: Vec<f32>,
}

fn run_game(seed: u64, p: &EngineParams, cfg: &ScenarioCfg, snap: u32, gs: &mut GameStats) -> World {
    let mut w = World::scenario(seed, p.clone(), cfg);
    w.nations = NATION_TABLE.with(|n| n.borrow().clone());
    if snap > 0 {
        println!("--- seed {seed}: day 0 ---\n{}", w.ascii(None));
    }
    let mut first_city: Option<u32> = None;
    while w.metrics.end_day.is_none() {
        let t = w.end_turn(TurnLength::Auto);
        if first_city.is_none() && (0..2).all(|s| w.cities.iter().any(|c| c.side == s)) {
            first_city = Some(w.day);
        }
        if snap > 0 && t.turn % snap == 0 {
            println!("--- seed {seed}: turn {} day {} ({} d, {} battles) ---\n{}", t.turn, w.day, t.days, t.battles, w.ascii(None));
            for b in &w.battalions {
                println!("  {} at {:?} fig {} hp {:.0}% tail {} E {} food {} powder {} starve {} order {:?}/{:?}", b.name, b.tile, b.tooth(), 100.0 * b.hp_frac(), b.tail, b.explorers, b.food, b.powder, b.starve, b.order.kind, b.order.stance);
            }
            for c in &w.cities {
                println!("  city {} side {} ch {} pop {:.0} stock {:?} gold net {:+.1} mines {} port {} army {:?} depot {} queue {:?}", c.name, c.side, c.econ.ch, c.econ.pop, c.econ.stock.map(|x| x as i32), w.gold_net(c.id), c.econ.buildings.iter().filter(|b| b.0 == age_of_colonials::engine::economy::BuildingKind::GoldMine).count(), w.usable_port(c.id), c.econ.army, c.depot.len(), c.train_queue.iter().map(|o| (o.kind, o.level, o.n)).collect::<Vec<_>>());
            }
            for r in &w.routes {
                println!("  route {} {:?} {}->{:?} cargo {:?} trip {} d, trips {}, gold due {:.0}", r.id, r.kind, r.from, r.to, r.cargo, r.trip_days, r.trips, r.gold_due);
            }
            for r in &w.log[t.reports.clone()] {
                if matches!(r.kind, ReportKind::Battle | ReportKind::Captured) {
                    println!("  d{} {}", r.day, r.text);
                }
            }
        }
        w.close_report();
    }
    gs.days.push(w.day as f32);
    gs.turns.push((w.turn - 1) as f32);
    gs.winners[w.metrics.winner.map(|s| s + 1).unwrap_or(0)] += 1;
    gs.battles.push(w.battles.len() as f32);
    gs.battles_total += w.battles.len() as u32;
    let m0 = &w.metrics;
    let sum = |f: &dyn Fn(&SideMetrics) -> f32| m0.sides.iter().map(f).sum::<f32>();
    gs.trained.push(sum(&|s| s.trained as f32));
    gs.drafted.push(sum(&|s| s.drafted as f32));
    gs.trade_gold.push(sum(&|s| s.trade_gold));
    gs.cargo.push(sum(&|s| s.cargo_moved));
    gs.road_tiles.push(sum(&|s| s.road_tiles as f32));
    gs.promotions.push(sum(&|s| s.promotions as f32));
    gs.field_prom.push(sum(&|s| s.field_promotions as f32));
    gs.level_ups.push(sum(&|s| s.level_ups as f32));
    gs.max_level.push(w.battalions.iter().flat_map(|b| b.figures.iter()).filter(|f| f.kind != FigKind::General).map(|f| f.level as f32).fold(1.0, f32::max));
    gs.gen_xp.extend(w.battalions.iter().map(|b| b.general.xp_total as f32));
    gs.militia_battles.push(w.log.iter().filter(|r| r.text.contains("emergency draft")).count() as f32);
    let m = &w.metrics;
    gs.casualties.push(m.sides.iter().map(|s| s.casualties as f32).sum());
    gs.deserted.push(m.sides.iter().map(|s| s.deserted as f32).sum());
    gs.sorties.extend(m.sorties.iter().map(|&x| x as f32));
    gs.heal.extend(m.heal_days.iter().map(|&x| x as f32));
    gs.starving_city_days.push(m.sides.iter().map(|s| s.starving_city_days as f32).sum());
    gs.max_degraded.push(m.sides.iter().map(|s| s.max_degraded as f32).fold(0.0, f32::max));
    gs.unfed_days.push(m.sides.iter().map(|s| s.unfed_days as f32).sum());
    gs.gen_level_ups.push(m.sides.iter().map(|s| s.general_level_ups as f32).sum());
    gs.gen_level_end.extend(w.battalions.iter().map(|b| b.general.level as f32));
    gs.settlers_built.push(m.sides.iter().map(|s| s.settlers_built as f32).sum());
    gs.founded.push(m.sides.iter().map(|s| s.cities_founded as f32).sum());
    gs.settlers_lost.push(m.sides.iter().map(|s| s.settlers_lost as f32).sum());
    if let Some(d) = first_city {
        gs.first_city_day.push(d as f32);
    }
    gs.cities_end.push(w.cities.len() as f32);
    gs.bankrupt.push(m.sides.iter().map(|s| s.bankrupt_days as f32).sum());
    let (sc, sd) = m.sides.iter().fold((0, 0), |a, s| (a.0 + s.sightings, a.1 + s.sight_dist_sum));
    if sc > 0 {
        gs.sight_dist.push(sd as f32 / sc as f32);
    }
    gs.evaded.push(m.interceptions_evaded as f32);
    gs.captures.push(w.log.iter().filter(|r| r.kind == ReportKind::Captured && r.text.contains("captured")).count() as f32);
    gs.gold_end.push(w.cities.iter().map(|c| c.econ.stock[2]).sum::<f32>());
    if snap > 0 {
        println!("--- seed {seed}: final day {} ---\n{}", w.day, w.ascii(None));
    }
    w
}

fn exp_games(a: &Args, p: &EngineParams) {
    println!("\n## Campaigns: {} seeded AI vs AI games (default params)\n", a.n);
    let mut gs = GameStats::default();
    let cfg = base_cfg();
    let mut first_curve: Vec<(u32, i32, i32)> = vec![];
    let mut stock_curve: Vec<(u32, f32, f32)> = vec![];
    let mut per_game: Vec<String> = vec![];
    for k in 0..a.n {
        let w = run_game(a.seed + k, p, &cfg, if k == 0 { a.snap } else { 0 }, &mut gs);
        per_game.push(format!("{}:{}d/{}", a.seed + k, w.day, match w.metrics.winner { Some(0) => "B", Some(_) => "R", None => "draw" }));
        if first_curve.is_empty() {
            if let Some(c) = w.metrics.curves.iter().chain(w.battalions.iter().map(|b| &b.stats.curve)).find(|c| c.len() > 10) {
                first_curve = c.clone();
            }
            stock_curve = w.metrics.sides[0].stock_curve.clone();
        }
    }
    println!("| metric | mean | p10 | p50 | p90 |\n|---|---|---|---|---|");
    let row = |n: &str, v: &[f32]| println!("| {n} | {:.1} | {:.1} | {:.1} | {:.1} |", mean(v), pct(v, 0.1), pct(v, 0.5), pct(v, 0.9));
    row("game length (days)", &gs.days);
    row("game length (turns)", &gs.turns);
    row("battles per game", &gs.battles);
    row("casualties per game (figures)", &gs.casualties);
    row("deserted per game (figures)", &gs.deserted);
    row("sortie length (days away)", &gs.sorties);
    row("healing time (days to full HP)", &gs.heal);
    row("food-shortage city-days per game", &gs.starving_city_days);
    row("most sectors stopped at once (0-5)", &gs.max_degraded);
    row("unfed battalion-days per game", &gs.unfed_days);
    row("city-days with gold < 1 per game", &gs.bankrupt);
    row("settlers built per game", &gs.settlers_built);
    row("cities founded per game", &gs.founded);
    row("settlers lost per game", &gs.settlers_lost);
    row("day both sides have a city", &gs.first_city_day);
    row("cities at the end", &gs.cities_end);
    row("general level-ups by XP per game", &gs.gen_level_ups);
    row("general level at the end", &gs.gen_level_end);
    row("mean first-sighting distance (tiles)", &gs.sight_dist);
    row("attacks evaded per game", &gs.evaded);
    row("cities captured per game", &gs.captures);
    row("gold in all cities at the end", &gs.gold_end);
    row("figures trained by Forts per game", &gs.trained);
    row("figures drafted in emergencies per game", &gs.drafted);
    row("emergency drafts per game", &gs.militia_battles);
    row("trade gold per game (both sides)", &gs.trade_gold);
    row("cargo moved per game (units)", &gs.cargo);
    row("road tiles built per game", &gs.road_tiles);
    row("generals promoted in cities per game", &gs.promotions);
    row("field promotions (general fell) per game", &gs.field_prom);
    row("soldier level-ups per game", &gs.level_ups);
    row("highest soldier level at the end", &gs.max_level);
    row("general XP at the end (per general)", &gs.gen_xp);
    println!("\nwinners: Blue {} / Red {} / draw {} ({} battles)", gs.winners[1], gs.winners[2], gs.winners[0], gs.battles_total);
    println!("games (seed:days/winner): {}", per_game.join(" "));
    if !first_curve.is_empty() {
        println!("\nFood / powder curve of one battalion's first sortie (wagons R, reserve C):\n\n| day away | food R | powder C |\n|---|---|---|");
        for (d, f, pw) in first_curve.iter().filter(|c| c.0 % 3 == 1) {
            println!("| {d} | {f} | {pw} |");
        }
    }
    if !stock_curve.is_empty() {
        println!("\nBlue treasury (sum over cities), game 1:\n\n| day | gold | food |\n|---|---|---|");
        for (d, g, f) in stock_curve.iter().step_by(2) {
            println!("| {d} | {g:.0} | {f:.0} |");
        }
    }
}

fn exp_embed(a: &Args, p: &EngineParams) {
    println!("\n## Embedded explorers (Blue embeds E per battalion, Red embeds 2; ambush rule off)\n");
    println!("| Blue E | radius | battles | Blue evaded | Red evaded | Blue wins | Red wins | draws |\n|---|---|---|---|---|---|---|---|");
    for e in [0u32, 1, 2, 4, 9] {
        let cfg = ScenarioCfg { embed: [Some(e), Some(2)], ..base_cfg() };
        let (mut battles, mut ev_b, mut ev_r, mut wins) = (0, 0, 0, [0u32; 3]);
        let mut np = p.clone();
        np.tavern_explorer_cap = 6.0; // allow the sweep to field 9 per battalion
        for k in 0..a.n {
            let mut gs = GameStats::default();
            let w = run_game(a.seed + k, &np, &cfg, 0, &mut gs);
            battles += w.battles.len();
            ev_b += w.log.iter().filter(|r| r.side == Some(0) && r.text.contains("evaded")).count();
            ev_r += w.log.iter().filter(|r| r.side == Some(1) && r.text.contains("evaded")).count();
            wins[w.metrics.winner.map(|s| s + 1).unwrap_or(0)] += 1;
        }
        println!("| {e} | {} | {battles} | {ev_b} | {ev_r} | {} | {} | {} |", lg::detection_radius(e, p), wins[1], wins[2], wins[0]);
    }
}

fn exp_nations(a: &Args, p: &EngineParams) {
    println!("\n## Nation match-ups ({} seeds each, sides swapped half the time)\n", a.n);
    println!("| Blue | Red | Blue wins | Red wins | draws | median days |\n|---|---|---|---|---|---|");
    let all = [Nation::Spain, Nation::Portugal, Nation::Britain, Nation::France, Nation::Dutch];
    let mut score = [0f32; 5];
    for i in 0..5 {
        for j in (i + 1)..5 {
            let mut wins = [0u32; 3];
            let mut days = vec![];
            for k in 0..a.n {
                let swap = k % 2 == 1;
                let nat = if swap { [all[j], all[i]] } else { [all[i], all[j]] };
                let cfg = ScenarioCfg { nations: nat, ..base_cfg() };
                let mut gs = GameStats::default();
                let w = run_game(a.seed + k, p, &cfg, 0, &mut gs);
                days.push(w.day as f32);
                match w.metrics.winner {
                    Some(s) => {
                        let who = if (s == 0) != swap { i } else { j };
                        wins[if who == i { 1 } else { 2 }] += 1;
                        score[who] += 1.0;
                    }
                    None => {
                        wins[0] += 1;
                        score[i] += 0.5;
                        score[j] += 0.5;
                    }
                }
            }
            println!("| {} | {} | {} | {} | {} | {:.0} |", all[i].name(), all[j].name(), wins[1], wins[2], wins[0], pct(&days, 0.5));
        }
    }
    println!("\nScore (win 1, draw 0.5) out of {}: {}", 4 * a.n, all.iter().zip(score).map(|(n, s)| format!("{} {s}", n.name())).collect::<Vec<_>>().join(", "));
}

fn exp_xp(a: &Args, p: &EngineParams) {
    println!("\n## Soldier experience reference (surviving figures at game end, {} games)\n", a.n);
    let mut by_kind: Vec<Vec<(u32, u32, u8)>> = vec![vec![]; 3];
    let mut battles_seen: Vec<f32> = vec![];
    for k in 0..a.n {
        let mut gs = GameStats::default();
        let w = run_game(a.seed + k, p, &base_cfg(), 0, &mut gs);
        for b in &w.battalions {
            battles_seen.push(b.stats.battles as f32);
            for f in &b.figures {
                let i = match f.kind {
                    FigKind::Infantry => 0,
                    FigKind::Cavalry => 1,
                    FigKind::Artillery => 2,
                    FigKind::General => continue,
                };
                by_kind[i].push((f.kills, f.hurt, f.level));
            }
        }
    }
    println!("| arm | figures | kills p50 / p90 / max | hurt p50 / p90 / max | level counts L1..L7 |\n|---|---|---|---|---|");
    for (i, n) in ["infantry", "cavalry", "artillery"].iter().enumerate() {
        let v = &by_kind[i];
        let ks: Vec<f32> = v.iter().map(|x| x.0 as f32).collect();
        let hs: Vec<f32> = v.iter().map(|x| x.1 as f32).collect();
        let mut lv = [0u32; 7];
        for x in v {
            lv[(x.2.clamp(1, 7) - 1) as usize] += 1;
        }
        println!("| {n} | {} | {:.0} / {:.0} / {:.0} | {:.0} / {:.0} / {:.0} | {:?} |", v.len(), pct(&ks, 0.5), pct(&ks, 0.9), pct(&ks, 1.0), pct(&hs, 0.5), pct(&hs, 0.9), pct(&hs, 1.0), lv);
    }
    println!("\nbattles per surviving battalion: p50 {:.0}, p90 {:.0}", pct(&battles_seen, 0.5), pct(&battles_seen, 0.9));
    println!("\nThresholds (kills AND hurt; hurt x 1.5 for cavalry, x 0.75 for artillery):\n\n| level | kills | hurt |\n|---|---|---|");
    for l in 2..=7u8 {
        let (k, h) = xp_threshold(l, p);
        println!("| L{l} | {k} | {h} |");
    }
}
/// Two battalions 16 tiles apart on a mixed grass/forest strip, marching at each other.
pub fn duel_world(seed: u64, p: &EngineParams, e_blue: u32, e_red: u32) -> World {
    let mut map = Map::filled(30, 9, Terrain::Grassland);
    let mut rng = Rng::new(seed);
    for x in 6..24 {
        for y in 0..9 {
            if rng.below(100) < 35 {
                map.set((x, y), Terrain::Forest);
            }
        }
    }
    let mut w = World::new(map, p.clone(), seed);
    let a = w.add_side("Blue", false);
    let b = w.add_side("Red", false);
    let ca = w.add_city(a, "B1", (0, 4), SimCity::new());
    let cb = w.add_city(b, "R1", (29, 4), SimCity::new());
    let ia = w.add_battalion(a, ca, (6, 4));
    let ib = w.add_battalion(b, cb, (23, 4));
    w.bat_mut(ia).map(|x| x.explorers = e_blue);
    w.bat_mut(ib).map(|x| x.explorers = e_red);
    w.set_order(ia, Order::new(OrderKind::Move { path: vec![(26, 4)] }, Stance::Engage, RetreatAt::Moderate)).ok();
    w.set_order(ib, Order::new(OrderKind::Move { path: vec![(3, 4)] }, Stance::Engage, RetreatAt::Moderate)).ok();
    w
}

fn exp_range(p: &EngineParams) {
    println!("\n## Range: battalion marching until hungry (simulated) vs LOGISTICS.md 3.2\n");
    println!("| T | formula days | +haversack | simulated days until starving | powder C |\n|---|---|---|---|---|");
    for t in [0u32, 2, 3, 4, 6, 8, 10, 12, 16, 24] {
        let mut w = World::new(Map::filled(200, 3, Terrain::Grassland), p.clone(), 1);
        let s = w.add_side("Blue", false);
        let c = w.add_city(s, "B1", (0, 1), SimCity::new());
        let id = w.add_battalion(s, c, (5, 1));
        {
            let b = w.bat_mut(id).unwrap();
            b.mobilised = true;
            b.tail = t;
            b.food = (p.tail_food_share as u32 * t) as i32;
            b.powder = lg::powder_reserve(t, p);
        }
        w.set_order(id, Order::new(OrderKind::Move { path: vec![(199, 1)] }, Stance::Ignore, RetreatAt::Never)).ok();
        let mut d = 0;
        while d < 120 {
            w.run_day();
            d += 1;
            if w.bat(id).map(|b| b.starve > 0).unwrap_or(true) {
                break;
            }
            if w.bat(id).map(|b| b.route.is_empty() && b.tile.0 >= 198).unwrap_or(false) {
                break;
            }
        }
        let f = lg::range_days(t, true, p);
        println!("| {t} | {f} | {} | {} | {} |", f + p.haversack_days as u32, d - 1, lg::powder_reserve(t, p));
    }
    println!("\nDetection radius: | E | {} |", (0..10).map(|e| format!("{e}:{}", lg::detection_radius(e, p))).collect::<Vec<_>>().join(" | "));
}

fn exp_econ(p: &EngineParams) {
    println!("\n## Economy-only run (no armies in the field), peace turns of {} days\n", p.days_peace);
    let mut w = World::new(Map::filled(20, 20, Terrain::Grassland), p.clone(), 1);
    let s = w.add_side("Blue", false);
    let c = w.add_city(s, "B1", (10, 10), SimCity::new());
    let mut turns = 0;
    while w.cities[c].ch2_day.is_none() && turns < 100 {
        w.end_turn(TurnLength::Auto);
        w.close_report();
        turns += 1;
    }
    println!("(day {}, ch {}, pop {:.0})", w.day, w.cities[c].econ.ch, w.cities[c].econ.pop);
    println!("City Hall L2 on day {:?} after {turns} turns (docs: tick ~721, ~24 monthly turns)", w.cities[c].ch2_day);
}

fn exp_heal(p: &EngineParams) {
    println!("\n## Healing in a city: battalion at 1 HP per figure\n\n| Fort level | days to full HP |\n|---|---|");
    for fort in [0u8, 1, 3] {
        let mut w = World::new(Map::filled(10, 10, Terrain::Grassland), p.clone(), 1);
        let s = w.add_side("Blue", false);
        let mut econ = SimCity::new();
        econ.buildings.retain(|b| b.0 != age_of_colonials::engine::economy::BuildingKind::Fort);
        if fort > 0 {
            econ.buildings.push((age_of_colonials::engine::economy::BuildingKind::Fort, fort));
        }
        let c = w.add_city(s, "B1", (5, 5), econ);
        let id = w.add_battalion(s, c, (5, 5));
        for f in w.bat_mut(id).unwrap().figures.iter_mut() {
            f.hp = 1;
        }
        let mut d = 0;
        while w.bat(id).map(|b| b.hp() < b.max_hp()).unwrap_or(false) && d < 50 {
            w.run_day();
            d += 1;
        }
        println!("| {fort} | {d} |");
    }
}

fn exp_drain(p: &EngineParams) {
    println!("\n## War drain per battalion (LOGISTICS.md 7, T = {}, E = 4)\n", p.tail_default);
    let (food, gold) = lg::field_cost_per_battalion(p.tail_default as u32, 4, p);
    println!("field food {food:.2} / tick (doc 11.25), gold {gold:.2} / tick (no gold upkeep, decision N1); 4 battalions: food {:.1}", food * 4.0);
    for d in [1000u32, 2000, 3000, 4000, 6000] {
        let c = warmed_city(d);
        let l = c.ledger(false);
        println!("warm-up {d} d: CH {} pop {:.0} army {}+{}+{}+{} stock gold {:.0} food {:.0}; peace net gold {:+.1} food {:+.1}", c.ch, c.pop, c.army.generals, c.army.infantry, c.army.cavalry, c.army.artillery, c.stock[2], c.stock[3], l.net[2], l.net[3]);
    }
    let c = warmed_city(p.warmup_days as u32);
    println!("start city (warm-up {} d): buildings {:?}", p.warmup_days, c.buildings.iter().filter(|b| !matches!(b.0, age_of_colonials::engine::economy::BuildingKind::Housing)).collect::<Vec<_>>());
    let l4 = age_of_colonials::engine::economy::standard_city(4);
    let peace = l4.ledger(false);
    println!("L4 anchor peace net: gold {:+.1}, food {:+.1}; at war with 4 battalions (logistics model): gold {:+.1}, food {:+.1}", peace.net[2], peace.net[3], peace.net[2] - gold * 4.0, peace.net[3] + 5.45 * 4.0 - food * 4.0);
}

fn main() {
    let a = args();
    if std::env::args().any(|x| x == "--write-ini") {
        let text = EngineParams::default().to_ini() + &NationTable::default().to_ini();
        match std::fs::write(age_of_colonials::engine::params::PARAMS_FILE, text) {
            Ok(()) => println!("wrote engine_params.ini with defaults"),
            Err(e) => eprintln!("cannot write engine_params.ini: {e}"),
        }
        return;
    }
    let p = EngineParams::load();
    let nations = std::fs::read_to_string(age_of_colonials::engine::params::PARAMS_FILE).map(|t| NationTable::from_ini(&t)).unwrap_or_default();
    NATION_TABLE.with(|n| *n.borrow_mut() = nations);
    println!("# campaign_sim (seed {}, n {})", a.seed, a.n);
    let all = a.exp == "all";
    if all || a.exp == "range" {
        exp_range(&p);
    }
    if all || a.exp == "heal" {
        exp_heal(&p);
    }
    if all || a.exp == "drain" {
        exp_drain(&p);
    }
    if all || a.exp == "econ" {
        exp_econ(&p);
    }
    if all || a.exp == "games" {
        exp_games(&a, &p);
    }
    if all || a.exp == "embed" {
        exp_embed(&a, &p);
    }
    if all || a.exp == "xp" {
        exp_xp(&a, &p);
    }
    if all || a.exp == "nations" {
        exp_nations(&a, &p);
    }
}
