//! Style 1 "Greedy": like SimAI but block-gap movement and single attacks only.
use super::super::*;

impl Battle {
    pub(crate) fn ai_step_greedy(&mut self, p: &Params) -> bool {
        let mut order: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].team == self.active).collect();
        order.sort_by_key(|&i| (match self.units[i].kind { Kind::Artillery => 0, Kind::Cavalry => 1, Kind::Infantry => 2 }, self.units[i].id));
        for i in order {
            if let Some(j) = self.targets(p, i).into_iter().min_by_key(|&j| (self.units[j].hp, self.units[j].id)) {
                if super::FORCE_VOLLEY.with(|f| f.get()) {
                    return self.try_ai_attack(p, i, j, 100.0); // borrowed by Marshal: full volleys
                }
                let (a, b) = (self.units[i].id, self.units[j].id);
                return self.do_attack(p, a, b).is_ok();
            }
            let cur = self.ai_gap(p, i, self.ai_blk(i));
            if cur == 0 {
                continue;
            }
            if let Some((s, _, pos)) = self.ai_dests(p, i).into_iter().map(|(db, c, pos)| (self.ai_gap(p, i, db), c, pos)).min() {
                if s < cur {
                    let id = self.units[i].id;
                    return self.do_move(p, id, pos.0, pos.1).is_ok();
                }
            }
        }
        false
    }
}
