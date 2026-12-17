//! Simple scripted AI: march on the nearest enemy city, engage or avoid by relative strength,
//! go home to resupply and heal. Uses only the side's own intel (fog of war).

use super::campaign::RouteKind;
use super::economy::{self as eco, BuildingKind};
use super::logistics as lg;
use super::map::{cheb, Tile};
use super::units::*;
use super::world::{BuildAction, World};

fn path_days(w: &World, from: Tile, to: Tile) -> f32 {
    match w.map.find_path(from, to, &|_| 0.0) {
        Some(p) => p.iter().map(|t| w.map.cost(*t)).sum::<f32>() / w.p.march_tiles_per_day,
        None => f32::INFINITY,
    }
}

/// Days of food left (wagons + haversacks) at the marching rate.
pub fn food_days(b: &Battalion, p: &super::params::EngineParams) -> f32 {
    let hv: i32 = b.figures.iter().map(|f| f.haversack).sum();
    (b.food + hv) as f32 / lg::battalion_demand(b, true, p).max(1) as f32
}

/// City auto-manager: Fort training, general promotions, gold mines, Port routes, roads and
/// road cargo routes. Used by AI sides (and available to the human as an automation toggle).
pub fn manage_cities(w: &mut World, side: SideId) {
    let p = w.p.clone();
    let cities: Vec<usize> = w.cities.iter().filter(|c| c.side == side).map(|c| c.id).collect();
    let turn_days = p.days_campaign.max(1.0);
    for &c in &cities {
        // --- gold (no tax: gold mines, which cost no gold) and metal (arms, powder) ---
        let l = w.cities[c].econ.ledger(false);
        let short = [(BuildingKind::GoldMine, w.gold_net(c) < 2.0), (BuildingKind::MetalMine, l.net[1] < 1.0 && w.available(c)[1] < 1500.0)];
        for (k, need) in short {
            if !need {
                continue;
            }
            let e = &w.cities[c].econ;
            let l = e.ledger(false);
            let idle = l.workforce - l.workers_needed;
            let ch = e.ch;
            let low = e.buildings.iter().enumerate().filter(|(_, b)| b.0 == k && b.1 < ch).min_by_key(|(_, b)| b.1).map(|(i, _)| i);
            let n = e.buildings.iter().filter(|b| b.0 == k).count();
            let action = if let Some(i) = low { Some(BuildAction::Upgrade(i)) } else if idle >= eco::workers_needed(k, 1) as f32 && n < 12 { Some(BuildAction::Build(k)) } else { None };
            if let Some(a) = action {
                let _ = w.plan_build(side, c, a);
            }
        }
        // --- merge under-strength battalions standing in their home city ---
        let mut here: Vec<(u32, u32, UnitId)> = w.battalions.iter().filter(|b| b.side == side && b.home == c && b.tile == w.cities[c].tile).map(|b| (b.general.slot_cap(&p), b.slots_used(), b.id)).collect();
        here.sort_by_key(|x| (std::cmp::Reverse(x.0), std::cmp::Reverse(x.1), x.2));
        if here.len() >= 2 {
            let (cap0, mut used0, big) = here[0];
            for &(cap, used, id) in here.iter().skip(1) {
                if (used as f32) < 0.5 * cap as f32 && used0 + used <= cap0 {
                    if w.merge_battalions(big, id).is_ok() {
                        used0 += used;
                    }
                }
            }
        }
        // --- Fort training towards the wanted army ---
        let fort = w.max_train_level(c);
        if fort > 0 {
            let ch = w.cities[c].econ.ch as usize;
            let want_bats = eco::BATTALIONS[ch.min(4)].max(1) as f32 + if ch >= 2 { p.ai_extra_bats } else { 0.0 };
            // save for the next City Hall level once the population allows it
            let ch_save: [f32; 5] = if ch < 4 && w.cities[c].econ.pop >= 0.9 * eco::CITY_HALL_POP_REQ[ch + 1] { eco::CITY_HALL_COST[ch + 1] } else { [0.0; 5] };
            let homed: Vec<&Battalion> = w.battalions.iter().filter(|b| b.home == c && b.side == side).collect();
            let mut have = [0u32; 3];
            let mut slots_cap = 0u32;
            for b in &homed {
                have[0] += b.count(FigKind::Infantry);
                have[1] += b.count(FigKind::Cavalry);
                have[2] += b.count(FigKind::Artillery);
                slots_cap += b.general.slot_cap(&p);
            }
            let missing_bats = (want_bats - homed.len() as f32).max(0.0);
            let target_slots = slots_cap as f32 + missing_bats * 30.0; // a new general starts small
            let kinds = [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery];
            // Natives field no guns: their artillery share goes to (carbine) cavalry
            let share = if w.side_has_artillery(side) { [24.0 / 36.0, 6.0 / 36.0, 6.0 / 36.0] } else { [24.0 / 36.0, 12.0 / 36.0, 0.0] };
            for k in 0..3 {
                have[k] += w.cities[c].depot.iter().filter(|f| f.kind == kinds[k]).count() as u32;
                have[k] += w.cities[c].train_queue.iter().filter(|o| o.kind == kinds[k]).map(|o| o.n).sum::<u32>();
            }
            let rich = w.available(c)[1] > 1500.0 && w.available(c)[2] > 3000.0;
            let level = if rich { (p.ai_train_level as u8).min(fort).max(1) } else { 1 };
            let per_turn = (p.fort_train_per_level * w.cities[c].fort_level() as f32 * turn_days).ceil() as u32;
            let mut queued = 0;
            for k in 0..3 {
                let want = (target_slots * share[k] / kinds[k].slots() as f32).round() as u32;
                let n = want.saturating_sub(have[k]).min(per_turn.saturating_sub(queued));
                let cost = w.train_cost(side, kinds[k], level);
                // keep a gold reserve: queue only what the treasury covers
                let av = w.available(c);
                let gold = av[2] - p.ai_gold_reserve - ch_save[2];
                let metal = av[1] - ch_save[1];
                let by_gold = if cost[2] > 0.0 { (gold / cost[2]).max(0.0) as u32 } else { n };
                let by_metal = if cost[1] > 0.0 { (metal / cost[1]).max(0.0) as u32 } else { n };
                let affordable = by_gold.min(by_metal);
                let n = n.min(affordable);
                if n > 0 && w.order_training(side, c, kinds[k], level, n).is_ok() {
                    queued += n;
                }
            }
            // --- a general for a new battalion once enough soldiers wait in the depot ---
            let all_full = w.battalions.iter().filter(|b| b.side == side && b.home == c && b.tile == w.cities[c].tile).all(|b| b.slots_used() as f32 >= 0.8 * b.general.slot_cap(&p) as f32);
            if missing_bats >= 1.0 && all_full && w.cities[c].depot.len() as f32 >= p.ai_new_bat_figs {
                let _ = w.promote_general(side, c, None, None);
            }
            // --- Fort training for low-level generals resting in the city (decision N3) ---
            let max_g = w.fort_general_max(c);
            let resting: Vec<UnitId> = w.battalions.iter().filter(|b| b.side == side && b.tile == w.cities[c].tile && b.general.level < max_g && b.general.fort_training.is_none() && (b.hp_frac() < p.ai_depart_hp || b.general.level <= 2)).map(|b| b.id).collect();
            for id in resting {
                let lvl = w.bat(id).map(|b| b.general.level).unwrap_or(7);
                if w.available(c)[2] > w.general_training_cost(lvl)[2] + p.ai_gold_reserve {
                    let _ = w.order_general_training(id);
                }
            }
        }
        // --- Port: motherland export of the largest surplus ---
        let lv = w.usable_port(c) as usize;
        if lv > 0 && w.port_routes(c) < lv && w.sides[side].nation != super::nations::Nation::Natives {
            let s = w.surplus(c, 60.0);
            let mut res: Vec<(f32, usize)> = [0usize, 1, 3, 4].iter().map(|&k| (s[k] * [p.mb_wood, p.mb_metal, 0.0, p.mb_food, p.mb_goods][k], k)).filter(|x| x.0 > 100.0).collect();
            res.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            let types = w.port_capacity(lv as u8).1;
            let cargo: Vec<(usize, f32)> = res.iter().take(types).map(|x| (x.1, 0.0)).collect();
            // buy metal (arms, tools) when short and the treasury allows
            let buy = if w.available(c)[1] < 500.0 && w.available(c)[2] > 2.0 * p.ai_gold_reserve { vec![(1usize, 300.0f32)] } else { vec![] };
            if !cargo.is_empty() || !buy.is_empty() {
                let _ = w.open_route(side, RouteKind::Motherland, c, None, cargo, buy);
            }
        }
        // buy metal (arms, tools, powder) on the motherland routes while short and gold-rich
        let short_metal = w.available(c)[1] < 1000.0 && w.available(c)[2] > 2.0 * p.ai_gold_reserve;
        let mids: Vec<u32> = w.routes.iter().filter(|r| r.from == c && r.kind == RouteKind::Motherland).map(|r| r.id).collect();
        for (n, id) in mids.into_iter().enumerate() {
            if let Some(r) = w.routes.iter_mut().find(|r| r.id == id) {
                r.buy = if short_metal && n == 0 { vec![(1, 1000.0)] } else { vec![] };
            }
        }
        // close export routes that ship nothing
        let idle: Vec<u32> = w.routes.iter().filter(|r| r.from == c && r.kind == RouteKind::Motherland && r.trips >= 2 && r.in_transit.iter().sum::<f32>() < 1.0 && r.gold_due < 1.0).map(|r| r.id).collect();
        for id in idle {
            w.close_route(id);
        }
    }
    // --- roads: connect every city to the capital, one project at a time ---
    if let Some(cap) = w.capital_of(side) {
        if !w.road_projects.iter().any(|r| r.side == side) {
            if let Some(&c) = cities.iter().find(|&&c| c != cap && w.road_distance(cap, c).is_none()) {
                let cost = w.road_estimate(side, cap, c).map(|e| e.0[2]).unwrap_or(f32::INFINITY);
                if w.available(cap)[2] > cost + p.ai_gold_reserve {
                    let _ = w.plan_road(side, cap, c);
                }
            }
        }
        // --- road cargo: the richer city ships gold and food to the poorer ---
        for &c in &cities {
            for &d in &cities {
                if c == d || w.road_distance(c, d).is_none() || w.routes.iter().any(|r| r.kind == RouteKind::RoadCargo && r.from == c && r.to == Some(d)) {
                    continue;
                }
                let (gc, gd) = (w.available(c)[2], w.available(d)[2]);
                if gc > 2.0 * gd + 1000.0 && w.gold_net(c) > w.gold_net(d) {
                    let _ = w.open_route(side, RouteKind::RoadCargo, c, Some(d), vec![(2, 150.0), (3, 0.0)], vec![]);
                }
            }
        }
        // stop road routes that drain the sender
        let drain: Vec<u32> = w.routes.iter().filter(|r| r.kind == RouteKind::RoadCargo && r.side == side && r.to.is_some_and(|d| w.available(r.from)[2] < w.available(d)[2])).map(|r| r.id).collect();
        for id in drain {
            w.close_route(id);
        }
    }
}

