# AI leaderboard and lessons learned (December 2026)

This report ranks the eleven playable battle AI scripts in `battle.exe` / `battle.wasm` (game
version 1.3) and collects what headless testing taught us while reworking Marshal (style 11),
building Rabble (12), Swarm (13) and Strategist (14), and rebuilding Gunline (3). Source of the
numbers: the headless test `headless_battles` in `src/bin/battle/ai/marshal.rs`, run between
2026-12-19 and 2026-12-21. Artillery rules and formulas: `ARTILLERY.md`.

## 1. Elo leaderboard

Round robin (2026-12-21, game version 1.3): every script against every other script, as team 1
and as team 2, 15 battles per pairing. That is 110 pairings and 1 650 battles, 300 per script.
Default parameters: fog of war, gunpowder, food, auto deployment, auto reinforce, free alignment,
guns firing forward only, artillery ranging (section 7). Combat dice and every AI decision draw
hardware entropy: no seed anywhere.

| Rank | AI | Elo | Win rate | As team 1 | As team 2 | Won-lost | Avg turns |
|---|---|---|---|---|---|---|---|
| 1 | **Strategist** (14) | **2081** | **93.7%** | 98.7% | 88.7% | 281-19 | 8.6 |
| 2 | Marshal (11) | 1969 | 88.0% | 95.3% | 80.7% | 264-36 | 9.6 |
| 3 | General (10) | 1625 | 61.3% | 68.7% | 54.0% | 184-116 | 10.7 |
| 4 | Opportunist (7) | 1616 | 60.3% | 70.7% | 50.0% | 181-119 | 9.8 |
| 5 | Flanker (5) | 1556 | 55.0% | 65.3% | 44.7% | 165-135 | 10.1 |
| 6 | Swarm (13) | 1547 | 54.7% | 66.0% | 43.3% | 164-136 | 11.5 |
| 7 | Aggressor (2) | 1477 | 46.3% | 50.0% | 42.7% | 139-161 | 9.9 |
| 8 | Gunline (3) | 1424 | 41.0% | 52.0% | 30.0% | 123-177 | 11.0 |
| 9 | Greedy (1) | 1344 | 33.7% | 32.7% | 34.7% | 101-199 | 10.0 |
| 10 | Rabble (12) | 1008 | 11.3% | 9.3% | 13.3% | 34-266 | 9.3 |
| 11 | Attrition (6) | 852 | 4.7% | 5.3% | 4.0% | 14-286 | 10.3 |

Ranked by win rate. No battle was drawn. How battles ended: 1 513 by wiping out the enemy, 74 by a
side left with only guns and no powder, 63 by starvation. Elo: every script starts at 1500, 40
passes over all results in random order with a falling K factor (16 down to about 3).

**Precision.** 300 games per script put each Elo within roughly ±40. A single head-to-head is 30
games, so its win rate is good to about ±9 points: General and Opportunist, and Flanker and Swarm,
could swap places in another run.

### Head to head

Wins of the row script out of 30 (15 as team 1 + 15 as team 2) against the column script.

| | Strat | Marsh | Gener | Oppor | Flank | Swarm | Aggre | Gunli | Greed | Rabbl | Attri |
|---|---|---|---|---|---|---|---|---|---|---|---|
| **Strategist** | - | 20 | 28 | 26 | 29 | 29 | 30 | 29 | 30 | 30 | 30 |
| **Marshal** | 10 | - | 26 | 29 | 28 | 26 | 30 | 25 | 30 | 30 | 30 |
| **General** | 2 | 4 | - | 15 | 19 | 15 | 21 | 25 | 26 | 28 | 29 |
| **Opportunist** | 4 | 1 | 15 | - | 18 | 13 | 24 | 21 | 26 | 30 | 29 |
| **Flanker** | 1 | 2 | 11 | 12 | - | 13 | 21 | 19 | 27 | 30 | 29 |
| **Swarm** | 1 | 4 | 15 | 17 | 17 | - | 16 | 19 | 20 | 27 | 28 |
| **Aggressor** | 0 | 0 | 9 | 6 | 9 | 14 | - | 20 | 22 | 30 | 29 |
| **Gunline** | 1 | 5 | 5 | 9 | 11 | 11 | 10 | - | 17 | 27 | 27 |
| **Greedy** | 0 | 0 | 4 | 4 | 3 | 10 | 8 | 13 | - | 30 | 29 |
| **Rabble** | 0 | 0 | 2 | 0 | 0 | 3 | 0 | 3 | 0 | - | 26 |
| **Attrition** | 0 | 0 | 1 | 1 | 1 | 2 | 1 | 3 | 1 | 4 | - |

### Reading the table

- **Strategist leads Marshal by about 110 Elo** and beat it 20-10 (18-12 in the previous run). It
  lost only 9 games to the other nine scripts; Marshal lost 26.
