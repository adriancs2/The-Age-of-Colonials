//! Closed-form logistics formulas from docs/LOGISTICS.md and the per-tick eat rules.

use super::params::EngineParams;
use super::units::*;

/// Integer square root.
pub fn isqrt(n: u32) -> u32 {
    let mut r = (n as f64).sqrt() as u32;
    while r * r > n {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r
}

/// Detection radius with E embedded explorers: min(max, base + floor(k*sqrt(E))).
pub fn detection_radius(e: u32, p: &EngineParams) -> i32 {
    let k = p.explorer_radius_k;
    // floor(k*sqrt(E)) = isqrt(k^2 * E) for integer k (exact, integer only)
    let term = if k.fract() == 0.0 { isqrt((k * k) as u32 * e) as f32 } else { (k * (e as f32).sqrt()).floor() };
    (p.explorer_radius_base + term).min(p.radius_max) as i32
}

/// Tooth demand of a standard battalion per tick (R).
pub fn tooth_demand(inf: u32, cav: u32, art: u32, gen: u32, marching: bool, p: &EngineParams) -> f32 {
    let (c, a) = if marching { (p.food_per_cav_march, p.food_per_art_march) } else { (p.food_per_cav_camp, p.food_per_art_camp) };
    (inf + gen) as f32 * p.food_per_soldier + cav as f32 * c + art as f32 * a
}

/// days(T) = C_f*T / (r_s*S + r_t*T), haversack excluded, floored (LOGISTICS.md 3.1).
pub fn range_days(tail: u32, marching: bool, p: &EngineParams) -> u32 {
    let rs = tooth_demand(24, 3, 3, 1, marching, p);
    let rt = if marching { p.food_per_tail_march } else { p.food_per_tail_camp };
    let num = p.tail_food_share * tail as f32;
    (num / (rs + rt * tail as f32) + 1e-4).floor() as u32
}

/// Powder reserve carried by T tail figures (C).
pub fn powder_reserve(tail: u32, p: &EngineParams) -> i32 {
    ((p.tail_capacity - p.tail_food_share) * p.charges_per_cargo) as i32 * tail as i32
}

/// R demand of a battalion for one tick (wagon-fed part: tooth + tail + embedded explorers).
pub fn battalion_demand(b: &Battalion, marching: bool, p: &EngineParams) -> i32 {
    let tooth: f32 = b.figures.iter().map(|f| daily_ration(f.kind, marching, p)).sum();
    let tail = b.tail as f32 * if marching { p.food_per_tail_march } else { p.food_per_tail_camp };
    let ex = b.explorers as f32 * p.food_per_explorer;
    (tooth + tail + ex).round() as i32
}

/// Outcome of one eat step.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct EatResult {
    pub starving: bool,
    pub hp_lost: i32,
    pub deserted_tail: u32,
    pub deserted_tooth: u32,
}

/// Eat for one tick in the field: wagons, then haversacks, then starvation rules.
pub fn eat(b: &mut Battalion, marching: bool, p: &EngineParams) -> EatResult {
    let total = battalion_demand(b, marching, p);
    let tooth_need: i32 = b.figures.iter().map(|f| daily_ration(f.kind, marching, p)).sum::<f32>().round() as i32;
    let take = total.min(b.food);
    b.food -= take;
    // haversacks feed the tooth only; the tail and explorers simply go short meanwhile
    let mut need = (total - take).min(tooth_need);
    if need > 0 {
        // haversacks: each tooth figure eats its own ration from its own haversack
        let mut i = 0;
        let mut guard = 0;
        while need > 0 && guard < 10_000 {
            guard += 1;
            if b.figures.iter().all(|f| f.haversack <= 0) {
                break;
            }
            let n = b.figures.len();
            let f = &mut b.figures[i % n];
            if f.haversack > 0 {
                f.haversack -= 1;
                need -= 1;
            }
            i += 1;
        }
    }
    let mut r = EatResult::default();
    if need <= 0 {
        b.starve = 0;
        return r;
    }
    r.starving = true;
    b.starve += 1;
    b.stats.starving_days += 1;
    let interval = p.starve_hp_interval.max(1.0) as u32;
    if b.starve % interval == 0 {
        for f in b.figures.iter_mut() {
            if f.hp > 1 {
                f.hp -= 1;
                r.hp_lost += 1;
            }
        }
    }
    if b.starve >= p.desert_after as u32 {
        let total = b.figures.len() as u32 + b.tail;
        let mut n = total.div_ceil(10);
        while n > 0 && b.tail > 0 {
            // a deserting tail figure takes its share of the cargo
            let share = b.food / b.tail as i32;
            let pshare = b.powder / b.tail as i32;
            b.food -= share;
            b.powder -= pshare;
            b.tail -= 1;
            r.deserted_tail += 1;
            n -= 1;
        }
        while n > 0 && !b.figures.is_empty() {
            // lowest HP first, never the general while others remain
            let idx = (0..b.figures.len())
                .filter(|&i| b.figures[i].kind != FigKind::General || b.figures.len() == 1)
                .min_by_key(|&i| (b.figures[i].hp, i))
                .unwrap_or(0);
            b.figures.remove(idx);
            r.deserted_tooth += 1;
            n -= 1;
        }
        b.stats.deserted += r.deserted_tail + r.deserted_tooth;
    }
    r
}