/// Settlers: pick the best founding site (resources, coast, away from the enemy), walk there
/// and found; expand with new Settlers while the side has fewer than `ai_max_cities` cities.
pub fn manage_settlers(w: &mut World, side: SideId) {
    let p = w.p.clone();
    let avoid: Vec<Tile> = w.cities.iter().filter(|c| c.side != side).map(|c| c.tile).chain(w.sides[side].intel.ghosts.values().filter(|g| !g.explorer_only).map(|g| g.tile)).collect();
    let own = w.cities.iter().filter(|c| c.side == side).count();
    let ids: Vec<UnitId> = w.settlers.iter().filter(|s| s.side == side).map(|s| s.id).collect();
    for id in ids {
        let Some(s) = w.settler(id).cloned() else { continue };
        if let Some(t) = s.target {
            if w.site_valid(t).is_ok() {
                continue;
            }
        }
        if s.age_turns as f32 >= p.ai_settle_max_turns && w.site_valid(s.tile).is_ok() {
            let _ = w.found_city(id, None);
            continue;
        }
        let radius = if own == 0 { 6 } else { 12 };
        match w.best_site(s.tile, radius, &avoid) {
            Some(t) if t == s.tile => {
                let _ = w.found_city(id, None);
            }
            Some(t) => {
                let _ = w.order_settler(id, t, true);
            }
            None => {}
        }
        if let Some(x) = w.settlers.iter_mut().find(|x| x.id == id) {
            x.age_turns += 1;
        }
    }
    // expansion
    if own > 0 && (own as f32) < p.ai_max_cities && !w.settlers.iter().any(|s| s.side == side) {
        let cities: Vec<usize> = w.cities.iter().filter(|c| c.side == side).map(|c| c.id).collect();
        for c in cities {
            if w.available(c)[2] > p.settler_gold + p.ai_gold_reserve && w.build_settler(c).is_ok() {
                break;
            }
        }
    }
}

