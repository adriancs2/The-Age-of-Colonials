# Strategic engine and headless campaign simulation

The engine is a headless (no macroquad) implementation of `docs/TURN_PHASES.md` and `docs/LOGISTICS.md`,
built as the library crate `age_of_colonials` (`src/lib.rs` -> `src/engine/`). The UI is not touched.
Designer decisions and open questions are in `docs/ENGINE_DECISIONS.md`.

## How to run

```
cargo test                                                # engine + economy tests
cargo run --release --bin campaign_sim                    # all experiments, 20 seeds (~15 min)
cargo run --release --bin campaign_sim -- --exp games --n 50 --seed 7 --snap 10
cargo run --release --bin campaign_sim -- --exp games --start cities   # legacy start with warmed-up cities
cargo run --release --bin campaign_sim -- --write-ini     # (re)write engine_params.ini with defaults
```

`--start settler` (default) starts each side with one Settler and a small battalion; `--start cities`
is the legacy start (2 warmed-up cities per side) kept for comparison.

`--exp` is one of `all | games | embed | range | heal | drain | econ | xp | nations`. `--snap K` prints
an ASCII map of the first game every K turns, with the battalion list, the city ledgers (stock, gold
net, gold mines, Port level, depot, training queue), the trade routes and that turn's battles. `games`
also prints `seed:days/winner` for every game. All tunables are read from `engine_params.ini`
(`key = value`, `#` comments). Keys missing from the file keep their defaults. Nation modifiers use
`nation.<nation>.<field> = value` lines in the same file.

Map legend: `.` grass, `f` forest, `h` hills, `M` mountain, `d` desert, `~` river, `o`/`O` shallow/deep
water, `1`/`2` cities of Blue/Red, `A`/`B` battalions, `a`/`b` lone explorers, `?` intel ghosts (per-side view).

## Modules (`src/engine/`)

| File | Content |
|---|---|
| `mod.rs` | module root, deterministic `Rng`, `mix` hash. Includes `src/economy.rs` and `src/bin/battle/sim.rs` via `#[path]` |
| `params.rs` | `EngineParams`: every tunable, ini load/save |
| `map.rs` | `Terrain`, grid `Map` with a road overlay (`roads`, `cost()`), seeded generator, ASCII loader/saver, Dijkstra path (roads included) |
| `units.rs` | `Figure` (kind, level 1-7, HP, pouch, haversack, kills, hurt), `Battalion` (+ `GeneralInfo`), L5-L7 stats, experience thresholds, general slots / leadership / travel / upgrades |
| `logistics.rs` | range formula, detection radius, demand, eat, refill, `heal_amount`, war cost, nation ration scaling |
| `fog.rs` | sight, concealment, intel ghosts |
| `battle.rs` | auto-resolve over the battle sim: per-figure levels and modifiers, powder, bayonet/sabre with the -1 offense, kills/hurt tracking, retreat thresholds |
| `campaign.rs` | Fort training, general promotion / XP / upgrades / merges, soldier experience after battles, emergency draft, ports and trade routes, roads, gold rules |
| `settlers.rs` | Settlers: founding (site rules, AI site score), Settler production, movement, capture, settler start |
| `nations.rs` | `Nation` (Spain, Portugal, Great Britain, France, Dutch Republic, Natives), `NationMods`, defaults, ini overrides |
| `names.rs` | 40 first names + 40 surnames per European nation (natives: placeholder), `suggest_name` |
| `world.rs` | `World`, cities (the documented `SimCity` economy + depot + training queue), phases, pending builds, the day resolver, despatches, metrics, ASCII snapshot |
| `ai.rs` | scripted AI: city auto-manager (`manage_cities`) and battalion orders |
| `tests.rs` | engine tests |

Changes to `src/bin/battle/sim.rs`: the RNG is thread-local and seedable (`seed_rng`), and `Unit` has
three per-unit modifiers `off_mod`, `def_mod`, `acc_mod` (offense, defense, accuracy %). They are 0
in the tactical game, so its rules and default play are unchanged. The engine uses them for figure
levels, the general's booster, nation accuracy and the bayonet penalty.

## Turn model

`Planning` (orders with undo/redo; `plan_build` reserves cost; `cancel_build` releases it) ->
`end_turn(TurnLength)` = **Commit** (the AI city manager and battalion AI write orders, pending builds
pay in priority order or fail) -> **Execution** day by day -> `Report` -> `close_report()`.

