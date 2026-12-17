# Battle simulator

Separate binary: `cargo run --bin battle` (plain `cargo run` still starts the main game via
`default-run`). Code: `src/bin/battle/{main.rs, sim.rs, draw.rs}`; it reuses `src/art.rs`, `src/api.rs`
and `src/general.rs` read-only through `#[path]`.

## Map
- `blocks_x` Ã— `blocks_y` blocks (default 3 Ã— 9), each block `block_w` Ã— `block_h` squares
  (default 3 Ã— 2 = 6 squares) â†’ 9 Ã— 18 squares.
- Drawn in the game's 2:1 isometric style. The grass is lit from the upper left, the block borders are darker,
  and an earthen slab edge shows at the front. Team 1 (blue) deploys at y = 0 (upper-right edge) and Team 2 (red) at the far end.
  Each team has a flag and a General (from `general.rs`) beside its end of the field. The active side's General
  shows a selection ring. Note that `general.rs` only has the blue French figure, so both ends use it.

## Units
| type | squares | default budget | max travel | max attacks | range |
|---|---|---|---|---|---|
| infantry | 1 | 3 (`inf_budget`) | 1 | 1 | 1 (`inf_range`) |
| cavalry | 2 along Y | 4 (`cav_budget`) | 2 | 1 | 1 (`cav_range`) |
| artillery | 2 along Y | 1 (`art_budget`) | 1 | 1 | `art_min_range`(2) â€“ `art_range_g<gunpowder>` (6/7/8/9) |

Soldier level (per team) sets HP/offense/defense: L1 2/1/0, L2 3/2/1, L3 4/3/2, L4 5/4/3 (`lvN_hp/off/def`).
Damage = max(`min_damage`, attacker offense âˆ’ defender defense). A unit at 0 HP is removed.

### Interpretations (all tunable in the Parameters panel)
- **"Total moves" vs travel + attack.** The designer's totals (3 / 4 / 1) do not equal travel + attack.
  Each unit type therefore has four separate limits: a **move budget** (`*_budget`), a **max travel** (`*_travel`),
  **max attacks** (`*_attacks`), and two order flags (`*_attack_after_move`, default 1, and
  `*_move_after_attack`, default 0). Every travel square and every attack costs 1 from the budget and
  1 from the team pool. With the defaults, infantry can travel 1 and then attack once, and cavalry can travel
  2 and then attack once. The budget numbers are kept as given, so the travel and attack caps are the real
  limit. Artillery has a budget of 1, so it can travel 1 **or** attack, not both.
- **Travel.** By default units travel in 4 directions and range is Manhattan distance (`diagonal` = 0).
  Set `diagonal` = 1 for 8-way travel and Chebyshev distance. Units cannot pass through other units.
  A 2-square unit moves as a whole, and its head square must fit. Distance between units is the minimum
  over their occupied squares.
- **"Adjacent" melee** means range 1. Infantry range is tunable (`inf_range`), so it can work as a musket range.
- **Team leadership pool** (`tN_leadership`) is refilled at the start of that team's turn. Unused points are lost.
- **Deployment.** Units deploy automatically, filling rows from the team's edge. Artillery goes in the rear rows,
  then cavalry, then infantry in front, within `deploy_rows` squares (capped at half the map).
  Units that do not fit are reported in the log.
- **Live parameter changes.** Offense, defense, range and move changes apply immediately. Current HP is not
  rescaled. Changes to map size, counts and deployment apply at the next Start or Reset.
- **Ending.** A team wins when the other team has no units left. After `max_turns` (default 200) the battle
  is a draw, which guards against an AI stalemate.
- **AI (greedy).** The AI acts with artillery first, then cavalry, then infantry. A unit with an enemy in range
  attacks the enemy with the lowest HP. Otherwise it moves to the reachable square that most reduces its distance
  to a firing position. For artillery this also means stepping back out of its minimum range. When no unit can act, the turn ends.

## Nations
Each team may pick a nation (Setup screen: click the team's **Nation** button to open a picker dialog
listing every nation plus **Default** and **Random**). A nation sets the soldier's uniform color, plume
and procedural flag art, and layers a flat (hp, offense, defense) modifier on its soldiers' base stats
(`sim::nation_mods`); the two teams' cross-belt is always red (Team 1) / blue (Team 2) regardless of
nation, so the sides stay easy to tell apart. The two teams may not share the same nation: picking a
nation that the other team already has bumps the other team to a random different nation.

