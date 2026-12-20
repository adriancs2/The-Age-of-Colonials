//! Per-team battle memory (kept in RAM for one battle) and per-side perspective logs.
//!
//! Memory: each side remembers what it learned under fog of war:
//! - hits from artillery it could not see: in which lane (block column), how much damage, and
//!   from that an estimate of how many guns stand somewhere up that lane;
//! - the last place it saw each enemy unit;
//! - enemy units it saw destroyed.
//! The AI reads it to aim blind fire, keep cavalry out of suspected gun lanes and (Marshal) to
//! place "ghost" guns in its look-ahead.
//!
//! Perspective logs: when `record` is on (the real battle in the window), every log line is
//! also written to `views[0]` (team 1) and/or `views[1]` (team 2) as that side could know it.
use super::{Battle, Kind, Params, Unit};

/// What one side believes about enemy guns in one block column.
#[derive(Clone, Debug, Default)]
pub struct LaneIntel {
    /// Estimated number of guns firing from this lane.
    pub guns: f32,
    /// Most likely block row of those guns (furthest unseen row in range).
    pub row: i32,
    /// Turn of the last evidence (hit or sighting).
    pub turn: u32,
    /// Damage taken from unseen guns in this lane during `turn`.
    pub dmg_turn: i32,
    /// Unseen gun shots heard in this lane during `turn`.
    pub shots_turn: i32,
    /// Gun fire heard (or a gun seen) in this lane since this side's last turn began.
    pub heard: bool,
    /// Marshal: the lane stayed silent through an enemy turn while own units stood in range
    /// of its unseen rows, so no enemy guns are believed there (blind fire skips it; foot and
    /// horse keep scouting it for evaders). Cleared when gun fire is heard in it again.
    pub silent: bool,
    /// Enemy turns in a row the lane stayed quiet while own troops stood in its gun range.
    pub quiet: u8,
}

/// Quiet enemy turns in a row (with own troops exposed) before a lane counts as silent: guns
/// that simply had nothing worth shooting for one turn are not written off.
pub const SILENT_TURNS: u8 = 2;

/// One hit taken from an artillery piece the side could not see.
#[derive(Clone, Debug)]
pub struct UnseenHit {
    pub turn: u32,
    pub block: (i32, i32),
    pub dmg: i32,
    pub est_guns: f32,
}

/// Last sighting of one enemy unit.
#[derive(Clone, Debug)]
pub struct Sighting {
    pub id: u32,
    pub kind: Kind,
    pub block: (i32, i32),
    pub turn: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// Per block column.
    pub lanes: Vec<LaneIntel>,
    pub hits: Vec<UnseenHit>,
    pub seen: Vec<Sighting>,
    /// Enemy units seen destroyed: [infantry, cavalry, artillery].
    pub kills: [i32; 3],
    /// Believed chance (0..1) that an enemy soldier stands on each square (index y*cols+x).
    pub occ: Vec<f32>,
    /// Arm of the enemy last spotted on a square (None = unknown).
    pub occ_kind: Vec<Option<Kind>>,
    /// Block the guns keep shelling in the fog until its occupancy drops below OCC_LEAVE.
    pub occ_target: Option<(i32, i32)>,
    /// Last hit taken: damage share by enemy arm [infantry, cavalry, artillery], in percent.
    pub last_mix: Option<[i32; 3]>,
    /// Blocks this side shelled blind, with the turn (a hit does not refill a just-shelled
    /// neighbour row: the guns are not there).
    pub shelled: Vec<((i32, i32), u32)>,
    /// Gunpowder the enemy was seen or heard spending on this side (shots aimed at it, hits
    /// and misses): with the known starting stock, an estimate of what the enemy has left.
    pub foe_powder_spent: i32,
}