pub fn plan(w: &mut World, side: SideId) {
    let p = w.p.clone();
    manage_settlers(w, side);
    manage_cities(w, side);
    // generals spend their XP
    let bats: Vec<UnitId> = w.battalions.iter().filter(|b| b.side == side).map(|b| b.id).collect();
    for id in bats {
        w.auto_upgrade_general(id);
    }
    // recruit explorers up to the wanted count
    let per_bat = w.sides[side].embed_override.unwrap_or(p.ai_explorers_per_bat as u32);
    for c in 0..w.cities.len() {
        if w.cities[c].side != side {
            continue;
        }
        for _ in 0..4 {
            let bats = w.battalions.iter().filter(|b| b.home == c && b.side == side).count() as u32;
            let want = bats * per_bat + p.ai_lone_explorers as u32;
            let have = w.cities[c].explorers + w.battalions.iter().filter(|b| b.home == c && b.side == side).map(|b| b.explorers).sum::<u32>() + w.explorers.iter().filter(|e| e.home == c && e.side == side).map(|e| e.n).sum::<u32>();
            if have >= want || !w.recruit_explorer(c) {
                break;
            }
        }
    }
    let enemy_cities: Vec<Tile> = w.cities.iter().filter(|c| c.side != side).map(|c| c.tile).collect();
    let today = w.day;
    let ghosts: Vec<(UnitId, Tile, f32, bool)> = w.sides[side].intel.ghosts.values().filter(|g| today.saturating_sub(g.day) <= 2).map(|g| (g.unit, g.tile, (g.strength.0 + g.strength.1) / 2.0, g.explorer_only)).collect();
    let mut ids: Vec<UnitId> = w.battalions.iter().filter(|b| b.side == side).map(|b| b.id).collect();
    ids.sort();
    // a garrison stays home (a lone battalion too: no rush that leaves the capital empty)
    let keep_home = if ids.len() as f32 > p.ai_min_battalions || (w.day as f32) < p.ai_settle_guard_days { ids.len().min(p.ai_min_battalions as usize) } else { 0 };
    let cap = w.capital_of(side);
    let homeless = !w.cities.iter().any(|c| c.side == side);
    let escort: Option<Tile> = w.settlers.iter().filter(|s| s.side == side).map(|s| s.target.unwrap_or(s.tile)).next();
    for (n, id) in ids.iter().enumerate() {
        let Some(b) = w.bat(*id).cloned() else { continue };
        if b.general.fort_training.is_some() {
            continue; // stays in the Fort this turn (decision N3)
        }
        if homeless {
            // no city yet: escort the Settler to its site
            if let Some(t) = escort {
                let o = if b.tile == t { Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Heavy) } else { Order::new(OrderKind::Move { path: vec![t] }, Stance::Engage, RetreatAt::Heavy) };
                if let Some(bm) = w.bat_mut(*id) {
                    if bm.order.kind != o.kind {
                        bm.route.clear();
                    }
                    bm.order = o;
                }
                continue;
            }
        }
        let in_city = w.friendly_city_at(side, b.tile);
        // embedded explorers: top up from the city pool, keep one lone screen group
        if in_city.is_some() {
            if b.explorers < per_bat {
                w.embed_from_city(*id, per_bat - b.explorers);
            } else if b.explorers > per_bat {
                // surplus goes back to the pool
                if let (Some(c), Some(bm)) = (in_city, w.bat_mut(*id)) {
                    let extra = bm.explorers - per_bat;
                    bm.explorers -= extra;
                    w.cities[c].explorers += extra;
                }
            }
        }
        let order = if n < keep_home && cap.is_some() {
            let c = cap.unwrap_or(0);
            if b.tile == w.cities[c].tile {
                Order::new(OrderKind::Hold, Stance::Hold, RetreatAt::Never)
            } else {
                Order::new(OrderKind::Garrison { city: c }, Stance::Hold, RetreatAt::Heavy)
            }
        } else {
            let home = w.nearest_friendly_city(side, b.tile);
            let home_tile = home.map(|c| w.cities[c].tile);
            let cap = b.general.slot_cap(&p) as f32;
            let figs_ok = b.slots_used() as f32 >= p.ai_depart_figs * cap;
            let weak = b.hp_frac() < 0.5 || (b.slots_used() as f32) < 0.35 * cap;
            let fd = food_days(&b, &p);
            let back = home_tile.map(|t| path_days(w, b.tile, t)).unwrap_or(0.0);
            if let Some(c) = in_city {
                if b.hp_frac() < p.ai_depart_hp || !figs_ok {
                    // replacements are raised only in the home city: go there if elsewhere
                    let home_ok = w.cities.get(b.home).is_some_and(|h| h.side == side);
                    if !figs_ok && c != b.home && home_ok {
                        Order::new(OrderKind::Garrison { city: b.home }, Stance::Avoid, RetreatAt::Light)
                    } else {
                        Order::new(OrderKind::Hold, Stance::Hold, RetreatAt::Moderate)
                    }
                } else {
                    attack_order(w, &b, &enemy_cities, &ghosts, &p)
                }
            } else if b.mobilised && (weak || fd <= back + p.ai_supply_margin) {
                match home_tile {
                    Some(t) => Order::new(OrderKind::Retreat { to: t }, Stance::Avoid, RetreatAt::Light),
                    None => attack_order(w, &b, &enemy_cities, &ghosts, &p),
                }
            } else {
                attack_order(w, &b, &enemy_cities, &ghosts, &p)
            }
        };
        if let Some(bm) = w.bat_mut(*id) {
            if bm.order.kind != order.kind || bm.order.stance != order.stance {
                bm.route.clear();
            }
            bm.order = order;
        }
    }
    // lone explorer screen
    let lone: u32 = w.explorers.iter().filter(|e| e.side == side).map(|e| e.n).sum();
    if lone < p.ai_lone_explorers as u32 {
        if let Some(c) = cap {
            if w.cities[c].explorers > 0 {
                w.cities[c].explorers -= 1;
                let t = w.cities[c].tile;
                let target = enemy_cities.iter().min_by_key(|e| cheb(**e, t)).copied().unwrap_or(t);
                let center = ((t.0 + target.0) / 2, (t.1 + target.1) / 2);
                w.add_explorers(side, c, t, 1, Order::new(OrderKind::Explore { center, radius: 6 }, Stance::Avoid, RetreatAt::Never));
            }
        }
    }
    let ids: Vec<UnitId> = w.explorers.iter().filter(|e| e.side == side).map(|e| e.id).collect();
    for id in ids {
        let (food_low, home) = {
            let e = w.explorers.iter().find(|e| e.id == id).cloned();
            match e {
                Some(e) => (e.food < (p.food_per_explorer * e.n as f32 * 3.0) as i32 && !w.map.at(e.tile).forage(), w.nearest_friendly_city(side, e.tile)),
                None => continue,
            }
        };
        if food_low {
            if let (Some(h), Some(e)) = (home, w.explorers.iter_mut().find(|e| e.id == id)) {
                let t = w.cities[h].tile;
                e.order = Order::new(OrderKind::Retreat { to: t }, Stance::Avoid, RetreatAt::Never);
            }
        }
    }
}

