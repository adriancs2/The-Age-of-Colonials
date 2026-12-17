# Human play-time study: fresh city to City Hall L2

Reference implementation: `src/human_time.rs` (pure, no macroquad). It contains an instrumented copy of the
`economy.rs` sim loop that logs every action with its tick; a unit test checks that it reaches City Hall L2 on
the same tick as `economy::simulate()` (tick 721). Print all tables with
`cargo test human_time -- --nocapture` once `mod human_time;` is added.

## 1. HCI model and sources

| Operator | Value | Source |
|---|---|---|
| Fitts's law (mouse) | MT = a + b·log2(D/W + 1), a = 0.10 s, b = 0.15 s/bit | Fitts 1954; Shannon form MacKenzie 1992; ISO 9241-9. Typical mouse b is 0.1 to 0.15, we take the slow end. |
| K (click) | 0.20 s | Card, Moran & Newell, Keystroke-Level Model (1980, 1983) |
| P (generic point) | 1.10 s | KLM. Only used as a sanity check; we replace P by Fitts with real distances. |
| H (home hand) | 0.40 s | KLM. Not needed: mouse-only UI. |
| M (mental preparation) | 1.35 s | KLM |
| Hick–Hyman choice | RT = a + b·log2(N + 1), a = 0.20 s, b = 0.15 s/bit (novice), 0.08 s/bit (practised) | Hick 1952, Hyman 1953 |
| Reading | 0.25 s per eye fixation, one per number/label | Rayner 1998 |
| UI feedback | 0.10 s per click | assumption (redraw / animation) |

Screen (planned UI): window 1400×860, toolbar buttons 100×34 px (effective W = 34), map tiles 96×48 px at
zoom 1 (effective W = 48). Average travel distances:

| Move | D (px) | W (px) | Fitts MT |
|---|---|---|---|
| map → [Build] in toolbar | 480 | 34 | 0.696 s |
| [Build] → building entry in menu | 150 | 34 | 0.475 s |
| toolbar → map tile | 480 | 48 | 0.619 s |
| map → [Upgrade] in info panel | 420 | 34 | 0.669 s |
| map → [Next tick] | 650 | 34 | 0.746 s |
| cursor parked on [Next tick] | 0 | 34 | 0.100 s (a only; we count just K) |

Hick–Hyman for the build menu, N = 12 building types (all but City Hall): log2(13) = 3.70 bits, giving
0.755 s (novice) and 0.496 s (experienced).

## 2. UI flows

All times in seconds. motor = Fitts travel + K per click + feedback; thinking = M + reading; decision =
Hick + scanning tiles/buildings.

| Flow | Steps | Clicks | Travels | Novice motor / think / decide = total | Experienced |
|---|---|---|---|---|---|
| Place building | M, Hick(12), → [Build], click, → entry, click, scan tiles, → tile, click, read cost + bar | 3 | 3 | 2.67 / 4.10 / 2.76 = **9.53** | 2.67 / 1.85 / 1.25 = **5.77** |
| Upgrade building | M, choose building, → building, click, read info panel, → [Upgrade], click, check bar | 2 | 2 | 1.88 / 5.35 / 1.44 = **8.67** | 1.88 / 2.10 / 0.33 = **4.31** |
| City Hall upgrade | upgrade flow + check pop requirement and cost (novice +M +8 fixations, expert +3) | 2 | 2 | 1.88 / 8.70 / 1.44 = **12.02** | 1.88 / 2.85 / 0.33 = **5.06** |
| Next tick | novice: M, → [Next tick], click, read 6 bar values; expert: cursor parked, click, 2-fixation glance | 1 | 1 / 0 | 1.05 / 2.85 / 0 = **3.90** | 0.30 / 0.50 / 0 = **0.80** |

Recruiting (not needed before L2) uses the upgrade flow.

## 3. Action log, tick 0 to City Hall L2

"Fresh city" = one City Hall L1 on an empty map. The economy sim starts with 16 extra buildings already
placed (Farm, 2 Mill, Metal mine, Gold mine, Commerce, 10 Housing), so a human must place those first; they
are counted as 16 setup builds at tick 0.

The sim then does one action on 22 of the 721 ticks:

| Tick | Action |
|---|---|
| 0, 1, 2, 3, 4 | Farm, Commerce, Housing, Mill, Housing |
| 23 | Gold mine |
| 42, 64, 88, 116, 148, 187, 236, 301 | Housing ×8 |
| 364 | Mill (extra producer, "invest") |
| 416, 443 | Fort, Tavern |
| 470 | Metal mine (invest) |
| 542, 586 | Port, Culture |
| 602 | Mill (invest) |
| 720 | **City Hall → L2** (shown as tick 721 by `simulate()`, which counts after the step) |