/// Occupancy model: the enemy's two deployment rows start at OCC_START; a volley into a block
/// takes OCC_SHELL off its squares; each enemy turn OCC_ROW1_OUT of row 1 moves into row 2 and
/// OCC_ROW2_OUT of row 2 into row 3. A new target needs OCC_PICK; a held one is kept until
/// it drops below OCC_LEAVE.
pub const OCC_START: f32 = 0.75;
pub const OCC_SHELL: f32 = 0.25;
/// Row drift is off: the enemy stations its guns evenly across rows 1-2, and its foot/horse
/// stepping from row 1 into row 2 does not make row 1 reliably fuller, so both rows keep
/// their belief until shelled or seen.
pub const OCC_ROW1_OUT: f32 = 0.0;
pub const OCC_ROW2_OUT: f32 = 0.0;
pub const OCC_PICK: f32 = 0.50;
pub const OCC_LEAVE: f32 = 0.25;
/// After a hit from unseen guns, the row in front of the suspected gun row is raised to this.
pub const OCC_NEAR_ROW: f32 = OCC_START;
/// Per enemy turn, belief in a square last seen holding a gun keeps this share (no marching).
pub const OCC_GUN_FADE: f32 = 0.9;

/// Turns an estimate keeps without new evidence, and how fast it fades per turn.
const LANE_KEEP: u32 = 4;
const LANE_FADE: f32 = 0.8;
/// Ids for ghost guns placed in look-ahead copies (never in the real battle).
#[allow(dead_code)]
pub const GHOST_ID: u32 = 60_000;

impl Memory {
    /// Estimated guns in lane `col` now (faded), with their likely row.
    pub fn suspected(&self, col: i32, turn: u32) -> Option<(f32, i32)> {
        let l = self.lanes.get(col.max(0) as usize)?;
        let age = turn.saturating_sub(l.turn);
        if l.guns <= 0.0 || age > LANE_KEEP {
            return None;
        }
        let g = l.guns * LANE_FADE.powi(age as i32);
        (g >= 0.5).then_some((g, l.row))
    }

    /// One-line summary for the perspective log.
    pub fn summary(&self, turn: u32) -> String {
        let lanes: Vec<String> = (0..self.lanes.len() as i32)
            .filter_map(|c| self.suspected(c, turn).map(|(g, r)| format!("lane {c}: ~{g:.1} gun(s) near row {r}")))
            .collect();
        let recent: Vec<String> = self
            .seen
            .iter()
            .filter(|s| turn.saturating_sub(s.turn) <= 3)
            .map(|s| format!("{}#{}@({},{})t{}", &s.kind.name()[..3], s.id, s.block.0, s.block.1, s.turn))
            .collect();
        format!(
            "memory: unseen-gun lanes [{}]; unseen hits {}; enemy kills inf {} cav {} art {}; last seen [{}]",
            lanes.join("; "),
            self.hits.len(),
            self.kills[0],
            self.kills[1],
            self.kills[2],
            recent.join(" ")
        )
    }
}

fn kind_ix(k: Kind) -> usize {
    match k {
        Kind::Infantry => 0,
        Kind::Cavalry => 1,
        Kind::Artillery => 2,
    }
}

impl Battle {
    /// Can `team` see into block `blk` (any own unit within `fog_range` blocks)?
    pub fn block_seen(&self, p: &Params, team: u8, blk: (i32, i32)) -> bool {
        if !Self::fog_on(p) {
            return true;
        }
        let r = p.i("fog_range").max(0);
        self.units.iter().filter(|u| u.team == team).any(|u| {
            super::squares_at(u.kind, u.x, u.y).any(|(sx, sy)| {
                let b = self.block_of(sx, sy);
                (b.0 - blk.0).abs().max((b.1 - blk.1).abs()) <= r
            })
        })
    }

    fn lane_mut(&mut self, team: u8, col: i32) -> &mut LaneIntel {
        let m = &mut self.mem[(team - 1) as usize];
        let c = col.max(0) as usize;
        if m.lanes.len() <= c {
            m.lanes.resize(c + 1, LaneIntel::default());
        }
        &mut m.lanes[c]
    }

