# AI leaderboard and lessons learned (December 2026)

This report ranks the ten playable battle AI scripts in `battle.exe` / `battle.wasm` and collects
what headless testing taught us while reworking the Marshal script (style 11) and building the
Rabble (12) and Swarm (13) scripts. Source of the numbers: the headless test `headless_battles` in
`src/bin/battle/ai/marshal.rs`, run on 2026-12-19 and 2026-12-20.

## 1. Elo leaderboard

Round robin (2026-12-20): every script against every other script, as team 1 and as team 2,
15 battles per pairing. That is 90 pairings and 1 350 battles, 270 per script. Default parameters
(fog of war, gunpowder, food, auto deployment, auto reinforce) with the free-alignment move rule
(section 6). Combat dice and every AI decision draw hardware entropy: no seed anywhere.

| Rank | AI | Elo | Win rate | As team 1 | As team 2 | Won-lost | Avg turns |
|---|---|---|---|---|---|---|---|
| 1 | **Marshal** (11) | **2105** | **96.3%** | 98.5% | 94.1% | 260-10 | 8.9 |
| 2 | General (10) | 1701 | 70.7% | 84.4% | 57.0% | 191-79 | 11.4 |
| 3 | Flanker (5) | 1678 | 68.9% | 77.0% | 60.7% | 186-84 | 9.8 |
| 4 | Opportunist (7) | 1664 | 67.8% | 78.5% | 57.0% | 183-87 | 10.0 |
| 5 | Swarm (13) | 1512 | 53.0% | 58.5% | 47.4% | 143-127 | 10.8 |
| 6 | Aggressor (2) | 1521 | 52.6% | 51.1% | 54.1% | 142-128 | 10.3 |
| 7 | Greedy (1) | 1391 | 38.9% | 34.1% | 43.7% | 105-165 | 10.7 |
| 8 | Rabble (12) | 1200 | 21.9% | 21.5% | 22.2% | 59-211 | 9.9 |
| 9 | Gunline (3) | 1140 | 17.0% | 13.3% | 20.7% | 46-224 | 12.1 |
| 10 | Attrition (6) | 1089 | 13.0% | 10.4% | 15.6% | 35-235 | 10.7 |

Ranked by win rate. No battle was drawn. How battles ended: 1 149 by wiping out the enemy, 139 by
starvation, 62 by a side left with only guns and no powder. Elo: every script starts at 1500,
40 passes over all results in random order with a falling K factor (16 down to about 3).

**Precision.** 270 games per script put each Elo within roughly ±40. A single head-to-head is 30
games, so its win rate is good to about ±9 points: General, Flanker and Opportunist (within 40 Elo)
and Swarm and Aggressor (within 10) could swap places in another run.

### Head to head

Wins of the row script out of 30 (15 as team 1 + 15 as team 2) against the column script.

| | Marshal | General | Flanker | Opportunist | Swarm | Aggressor | Greedy | Rabble | Gunline | Attrition |
|---|---|---|---|---|---|---|---|---|---|---|
| **Marshal** | - | 23 | 28 | 30 | 30 | 29 | 30 | 30 | 30 | 30 |
| **General** | 7 | - | 21 | 16 | 20 | 20 | 27 | 28 | 28 | 24 |
| **Flanker** | 2 | 9 | - | 17 | 23 | 23 | 25 | 30 | 27 | 30 |
| **Opportunist** | 0 | 14 | 13 | - | 21 | 20 | 27 | 30 | 28 | 30 |
| **Swarm** | 0 | 10 | 7 | 9 | - | 16 | 18 | 26 | 28 | 29 |
| **Aggressor** | 1 | 10 | 7 | 10 | 14 | - | 22 | 30 | 20 | 28 |
| **Greedy** | 0 | 3 | 5 | 3 | 12 | 8 | - | 30 | 17 | 27 |
| **Rabble** | 0 | 2 | 0 | 0 | 4 | 0 | 0 | - | 26 | 27 |
| **Gunline** | 0 | 2 | 3 | 2 | 2 | 10 | 13 | 4 | - | 10 |
| **Attrition** | 0 | 6 | 0 | 0 | 1 | 2 | 3 | 3 | 20 | - |

