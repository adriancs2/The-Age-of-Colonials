# Campaign map (engine wired to the UI)

`age_of_colonials.exe` now runs: **start screen -> campaign map**. The old map/city prototype is still available with `age_of_colonials.exe --poc`.

## Flow

1. **Start screen.** Pick a nation (5 major powers or Native) and press Start. The choice is saved in `settings.ini` as `nation = ...`.
2. **Campaign map.** This is `src/campaign_ui.rs`, driving `age_of_colonials::engine::World`. The world is the settler-start scenario on a 48×28 map. You are side 0 against an AI rival: Britain, or France if you play Britain.
3. **Planning phase.** Click your Settler, battalion or city to select it.
   - **Settler:** click a tile to travel there; **Found city here** (or `F`) founds the city; **Suggest a good site** picks the best spot within 6 tiles.
   - **Battalion:** click a tile to march there (engage on contact, retreat at moderate losses); **Hold position** stops it.
   - **City:** click a building to plan it, or Shift-click to upgrade the lowest one. Planning reserves the cost, and the building is built at End Turn. Pending builds breathe yellow on the button and around the city on the map. The city panel also has buttons for Fort training (+5 inf / cav / art; Native has no artillery), Train Settler and Promote General.
   - **Auto-plan** (top bar) fills the planning phase at once with `engine::ai::auto_plan_player`. It plans, in order:
     1. A Fort if the city has none; otherwise it saves up for one.
     2. Gunpowder: a Powder Mill beside the Fort, then its upgrades. A Powder Mill unlocks artillery.
     3. The city governor's builds and upgrades, including raising the City Hall.
     4. Fort training and general promotions.
     5. Port trade with the motherland, plus roads and road cargo between cities.
     6. Settlers.
     7. General upgrades.

     It never gives battalions orders. A box lists what was planned. **Undo** removes planned builds one at a time. **Cancel auto-plan** restores everything to how it was before the auto-plan.
   - **Budget & income** (city panel) opens the City Hall budget for the coming turn.
     - **Table:** one row each for population, gold, wood, metal, food and goods, showing production, expenses, current stock and next-turn balance.
     - **View details** itemizes a row:
       - Plus: each building's output (staffing and nation modifiers noted) and trade deliveries.
       - Minus: building upkeep, civilians, garrison and explorers, planned builds, Fort training, and trade exports and purchases.
     - **Never negative:** a stock that would go below zero stops at 0. The row then says what happens, such as starvation or gold costs waiting. The model is `engine::budget::city_budget`.
   - **Army & battalions** (city panel) opens the army dialog.
     - **Left side:** battalions in the city, the depot by arm and level, the training queue (+5 buttons), and the city's battalions in the field.
     - **Raise new battalion** promotes a general. If the depot is empty, the best infantryman of a garrison battalion steps out to become him.
     - **Battalion editor:** moves soldiers between the depot and the battalion (±1/±5, or fill the 24:3:3 mix), and sets stance and retreat.
     - **March out** selects the battalion so you can click a tile or an enemy city. **Attack the nearest enemy city** orders the march with Engage stance.
   - **Auto-persist** auto-plans immediately and again at the start of every turn. You review the plan and press End Turn yourself.
   - **Save / Load** (top bar, planning phase only). The whole campaign is kept in one slot, `saves/campaign.sav`: the engine world plus your placed building tiles, turn length, auto-persist and camera. The start screen offers **Load saved game** when a save exists.
   - **Packing a battalion** (Army dialog, battalion editor). A battalion is one unit on the map, drawn as its General, and it carries:
     - its soldiers, moved in from the depot
     - wagons, the logistics tail: 0-12 drivers, which load food rations and powder when the battalion leaves the city. The editor shows the march range in days and what the city pays.
     - embedded explorers from the city's pool