/// Player auto-planner: fills one planning phase for `side` without touching battalion orders.
/// Gunpowder first (Powder Mill where there is a Fort; it unlocks artillery), then the city
/// governor's build/upgrade choices as planned builds, then Fort training, promotions, Port and
/// road trade (`manage_cities`), settlers, and general upgrades. Returns a summary line per city
/// plus totals. Everything happens now, in the planning phase, so the player can still change it.
pub fn auto_plan_player(w: &mut World, side: SideId) -> Vec<String> {
    use super::economy::PlanStep;
    let mut out = vec![];
    let cities: Vec<usize> = w.cities.iter().filter(|c| c.side == side).map(|c| c.id).collect();
    for &c in &cities {
        let mut planned: Vec<String> = vec![];
        let mut try_plan = |w: &mut World, a: BuildAction, what: String| {
            if w.plan_build(side, c, a).is_ok() {
                planned.push(what);
            }
        };
        // --- gunpowder: a Powder Mill beside every Fort (artillery needs it), upgraded with the City Hall
        let (has_fort, has_mill, low_mill) = {
            let e = &w.cities[c].econ;
            let has = |k: BuildingKind| e.buildings.iter().any(|b| b.0 == k);
            let low = e.buildings.iter().enumerate().filter(|(_, b)| b.0 == BuildingKind::PowderMill && eco::can_upgrade(b.0, b.1, e.ch)).min_by_key(|(_, b)| b.1).map(|(i, b)| (i, b.1));
            (has(BuildingKind::Fort), has(BuildingKind::PowderMill), low)
        };
        let mill_pending = w.builds.iter().any(|b| b.city == c && matches!(b.action, BuildAction::Build(BuildingKind::PowderMill)));
        // while saving for the next City Hall, gunpowder waits
        let saving_for_hall = {
            let e = &w.cities[c].econ;
            (e.ch as usize) < eco::MAX_LEVEL as usize
                && e.pop >= eco::CITY_HALL_POP_REQ[e.ch as usize + 1]
                && !w.builds.iter().any(|b| b.city == c && b.action == BuildAction::CityHall)
        };
        if has_fort && w.side_has_artillery(side) && !mill_pending && !saving_for_hall {
            match (has_mill, low_mill) {
                (false, _) => try_plan(w, BuildAction::Build(BuildingKind::PowderMill), "powder mill (gunpowder)".into()),
                (true, Some((i, lv))) if !w.builds.iter().any(|b| b.city == c && b.action == BuildAction::Upgrade(i)) => try_plan(w, BuildAction::Upgrade(i), format!("powder mill -> L{}", lv + 1)),
                _ => {}
            }
        }
        // --- an army needs a Fort (the governor's level-1 city has none): build it first,
        // or keep its cost aside so the stock grows toward it
        let fort_pending = w.builds.iter().any(|b| b.city == c && matches!(b.action, BuildAction::Build(BuildingKind::Fort)));
        let mut budget = w.available(c);
        if !has_fort && !fort_pending {
            let before = w.builds.len();
            try_plan(w, BuildAction::Build(BuildingKind::Fort), "fort (soldiers)".into());
            if w.builds.len() == before {
                let fc = eco::cost_to_level(BuildingKind::Fort, 1);
                for i in 0..5 {
                    budget[i] = (budget[i] - fc[i]).max(0.0);
                }
            }
        }
        // --- a coastal city's next priority is a Port: motherland trade is the way to get
        // metal and goods that the colony cannot produce fast enough
        let port_pending = w.builds.iter().any(|b| b.city == c && matches!(b.action, BuildAction::Build(BuildingKind::Port)));
        let has_port = w.cities[c].econ.buildings.iter().any(|b| b.0 == BuildingKind::Port);
        if (has_fort || fort_pending) && w.coastal(c) && !has_port && !port_pending && w.sides[side].nation != super::nations::Nation::Natives {
            let before = w.builds.len();
            try_plan(w, BuildAction::Build(BuildingKind::Port), "port (motherland trade)".into());
            if w.builds.len() == before {
                let pc = eco::cost_to_level(BuildingKind::Port, 1);
                for i in 0..5 {
                    budget[i] = (budget[i] - pc[i]).max(0.0);
                }
            }
        }
        // --- City Hall: once the population qualifies it comes before everything else
        // (bigger city area, more battalions); save its cost until it is affordable
        let (ch_now, ch_ready) = {
            let e = &w.cities[c].econ;
            (e.ch, (e.ch as usize) < eco::MAX_LEVEL as usize && e.pop >= eco::CITY_HALL_POP_REQ[e.ch as usize + 1])
        };
        let ch_pending = w.builds.iter().any(|b| b.city == c && b.action == BuildAction::CityHall);
        if ch_ready && !ch_pending && has_fort {
            let before = w.builds.len();
            try_plan(w, BuildAction::CityHall, format!("City Hall -> L{}", ch_now + 1));
            if w.builds.len() == before {
                let cc = eco::CITY_HALL_COST[ch_now as usize + 1];
                for i in 0..5 {
                    budget[i] = (budget[i] - cc[i]).max(0.0);
                }
            }
        }
        budget = {
            let av = w.available(c);
            [0, 1, 2, 3, 4].map(|i| budget[i].min(av[i]))
        };
        // --- the governor's choices for this turn, within what is still available
        let econ = w.cities[c].econ.clone();
        for step in econ.plan_turn(budget, 6) {
            let (a, what) = match step {
                PlanStep::Build(k) => (BuildAction::Build(k), k.key().replace('_', " ")),
                PlanStep::Upgrade(i) => {
                    let (k, lv) = econ.buildings[i];
                    if w.builds.iter().any(|b| b.city == c && b.action == BuildAction::Upgrade(i)) {
                        continue;
                    }
                    (BuildAction::Upgrade(i), format!("{} -> L{}", k.key().replace('_', " "), lv + 1))
                }
                PlanStep::CityHall => (BuildAction::CityHall, format!("City Hall -> L{}", econ.ch + 1)),
            };
            try_plan(w, a, what);
        }
        // --- extra producers: a resource whose daily income is near zero gets another producer
        // when workers are idle even after this turn's planned buildings are staffed (the
        // governor only builds up to its standard count). Food only when the granary is low.
        {
            let l = w.cities[c].econ.ledger(false);
            let planned_workers: f32 = w.builds.iter().filter(|b| b.city == c).map(|b| match b.action {
                BuildAction::Build(k) => eco::workers_needed(k, 1) as f32,
                _ => 0.0,
            }).sum();
            let mut idle = l.workforce - l.workers_needed - planned_workers;
            let food_low = w.available(c)[3] < 1000.0;
            let producers = [(BuildingKind::Mill, 0usize, 5.0f32), (BuildingKind::MetalMine, 1, 3.0), (BuildingKind::Commerce, 4, 3.0), (BuildingKind::Farm, 3, if food_low { 5.0 } else { f32::MIN })];
            for (k, r, min_net) in producers {
                let pending = w.builds.iter().any(|b| b.city == c && b.action == BuildAction::Build(k));
                if l.net[r] < min_net && !pending && idle >= eco::workers_needed(k, 1) as f32 {
                    let before = w.builds.len();
                    try_plan(w, BuildAction::Build(k), format!("{} (more {})", k.key().replace('_', " "), RES_NAME[r]));
                    if w.builds.len() > before {
                        idle -= eco::workers_needed(k, 1) as f32;
                    }
                }
            }
        }
        let name = w.cities[c].name.clone();
        out.push(if planned.is_empty() { format!("{name}: no affordable build (saving up)") } else { format!("{name}: {}", planned.join(", ")) });
    }
    // --- army, trade and roads (same rules as the AI governor)
    let queue = |w: &World| -> u32 { w.cities.iter().filter(|c| c.side == side).map(|c| c.train_queue.iter().map(|o| o.n).sum::<u32>()).sum() };
    let (q0, r0, b0) = (queue(w), w.routes.iter().filter(|r| r.side == side).count(), w.battalions.iter().filter(|b| b.side == side).count());
    manage_cities(w, side);
    let (q1, r1, b1) = (queue(w), w.routes.iter().filter(|r| r.side == side).count(), w.battalions.iter().filter(|b| b.side == side).count());
    if q1 > q0 {
        out.push(format!("Fort: {} soldiers queued for training", q1 - q0));
    }
    if b1 > b0 {
        out.push(format!("{} general(s) promoted: new battalion", b1 - b0));
    }
    if r1 != r0 {
        out.push(format!("Trade routes: {r0} -> {r1}"));
    }
    out.extend(motherland_purchases(w, side));
    // --- settlers and generals
    let s0: Vec<_> = w.settlers.iter().filter(|s| s.side == side).map(|s| (s.id, s.target)).collect();
    let c0 = cities.len();
    manage_settlers(w, side);
    let c1 = w.cities.iter().filter(|c| c.side == side).count();
    if c1 > c0 {
        out.push(format!("Settler founded {} new city", c1 - c0));
    } else if w.settlers.iter().filter(|s| s.side == side).map(|s| (s.id, s.target)).collect::<Vec<_>>() != s0 {
        out.push("Settler ordered to a new site".into());
    }
    let bats: Vec<UnitId> = w.battalions.iter().filter(|b| b.side == side).map(|b| b.id).collect();
    for id in bats {
        w.auto_upgrade_general(id);
    }
    out
}

