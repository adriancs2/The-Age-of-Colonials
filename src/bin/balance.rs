//! Balance study for the battle simulator (standalone, does not touch src/bin/battle).
//! Run: cargo run --release --bin balance
//! Mirrors sim.rs combat: damage = max(off - def, min_damage); a volley's damage is
//! spread 1 point at a time to random living soldiers of the target group.

#[derive(Clone, Copy)]
struct S { hp: i32, off: i32, def: i32 }

const KINDS: [&str; 3] = ["inf", "cav", "art"];
const SLOTS: [i32; 3] = [1, 2, 2]; // slot cost per figure

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
}

/// [kind][level-1]
type Table = [[S; 4]; 3];

fn current() -> Table {
    let l = [S { hp: 2, off: 1, def: 0 }, S { hp: 3, off: 2, def: 1 }, S { hp: 4, off: 3, def: 2 }, S { hp: 5, off: 4, def: 3 }];
    [l, l, l]
}

fn proposed() -> Table {
    let s = |hp, off, def| S { hp, off, def };
    [
        // infantry: line musketry, cheap, staying power through numbers
        [s(4, 2, 0), s(5, 3, 0), s(6, 3, 1), s(7, 4, 1)],
        // cavalry: shock (high offense), big target (no defense), 2 slots
        [s(6, 4, 0), s(7, 5, 0), s(9, 6, 0), s(11, 7, 1)],
        // artillery: heavy fire, fragile crews, 2 slots, out-ranges everything
        [s(3, 4, 0), s(4, 5, 0), s(5, 6, 0), s(6, 8, 0)],
    ]
}

fn dmg(a: S, d: S, mn: i32) -> i32 { (a.off - d.def).max(mn) }

/// Lanchester-style duel: `slots` slots of (ka,la) vs (kb,lb); each turn every living figure
/// (or at most `lead` of them, if lead>0) fires once; the side's summed damage is spread at
/// random over the enemy. A moves first; `free` = turns A fires unanswered (artillery range).
/// Returns (P(A wins), mean surviving slot fraction of the winner side A).
fn duel(t: &Table, ka: usize, la: usize, kb: usize, lb: usize, slots: i32, lead: usize, free: i32, mn: i32, rng: &mut Rng, n: usize) -> (f64, f64) {
    let (sa, sb) = (t[ka][la], t[kb][lb]);
    let (na, nb) = ((slots / SLOTS[ka]) as usize, (slots / SLOTS[kb]) as usize);
    let mut wins = 0.0;
    let mut surv = 0.0;
    for _ in 0..n {
        let mut a = vec![sa.hp; na];
        let mut b = vec![sb.hp; nb];
        let mut turn = 0;
        loop {
            // A fires
            let shooters = a.iter().filter(|&&h| h > 0).count();
            let shooters = if lead > 0 { shooters.min(lead) } else { shooters };
            spread(&mut b, shooters as i32 * dmg(sa, sb, mn), rng);
            if b.iter().all(|&h| h <= 0) { wins += 1.0; surv += a.iter().filter(|&&h| h > 0).count() as f64 / na as f64; break; }
            if turn >= free {
                let shooters = b.iter().filter(|&&h| h > 0).count();
                let shooters = if lead > 0 { shooters.min(lead) } else { shooters };
                spread(&mut a, shooters as i32 * dmg(sb, sa, mn), rng);
                if a.iter().all(|&h| h <= 0) { break; }
            }
            turn += 1;
            if turn > 500 { break; }
        }
    }
    (wins / n as f64, surv / n.max(1) as f64)
}

fn spread(v: &mut [i32], d: i32, rng: &mut Rng) {
    for _ in 0..d {
        let alive: Vec<usize> = (0..v.len()).filter(|&i| v[i] > 0).collect();
        if alive.is_empty() { return; }
        let i = alive[rng.below(alive.len())];
        v[i] -= 1;
    }
}

/// expected figures killed when `k` attacks of damage d hit a full block of `m` figures with hp h
fn kills(m: usize, h: i32, total: i32, rng: &mut Rng, n: usize) -> f64 {
    let mut s = 0.0;
    for _ in 0..n {
        let mut v = vec![h; m];
        spread(&mut v, total, rng);
        s += v.iter().filter(|&&x| x <= 0).count() as f64;
    }
    s / n as f64
}


/// Simultaneous-fire battle: sla slots of (ka,la) vs slb slots of (kb,lb).
/// lead_div > 0: each side may fire at most ceil(slots/lead_div) figures per turn
/// (default battalion: 9 leadership for ~27 slots => lead_div 3). `free`: turns A fires unanswered.
/// Returns P(A wins) (draws count half).
fn battle(t: &Table, ka: usize, la: usize, sla: i32, kb: usize, lb: usize, slb: i32, lead_div: i32, free: i32, mn: i32, rng: &mut Rng, n: usize) -> f64 {
    let (sa, sb) = (t[ka][la], t[kb][lb]);
    let (na, nb) = ((sla / SLOTS[ka]).max(1) as usize, (slb / SLOTS[kb]).max(1) as usize);
    let cap = |s: i32| if lead_div > 0 { ((s + lead_div - 1) / lead_div) as usize } else { usize::MAX };
    let (ca, cb) = (cap(sla), cap(slb));
    let mut w = 0.0;
    for _ in 0..n {
        let mut a = vec![sa.hp; na];
        let mut b = vec![sb.hp; nb];
        for turn in 0..2000 {
            let fa = if free < 0 && turn >= -free { 0 } else { a.iter().filter(|&&h| h > 0).count().min(ca) as i32 };
            let fb = if turn >= free.abs() { b.iter().filter(|&&h| h > 0).count().min(cb) as i32 } else { 0 };
            spread(&mut b, fa * dmg(sa, sb, mn), rng);
            spread(&mut a, fb * dmg(sb, sa, mn), rng);
            let (da, db) = (a.iter().all(|&h| h <= 0), b.iter().all(|&h| h <= 0));
            if da || db { w += if db && !da { 1.0 } else if da && db { 0.5 } else { 0.0 }; break; }
        }
    }
    w / n as f64
}

