# Battle balance study: HP / offense / defense per unit type and level

Tool: `src/bin/balance.rs` (standalone, it copies the combat rule from `src/bin/battle/sim.rs`).
Run with `cargo run --release --bin balance` (current and proposed tables), or `... -- new` (proposed only).

## 1. The rules being balanced (from sim.rs)

- `damage = max(off_attacker - def_defender, min_damage)`, `min_damage = 1`. Each attack is one point of leadership and one move.
- Volley: the summed damage is handed out **1 point at a time to random living soldiers** in the target block (`random_spread = 1`). Random spread wastes no damage until the whole block is dead, but it **spreads wounds**, so kills come late. A wounded figure still fires at full strength, so HP works like "staying power" and offense like "rate of fire".
- Infantry: travel 1 block then attack, range 0-1. Cavalry: travel 2 blocks then attack, range 0-1. Artillery: move **or** attack, straight line only, range **2**-6..9 blocks, so **it cannot fire at an adjacent enemy**.
- Battalion: 24 inf + 3 cav + 3 art. Cav and art cost 2 slots each. Default leadership is 9 moves per turn for about 27 slots, so in a big fight only about 1 figure in 3 can act each turn.
- Note: `Battle::damage(p, attacker_team, defender_team)` currently reads the **team level** only. It does not look at the unit kind. Per-type stats need the change listed in section 7.

## 2. Historical anchors (one figure = 10 men)

| fact | figure | game consequence |
|---|---|---|
| Musket hit rate in battle: about 5-15% at 50-150 m (Hughes, *Firepower*; drill-ground tests reach 40-60%, combat is much lower) | 10 muskets x 2-3 rounds per turn x ~10% = 2-3 men, about 0.25 of a figure per volley | infantry offense is low compared with HP: 2-3 L1 volleys to kill one figure |
| Roundshot at 500-1000 m: one ball can take out a file (2-4 men). A gun fires 1-2 rounds per minute. Canister below 300 m is devastating | one gun section does roughly 2x a musket figure's damage per turn at range | art offense is about 2x inf offense. It cannot fire canister at range 0-1 in this ruleset, so it is helpless in contact |
| Cavalry charge: decisive against unformed infantry, guns and other horse. Poor against a formed square. A horse is a big target | high damage per action, larger HP (horse + rider), **no defense bonus** | cav off is about 2x inf, HP about 1.5x, def 0 until elite |
| Cost: a horse or gun team costs as much as 2 infantry (ECONOMY) | 2 slots | aim for about **1.0 value per slot**, before counting mobility and range |
| Veterans vs conscripts: guard / veteran units are usually valued at 2-3x raw levies (fire rate, steadiness, accuracy) | L4 vs L1 | aim for **L4 to be worth about 2.5x L1 per slot** (each level step about 1.35x) |

## 3. Method

1. **Exact table:** damage per action and actions needed to kill one figure, `ceil(hp/d)`, for all 12x12 attacker/defender pairs.
2. **Monte Carlo duel** (400-2000 runs per point, xorshift RNG): two homogeneous forces fire at the same time each turn, using the game's random 1-point spread. **Exchange value** = slots of B needed to beat 24 slots of A (at >= 50% wins), divided by 24. A value of 1.00 means equal value per slot.
   - *unlimited*: every living figure fires every turn.
   - *leadership-bound*: at most ceil(slots/3) figures fire per turn, as with the default 9 leadership for 27 slots. This favours units with high damage per action.
3. **Artillery special cases:** *unscreened*: N free volleys while the enemy closes (infantry closes 1 block per turn and cavalry 2, so N is about 3-4 against infantry and 1-2 against cavalry), then no fire at all, because min range is 2. *Screened*: 2 free volleys, then it keeps firing because a friendly line holds the enemy off. The straight-line rule means only about half the guns bear on a given target, so the realistic artillery figure is about **half** of the free-volley numbers.
4. **Level value:** the exchange value of Lx against L1 of the same kind (mirror) and against L1 infantry (ref).

## 4. Findings on the current values (identical for all types: HP 2/3/4/5, off 1/2/3/4, def 0/1/2/3)

- **Cav and art are worth half an infantry slot.** Their exchange value against infantry is 0.50 (0.65 when leadership-bound). A 2-slot unit with 1-slot stats is strictly worse, except for mobility and range.
- **Unscreened artillery is worthless** at L2 and above: 0.19-0.52 value against infantry.
- **Level gap too steep and too "binary".** L(n) defense = L(n-1) offense - 0, so every attack against a higher level falls to `min_damage`. L1 needs 5 actions per L4 figure, and L4 one-shots L1 (4 dmg against HP 2). The 12-slot mirror duels are 100-0 for one level of difference. Per slot, L4 = 3.3x L1, and L2 already = 1.8x.
- L1 vs L1: 1 dmg against 2 HP, so 2 actions per kill (fine). Above L1, same-level fights always do `min_damage`-like 1-2 damage, so high-level battles are slow and grindy.

