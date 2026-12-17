# Turn phases: Planning and Execution (design study)

Status: proposal, no code written. This document reviews the designer's two-phase turn idea and
turns it into a concrete design for this codebase (`src/main.rs`, `src/city.rs`, `src/economy.rs`,
`src/bin/battle/`).

## 0. The proposal in brief

- **Planning.** Clicking a General and then a tile only draws a planned path; nothing moves. A new
  building is only *planned*: it shows its icon with a yellow border that slowly pulses ("breathes")
  to mark a pending order.
- **End Turn → Execution (Tick).** All units move at the same time, both own and enemy (battalions,
  explorers, ships, battleships). Planned buildings become real and existing buildings produce.
- **Intent.** The player is a governor or high command. Things happen out of sight and reports reach
  the desk afterwards. The player gives up front-line control during movement (for example, slipping
  past a detected enemy mid-move) and works from approximate, delayed reports with standing orders
  such as "wait" or "engage on contact".

## 1. Assessment

### Verdict
The idea is sound and suits the theme. I recommend it, with two conditions:
1. **Orders must be expressive.** With no mid-move control, the order vocabulary is the player's
   only tactical tool. A bare "move to X" makes the system feel random. Section 2 gives the order set.
2. **The pacing must be fixed first.** The economy is tuned at 1 tick = 1 day, and City Hall L2
   arrives at about tick 721. A turn that equals one economy tick would make the game far too long.
   A turn has to be a strategic interval that covers several economy days (section 6).

### Strengths
- **Theme.** Colonial-era command really worked by written orders and late despatches. The structure
  of the game teaches that without a tutorial.
- **Hidden simultaneous orders remove first-mover advantage.** You cannot react perfectly to the
  enemy's move because it has not happened yet. Guessing what the enemy will do becomes the core skill.
- **A natural fit for the code.** `economy.rs` and `city.rs` already advance in discrete ticks behind a
  [Next tick] button. The map currently animates the General in real time (`General::update` with
  `dt`). Moving to a deterministic per-tick resolver brings the map in line with the economy.
- **Deterministic and replayable.** One resolver function `(state, orders, seed) -> (state', reports)`
  is easy to unit-test, the same way `economy::simulate()` is tested now. It also makes later
  multiplayer possible through lockstep or play-by-mail.
- **Lower click load.** HUMAN_TIME.md shows that repeated [Next tick] cycles take most of the player's
  time. Batching orders and resolving many days per turn cuts that a lot.

### Weaknesses and risks
- **Swingy outcomes.** Two plans can meet in ways nobody planned, so results can feel arbitrary.
  Mitigations: contact rules, retreat thresholds, an end-of-turn summary that explains each event,
  and an optional **pause on contact** setting (below).
- **Too long a turn kills agency.** If one turn covers 30 days, an army can march across the map and
  lose a battle the player never saw coming. Keep movement turns short (I suggest 5 days) and let
  economy-only stretches go faster.
- **Planning chores.** Re-issuing orders to many units every turn is tedious. Orders must **persist**
  across turns until they are complete or cancelled. Patrol and garrison orders must be standing orders.
- **Hard to read.** Fog of war plus delayed reports plus simultaneous resolution can confuse players.
  The despatches screen and an optional replay are required, not polish.
- **AI.** The enemy AI also has to plan under fog of war. That is easier than real-time AI, but it
  must use the same information model or players will feel cheated.

### Comparison with other simultaneous-turn designs (mechanics described in general terms)
| Model | Mechanic | Lesson for us |
|---|---|---|
| Diplomacy-style | Written orders revealed at once. A deterministic adjudicator settles conflicts with support and strength rules, with no dice. Units that bounce stay where they were. | A clear, published conflict rule ("equal strength: both bounce") makes simultaneous resolution feel fair. Take the bounce rule and the "adjudicator explains" approach. |
| Tactical WEGO (60-second turns, e.g. Combat Mission style) | Both sides plot, then a fixed slice of time plays out with no input. The player watches a replay. Units carry stances (hunt, move fast, hold fire), and a pause cancels plotted moves when the unit takes fire. | Stances on the order are the answer to "no mid-move control". The short slice limits the damage. A replay of the execution is essential. |
| Grand strategy with a running clock (e.g. Europa Universalis style) | Real time with pauses, orders that take days, battles that start automatically when armies share a province, retreats to a nearby friendly province, attrition. | Battles start when units share a tile, armies retreat when morale breaks, and the economy and armies share one calendar. Our version uses discrete turns instead of a pausable clock. |
| Frozen Synapse style | Simultaneous turns with full information, and the player can *simulate* their own plan against an assumed enemy plan before committing. | A "preview" that dry-runs your orders against the enemy's last known positions would help planning a lot. It must use only known information. Worth adding in a later phase. |

