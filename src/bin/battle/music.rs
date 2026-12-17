//! Battle music: a two-part loop.
//!   part 1 = a nation battle track   (sounds/battle-music/<nation>-NN.ogg): alternates
//!            between its first two tracks each loop (track 1, track 2, track 1, ...),
//!            capped at `nation_max` seconds before it fades out.
//!   part 2 = a random epic orchestral track (sounds/battle-music/battle-music-NN.ogg),
//!            cut `cut_early` seconds before its natural end.
//! No fade-in: a track starts at full volume. Every track fades out over `fade_out`
//! seconds before it ends. 1 -> 2 -> 1 -> 2 ...
//! Settings live in sounds/battle-music/music.ini (written with defaults if missing).

use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound};
use macroquad::experimental::coroutines::{start_coroutine, stop_coroutine, Coroutine};
use std::path::{Path, PathBuf};

pub const DIR: &str = "sounds/battle-music";
pub const NATIONS: [&str; 10] = [
    "france", "great-britain", "netherlands", "portugal", "spain",
    "denmark-norway", "sweden", "prussia", "russia", "natives",
];

/// Map campaign/battle nation keys to `sounds/battle-music/<prefix>-NN.ogg` prefixes.
pub fn map_nation_key(key: &str) -> Option<&'static str> {
    match key.trim().to_ascii_lowercase().as_str() {
        "britain" | "great-britain" | "great britain" | "british" | "england" => Some("great-britain"),
        "france" | "french" => Some("france"),
        "spain" | "spanish" => Some("spain"),
        "portugal" | "portuguese" => Some("portugal"),
        "dutch" | "netherlands" | "dutch republic" => Some("netherlands"),
        "denmark-norway" | "denmark" | "norway" | "danish" | "norwegian" => Some("denmark-norway"),
        "sweden" | "swedish" => Some("sweden"),
        "prussia" | "prussian" => Some("prussia"),
        "russia" | "russian" => Some("russia"),
        "natives" | "native" => Some("natives"),
        _ => None,
    }
}

pub struct Cfg {
    pub nation: String, // one of NATIONS or "random"
    pub volume: f32,
    pub enabled: bool,
    /// Part 1 (nation track) hard cap in seconds, before the fade-out.
    pub nation_max: f32,
    pub fade_out: f32,
    /// Part 2 (war track) only: cut this many seconds before its natural end.
    pub cut_early: f32,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { nation: "random".into(), volume: 0.6, enabled: true, nation_max: 30.0, fade_out: 3.0, cut_early: 5.0 }
    }
}

struct Playing {
    sound: Sound,
    name: String,
    part: u8,
    dur: f32,
    t: f32,
}

/// A track that has been downloaded and decoded, waiting for its turn.
#[derive(Clone)]
struct Loaded {
    path: PathBuf,
    sound: Sound,
    name: String,
    part: u8,
    dur: f32,
}

type Fetch = Coroutine<Result<Loaded, String>>;

pub struct Music {
    pub cfg: Cfg,
    cur: Option<Playing>,
    next_part: u8,
    nation_now: String,
    epic_queue: Vec<PathBuf>,
    last_epic: Option<PathBuf>,
    /// Which of the nation's first two tracks plays next (alternates every loop of part 1).
    nation_loop: usize,
    seed: u64,
    pub error: Option<String>,
    /// the next track, downloading in the background (the game never waits for it)
    fetch: Option<Fetch>,
    /// the next track, downloaded and ready to start as soon as the current one ends
    ready: Option<Loaded>,
    /// the current nation's tracks once fetched (they come back every other loop)
    nation_cache: Vec<Loaded>,
    /// browser only: the file names from battle-music/index.txt (a web server can't list folders)
    listing: Vec<String>,
    /// Setup / Deployment screens: random war music only, no nation tracks
    war_only: bool,
    /// War track taken from the shuffled list but not played yet (put back if cancelled).
    pending_war: Option<PathBuf>,
}

/// Length in seconds of an Ogg Vorbis file: last page granule / sample rate.
pub fn ogg_duration(b: &[u8]) -> Option<f32> {
    // the Vorbis id header must be the very first packet; files with a video/cover
    // stream first (e.g. Theora from MP3 artwork) make the decoder panic, so refuse them
    let id = b.windows(7).position(|w| w == b"\x01vorbis").filter(|&i| i < 64)?;
    let rate = u32::from_le_bytes(b.get(id + 12..id + 16)?.try_into().ok()?);
    let last = b.windows(4).rposition(|w| w == b"OggS")?;
    let gran = u64::from_le_bytes(b.get(last + 6..last + 14)?.try_into().ok()?);
    (rate > 0).then(|| gran as f32 / rate as f32)
}

