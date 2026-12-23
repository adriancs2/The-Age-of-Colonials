# Artillery

Everything about guns in the battle simulator (`battle.exe` / `battle.wasm`): stats, movement,
range and line of fire, the accuracy and damage formulas, ranging, blind fire, gunpowder, and how
the AI scripts use their guns. Rules live in `src/bin/battle/sim.rs`; values below are the
defaults from its parameter table (each can be changed in `battle_params.ini` or the in-game
parameter editor). State as of 2026-12-21.

## 1. Board terms

- The field is a grid of **blocks**, 3 lanes (block columns) across and 9 block rows deep by
  default. Each block is 3 squares wide and 2 deep.
- Team 1 starts at the top (y = 0), team 2 at the bottom. **Row 1** is a team's own edge, row 2
  the next one; these two are the deployment rows.
- Ranges and distances count in blocks (`range_in_blocks` = 1).
- An infantry unit fills one square; **a gun (like a horse) fills a column of two squares**, so
  a block holds at most 3 guns.

## 2. Stats by level

`t1_level` / `t2_level` (default 4) picks the row for every unit of that side.

| Level | HP | Offense | Defense |
|---|---|---|---|
| 1 | 3 | 4 | 0 |
| 2 | 4 | 5 | 0 |
| 3 | 5 | 6 | 0 |
| 4 | 6 | 8 | 0 |

Parameters `art_lv{1..4}_hp`, `art_lv{1..4}_off`, `art_lv{1..4}_def`. Nations can add HP,
offense or defense (section 9).

## 3. Movement and actions

| Parameter | Default | Meaning |
|---|---|---|
| `art_travel` | 1 | blocks a gun may move per turn |
| `art_budget` | 1 | action budget: moving spends it, so **a gun that moves cannot fire that turn** |
| `art_attacks` | 1 | shots per turn |
| `art_attack_after_move` | 1 | allowed in principle, but the budget of 1 is used up by the move |
| `art_move_after_attack` | 0 | a gun that fired may not move |

Every shot also costs 1 point of the side's leadership pool for the turn (9 by default,
`t1_leadership`), shared with every other attack.

Units cannot enter a block holding enemies. Under free alignment (`AI_LEADERBOARD.md`
section 6), a gun entering a block whose free squares are scattered gets a column: the friendly
infantry there step aside at no cost.

## 4. Range and line of fire

**Range.** Minimum `art_min_range` = 2 blocks: a gun can never fire at its own block or the next
one. Maximum depends on the side's gunpowder level (`t1_gunpowder`, default 4):

| Gunpowder level | Max range (blocks) | Parameter |
|---|---|---|
| 1 | 6 | `art_range_g1` |
| 2 | 7 | `art_range_g2` |
| 3 | 8 | `art_range_g3` |
| 4 | 9 | `art_range_g4` |

At level 4 a gun on its own edge (row 1) reaches the enemy's edge 8 blocks away, so it covers the
whole lane.

**Line of fire** (`art_straight`, default 2):

| Value | Guns fire at |
|---|---|
| **2 (default)** | **forward only**: blocks in their own lane |
| 1 | their own lane or their own block row (sideways too) |
| 0 | any block in range |

With the default, a gun covers exactly its lane: it cannot answer an enemy two lanes over even
in its own row. One helper decides this everywhere (targets, blind fire, AI planning, the
in-game highlights): `Battle::art_line_ok`.

## 5. Accuracy

Each gun in an attack rolls its own accuracy (`do_volley_raw` in `sim.rs`):

```
base      = random(art_acc_min .. art_acc_max)               80 .. 120, uniform
          + ranging bonus (section 7), capped at art_acc_max  (art_ranging_cap = 1)
accuracy% = base
          - acc_falloff x (distance - 1)                     5 per block beyond the first
          + the unit's acc_mod                               0 unless modified
          + volley accuracy bonus                            when several shoot together
factor    = max(accuracy% / 100, 0)                          0 = miss
```

- **Distance.** Guns always fire from 2 blocks or more, so the falloff is never below 5 points.
  With the defaults the worst case (9 blocks) is 40%: a gun never misses outright, it hits for
  less.

| Distance | Accuracy range | Average |
|---|---|---|
| 2 | 75 - 115% | 95% |
| 3 | 70 - 110% | 90% |
| 4 | 65 - 105% | 85% |
| 5 | 60 - 100% | 80% |
| 6 | 55 - 95% | 75% |
| 7 | 50 - 90% | 70% |
| 8 | 45 - 85% | 65% |
| 9 | 40 - 80% | 60% |