**Where this game sits:** a Diplomacy-style adjudicated turn at the strategic level, with WEGO-style
stance orders, a running calendar for the economy, and the existing battle simulator for combat.

## 2. Concrete design

### 2.1 Phase state machine

```
            +-----------------------------------------------+
            v                                               |
      [PLANNING] --End Turn--> [COMMIT] --> [EXECUTING] --> [REPORT] --close--+
         ^  |                    | AI plans,   | N sub-steps  |
         |  |                    | lock orders | (may pause)  |
         |  +--undo/cancel       |             v              |
         |                       |      [BATTLE_PENDING] --resolved--> back to EXECUTING
         +-----------------------+ (validation error: back to PLANNING with message)
```

- `Planning`: the player edits orders. Nothing in the world changes. Undo and redo are allowed.
- `Commit`: validate orders (reserved resources still present, paths still legal), let the AI write
  its orders, and freeze both sets. This step takes no player time.
- `Executing { day, sub_step }`: the resolver runs. The map can animate the result (optional speed
  1x/4x/skip), but the outcome is already settled by the resolver, not by frame `dt`.
- `BattlePending { battle_id }`: a contact happened. The player either auto-resolves it or plays it in
  the battle simulator. All other units stay frozen at that sub-step, then execution resumes.
- `Report`: show the despatches. Closing it starts the next `Planning` phase.

### 2.2 Order types
Every order belongs to a unit (`UnitId`) and stays active across turns until it is complete,
replaced or cancelled. Each order carries a **contact stance** and a **retreat threshold**.

| Order | Behaviour | Ends when |
|---|---|---|
| `Move { path }` | Follow the A* path (`find_path`), using the full movement budget each day. | The unit arrives, then reverts to `Hold`. |
| `MoveAndHold { path, hold_days }` | Move, then hold for N days, or indefinitely if N is not given. | After the hold. |
| `Hold` | Stay in place. Gets a small defence bonus after 1 full day ("entrenched"). | Replaced by another order. |
| `Garrison { city }` | Join a city's defence. Gets the city's fort bonus, and upkeep counts as peace upkeep inside the borders. | Replaced by another order. |
| `Patrol { waypoints }` | Loop through the waypoints. The default stance is EngageOnContact. | Never; it is a standing order. |
| `Intercept { target, max_days }` | Each sub-step, re-path towards the target's **last known** position. The order needs a detected target. | The target is reached, lost for more than X days, or `max_days` runs out. |
| `Retreat { to }` | Move towards a friendly city or tile, avoiding contact, at +25% speed with a defence penalty. | The unit arrives. |
| `Explore { area }` | For explorers: wander to reveal fog of war and prefer unseen tiles. | Never; it is a standing order. |
| Ships: `Sail`, `Blockade { port }`, `Escort { unit }` | Same model on water tiles. | As for the matching land order. |

**Contact stance** (what happens when an enemy comes within detection or reaches the same tile):
- `EngageOnContact`: stop and attack. If the enemy is detected first, close in.
- `HoldOnContact` (default): stop where the unit is and defend if attacked. Never start a battle.
- `AvoidContact`: on detection, stop and re-path around the enemy's zone of control (ZoC). Any
  remaining contact gives an **evasion roll** (see 2.4) instead of an automatic battle.
- `IgnoreContact`: keep moving and fight only if blocked. Use it for forced marches.

**Retreat threshold**: `Never | Light (25% losses) | Moderate (40%) | Heavy (60%)`. This is passed to
the battle simulator as the point where the side withdraws. After a withdrawal the unit gets an
automatic `Retreat { to: nearest friendly }`.

With these orders the player can set up "slip past a detected enemy" in advance: a **Move with
AvoidContact**, together with an explorer that gives early detection.

### 2.3 Movement resolution inside one turn
One turn = `D` days (default 5, see section 6). Each day is split into `S = 4` **sub-steps**
(morning, midday, afternoon, night). A unit's movement points per day are
`speed / move_cost(terrain)`, the same formula as `General::update`. They are spent in sub-step
slices, so every unit advances at the same time.

