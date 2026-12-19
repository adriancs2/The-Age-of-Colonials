# AI leaderboard and lessons learned (December 2026)

This report ranks the eight playable battle AI scripts in `battle.exe` / `battle.wasm` and collects
what headless testing taught us while reworking the Marshal script (style 11). Source of the
numbers: the headless test `headless_battles` in `src/bin/battle/ai/marshal.rs`, run on
2026-12-19 and 2026-12-20.

## 1. Elo leaderboard

Round robin: every script against every other script, as team 1 and as team 2, 30 battles per
pairing. That is 56 pairings and 1 680 battles, 420 per script. Default parameters (fog of war,
gunpowder, food, auto deployment, auto reinforce), a random seed block for each pairing.
Every AI decision roll uses hardware entropy (see section 6); only the combat dice are seeded.

| Rank | AI | Elo | Win rate | As team 1 | As team 2 | Won-lost | Avg turns |
|---|---|---|---|---|---|---|---|
| 1 | **Marshal** (11) | **2068** | **96.2%** | 99.0% | 93.3% | 404-16 | 9.0 |
| 2 | General (10) | 1649 | 68.1% | 74.8% | 61.4% | 286-134 | 11.2 |
| 3 | Opportunist (7) | 1622 | 63.8% | 70.0% | 57.6% | 268-152 | 10.2 |
| 4 | Flanker (5) | 1590 | 61.9% | 67.6% | 56.2% | 260-160 | 10.0 |
| 5 | Aggressor (2) | 1443 | 44.5% | 45.7% | 43.3% | 187-233 | 10.8 |
| 6 | Greedy (1) | 1316 | 31.4% | 26.7% | 36.2% | 132-288 | 10.8 |
| 7 | Gunline (3) | 1231 | 23.3% | 19.5% | 27.1% | 98-322 | 12.2 |
| 8 | Attrition (6) | 1082 | 10.7% | 7.6% | 13.8% | 45-375 | 10.6 |

No battle was drawn. Elo: every script starts at 1500, 40 passes over all 1 680 results in random
order with a falling K factor (16 down to about 3).

### Head to head

Wins of the row script out of 60 (30 as team 1 + 30 as team 2) against the column script.

| | Marshal | General | Opportunist | Flanker | Aggressor | Greedy | Gunline | Attrition |
|---|---|---|---|---|---|---|---|---|
| **Marshal** | - | 53 | 56 | 56 | 60 | 60 | 59 | 60 |
| **General** | 7 | - | 40 | 36 | 44 | 50 | 56 | 53 |
| **Opportunist** | 4 | 20 | - | 34 | 45 | 54 | 52 | 59 |
| **Flanker** | 4 | 24 | 26 | - | 40 | 54 | 53 | 59 |
| **Aggressor** | 0 | 16 | 15 | 20 | - | 41 | 38 | 57 |
| **Greedy** | 0 | 10 | 6 | 6 | 19 | - | 35 | 56 |
| **Gunline** | 1 | 4 | 8 | 7 | 22 | 25 | - | 31 |
| **Attrition** | 0 | 7 | 1 | 1 | 3 | 4 | 29 | - |

### Reading the table

- **Marshal sits about 420 Elo above second place.** Its 16 losses: 7 to General, 4 each to
  Opportunist and Flanker, 1 to Gunline. It never lost to Aggressor, Greedy or Attrition.
- **The ranking is transitive.** Every script beats every script below it over 60 games; the
  closest pairings are Opportunist-Flanker (34-26) and General-Flanker (36-24).
- **Two tiers.** Marshal, General, Opportunist and Flanker win 60%+; the other four lose most of
  their games, and the top three beat them almost every time.
- **Gunline vs Attrition is a food stalemate.** Both hold in the fog, nobody advances, and about
  half of their battles end when one side runs out of food: a coin flip (29-31).

## 2. Moving first

The current rules (fog, food, gunpowder, deployment) give the first mover a real edge, but only to
a script that can use it.

| Script | Team 1 | Team 2 | Gap |
|---|---|---|---|
| General | 74.8% | 61.4% | -13.4 |
| Opportunist | 70.0% | 57.6% | -12.4 |
| Flanker | 67.6% | 56.2% | -11.4 |
| Marshal | 99.0% | 93.3% | **-5.7** |
| Aggressor | 45.7% | 43.3% | -2.4 |
| Greedy, Gunline, Attrition | | | team 2 *better* by 4 to 10 points |

Team 1 fires the first volleys, including the opening blind fire into the enemy deployment rows,
before team 2's guns have fired at all. The strong scripts turn that into an early gun advantage.
Marshal's smaller gap is the main sign of its strength: as team 2 it still wins more often than
any other script does as team 1. (The older lab study in `BATTLE_STRATEGY.md` found no first-mover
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

## 6. Testing method

- `cargo test --release --bin battle headless_battles -- --ignored --nocapture`
- Environment: `MX_T1` / `MX_T2` style ids, `MX_N` battles, `MX_SEED` first seed, `MX_DIR` log folder,
  `MX_N1` / `MX_N2` nations. Each battle writes a full log and one perspective log per team.
- **Randomness:** every AI decision roll (all scripts) goes through `ai_rand_below` / `ai_rand01`,
  which use the CPU's hardware generator (RDRAND) when `set_ai_entropy(true)`. The headless test
  turns that on by default; `MX_AISEED` keeps AI rolls on the seed for reproducible runs. The seed
  still drives the combat dice (accuracy, damage spread). In the game itself everything is hardware
  entropy.
- **Sample size matters.** With entropy in the decisions, the same seeds give different battles.
  Swings of 1-3 wins in 3-10 battle samples were noise every time we checked; 30 battles per
  pairing per side is the smallest sample worth reading.
- Other switches: `MX_NOSPOT` (no spotter denial), `MX_NOSILENTVOTE`, `MX_MASTER`, `MX_FOG`
  (fog in the old duel tests).
- Backup of the AI scripts before the entropy switch: `backup/ai-script-2026-12-20/`.
