//! Battle sound effects.
//!
//! Sounds come from a user-editable config file, `sounds/sounds.ini`, that lives in the same
//! folder as the sound files:
//!
//! ```text
//! artillery_attack_1=cannon_big.wav
//! artillery_attack_2=cannon_small.ogg
//! artillery_move_1=
//! ```
//!
//! Slots: {infantry,cavalry,artillery}_{attack,move,hurt,die}_{1..MAX_VARIANTS} and
//! melee_strike_{1..4} (non-Native cavalry sabre strikes at distance <= 1, or same-block
//! bayonet/melee clashes). Paths are
//! relative to the `sounds` folder (absolute paths also work). Supported: WAV (PCM) and OGG Vorbis.
//! A slot with no configured file falls back to the generated samples in assets/sfx
//! (made by `cargo run --bin sfxgen`; there is no generated "hurt").
//! When an event happens, one of the slot's loaded variants is played: a random one, or the
//! one picked in the Sounds window (picks/volume are kept in battle_sounds.ini).
use crate::sim::{Battle, Kind, VolleySound};
use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use std::path::{Path, PathBuf};

pub const SLOTS: [&str; 13] = [
    "infantry_attack",
    "infantry_move",
    "infantry_hurt",
    "infantry_die",
    "cavalry_attack",
    "cavalry_move",
    "cavalry_hurt",
    "cavalry_die",
    "artillery_attack",
    "artillery_move",
    "artillery_hurt",
    "artillery_die",
    "melee_strike",
];
/// sabre / bayonet clash (non-Native cavalry at block distance <= 1, or same-block melee)
pub const MELEE: usize = 12;
/// variants per slot shown in the Sounds window and read from the config
pub const VARIANTS: usize = 4;
pub const SOUND_DIR: &str = "sounds";
pub const CONFIG: &str = "sounds.ini";
const INI: &str = "battle_sounds.ini";

#[derive(Clone, Copy, PartialEq)]
pub enum Ev {
    Attack = 0,
    Move = 1,
    Hurt = 2,
    Die = 3,
}

pub fn slot_of(k: Kind, e: Ev) -> usize {
    let base = match k {
        Kind::Infantry => 0,
        Kind::Cavalry => 4,
        Kind::Artillery => 8,
    };
    base + e as usize
}

#[derive(Clone, PartialEq)]
pub struct Choice {
    pub pick: [usize; SLOTS.len()], // 0-based variant per slot (used when random = false)
    pub random: bool,
    pub enabled: bool,
    pub volume: f32,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { pick: [0; SLOTS.len()], random: true, enabled: true, volume: 0.8 }
    }
}

pub struct Sfx {
    sounds: Vec<Vec<Option<Sound>>>,
    /// display name of each loaded variant (file name, "gen:" prefix for generated fallback)
    pub files: Vec<Vec<Option<String>>>,
    /// problems found while loading the config (for the API / log)
    pub errors: Vec<String>,
    pub c: Choice,
    pub last: Vec<String>,
    pub played: u32,
    /// (id, kind, x, y, attacks, hp, team)
    snap: Option<Vec<(u32, Kind, i32, i32, i32, i32, u8)>>,
    rng: u32,
    /// Staggered volley shots waiting to start: (start time in seconds, slot, volume).
    queue: Vec<(f64, usize, f32)>,
}

/// Most attack sounds one volley may start (keeps big volleys from flooding the mixer).
const MAX_VOLLEY_VOICES: usize = 10;

fn find_dir(rel: &str) -> PathBuf {
    let local = PathBuf::from(rel);
    // browser: always relative to the page (files are fetched over HTTP)
    if cfg!(target_arch = "wasm32") || local.is_dir() {
        local
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
    }
}

/// Writes an empty template config so the user sees every slot name.
fn write_template(path: &Path) {
    let mut s = String::from(
        "# The Age of Colonials - battle sound config\n\
         # Put this file and your sound files in the same folder (the `sounds` folder).\n\
         # Supported formats: .wav (PCM 8/16-bit) and .ogg (Ogg Vorbis). MP3 is NOT supported.\n\
         # Values are file names relative to this folder. A slot left completely empty uses the\n\
         # built-in samples; once any variant of a slot is set, only your files are used.\n\
         # Up to 4 variants per slot; one is picked at random each time (or the one chosen in the\n\
         # in-game Sounds window). Restart the battle program, or press Reload in the Sounds window.\n",
    );
    for slot in SLOTS {
        s += "\n";
        for n in 1..=VARIANTS {
            s += &format!("{slot}_{n}=\n");
        }
    }
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, s);
}