- **Gunline rose from 17% to 41%** after its rebuild (section 8): from second-last to eighth. It
  beats Greedy, Rabble and Attrition, holds 9-11 of 30 against the middle group, and took 5 games
  off Marshal, the most of any script below second place.
- **Swarm improved to 54.7%** (from 49.3% in the previous run) and now beats Opportunist and Flanker 17-13.
- **Rabble lost its main prey.** Gunline no longer sits in the fog waiting to starve, so Rabble's
  starvation wins are gone (3-27 against Gunline, was 26-4); it still beats Attrition 26-4.
- **Attrition is last at 4.7%.** Its patient reserve (it commits foot and horse only after a
  quarter of its army is lost) is kept on purpose as a style.
- **Almost transitive.** Cycles only inside close groups: General and Opportunist split 15-15,
  Swarm beats Opportunist 17-13 and splits with General 15-15, while General edges Flanker 19-11.

### Earlier leaderboards

| Run | Scripts | Battles | Top of the table |
|---|---|---|---|
| 2026-12-20 (before forward-only fire, ranging, new Gunline) | 11 | 1 650 | Strategist 2098, Marshal 2026, Opportunist 1669, General 1636, Flanker 1600; Gunline 12.3% |
| 2026-12-20 (before Strategist) | 10 | 1 350 | Marshal 2105, General 1701, Flanker 1678, Opportunist 1664; Gunline 17% |
| 2026-12-20 (first, 8 scripts, combat dice seeded) | 8 | 1 680 | Marshal 2068, General 1649, Opportunist 1622, Flanker 1590; Gunline 23% |

## 2. Moving first

The first mover has a real edge, and since guns fire forward only it has grown for most scripts.

| Script | Team 1 | Team 2 | Gap |
|---|---|---|---|
| Swarm | 66.0% | 43.3% | -22.7 |
| Gunline | 52.0% | 30.0% | -22.0 |
| Opportunist | 70.7% | 50.0% | -20.7 |
| Flanker | 65.3% | 44.7% | -20.6 |
| General | 68.7% | 54.0% | -14.7 |
| Marshal | 95.3% | 80.7% | -14.6 |
| Strategist | 98.7% | 88.7% | **-10.0** |
| Aggressor | 50.0% | 42.7% | -7.3 |
| Attrition | 5.3% | 4.0% | -1.3 |
| Greedy | 32.7% | 34.7% | +2.0 |
| Rabble | 9.3% | 13.3% | +4.0 |

Team 1 fires the first volleys, including the opening bombardment of the enemy deployment rows,
before team 2's guns have fired at all. Scripts built around an opening strike (Gunline's salvo,
Swarm's wave) gain the most from it. Strategist's gap is the smallest among the strong scripts: as
team 2 it still wins more often than every other script except Marshal does as team 1. (The older
lab study in `BATTLE_STRATEGY.md` found no first-mover advantage; it predates fog, food, gunpowder
and deployment.)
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

## 7. Rule changes in version 1.3

- **Guns fire forward only** (`art_straight` = 2): a gun hits only blocks in its own lane. The
  old rule (lane or row, so also sideways) is `art_straight` = 1.
- **Artillery ranging**: each earlier turn a gun fired at the same block adds +20 accuracy, up to
  +60 after three turns, capped at its best roll before the distance falloff; alternating between
  two blocks keeps both; moving forgets all of it.
- **AI pacing**: the gap after an AI action is the longer of its delay parameter and the
  animations still playing.
- **Batch placement fix**: shift-picked reserve units placed into a block all land in that block.

Details and formulas: `ARTILLERY.md`.

## 8. Strategist and the new Gunline

### Strategist (style 14)

Marshal's situation calculators and plan generators, but instead of an equal-odds entropy vote it
plays every candidate plan forward and picks among the best. Anything that improves how Marshal
builds or runs plans improves Strategist too; changes to Marshal's vote do not carry over.

**Rework of 2026-12-23.** The Elo table in section 1 was made before it.

- **Fair guessed worlds.** Each decision draws 3 worlds, and every plan is played in the same 3.
  Enemies known to be alive but out of sight are placed where memory suspects them, and both sides
  act under fog. Before, unseen guns did not exist in the look-ahead, the imagined enemy saw our
  whole army, and its real reserve and memory were left in the copies.
- **Evasive plans** (HUD: "Evade & Regroup"): fall back out of reach, sidestep threatened lanes,
  save the wounded, hide the guns from spotters. Chosen in about 14% of searches.
- **Entropy vote among near-equals.** Plans within 0.6 of the best score (an infantry unit is worth
  about 5.5) go to a hardware-entropy vote, about 27% of searches. Clearly worse plans stay out.