### Reading the table

- **Marshal is still about 400 Elo clear.** Its 10 losses: 7 to General, 2 to Flanker, 1 to
  Aggressor. General is the only script that beats it with any regularity (7 of 30).
- **Swarm lands mid-table** next to Aggressor (16-14, a coin flip). It flattens the bottom four
  (26-29 of 30) but loses clearly to every planner above it.
- **Rabble beats the holding scripts and nothing else.** 26-4 over Gunline and 27-3 over
  Attrition, mostly by starvation: its losses leave fewer mouths to feed while Gunline and
  Attrition sit in the fog. Against anything that comes looking for it, it wins 0-4 of 30.
- **Almost transitive.** The only cycles are inside the close groups: General beats Flanker 21-9
  but only splits with Opportunist 16-14, and Opportunist loses to Flanker 13-17.
- **Gunline vs Attrition** is no longer a coin flip (10-20 for Attrition, was 31-29 for Gunline).
  Treat that as noise until a larger run confirms it.

### Previous leaderboard (before Rabble, Swarm and free alignment)

8 scripts, 30 battles per pairing (1 680 battles), combat dice seeded: Marshal 2068, General 1649,
Opportunist 1622, Flanker 1590, Aggressor 1443, Greedy 1316, Gunline 1231, Attrition 1082. The
order of the eight old scripts is unchanged except Flanker and Opportunist, which swapped within
the noise.

## 2. Moving first

The first mover has a real edge, but only a script that can use it gains from it.

| Script | Team 1 | Team 2 | Gap |
|---|---|---|---|
| General | 84.4% | 57.0% | -27.4 |
| Opportunist | 78.5% | 57.0% | -21.5 |
| Flanker | 77.0% | 60.7% | -16.3 |
| Swarm | 58.5% | 47.4% | -11.1 |
| Marshal | 98.5% | 94.1% | **-4.4** |
| Rabble | 21.5% | 22.2% | +0.7 |
| Aggressor | 51.1% | 54.1% | +3.0 |
| Attrition | 10.4% | 15.6% | +5.2 |
| Gunline | 13.3% | 20.7% | +7.4 |
| Greedy | 34.1% | 43.7% | +9.6 |

Team 1 fires the first volleys, including the opening blind fire into the enemy deployment rows,
before team 2's guns have fired at all. The strong scripts turn that into an early gun advantage.
Swarm gains from it too: moving first, its wave makes contact and fires the first big volley.
Marshal's small gap is the main sign of its strength: as team 2 it still wins more often than any
other script does as team 1. (The older lab study in `BATTLE_STRATEGY.md` found no first-mover
advantage; it predates fog, food, gunpowder and deployment.)

## 3. What decides battles

### The artillery duel in turns 1-4

In Marshal's team-2 losses to General and Opportunist the early numbers were reversed against wins:
it lost about 2.4 guns by turn 4 (1.1-1.2 in wins), fired fewer gun shots (12.6 vs 16.1) and dealt
less damage (88 vs 121). Every one of those early gun losses came from enemy artillery.

### Being seen: vision is symmetric

Vision is `fog_range` (2) blocks from any unit, both ways: if we see no enemy unit within 2 blocks
of our unit, nothing sees it, and any shell landing on it is a blind guess. Two consequences:

- **Spotters kill guns.** Opportunist's guns barely advance (0-0.8 forward moves per battle); they
  fire from their second deployment row, which reaches the whole field at gunpowder 4 (range 9).
  Its foot and horse push close, see our guns, and the batteries shift lane and fire aimed 2-3 gun
  volleys. In Marshal's losses to Opportunist, 4.0 guns per battle died to aimed fire, against 0.4
  in its wins.
- **Guns cannot fire at the next block** (minimum range 2). A unit adjacent to an enemy battery is
  safe from it and can shoot it freely. Cavalry (2 blocks a move) can reach that block from 3 away
  without stopping where it can be seen; infantry has to take one aimed volley on the way.