fn track_matches(name: &str, prefix: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with(&format!("{prefix}-")) && n.ends_with(".ogg")
}

/// Download (desktop: read) and decode one track; runs as a coroutine beside the game loop.
async fn fetch_track(path: PathBuf, part: u8) -> Result<Loaded, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let bytes = macroquad::file::load_file(&path.to_string_lossy()).await.map_err(|e| format!("{name}: {e:?}"))?;
    let dur = ogg_duration(&bytes).ok_or_else(|| format!("{name}: can't read length (not Ogg Vorbis?)"))?;
    let sound = load_sound_from_bytes(&bytes).await.map_err(|e| format!("{name}: {e:?}"))?;
    Ok(Loaded { path, sound, name, part, dur })
}

impl Music {
    pub fn new() -> Self {
        let seed = crate::platform_time::epoch_nanos();
        let mut m = Music {
            cfg: Cfg::default(),
            cur: None,
            next_part: 1,
            nation_now: String::new(),
            epic_queue: Vec::new(),
            last_epic: None,
            nation_loop: 0,
            seed,
            error: None,
            fetch: None,
            ready: None,
            nation_cache: Vec::new(),
            listing: Vec::new(),
            war_only: false,
            pending_war: None,
        };
        m.load_ini();
        m
    }

    /// Browser: fetch the track list once at startup (desktop lists the folder directly).
    pub async fn load_list(&mut self) {
        if cfg!(target_arch = "wasm32") {
            if let Ok(txt) = macroquad::file::load_string(&format!("{DIR}/index.txt")).await {
                self.listing = txt.lines().map(str::trim).filter(|l| l.ends_with(".ogg")).map(String::from).collect();
            }
        }
    }