Nations: Spain, Portugal, Great Britain, France, Dutch Republic, Denmark-Norway, Sweden, Prussia,
Russia, Native. The AI Script selector (also Setup screen) opens the same kind of picker, listing all
12 AI styles plus **Random**.

## Controls
- **Setup screen:** enter per-team leadership moves, infantry, cavalry, artillery, soldier level and
  gunpowder level, then click **Start battle**.
- **Battle:**
  - Click a unit of the active team to select it. Pale squares show where it can move, red shows enemies it
    can attack, and a faint red band shows the artillery range.
  - Click a pale square to move, or a red enemy to attack.
  - Right-click or Esc deselects.
- **Top bar:** each team's moves left and unit count, **AI T1/T2** toggles, **Auto-battle** (plays both
  sides quickly until the end; click again to stop), **End turn** and **Reset** (back to setup with the remembered values).
- **Parameters panel** (right side, can be collapsed with x, scrolls with the mouse wheel):
  - Contains every variable.
  - Click a field and type. Changed fields are shown in amber.
  - **Apply Values** or Enter validates and applies the values, then saves them to `battle_params.ini`
    in the working directory. The file is loaded at startup.
  - **Defaults** fills the panel with the default values.
- A victory dialog shows the winner and has a **Reset** button.

## Control API (127.0.0.1:7879, GET, JSON)
| endpoint | effect |
|---|---|
| `/state` | screen, turn, active team, both pools, winner, selection, grid size, every unit (id, team, type, hp, max_hp, off, def, x, y, len, range, moves_left, travel_left, can_attack) |
| `/setup?t1_infantry=..&t2_level=..&start=1` | set any parameter keys (and the `1_infantry` form), save, then start the battle (`start=0` to only set) |
| `/click?x=&y=` | simulated screen click (UI buttons + map) Â· `/click?gx=&gy=` grid click |
| `/select?id=` Â· `/reachable?id=` | select a unit Â· list its reachable squares `[x,y,cost]` and target ids |
| `/move?id=&x=&y=` Â· `/attack?id=&target=` | act with a unit of the active team (x, y = head square) |
| `/end_turn` Â· `/ai_turn` Â· `/auto` | end turn Â· let the AI play the active turn Â· auto-play to the end |
| `/reset` | back to setup |
| `/param?key=&value=` | set + save a parameter (omit `value` to read it) |
| `/edit?key=&value=` + `/apply` | type into the panel buffer, then press Apply Values |
| `/grid_to_screen?gx=&gy=` | screen px of a square centre |
| `/screenshot?path=` Â· `/wait?frames=` | save a PNG of the next frame Â· reply after N frames |

## Block movement (default since the block-movement change)
- `move_by_block = 1`: a travel step moves a unit into a neighbouring **block** (4-way, or 8-way with `diagonal = 1`), costing 1 move and 1 leadership. The player clicks any free square inside a reachable block to choose the slot.
- A unit's footprint must lie inside one block (cavalry/artillery use 2 vertical squares of a 3x2 block). A block without room for the unit is not a valid destination.
- Units can march through empty or friendly blocks, but not through a block containing enemies.
- `range_in_blocks = 1`: attack ranges are measured in blocks. Infantry/cavalry hit enemies in the same or an adjacent block (range 0-1); artillery range 2-6..2-9 is in blocks.
- Set either flag to 0 to return to square-by-square movement/range.

## Block attacks
- `block_attack = 1` (default): clicking any enemy targets that enemy's whole **block**. The damage is handed out automatically to the soldiers standing in it: nearest to the attacker first (ties: lowest HP, then lowest id).
- `overflow = 1` (default): a soldier only absorbs damage up to his remaining HP; the rest carries on to the next soldier in the block, so one strong volley can hurt or destroy several units.
- `art_splash = 1` (default 0): artillery hits **every** enemy in the target block for full damage (canister / roundshot ploughing through a packed formation).
- Example: L3 infantry (offense 3) vs L1 (HP 2, defense 0) in a block of three -> first soldier takes 2 and is destroyed, second takes 1.