Each day has `substeps = 4` sub-steps: detection and stance reactions, simultaneous movement, Settler
movement, **emergency drafts** in undefended
cities under attack, conflict resolution and battles (auto-resolved from a seed), then losses,
experience level-ups, field promotions, retreats, pursuit, captured baggage, caught explorers and
caught Settlers.

**Movement (decision N6).** A battalion may enter several tiles in one sub-step when its movement
points allow: movement runs in simultaneous one-tile rounds inside the sub-step (stack limit per
round). After every round each mover is checked against the *current* position of every enemy
battalion: entering a tile next to an enemy ends its movement for the sub-step (zone of control). A
column therefore cannot pass an enemy between checks; two columns crossing on one edge are caught by
the swap check (it compares with the tile before each unit's last step). Road tiles cost
`road_move_cost = 0.5`, so roads now give the full x2 (10 tiles instead of 5 in 2 days). Unspent
movement points are capped at 3 (no banking).

End of day: mobilise / demobilise, eat (nation ration modifier), refill, heal in friendly cities
(`ceil(15% max HP)` per figure, `25%` with Fort L3+), general XP for days on campaign, general level-ups
by experience. Then for each city: one economy tick (`SimCity::step`, with `auto_recruit = false`,
food-shortage degradation included), the nation's gold-mine modifier, the campaign ledger (food only),
**Fort training**, **trade routes**, **road building**, captures, and the depot topping up the city's
battalions. At the end of a turn, generals in Fort training rise one level.

Turn length: `Auto` = `days_campaign` (5) when any battalion is outside its borders or an enemy was
seen in the last day, else `days_peace` (30).

## Start conditions and game end (decision 4, Settler add-on)

- Generated 48x28 map, land corridor between the two start points. Blue = Spain, Red = Great Britain
  by default (`ScenarioCfg::nations`).
- **Settler start (default, `ScenarioCfg::settler_start = true`):** each side starts near its map end
  with **one Settler** (1,000 people, `start_settler_pop`) and a **small battalion** (12 inf, 2 cav,
  1 art under an L4 general, 2 wagons of food and powder). No city. The player (or the AI) walks the
  Settler and founds the first city (see Settlers). The lone battalion of a side guards its first city
  for `ai_settle_guard_days = 180` days (AI), so there is no opening rush.
- **Legacy start (`settler_start = false`, `--start cities`):** 2 cities per side, each the
  documented economy after `warmup_days = 3000` days with one standard battalion (L4 general) and 2
  explorers; capitals at the map ends are coastal (the scenario floods a short stretch of coast
  inside the radius if needed, decision N5). No roads.
- The city governor builds as documented but never recruits. Soldiers come only from the Fort.
- **Survival:** a side that has **no city and no Settler** left loses. `max_days = 1500` remains a
  safety cap (draw).

## Settlers (designer add-on)

| Rule | Value (params) |
|---|---|
| Found order | `found_city(settler, name)` on the Settler's own tile, or `order_settler(id, tile, found_on_arrival)` |
| Valid site | land: not sea, not mountain; inside the map; at least `city_min_dist = 8` tiles (Chebyshev) from every city centre |
| New city | City Hall L1 with the documented L1 starting set (Farm, 2 Mills, Metal, Gold, Commerce, 10 Housing; stock [1500, 500, 500, 500, 200]); the Settler's people become its citizens; homeless battalions take it as home |
| Coast | coastal = the L1 radius (5) covers a land tile next to sea inside the radius (Port site, decision N5); inland cities have no Port |
| Production | City Hall L`settler_min_ch` = 1+; costs `settler_pop = 400` people, 400 wood, 300 food, 200 gold; the city keeps at least `settler_min_pop = 1,200` civilians. Instant, leaves from the centre |
| Movement | `settler_move = 1.0` x infantry (2.5 tiles/day, roads x2), multi-tile like battalions; stops next to an enemy |
| Vulnerability | an enemy battalion on or next to a Settler with no friendly battalion on its tile captures it (lost) |

**AI:** `ai::manage_settlers` scores every valid tile within 6 tiles (first city) or 12 (expansion):
food tiles (grass, river) + 1.5 x forest + 2 x hills/mountain/river ore (capped, so balanced land wins)
+ 25 if coastal (Port site and 3+ sea tiles inside the radius) - 1.5 per tile of distance - a penalty
within 10 tiles of known enemies. Ties break on the tile, so the choice is deterministic. The Settler
walks there and founds on arrival (or where it stands after `ai_settle_max_turns = 6` turns). The
homeless battalion escorts it. A city expands with a new Settler while the side has fewer than
`ai_max_cities = 4` cities and no Settler afield, and it has gold above the reserve.

## Soldiers: Fort training (decision 3)

`World::order_training(side, city, kind, level, n)` queues recruits (human, or the city manager).
The Fort trains `fort_train_per_level = 1` figure per day per Fort level. It trains up to
`min(Fort level, 4)`. Artillery needs a Powder Mill, and generals cannot be trained. Each recruit
is paid when it starts: ECONOMY.md unit cost x 1 / 1.5 / 2.25 / 3.5 for L1 / L2 / L3 / L4 (the nation
modifies gold and metal), plus 10 people, the same as an explorer. A city always keeps
`train_min_pop = 1000` civilians. A recruit the city cannot pay waits in the queue. Trained figures
wait in the city **depot** and top up the city's battalions standing in it, in the 24:3:3 mix and up
to the general's slot cap. New battalions are formed only by promoting a general.

## Generals

- **Promotion:** `promote_general(side, city, tag, name)` consumes one depot soldier (the best one by
  default) and pays ECONOMY.md's promotion cost (300 gold, 100 goods). The general keeps the soldier's
  level and arm (`origin`), with no level bonus (decision N3).
- **Levels (decision N3):** a general rises a level by experience when the XP he earned since his last
  level reaches `gen_level_xp x level` (60 x L; earned XP, not spent, so upgrades stay affordable), up
  to L7. Or the Fort trains him: `order_general_training(bat)` in a friendly city with a Fort, paid at
  once (`gen_fort_gold x new level` = 250 x L gold); the battalion holds; at the end of the turn he is
  one level up if he stayed in the city (else the training is lost). The Fort trains up to its own
  level (max `gen_fort_max_level = 4`). The AI trains low-level or resting generals when gold allows. `suggest_general_name(side)` proposes an unused period name. The UI can
  pass the edited name.
- **Booster:** figures of the general's origin arm get `gen_boost_acc = +15` accuracy % (infantry,
  cavalry or artillery). A test checks that a boosted cavalry squadron wins more of 30 duels.
