# Strategic engine: decisions for the designer

Data comes from `cargo run --release --bin campaign_sim` (20 seeds, defaults, see `docs/ENGINE_SIM.md`).

## Resolved (designer answers, 2026-12)

| # | Topic | Decision | Where |
|---|---|---|---|
| D1/D2 | Ambush | Put aside. The rule is kept behind `ambush_enabled = 0` (default off); ambush metrics removed from the reports. | `world.rs` `fight` |
| D3 | Replacements / war chest | Both removed. Soldiers come only from Fort training orders (human or city manager), up to L4. Gold only from gold mines and trade. Ports (trade / cargo routes) and roads (overland cargo) added. | `campaign.rs`, `ai.rs::manage_cities` |
| D4 | Start / end | Survival: a side loses when it has no city left. Start conditions: see ENGINE_SIM.md "Start conditions". | `world.rs` |
| D5 | Bankruptcy | Gold 0 has no other effect, but nothing that costs gold can be started (training, buildings, roads, promotions, explorers, trade purchases, wagons). | `campaign.rs::can_pay` |
| D6 | Undefended city | Emergency draft (7:2:1), emergency general from a soldier (L2) or from civilians (L1). | `campaign.rs::emergency_draft` |
| D7 | Cavalry out of powder | Fights at range 0 like bayonet infantry. | `battle.rs` |
| D8 | Hold stance | Unchanged. | |
| D9 | Healing | `ceil(15% max HP)` per day, 25% with Fort L3+ (see ENGINE_SIM.md). | `logistics.rs::heal_amount` |
| D10 | Bayonet -1 | Applied in the engine through a per-unit offense modifier (`Unit::off_mod`, 0 in tactical play). | `sim.rs`, `battle.rs` |
| N1 | Economy | No tax, no gold upkeep for anyone; people and soldiers live on food. Gold only from mines and trade, spent only on producing things. Food shortage stops sectors one by one (luxury, commerce, gold, metal, mills; farms never) every 10 days, -0.2% pop/day, recovery one sector per 5 fed days. ECONOMY.md re-solved (L4: 4 gold mines, +119.6 gold surplus vs target 100). City Hall L2 still day 721. `gold_mine_mult` hack removed. | `economy.rs`, ECONOMY.md |
| N2 | Generals | Stand aside (3% / +12% beaten / certain if all soldiers fall). XP from the outcome: win 25 x odds multiplier (1 + 3 x (enemy/own - 1), cap 8; easy wins down to x0.5), loss 8, draw 12. Spent on the three upgrade tracks. | `campaign.rs::battle_xp` |
| N3 | Promotion | No level bonus. Levels by earned XP (60 x L) or one Fort training turn = +1 level (250 x new level gold, Fort level cap, must stay in the city). | `units.rs`, `campaign.rs` |
| N4 | Upkeep | No gold upkeep. Unfed units: accuracy -3%/day (max 15), offense -1 at day 3 / -2 at day 6, leadership x0.9 then -0.05/day (min 0.6), plus starvation and desertion. | `logistics.rs::unfed_penalty` |
| N5 | Ports | Port site = land tile next to sea, both inside the City Hall radius. No radius + 1. Legacy capitals get coast flooded in if needed; Settlers decide coast by their site. | `campaign.rs::port_site_at` |
| N6 | Movement | Several tiles per sub-step in simultaneous one-tile rounds with contact (ZoC) checked against current enemy positions after each round. Roads give the full x2. | `world.rs::movement` |

## Open: new choices that change the feel (2026-12, round 3)

### N7. No gold upkeep for buildings either (decided by the engine, please confirm)
"Gold is spent only on producing things" was read as: buildings no longer cost gold to maintain
(they still cost wood, metal, goods; Tavern food). Keeping the old gold upkeep would bring back a
drain the tax no longer covers. Result: gold becomes a pure investment surplus, the anchor is reached
in 5,634 days instead of 17,455, and big cities hoard gold (legacy start ends with ~0.5M gold, settler
start ~26k). **Question:** acceptable, or should gold mines be weaker / costs higher in gold?

### N8. Investment surplus target
With nothing draining gold, the solver needs a gold target: `GOLD_INVEST_PER_POP = 0.005` gold per
person per tick (the old tax rate as a building budget). L1/L2/L3/L4 surplus 13 / 35 / 59 / 120.

### N9. Food shortage never happens in AI games
0 shortage city-days in 40 settler games and 20 legacy games: the governor never builds into a food
deficit and field armies eat from wagons. Unfed battalion-days: 3 per game (settler start), 10
(legacy). War is felt through manpower (drafted workers), metal and wagon food, not through city
famine. Should armies at war draw more food from their city (e.g. the x2 war ration charged to the
granary), so sieges and long wars really starve cities?

### N10. Settlers (add-on, provisional numbers)
Start: 1 Settler (1,000 people) + 12/2/1 battalion. Production from City Hall L1: 400 people, 400
wood, 300 food, 200 gold, city keeps 1,200 civilians. Min distance 8 tiles, no sea / mountain.
Settler speed = infantry; caught alone = lost. AI expands to 4 cities; first city on day 5; 6 Settlers
built and 7.4 cities founded per game. With City Hall L2 required, Settlers were almost never built
before games ended. The lone starting battalion guards its city 180 days (else a day-21 rush won).
**Questions:** production level / cost, city cap, and should a Settler need an escort rule?

### N11. Blue / Red balance
Settler start 16 / 15 wins over 40 seeds with 9 draws (1,500-day cap): balanced, but 22% draws
(long wars between 4-city empires).
## Smaller provisional choices (auto-decided, listed for review)
- Fort output: 1 figure per day per Fort level; cost = ECONOMY.md unit cost x 1 / 1.5 / 2.25 / 3.5
  for L1-L4 (Spain x1.05, Dutch x1.10 on gold and metal), plus 10 people. Artillery needs a Powder
  Mill. Idle Fort capacity is not banked. A city keeps at least `train_min_pop = 1000` civilians.
- The AI trains L1 unless it has metal > 1,500 and gold > 3,000 (then L2). It keeps 1,500 gold for
  wagons and roads.
- Soldier experience: a level is reached when kills AND hurt reach the row (hurt scaled by HP: cavalry
  x1.5, artillery x0.75). Experience levels apply from L2 on, and L5-L7 only by experience.
  Artillery collects many kills but little hurt, so it rarely levels up. Thresholds in ENGINE_SIM.md.
- Emergency draft: `8 x CH` recruits (capped by civilians above 500), plus the depot. Cooldown 15
  days. The militia then stays a normal battalion (Hold/Engage).
- Merging: the AI merges battalions under 50% strength that stand in their home city. A general
  without a battalion steps down to the depot as a soldier of his arm.
- Nation modifiers are small (5-15%, +-1 leadership). `nation_mod_scale = 0` disables them.
- Delayed despatches are still not modelled. Ships (warships, cargo) are still not units.