### Holding guns back

Guns held in reserve at deployment cannot be hit by the opening volleys. In 80 team-2 test battles,
Marshal won 80% when it held back 2 or more guns and 62% with 0-1.

## 4. Marshal rework: what changed and what it bought

| Change | Effect measured |
|---|---|
| Blind-fire belief: enemy rows 1 and 2 both start at 75%, no drift between them | targets rotate between the rows |
| No target lock: every volley picks the fullest-looking block (ties by entropy); a volley takes 25% off its block | 75/75 -> 50/75 -> 50/50 rotation |
| An unseen hit raises both suspected rows to 75%, but never refills a row shelled in the last 3 turns | fixed guns soaking every volley on an empty block (Greedy log: 13 wasted shots) |
| Gun lane need counts only suspected guns within the gun's own reach; a gun steps a row forward for a battery just out of range | fixed guns shelling the row in front of an out-of-range battery |
| Silent lane: no gun fire for 2 enemy turns while our troops stood in range -> clear its gun memory, stop blind fire, keep scouting | one quiet turn was too little: it wrote off a live 4-gun lane (loss to Flanker) |
| Misses landing in sight count as heard fire; enemy powder is estimated from fire aimed at us | |
| Foot/horse facing only guns: advance to the safe next block or step aside, scored; entropy on near-ties; logic when own guns support | |
| Team 2 holds back at least 2 guns at deployment | General as team 2: about 45% -> 70% |
| Spotter denial: an enemy unit seeing one of our guns -> kill it, or move the gun out of its sight | team 2: 58-59 of 70 -> 64 of 70; aimed gun kills by Opportunist 1.7 -> 0.5 per battle |

### Experiments that measured as neutral

| Experiment | Result | Switch |
|---|---|---|
| Silent lane decided by an entropy vote (treat as silent / keep suspecting) | 128 vs 129 of 140, no difference | `MX_NOSILENTVOTE` = always silent |
| Master strategy vote: screen 1 block away from the guns, or stay close | plan 1 89.9% vs plan 2 91.7% as team 2, within noise | `MX_MASTER=1` / `2` forces one |
| Gun stay-or-shift entropy vote | stopped the gun shuffle; 82 stay / 90 shift in 172 votes | |

The master strategy barely matters because the screening move is rarely chosen (about 5 times per
battle out of about 65 plan picks); other plans keep moving the infantry.

### Remaining weaknesses

- **As team 2 against General, Opportunist and Flanker** (77-83% over 30 rounds each). Losses
  still come from the gun duel: groups of 2-4 spotters (killing one does not blind the enemy),
  spotters that arrive during the enemy's own turn (about a third of aimed gun kills), and guns
  that cannot move out of a 2-block sight range in one 1-block move.
- **The plan vote is equal odds.** About 72% of Marshal's choices are an entropy pick among up to
  5 plans of very different value. Weighting the vote by plan score is the most promising untested
  change.

## 5. Logic vs entropy in Marshal

Marshal's calculators (logic) build candidate plans; entropy picks among them. Per battle, roughly:

| Decision | Logic | Entropy |
|---|---|---|
| Which plan runs (one candidate = logic, several = vote) | about 28% | about 72% |
| Scored choices inside a plan (blind-fire target, gun lane, stay/shift, silent lane, spotter denial, master strategy) | about 50% | about 50% |

The headless test prints these counts per battle (`Marshal decisions:` lines and a `DECISIONS`
total).

## 6. Rabble, Swarm and free alignment

### Rabble (style 12): a leaderless levy

An emergency draft or a band of low-spirited hired men, with no commander. Every soldier, gun
crews included, gets a personality by hardware entropy the first time the band acts and keeps it
for the whole battle (odds: reckless 30%, coward 30%, clueless 25%, smart 15%):

- **Reckless:** fires at any target in reach, charges the nearest enemy, never retreats.
- **Coward:** holds back; falls back when enemies come within a block or the band has lost 30%+.
- **Clueless:** wanders, idles, fires at random; a clueless gun fires blind even with the enemy in
  plain sight.