## 5. Proposed values

| kind | L1 hp/off/def | L2 | L3 | L4 |
|---|---|---|---|---|
| **infantry** | 4 / 2 / 0 | 5 / 3 / 0 | 6 / 3 / 1 | 7 / 4 / 1 |
| **cavalry** | 6 / 4 / 0 | 7 / 5 / 0 | 9 / 6 / 0 | 11 / 7 / 1 |
| **artillery** | 3 / 4 / 0 | 4 / 5 / 0 | 5 / 6 / 0 | 6 / 8 / 0 |

`min_damage` stays **1**.

Design logic:
- Infantry: low offense compared with HP, which gives musket attrition of 2-3 volleys per kill. Defense grows slowly (0,0,1,1) so that **every attacker always does at least half its offense** and no matchup collapses to 1.
- Cavalry: offense about 2x infantry (the charge), HP about 1.5x (horse and rider in one figure), defense 0 until L4 (a big target; it cannot form square). It kills art in 1 hit at every level.
- Artillery: offense about 2x infantry (roundshot), fragile crew (HP below infantry), defense 0. Its compensation is range and free volleys. Its weakness is min range 2, the straight line, and 1 action per turn.

### 5a. Damage per action / actions to kill one figure (proposed)

```
   a\d   inf1   inf2   inf3   inf4   cav1   cav2   cav3   cav4   art1   art2   art3   art4
  inf1    2/2    2/3    1/6    1/7    2/3    2/4    2/5   1/11    2/2    2/2    2/3    2/3
  inf2    3/2    3/2    2/3    2/4    3/2    3/3    3/3    2/6    3/1    3/2    3/2    3/2
  inf3    3/2    3/2    2/3    2/4    3/2    3/3    3/3    2/6    3/1    3/2    3/2    3/2
  inf4    4/1    4/2    3/2    3/3    4/2    4/2    4/3    3/4    4/1    4/1    4/2    4/2
  cav1    4/1    4/2    3/2    3/3    4/2    4/2    4/3    3/4    4/1    4/1    4/2    4/2
  cav2    5/1    5/1    4/2    4/2    5/2    5/2    5/2    4/3    5/1    5/1    5/1    5/2
  cav3    6/1    6/1    5/2    5/2    6/1    6/2    6/2    5/3    6/1    6/1    6/1    6/1
  cav4    7/1    7/1    6/1    6/2    7/1    7/1    7/2    6/2    7/1    7/1    7/1    7/1
  art1    4/1    4/2    3/2    3/3    4/2    4/2    4/3    3/4    4/1    4/1    4/2    4/2
  art2    5/1    5/1    4/2    4/2    5/2    5/2    5/2    4/3    5/1    5/1    5/1    5/2
  art3    6/1    6/1    5/2    5/2    6/1    6/2    6/2    5/3    6/1    6/1    6/1    6/1
  art4    8/1    8/1    7/1    7/1    8/1    8/1    8/2    7/2    8/1    8/1    8/1    8/1
```
(Read `d/n` as damage per action / actions for one attacker to kill one fresh figure. This is the program's output.)

Infantry turns-to-kill within the infantry family: the L1 attacker needs 2/3/6/7 actions against L1..L4. The L4 attacker needs 1/2/2/3. Low levels can always hurt high levels. The worst case is L1 inf against L4 cav at 11 actions, which is intended: conscript musketry against heavy elite horse.

### 5b. Value per slot (Monte Carlo, same level, 24 slots)

| matchup | unlimited | leadership-bound |
|---|---|---|
| cav / inf | 0.78-0.90 | 1.04-1.24 |
| art / inf (open duel, art always firing) | 0.58-0.62 | 0.76-0.79 |
| cav / art | 1.25-1.42 | 1.25-1.33 |

| artillery mode | vs inf | vs cav |
|---|---|---|
| unscreened, 2 free volleys | 0.85-1.02 | 1.29-1.46 |
| unscreened, 3 free volleys | 1.27-1.52 | 1.88-2.12 |
| unscreened, 4 free volleys | 1.69-2.02 | 2.54-2.88 |
| screened (2 free, then keeps firing) | 1.25-1.50 (lead 1.14-1.21) | 1.67-1.92 (lead 1.29-1.42) |

Interpretation:
- Cavalry is slightly below 1.0 in a static firefight and slightly above 1.0 when leadership is scarce, which is the normal case. On top of that it has 2-block mobility. Net, it is about even per slot, and it counters artillery (1.3x).
- Artillery's open-duel value of about 0.6 is fine, because it never duels in contact (range >= 2). With the straight-line rule (about 50% of the time it has a target), unscreened guns against infantry are worth about 0.75-1.0 and screened guns about 0.6-0.75 x2 → about 1.2. Guns behind an infantry line are the strongest use, as historically. Charging cavalry reaches them in 1-2 turns, so cavalry stays the counter.
- Previously: cav/inf 0.50 and art/inf 0.19-0.52.

### 5c. Level value (per slot, against L1)

| kind | L2 | L3 | L4 |
|---|---|---|---|
| infantry (mirror) | 1.38 | 2.17 | 2.72 |
| cavalry (mirror / vs L1 inf) | 1.17 / 1.21 | 1.50 / 1.51 | 2.09 / 2.59 |
| artillery (vs L1 inf, normalised) | 1.28 | 1.55 | 1.96 |
| *current, all kinds* | *1.78* | *2.54* | *3.28* |

The steps are smoother and L4 lands at about 2-2.7x L1 (target 2.5x). Cross-level infantry, per slot (row against column):
```
      L1    L2    L3    L4
L1  1.00  0.72  0.46  0.36
L2  1.38  1.00  0.74  0.59
L3  2.17  1.35  1.00  0.75
L4  2.72  1.69  1.33  1.00
```
So 3 L1 battalions about equal 1 L4 battalion. The old values needed 3.3, and a one-level gap was an automatic 100-0 win.

Artillery has the flattest level curve (L4 about 2x), because its targets are already one-shot at L1 (overkill). That is acceptable: better gunpowder already adds range (6→9 blocks), which is not in these numbers.

## 6. Trade-offs and open knobs

- **Integers are coarse.** With 1-point steps, one point of defense is worth a lot against off-2 attackers (it halves L1 infantry). That is why defense stays at 0-1. If finer tuning is wanted, scale everything x2 (HP 8/10/12/14, off 4/6/6/8 ...) and use def 0/1/2/2. The ratios stay the same and the steps get finer.
- **min_damage = 1** almost never applies with these values. `off - def` is already >= 1 in every pairing, and the lowest case is L1 inf (off 2) against def 1. It is only a safety floor. Raising it to 2 would make L1 infantry tickle elite units at full rate and flatten the level curve (L4 about 2x). Lowering it is not possible in integers. An alternative is a percentage floor, `max(off-def, ceil(off/2))` (new key `min_damage_frac = 0.5`). It matches this table already, so it is not needed.
- **Leadership dominates.** Each action costs 1 leadership regardless of type, so in leadership-bound battles high damage per action units (cav, art) gain about 25%. If cav proves too strong in play, drop cav off by 1 at L1-L2 rather than HP.
- **Artillery depends on map and screening.** Its value ranges from 0.6 (caught) to 2+ (4 free volleys along an open column). If players turtle guns behind infantry, cut art L4 off to 7. If guns get overrun too fast, give art HP +1.
- **Cav vs square** is not modelled. There is no per-target modifier. A future `cav_vs_inf_mult` or infantry "square" state would let cav off rise against art/cav without overpowering it against formed infantry.
- `art_splash = 1` would multiply art damage by the block occupancy (up to 6). These values assume `art_splash = 0`. With splash on, art off should be about 1/3 of the table.

## 7. Param keys to wire in later

Replace `lv{L}_hp/off/def` with per-kind keys (36 keys), using the defaults from section 5:

```
inf_lv1_hp 4  inf_lv1_off 2  inf_lv1_def 0   ...  inf_lv4_hp 7   inf_lv4_off 4  inf_lv4_def 1
cav_lv1_hp 6  cav_lv1_off 4  cav_lv1_def 0   ...  cav_lv4_hp 11  cav_lv4_off 7  cav_lv4_def 1
art_lv1_hp 3  art_lv1_off 4  art_lv1_def 0   ...  art_lv4_hp 6   art_lv4_off 8  art_lv4_def 0
```

Code changes needed in sim.rs (not done here):
- `stats(p, level)` → `stats(p, kind, level)`, using `format!("{}_lv{l}_hp", kind.key())`.
- Spawn HP: `u.hp = p.i(&format!("{}_lv{}_hp", u.kind.key(), p.level(team)))`.
- `damage(p, attacker_team, defender_team)` → `damage(p, attacker_unit, defender_unit)`. In `do_volley`, compute `d` per shooter and per victim kind. With random spread across a mixed block, use the def of the soldier each point lands on: `max(off - def_victim, min)`. The simplest version computes damage per point against the chosen victim.