/// Wanted stock of metal and goods per city: enough for a Powder Mill / Port / training.
const WANT_METAL: f32 = 1000.0;
const WANT_GOODS: f32 = 600.0;
const WANT_WOOD: f32 = 1000.0;
/// Gold the auto-planner never spends on purchases.
const PLAYER_GOLD_RESERVE: f32 = 500.0;
const RES_NAME: [&str; 5] = ["wood", "metal", "gold", "food", "goods"];

/// Buy the scarcest of metal and goods from the motherland on each city's Port route (opening
/// one if a slot is free), keeping a gold reserve. One resource type per route at Port L1.
fn motherland_purchases(w: &mut World, side: SideId) -> Vec<String> {
    let mut out = vec![];
    if w.sides[side].nation == super::nations::Nation::Natives {
        return out;
    }
    // the AI's war-chest reserve is too cautious for a young colony: keep at most 500 gold back
    let (reserve, price_w, price_m, price_g) = (w.p.ai_gold_reserve.min(PLAYER_GOLD_RESERVE), w.p.ms_wood, w.p.ms_metal, w.p.ms_goods);
    let cities: Vec<usize> = w.cities.iter().filter(|c| c.side == side).map(|c| c.id).collect();
    for c in cities {
        if w.usable_port(c) == 0 {
            continue;
        }
        let av = w.available(c);
        // with gunpowder in hand, buy less metal so gold builds up for Fort training
        let has_mill = w.cities[c].econ.buildings.iter().any(|b| b.0 == BuildingKind::PowderMill);
        let want_metal = if has_mill { WANT_METAL * 0.5 } else { WANT_METAL };
        // wood: enough for the next City Hall once the population is there, else a building buffer
        let e = &w.cities[c].econ;
        let ch = e.ch as usize;
        let want_wood = if ch < eco::MAX_LEVEL as usize && e.pop >= 0.9 * eco::CITY_HALL_POP_REQ[ch + 1] { eco::CITY_HALL_COST[ch + 1][0].max(WANT_WOOD) } else { WANT_WOOD };
        // the largest shortfall relative to its target picks what to buy this turn
        let need = [(0usize, want_wood, av[0], price_w), (1usize, want_metal, av[1], price_m), (4usize, WANT_GOODS, av[4], price_g)];
        let Some(&(k, short, price)) = need
            .iter()
            .map(|&(k, want, have, price)| (k, want - have, price, (want - have) / want))
            .filter(|x| x.1 > 50.0)
            .max_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(k, s, p, _)| (k, s, p))
            .as_ref()
        else {
            continue;
        };
        // a City Hall upgrade due and not yet planned keeps its gold aside too
        let hall_gold = if ch < eco::MAX_LEVEL as usize && e.pop >= eco::CITY_HALL_POP_REQ[ch + 1] && !w.builds.iter().any(|b| b.city == c && b.action == BuildAction::CityHall) { eco::CITY_HALL_COST[ch + 1][2] } else { 0.0 };
        let spend = (av[2] - reserve.max(hall_gold)).max(0.0);
        let n = (short.min(500.0)).min(spend / price).floor();
        if n < 50.0 {
            out.push(format!("{}: {} short, but gold is below the reserve", w.cities[c].name, RES_NAME[k]));
            continue;
        }
        let what = RES_NAME[k];
        let existing = w.routes.iter().position(|r| r.from == c && r.kind == RouteKind::Motherland);
        let ok = match existing {
            Some(i) => {
                w.routes[i].buy = vec![(k, n)];
                true
            }
            None => w.open_route(side, RouteKind::Motherland, c, None, vec![], vec![(k, n)]).is_ok(),
        };
        if ok {
            out.push(format!("{}: buying {n:.0} {what} from the motherland (~{:.0} gold per trip)", w.cities[c].name, n * price));
        }
    }
    out
}