    /// `victim` took `dmg` at `blk` from `shots` gun shots it heard but could not see. Guns
    /// fire straight, so they most likely stand up the same column, in a row the victim cannot
    /// see, between the gun minimum range and `hi` blocks away. One gun fires once a turn, so
    /// the shots heard in a lane this turn are a floor on the guns there; the estimate is
    /// capped by the guns the enemy brought minus those seen destroyed. Returns a log note.
    pub(crate) fn mem_unseen_art(&mut self, p: &Params, victim: u8, blk: (i32, i32), dmg: i32, shots: i32, hi: i32) -> String {
        let dir = if victim == 1 { 1 } else { -1 };
        let lo = p.i("art_min_range").max(1);
        let by_max = self.rows / self.bh;
        let rows: Vec<i32> = (lo..=hi.max(lo)).map(|d| blk.1 + dir * d).filter(|&r| r >= 0 && r < by_max && !self.block_seen(p, victim, (blk.0, r))).collect();
        let turn = self.turn;
        let cap = (p.team(3 - victim, "artillery") - self.mem[(victim - 1) as usize].kills[2]).max(1) as f32;
        let note;
        let mut occ_raise: Option<(i32, i32)> = None;
        let est = if let Some(&far) = rows.last() {
            let l = self.lane_mut(victim, blk.0);
            if l.turn != turn {
                l.dmg_turn = 0;
                l.shots_turn = 0;
            }
            l.dmg_turn += dmg;
            l.shots_turn += shots;
            let age = turn.saturating_sub(l.turn);
            let before = l.guns * LANE_FADE.powi(age as i32);
            l.guns = (l.shots_turn as f32).max(before).min(cap);
            l.row = far;
            l.turn = turn;
            l.heard = true;
            l.silent = false;
            occ_raise = Some((blk.0, far));
            note = format!(
                "T{victim} [memory] heard {shots} unseen gun shot(s), {dmg} dmg at ({},{}): lane {} has {} shot(s) this turn -> est {:.1} gun(s) (was {before:.1}, cap {cap:.0}) near row {far}",
                blk.0, blk.1, blk.0, l.shots_turn, l.guns
            );
            l.guns
        } else {
            note = format!("T{victim} [memory] heard {shots} unseen gun shot(s), {dmg} dmg at ({},{}): every row up lane {} is in sight, so it came along a row (lane unknown)", blk.0, blk.1, blk.0);
            0.0
        };
        self.mem[(victim - 1) as usize].hits.push(UnseenHit { turn, block: blk, dmg, est_guns: est });
        // the suspected gun block is believed occupied again (at least OCC_START), by guns; the
        // row in front of it (toward the victim) may hold them too, so it is raised a little less
        if let Some(b) = occ_raise {
            self.occ_init(victim);
            let (cols, bw, bh, by_max) = (self.cols, self.bw, self.bh, self.rows / self.bh);
            let toward = if victim == 1 { -1 } else { 1 };
            let near_row = b.1 + toward;
            let two_rows = std::env::var("MX_ONEROW").is_err();
            let m = &mut self.mem[(victim - 1) as usize];
            for (row, level) in [(b.1, OCC_START), (near_row, OCC_NEAR_ROW)] {
                if row < 0 || row >= by_max || (row != b.1 && !two_rows) {
                    continue;
                }
                // the row in front was shelled lately and the guns still fire: they are not
                // there, so its belief is not refilled (else it soaks every volley)
                if row != b.1 && m.shelled.iter().any(|&(sb, t)| sb == (b.0, row) && turn.saturating_sub(t) <= 3) {
                    continue;
                }
                for y in row * bh..(row + 1) * bh {
                    for x in b.0 * bw..(b.0 + 1) * bw {
                        let i = (y * cols + x) as usize;
                        m.occ[i] = m.occ[i].max(level);
                        m.occ_kind[i].get_or_insert(Kind::Artillery);
                    }
                }
            }
        }
        note
    }