    fn list(&self, prefix: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = if cfg!(target_arch = "wasm32") {
            self.listing.iter().filter(|n| track_matches(n, prefix)).map(|n| Path::new(DIR).join(n)).collect()
        } else {
            std::fs::read_dir(DIR)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| track_matches(p.file_name().and_then(|n| n.to_str()).unwrap_or(""), prefix))
                .collect()
        };
        v.sort();
        v
    }

    fn ini_path() -> PathBuf {
        Path::new(DIR).join("music.ini")
    }

    pub fn load_ini(&mut self) {
        let Some(txt) = crate::storage::read(&Self::ini_path().to_string_lossy()) else {
            self.save_ini();
            return;
        };
        let mut c = Cfg::default();
        for line in txt.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let f = v.parse::<f32>().ok();
            match k {
                "nation" => c.nation = v.to_lowercase(),
                "volume" => c.volume = f.unwrap_or(c.volume).clamp(0.0, 1.0),
                "enabled" => c.enabled = v != "0" && v != "false",
                "nation_max" => c.nation_max = f.unwrap_or(c.nation_max).max(0.0),
                "fade_out" => c.fade_out = f.unwrap_or(c.fade_out).max(0.0),
                "cut_early" => c.cut_early = f.unwrap_or(c.cut_early).max(0.0),
                _ => {}
            }
        }
        self.cfg = c;
    }

    pub fn save_ini(&self) -> bool {
        let c = &self.cfg;
        let txt = format!(
            "# Battle music. Part 1 = nation track (<nation>-NN.ogg, alternating its first two\n\
             # tracks each loop), part 2 = random battle-music-NN.ogg (war music). No fade-in.\n\
             # nation = random | {}\n\
             nation = {}\nvolume = {}\nenabled = {}\n\
             # seconds: part 1's hard cap before its fade-out, fade-out length, and how early\n\
             # part 2 is cut before its natural end\n\
             nation_max = {}\nfade_out = {}\ncut_early = {}\n",
            NATIONS.join(" | "),
            c.nation, c.volume, c.enabled as u8, c.nation_max, c.fade_out, c.cut_early
        );
        crate::storage::write(&Self::ini_path().to_string_lossy(), &txt)
    }

    fn rand(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % n.max(1) as u64) as usize
    }

    /// Part 2 (war music): a shuffled, no-immediate-repeat queue over every `battle-music-NN.ogg`.
    fn next_epic_track(&mut self) -> Option<PathBuf> {
        let files = self.list("battle-music");
        if files.is_empty() {
            return None;
        }
        let mut queue = std::mem::take(&mut self.epic_queue);
        let mut last = self.last_epic.take();

        queue.retain(|p| files.contains(p));
        if queue.is_empty() {
            queue = files;
            for i in (1..queue.len()).rev() {
                let j = self.rand(i + 1);
                queue.swap(i, j);
            }
            // Pop takes from the end, so avoid matching the previous cycle's final track.
            if queue.len() > 1 && last.as_ref() == queue.last() {
                let j = self.rand(queue.len() - 1);
                let end = queue.len() - 1;
                queue.swap(end, j);
            }
        }
        let picked = queue.pop();
        if picked.is_some() {
            last = picked.clone();
        }

        self.epic_queue = queue;
        self.last_epic = last;
        picked
    }

    /// Part 1 (nation track): alternates between `nation_now`'s first two tracks every loop
    /// (track 1, track 2, track 1, ...); a single track just repeats. Reset by `start_battle_for`.
    fn next_nation_track(&mut self) -> Option<PathBuf> {
        let files = self.list(&self.nation_now);
        if files.is_empty() {
            return None;
        }
        let slots = files.len().min(2);
        let picked = files[self.nation_loop % slots].clone();
        self.nation_loop += 1;
        Some(picked)
    }

    /// Start the loop for a new battle (part 1 first), aligning part 1 with `enemy_nation` when known.
    pub fn start_battle_for(&mut self, enemy_nation: Option<&str>) {
        self.stop();
        self.cancel_pending();
        self.load_ini();
        let next_nation = enemy_nation
            .and_then(map_nation_key)
            .map(str::to_string)
            .unwrap_or_else(|| {
                map_nation_key(&self.cfg.nation)
                    .map(str::to_string)
                    .unwrap_or_else(|| NATIONS[self.rand(NATIONS.len())].to_string())
            });
        if next_nation != self.nation_now {
            self.nation_cache.clear();
        }
        self.nation_now = next_nation;
        self.nation_loop = 0;
        self.next_part = 1;
        self.war_only = false;
    }

    /// Setup and Deployment screens: shuffled war music (battle-music-NN.ogg) only.
    pub fn start_menu(&mut self) {
        self.stop();
        self.cancel_pending();
        self.load_ini();
        self.war_only = true;
        self.next_part = 2;
    }

    /// Start the loop for a new battle (part 1 first). Picks the nation now if random.
    pub fn start_battle(&mut self) {
        self.start_battle_for(None);
    }

    /// Stop the track that is playing (the prefetched next one stays ready).
    pub fn stop(&mut self) {
        if let Some(p) = self.cur.take() {
            stop_sound(&p.sound);
        }
    }

    /// Drop the queued track and abandon a download in progress.
    fn cancel_pending(&mut self) {
        self.ready = None;
        // a war track already drawn from the shuffled list goes back on top, so it plays next
        // instead of being skipped
        if let Some(p) = self.pending_war.take() {
            self.epic_queue.push(p);
        }
        if let Some(f) = self.fetch.take() {
            stop_coroutine(f);
        }
    }

    /// Pick the next track in the 1 -> 2 -> 1 ... order and start getting it: straight from the
    /// nation cache, or as a background download that `update` collects when it finishes.
    fn queue_next(&mut self) {
        let part = if self.war_only { 2 } else { self.next_part };
        let nation = if part == 1 { self.next_nation_track() } else { None };
        let war = if nation.is_none() { self.next_epic_track() } else { None };
        self.pending_war = war.clone();
        let path = nation.or(war);
        let Some(path) = path else {
            self.error = Some(format!("no .ogg tracks in {DIR}"));
            self.cfg.enabled = false;
            return;
        };
        self.next_part = 3 - part;
        if let Some(hit) = self.nation_cache.iter().find(|l| l.path == path) {
            self.ready = Some(Loaded { part, ..hit.clone() });
        } else {
            self.fetch = Some(start_coroutine(fetch_track(path, part)));
        }
    }

    /// Call every frame while the battle screen is up. Never waits on a download: the first track
    /// starts as soon as it has arrived, and the next one is fetched while it plays.
    pub async fn update(&mut self, dt: f32) {
        if !self.cfg.enabled {
            self.stop();
            return;
        }
        // collect a finished download
        if self.fetch.as_ref().is_some_and(|f| f.is_done()) {
            match self.fetch.take().and_then(|f| f.retrieve()) {
                Some(Ok(l)) => {
                    if l.name.starts_with(&format!("{}-", self.nation_now)) && !self.nation_cache.iter().any(|c| c.path == l.path) {
                        self.nation_cache.push(l.clone());
                    }
                    self.error = None;
                    self.ready = Some(l);
                }
                Some(Err(e)) => self.error = Some(e),
                None => {}
            }
        }
        if let Some(p) = &mut self.cur {
            p.t += dt;
            // part 1 (nation track): hard-capped at `nation_max`; part 2 (war track): cut
            // `cut_early` seconds before its natural end.
            let end = if p.part == 1 { p.dur.min(self.cfg.nation_max) } else { (p.dur - self.cfg.cut_early).max(1.0) };
            if p.t >= end {
                self.stop();
            } else {
                // no fade-in: full volume immediately, fading out only over the last `fade_out` seconds
                let fout = if self.cfg.fade_out > 0.0 { ((end - p.t) / self.cfg.fade_out).min(1.0) } else { 1.0 };
                set_sound_volume(&p.sound, self.cfg.volume * fout.max(0.0));
            }
        }
        // nothing playing and the next track is here: start it
        if self.cur.is_none() {
            if let Some(l) = self.ready.take() {
                self.pending_war = None;
                play_sound(&l.sound, PlaySoundParams { looped: false, volume: self.cfg.volume });
                self.cur = Some(Playing { sound: l.sound, name: l.name, part: l.part, dur: l.dur, t: 0.0 });
            }
        }
        // keep one track in hand: start getting the next as soon as the slot is free
        if self.ready.is_none() && self.fetch.is_none() && self.cfg.enabled {
            self.queue_next();
        }
    }

    pub fn json(&self) -> String {
        let c = &self.cfg;
        let (track, part, t, dur) = match &self.cur {
            Some(p) => (p.name.as_str(), p.part, p.t, p.dur),
            None => ("", 0, 0.0, 0.0),
        };
        let last_epic = self
            .last_epic
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().replace('"', "'"))
            .unwrap_or_default();
        format!(
            "{{\"enabled\":{},\"nation\":\"{}\",\"nation_now\":\"{}\",\"volume\":{},\"nation_max\":{},\"fade_out\":{},\"cut_early\":{},\"track\":\"{}\",\"part\":{},\"t\":{:.2},\"dur\":{:.2},\"epic_queue_left\":{},\"nation_loop\":{},\"last_epic\":\"{}\",\"error\":{}}}",
            c.enabled, c.nation, self.nation_now, c.volume, c.nation_max, c.fade_out, c.cut_early, track, part, t, dur,
            self.epic_queue.len(), self.nation_loop, last_epic,
            self.error.as_ref().map(|e| format!("\"{}\"", e.replace('"', "'"))).unwrap_or("null".into())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(nation: &str) -> Music {
        Music { cfg: Cfg::default(), cur: None, next_part: 1, nation_now: nation.into(), epic_queue: Vec::new(), last_epic: None, nation_loop: 0, seed: 1, error: None, fetch: None, ready: None, nation_cache: Vec::new(), listing: Vec::new(), war_only: false, pending_war: None }
    }

    #[test]
    fn nation_track_alternates_then_repeats() {
        let mut m = bare("france");
        let t1 = m.next_nation_track().expect("france has tracks in sounds/battle-music");
        let t2 = m.next_nation_track().expect("france has tracks in sounds/battle-music");
        let t3 = m.next_nation_track().expect("france has tracks in sounds/battle-music");
        assert_ne!(t1, t2, "loop 1 and loop 2 use different tracks");
        assert_eq!(t1, t3, "loop 3 goes back to loop 1's track");
    }

    #[test]
    fn start_battle_for_resets_the_alternation_to_track_1() {
        let mut m = bare("france");
        let t1 = m.next_nation_track().unwrap();
        m.next_nation_track(); // advance past track 2
        m.start_battle_for(Some("france"));
        assert_eq!(m.nation_loop, 0);
        assert_eq!(m.next_nation_track().unwrap(), t1, "a new battle starts back at track 1");
    }

    #[test]
    fn no_fade_in_and_three_second_fade_out_by_default() {
        let c = Cfg::default();
        assert_eq!(c.fade_out, 3.0);
        assert_eq!(c.nation_max, 30.0);
    }
}