For each sub-step:
1. **Intent.** Each unit picks its next tile from its order (re-pathing for Intercept or Avoid).
2. **Detection pass (before moving).** Each side computes detection: `base_radius` (1 tile) plus the
   detection radius of attached explorers (the logistics study: an explorer attached to a battalion
   adds radius, for example +2 tiles per explorer level, minus forest or hill penalties). Units that
   become detected change their stance behaviour now. AvoidContact re-paths and EngageOnContact
   switches to closing in.
3. **Simultaneous move.** All units move one slice at the same time, using only state from the start
   of the sub-step.
4. **Conflict resolution** (2.4) over the new positions and the movement edges.
5. **Contact list.** Each pair of hostile units that ended on the same tile, swapped tiles, or where
   one side has an engaging stance and the other is adjacent, becomes a `Contact`. Contacts on the
   same tile or adjacent tiles merge into one battle (more than two units join).
6. **Battles.** For each contact, build a `BattleSetup` from both units' composition (infantry,
   cavalry, artillery, soldier level, gunpowder level, terrain) and run it:
   - **Auto-resolve**: call the battle sim headlessly (`sim.rs` with a simple AI on both sides) using
     the turn seed. This is deterministic.
   - **Play**: switch to `BattlePending`. Start the battle view (move it into the main binary, or
     launch `battle` with a setup JSON through `api.rs`) and read back the result.
   - The result gives losses, the winner and retreats, and is applied to both units.
7. **Logging.** Every sighting, contact and battle is recorded in the `ReportLog` with its day and
   sub-step.

The economy then runs its `D` ticks (2.5 / section 4). Economy steps and movement days can be
interleaved day by day, so that army upkeep, supply and wartime upkeep (×2 outside the borders)
follow where the units actually are.

### 2.4 Conflict rules
- **Same destination tile, hostile units:** both enter and a battle happens on that tile. Neither side
  is the "attacker" for terrain-bonus purposes: whoever was there at the start of the sub-step gets
  the defender bonus, and if neither was, nobody gets it.
- **Same destination tile, friendly units:** allowed up to a stack limit (for example 3 battalions per
  tile). Over the limit, the lower-priority unit waits one sub-step.
- **Crossing paths (A→B while B→A):** counts as contact on the edge. The battle is resolved at the
  midpoint and placed on the tile of the unit with the higher remaining movement points.
- **Passing within detection without sharing a tile:** no battle unless one side is
  `EngageOnContact`. Then it closes in during the next sub-step, and the other side may try to evade.
- **Zone of control:** a battalion projects ZoC onto adjacent tiles. Entering an enemy ZoC costs all
  remaining movement for that sub-step. Explorers and small detachments do not project ZoC.
- **Evasion roll** (AvoidContact, or a weaker unit that has detected the enemy first):
  `p = clamp(0.5 + 0.1*(evader_detect - pursuer_detect) + 0.15*(evader_speed - pursuer_speed) + terrain_cover, 0.1, 0.9)`.
  If it succeeds, the evader moves one tile away and no battle happens. If it fails, the battle
  happens and the evader suffers a −1 morale or defence penalty. Rolls use the turn RNG
  (deterministic seed).
- **Pursuit:** after a battle, the winner with EngageOnContact or Intercept may pursue a retreating
  loser if it has movement points left. Cavalry adds pursuit damage (a fraction of the loser's
  remaining strength). At most one pursuit per battle per day.
- **Bounce (Diplomacy-style) for cities:** two hostile armies that order themselves into an empty
  enemy city in the same sub-step fight first. The winner enters, and the loser stays outside.

## 3. Fog of war and reports

### 3.1 What the player sees during planning
- **Own units:** exact positions and exact strength.
- **Currently detected enemies** (inside detection at the end of the last turn): the position is
  exact, but strength is shown as a **range**. The range narrows with explorer level
  (`±40%` with no explorer, `±20%` with an L1 explorer, `±10%` at L3), for example "≈ 2-3 battalions,
  cavalry seen".
- **Last-known positions:** a faded ghost counter at the tile where the enemy was last seen, with an
  age label ("4 d"). An **uncertainty circle** of radius `age_days × estimated speed` (clipped by
  terrain) surrounds it. The ghost becomes more transparent as the circle grows, and is dropped after
  30 days.
- **Scout reports:** the explore orders of explorers produce text entries, for example "Column of
  perhaps 800 foot moving north along the river, day 12".
