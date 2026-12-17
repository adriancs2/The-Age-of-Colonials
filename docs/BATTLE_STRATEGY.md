# Battle strategy study: depth, AI styles, rule proposals, personalities, general KIA

Tool: `src/bin/battle_ai_lab.rs` (includes `src/bin/battle/sim.rs` unchanged via `#[path]`).
Run with `cargo run --release --bin battle_ai_lab -- [matrix|rules|all] [seeds]`.
The numbers below come from `matrix 12` (19 200 battles) and `rules 6` (11 variants x 3 888 battles).

> **Note (Dec 2026):** battle.exe / battle.wasm retired SimAI (0), Artillery (4), Reservist (8) and
> GunDrop (9) as near-copies of Greedy, Gunline and the baseline scorer (the reserve traits that set
> Reservist and GunDrop apart exist only in this lab). Playable scripts: Greedy 1, Aggressor 2,
> Gunline 3, Flanker 5, Attrition 6, Opportunist 7, General 10, Marshal 11. Gunline and Attrition
> hold in the fog instead of searching; General and Marshal plan volleys (move units in, then fire
> together). The tables below are the lab's original study and still list the old styles.

Experimental rules are **emulated in the lab** through the per-unit `off_mod / def_mod / acc_mod`
fields and move filters, so sim.rs stays as it is. Treat the rule results as a first signal, not proof.

## 1. Verdict: shallow, and the game is basically solved

Today's rules give one dominant plan: **don't be the first to step into enemy reach, then focus fire on whatever is in range**.
Measured: the ranking is **transitive** (0 rock-paper-scissors cycles at >55%), and one trait vector,
"Balanced" (moderate aggression, moderate caution, high focus), beats every other style head to head.
Passive styles draw 40-47% of their games. Going first is **not** an advantage: in mirror matches team 1 wins 34.4%,
team 2 wins 32.8%, and 32.8% are draws.

### Why (concrete analysis of sim.rs)

