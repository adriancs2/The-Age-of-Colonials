# The Age of Colonials: Logistics Design (v1, proposal)

Status: design study only. No code implements this yet. Every tunable is named in the parameter table (section 9) so it can be wired as an editable param.
Conventions follow `docs/ECONOMY.md`: **1 tick = 1 game day**, 1 figure = 10 men, cost vectors `[wood, metal, gold, food, goods]`, standard battalion = 1 general + 24 infantry + 3 cavalry + 3 artillery (36 slots, 31 figures, 310 men).

## 0. Units of account

Integer field units are used so the campaign layer never touches fractions. Each one converts to an economy resource only when it is loaded at, or paid from, a city.

| Unit | Meaning | Real-world size | Economy conversion |
|---|---|---|---|
| **R** (ration) | one figure (10 men) fed for one day | 10 x 0.9 kg = 9 kg | `ration_food = 0.15` food (20 R = 3 food). This equals the peace upkeep of an infantry figure, so the scales already agree. |
| **C** (charge) | one figure fires one volley, or one gun fires 1/10 of a shot | 10 cartridges, about 0.35 kg with ball | `charges_per_metal = 40`, `charges_per_goods = 40` (powder milled from saltpetre trade + lead) |
| **cargo** | one carried load point | 9 kg | 1 R = 1 cargo; 20 C = 1 cargo |

### Historical grounding (rounded, for orientation only)

- Ration: Napoleonic and colonial issue was about 1.5 lb bread or biscuit + 0.5 lb meat, plus spirits. That is **0.75 to 1 kg per man per day**. 0.9 kg is used.
- Horse: 9 to 12 kg per day of hay plus oats on full forage, or half that when grazing on good grass in season.
- Cartridges: 50 to 60 rounds in the cartouche box, with about another 60 per man in the regimental and divisional ammunition train. One cartridge held about 10 to 12 g of powder.
- Field guns: a 6-pdr limber held about 30 to 50 rounds, and the caissons in the train held another 100 to 150 per gun. A charge was about 1 kg of powder, roughly 1/10 of the powder an infantry company fires in one volley. That is why 1 artillery shot = 10 C.
- Wagons: a 4-horse army wagon carried about 1,000 kg on decent roads. Its own team ate about 40 kg per day, which is why horse-drawn supply chains lose range so fast.
- Tooth-to-tail: armies of the period ran about **150 to 300 non-combatants and train personnel per 1,000 combatants** (drivers, commissariat, farriers, armourers, ambulance), not counting the camp followers. A battalion on campaign typically had a handful of baggage and ammunition wagons of its own, plus a share of brigade transport.

## 1. Tooth and tail

```
battalion = general + tooth figures (infantry, cavalry, artillery) + tail figures (T) + attached explorers (E)
```

- **Tooth** occupies battle slots as in `docs/BATTLE.md`. **Tail figures do not take slots and do not fight.** They stay with the baggage, off the battle grid.
- A **tail figure** is 10 men (wagoners, commissaries, powder carriers, a farrier and armourer) with **3 wagons and 12 horses**. It carries `tail_capacity = 300` cargo, about 2,700 kg.
- Tail is raised **on mobilisation** (leaving the city) from civilians and disbanded back into the population on return. Peacetime cities pay nothing for it.
- **Recommended default: `tail_default = 6` tail figures per standard battalion** = 60 men per 310 tooth = **194 per 1,000**, which sits inside the historical band.

## 2. Consumption per tick

### 2.1 Food (R per figure per tick)

| Figure | In city (paid from granary) | Camped in field | Marching | Battle tick |
|---|---|---|---|---|
| Infantry | normal peace upkeep | 1 | 1 | 1 |
| General | normal peace upkeep | 1 | 1 | 1 |
| Cavalry (men + horses) | normal peace upkeep | 2 (grazing) | 3 (fodder) | 3 |
| Artillery (crew + draft team) | normal peace upkeep | 2 | 3 | 3 |
| Tail (men + 12 horses) | not raised | 3 | 4 | 4 |
| Explorer (mounted scouts) | normal peace upkeep | 2 | 2 | 2 |