- **Terrain fog:** unseen tiles are dark. Seen but not currently watched tiles are desaturated and
  show the last known buildings.

### 3.2 End-of-turn despatches screen
A modal "Despatches" sheet, styled as letters on the desk. Each entry shows a day stamp, a category
icon and a "locate" button that centres the map on the event:
- **Battles:** where, who, losses on both sides, the outcome, and whether there was a retreat or
  pursuit. A "Replay" button opens the battle sim log if one exists.
- **Sightings:** new contacts and lost contacts.
- **Orders completed or failed:** "3rd Battalion reached Fort Royal", "Intercept abandoned: target
  lost", and "Building X could not start: insufficient metal (refunded)".
- **Construction:** completed buildings and upgrades.
- **Economy summary:** net change per resource over the turn (the 6 bar values from
  HUMAN_TIME.md), plus warnings such as starvation or "the treasury lasts N days".
- Filters (military / economy / all) and a "don't show economy-only reports" option.

Optionally, **delayed reports**: events far from the capital arrive after `distance / courier_speed`
days. This fits the theme well but should be optional, because it adds confusion. Ship it as a
"Realistic despatches" game option.

## 4. Buildings: planned and committed
- **Planned (Planning phase):** placing a building creates a `PendingBuild` with a ghost icon and a
  breathing yellow border. Its cost is **reserved** at once: it is deducted from the *available*
  figure in the resource bar, displayed as `stock (−reserved)`, but stays in the stock. This stops the
  player from double-spending across several pending orders.
- **Cancel or undo before End Turn** releases the full reservation. Pending orders can be
  re-ordered, which sets their priority.
- **Commit (start of execution):** each build in priority order checks the actual stock and pays. A
  check can fail because upkeep or another earlier-day event ate the stock. A failed build is
  dropped, its reservation released, and a despatch logged. It is not carried to the next turn
  unless "retry next turn" was ticked.
- **Construction time:** the building becomes real at the start of execution if build time is 0.
  If it has a build time, it shows a scaffold through later turns ("under construction 3/10 d"). The
  economy rules decide which; this design only needs a `ready_on_day` field.
- **Production:** existing buildings produce during each economy tick of the turn, as now. A building
  completed on day k of the turn produces from day k+1.
- Upgrades use the same pending flow with the same pulsing border, shown on the existing building.

## 5. UI spec
- **Planned path:** reuse `draw_marquee`, the animated dashed line, in **pale gold** for planned
  orders. A small tick mark shows where each turn's movement ends, for example "turn 1 ends here" at
  5 days. Path colour shows the stance: gold = Hold, red = Engage, blue = Avoid, grey = Ignore. A
  flag icon marks the destination, with the order glyph (anchor for Hold, crossed swords for Engage,
  eye-slash for Avoid, loop for Patrol).
- **Committed or executing path:** a solid line that is used up as the unit walks.
- **Pending building:** the building sprite drawn semi-transparent with a yellow `#F2C230` border
  whose alpha follows `0.45 + 0.35*sin(t*2π/1.6s)`, plus a small hourglass badge. The pulse must be
  slow and soft so that many pending orders do not flicker.
- **Order panel (right side, collapsible):** a list grouped by Military / Construction. Each row
  shows the unit or building icon, a short text ("Move → Fort Royal, Avoid, retreat 40%"), an ETA in
  turns, and buttons for edit, cancel, and up/down for priority. Clicking a row selects and centres
  that unit.
- **Order editor:** after a destination is chosen, a small radial menu or popover at the General sets
  the order type, stance and retreat threshold. The defaults are remembered per unit.
- **End Turn button** (replaces or sits beside [Next tick], bottom-right):
  - `Ready`: shows "End Turn (5 d)". A badge shows the number of pending orders.
  - `Warning`: amber, when idle units have no orders or a reservation exceeds the stock. Hovering
    lists the issues. Clicking still works, and shift-click skips the warning.
  - `Executing`: disabled, shows "Day 3/5…" with a skip-animation button.
  - `BattlePending`: replaced by "Resolve battle: Auto / Command".
  - `Report`: hidden while the despatches are open.
- **Keyboard:** Enter = End Turn, Ctrl+Z / Ctrl+Y = undo / redo of orders, Esc = cancel the order
  being placed.