| aspect | what the rules do | strategic consequence |
|---|---|---|
| Approach dilemma | Inf reach = travel 1 + range 1 = 2 blocks, cav reach = 3, and nobody can move after attacking | Whoever ends a move at distance 2-3 gets shot first. Waiting is never punished, because nothing makes the clock matter (200-turn draw). This causes the big draw rates. |
| Facing / flanks | none; damage ignores direction | The 3-column map has lateral contact all the time, but it means nothing. |
| Terrain | none; every block is the same | Positioning means only distance. |
| Blocks as soak | `direct_hits`: each musket/sabre hits a **random soldier in the block**; artillery spreads 1 point at a time | Packing a block with 4-6 figures spreads incoming hits, so nothing dies. "Focus the weakest" is diluted against packed blocks and works against lone units. It is a defensive trick, but nothing counters it (no splash: `art_splash`=0). |
| Straight-line guns | lanes = same block column or row, range 2..6-9 | It is the only real positional rule. The good gun move is "be in a column with targets". The built-in `ai_step` ignores it (its `ai_score` never checks the lane), so SimAI guns often idle. SimAI is the weakest style at 25%; the same logic with a lane-aware gap ("Greedy") scores 37%. |
| Screening guns | artillery min range 2, nothing stops an enemy walking up to it | Screening works only as a body block (can't pass enemy blocks). It is weak because enemies can walk around in 3 columns. |
| Cavalry | fast (reach 3), off about 2x inf, kills a gun in 1 hit | It is the only "flank" tool. Raiding guns pays a little (Flanker 53%) but gives no decisive edge. |
| Move budgets | inf budget 3 but max spend 2 (travel 1 + attack 1); cav budget 4, spend 3 | The budgets never bind. Only the leadership pool matters. |
| Leadership pool | 9 per turn for 14 units (std mix); inf move+attack costs 2 | This is the only real allocation decision: who acts. The best use is always "attack with whatever is already in range, spend the rest on approach". |
| Concentration vs spread | volleys add no bonus (damage = sum of single attacks) | No reason to coordinate beyond ordinary focus fire. |
| Tempo | no initiative, no reaction fire, no charge bonus | Moving first is a liability (see the approach dilemma). |

Degenerate / dominant moves:
1. **Sit outside reach (2+ blocks for inf, 3+ for cav) and wait.** Two cautious players draw.
2. **Pack blocks** to soak random direct hits.
3. **Guns in the column with the most enemies**, fire every turn. Nothing ever threatens a gun except a cav raid.
4. **Lowest-HP target in range.** It is already the built-in AI's rule and close to optimal.

## 2. Tournament (current rules)

Styles: SimAI = `sim::ai_step`. Greedy = the same rule but lane-aware. The rest are trait vectors (section 5).
"Reservist" and "GunDrop" only differ in reserve traits. With the reserve rule off, Reservist plays as **Balanced** (aggr 0.9, caution 0.5, focus 0.8).
Setup: 8 configs (std 9/3/2, line 12/0/3, horse 6/6/0, guns 6/2/4, each at L1 and L3), 12 seeds, both sides, max 60 turns.

Row score % vs column (win 1, draw 0.5):

| row \ col | SimAI | Greedy | Aggr | Gunline | Artill | Flanker | Attrit | Opport | Balanced | GunDrop | **OVERALL** | draw% | turns | lost own | lost opp |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| SimAI | 50 | 50.0 | 46.9 | 31.2 | 15.1 | 23.7 | 22.1 | 16.4 | 8.9 | 13.5 | **25.3** | 6 | 16.6 | 12.0 | 8.1 |
| Greedy | 50.0 | 50 | 45.8 | 39.8 | 31.0 | 37.5 | 42.7 | 35.4 | 25.5 | 26.6 | **37.2** | 5 | 15.9 | 11.2 | 9.0 |
| Aggressor | 53.1 | 54.2 | 50 | 38.8 | 31.8 | 38.0 | 49.2 | 38.5 | 22.7 | 33.3 | **40.0** | 6 | 16.3 | 10.9 | 9.2 |
| Gunline | 68.8 | 60.2 | 61.2 | 50 | 53.4 | 51.0 | 42.4 | 37.0 | 33.1 | 33.9 | **49.0** | 43 | 37.0 | 7.6 | 7.7 |
| Artillery | 84.9 | 69.0 | 68.2 | 46.6 | 50 | 52.9 | 39.8 | 47.1 | 32.8 | 42.4 | **53.8** | 34 | 31.7 | 7.5 | 8.1 |
| Flanker | 76.3 | 62.5 | 62.0 | 49.0 | 47.1 | 50 | 49.7 | 46.9 | 36.2 | 46.1 | **52.9** | 9 | 18.9 | 9.8 | 9.9 |
| Attrition | 77.9 | 57.3 | 50.8 | 57.6 | 60.2 | 50.3 | 50 | 46.9 | 51.0 | 50.0 | **55.8** | 47 | 39.7 | 5.8 | 8.3 |
| Opportunist | 83.6 | 64.6 | 61.5 | 63.0 | 52.9 | 53.1 | 53.1 | 50 | 47.9 | 52.6 | **59.1** | 14 | 21.7 | 9.1 | 9.9 |
| **Balanced** | 91.1 | 74.5 | 77.3 | 66.9 | 67.2 | 63.8 | 49.0 | 52.1 | 50 | 57.8 | **66.6** | 24 | 26.7 | 7.4 | 9.9 |
| GunDrop* | 86.5 | 73.4 | 66.7 | 66.1 | 57.6 | 53.9 | 50.0 | 47.4 | 42.2 | 50 | **60.4** | 20 | 24.7 | 8.6 | 9.6 |

\*GunDrop without the reserve rule = Balanced-like with lane seeking.
Spread of overall scores: 11.8 pts. Rock-paper-scissors cycles: **0**.

Per army mix the ranking hardly changes. Balanced is first or second in 7 of 8 configs. Gunline and Artillery move up only with horse-heavy armies (64-66%), because charging cavalry is the one thing that runs into fire on its own.
The pattern is "be a bit careful + focus fire". Styles differ mainly in **how often they draw**, not in rock-paper-scissors.

## 3. Rule proposals, tested where they can be emulated

Lab variants: std 9/3/2 + guns 6/2/4, L1 + L3, 6 seeds x 2 sides, 9 styles.

| variant | best style (score) | spread | RPS cycles | draws (mirror) | avg turns | note |
|---|---|---|---|---|---|---|
| baseline | Balanced 66.5 | 9.3 | 1 | 33% | 17-39 | |
| flank (+1 side, +2 rear) | Balanced 64.8 | 9.0 | 0 | 35% | same | AIs don't plan flanks yet, so the impact is underestimated. With 3 columns almost every contact is lateral. |
| ZOC (engaged units can't travel) | Balanced 66.0 | 9.6 | 0 | 32% | same | cheap; makes the screen real |
| cav charge (+2 off after travel) | Balanced 67.6 | 9.5 | 2 | 31% | same | Aggressor +4 pts; creates cycles |
| woods (4 blocks, +1 def, -20% acc) | Balanced 62.9 | 9.0 | **3** | 32% | -2 | most cycles = most counterplay per unit of complexity |
| **rout at 50% losses** | Attrition / Balanced 64.1 | 9.8 | 1 | **16%** | **7-18** | halves draws and length; rewards preserving units |
| canister (art min range 0) | Balanced 64.3 | **8.1** | 1 | 35% | same | guns no longer helpless; flattens the field |
| flank+ZOC+charge | Balanced 66.9 | 11.0 | 2 | 32% | same | |
| designer reserve rule, 1 placement/turn | Balanced-with-reserve 57.6 | **6.7** | 0 | 36% | same | see section 3a |
| reserve rule, no cap | Opportunist/Balanced 59.0 | 6.8 | 0 | 37% | same | |
| all of the above | Attrition / Balanced 65.9 | 11.5 | 0 | **14%** | 7-18 | |

Reading: no single tweak breaks the "careful focus fire" optimum. The AI policies are one-ply scorers and don't exploit flanks or terrain on purpose, so those rules are underrated here.
What the data does show clearly:
- **Rout/morale** is the only rule that fixes the draw/passivity problem.
- **Woods** and **charge** are the cheapest ways to create non-transitive counters.
- **Canister** removes the "guns are free kills in contact" asymmetry.

### Ranked recommendations (impact / complexity)

1. **Morale break / rout** (team breaks at X% losses, the engine's `retreat_at` already does this). It costs a param in sim.rs (`rout_at`, 0 = off), and it makes waiting costly when you are behind. Add **unit morale** later: a unit that took >50% HP in one turn is "shaken" (can't advance, -1 off) for a turn.
2. **Terrain per block** (woods: +1 def, -20% acc to fire into it, blocks gun lanes; hill: +1 gun range, +10% acc; river: entering costs the whole travel). One `terrain` array per block plus 3 lookups. It creates real positioning value and counters (woods vs guns, open ground vs cav).
3. **Cavalry charge bonus + squares**: +2 off when the cav travelled this turn; infantry that did not move last turn counts as "formed" and halves charge damage. It gives cav a role (catch units that just moved) and makes inf choose "advance or stand formed". That breaks the approach dilemma both ways.
4. **Flanking** (+1 side, +2 rear relative to the target's facing = its army's forward direction). One function. Real impact needs a wider map (4-5 block columns) or ZOC to make "fronts".
5. **Zone of control / engagement**: a unit starting adjacent (dist <= 1) to an enemy may only travel away, or must spend 2 to disengage. It makes screens real and protects guns.
6. **Canister**: guns may fire at range 0-1 at -50% damage, or allow min range 1. It stops "guns are free kills".
7. **Reaction fire / overwatch**: a unit that did not act may fire once at an enemy that ends a move in its range during the enemy turn (costs next turn's pool). It directly solves the approach dilemma, but is more complex (interrupts in the turn flow).
8. Later / lower value: limited ammunition (the engine already has ammo/powder), fog/hidden reserves (the reserve rule gives part of this), first-move counterplay (first mover gets 2/3 pool on turn 1, the engine already has `first_turn_leadership`).

### 3a. Designer's reserve rule (deploy rows 1-2, reserves into row 1, free, act at once)

Emulated: deploy depth = block rows 1-2 (`deploy_rows` 4). Reserve units are pulled out after deployment and placed later in free row-1 slots, at no cost, and can act immediately.

Findings:
- **Holding back costs.** Balanced traits holding 35% of inf/cav, committed at 25% losses, drop from 66.5% to 57.6%. Row 1 is 3-6 block rows from the fighting, so infantry that enters there needs 3+ turns to matter. Reserves are a weak *combat* tool, but a fine *insurance* tool: they keep the side alive and avoid annihilation, which matters for rout and general KIA.
- **The gun-drop exploit is real but not dominant.** GunDrop holds every gun and places each one where it gets the most straight-line targets, then fires the same turn: 52.7% (cap 1/turn) and 49.1% (no cap).
  From row 1, range 2-6 covers block rows 2-6 of its own column, so a dropped gun always has a fresh lane mid-battle. The "surprise first shot" is worth about one volley per gun. The enemy loses the chance to pre-position against it.
- The rule **compresses the field**: spread falls from 9.3 to 6.7. Styles become closer. That is good, but it is not depth by itself.

Recommendations:
- **Placement costs 1 leadership** (or the placed unit is *spent* on its entry turn), and **max 1 placement per turn** (2 for a general with a Command upgrade). This removes the free first shot, keeps "when to commit" a real decision, and keeps the pool the central resource.
- Deployed vs reserve: **default 80% deployed / 20% reserve**, and never more than one third in reserve. Default AI reserve is 0-25% by personality (section 5).
- No placement into a row-1 block that an enemy occupies or is adjacent to (otherwise reserves become instant blockers).
- Reserves that were never placed **count as survivors** for rout and casualty purposes. They should not count as "fielded" for the rout threshold, which makes keeping a reserve a real anti-rout insurance.

### 3b. Auto-placement (default algorithm, personality-parameterised)

Input: the battalion's figures plus traits `reserve_frac, reserve_guns, screen, art_lanes, cavalry_raid`.

1. **Reserve pick**: hold `round(reserve_frac * n)` of inf + cav (the lowest-HP / lowest-level first, so wounded units rest), plus guns if `reserve_guns >= 0.5`. Cap at 1/3.
2. **Artillery, row 1**: guns go in the columns with the most expected targets. Before battle, use the enemy's deployment (or the centre column if unknown), and spread guns over **different columns**, so one cav raid can't reach all of them and lanes cover the width. Score = `art_lanes * lane_count + 0.5 * (column differs from other guns)`.
3. **Infantry, row 2**: first fill the block **directly in front of each gun** (screen, weight `screen`). Fill the rest from the centre outward, and don't overfill a block. 2-3 figures per block keeps the soak effect without making a single target for guns.
4. **Cavalry**: wing columns (x = 0 and x = max). Use row 2 if `cavalry_raid > 0.5` (ready to strike), row 1 behind the infantry otherwise (reserve-like).
5. Remaining slots: infantry in row 1 behind the guns (second line).
6. **In battle, auto-place reserves** (optional toggle): a gun when some row-1 slot has >= 1 lane target. Inf/cav when own losses >= `commit_loss`, when a row-1 block in front of a gun lost its screen, or when the field is empty. 1 per turn.

This is what `place_reserves` in the lab does for the in-battle part.

## 4. AI personality system

### Schema (data-driven, e.g. `ai_personalities.ini` or nation/general records)

| trait | range | meaning in the scorer |
|---|---|---|
| `aggression` | 0-2 | weight of closing distance / getting in range this turn |
| `caution` | 0-2 | weight of expected incoming damage at the destination (per HP) |
| `focus_fire` | 0-2 | bonus for wounded targets and likely kills |
| `artillery_priority` | 0-2 | extra target value on enemy guns |
| `cavalry_raid` | 0-2 | cav steers toward enemy guns |
| `cavalry_reserve` | 0-1 | cav holds unless it can strike this turn |
| `art_lanes` | 0-2 | guns seek blocks with more straight-line targets |
| `screen` | 0-2 | inf seeks the block in front of friendly guns |
| `hold`, `hold_dist` | 0-1, blocks | inf/guns wait until the enemy is within `hold_dist` |
| `retreat_threshold` | 0-1 | HP fraction under which threatened units pull back |
| `reserve_frac`, `reserve_guns`, `commit_loss` | 0-0.33, 0/1, 0-1 | reserve rule usage |
| `risk` (proposed) | 0-1 | variance preference: choose high-variance gun shots over sure musket hits |
| `rout_at` (engine) | % | maps onto the engine's `retreat_at` (Light/Moderate/Heavy) |

### Style vectors (as in the lab; unspecified = base: aggr 1, caution 0.3, focus 0.5, lanes 0.5, others 0)

| style | vector |
|---|---|
| Aggressor | aggr 1.6, caution 0, focus 0.3 |
| Gunline | aggr 0.6, caution 0.6, focus 0.8, cav_reserve 0.8, lanes 1.0, screen 0.6, hold 1 (dist 3) |
| Artillery | aggr 0.7, caution 0.5, art_prio 0.5, lanes 1.6, screen 1.5 |
| Flanker | aggr 1.1, caution 0.2, art_prio 1.5, cav_raid 2.0 |
| Attrition | aggr 0.6, caution 1.5, focus 0.6, retreat 0.5, cav_reserve 0.5 |
| Opportunist | aggr 1.0, caution 0.3, focus 2.0 |
| Balanced / Reservist | aggr 0.9, caution 0.5, focus 0.8 (+ reserve 0.35, commit 0.25 under the reserve rule) |
| GunDrop | aggr 1.0, caution 0.4, focus 0.8, lanes 1.0, reserve_guns 1 |

### How traits plug into move selection (implemented in `trait_action`)

Each step the AI enumerates every legal action of the active side and picks the highest score. It ends the turn when nothing scores above 0.15. Pool scarcity is handled for free, because attacks and moves compete in one ranking.
- **Attack** i->j: `1 + min(E[dmg], hp_j) * value_j * (1 + focus*(1 - hp_j/max_j)) + focus * kill_bonus`, with `value_j = off/maxhp * (1 + art_prio if gun)`. Halved if i is wounded (prefer retreat).
- **Move** i->block: `aggr*(0.6*gap_closed + 0.8*[can attack after]) - caution*(threat_new - threat_now)/hp + lanes*0.5*Δlanes + screen*0.5*Δscreen + raid*0.4*Δdist_to_enemy_gun - 0.05*cost`. Hold and cav_reserve damp the advance term. Wounded units add `2*(threat_now - threat_new)/hp`.
- `threat(block)` = sum of expected damage from every enemy that could hit that block next turn (inf reach 2, cav 3, guns on lanes in range).
- Nation and general flavour: `traits = nation_base + general_origin_bias (cav-origin general: cav_raid +0.5) + random jitter ±0.1 per battle`. Expose the vector in the engine's AI params so `battle.rs` auto-resolve calls the scorer instead of `ai_step`.

## 5. General killed in action (designer rule)

Context: in the engine the general is a real figure. He rides with the infantry in `battle.rs::resolve` and can already die in the sim. `campaign.rs::after_battle` then does a **field promotion** of the best soldier.
The new rule adds a **post-battle fate roll** for generals who survived on the board, because a sim figure surviving doesn't mean the man survived a rout.

### Formula (per battalion that fought, general alive on the board)

```
c   = battalion casualties / battalion figures fielded            (0..1)
p   = gen_kia_base                                                 2%
    + gen_kia_per_cas * c                                          + 15% at 100% casualties
    + (lost ? gen_kia_defeat : 0)                                  + 4%
    + (withdrew/routed ? gen_kia_rout : 0)                         + 4%
p  *= 1 - gen_kia_level_red * (level - 1)                          level 4 -> x0.70 (0.10/level)
p  *= 1 - 0.15 * upgrades_in_Command (cap 0.45)                    optional trait/upgrade
p   = clamp(p, gen_kia_min 1%, gen_kia_max 35%)
```
- **Annihilation** (no soldier of the battalion survives): the general dies in the sim anyway. If he alone survives (the sim's general figure lives, every soldier is dead): **KIA 50% / captured 30% (if the enemy won) / escapes 20%** to the nearest friendly city as an unattached general.
- **Capture as the alternative**: on a losing side, every "fall" result is split **2/3 KIA, 1/3 captured**. A captured general is held by the enemy side (`captives` list) and is returned with a peace treaty or exchanged for gold. No mechanics are needed now beyond the report.
- On the winning side only base + casualties apply (a general can die in victory, as at Lützen).

Expected rates with defaults: winning with 20% losses about 5%. Losing with 50% losses about 15.5%. Routed with 70% losses: 2+10.5+4+4 = 20.5%. An L4 general cuts all of these by 30%.

### Consequences
1. **In battle** (when the general figure dies in the sim, optional battle.rs change): leadership pool collapse. The next turn's pool is `floor(leadership * 0.5)`. Then the emergency general takes over at `gen_lead` of his level (emergency rule: level = max(soldier level, `gen_emergency_soldier` = 2)). This makes "kill the general" a real target, and the AI personality gets `general_priority`.
2. **After battle**: the general's figure is removed. `after_battle`'s existing field promotion takes over: best soldier -> `GeneralInfo::new(name, level, origin kind)`. XP, `xp_total` and upgrades are **lost** (the new man starts at 0). The battalion's leadership and slot capacity drop with the level (`gen_lead_per_level`, `gen_slots_per_level`). Figures over capacity stay but can't be reinforced until under capacity.
3. Report: `ReportKind::Promotion` already prints "The general fell; ...". Add "captured by ..." / "escaped to ...". Metrics: `generals_killed`, `generals_captured`.

### Params (engine `params.rs`)
`gen_kia_base 2`, `gen_kia_per_cas 15`, `gen_kia_defeat 4`, `gen_kia_rout 4`, `gen_kia_level_red 10`, `gen_kia_min 1`, `gen_kia_max 35`, `gen_capture_share 33`, `gen_alone_kia 50`, `gen_alone_capture 30`, `gen_lead_collapse 50`.

### Hook points (not implemented, by request)
- **Engine (primary)**: `src/engine/world.rs` around line 1300-1312, in the loop that rebuilds each battalion's `figures` from `out.survivors`, **before** `self.after_battle(...)`. The data is right there: figures before / after per battalion, `out.winner`, `out.withdrew`.
  Roll with the world's seeded RNG (deterministic), and remove the `FigKind::General` figure on KIA/capture. `after_battle` (campaign.rs:316) then promotes automatically.
- `src/engine/battle.rs::resolve`: the unused `generals_alive` (`let _ = generals_alive;`) is the natural place to export `Outcome.general_alive: [bool; 2]`. Also the place for the in-battle pool collapse: inside the turn loop, after each action, check whether the general's sim unit id vanished and scale `b.pool` / `sides[s].leadership`.
- **Tactical sim (`sim.rs`)**: there is no general concept. If the standalone battle wants it, add an optional `general` flag on `Unit` and a check in `check_victory` / `end_turn` for the pool collapse. The fate roll stays in the engine.

## 6. Implementation plan

1. (sim owner) Make `ai_step` lane-aware: in `ai_score`, guns add +1 when the target is not on the same block column or row. Measured: +12 pts for the baseline AI.
2. Add `rout_at` (sim) = parity with the engine's `retreat_at`. It ends passive stalemates.
3. Terrain array per block (woods/hill/river) + 3 rule hooks: `damage` def, accuracy, `targets` lane blocking, `reachable_blocks` cost.
4. Charge bonus + formed infantry; canister min range 1 at half damage.
5. Reserve rule with placement cost 1 leadership, cap 1/turn, 20% default reserve, auto-placement (section 3b).
6. Port `trait_action` + the `Traits` schema from the lab into the engine AI (battle.rs auto-resolve); personality per nation/general.
7. General KIA roll + capture (section 5) in world.rs / battle.rs.
8. Re-run `battle_ai_lab` after each step. Goal: at least 1-3 RPS cycles, mirror draws under 15%, no style above 60%.

## Decisions needed from the designer
- Reserve placement: free + act at once (as specified) vs **1 leadership or spent on entry** (recommended). Cap per turn (recommended 1).
- Reserve cap (recommended 1/3) and whether never-placed reserves count as fielded for rout.
- Capture: yes/no, and whether captives can be ransomed.
- KIA parameter levels (about 5% on a normal win, 15-20% on a heavy defeat), and whether the in-battle pool collapse should apply.
- Map width: flanking and ZOC only become meaningful with 4-5 block columns.