- **Slots:** 36 for an L4 general, +-6 per level (L1 18, L7 54), +4 per Command upgrade. Slots count
  infantry 1, cavalry 2, artillery 2. The general, tail and explorers are excluded.
- **Leadership:** `battle_leadership` 9 at L4, +-1 per level, +1 per Leadership upgrade, + the
  nation bonus. A merged battle uses the best general + 3 per extra battalion.
- **XP (decision N2), from the battle outcome:** victory `gen_xp_win = 25` x a multiplier, defeat
  `gen_xp_loss = 8`, draw `gen_xp_draw = 12`; +1 per day on campaign. Multiplier for a victory, with
  ratio = enemy strength / own strength at the start (HP-weighted, cavalry 1.6, artillery 1.5): ratio
  >= 1: `1 + 3 x (ratio - 1)`, capped at 8 (2:1 odds = x4 = 100 XP, 3:1 = x7); ratio < 1: x ratio,
  at least x0.5 (an easy win teaches less). XP buys upgrades on three tracks
  (Travel +10% march speed, Leadership +1, Command +4 slots). The n-th upgrade of a track costs
  40 x n XP, max 5 per track. `general_upgrade(bat, kind)` for the player; the AI auto-spends.
- **In battle** the general commands from behind the line (decision N2). He falls with 3% per battle
  (+12% if his side loses), or with his last soldier. The best soldier then takes command (field promotion).
- **Merging:** `merge_battalions(into, from)`. The emptied battalion's general steps down to the depot
  as a soldier of his arm.

## Soldier experience (L5-L7)