impl Sfx {
    pub async fn load() -> Self {
        let mut s = Sfx { sounds: vec![], files: vec![], errors: vec![], c: Self::load_ini(), last: vec![], played: 0, snap: None, rng: 0x9E37_79B9, queue: vec![] };
        s.reload().await;
        s
    }

    /// (Re)read sounds/sounds.ini and load every referenced file.
    pub async fn reload(&mut self) {
        let dir = find_dir(SOUND_DIR);
        let cfg = dir.join(CONFIG);
        #[cfg(not(target_arch = "wasm32"))]
        if !cfg.exists() {
            write_template(&cfg);
        }
        let mut map: Vec<(String, String)> = vec![];
        // desktop: read from disk; browser: fetched over HTTP from the site's sounds/ folder
        if let Ok(txt) = macroquad::file::load_string(&cfg.to_string_lossy()).await {
            for line in txt.lines() {
                let line = line.trim();
                if line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let v = v.trim().trim_matches('"');
                    if !v.is_empty() {
                        map.push((k.trim().to_lowercase(), v.to_string()));
                    }
                }
            }
        }
        let gen_dir = find_dir("assets/sfx");
        let mut errors = vec![];
        let mut sounds = vec![];
        let mut files = vec![];
        for slot in SLOTS {
            let (mut row, mut names) = (vec![], vec![]);
            // built-in samples only for a slot the config leaves completely empty
            let slot_configured = map.iter().any(|(k, _)| k.rsplit_once('_').map(|(s, n)| s == slot && n.parse::<usize>().is_ok()).unwrap_or(false));
            for n in 1..=VARIANTS {
                let key = format!("{slot}_{n}");
                let mut snd = None;
                let mut name = None;
                if let Some((_, file)) = map.iter().find(|(k, _)| *k == key) {
                    let p = if Path::new(file).is_absolute() { PathBuf::from(file) } else { dir.join(file) };
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                    if ext != "wav" && ext != "ogg" {
                        errors.push(format!("{key}: {file} - unsupported type .{ext} (use .wav or .ogg)"));
                    } else {
                        match macroquad::file::load_file(&p.to_string_lossy()).await {
                            Ok(bytes) => match load_sound_from_bytes(&bytes).await {
                                Ok(s) => {
                                    snd = Some(s);
                                    name = Some(file.clone());
                                }
                                Err(e) => errors.push(format!("{key}: {file} - cannot decode ({e:?})")),
                            },
                            Err(e) => errors.push(format!("{key}: {file} - {e}")),
                        }
                    }
                } else if !slot_configured {
                    // fallback: generated sample (walk = move); none for hurt
                    let gen = slot.replace("_move", "_walk");
                    let gp = gen_dir.join(format!("{gen}_{n}.wav"));
                    if !slot.ends_with("_hurt") {
                        if let Ok(bytes) = macroquad::file::load_file(&gp.to_string_lossy()).await {
                            if let Ok(s) = load_sound_from_bytes(&bytes).await {
                                snd = Some(s);
                                name = Some(format!("gen:{gen}_{n}.wav"));
                            }
                        }
                    }
                }
                row.push(snd);
                names.push(name);
            }
            sounds.push(row);
            files.push(names);
        }
        let n_user = files.iter().flatten().flatten().filter(|f| !f.starts_with("gen:")).count();
        let n_gen = files.iter().flatten().flatten().filter(|f| f.starts_with("gen:")).count();
        eprintln!("sfx: {} -> {n_user} configured sounds, {n_gen} built-in fallbacks", cfg.display());
        for e in &errors {
            eprintln!("sfx: {e}");
        }
        self.sounds = sounds;
        self.files = files;
        self.errors = errors;
    }

    pub fn config_path() -> PathBuf {
        find_dir(SOUND_DIR).join(CONFIG)
    }

    pub fn load_ini() -> Choice {
        let mut c = Choice::default();
        let Some(txt) = crate::storage::read(INI) else { return c };
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "enabled" => c.enabled = v != "0",
                "random" => c.random = v != "0",
                "volume" => c.volume = v.parse::<f32>().unwrap_or(0.8).clamp(0.0, 1.0),
                _ => {
                    if let (Some(i), Ok(n)) = (SLOTS.iter().position(|s| *s == k), v.parse::<usize>()) {
                        c.pick[i] = n.clamp(1, VARIANTS) - 1;
                    }
                }
            }
        }
        c
    }

    pub fn save_ini(&self) -> bool {
        let mut s = format!(
            "# battle sound playback choices (files are set in {SOUND_DIR}/{CONFIG})\nenabled={}\nrandom={}\nvolume={}\n",
            self.c.enabled as u8, self.c.random as u8, self.c.volume
        );
        for (i, k) in SLOTS.iter().enumerate() {
            s += &format!("{k}={}\n", self.c.pick[i] + 1);
        }
        crate::storage::write(INI, &s)
    }

    fn push_last(&mut self, s: String) {
        self.last.push(s);
        if self.last.len() > 12 {
            self.last.remove(0);
        }
    }

    fn rand(&mut self) -> u32 {
        // xorshift32
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    pub fn has(&self, slot: usize, n: usize) -> bool {
        self.files.get(slot).and_then(|r| r.get(n)).map(|f| f.is_some()).unwrap_or(false)
    }

    /// Audition a variant (plays even when sound is switched off).
    pub fn audition(&mut self, slot: usize, n: usize) -> bool {
        let Some(Some(snd)) = self.sounds.get(slot).and_then(|r| r.get(n)) else { return false };
        play_sound(snd, PlaySoundParams { looped: false, volume: self.c.volume.max(0.05) });
        self.played += 1;
        self.push_last(format!("audition:{}_{}", SLOTS[slot], n + 1));
        true
    }

    /// Battle event: plays a random loaded variant (or the picked one) of the slot.
    pub fn trigger(&mut self, slot: usize) {
        self.trigger_vol(slot, 1.0);
    }

    /// Like `trigger`, at `gain` x the configured volume. Each call picks its own variant, and
    /// every call starts a new voice: the mixer overlaps voices, even of the same file.
    pub fn trigger_vol(&mut self, slot: usize, gain: f32) {
        let loaded: Vec<usize> = (0..VARIANTS).filter(|&n| self.has(slot, n)).collect();
        if loaded.is_empty() {
            self.push_last(format!("{}(no file)", SLOTS[slot]));
            return;
        }
        let n = if self.c.random || !loaded.contains(&self.c.pick[slot]) { loaded[self.rand() as usize % loaded.len()] } else { self.c.pick[slot] };
        let name = format!("{}_{}", SLOTS[slot], n + 1);
        if self.c.enabled && self.c.volume > 0.0 {
            if let Some(Some(snd)) = self.sounds.get(slot).and_then(|r| r.get(n)) {
                play_sound(snd, PlaySoundParams { looped: false, volume: self.c.volume * gain });
                self.played += 1;
                self.push_last(name);
                return;
            }
        }
        self.push_last(format!("{name}(muted)"));
    }

    pub fn rebase(&mut self) {
        self.snap = None;
        self.queue.clear();
    }

    /// The attack voices one volley plays, in firing order, for the given mode.
    /// `counts[slot]` = attackers per attack/melee slot this frame.
    pub fn volley_voices(counts: &[u32; SLOTS.len()], mode: VolleySound) -> Vec<usize> {
        // heaviest arm first: artillery > cavalry > infantry, close-quarters clash last
        let order = [slot_of(Kind::Artillery, Ev::Attack), slot_of(Kind::Cavalry, Ev::Attack), slot_of(Kind::Infantry, Ev::Attack), MELEE];
        match mode {
            VolleySound::One => order.iter().copied().find(|&s| counts[s] > 0).into_iter().collect(),
            _ => order.iter().flat_map(|&s| std::iter::repeat(s).take(counts[s] as usize)).take(MAX_VOLLEY_VOICES).collect(),
        }
    }

    /// Compare with last frame and play the sounds: attack when attack count rose (one voice
    /// per attacker, shaped by `mode`), move when a position changed (one per unit type).
    /// Hurt / die are detected but switched off for now. `gap` = seconds between staggered shots.
    pub fn observe(&mut self, b: &Battle, mode: VolleySound, gap: f32) {
        let t = macroquad::time::get_time();
        // start queued staggered shots that are due
        let mut due = vec![];
        self.queue.retain(|&(at, s, g)| {
            if at <= t {
                due.push((s, g));
                false
            } else {
                true
            }
        });
        for (s, g) in due {
            self.trigger_vol(s, g);
        }
        let now: Vec<(u32, Kind, i32, i32, i32, i32, u8)> = b.units.iter().map(|u| (u.id, u.kind, u.x, u.y, u.attacks, u.hp, u.team)).collect();
        if let Some(old) = self.snap.take() {
            let mut fire = [0u32; SLOTS.len()];
            for &(id, k, x, y, a, hp, team) in &old {
                match now.iter().find(|n| n.0 == id) {
                    None => fire[slot_of(k, Ev::Die)] += 1,
                    Some(n) => {
                        if n.4 > a {
                            if k != Kind::Artillery && Self::melee(b, &old, &now, team, k, n.2, n.3) {
                                fire[MELEE] += 1;
                            } else {
                                fire[slot_of(k, Ev::Attack)] += 1;
                            }
                        }
                        if n.5 < hp {
                            fire[slot_of(k, Ev::Hurt)] += 1;
                        }
                        if (n.2, n.3) != (x, y) {
                            fire[slot_of(k, Ev::Move)] += 1;
                        }
                    }
                }
            }
            for k in [Kind::Infantry, Kind::Cavalry, Kind::Artillery] {
                if fire[slot_of(k, Ev::Move)] > 0 {
                    self.trigger(slot_of(k, Ev::Move));
                }
            }
            let voices = Self::volley_voices(&fire, mode);
            // every voice at full volume: overlapping shots add up in the mixer (a big volley is loud)
            let gain = 1.0;
            for (n, s) in voices.into_iter().enumerate() {
                if mode == VolleySound::Staggered && n > 0 {
                    self.queue.push((t + (gap.max(0.0) * n as f32) as f64, s, gain));
                } else {
                    self.trigger_vol(s, if mode == VolleySound::One { 1.0 } else { gain });
                }
            }
        }
        self.snap = Some(now);
    }

    /// Close-quarters melee strike? Infantry and (carbine-armed) cavalry melee triggers only
    /// at distance 0 (same block).
    /// The enemies hit this frame (HP dropped or gone) decide; if nobody was hit (a miss),
    /// any enemy within that close-quarters distance counts.
    fn melee(b: &Battle, old: &[(u32, Kind, i32, i32, i32, i32, u8)], now: &[(u32, Kind, i32, i32, i32, i32, u8)], team: u8, kind: Kind, x: i32, y: i32) -> bool {
        // cavalry fight with carbines (all nations): like infantry, only a same-block clash is melee
        let _ = (team, kind == Kind::Cavalry);
        let max_dist = 0;
        let close = |o: &&(u32, Kind, i32, i32, i32, i32, u8)| -> bool {
            (0..kind.len()).any(|d1| {
                (0..o.1.len()).any(|d2| {
                    let (p1, p2) = if b.range_blocks {
                        (b.block_of(x, y + d1), b.block_of(o.2, o.3 + d2))
                    } else {
                        ((x, y + d1), (o.2, o.3 + d2))
                    };
                    (p1.0 - p2.0).abs().max((p1.1 - p2.1).abs()) <= max_dist
                })
            })
        };
        let enemies = old.iter().filter(|o| o.6 != team);
        let hit: Vec<_> = enemies.clone().filter(|o| now.iter().find(|n| n.0 == o.0).map(|n| n.5 < o.5).unwrap_or(true)).collect();
        if !hit.is_empty() {
            hit.iter().any(close)
        } else {
            enemies.filter(|o| close(o)).next().is_some()
        }
    }

    pub fn json(&self, window: bool) -> String {
        let q = |s: &str| format!("\"{}\"", s.replace('\\', "/").replace('"', "'"));
        let slots: Vec<String> = SLOTS.iter().map(|s| q(s)).collect();
        let files: Vec<String> = SLOTS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let f: Vec<String> = self.files[i].iter().map(|f| f.as_deref().map(q).unwrap_or("null".into())).collect();
                format!("\"{s}\":[{}]", f.join(","))
            })
            .collect();
        let choice: Vec<String> = SLOTS.iter().enumerate().map(|(i, s)| format!("\"{s}\":{}", self.c.pick[i] + 1)).collect();
        let errs: Vec<String> = self.errors.iter().map(|e| q(e)).collect();
        format!(
            "{{\"config\":{},\"slots\":[{}],\"files\":{{{}}},\"errors\":[{}],\"choice\":{{{}}},\"random\":{},\"enabled\":{},\"volume\":{},\"window\":{window},\"played\":{},\"last_sounds\":{}}}",
            q(&Self::config_path().display().to_string()),
            slots.join(","),
            files.join(","),
            errs.join(","),
            choice.join(","),
            self.c.random,
            self.c.enabled,
            self.c.volume,
            self.played,
            self.last_json()
        )
    }

    pub fn last_json(&self) -> String {
        let l: Vec<String> = self.last.iter().map(|s| format!("\"{s}\"")).collect();
        format!("[{}]", l.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{set_team_nations, Nation};
    use crate::sim::Params;

    #[test]
    fn volley_voices_follow_mode() {
        let mut c = [0u32; SLOTS.len()];
        c[slot_of(Kind::Infantry, Ev::Attack)] = 4;
        c[slot_of(Kind::Cavalry, Ev::Attack)] = 1;
        c[slot_of(Kind::Artillery, Ev::Attack)] = 1;
        let art = slot_of(Kind::Artillery, Ev::Attack);
        let cav = slot_of(Kind::Cavalry, Ev::Attack);
        let inf = slot_of(Kind::Infantry, Ev::Attack);
        assert_eq!(Sfx::volley_voices(&c, VolleySound::One), vec![art]);
        assert_eq!(Sfx::volley_voices(&c, VolleySound::AllAtOnce), vec![art, cav, inf, inf, inf, inf]);
        assert_eq!(Sfx::volley_voices(&c, VolleySound::Staggered).len(), 6);
        c[inf] = 40;
        assert_eq!(Sfx::volley_voices(&c, VolleySound::Staggered).len(), MAX_VOLLEY_VOICES);
        c[art] = 0;
        assert_eq!(Sfx::volley_voices(&c, VolleySound::One), vec![cav]);
    }

    #[test]
    fn melee_detection_respects_cavalry_sabre_and_natives_carbine() {
        let p = Params::defaults();
        let b = Battle::new(&p);
        assert!(b.range_blocks);
        // Team 1 Britain (sabre cavalry), Team 2 Natives (carbine cavalry)
        set_team_nations([Some(Nation::Britain), Some(Nation::Natives)]);
        let old = vec![
            (1, Kind::Cavalry, 0, 0, 0, 10, 1),
            (2, Kind::Infantry, 0, 0, 0, 7, 1),
            (3, Kind::Cavalry, 0, 2, 0, 10, 2), // block (0,1), dist 1 from (0,0)
            (4, Kind::Infantry, 0, 4, 0, 7, 2), // block (0,2), dist 2 from (0,0)
        ];
        // Hit enemy #3 at block (0,1), dist 1 from attacker at block (0,0)
        let now_hit_near = vec![
            (1, Kind::Cavalry, 0, 0, 1, 10, 1),
            (2, Kind::Infantry, 0, 0, 0, 7, 1),
            (3, Kind::Cavalry, 0, 2, 0, 5, 2),
            (4, Kind::Infantry, 0, 4, 0, 7, 2),
        ];
        // cavalry's primary weapon is the carbine: a dist-1 strike is gunfire, not a sabre clash
        assert!(!Sfx::melee(&b, &old, &now_hit_near, 1, Kind::Cavalry, 0, 0));
        assert!(!Sfx::melee(&b, &old, &now_hit_near, 1, Kind::Infantry, 0, 0));
        // Native cavalry at dist 1 uses carbines (not melee)
        let now_native_cav = vec![
            (1, Kind::Cavalry, 0, 0, 0, 6, 1),
            (2, Kind::Infantry, 0, 0, 0, 7, 1),
            (3, Kind::Cavalry, 0, 2, 1, 10, 2),
            (4, Kind::Infantry, 0, 4, 0, 7, 2),
        ];
        assert!(!Sfx::melee(&b, &old, &now_native_cav, 2, Kind::Cavalry, 0, 2));
        // Same block (dist 0) infantry attack is bayonet melee
        let old_same = vec![
            (2, Kind::Infantry, 0, 0, 0, 7, 1),
            (4, Kind::Infantry, 1, 0, 0, 7, 2),
        ];
        let now_same = vec![
            (2, Kind::Infantry, 0, 0, 1, 7, 1),
            (4, Kind::Infantry, 1, 0, 0, 4, 2),
        ];
        assert!(Sfx::melee(&b, &old_same, &now_same, 1, Kind::Infantry, 0, 0));
        set_team_nations([None, None]);
    }
}