    /// Full log only: each side's gun estimate per lane next to the real number of enemy guns.
    pub fn truth_line(&self, p: &Params, team: u8) -> String {
        let foe = 3 - team;
        let lanes = (self.cols / self.bw).max(1);
        let parts: Vec<String> = (0..lanes)
            .map(|c| {
                let est = self.mem[(team - 1) as usize].suspected(c, self.turn).map(|g| g.0).unwrap_or(0.0);
                let real = self.units.iter().filter(|u| u.team == foe && u.kind == Kind::Artillery && self.block_of(u.x, u.y).0 == c).count();
                let seen = self.units.iter().filter(|u| u.team == foe && u.kind == Kind::Artillery && self.block_of(u.x, u.y).0 == c && self.sees(p, team, u)).count();
                format!("lane {c}: thinks {est:.1}, real {real} ({seen} in sight)")
            })
            .collect();
        format!("# truth T{team} turn {}: enemy guns {}", self.turn, parts.join("; "))
    }
    /// Note every enemy unit each side can see right now (and guns seen in a lane).
    pub(crate) fn mem_sightings(&mut self, p: &Params) -> Vec<(u8, String)> {
        let turn = self.turn;
        let mut notes = vec![];
        for team in [1u8, 2] {
            let seen: Vec<Sighting> = self
                .units
                .iter()
                .filter(|v| v.team != team && Self::fog_on(p) && self.sees(p, team, v))
                .map(|v| Sighting { id: v.id, kind: v.kind, block: self.block_of(v.x, v.y), turn })
                .collect();
            let mut guns_by_col: Vec<(i32, i32, i32)> = vec![]; // (col, count, row)
            for s in &seen {
                if s.kind == Kind::Artillery {
                    match guns_by_col.iter_mut().find(|g| g.0 == s.block.0) {
                        Some(g) => g.1 += 1,
                        None => guns_by_col.push((s.block.0, 1, s.block.1)),
                    }
                }
            }
            let m = &mut self.mem[(team - 1) as usize];
            for s in seen {
                if s.kind == Kind::Artillery && !m.seen.iter().any(|o| o.id == s.id && o.block == s.block) {
                    notes.push((team, format!("T{team} [memory] sighted enemy art#{} at block ({},{})", s.id, s.block.0, s.block.1)));
                }
                m.seen.retain(|o| o.id != s.id);
                m.seen.push(s);
            }
            for (col, n, row) in guns_by_col {
                let l = self.lane_mut(team, col);
                l.guns = l.guns.max(n as f32);
                l.row = row;
                l.turn = turn;
                l.heard = true;
                l.silent = false;
            }
        }
        notes
    }

    /// Is lane `col` silent for `team` (no enemy guns believed there)?
    pub fn lane_silent(&self, team: u8, col: i32) -> bool {
        self.mem[(team - 1) as usize].lanes.get(col.max(0) as usize).map(|l| l.silent).unwrap_or(false)
    }