- **Smart:** fires at the weakest target in reach; falls back when outnumbered up close, or as a
  gun with enemy foot or horse in the next block.

As in Marshal, the logic builds each soldier's options for the turn from his personality, each
with a weight, and a hardware-entropy draw picks one. There are no volleys and no coordination.
Rabble beats the holding scripts by outlasting them (its losses mean fewer mouths to feed); against
anything that attacks it, it collapses.

### Swarm (style 13): the human wave

No thinking moves, only a drill. Logic decides everything; entropy only breaks true ties (equal
volley size, equally empty lanes, equal squares).

- **Phase 1, advance:** every foot and horse unit marches exactly one block forward a turn (horse
  keeps the infantry's pace), into the lane with the fewest of its own men, so the rear fills the
  gaps left by the dead. Units already in reach of the enemy hold and fire.
- **Phase 2, rush:** once a block of the wave is next to an enemy block, horse that can reach it
  rides in at full speed to join the volley, but only while that block holds 3 men or fewer and
  leadership is left to fire that turn. The other horse rides up to the block behind, on standby.
- **Volley:** every unit in reach fires at the enemy block the most shooters can hit.
- **Guns** never advance. They fire at what the wave spots and bombard the enemy's back rows blind
  otherwise; when powder drops under 30% of the start, blind fire stops and they shoot only at
  sighted targets.

What the tuning runs showed (20 battles a side against every script):

| Version | Wins of 360 | Note |
|---|---|---|
| Phase 2 rush with no limit (5 a side only) | 43 of 90 (48%) | packed firing blocks: a volley hits every soldier in the block |
| Rush capped at 3 men, volley turns only | **208 (58%)** | biggest gains vs General (14 vs 8 of 40), Aggressor, Opportunist |
| Same, rush switched off (`MX_SWARM_NORUSH`) | 195 (54%) | |

The low-powder rule ended the games Swarm lost with only empty guns left (5-9 per 90 battles
before, none after).

### Free alignment (movement rule, every script)

A block is 3 squares wide and 2 deep; infantry fills one square, horse and guns a column of two.
A horse or gun entering a block that has 2 or more free squares but no free column now gets one:
the friendly infantry in the way step to other free squares of that block at no cost (squares
picked at random, logged as "steps aside"). Before this rule a block with 4 scattered infantry
could refuse a horse even with two squares free. Code: `realign_moves` in `sim.rs`; test
`horse_entering_a_block_gets_a_column_from_free_alignment`.

## 7. Testing method

- `cargo test --release --bin battle headless_battles -- --ignored --nocapture`
- Environment: `MX_T1` / `MX_T2` style ids, `MX_N` battles, `MX_SEED` first seed, `MX_DIR` log folder,
  `MX_N1` / `MX_N2` nations, `MX_ENTROPY` (combat dice on hardware entropy too). Each battle writes
  a full log and one perspective log per team.
- **Randomness.** In the game every roll is hardware entropy: combat dice, AI decisions and the
  Setup screen's Random picks. The desktop build reads the CPU's generator (RDRAND), falling back to
  OS-seeded randomness on CPUs without it; the browser build reads `crypto.getRandomValues` through
  the play page. In tests, AI decisions use hardware entropy by default (`MX_AISEED` keeps them on
  the seed); the combat dice follow the seed unless `MX_ENTROPY` is set. Only unit tests that call
  `seed_rng` are reproducible.
- **Sample size matters.** With entropy in the decisions, the same seeds give different battles.
  Swings of 1-3 wins in 3-10 battle samples were noise every time we checked; 15-30 battles per
  pairing per side is the smallest sample worth reading.
- Other switches: `MX_NOSPOT` (no spotter denial), `MX_NOSILENTVOTE`, `MX_MASTER`, `MX_FOG`
  (fog in the old duel tests), `MX_SWARM_NORUSH` (Swarm without phase 2).
- Backup of the AI scripts before the entropy switch: `backup/ai-script-2026-12-20/`.