## 6. Pacing: days per turn and the economy
**The conflict.** The economy is calibrated so that 1 tick = 1 day. City Hall L2 takes about 721
ticks and the L4 anchor about 17,455 ticks (≈48 years). HUMAN_TIME.md already measures a cost of
several seconds per [Next tick] cycle. If one End Turn = 1 tick, reaching L2 alone takes 721 turns,
each with planning. That is unplayable. On the other side, if 1 turn = 30 days, an army marches
about 30+ tiles blind, which is too coarse for the military game.

**Fix: decouple the strategic turn from the economy tick.**
- Keep `1 economy tick = 1 day`, so all balance tables in ECONOMY.md stay valid.
- One turn runs `D` economy ticks. Inside the turn, movement and economy are interleaved day by day.
- **D is variable:**
  - **Campaign turns:** `D = 5` by default (choices 1/3/5/7). This applies whenever any unit is
    outside its own borders, any enemy is detected, or a battle is pending.
  - **Peacetime turns:** `D = 30` (one month). The player can also choose "advance until event",
    which runs until a build finishes, an upgrade becomes affordable, an enemy is sighted, or a stock
    warning fires (the event-driven option already planned for the player).
- With these settings, L2 at day 721 takes about 24 monthly turns in peace instead of 721 clicks.
  The 48-year anchor takes about 580 monthly turns in pure peace, which is still long. The ECONOMY.md
  suggestion to raise `MIGRATION_PER_POP` or lower `UPGRADE_COST_MULT` remains the lever for overall
  game length. This design does not depend on that choice.
- **Movement speed:** tune it so that a battalion covers about 2-3 grassland tiles per day. A 5-day
  turn then moves about 10-15 tiles, which is meaningful but leaves room to react at least once
  before most engagements.
- Update `human_time.rs`: replace the [Next tick] cycle count with turns, i.e.
  `ticks_per_click = D`. That parameter already exists in the time-to-L2 function, so the model can
  measure the gain directly.

## 7. Implementation plan (Rust / macroquad)

### Data structures (new module `src/turn.rs`)
```rust
pub type UnitId = u32;
pub type Tile = (i32, i32);

#[derive(Clone, Copy, PartialEq)]
pub enum Stance { Engage, Hold, Avoid, Ignore }

#[derive(Clone, Copy)]
pub enum RetreatAt { Never, Light, Moderate, Heavy } // 0, 25, 40, 60 % losses

#[derive(Clone)]
pub enum OrderKind {
    Move { path: Vec<Tile> },
    MoveAndHold { path: Vec<Tile>, hold_days: Option<u32> },
    Hold,
    Garrison { city: usize },
    Patrol { waypoints: Vec<Tile>, next: usize },
    Intercept { target: UnitId, max_days: u32 },
    Retreat { to: Tile },
    Explore { center: Tile, radius: i32 },
}

#[derive(Clone)]
pub struct Order { pub unit: UnitId, pub kind: OrderKind, pub stance: Stance, pub retreat: RetreatAt, pub issued_turn: u32 }

pub struct PendingBuild {
    pub city: usize, pub tile: Tile, pub kind: buildings::Kind, pub upgrade: bool,
    pub reserved: [f32; 5],        // [wood, metal, gold, food, goods]
    pub priority: u32, pub retry: bool,
}

pub enum Phase { Planning, Executing { day: u32, sub: u8 }, BattlePending { battle: usize }, Report }

pub struct Sighting { pub unit: UnitId, pub tile: Tile, pub day: u32, pub strength: (f32, f32), pub kinds: u8 }

pub enum ReportKind { Battle { at: Tile, sides: [UnitId; 2], losses: [u32; 2], winner: Option<u8> },
    Sighted(Sighting), Lost(UnitId), OrderDone(UnitId), OrderFailed(UnitId, String),
    Built { city: usize, kind: buildings::Kind }, BuildFailed { city: usize, why: String },
    Economy { delta: [f32; 5] } }
pub struct Report { pub day: u32, pub sub: u8, pub kind: ReportKind, pub delivered_day: u32 }
pub struct ReportLog { pub entries: Vec<Report>, pub last_read: usize }

pub struct TurnState {
    pub phase: Phase, pub turn: u32, pub day: u32, pub days_per_turn: u32,
    pub orders: Vec<Order>, pub builds: Vec<PendingBuild>,
    pub intel: HashMap<UnitId, Sighting>,   // last-known per enemy, per player side
    pub log: ReportLog, pub rng_seed: u64,
    undo: Vec<(Vec<Order>, Vec<PendingBuild>)>, redo: Vec<(Vec<Order>, Vec<PendingBuild>)>,
}

/// Pure, testable resolver.
pub fn resolve_turn(world: &mut World, ts: &mut TurnState, battle: &mut dyn BattleResolver);
pub trait BattleResolver { fn resolve(&mut self, setup: BattleSetup, seed: u64) -> BattleOutcome; }
```