- **Enemy recognition.** It keeps a belief about which script it is fighting, from enemies in
  sight, how far they advanced, damage taken and gun shots heard, and draws the imagined enemy from
  it. The top guess is right about 75% of the time against Marshal but only about 27% against the
  others (10% would be chance), so it is a hint, not knowledge.
- **Position** counts a little in the score: strength each side stands to lose to nearby threats.
- **Votes stay apart.** Gun votes cast in imagined battles no longer decide the real one.

| Test (hardware-entropy AI rolls, seeded combat dice) | Before | After |
|---|---|---|
| All ten other scripts, both sides, 200 battles each | 177 (88.5%) | **184 (92%)** |
| of these: the nine scripts below Marshal, 180 battles | 163 | 173 |
| of these: Marshal, 20 battles | 14 | 11 |
| Six strongest scripts, moving second, 60 battles each | 39 | 46 |
| Old against new Strategist, 48 battles | 22 | 26 |

Taken together a modest gain, not proven beyond doubt; the Marshal pairing needs a larger sample.

Tried and not kept: committing to one whole-turn plan (131 of 288 against the old version, and no
better when it searched again after each volley), 12 samples instead of 3, a deeper look-ahead, and
a "stop here" option (15 of 48). Re-deciding after each manoeuvre with the real dice beats a plan
fixed in advance.

**Voted deployment, moving second (2026-12-24, from play-testing).** A reserve unit enters row 1 for
free and acts at once, so an early place in row 1 only adds a turn under shelling; row 2 buys one
row of reach. Strategist as team 2 therefore votes how much to deploy and where:

| Plan | Odds | On the field (of 12 foot, 6 horse, 6 guns) | Chance of row 1 |
|---|---|---|---|
| Ghost | 25% | 2-3 foot | 50% |
| Forward guns | 30% | 2-4 foot, 0-1 horse, 2-3 guns | 10% |
| Split | 25% | 4-6 foot, 0-2 horse, 1-2 guns | 50% |
| Rear guard | 12% | 4-6 foot, 1-2 guns | 80% |
| Full show | 8% | 6-11 foot, 2-6 horse, 3-5 guns | 50% |

Deployed horse goes to row 2 when it fits. As team 1 it still uses Marshal's layout.

**Second wave.** The same vote keeps some foot out after the battle begins: none (25%), 2-4 (25%) or
5-7 (50%) of 12, as far as the plan left them in reserve. The rest of the reserve enters on the
first turn. From turn 2 the wave is called in when a lane's enemy guns stayed quiet for a whole
turn with our men in their reach (it then prefers that lane), when the front line is thin, when
the enemy is at our two rows, when food runs short, or by turn 7.

Strategist against itself, team 2 wins: 1 of 3 with the voted deployment alone, 2 of 3 with the
second wave added. Far too few to prove a gain; team 2 won about 1 in 4 of these before.
**Speed.** Parameter lookup is hashed and builds its keys without allocating; seeded battles are
unchanged line for line and ran about 2.7 times faster in the timing test.
### Gunline (style 3), rebuilt

- **Deployment**: 3 guns per lane (one block each), lanes and primary row by entropy; team 2 holds
  2-4 guns back for turn 1. All foot and horse deploy, horse first.
- **Phase 1, at least 4 bombardment rounds**: each lane's guns fire one salvo a turn at the
  enemy's row 1 or 2, pattern voted once (alternate every turn, or two turns per row); lanes with
  remembered enemy guns are shelled on their row. Spotted threats by logic (cavalry within two
  blocks of reaching us, infantry within one, else the densest block). Foot and horse hold rows
  3-4.
- **Phase 2**: guns spread evenly over the lanes; advance voted once (fast, or slow one row a
  turn); every action is an entropy vote among: volley the nearest enemy block, baseline
  bombardment (row voted, then persist or change, at most 2 turns per row), or move plus
  coordinated volley at one of the three densest visible blocks.

The earlier single-lane massed battery (6 guns in one lane) looked strong in turns 1-2 and then
faded: with forward-only fire it covered one lane in three, overkilled single blocks and made the
best target on the field. The original traits-scored Gunline can still be run for comparison
with the environment switch `MX_GUNLINE_OLD`; a variant from 2026-12-21 is kept in
`backup/ai-script-2026-12-21/`.
## 9. Testing method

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
  (fog in the old duel tests), `MX_SWARM_NORUSH` (Swarm without phase 2), `MX_GUNLINE_OLD`
  (the original traits-scored Gunline).
- **Leaderboard runs** use a worker pool: one job per pairing, 7 battle processes at a time on an
  8-thread CPU (one thread left free), slowest pairings (Strategist, Marshal) first. 1 650 battles
  take about 16 minutes on an i7-4770S.
- Backup of the AI scripts before the entropy switch: `backup/ai-script-2026-12-20/`.