    /// `team`'s turn begins, so the enemy just had a whole turn. A lane is silent when no unseen
    /// gun fire landed in it (on any row), no enemy gun is in sight in it, and own units stood
    /// where guns hiding in its unseen rows could have reached them: no enemy guns are believed
    /// there. Its gun estimate and the gun belief in its unseen squares are cleared and it is
    /// marked `silent` (blind fire skips it; scouting goes on, since foot or horse may still be
    /// evading there). Every lane's `heard` flag then resets for the next enemy turn.
    pub(crate) fn mem_lane_silence(&mut self, p: &Params, team: u8) -> Vec<String> {
        self.occ_init(team);
        let (cols, bw, bh, by_max) = (self.cols, self.bw, self.bh, self.rows / self.bh);
        let lanes = (cols / bw).max(1);
        self.lane_mut(team, lanes - 1); // size the lane table
        let lo = p.i("art_min_range").max(1);
        let hi = p.i(&format!("art_range_g{}", p.team(3 - team, "gunpowder").clamp(1, 4)));
        let mut cleared = vec![];
        let mut vote_notes: Vec<String> = vec![];
        // Gunline presumes silence outright after SILENT_TURNS quiet enemy turns (no vote)
        let presume = self.ai_style_of(p, team) == 3;
        for c in 0..lanes {
            let l = &self.mem[(team - 1) as usize].lanes[c as usize];
            if l.heard {
                self.mem[(team - 1) as usize].lanes[c as usize].quiet = 0;
                continue;
            }
            if l.silent || (team == 1 && self.turn <= 1) {
                continue; // already silent, or the enemy has not had a turn yet
            }
            // exposed: an own unit in this lane had an unseen row of it within enemy gun range
            let exposed = self.units.iter().filter(|u| u.team == team).any(|u| {
                let b = self.block_of(u.x, u.y);
                b.0 == c && (0..by_max).any(|r| {
                    let d = (r - b.1).abs();
                    d >= lo && d <= hi && !self.block_seen(p, team, (c, r))
                })
            });
            if exposed {
                let l = &mut self.mem[(team - 1) as usize].lanes[c as usize];
                l.quiet += 1;
                if l.quiet >= SILENT_TURNS {
                    // The logic only builds the two options; Marshal's entropy votes:
                    //   plan 1 treat the lane as silent (clear its gun memory, stop blind fire)
                    //   plan 2 keep suspecting guns there (memory and blind fire stay)
                    // A kept lane is watched again for another SILENT_TURNS quiet turns.
                    // MX_NOSILENTVOTE (A/B tests): the old logic, always treat as silent
                    let vote = std::env::var("MX_NOSILENTVOTE").is_err() && !presume;
                    let leave = !vote || super::ai_rand_below(2) == 0;
                    super::ai::note_decision(team, true, vote);
                    let was = l.guns;
                    if leave {
                        cleared.push(c);
                    } else {
                        l.quiet = 0;
                    }
                    let line = if vote {
                        format!(
                            "T{team} [AI] lane {c} quiet for {SILENT_TURNS} enemy turns: entropy vote plan 1 treat as silent (clear ~{was:.1} suspected gun(s), stop blind fire) | plan 2 keep suspecting guns -> plan {}",
                            if leave { 1 } else { 2 }
                        )
                    } else {
                        format!("T{team} [AI] lane {c} quiet for {SILENT_TURNS} enemy turns: presumed silent, no guns left there (clear ~{was:.1} suspected gun(s))")
                    };
                    vote_notes.push(line);
                }
            }
        }
        let mut notes = vote_notes;
        for &c in &cleared {
            let unseen: Vec<i32> = (0..by_max).filter(|&by| !self.block_seen(p, team, (c, by))).collect();
            let m = &mut self.mem[(team - 1) as usize];
            let was = m.lanes[c as usize].guns;
            m.lanes[c as usize].guns = 0.0;
            m.lanes[c as usize].silent = true;
            for by in unseen {
                for y in by * bh..(by + 1) * bh {
                    for x in c * bw..(c + 1) * bw {
                        let i = (y * cols + x) as usize;
                        if m.occ_kind[i] == Some(Kind::Artillery) {
                            m.occ[i] = 0.0;
                            m.occ_kind[i] = None;
                        }
                    }
                }
            }
            notes.push(format!("T{team} [memory] lane {c} silent for {SILENT_TURNS} enemy turns with own troops in gun range: no enemy guns believed there (was ~{was:.1}); guns stop blind fire into it, scouts keep searching it"));
        }
        for l in self.mem[(team - 1) as usize].lanes.iter_mut() {
            l.heard = false;
        }
        notes
    }

    /// `team` saw enemy unit `v` destroyed.
    pub(crate) fn mem_kill(&mut self, team: u8, v: &Unit) {
        let m = &mut self.mem[(team - 1) as usize];
        m.kills[kind_ix(v.kind)] += 1;
        m.seen.retain(|s| s.id != v.id);
        if v.kind == Kind::Artillery {
            let col = self.block_of(v.x, v.y).0;
            let l = self.lane_mut(team, col);
            l.guns = (l.guns - 1.0).max(0.0);
        }
    }

    /// Danger to a unit of `team` standing in `blk` from suspected unseen guns in its lane.
    pub fn mem_danger(&self, p: &Params, team: u8, blk: (i32, i32)) -> f32 {
        let Some((g, row)) = self.mem[(team - 1) as usize].suspected(blk.0, self.turn) else { return 0.0 };
        let d = (row - blk.1).abs();
        let hi = p.i(&format!("art_range_g{}", p.team(3 - team, "gunpowder").clamp(1, 4)));
        if d >= p.i("art_min_range").max(1) && d <= hi {
            g
        } else {
            0.0
        }
    }