## Concentrated volleys (multi-select)
- Click a unit to select it, then **Shift-click or Ctrl-click** more of your units to add them to the group (Shift/Ctrl-click again removes one). Group members glow gold.
- With 2+ units selected, click **any square of a block holding enemies** to fire a volley at that block.
- Only units that can actually fire take part: target block within their range, an attack and a move left, and leadership left in the team pool (first selected first). The others are dropped from that volley and **spend nothing**.
- The participants' damage is added up and handed out over the soldiers in the block (nearest first, overflow to the next). With `art_splash = 1`, each gun's damage hits everyone in the block instead.
- Each participant spends 1 move and 1 leadership. After the volley the group keeps only members that can still act.
- API: `/select?id=&add=1`, `/shift?on=1|0` (acts like holding Shift for `/click`), `/volley?ids=1,2,3&target=<enemy id in the block>`.
- Example (tested): artillery #1 and #2 in range + cavalry #3 out of range, target block (0,7): `art#1+art#2 volley block (0,7) [2 dmg]: #14 -2 destroyed (out of range / no moves: #3)`; pool 6 -> 4, cavalry #3 kept all 4 moves.

## Sounds
- **Samples** live in `assets/sfx/<slot>_<1..4>.wav` (16-bit mono PCM, 22.05 kHz). All of them are synthesized procedurally and deterministically by `cargo run --bin sfxgen` (`src/bin/sfxgen.rs`). Nothing is downloaded or licensed. Re-running the generator gives byte-identical files.
- **Slots** (9): `infantry|cavalry|artillery` Ã— `walk|attack|die`, each with 4 variants:
  - infantry walk: massed boots in step plus gear rattle. Variant 3 adds a distant drum, variant 4 a closer drum roll.
  - infantry attack: flintlock volleys (click, pan flash, ignition delay, crack, echo). The variants are a tight volley, a ragged ripple, a single musket and two ranks.
  - infantry die: a formant-synthesized cry or groan, a body thud and a dropped musket.
  - cavalry walk: trot, canter, walk and road trot, with tack jingle and snorts.
  - cavalry attack: gallop with a sabre draw, shout and clash, a carbine, sabre clashes, or a pistol and clash.
  - cavalry die: a formant whinny or scream with rider and horse falls.
  - artillery walk: carriage creak, rumble and chains, horse teams or crew grunts.
  - artillery attack: cannon of different calibres, a distant whistle and impact, or a two-gun battery.
  - artillery die: explosion, timber splintering, iron clang, debris and crew cries.
- **Levels:** every file is peak-normalized to -1 dBFS and roughly loudness-matched, with fade in and fade out.
- **When sounds play** (detected each frame by comparing units with the previous frame, so mouse, API and AI actions are all covered):
  - a moved unit plays the walk slot for its type;
  - a unit whose attack count rose plays the attack slot for its type;
  - a vanished unit plays the die slot for its type.
  Within a frame, each slot plays at most once, so a volley of 5 infantry plays one infantry attack sound.
- **Sounds window:** open it with **Sounds** in the top bar (also on the setup screen). It lists one row per slot. Each row has radio circles to choose the sample and **> 1..4** buttons to audition each sample. The audition buttons play even when sound is off.
  - The window also has **Sound: on/off** and a volume control (âˆ’/+ or click the bar).
  - **Save** writes `battle_sounds.ini` (working directory; it is loaded at startup and defaults to sample 1 everywhere, on, 80 %).
  - **Cancel** restores the previous choice.
  - The window is modal.
- **API:**
  | endpoint | effect |
  |---|---|
  | `/sounds` | slots, available files, choice, enabled, volume, window open, `played` count, `last_sounds` |
  | `/sound_play?slot=infantry_attack&n=3` | audition a sample |
  | `/sound_choose?slot=infantry_attack&n=3` | choose a sample (not saved yet) |
  | `/sound_set?enabled=0\|1&volume=0..1` | set sound on/off and volume |
  | `/sound_save` | write `battle_sounds.ini` |
  | `/sounds_window?open=1\|0` | open or close the window (closing = Cancel) |

  `/state` also contains `last_sounds` (newest last; `name(muted)` when sound is off; `audition:` for previews).
- `BATTLE_API_PORT=<port>` env var moves the control API off 7879 (e.g. to run a second instance).

## Your own sound files (sounds/sounds.ini)
- Put your sound files and `sounds.ini` together in the `sounds` folder (project folder, next to battle_params.ini). The battle program creates an empty template listing every key on first start.
- Formats: **.wav** (PCM 8/16-bit) and **.ogg** (Ogg Vorbis). MP3 is not supported - convert to OGG or WAV.
- Keys: `{infantry|cavalry|artillery}_{attack|move|hurt|die}_{1..4}=file.wav` (paths relative to the folder; absolute paths work).
- Events: attack = a unit fires/charges (one sound per unit type per volley), move = a unit changes position, hurt = HP dropped but survived, die = unit destroyed.
- Each event plays one of the slot's loaded variants at random (Sounds window: Random/Picked toggle). A slot with no keys set uses the built-in generated samples (assets/sfx; none for hurt); once any variant of a slot is set, only your files are used.
- Edit the file, then press **Reload** in the Sounds window (or restart). Problems (unsupported type, missing file, undecodable) are shown in the window and printed to the console; API: `/sounds` (`errors`, `files`), `/sound_reload`.

