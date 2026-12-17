# The Age of Colonials: Economy Design (v2, anchored)

Reference implementation: `src/economy.rs` (pure Rust, const tables, `cargo test economy -- --nocapture` prints every table below).
Cost and stock vectors are written `[wood, metal, gold, food, goods]`. 1 tick = 1 game day.

## 0. The anchor

The reference standard is a **Level 4 city of 20,000 people with 4 standard battalions in peacetime equilibrium**: every resource's net per tick is ≥ 0 and close to 0, after civilian consumption, building upkeep and army upkeep, with drafted men out of the workforce. All rates below were tuned against this state. The 20,000 figure is a reference, not a cap.

**Designer decision N1 (2026-12): food-only survival.** There is no civilian tax and no gold upkeep of any kind (population, soldiers, generals, tail, explorers, ships, buildings). People and soldiers live on **food** only. Gold comes only from gold mines and trade, and is spent only on producing things: construction and upgrades, Fort training, promotions and general training, roads, ships, wagons and trade purchases. Gold is therefore an investment surplus: the standard set keeps a gold surplus of `GOLD_INVEST_PER_POP = 0.005` gold per person per tick (the old tax rate, now as a building budget) instead of a balance near 0.

Levels run L1 to L4 only, for the City Hall and every building. No building may exceed the City Hall level.

## 1. Master formula

```
output/tick = BASE_RATE[res] × LEVEL_MULT[level] × land_mod × staffing × (1 + research)
```