- **Over 100% is possible** and deals more than the gun's offense.
- **Volley bonus.** n shooters (any mix of arms) firing together at one block (`volley_bonuses`):
  accuracy + `volley_acc_bonus` x ln(n) points and damage x (1 + `volley_dmg_bonus` x ln(n)),
  both capped by `volley_bonus_cap` (0.60: at most +60 points and x1.6).

| Shooters | Accuracy | Damage |
|---|---|---|
| 2 | +8.3 | x1.17 |
| 3 | +13.2 | x1.27 |
| 6 | +21.5 | x1.45 |

  The bonus adds points, so it matters most where accuracy is low (long range): +21.5 on 65% is
  +33% damage, on 95% it is +23%.

## 6. Damage

Per gun:

```
offense = max(own offense + off_mod - target defense - def_mod, min_damage)    level 4 vs infantry: 8
          x (floor + (1 - floor) x health share)          wounded_dmg_floor = 1: off by default
damage  = ceil(offense x volley damage mult x (1 + nation art_dmg_pct / 100) x factor)
```

- Rounding up adds about half a point per shot; any shot that connects deals at least 1.
- The guns' damage is summed, then delivered to the target block in one of three ways:

| Setting | Default | How the damage lands |
|---|---|---|
| `art_slot_spread` | **1** | one point at a time on a random square of the 6-square block; a point on a square where an enemy stands hurts that unit, **a point on an empty square is lost** |
| `art_splash` | 0 | (if spread is off) every soldier in the block takes the full amount |
| both 0 | | pooled with the musket/carbine damage and handed out nearest first |

With slot spread, a volley's expected effect is about `total x occupied squares / 6`: a full
block takes nearly everything, a block holding one infantry man about a sixth. Horses and guns
fill two squares each, so they catch twice as many points as infantry. This is why spreading
out (one unit per block, as Marshal deploys) is the defence against guns.

**Worked example.** 6 level-4 guns, 8 blocks away, at a block holding 4 infantry (4 of 6 squares):
each gun rolls about 65% + 21.5 = 87%, deals ceil(8 x 1.45 x 0.87) = 11, so about 65 points; about
4/6 of them land, some 43 damage, enough to kill all four (6 HP each).

## 7. Ranging (repeated fire on one block)

A gun that keeps firing at the same block gets more accurate. Each gun remembers its aim per
target block: (block, turns fired there, last turn).

```
ranging bonus = art_ranging_step x min(earlier turns on this block, art_ranging_turns)
              = 20 x min(k, 3)  ->  0, +20, +40, +60
```

| Parameter | Default | Meaning |
|---|---|---|
| `art_ranging_step` | 20 | accuracy points per earlier turn on the block (0 = off) |
| `art_ranging_turns` | 3 | steps to full precision |
| `art_ranging_forget` | 2 | a block not fired at for more than this many turns starts over |
| `art_ranging_cap` | 1 | 1: the ranged roll is capped at `art_acc_max` (120) before the distance falloff; 0: the final accuracy is capped after it (stronger) |

- **Alternating targets keep both.** Row 1, row 2, row 1... each row is fired at every second
  turn, inside the forget window, so both build up at half speed (0, 0, +20, +20, +40, +40, +60).
- **Moving forgets everything**: the aim was set from where the gun stood.
- **Blind fire builds aim too**, even into an empty block: the crew adjusts on the spot.
- The log shows it, e.g. `[ranged in +40% acc]`.

Average accuracy with the default cap:

| Turns on the block | Far block (8-9 away, -35 falloff) | Near block (2 away, -5) |
|---|---|---|
| first | 60% | 95% |
| second | 73% | 107% |
| third | 83% | 115% |
| fourth on | 85% | 115% |

## 8. Fog of war and blind fire

- **Vision** is `fog_range` (2) blocks from any unit, and symmetric: if nothing of ours sees an
  enemy unit, nothing of his sees ours.
- **Blind fire** (`do_blind_fire`): a gun may shell an unseen block in range and in line. If
  enemies stand there it is a normal bombardment (accuracy and damage as above); if not, the
  shot and its powder are spent for nothing. The firing side only learns "effect unknown".
- **Battle memory** (`memory.rs`), kept per side:
  - a believed occupancy per square of the enemy's half: enemy rows 1 and 2 start at 75%, each
    shelling takes 25% off the block, sightings and unseen hits raise it;
  - **suspected gun lanes**: a hit from guns nobody can see (or a miss landing in sight) marks
    the lane and row they fired from, with an estimate of how many guns; it fades after about 4
    turns without new evidence;
  - **silent lanes** (Marshal and Gunline): a suspected gun lane that stays quiet through a whole
    enemy turn while our units stood within its reach is cleared.