Standard battalion tooth demand:

```
r_s*S (march)  = 24*1 + 3*3 + 3*3 + 1*1 = 43 R/tick
r_s*S (camped) = 24*1 + 3*2 + 3*2 + 1*1 = 37 R/tick
r_t (per tail figure) = 4 march, 3 camped
```

Consistency check: a marching battalion with 6 tail figures eats 43 + 24 = 67 R = **10.05 food per tick**. ECONOMY.md's war upkeep (peace x 2) is **10.9 food**. The logistics model reproduces it within 8%, so it can **replace** the flat x2 war multiplier for food.

Each tooth figure also carries a **haversack** of `haversack_days = 3` days of its own ration. It is spent only after the wagons are empty.

### 2.2 Gunpowder (C)

The battle sim already makes every attack action one volley (`docs/BATTLE.md`; a group volley is one action per participating unit).

| Action | Charges | Parameter |
|---|---|---|
| Infantry attack (one volley of one figure) | 1 | `powder_per_volley = 1` |
| Artillery attack (one shot of one gun) | 10 | `powder_per_art_shot = 10` |
| Cavalry attack (sabre charge) | 0 | `powder_per_cav_attack = 0` |
| March or camp | 0 | none |

**First-line ammunition** (carried by the unit itself and spent first):

- Infantry pouch: `pouch_inf = 40` C (40 volleys).
- Artillery limber: `limber_art = 300` C (30 shots).
- Full reload of a standard battalion: 24 x 40 + 3 x 300 = **1,860 C = 93 cargo**.

At the end of each battle, and at the end of each tick, pouches and limbers are refilled from the battalion reserve carried by the tail.

Typical battle: about 10 attacks per figure gives 24 x 10 + 3 x 10 x 10 = **540 C**, about 29% of first-line ammunition.

## 3. Carrying capacity and range

Each tail figure carries `tail_capacity = 300` cargo. The default split is `tail_food_share = 280` cargo of food and 20 cargo of powder (= 400 C) per tail figure. The player can re-split the load at a city.

### 3.1 Closed form

```
                C_f * T
days(T) = -----------------  + haversack_days
           r_s*S + r_t*T
```

- `C_f` = food cargo per tail figure (280).
- `r_s*S` = tooth demand (43 marching).
- `r_t` = tail demand per figure (4 marching).

The tail eats too, so the payoff of each extra tail figure shrinks:

```
d(days)/dT = C_f * r_s*S / (r_s*S + r_t*T)^2              (always > 0, falling)
lim T->inf days = C_f / r_t + haversack = 280/4 + 3 = 73   (hard ceiling)
```

For game rules, use the floor of `days(T)`. Powder reserve = 400 T charges, so reloads = 400 T / 1,860.

### 3.2 Trade-off table (standard battalion, marching, haversack excluded; add 3)

| T | Tail men | Tail per 1,000 tooth | Food days | Marginal days | Powder reserve (C) | Full reloads | Extra food on campaign (R/tick) |
|---|---|---|---|---|---|---|---|
| 0 | 0 | 0 | 0 | - | 0 | 0.0 | 0 |
| 2 | 20 | 65 | 10 | +5 per T | 800 | 0.4 | 8 |
| 3 | 30 | 97 | 15 | +5 | 1,200 | 0.6 | 12 |
| 4 | 40 | 129 | 18 | +4 | 1,600 | 0.9 | 16 |
| **6** | **60** | **194** | **25** | +3 | **2,400** | **1.3** | **24** |
| 8 | 80 | 258 | 29 | +2 | 3,200 | 1.7 | 32 |
| 10 | 100 | 323 | 33 | +2 | 4,000 | 2.2 | 40 |
| 12 | 120 | 387 | 36 | +1.5 | 4,800 | 2.6 | 48 |
| 16 | 160 | 516 | 41 | +1.2 | 6,400 | 3.4 | 64 |
| 24 | 240 | 774 | 48 | +0.9 | 9,600 | 5.2 | 96 |
| inf | | | 70 | 0 | | | |

When camped, use `days = 280T / (37 + 3T)`. For T = 6 that is 30 days.