| Term | Value |
|---|---|
| `BASE_RATE` | wood 10, metal 5, gold 5, food 10, goods 5 |
| `LEVEL_MULT` | L1 1.0, L2 1.8, L3 3.0, L4 4.6 (the user's 1/10/50/200 is rejected, see §9) |
| `land_mod` | §8. The anchor assumes **1.3 typical** (own tile on source + 1 matching neighbour). Commerce always 1.0. |
| `staffing` | workers fill buildings in `STAFF_PRIORITY` order (Farm, Mill, Metal, Gold, Commerce, Fort, Powder Mill, War College, Port, Tavern, Culture). A building left short runs at assigned/needed. |

Output of one L4 producer at land 1.3: Farm 59.8 food, Mill 59.8 wood, Metal mine 29.9, Gold mine 29.9, Commerce 23.0 goods.

## 2. People

| Rule | Value |
|---|---|
| Housing capacity per tile | L1 100, L2 250, L3 500, L4 1,000 |
| Workforce | 60% of civilians (civilians = pop − drafted) |
| Civilian consumption per person per tick | wood 0.010 (fuel), metal 0.002 (tools), food 0.011, goods 0.004 |
| Tax | none (decision N1; `tax_per_civilian = 0` stays editable) |
| Migration per tick | `(2 + 0.003 × pop) × (1 + 0.25 × Σ culture levels)`, capped by free housing |
| Starvation | −0.2% pop per tick while the granary is empty (slow decline), no growth |

**Food shortage (decision N1).** A tick is short when the granary cannot cover the day's food. Every `DEGRADE_DAYS = 10` ticks of continuous shortage one more production sector stops (no output, its workers idle, upkeep still due), in this order:

| Stage | Sector stopped |
|---|---|
| 1 | luxury: Cultural buildings, Tavern |
| 2 | Commerce |
| 3 | Gold mines |
| 4 | Metal mines |
| 5 | Mills |
| never | Farms (the last line) and military buildings (war effort first) |

When food is back in the granary, the last stopped sector restarts after `RECOVER_DAYS = 5` ticks, then the next one, and so on. Population declines slowly while short and grows again (migration) once fed. `SimCity::degraded`, `short_days`, `ledger_degraded()`.

Workers per building = `workers_per_level × WORKER_MULT[level]`, with `WORKER_MULT = [0.8, 1.3, 2.0, 4.0]`:

| Building | L1 | L2 | L3 | L4 |
|---|---|---|---|---|
| Producers (Farm, Mill, Mines, Commerce), base 100 | 80 | 130 | 200 | 400 |
| Fort, Powder Mill, War College, Port, Culture, base 50 | 40 | 65 | 100 | 200 |
| Tavern, base 25 | 20 | 33 | 50 | 100 |
| Housing, City Hall | 0 | 0 | 0 | 0 |

Staffing grows faster than output (×4.0 vs ×4.6 from L1 to L4), so bigger cities really do employ their bigger population.

## 3. Buildings: cost, upkeep, footprint

Upgrade cost to level L = build cost × `[1, 2.5, 6, 13]`. Upkeep is per level per tick.

| Building | Build cost | Upkeep / level | Footprint |
|---|---|---|---|
| City Hall | free (first) | wood 1, metal 0.2 | 4 (2×2) |
| Housing | [300,0,0,0,0] | wood 0.5 | 1 |
| Farm / Mill / Metal / Gold / Commerce | Farm [250,0,0,0,0], Mill [200,50,0,0,0], Metal [400,0,100,0,0], Gold [400,200,0,0,0], Commerce [400,200,200,0,0] | wood 0.5, metal 0.1 | 1 |
| Fort | [800,600,400,400,0] | wood 0.5, metal 0.3 | 4 (2×2, barracks + yard) |
| Powder Mill | [600,600,400,0,200] | same as Fort | 1 |
| War College | [800,400,600,0,400] | same as Fort | 1 |
| Port | [1000,400,300,0,200] | same as Fort | 2 (quay) |
| Tavern | [400,100,200,200,100] | wood 0.5, food 0.5 | 1 |
| Cultural building | [600,100,300,0,400] | wood 0.5, goods 2 | 1 |

(Decision N1 removed the gold column of the upkeep: 1.4 per producer level, 3 per military level, 1 per Tavern / Culture level.)

Capacities: Fort 20 figures per level. Port 2 ships per level. Tavern 1 explorer per level. Research level ≤ War College (offence/defence, +5% each) or Powder Mill level (artillery range 4 + 1 per level). Research cost per level (gold, goods): (500,250), (1500,750), (4000,2000), (10000,5000).

## 4. Army

- 1 figure = **10 people** drafted. They leave the workforce (lost production is the real cost of an army) and the army upkeep feeds them. No wages (decision N1).
- **Standard battalion** (my choice): 1 general + 24 infantry + 3 cavalry + 3 artillery = **36 slots, 31 figures, 310 men**. Cavalry and artillery take 2 slots each.
- Slot cap = 36 + 6 × general level (0–4), so the maximum is 60.
- Generals are promoted from an infantry figure.
- 4 battalions = 124 figures = **1,240 men**.

| Unit | Recruit (+10 people) | Peace upkeep / tick | Needs |
|---|---|---|---|
| Infantry | metal 20, gold 30 | food 0.15 | Fort |
| Cavalry | metal 30, gold 80, food 40 (horses) | food 0.35 (fodder) | Fort |
| Artillery | wood 50, metal 150, gold 60, goods 20 | food 0.20, metal 0.3 (shot) | Fort + Powder Mill |
| General | promote 1 infantry + gold 300, goods 100 | food 0.2 | Fort |
| Explorer | gold 100, food 50, goods 30 | food 0.05 | Tavern |
| Warship / Cargo ship | [1500,600,600,0,200] / [1000,200,200,0,100] | wood 0.5, metal 0.2 / wood 0.3 | Port |

| Per battalion | Wood | Metal | Gold | Food | Goods |
|---|---|---|---|---|---|
| Recruit cost | 150 | 1,040 | 1,470 | 120 | 160 |
| Peace upkeep / tick | 0 | 0.9 | 0 | 5.45 | 0 |
| War upkeep / tick (×2) | 0 | 1.8 | 0 | 10.9 | 0 |

An army costs gold only when it is raised (1,470 per battalion); afterwards it costs food and the 310 workers it removes from the city.

## 5. The standard building set (solved by `standard_city(level)`)

Fixed parts: Housing = target pop ÷ housing capacity, which is 20 tiles at every level. Forts = ceil(figures ÷ (20 × level)), minimum 1. Powder Mill and War College from L2. Tavern 1, Port 1. Culture 1/1/2/2. Producer counts are then solved iteratively until every resource's net is ≥ 0 at full staffing, and gold's net ≥ `0.005 × pop` (the investment surplus, decision N1).

### L4 anchor (20,000 people, 4 battalions, land 1.3)

| Building (all L4) | Count | Tiles | Workers |
|---|---|---|---|
| City Hall | 1 | 4 | 0 |
| Housing | 20 | 20 | 0 |
| Farm | 4 | 4 | 1,600 |
| Mill | 5 | 5 | 2,000 |
| Metal mine | 2 | 2 | 800 |
| Gold mine | 4 | 4 | 1,600 |
| Commerce | 4 | 4 | 1,600 |
| Fort | 2 | 8 | 400 |
| Powder Mill | 1 | 1 | 200 |
| War College | 1 | 1 | 200 |
| Tavern | 1 | 1 | 100 |
| Port | 1 | 2 | 200 |
| Cultural building | 2 | 2 | 400 |
| **Total** | **48** | **58** | **9,100 of 11,256 workforce** (81%) |

Peacetime ledger at L4 (per tick):

| | Production | Civilians | Buildings | Army | **Net peace** | **Net war** |
|---|---|---|---|---|---|---|
| Wood | 299.0 | 187.6 | 98.0 | 0 | **+13.4** | +13.4 |
| Metal | 59.8 | 37.5 | 14.4 | 3.6 | **+4.3** | +0.7 |
| Gold | 119.6 (mines only) | 0 | 0 | 0 | **+119.6** (target 100) | **+119.6** |
| Food | 239.2 | 206.4 | 2.0 | 21.8 | **+9.0** | **−12.8** |
| Goods | 92.0 | 75.0 | 16.0 | 0 | **+1.0** | +1.0 |

Each non-gold surplus is under one producer's output, the smallest step integer building counts allow. Gold is pure surplus: 119.6 gold per tick buys one standard battalion (1,470 gold) every 12 ticks, or the City Hall L4 gold (15,000) in 125 ticks. War no longer costs gold; it costs food (−12.8 per tick at the anchor) and production (drafted men).

## 6. Land and radius chain

- Footprints: 1 tile, except City Hall 4, Fort 4 and Port 2.
- **Road and space buffer: +25%.**
- **Usable share: 60%.**
- Required area = tiles × 1.25 ÷ 0.6.
- **Shape: a square of (2r+1)² tiles around the City Hall** (Chebyshev distance). This is the same 8-neighbour metric the land modifiers use, so "within r" and "adjacent" mean the same thing, and it fills the isometric screen as a rhombus with no ragged edges. A diamond would waste about half of that rhombus.
- r = ceil((√area − 1) ÷ 2).

| Level | Building tiles | × 1.25 ÷ 0.6 = area | √area | Radius r | City square |
|---|---|---|---|---|---|
| L1 | 42 | 87.5 | 9.35 | **5** | 11×11 = 121 |
| L2 | 49 | 102.1 | 10.10 | **5** | 11×11 = 121 |
| L3 | 56 | 116.7 | 10.80 | **5** | 11×11 = 121 |
| L4 | 58 | 120.8 | 10.99 | **5** | 11×11 = 121 |

The tile count barely grows past L3 because cities grow up, not out: buildings upgrade in place. The computed minimum is therefore 5 at every level since decision N1 (5/5/6/6 before: fewer gold mines), much smaller than the old 6–9. **Ports (decision N5):** a Port must stand inside this radius on a land tile next to sea that is also inside the radius; a coastal city's square must therefore cover some offshore sea. **Recommendation: radius = computed + level − 1 = 5/6/8/9.** That gives room for the growth extras the simulation builds (up to +3 per producer type), specialisation (§7) and bad terrain. `city_radius()` returns the computed minimum.

## 6b. Per-level scale-down

| Level | Pop target | Battalions (men) | Farm | Mill | Metal | Gold | Commerce | Housing | Fort | PM / WC | Tavern / Port | Culture | Workers / workforce | Radius (computed) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| L1 | 2,000 | 0 (militia only) | 2 | 3 | 1 | 2 | 2 | 20 | 1 | 0 / 0 | 1 / 1 | 1 | 940 / 1,200 | 5 |
| L2 | 5,000 | 1 (310) | 3 | 4 | 2 | 3 | 3 | 20 | 1 | 1 / 1 | 1 / 1 | 1 | 2,308 / 2,814 | 5 |
| L3 | 10,000 | 2 (620) | 3 | 5 | 2 | 3 | 4 | 20 | 2 | 1 / 1 | 1 / 1 | 2 | 4,150 / 5,628 | 5 |
| L4 | 20,000 | 4 (1,240) | 4 | 5 | 2 | 4 | 4 | 20 | 2 | 1 / 1 | 1 / 1 | 2 | 9,100 / 11,256 | 5 |

Gold surplus per tick (no tax, no gold upkeep): L1 +13.0, L2 +35.1, L3 +58.5, L4 +119.6. Fewer gold mines than before (they no longer pay wages and upkeep), so the computed radius is 5 at every level.

Battalions follow 1 per 5,000 people. At L1 a 310-man battalion would be 15% of the city, so L1 gets militia only.

City Hall upgrades:

| To level | Cost [wood, metal, gold, food, goods] | Pop required (90% of previous target) |
|---|---|---|
| L2 | [3,000, 1,000, 1,000, 0, 500] | 1,800 |
| L3 | [12,000, 5,000, 5,000, 0, 3,000] | 4,500 |
| L4 | [40,000, 15,000, 15,000, 0, 10,000] | 9,000 |

## 7. War and specialised cities

**War** (campaign outside the borders, army food ×2) at the anchor: gold unchanged (+119.6), food −12.8 per tick.
- With a reference reserve of 100 days of food income (23,900), the granary lasts about **1,870 ticks**; the simulated city reaches the anchor with about 132k food (10,300 ticks).
- **Food and manpower are the binding constraints in war** (decision N1). When the granary runs dry, sectors stop one by one (§2) and the city shrinks slowly.

**Specialisation** breaks the equilibrium on purpose. A gold/commerce city swaps Mills and Farms for Gold mines and Commerce and imports its wood and food. A military city does the opposite.

Example: the anchor building set raising **12 battalions instead of 4** (3,720 men drafted):

| | Wood | Metal | Gold | Food | Goods |
|---|---|---|---|---|---|
| Peace net / tick | +38.2 | +2.0 | +119.6 | **−7.3** | +10.9 |

Supporting cities must ship in about **7.3 food per tick** (about 72 at war). Gold is no longer the limit: the drafted men (3,720) cost workers, and the food does.

## 8. Landscape modifiers (unchanged)

Only 3 of the 8 neighbours count.

| Matching neighbours | 0 | 1 | 2 | 3+ |
|---|---|---|---|---|
| Not on a source tile | 0 (placement refused) | 0.3 | 0.4 | 0.5 |
| On a source tile | 1.0 | 1.3 | 1.4 | 1.5 |

Sources:
- Wood ← Forest.
- Metal ← Mountain, Hills.
- Gold ← Mountain, Hills, River.
- Food ← Grassland, River.
- Commerce ignores land.

Own-tile climate factor: Food ×0.5 on Desert and Tundra, ×0.25 on Arctic. Any other resource ×0.75 on Arctic.

Placement rules: no building on Ocean or Coast. A Port needs an Ocean or Coast neighbour.

## 9. Level curve

Payback = value-weighted upgrade cost ÷ marginal output value, in ticks, using `payback_ticks()`.

| | L1 | L2 | L3 | L4 |
|---|---|---|---|---|
| Mill, chosen curve | 21 | 66 | 106 | 172 |
| Mill, user curve 1/10/50/200 | 21 | 5.9 | 3.2 | 1.8 |
| Commerce, chosen | 100 | 312 | 500 | 812 |
| Commerce, user | 100 | 28 | 15 | 8.7 |

With the user's curve, higher levels pay back faster than the first building, so the economy grows without limit and a single L4 Mill would feed 40,000 people. The chosen curve gives diminishing but positive returns.

## 10. Simulation (`simulate()`)

- **Start:** City Hall L1, 10 Housing, Farm, 2 Mills, Metal mine, Gold mine, Commerce, all L1. 1,000 people. Stock [1500, 500, 500, 500, 200].
- **Greedy player:** each tick, take the first affordable action in this order:
  1. missing or under-level economic buildings;
  2. civic and military buildings;
  3. recruits;
  4. City Hall upgrade.
- **Safety check:** an action is skipped if it would push any resource's steady-state net (housing full) below zero, unless the current stock covers that deficit for 500 ticks.
- **Saving and investing:** when blocked, the player saves. If saving would take more than 100 ticks, it builds an extra producer of the bottleneck resource, up to +3 per type and only with idle workers.

| Milestone | Tick (days) |
|---|---|
| City Hall L2 | 721 (unchanged by decision N1: the early game was never gold-bound) |
| City Hall L3 | 2,480 (was 3,454) |
| City Hall L4 | 4,163 (was 8,369) |
| Anchor reached (20,000 people, 4 battalions, all buildings L4) | 5,634 (was 17,455) |

At the end the city has its standard set plus growth extras (Mills, Metal mines, Commerce). Peace net is +181 wood, +62 metal, +120 gold, +9 food and +24 goods; it has hoarded 172k gold. Demolishing the extras returns the §5 anchor numbers.

**Pacing:** without gold upkeep the anchor takes 5,634 ticks (about 15 years, was 48). Gold now piles up late in the game; wood, metal and food are the growth limits. To speed it up, raise `MIGRATION_PER_POP` or lower `UPGRADE_COST_MULT`. The simulated player also ends with very large wood and metal stockpiles, so wood and metal costs (for example Housing upgrades) could be raised.