- Damage mix: the side that is hit learns the share of damage by arm (musket, carbine, round
  shot), which is how unseen guns are detected.

## 9. Nations

| Nation | Gun-related trait |
|---|---|
| France | +15% artillery damage (`art_dmg_pct`), +1 HP |
| Russia | +10% artillery damage, +2 HP, +2 defense, -1 offense |
| Sweden, Natives | foot and horse without powder hit gun crews at 100% (others 80%) |

Other nations change HP, offense or defense for every unit, guns included.

## 10. Gunpowder

- Each side has one gunpowder reserve, `t1_powder` / `t2_powder` = 600 charges (C), never
  refilled. **A gun shot costs `powder_per_art_shot` = 10 C**; a musket or carbine shot 1 C. Six
  guns firing every turn use 60 C a turn.
- A gun whose side cannot pay for a shot falls silent (its range becomes nothing).
- Foot and horse without powder still fight at close quarters with bayonet or sabre (50% of
  normal damage, 80% against gun crews, never missing).
- **A side left with only guns and no powder loses** ("ran out of gunpowder with only artillery
  left").
- `use_powder` = 0 switches powder tracking off. (`limber_art` = 300 and the pouch parameters are
  kept from the engine's table; shots draw from the side's reserve.)

## 11. Pacing in the game window

`ai_attack_delay_ms` (1 000) is the minimum gap after an AI attack. The AI also waits until every
running animation has finished (gun fire 1.4 s, hit 0.6 s, death 2.0 s), so a gun volley that
kills waits about 2 s before the next action. Auto-play ignores the animation wait.

## 12. How the AI scripts use guns

| Script | Gun behaviour |
|---|---|
| Greedy, Aggressor | fire at visible targets; blind fire at the nearest unseen row in range |
| Flanker, Opportunist | blind fire at one of the two farthest rows at random; Opportunist's guns stay back while foot and horse spot for them |
| Attrition, General | blind fire at the farthest row in range |
| **Marshal** | counter-battery from memory: shells the block it believes fullest (no target lock), raises suspected rows on unseen hits, clears silent lanes, shifts guns to lanes that need them (entropy vote on stay or shift), kills or hides from spotters, team 2 holds back at least 2 guns |
| **Strategist** | Marshal's gun plans plus hiding spotted guns, chosen by playing each plan forward; near-equal plans go to an entropy vote |
| **Gunline** | one massed battery in a lane chosen by entropy (team 2 holds 2-4 guns back for turn 1); super volleys at the block it believes fullest, entropy on ties; shells a lane with remembered enemy guns until it goes silent, then shifts to the next remembered gun lane; a lane suspected empty gets an entropy vote (shift or keep firing); spotted enemies by logic (infantry one block from reaching us, cavalry two blocks, else the densest block) |
| **Swarm** | guns never advance; aimed fire at what the wave spots, blind fire at the back rows until powder drops under 30%, then sighted targets only |
| **Rabble** | each gun crew's personality decides: reckless crews fire at anything, cowards hang back, clueless ones fire blind even with the enemy in sight, smart ones pick the weakest target and pull back from foot or horse next to them |

## 13. All artillery parameters

| Parameter | Default | Section |
|---|---|---|
| `art_lv1..4_hp` / `_off` / `_def` | 3-6 / 4-8 / 0 | 2 |
| `art_travel`, `art_budget`, `art_attacks` | 1, 1, 1 | 3 |
| `art_attack_after_move`, `art_move_after_attack` | 1, 0 | 3 |
| `art_min_range` | 2 | 4 |
| `art_range_g1..g4` | 6, 7, 8, 9 | 4 |
| `art_straight` | 2 | 4 |
| `art_acc_min`, `art_acc_max` | 80, 120 | 5 |
| `acc_falloff` | 5 | 5 |
| `volley_acc_bonus`, `volley_dmg_bonus`, `volley_bonus_cap` | 12, 0.25, 0.60 | 5 |
| `min_damage`, `wounded_dmg_floor` | 1, 1 | 6 |
| `art_slot_spread`, `art_splash` | 1, 0 | 6 |
| `art_ranging_step`, `art_ranging_turns`, `art_ranging_forget`, `art_ranging_cap` | 20, 3, 2, 1 | 7 |
| `fog_of_war`, `fog_range` | on, 2 | 8 |
| `t1_powder` / `t2_powder`, `powder_per_art_shot`, `use_powder` | 600, 10, 1 | 10 |
| `t1_gunpowder` / `t2_gunpowder` (range level) | 4 | 4 |
| `ai_attack_delay_ms` | 1000 | 11 |