## Battle music (sounds/battle-music)

Each battle plays a loop: **part 1** a nation track (`<nation>-NN.ogg`, nation from `music.ini`, or random per battle) then **part 2** an orchestral war track (`battle-music-NN.ogg`), then back to part 1, and so on. Part 1 alternates between the nation's first two tracks every loop (track 1, track 2, track 1, ...); part 2 is chosen at random (no immediate repeat).
There is no fade-in; every track starts at full volume. Part 1 is hard-capped at `nation_max` (20 s) before it fades out; part 2 is cut `cut_early` (5 s) before its real end. Either way the fade-out lasts `fade_out` (3 s).
Settings: `sounds/battle-music/music.ini` (nation, volume, enabled, nation_max, fade_out, cut_early). Files must be audio-only Ogg Vorbis (convert with `ffmpeg -i in.mp3 -map 0:a:0 -vn -c:a libvorbis -q:a 5 out.ogg`; files with cover art are refused).
API: `/music`, `/music_set?nation=&volume=&enabled=&nation_max=&fade_out=&cut_early=&save=1`, `/music_skip`.

## Group march and random damage spread

- **Group march:** with 2+ units selected (Shift/Ctrl-click), click an empty square in a block with no enemies. Each selected unit that can reach that block and finds room takes the nearest free slot in it. Units that can't reach it are dropped and spend nothing. API: `/group_move?ids=1,2,3&bx=&by=`.
- **Random spread (`random_spread`, default 1):** a volley's combined damage is dealt 1 point at a time, each point to a random soldier still standing in the target block. Set it to 0 to go back to nearest-first with overflow. Artillery splash (`art_splash`) is unchanged.

## Straight-line artillery and spent units

- **`art_straight` (default 1):** artillery can only fire at a target in the same block column or the same block row as itself, never diagonally. The red range band on screen follows the same rule.
- **Move pips:** a row of pips under each active unit's HP plaque shows its move budget. Gold pips are moves still available; hollow pips are moves used.
- **Spent units:** a unit with no moves left (it can neither travel nor fire) gets a grey wash and can't be selected by click or by `/select`. A unit that is already in a group can still be Shift/Ctrl-clicked to remove it from the group.

## Per-type soldier stats

These replace the old shared `lv{L}_hp/off/def` keys. They come from docs/BATTLE_BALANCE.md.
- **Keys:** `inf_lv{1-4}_hp|off|def`, `cav_lv{1-4}_hp|off|def`, `art_lv{1-4}_hp|off|def`.
- **Damage per shooter** = `max(shooter offense âˆ’ defense of the clicked target's type, min_damage)`. A volley adds up every shooter's damage and spreads it at random over the soldiers in the block (`random_spread`).
- **Defaults (hp/off/def):**

| Type | L1 | L2 | L3 | L4 |
|---|---|---|---|---|
| Infantry | 4/2/0 | 5/3/0 | 6/3/1 | 7/4/1 |
| Cavalry | 6/4/0 | 7/5/0 | 9/6/0 | 11/7/1 |
| Artillery | 3/4/0 | 4/5/0 | 5/6/0 | 6/8/0 |

## Direct hits for infantry and cavalry (`direct_hits`, default 1)

In a volley, each infantry or cavalry shooter picks one random soldier still standing in the target block. It deals its full damage to that soldier: its own offense minus that soldier's defense, with a minimum of `min_damage`. Damage left over after a kill is wasted. Artillery still spreads its damage 1 point at a time at random (`random_spread`). Set `direct_hits` to 0 to make every type spread its damage.

## Accuracy roll (one variable per type)

Every shooter rolls an accuracy percentage between `{inf|cav|art}_acc_min` and `_acc_max`. It then loses `acc_falloff` percentage points for each block of distance beyond the first. Final damage = **round up(max damage Ã— accuracy)**. A roll of 0% or less is a miss, and any positive roll deals at least 1.

Defaults:
- infantry âˆ’20..110%: about 15% misses;
- cavalry 0..120%: misses almost never;
- artillery âˆ’30..120%: about 20% misses up close, more at range;
- `acc_falloff` 5 percentage points per block.