**Recommendation: T = 6.** It gives about 4 weeks of operations (25 + 3 haversack = 28 ticks marching) and about one battle's worth of reloads, for 60 men. Doubling to 12 adds only 11 days. Long expeditions should instead use **resupply convoys**: a detached group of tail figures walking from a city to the battalion merges its cargo into the battalion on contact. Captured enemy baggage can be added as a bonus.

**Limit:** `tail_max = 12` per battalion. More is legal for a special expedition but is shown as "inefficient" in the UI.

**Movement penalty:** a battalion moves at the speed of its slowest member, so wagons cap it at the infantry speed. Optionally apply -1 travel per tick on Forest, Hills or Mountain while tail > 0.

## 4. Running out

The eating order each tick is wagons, then haversacks, then starvation. The `starve` counter increments each tick with no food and resets to 0 when food arrives. Lost HP does **not** return (section 5).

| `starve` | Effect |
|---|---|
| >= 1 | Morale: battle leadership pool x 3/4 (rounded down). No forced march. Cavalry without fodder fights and moves as infantry (budget/travel of infantry). |
| every `starve_hp_interval = 2` ticks | Every figure loses 1 HP (cannot drop below 1 from hunger alone). |
| >= `desert_after = 5` | ceil(figures / 10) figures desert per tick, lowest HP first. Tail deserts first and its cargo is lost. The men are lost to the population. |

**Powder:**

- A unit whose pouch or limber holds fewer charges than its attack cost **cannot fire**.
- Infantry may still use the **bayonet**: an attack only at range 0 (same block), offense - 1 (minimum 1), costing 0 C.
- Artillery cannot attack at all. Cavalry is unaffected.
- If the battalion reserve is 0 **and** the average pouch is below 25%: leadership pool x 3/4 (does not stack with hunger; take the worse).
- An out-of-powder battalion cannot **initiate** a battle (section 6.3) but can defend.

## 5. Healing

- **No healing in the field.** HP lost in battle or to hunger stays lost until the figure is inside a friendly city's radius (garrisoned).
- **In a city: `heal_base = 1` HP per figure per tick.**
- **`heal_fort_bonus = +1` (total 2 HP per tick) if the city has a Fort at L3 or higher** (barracks infirmary). No new building is needed. A Hospital building could take over this bonus later.
- Maximum HP is 2 to 5 (L1 to L4), so a fully wounded L4 figure is healed in 5 ticks at a small city or 3 ticks at a strong fort town. Battles cost about a week of downtime, which makes the city a real operating base.
- Wounded figures pay normal peace upkeep while healing. Optionally, a figure below 50% HP may not leave the city.

## 6. Explorers

### 6.1 Unit

- An explorer is a figure of **10 men** (a mounted scout patrol), drafted like a soldier: population cost 10.
- Recruit cost as in ECONOMY.md (gold 100, food 50, goods 30; needs a Tavern).
- **Peace upkeep: gold 0.5, food 0.30.** This raises the documented 0.05, which was under a soldier's 0.15 even though explorers are mounted (2 R).
- **Capacity:** ECONOMY.md allows 1 explorer per Tavern level (max 4 per city). This is too low if a battalion should carry 4. Recommend `tavern_explorer_cap = 2` per Tavern level (8 per L4 city: 4 for each of 2 field battalions, or a scout screen).
- Explorers do not take battle slots and never fight. If their battalion is defeated, they escape to the nearest friendly city.

### 6.2 Detection radius (Chebyshev tiles, the map metric)

```
radius(E) = min( radius_max, explorer_radius_base + floor( explorer_radius_k * sqrt(E) ) )
explorer_radius_base = 2   (battalion's own pickets and vedettes, E = 0)
explorer_radius_k    = 2
radius_max           = 8
```

| E attached | 0 | 1 | 2 | 3 | **4** | 5 | 6 | 7 | 8 | 9+ |
|---|---|---|---|---|---|---|---|---|---|---|
| Radius | 2 | 4 | 4 | 5 | **6** | 6 | 6 | 7 | 7 | 8 (cap) |

This matches the target "4 explorers, about 6 tiles", with clear diminishing returns: the first explorer doubles the radius, and the 9th adds almost nothing.