4. **Tactical battles.** When a battle pauses the turn, **Tactical Battle** writes `battles/scenario.ini` from the battalions involved:
   - soldiers per arm
   - best soldier level
   - leadership from the generals
   - gunpowder level from the side's Powder Mill

   It then opens `battle.exe --scenario … --result …` straight onto the battlefield, with no setup screen. You command team 1 and the AI commands the enemy. When the battle ends, **Return to campaign** writes `battles/result.ini` (winner and survivors per arm). The campaign applies it to the real figures (`World::resolve_pending_battle_tactical`) and the turn continues. Auto-Resolve stays available instead.
5. **End Turn.** The engine executes the turn (5 days at war, 30 in peace) with all sides moving at once, and the AI plans its own turn. The **Despatches** window lists that turn's reports; Continue (or Enter) returns to planning.

## On the map

- **Units and cities:**
  - Units wear their nation's coat colour.
  - Each battalion shows its figure count with an HP bar.
  - City areas are outlined: gold for your cities, red for the enemy's.
- **Orders:** planned routes are animated gold dashed lines.
- **Fog of war:** enemy battalions are drawn only while seen. Otherwise a red ghost circle marks the last known position, with its strength range and age ("? 12-18  7d ago").

## Control API (port 7878, grid coordinates)

Start screen endpoints: `/start_screen`, `/pick?nation=`, `/start`.

Campaign endpoints:

| Endpoint | What it does |
|---|---|
| `/state` | Current game state |
| `/click?x=&y=[&button=right]` | Click a tile; right button deselects |
| `/tile?x=&y=` | Terrain of a tile and whether a city can be founded there |
| `/found` | Found a city with the selected Settler |
| `/suggest_site` | Best city site near the selected Settler |
| `/build?kind=farm` | Plan a building in the selected city (keys like `metal_mine`) |
| `/place?kind=&x=&y=` | Plan a building of the selected city on tile x,y (same checks as clicking the map) |
| `/save[?path=]`, `/load[?path=]` | Save or load the campaign (default `saves/campaign.sav`) |
| `/tactical` | Open the paused battle in the battle scene |
| `/budget[?city=]` | Budget report as JSON (rows, sections, items) |
| `/dialog?name=budget\|army\|close[&row=][&bat=]` | Open or close a City Hall dialog |
| `/battalion_new` | Raise a new battalion in the selected city |
| `/battalion_assign?bat=&kind=&n=` | Move soldiers: n > 0 depot → battalion, n < 0 back to the depot |
| `/battalion_attack?bat=` | March on the nearest enemy city (Engage) |
| `/auto_plan` | Run the auto-planner now (returns its summary lines) |
| `/cancel_auto_plan` | Restore the state from before the auto-plan |
| `/auto_persist?on=1\|0` | Toggle auto-plan every turn |
| `/undo` | Undo the last planning action |
| `/resolve` | Auto-resolve a paused battle (moderate retreat) |
| `/select_bat?id=` | Select one of your battalions (also works for one hidden in a city) |
| `/train?kind=&n=` | Order Fort training in the selected city |
| `/end_turn` | Execute the turn |
| `/report` | Despatch lines of the last turn |
| `/close_report` | Close the despatches |
| `/ascii` | ASCII map from your side's view |
| `/centre?x=&y=` | Centre the camera on a tile |
| `/screenshot?path=` | Save a screenshot |

## Known gaps (next steps)

- **City governor:** the economy simulation still auto-builds inside your cities (housing, mills and so on), on top of your planned builds.
- **Unsupplied battalions:** a battalion left outside a city, unmobilised and without wagons, slowly loses figures. Garrison it or send it home.
- **Not exposed in the UI yet:** trade routes, roads, ports, explorers (detach and embed), general upgrades and name editing, stance and retreat choices, turn-length choice, battle replay.
- **Battles:** contact battles are auto-resolved. Opening them in the battle simulator is not wired yet; the Field battle button exists only in `--poc` mode.