fn attack_order(w: &World, b: &Battalion, enemy_cities: &[Tile], ghosts: &[(UnitId, Tile, f32, bool)], p: &super::params::EngineParams) -> Order {
    let own = b.tooth() as f32 * b.hp_frac().max(0.3);
    // nearby known enemy battalions
    let threat = ghosts.iter().filter(|g| !g.3 && cheb(g.1, b.tile) <= 10).min_by_key(|g| (cheb(g.1, b.tile), g.0));
    if let Some(&(tid, _, est, _)) = threat {
        if own >= p.ai_engage_ratio * est && !b.out_of_powder(p) {
            return Order::new(OrderKind::Intercept { target: tid, max_days: 10 }, Stance::Engage, RetreatAt::Moderate);
        }
        if own < p.ai_avoid_ratio * est {
            let target = nearest(w, b.tile, enemy_cities);
            return match target {
                Some(t) => Order::new(OrderKind::Move { path: vec![t] }, Stance::Avoid, RetreatAt::Light),
                None => Order::new(OrderKind::Hold, Stance::Avoid, RetreatAt::Light),
            };
        }
    }
    match nearest(w, b.tile, enemy_cities) {
        Some(t) => Order::new(OrderKind::Move { path: vec![t] }, Stance::Engage, RetreatAt::Moderate),
        None => Order::new(OrderKind::Hold, Stance::Engage, RetreatAt::Moderate),
    }
}

fn nearest(w: &World, from: Tile, targets: &[Tile]) -> Option<Tile> {
    targets.iter().map(|t| (path_days(w, from, *t), *t)).filter(|x| x.0.is_finite()).min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1))).map(|x| x.1)
}