Integer-only implementation: `isqrt(4*E)` is equivalent to `floor(2*sqrt(E))`.

### 6.3 Terrain

Visibility is a flood fill (Dijkstra) from the battalion tile with a **sight budget = radius**. Entering a tile costs:

| Tile entered | Sight cost |
|---|---|
| Grassland, Desert, Tundra, Arctic, Coast/Ocean, River | 1 |
| Forest, Hills | 2 |
| Mountain | 3 (the tile itself is seen; see over only from on top) |

- **Observer on Hills: +1 radius. Observer on Mountain: +2 radius.**
- **Concealment:** an enemy standing in Forest is detected only at distance <= floor(radius / 2) (minimum 1).
- Plains detection therefore reaches the full radius. In forest, 4 explorers see 3 tiles deep.

### 6.4 Detection, engagement, interception

- **To initiate a battle**, the target must be inside your detection set **and** reachable this tick (an adjacent tile after movement; `engage_range = 1`).
- **Mutual detection:** normal battle. The attacker moves first.
- **One-sided detection (ambush):** if A detects B but B does not detect A when A attacks, A gets `ambush_leadership_bonus = +50%` leadership on turn 1, and B's first-turn pool is halved.
- **Interception:** each tick, a moving unit that enters a tile within `engage_range` of a stationary enemy battalion **that detects it** may be stopped. The enemy chooses to engage or let it pass. A unit that is not detected passes freely, so explorers counter interception.
- **Explorers alone:**
  - They move as an independent map unit with `explorer_move = 2` x infantry travel. Detection uses the same formula with E = number of explorers in the group.
  - They carry 20 R (10 days) and then **forage** for free on Grassland, Forest and River. Elsewhere they starve (section 4 rules).
  - They cannot fight. If an enemy battalion that detects them ends its move adjacent, the group is destroyed unless its radius exceeds the enemy's (it saw them coming and slipped away).
  - Lone explorers share vision with every friendly unit, which makes them the long-range early warning screen.

## 7. Mobilisation cost and war drain

### 7.1 One standard battalion on campaign (T = 6, E = 4)

| Item | Men | Food | Gold | Other |
|---|---|---|---|---|
| Tooth (already drafted in peace) | 310 | peace 5.45 per tick | 10.4 per tick | metal 0.9 per tick |
| Tail raised on departure | 60 | load 1,680 R = **252 food** | `tail_recruit_gold = 20` per figure = 120 | wood 40 per figure = 240 (wagons) |
| Powder load | | | | 2,400 C = 60 metal + 60 goods |
| Explorers (permanent) | 40 | | recruit 400 | goods 120 |
| **Total drafted** | **410** | | | |

Field running cost: 67 R + 8 R (explorers) = 75 R = **11.25 food per tick**, drawn from the wagons and paid at the city when the wagons are loaded or refilled. Gold: war pay x 2 = 20.8, plus tail 6 x 0.25, plus explorers 4 x 0.5 = **24.3 gold per tick**.

### 7.2 L4 anchor (20,000 pop) at war with all 4 battalions mobilised

| | Peace (ECONOMY.md) | War, flat x2 (ECONOMY.md) | **War, logistics model** |
|---|---|---|---|
| Drafted men | 1,240 | 1,240 | **1,640** (+400 tail and explorers) |
| Workforce | 11,256 | 11,256 | 11,016 (still > 9,500 jobs, so no production loss) |
| Food net per tick | +9.0 | -12.8 | **-9.8** (army 45.0; civilian demand -4.4, since the 400 men now eat from the army) |
| Gold net per tick | +17.7 | -23.9 | **-39.9** (army 97.2; lost tax 2.0) |
| One-off at departure | | | food 1,008, gold 480 + 1,600 explorers, wood 960, metal 240, goods 720 |

Reading:

- **Food stays affordable:** a 23,900-food reserve lasts about 2,400 ticks.
- **Gold is the binding cost**, as in ECONOMY.md, now about 40 per tick. A 24,330-gold reserve lasts about **610 ticks**, down from 1,020.
- **Per battalion, war costs about 15 gold and 5 food per tick more than peace.** Every extra tail figure adds 0.6 food (4 R) and 0.25 gold per tick. That is the price of the range bought in table 3.2.
- **Resupply:** a 25-day loop means one convoy of 6 tail figures (252 food) per battalion every 25 ticks. That is the same average drain, delivered in lumps that can be intercepted. Raiding enemy convoys becomes the explorers' second job.

## 8. Tick order (campaign layer)

1. Move units: tail sets speed, interception checks (section 6.4).
2. Detection: recompute vision sets.
3. Battles: initiated by detecting units in `engage_range`; powder drawn per attack.
4. Eat: wagons, then haversack, then starve rules.
5. Refill pouches and limbers from reserve; heal garrisoned figures (section 5).
6. City ledger: pay gold upkeep; load or refill tail cargo for units in a city.

## 9. Parameter table

| Name | Default | Unit | Notes |
|---|---|---|---|
| `ration_food` | 0.15 | food per R | 20 R = 3 food |
| `food_per_soldier` | 1 | R per tick | infantry, general; all states |
| `food_per_cav_camp` / `_march` | 2 / 3 | R per tick | includes horses |
| `food_per_art_camp` / `_march` | 2 / 3 | R per tick | includes draft team |
| `food_per_tail_camp` / `_march` | 3 / 4 | R per tick | 10 men + 12 horses |
| `food_per_explorer` | 2 | R per tick | mounted |
| `haversack_days` | 3 | ticks | tooth only |
| `tail_default` | 6 | figures per battalion | 194 per 1,000 |
| `tail_max` | 12 | figures | soft cap |
| `tail_ratio` | 0.19 | tail men per tooth man | informational, = tail_default*10 / 310 |
| `tail_capacity` | 300 | cargo per tail figure | about 2,700 kg, 3 wagons |
| `tail_food_share` | 280 | cargo | rest is powder |
| `charges_per_cargo` | 20 | C | |
| `powder_per_volley` | 1 | C | infantry attack |
| `powder_per_art_shot` | 10 | C | artillery attack |
| `powder_per_cav_attack` | 0 | C | sabre |
| `pouch_inf` | 40 | C | first line |
| `limber_art` | 300 | C | 30 shots |
| `charges_per_metal` / `_goods` | 40 / 40 | C per unit | powder production cost |
| `tail_recruit_gold` / `_wood` | 20 / 40 | per figure | raised at departure |
| `tail_upkeep_gold` | 0.25 | gold per tick | campaign only |
| `starve_morale_mult` | 3/4 | x leadership | |
| `starve_hp_interval` | 2 | ticks | -1 HP, floor 1 |
| `desert_after` | 5 | ticks | ceil(fig/10) per tick |
| `nopowder_morale_mult` | 3/4 | x leadership | reserve 0 and pouch < 25% |
| `bayonet_off_penalty` | 1 | offense | range 0 only |
| `heal_base` | 1 | HP per tick | in a friendly city |
| `heal_fort_bonus` | 1 | HP per tick | Fort >= L3 |
| `explorer_pop` | 10 | people | same as a soldier figure |
| `explorer_food_upkeep` | 0.30 | food per tick | peace (was 0.05) |
| `explorer_gold_upkeep` | 0.5 | gold per tick | |
| `tavern_explorer_cap` | 2 | per Tavern level | was 1 |
| `explorer_radius_base` | 2 | tiles | E = 0 |
| `explorer_radius_k` | 2 | | r = base + floor(k*sqrt(E)) |
| `radius_max` | 8 | tiles | |
| `sight_cost_open` / `_rough` / `_mountain` | 1 / 2 / 3 | budget per tile | Forest, Hills = rough |
| `hill_sight_bonus` / `mountain_sight_bonus` | 1 / 2 | tiles | observer tile |
| `forest_conceal_div` | 2 | | detect in forest at r / 2 |
| `engage_range` | 1 | tiles | to initiate or intercept |
| `ambush_leadership_bonus` | 50 | % | turn 1, one-sided detection |
| `explorer_move` | 2 | x infantry travel | |
| `explorer_carry` | 20 | R | then forage |