/// slots of B needed so that B wins >= 50% against 12 slots of A  -> value of A per slot relative to B
fn exchange(t: &Table, ka: usize, la: usize, kb: usize, lb: usize, lead_div: i32, free: i32, mn: i32, rng: &mut Rng) -> f64 {
    let base = 24; // A slots
    let step = SLOTS[kb];
    let mut s = step;
    let mut prev = (s, 0.0);
    while s <= base * 8 {
        let p = 1.0 - battle(t, ka, la, base, kb, lb, s, lead_div, free, mn, rng, 400);
        if p >= 0.5 {
            // linear interpolation between prev and s
            let (ps, pp) = prev;
            let x = if p > pp { ps as f64 + (0.5 - pp) / (p - pp) * (s - ps) as f64 } else { s as f64 };
            return x / base as f64;
        }
        prev = (s, p);
        s += step;
    }
    8.0
}

fn report(name: &str, t: &Table, mn: i32, rng: &mut Rng) {
    println!("\n==================== {name} (min_damage {mn}) ====================");
    for k in 0..3 { print!("{}: ", KINDS[k]); for l in 0..4 { let s = t[k][l]; print!("L{} {}/{}/{}  ", l + 1, s.hp, s.off, s.def); } println!("   (hp/off/def)"); }

    println!("\n-- damage per action d / single-figure actions-to-kill ceil(hp/d) --");
    print!("{:>6}", "a\\d");
    for kb in 0..3 { for lb in 0..4 { print!("{:>7}", format!("{}{}", KINDS[kb], lb + 1)); } }
    println!();
    for ka in 0..3 { for la in 0..4 {
        print!("{:>6}", format!("{}{}", KINDS[ka], la + 1));
        for kb in 0..3 { for lb in 0..4 {
            let d = dmg(t[ka][la], t[kb][lb], mn);
            print!("{:>7}", format!("{d}/{}", (t[kb][lb].hp + d - 1) / d));
        } }
        println!();
    } }

    println!("\n-- per-slot exchange value of row type vs column type, same level (simultaneous fire, 24 slots) --");
    println!("   value = slots of column needed to beat 24 slots of row / 24.  1.00 = balanced");
    for (mode, ld) in [("unlimited actions", 0), ("leadership-bound (1 action per 3 slots)", 3)] {
        println!("   [{mode}]");
        for l in 0..4 {
            print!("   L{}: ", l + 1);
            for (ka, kb) in [(1usize, 0usize), (2, 0), (1, 2)] {
                print!("{}/{} {:.2}   ", KINDS[ka], KINDS[kb], exchange(t, ka, l, kb, l, ld, 0, mn, rng));
            }
            println!();
        }
    }
    println!("   [unscreened artillery: N free volleys while the enemy closes, then helpless at range<2 (cols N=2,3,4)]");
    for l in 0..4 {
        print!("   L{}: ", l + 1);
        for kb in [0usize, 1] { for nfree in [2, 3, 4] {
            print!("art/{}@{} {:.2}  ", KINDS[kb], nfree, exchange(t, 2, l, kb, l, 0, -nfree, mn, rng));
        } }
        println!();
    }
    println!("   [screened artillery: 2 free volleys then keeps firing (friendly line holds the enemy at range)]");
    for l in 0..4 {
        print!("   L{}: ", l + 1);
        for kb in [0usize, 1] {
            print!("art/{} {:.2} (lead {:.2})   ", KINDS[kb], exchange(t, 2, l, kb, l, 0, 2, mn, rng), exchange(t, 2, l, kb, l, 3, 2, mn, rng));
        }
        println!();
    }

    println!("\n-- level value: per-slot value of Lx vs L1 (mirror = vs same kind L1; ref = vs L1 infantry, normalised to L1) --");
    for k in 0..3 {
        print!("   {}: ", KINDS[k]);
        let r1 = exchange(t, k, 0, 0, 0, 0, 0, mn, rng);
        for lx in 1..4 {
            print!("L{} mirror {:.2} ref {:.2}   ", lx + 1, exchange(t, k, lx, k, 0, 0, 0, mn, rng), exchange(t, k, lx, 0, 0, 0, 0, mn, rng) / r1);
        }
        println!();
    }
    println!("   cross-level infantry (row L vs col L, value per slot):");
    for la in 0..4 { print!("     L{}:", la + 1); for lb in 0..4 { print!(" {:>5.2}", exchange(t, 0, la, 0, lb, 0, 0, mn, rng)); } println!(); }
    println!("   L1 infantry vs Lx infantry: actions-to-kill one figure -> L1 inf needs {:?}",
        (0..4).map(|l| { let d = dmg(t[0][0], t[0][l], mn); (t[0][l].hp + d - 1) / d }).collect::<Vec<_>>());
}

fn main() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let which = std::env::args().nth(1).unwrap_or_default();
    if which != "new" { report("CURRENT", &current(), 1, &mut rng); }
    report("PROPOSED", &proposed(), 1, &mut rng);
}