To make a type miss more often, lower its min; to give it bigger lucky hits, raise its max. Every value can be edited in the Parameters panel.

## Unit art and action animations

- **Infantry:** one soldier per unit.
- **Artillery:** a bronze gun about twice its old size, with one gunner holding a linstock.
- **Animations:** they play automatically, whatever triggers the action (click, AI or API).
  - **Firing:** infantry levels the musket, with a pan flash, muzzle flash, sparks and a drifting black-powder smoke cloud. Cavalry gallops forward with a sabre-cut arc and dust. Artillery shows a vent flash, recoils, and throws out a big muzzle blast and smoke cloud.
  - **Hurt:** a red flash, knock-back and shudder. Cavalry also rears.
  - **Dying:** the soldier staggers and topples. A horse collapses and throws its rider. A wrecked gun droops on a broken wheel, still smoking. Each then fades out after about 2 seconds.

## Melee strike sound (`melee_strike`)

When an infantry or cavalry unit attacks an enemy at block distance 0 (same block: bayonet
or sabre), the battle plays the `melee_strike` slot instead of that type's gunfire
`*_attack` sound. Artillery always keeps its gun sound. Detection is in `Sfx::observe`
(src/bin/battle/sound.rs): the enemies hit that frame (HP dropped or removed) are checked
against the attacker's block; on a miss, any enemy sharing the attacker's block counts.
The slot (keys `melee_strike_1..4` in sounds/sounds.ini) is shared by both types, shown in
the Sounds window and listed by `/sounds`. `cargo run --bin sfxgen` synthesizes four steel
clash variants (swish, sharp transient, two inharmonic ringing blades ~0.4-0.8 s, scrape;
variant 3 adds a parry-riposte) to assets/sfx/melee_strike_N.wav and copies them to
sounds/melee_strike_N.wav.
## Deployment and reserves

Designer's reserve rule (see BATTLE_STRATEGY.md 3a/3b). Flow: Setup -> **Deploy >** -> deployment screen -> **Start battle**.

- Row 1 = the block row at a team's own edge, row 2 = the block row in front of it. Before the battle each side places units in rows 1-2; anything not placed stays in **reserve**. Cavalry/artillery (2 squares) must fit inside one block.
- Deployment screen: reserve tray per team (left). Click a reserve unit (gold), then a gold-marked square to place it; click a placed unit to send it back. **Auto placement** (per team in the tray, or both in the top bar) and **Start battle**. AI-controlled teams auto-place when the screen opens.
- Auto placement: keeps `reserve_frac` of inf+cav (weakest HP first, capped by `reserve_max_frac`) in reserve; guns go to row 1 on the lanes with the most enemies in straight-line range (centre and spread across block columns if none are visible yet); infantry screens row 2 in front of the guns, then the centre; cavalry takes the wings of row 1 (row 2 if full).
- In battle: the active side may place reserves only on free row-1 squares (tray -> highlighted square). Default: free (`place_cost` 0), no per-turn cap (`place_per_turn` 0), and the unit acts at once (`place_acts_immediately` 1) - in practice only guns can fire from row 1. Optional `no_place_adjacent_enemy` forbids placement in/next to an enemy-held block. Units on the field cannot return to reserve.
- **Auto reinforce** toggle per team (tray): at most one placement per turn - a gun when a row-1 slot has an enemy in its lane; otherwise inf/cav (strongest first, in front of guns) when the field is empty, losses reach `reserve_commit_loss` (0.25), guns are unscreened in rows 1-2, or the enemy has more inf+cav on the field. AI teams always auto reinforce.
- A side with only reserves left is still alive (victory check counts reserves). `reserve_max_frac` is checked at Start battle.
- The engine and lab call `Battle::new` directly, which still deploys everything (reserve empty, auto reinforce off), so auto-resolve results are unchanged.
- API: `/begin_deploy`, `/setup?...&deploy=1` (enter deployment; without `deploy=1` /setup starts immediately as before), `/deploy?id=&x=&y=` (deployment: place/reposition; battle: reserve -> row 1), `/undeploy?id=`, `/auto_place?team=` (omit = both), `/reserve[?id=]` (list, plus valid squares for `id`), `/auto_reinforce?team=&on=`, `/pick?id=` (UI pick, for screenshots), `/start_battle`. `/state` has `screen` ("deploy"), `deploying`, `reserve`, `auto_reinforce`, `placed_turn`, `picked`. `/auto` from the deploy screen starts the battle and turns auto reinforce on for both.