    /// Look-ahead only (a fog view copy): add enemy "ghost" guns where memory suspects them,
    /// so plans are scored against guns the side cannot see. Never call on the real battle.
    #[allow(dead_code)]
    pub(crate) fn add_ghost_guns(&mut self, p: &Params, team: u8) {
        if !self.fogged {
            return;
        }
        let foe = 3 - team;
        let hp = Self::stats(p, foe, Kind::Artillery).0.max(1) + self.nat[(foe - 1) as usize].hp;
        let mut next = GHOST_ID;
        for col in 0..self.cols / self.bw {
            let Some((g, row)) = self.mem[(team - 1) as usize].suspected(col, self.turn) else { continue };
            if self.units.iter().any(|v| v.team == foe && self.block_of(v.x, v.y) == (col, row)) {
                continue; // something is already known there
            }
            let mut n = (g.round() as i32).clamp(1, 3);
            'place: for y in row * self.bh..(row + 1) * self.bh {
                for x in col * self.bw..(col + 1) * self.bw {
                    if n == 0 {
                        break 'place;
                    }
                    if self.fits(Kind::Artillery, x, y, u32::MAX) {
                        let ammo = Self::pouch(p, Kind::Artillery);
                        self.units.push(Unit { id: next, team: foe, kind: Kind::Artillery, hp, x, y, traveled: 0, attacks: 0, spent: 0, off_mod: 0, def_mod: 0, acc_mod: 0, ammo });
                        next += 1;
                        n -= 1;
                    }
                }
            }
        }
    }

    // ---- occupancy grid ---------------------------------------------------------------

    /// Block row `by` counted from `team`'s enemy edge (1 = the enemy's back row).
    pub fn enemy_row(&self, team: u8, by: i32) -> i32 {
        if team == 1 {
            self.rows / self.bh - by
        } else {
            by + 1
        }
    }

    /// First use: the enemy's rows 1-2 at OCC_START, the rest empty.
    fn occ_init(&mut self, team: u8) {
        let n = (self.cols * self.rows) as usize;
        if self.mem[(team - 1) as usize].occ.len() == n {
            return;
        }
        let v: Vec<f32> = (0..self.rows)
            .flat_map(|y| {
                let r = self.enemy_row(team, y / self.bh);
                (0..self.cols).map(move |_| if r == 1 || r == 2 { OCC_START } else { 0.0 })
            })
            .collect();
        let m = &mut self.mem[(team - 1) as usize];
        m.occ = v;
        m.occ_kind = vec![None; n];
    }

    /// The enemy of `team` just had a turn: part of its row 1 moves up into row 2, and part
    /// of row 2 into row 3 (unspotted belief; `occ_spot` then overwrites what is in sight).
    pub(crate) fn occ_flow(&mut self, team: u8) {
        self.occ_init(team);
        let (cols, bh, by_max) = (self.cols, self.bh, self.rows / self.bh);
        // block rows of enemy rows 1, 2, 3, and the square step toward `team`
        let (b1, step) = if team == 1 { (by_max - 1, -1) } else { (0, 1) };
        let m = &mut self.mem[(team - 1) as usize];
        for off in 0..bh {
            for x in 0..cols {
                let sq = |br: i32| -> Option<usize> {
                    (br >= 0 && br < by_max).then(|| ((br * bh + off) * cols + x) as usize)
                };
                let (s1, s2, s3) = (sq(b1), sq(b1 + step), sq(b1 + 2 * step));
                // a square last seen holding a gun does not march: guns rarely advance, so its
                // belief only fades in place (OCC_GUN_FADE per enemy turn)
                let gun = |s: Option<usize>| s.map(|i| m.occ_kind[i] == Some(Kind::Artillery)).unwrap_or(false);
                let (g1, g2) = (gun(s1), gun(s2));
                let a = if g1 { 0.0 } else { s1.map(|i| m.occ[i]).unwrap_or(0.0) };
                let b = if g2 { 0.0 } else { s2.map(|i| m.occ[i]).unwrap_or(0.0) };
                for (s, g) in [(s1, g1), (s2, g2)] {
                    if let (Some(i), true) = (s, g) {
                        m.occ[i] *= OCC_GUN_FADE;
                    }
                }
                if let (Some(i), false) = (s1, g1) {
                    m.occ[i] = a * (1.0 - OCC_ROW1_OUT);
                }
                if let Some(i) = s2 {
                    if g2 {
                        m.occ[i] = (m.occ[i] + a * OCC_ROW1_OUT).min(1.0);
                    } else {
                        m.occ[i] = (b * (1.0 - OCC_ROW2_OUT) + a * OCC_ROW1_OUT).min(1.0);
                    }
                }
                if let Some(i) = s3 {
                    m.occ[i] = (m.occ[i] + b * OCC_ROW2_OUT).min(1.0);
                }
            }
        }
    }

    /// Squares `team` can see are known: 100% with the arm where an enemy stands, else 0%.
    pub(crate) fn occ_spot(&mut self, p: &Params, team: u8) {
        self.occ_init(team);
        let cols = self.cols;
        let mut set: Vec<(usize, f32, Option<Kind>)> = vec![];
        for by in 0..self.rows / self.bh {
            for bx in 0..self.cols / self.bw {
                if !self.block_seen(p, team, (bx, by)) {
                    continue;
                }
                for y in by * self.bh..(by + 1) * self.bh {
                    for x in bx * self.bw..(bx + 1) * self.bw {
                        let who = self.units.iter().find(|u| u.team != team && super::squares_at(u.kind, u.x, u.y).any(|q| q == (x, y)));
                        set.push(((y * cols + x) as usize, if who.is_some() { 1.0 } else { 0.0 }, who.map(|u| u.kind)));
                    }
                }
            }
        }
        let m = &mut self.mem[(team - 1) as usize];
        for (i, v, k) in set {
            m.occ[i] = v;
            m.occ_kind[i] = k;
        }
    }

    /// `team` shelled block `blk` blind: its squares lose OCC_SHELL, and it is the held target.
    pub(crate) fn occ_fired(&mut self, team: u8, blk: (i32, i32)) {
        self.occ_init(team);
        let (cols, bw, bh) = (self.cols, self.bw, self.bh);
        let m = &mut self.mem[(team - 1) as usize];
        for y in blk.1 * bh..(blk.1 + 1) * bh {
            for x in blk.0 * bw..(blk.0 + 1) * bw {
                let i = (y * cols + x) as usize;
                m.occ[i] = (m.occ[i] - OCC_SHELL).max(0.0);
            }
        }
        m.occ_target = Some(blk);
        let turn = self.turn;
        let m = &mut self.mem[(team - 1) as usize];
        m.shelled.retain(|s| s.0 != blk);
        m.shelled.push((blk, turn));
    }

    /// `team` heard enemy guns fire into block `blk` (it sees that block) and miss: the lane
    /// is not silent, and the powder counts toward the enemy's spending.
    pub(crate) fn mem_heard_miss(&mut self, p: &Params, team: u8, blk: (i32, i32), shots: i32) {
        if !self.block_seen(p, team, blk) {
            return;
        }
        let l = self.lane_mut(team, blk.0);
        l.heard = true;
        l.silent = false;
        self.mem[(team - 1) as usize].foe_powder_spent += shots * Self::powder_cost(p, Kind::Artillery);
    }

    /// Estimated cannon shots the enemy of `team` has left (None: unlimited powder).
    pub fn foe_gun_shots_left(&self, p: &Params, team: u8) -> Option<i32> {
        let foe = 3 - team;
        if p.i("use_powder") == 0 {
            return None;
        }
        let stock = p.team(foe, "powder");
        if stock < 0 {
            return None;
        }
        let left = (stock - self.mem[(team - 1) as usize].foe_powder_spent).max(0);
        Some(left / Self::powder_cost(p, Kind::Artillery).max(1))
    }

    /// Mean believed occupancy of block `blk` for `team` (OCC model before first use).
    pub fn block_occ(&self, team: u8, blk: (i32, i32)) -> f32 {
        let m = &self.mem[(team - 1) as usize];
        let mut s = 0.0;
        let mut n = 0;
        for y in blk.1 * self.bh..(blk.1 + 1) * self.bh {
            for x in blk.0 * self.bw..(blk.0 + 1) * self.bw {
                let i = (y * self.cols + x) as usize;
                s += m.occ.get(i).copied().unwrap_or_else(|| {
                    let r = self.enemy_row(team, blk.1);
                    if r == 1 || r == 2 { OCC_START } else { 0.0 }
                });
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { s / n as f32 }
    }

    /// Log line: believed occupancy of every block above 0, enemy-row numbered.
    pub fn occ_summary(&self, team: u8) -> String {
        let mut parts = vec![];
        for by in 0..self.rows / self.bh {
            for bx in 0..self.cols / self.bw {
                let o = self.block_occ(team, (bx, by));
                if o >= 0.05 {
                    let m = &self.mem[(team - 1) as usize];
                    let mut kinds: Vec<&str> = vec![];
                    for y in by * self.bh..(by + 1) * self.bh {
                        for x in bx * self.bw..(bx + 1) * self.bw {
                            if let Some(Some(k)) = m.occ_kind.get((y * self.cols + x) as usize) {
                                let c = match k { Kind::Infantry => "i", Kind::Cavalry => "c", Kind::Artillery => "a" };
                                if !kinds.contains(&c) {
                                    kinds.push(c);
                                }
                            }
                        }
                    }
                    let k = if kinds.is_empty() { "u".to_string() } else { kinds.join("") };
                    parts.push(format!("({bx},{by}) r{} {:.0}%{k}", self.enemy_row(team, by), o * 100.0));
                }
            }
        }
        let tgt = self.mem[(team - 1) as usize].occ_target.map(|b| format!(" | gun target ({},{})", b.0, b.1)).unwrap_or_default();
        format!("[memory] occupancy: {}{tgt}", if parts.is_empty() { "none".into() } else { parts.join(" ") })
    }

    // ---- perspective logs -------------------------------------------------------------

    /// Route log lines added since the last tag that nobody tagged: a line about one team
    /// ("T1 ...", "T2 ...") goes to that team, anything else (turns, victory) to both.
    fn view_route(&mut self, end: usize) {
        let start = self.view_mark.min(end);
        for i in start..end {
            let l = &self.log[i];
            let to = if l.starts_with("T1 ") || l.starts_with("T1:") {
                [true, false]
            } else if l.starts_with("T2 ") || l.starts_with("T2:") {
                [false, true]
            } else {
                [true, true]
            };
            for t in 0..2 {
                if to[t] {
                    self.views[t].push(self.log[i].clone());
                }
            }
        }
        self.view_mark = self.view_mark.max(end);
    }

    /// Bring both perspective logs up to date with the full log.
    pub fn view_flush(&mut self) {
        if self.record {
            let n = self.log.len();
            self.view_mark = self.view_mark.min(n);
            self.view_route(n);
        }
    }

    /// The line just pushed to the log is told to each team as given (None = that team does
    /// not learn of it).
    pub(crate) fn view_tag(&mut self, lines: [Option<String>; 2]) {
        if !self.record {
            return;
        }
        let n = self.log.len();
        self.view_mark = self.view_mark.min(n.saturating_sub(1));
        self.view_route(n.saturating_sub(1));
        for (t, l) in lines.into_iter().enumerate() {
            if let Some(l) = l {
                self.views[t].push(l);
            }
        }
        self.view_mark = n;
    }

    /// A line in the full log that only `team` learns of.
    pub(crate) fn log_side(&mut self, team: u8, line: String) {
        self.log.push(line.clone());
        let mut lines = [None, None];
        lines[(team - 1) as usize] = Some(line);
        self.view_tag(lines);
    }

    /// The AI's reason for a decision (`T1 [AI] ...`), written only for the real battle with
    /// logging on; it reaches the full log and the deciding side's view.
    pub(crate) fn ai_note(&mut self, f: impl FnOnce() -> String) {
        if self.explain {
            let m = format!("T{} [AI] {}", self.active, f());
            self.log.push(m);
        }
    }

    /// A line for the full log only (not in either side's view), e.g. the truth check.
    pub(crate) fn log_full_only(&mut self, line: String) {
        self.view_flush();
        self.log.push(line);
        if self.record {
            self.view_mark = self.log.len();
        }
    }

    /// A line only `team` writes (not in the full log).
    pub(crate) fn view_note(&mut self, team: u8, line: String) {
        if !self.record {
            return;
        }
        self.view_flush();
        self.views[(team - 1) as usize].push(line);
    }
}