### Phases of work
1. **Refactor units out of `main.rs`** (no behaviour change). Move `General` into `src/units.rs` as
   `Unit { id, side, kind: Battalion|Explorer|Ship|Battleship, tile, composition, attached_explorers, mp }`.
   Move `find_path` and `move_cost` into `src/pathing.rs`. The map-drawing walk animation stays, but
   is driven by a "visual position" that lerps towards the logical tile.
2. **Planning-only movement.** Add `turn.rs` with `Phase`, `Order::Move` and `TurnState`. A click on a
   General and then a tile stores the order instead of setting `General.path`. Planned paths are drawn
   with `draw_marquee` in gold. Add the End Turn button in `ui.rs` / `city_ui.rs` (the [Next tick]
   rect position is reused).
3. **Deterministic resolver plus economy coupling.** `resolve_turn` handles days, sub-steps and
   simultaneous moves. Each day it calls the existing city tick (`city.rs` / `economy.rs`), so D
   economy ticks run per turn. Add unit tests, including a determinism test (same seed gives same
   result) and a regression test that City Hall L2 still arrives on tick 721 when only the economy runs.
4. **Pending builds.** Add `PendingBuild`, reservations shown in the resource bar, priority, and
   cancel/undo. `city_action` in `main.rs` becomes "enqueue" during Planning. The breathing border
   is drawn in `city_ui.rs`.
5. **Enemies, fog of war, intel.** An enemy side with a simple planning AI. Detection radius from
   attached explorers. A visibility grid per side, `intel` ghosts with uncertainty circles, and
   strength ranges.
6. **Contacts and battles.** Stances, ZoC, the evasion roll, crossing and same-tile rules. Expose a
   headless entry point in `src/bin/battle/sim.rs` (move the sim into a library module such as
   `src/battle/` so that both binaries share it, since `#[path]` sharing is awkward). Auto-resolve
   first. "Command" mode launches the battle view and returns a `BattleOutcome`.
7. **Despatches screen, order panel, full order set** (Intercept, Patrol, Garrison, Retreat
   thresholds), and an animation replay of execution.
8. **Pacing and options.** Variable D (campaign / peace / until event), the delayed-reports option,
   and an update to `human_time.rs` with turn-based cycle counts.

### Files that would change
| File | Change |
|---|---|
| `src/turn.rs` (new) | Phase machine, orders, pending builds, resolver, report log |
| `src/units.rs` (new) | Unit model taken out of `main.rs`, including the General |
| `src/pathing.rs` (new) | `find_path` and `move_cost` from `main.rs`, plus ZoC-aware and avoid-aware cost |
| `src/fog.rs` (new) | Visibility grid, detection radius, intel decay |
| `src/main.rs` | Input dispatched by phase, drawing of planned paths, ghosts, End Turn flow; real-time path walking removed |
| `src/city.rs`, `src/economy.rs` | `tick_days(n)` helper, reservation-aware "available" stock, build queue hook |
| `src/city_ui.rs`, `src/ui.rs` | End Turn button states, pending-building border, order panel, despatches modal |
| `src/bin/battle/sim.rs` then `src/battle/` | Headless `resolve(setup, seed)` API shared by both binaries |
| `src/api.rs` | Battle setup and outcome JSON for launching the battle view |
| `src/human_time.rs` | Turn-based time model (`ticks_per_click = D`) |
| `docs/ECONOMY.md`, `docs/HUMAN_TIME.md` | Note that 1 turn = D days. Balance is unchanged. |

## 8. Open questions for the designer
- Should "pause on contact" (interrupting execution so the player can re-order when a *new* enemy is
  detected) be allowed as an easy-mode option? It breaks the "in the dark" fiction but softens the
  main weakness.
- Should courier delay for reports be on by default?
- Stack limits and ZoC strength need tuning in the battle balance (see `BATTLE_BALANCE.md`).
- The logistics/explorer study is not in this repo yet. The detection radius values above are
  placeholders until it lands.