Totals: 37 builds (16 setup + 21 in play: Housing 10, Mill 3, Farm 1, Commerce 1, Gold 1, Metal 1, Fort 1,
Tavern 1, Port 1, Culture 1), **0 upgrades** (no building may exceed the City Hall level, so L1 has nothing to
upgrade), 1 City Hall upgrade, **720 [Next tick] presses**. 698 of the 720 ticks are pure waiting.

## 4. Total time

```
total = Σ (mouse travel + thinking + decision) per action × number of actions
      + per-tick cycle × ticks
```

Novice:
```
  37 builds × 9.53 s = 352.5 s
+  1 City Hall × 12.02 s =  12.0 s
+ 720 ticks × 3.90 s = 2807.7 s
= 3172.2 s = 52.9 min   (per-tick average 4.41 s; 833 clicks)
```

Experienced:
```
  37 builds × 5.77 s = 213.4 s
+  1 City Hall × 5.06 s =   5.1 s
+ 720 ticks × 0.80 s = 576.0 s
= 794.5 s = 13.2 min    (per-tick average 1.10 s; 833 clicks)
```

Cumulative (seconds, from `report(skill, 100)`):

| Milestone | Builds | Clicks | Novice tick s | Novice action s | Novice total | Expert tick s | Expert action s | Expert total |
|---|---|---|---|---|---|---|---|---|
| tick 0 (after setup) | 17 | 51 | 0 | 162.0 | 2.7 min | 0 | 98.1 | 1.6 min |
| tick 100 | 25 | 175 | 390.0 | 238.2 | 10.5 min | 80 | 144.2 | 3.7 min |
| tick 200 | 28 | 284 | 779.9 | 266.8 | 17.4 min | 160 | 161.5 | 5.4 min |
| tick 300 | 29 | 387 | 1169.9 | 276.3 | 24.1 min | 240 | 167.3 | 6.8 min |
| tick 400 | 31 | 493 | 1559.8 | 295.3 | 30.9 min | 320 | 178.8 | 8.3 min |
| tick 500 | 34 | 602 | 1949.8 | 323.9 | 37.9 min | 400 | 196.1 | 9.9 min |
| tick 600 | 36 | 708 | 2339.7 | 343.0 | 44.7 min | 480 | 207.7 | 11.5 min |
| tick 700 | 37 | 811 | 2729.7 | 352.5 | 51.4 min | 560 | 213.4 | 12.9 min |
| **City Hall L2 (tick 720/721)** | 37 + CH | 833 | 2807.7 | 364.5 | **52.9 min** | 576 | 218.5 | **13.2 min** |

Share of time on [Next tick]: **88.5%** novice, **72.5%** experienced. Building is only 6 to 11 min.

## 5. Speed controls (computed by `total_with_batching` / `total_with_autotick`)

Batching = one press advances N ticks (+1 extra press per action to stop/realign). Auto-tick = game runs at
T ticks/s and pauses while the player acts.

| Control | Novice | Experienced |
|---|---|---|
| manual, 1 tick per click | 52.9 min | 13.2 min |
| [Next 5] | 16.9 min | 5.9 min |
| [Next 10] | 12.2 min | 4.9 min |
| [Next 25] | 9.4 min | 4.3 min |
| auto 1 tick/s | 18.1 min | 15.6 min |
| auto 2 ticks/s | 12.1 min | 9.6 min |
| auto 4 ticks/s | 9.1 min | 6.6 min |
| auto 10 ticks/s | 7.3 min | 4.8 min |

## 6. Conclusions and recommendations

1. Manual stepping makes L2 cost **about 53 min for a novice, 13 min for an expert**, and 720 [Next tick]
   clicks. 97% of ticks have nothing to do: the time is spent clicking, not deciding. That is tedious and
   bad for the wrist, so an auto-tick / speed control is needed.
2. Add **pause / 1× / 2× / 4× speed** (e.g. 1×=1 tick/s, 2×=2, 4×=4) with auto-pause on events (building
   affordable, pop requirement met, shortage). At 1–2 ticks/s the run is 10–18 min, inside the 15–30 min
   target for a first L2; 4× gives 7–9 min for replays.
3. If keeping turn-based input, offer **[Next 10]** / "advance until something affordable" (skip-to-event).
   That alone cuts a novice to about 12 min.
4. Alternatively **cut ticks to L2**: the target of 15–30 min at manual stepping (novice 4.4 s/tick average)
   implies roughly 200–400 ticks, i.e. faster early migration or a lower L2 pop requirement (1,800).
   Migration (2 + 0.003·pop per tick) is the bottleneck; housing is built 8 times while waiting.
5. Reduce setup clicks: 16 starting placements cost 1.6–2.7 min; pre-place the start set or offer a
   "found colony" template.
6. Pre-L2 play has 0 upgrades and only ~22 decisions over 720 ticks (one every ~33 ticks); the rate of
   meaningful choices is the deeper design issue that a speed control hides but does not fix.