Each figure counts **kills** (enemy figures destroyed by its attacks) and **hurt** (HP of damage it
took and survived). After every battle a figure rises a level when both counters reach the row below
(hurt is scaled by the arm's L1 HP relative to infantry: cavalry x1.5, artillery x0.75). L2-L4 can
also be reached this way. **L5-L7 can only be reached by experience.** On a level-up, max HP rises by
the stat difference.

| level | kills | hurt (infantry scale) | infantry hp/off/def | cavalry | artillery |
|---|---|---|---|---|---|
| L2 | 1 | 2 | 5/3/0 | 7/5/0 | 4/5/0 |
| L3 | 2 | 4 | 6/3/1 | 9/6/0 | 5/6/0 |
| L4 | 3 | 6 | 7/4/1 | 11/7/1 | 6/8/0 |
| **L5** | 5 | 10 | **8/4/2** | **12/7/2** | **7/8/1** |
| **L6** | 8 | 15 | **9/5/2** | **13/8/2** | **8/9/1** |
| **L7** | 12 | 22 | **10/5/3** | **15/8/3** | **9/10/1** |

(L1-L4 stats are BATTLE_BALANCE.md's; L5-L7 continue the same steps.) Reference statistics from
20 games (surviving figures at the end, `--exp xp`):

| arm | figures | kills p50 / p90 / max | hurt p50 / p90 / max | figures at L1..L7 |
|---|---|---|---|---|
| infantry | 1434 | 0 / 1 / 19 | 0 / 3 / 33 | 1304, 83, 15, 11, 13, 4, 4 |
| cavalry | 107 | 0 / 3 / 65 | 0 / 4 / 101 | 94, 3, 1, 1, 1, 1, 6 |
| artillery | 243 | 6 / 30 / 93 | 0 / 3 / 18 | 172, 40, 12, 11, 6, 1, 1 |

A surviving battalion fought 9 battles (median), 34 at p90. About 1 figure in 50 reaches L5+. These
are the veterans of long-lived battalions. Artillery kills a lot but is rarely hurt, so it seldom
levels up.

## Emergency draft (decision 6)

When an enemy battalion stands on or next to a city's centre and no friendly battalion does, the city
drafts a militia battalion at once (in the same sub-step, so it fights). It holds `draft_per_ch x CH`
= 8 per City Hall level recruits of level 1, of random arm with infantry:cavalry:artillery = 7:2:1,
taken from civilians above 500, plus every soldier in the depot. The general is the best depot soldier
converted at L2 (`gen_emergency_soldier`) when the city had soldiers, else a civilian at L1
(`gen_emergency_civ`). Cooldown 15 days. Afterwards the militia is a normal battalion.

## Gold, food, bankruptcy (decisions 3, 5, N1, N4)

- Gold comes only from gold mines (x nation) and trade. There is no tax and no gold upkeep at all
  (ECONOMY.md decision N1): no wages for soldiers, generals, tail or explorers, no building upkeep in
  gold. The campaign-only `gold_mine_mult = 1.5` and `civ_tax_mult` are removed.
- Gold pays only for producing things: training, buildings, upgrades, roads, wagons, promotions,
  general training, explorers, Settlers, motherland purchases. `can_pay` blocks them without gold.
- **Food is the war cost.** Cities feed their population and garrison; battalions in the field eat
  from wagons and haversacks. A city whose granary runs dry stops production sectors one by one
  (luxury, commerce, gold, metal, mills; farms never) and slowly loses people (ECONOMY.md §2).
- **Unfed units (decision N4)** fight worse, growing with consecutive unfed days d
  (`lg::unfed_penalty`): accuracy -3% per day (max -15%), offense -1 from day 3 and -2 from day 6,
  leadership x0.9 on day 1 then -0.05 per day (min x0.6). The starvation rules stay: -1 HP every 2
  days, desertion from day 5.

## Ports and trade routes

A Port is usable only when its site exists inside the City Hall radius (decision N5): a land tile
next to a sea tile, both inside the radius (`port_site`, `campaign::port_site_at`). The old
"radius + 1" allowance is gone. **Port level = number of routes** (as
origin or destination):

| Port | routes | resource types per route | units per type per trip |
|---|---|---|---|
| L1 | 1 | 1 | 500 |
| L2 | 2 | 2 | 1,000 |
| L3 | 3 | 3 | 1,500 |
| L4 | 4 | 4 | 2,500 |

`open_route(side, kind, from, to, cargo, buy)`:
- **Motherland** (own Port only, not for natives): exports raw goods for gold on the 40-day round trip,
  and buys manufactures paid up front. Gold is the currency, so it cannot be shipped.

  | gold per unit | wood | metal | food | goods |
  |---|---|---|---|---|
  | motherland buys | 0.5 | 1.0 | 0.4 | 1.2 |
  | motherland sells | 1.2 | 2.2 | 1.0 | 3.0 |

- **Foreign** (a port of another nation at peace, `World::peace`): the partner pays
  `0.6 x ECONOMY.md value` in gold, up to its treasury.
- **Sea cargo** (two own ports): any resources, gold included. Trip = `2 x (1.4 x distance / 4 + 2)` days.
- A route ships only stock above 60 days of the origin's own use (`trade_keep_days`), and delivers at
  the end of each cycle. Routes close when a port, road or city is lost.

## Roads

`plan_road(side, from, to)` builds a road tile by tile from `from`. Each tile is paid when work starts
(30 wood, 5 gold, nation modifier) and takes `2 x terrain cost` days. Enemy battalions on or next to the
tile stop the work. `road_estimate` gives the total cost and days. Road tiles cost 0.5 movement:
x2 march speed with multi-tile sub-steps (decision N6). **Road cargo routes** link two own
cities joined by a finished road: up to 2 resource types (food, goods, gold, metal...), 250 units each
per trip. The trip is `2 x length / 6 + 1` days. A city sends at most 2 road routes, so an inland
gold-mining city can feed the others.

## Nation modifiers

Multipliers (1 = neutral) or bonuses, scaled by `nation_mod_scale`:

| | Spain | Portugal | Great Britain | France | Dutch Republic | Natives (placeholder) |
|---|---|---|---|---|---|---|
| gold mines | **1.15** (Potosí silver) | | 0.90 | 0.90 | | |
| trade gold | 0.95 | **1.10** (feitorias) | | 0.90 | **1.15** (VOC/WIC) | 0.80 |
| Port capacity / ship speed | | 1.10 / 1.10 | **1.15 / 1.05** (Royal Navy) | | 1.05 / - | |
| march / rations | | | | | | **1.15 / 0.85** |
| roads cost | | | | | **0.85** (polder engineering) | |
| training cost | 1.05 | | | 1.05 | | |
| leadership | | | | **+1** (officer corps) | | |
| infantry HP / accuracy | **1.10** (tercios) / - | 0.95 / - | - / **+3%** (musketry) | | 0.95 / **+3%** (Maurice's drill) | |
| cavalry / artillery accuracy | | | | - / **+3%** (artillery school) | | +5% / - (art HP 0.9) |

Match-ups, 10 seeds per pair with sides swapped half the time (`--exp nations`). Score out of 40
(win 1): **Spain 25, Portugal 18, Great Britain 21, France 18, Dutch 18**. With 10 games per pair the
noise is about +-3, so no nation clearly dominates. An earlier table (France +1 leadership and +5%
artillery and +3% cavalry, Dutch -0.5 leadership truncated to -1) scored France 29 and Dutch 11 and
was toned down.

## City auto-manager (`ai::manage_cities`)

Every turn, for each AI city:
1. If the gold balance is below +2/day it upgrades or builds a gold mine (no gold cost). If metal
   runs short it does the same with a metal mine.
2. It merges battalions below 50% strength that stand in their home city.
3. It queues Fort training towards `max(1, BATTALIONS[CH]) (+1 from CH L2)` battalions per city
   (24:3:3 by slots). It trains L1, or L2 when metal > 1,500 and gold > 3,000, spends only gold above
   a 1,500 reserve, and keeps the gold and metal of the next City Hall level once the population
   allows it (otherwise training ate the metal and new cities stayed at CH L1 forever).
   It sends low-level or resting generals to Fort training.
4. It promotes a general when a battalion is missing, its battalions in the city are 80% full and 18
   soldiers wait in the depot.
5. It opens Motherland export routes with its largest surpluses. It buys metal on a route while short
   of metal and rich in gold, and closes routes that ship nothing.
6. It builds one road at a time from the capital to each other city. It opens road cargo (gold and
   food) from a much richer city to a poorer one and closes it when the balance flips.

Generals spend their XP automatically.

## Tests (`cargo test`)

49 tests in the library (engine + economy), plus 16 in the main binary (economy). Original tests:
range table, detection radius and radar, detach / re-embed, determinism, deterministic battles and
cavalry powder, the march-until-hungry check, the economy-only regression (City Hall L2 on day 721,
25 monthly turns, no tax),
conflicts, stack limit, pending builds, mobilisation costs, ini and ASCII round-trips. Healing was
updated: 15% / 25% of max HP, and any figure of any level is back from 1 HP within 7 days.

New tests:
- `trade_route_capacity_per_port_level`: types = level, routes = level, capacity grows, the
  motherland trip pays `cap x price x nation`, cargo only between own ports, foreign trade only at
  peace, motherland purchases.
- `roads_build_speed_up_and_carry_cargo`: build time = the estimate, road distance, cost on road
  tiles, a road gold route moves 250 gold, march 10 vs 5 tiles in 2 days (full x2).
- `food_only_survival_and_shortage` (economy): no gold drain, sector order, one sector per 10 days,
  slow population decline (5-15% in 60 days), recovery and regrowth.
- `n1_no_gold_drain_from_people_or_soldiers`: 3 battalions and explorers in a city without mines:
  gold unchanged.
- `n2_outcome_xp_and_outnumbered_bonus`: win > draw > loss, 2:1 victory = x4, cap, easy win < even,
  winner gains more in a real battle, level-up by earned XP.
- `n3_fort_trains_a_general_one_level_per_turn`: promotion keeps L1, one level per turn, Fort level
  cap, cost, leaving the city loses the training.
- `n4_unfed_units_fight_worse`: penalties grow with days and stay moderate; an unfed defender wins
  less often in 24 battles.
- `n5_port_needs_sea_inside_the_radius`: port site inside the radius on the coast, sea at r+1 does
  not count, sea at r does, generated legacy capitals are coastal.
- `n6_multi_tile_moves_and_path_contact`: 5 road tiles per day, contact on the first tile next to an
  enemy (mid sub-step), columns rushing at each other cannot pass through.
- `settlers_found_cities_and_expand`: mountain / water refused, citizens, min distance, production
  (CH, people, cost), found on arrival, capture, survival rule.
- `settler_start_ai_site_choice_is_deterministic`, `determinism_legacy_city_start`.
- `bankruptcy_blocks_everything_that_costs_gold`: training, Fort build, promotion, explorer,
  purchases and roads are blocked, a gold mine is still allowed, and the queue resumes with gold.
- `fort_training_levels_population_and_cost`: no Fort, level cap, generals not trainable, L4 cavalry
  cost, population drafted, explorer population = soldier population.
- `emergency_draft_ratio_is_7_2_1` (20,000 draws, +-1.5%).
- `emergency_general_from_soldier_or_civilians`: civilian L1 general, cooldown, depot soldier
  converted to an L2 general of his arm.
- `soldier_experience_levels_up_to_7`: both counters needed, HP gain, cap at L7, monotonic stats,
  cavalry needs more hurt.
- `battles_track_kills_and_hurt`: counters and general XP move in a real battle.
- `general_slots_upgrades_and_booster`: 18 / 36 / 54 slots, upgrade costs and effects, the track
  cap, promotion keeps level and arm, top-up respects the slot cap, the booster wins more duels.
- `bayonet_penalty_weakens_attacks_without_powder`.
- `general_names_per_nation`: 40+40 names, deterministic, avoids used names.
- `nation_modifiers_are_applied`: HP rounding, gold mines, scale 0 = neutral, trade, march, ini.
- `survival_side_without_cities_loses`.

## What was tuned and why

| Change | From -> to | Reason (data) |
|---|---|---|
| `replace_per_day`, `war_chest_gold` | 2, 600 -> removed | designer decision 3 (Fort only) |
| `ambush_enabled` | rule on -> 0 | designer decision 1/2 |
| healing | 1 HP/day (+1 Fort L3) -> 15% / 25% of max HP | decision 9: from 1 HP, 5 days without a Fort and 4 with Fort L3; L4 cavalry 5 days instead of 10 |
| `civ_tax_mult` | (tax) -> 0 | decision 3. Alone it gave about -30 gold/day per city, 1,541 bankrupt city-days per game and 4/4 draws |
| `port_cap_l1..l4` | 300/450/600/900 -> 500/1000/1500/2500 | 40-day trips at the first values brought about 10 gold/day per route, too little to replace the tax |
| `gold_mine_mult` (new) | 1 -> 2 -> 1.5 | with 2.0, gold piled up (170k at the end); with 1.5, 0 bankrupt days and 22k gold left at the end |
| `trade_keep_days` (new) | - -> 60 | exports emptied the granaries (food 36 in a capital) |
| AI buys metal on existing routes | - | metal (training, powder) became the bottleneck: training queues stalled with 69k gold idle, 3/20 draws -> 0/20 |
| AI departure and retreat by slots | 50% of 31 figures -> 50% of slot cap | small battalions led by promoted L1 generals (18 slots) never left the city |
| generals off the battle line | general = infantry figure -> commands from behind | 130 field promotions per game -> 20; general XP now builds up (median 102) |
| leadership rounding | floor -> round | a -0.5 nation bonus became -1 (Dutch scored 11/40) |
| France / Dutch / Britain modifiers | see the nations section | France 29/40, Dutch 11/40 -> 18 / 18 |
| `ai_gold_reserve` | 300 -> 1500 | cities spent everything on training and marched without wagons |
| `civ_tax_mult`, `gold_mine_mult`, `port_reach`, gold upkeep params | removed | decisions N1, N4, N5 |
| general XP | +10 / +15 per battle -> outcome-based (N2) | median general XP 74, 8 level-ups by XP per game |
| AI saves for the next City Hall | - | fresh L1 cities stayed at CH L1 for 1,500 days (training ate the metal) |
| AI keeps a lone battalion home | - -> first 180 days | seed 7 ended on day 21 (both starting battalions rushed, the faster won) |
| `settler_min_ch`, `settler_min_pop`, `settler_pop` | 2 / 2,500 / 500 -> 1 / 1,200 / 400 | with CH L2 required, 0.2 Settlers per game (games ended first) |

## Results (seed 1, 20 games, defaults, after N1-N6 and Settlers)

Logistics checks unchanged: range T = 2..24 matches table 3.2, detection radius 2 4 4 5 6 6 6 7 7 8,
field food per battalion 11.25 per tick (gold 0). Healing from 1 HP: 5 days (Fort L1), 4 (Fort L3).
Economy only: City Hall L2 on day 721 (unchanged).

| metric | settler start: mean | p10 | p50 | p90 | legacy cities start: mean | p50 |
|---|---|---|---|---|---|---|
| game length (days) | 948 | 222 | 1124 | 1500 | 1066 | 1171 |
| battles per game | 53 | 4 | 26 | 137 | 225 | 232 |
| casualties per game (figures) | 396 | 37 | 240 | 960 | 1962 | 2164 |
| deserted per game | 1.5 | 0 | 0 | 0 | 2.0 | 0 |
| unfed battalion-days per game | 3.3 | 0 | 0 | 13 | 10.1 | 6 |
| food-shortage city-days per game | 0 | 0 | 0 | 0 | 0 | 0 |
| city-days with gold < 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| settlers built / cities founded per game | 6.2 / 7.4 | 0 / 2 | 7 / 8 | 10 / 11 | 10.0 / 6.6 | 10 / 7 |
| settlers lost per game | 0.6 | 0 | 1 | 1 | 3.0 | 3 |
| day both sides have a city | 5 | 5 | 5 | 5 | - | - |
| cities captured per game | 7.4 | 1 | 6 | 11 | 16.9 | 17 |
| figures trained by Forts per game | 330 | 0 | 205 | 721 | 1552 | 1873 |
| gold in all cities at the end | 25,690 | 5,858 | 29,013 | 42,977 | 515,506 | 494,360 |
| trade gold per game | 9,858 | 0 | 4,438 | 26,993 | 178,763 | 169,434 |
| road tiles built per game | 52 | 0 | 68 | 79 | 87 | 85 |
| general level-ups by XP per game | 7.9 | 0 | 4 | 23 | 31.5 | 35 |
| general level at the end | 2.7 | 1 | 2 | 5 | 2.9 | 3 |
| general XP at the end | 147 | 14 | 74 | 268 | 157 | 77 |
| field promotions per game | 8.9 | 1 | 3 | 23 | 38.7 | 35 |

Winners, settler start: Blue 9 / Red 7 / draws 4 (seeds 1-20); Blue 7 / Red 8 / draws 5 (seeds
21-40). Legacy start: Blue 9 / Red 6 / draws 5. Short games (about 200 days, 4/20) are capitals taken
right after the 180-day guard; long ones are wars between 4-city empires.

Observations: no AI city ever ran out of food (the governor's safety check plus wagon-fed armies), so
the food-shortage cascade is a rule for over-drafted or besieged human cities rather than an AI
event. Without gold drains, gold piles up in big cities (legacy start: 0.5M gold left, warm-up cities
reach the anchor far sooner); the binding resources are metal (training, powder) and people.