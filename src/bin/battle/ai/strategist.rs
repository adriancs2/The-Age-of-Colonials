//! Style 14 "Strategist": Marshal's situation calculators and plan generators, but instead of
//! a hardware-entropy vote it plays every candidate plan forward on copies of its own fogged
//! view (the rest of its turn plus the enemy's reply, with the enemy modelled as Marshal) and
//! runs the plan whose outcome scores best. Rollouts only see what Strategist sees: hidden
//! enemies stay hidden in the copies, so it cannot cheat through the fog.
use super::super::*;

/// Rollouts per candidate plan (combat dice differ between them).
const SAMPLES: usize = 3;
/// Most candidate plans weighed per decision.
pub(crate) const MAX_PLANS: usize = 6;

thread_local! {
    /// True while a rollout is running: Strategist then plays as plain Marshal (no nested search).
    static IN_ROLLOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn in_rollout() -> bool {
    IN_ROLLOUT.with(|c| c.get())
}

/// Side strength: what every unit is worth, scaled by health left.
fn side_power(b: &Battle, p: &Params, team: u8) -> f32 {
    b.units
        .iter()
        .chain(b.reserve.iter())
        .filter(|u| u.team == team)
        .map(|u| {
            let (mhp, off, def) = Battle::stats(p, u.team, u.kind);
            let arm = match u.kind {
                Kind::Artillery => 1.6,
                Kind::Cavalry => 1.25,
                Kind::Infantry => 1.0,
            };
            let v = arm * ((off + u.off_mod).max(1) as f32 + 0.5 * (def + u.def_mod).max(0) as f32 + 0.15 * mhp.max(1) as f32);
            v * (0.35 + 0.65 * u.hp.max(0) as f32 / mhp.max(1) as f32)
        })
        .sum()
}

impl Battle {
    /// Is `team` played by Strategist (and not inside one of its own rollouts)?
    pub(crate) fn is_strategist(&self, p: &Params, team: u8) -> bool {
        p.team(team, "ai") != 0 && p.team(team, "ai_style") == 14 && !in_rollout()
    }

    /// Score each candidate (a list of steps) by rollout; returns the index of the best.
    pub(crate) fn st_pick(&self, p: &Params, plans: &[Vec<super::MxStep>]) -> usize {
        let team = self.active;
        let foe = 3 - team;
        let a = (team - 1) as usize;
        // model the enemy as Marshal: we do not know which script it really is
        let mut q = p.clone();
        q.set(&format!("t{foe}_ai"), 1.0);
        q.set(&format!("t{foe}_ai_style"), 11.0);
        let base = side_power(self, p, team) - side_power(self, p, foe);
        IN_ROLLOUT.with(|c| c.set(true));
        let mut best = (f32::MIN, 0usize);
        for (k, steps) in plans.iter().enumerate() {
            let mut sum = 0.0;
            for _ in 0..SAMPLES {
                let mut b = self.clone();
                b.explain = false;
                b.record = false;
                b.mx_queue[a] = steps.clone();
                // rest of our turn (queued plan first, then Marshal-style play), then the reply
                let mut guard = 0;
                while b.winner.is_none() && b.active == team && guard < 60 && b.ai_step(&q) {
                    guard += 1;
                }
                if b.winner.is_none() && b.active == team {
                    b.end_turn(&q);
                }
                guard = 0;
                while b.winner.is_none() && b.active == foe && guard < 60 && b.ai_step(&q) {
                    guard += 1;
                }
                let mut s = side_power(&b, p, team) - side_power(&b, p, foe) - base;
                if b.winner == Some(foe) {
                    s -= 200.0;
                }
                sum += s;
            }
            let mean = sum / SAMPLES as f32;
            if mean > best.0 {
                best = (mean, k);
            }
        }
        IN_ROLLOUT.with(|c| c.set(false));
        best.1
    }
}