/// Refill pouches and limbers from the wagon reserve.
pub fn refill(b: &mut Battalion, p: &EngineParams) {
    for f in b.figures.iter_mut() {
        let cap = Battalion::first_line_cap(f, p);
        let want = (cap - f.ammo).max(0).min(b.powder);
        f.ammo += want;
        b.powder -= want;
    }
}

/// HP a figure with `max_hp` heals per tick in a friendly city (decision 9: a fraction of max HP,
/// min 1, so a badly wounded figure of any type is back in about a week).
pub fn heal_amount(max_hp: i32, fort_level: u8, p: &EngineParams) -> i32 {
    let frac = p.heal_frac + if fort_level as f32 >= p.heal_fort_level { p.heal_fort_frac } else { 0.0 };
    ((max_hp as f32 * frac - 1e-4).ceil() as i32).max(1)
}

/// LOGISTICS.md 7.2: food and gold per tick of a mobilised standard battalion (T, E),
/// field model. Returns (food per tick, gold per tick). Decision N1/N4: no gold upkeep, so
/// the gold part is always 0; war costs food (and the production lost to drafted men).
pub fn field_cost_per_battalion(tail: u32, explorers: u32, p: &EngineParams) -> (f32, f32) {
    let r = tooth_demand(24, 3, 3, 1, true, p) + tail as f32 * p.food_per_tail_march + explorers as f32 * p.food_per_explorer;
    (r * p.ration_food, 0.0)
}

/// Combat penalties of a battalion unfed for `days` consecutive days (decision N4):
/// (offense penalty, accuracy % penalty, leadership multiplier). Day 0 = fed, no penalty.
/// Accuracy -`unfed_acc_per_day` per day (cap `unfed_acc_max`), offense -1 from day
/// `unfed_off_day` and -2 from twice that, leadership `unfed_lead_first` on day 1 then
/// -`unfed_lead_per_day` per day down to `unfed_lead_min`.
pub fn unfed_penalty(days: u32, p: &EngineParams) -> (i32, f32, f32) {
    if days == 0 {
        return (0, 0.0, 1.0);
    }
    let d = days as f32;
    let acc = (p.unfed_acc_per_day * d).min(p.unfed_acc_max);
    let off = if p.unfed_off_day <= 0.0 { 0 } else { (d / p.unfed_off_day).floor().min(2.0) as i32 };
    let lead = (p.unfed_lead_first - p.unfed_lead_per_day * (d - 1.0)).max(p.unfed_lead_min);
    (off, acc, lead)
}

/// A copy of the parameters with every field ration scaled by `m` (nation food modifier).
pub fn scaled_rations(p: &EngineParams, m: f32) -> EngineParams {
    let mut q = p.clone();
    for v in [&mut q.food_per_soldier, &mut q.food_per_cav_camp, &mut q.food_per_cav_march, &mut q.food_per_art_camp, &mut q.food_per_art_march, &mut q.food_per_tail_camp, &mut q.food_per_tail_march, &mut q.food_per_explorer] {
        *v *= m;
    }
    q
}
