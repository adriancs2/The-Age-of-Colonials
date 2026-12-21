//! The Age of Colonials - battle simulator (separate binary: `cargo run --bin battle`).
//! Rules live in sim.rs, art in draw.rs. See docs/BATTLE.md.
// native: the real TCP/thread control API (MCP bridge, automated tests).
// wasm32: a same-shaped stand-in that never spawns a thread or socket (see api_wasm.rs).
#[allow(dead_code)]
#[cfg(not(target_arch = "wasm32"))]
#[path = "../../api.rs"]
mod api;
#[allow(dead_code)]
#[cfg(target_arch = "wasm32")]
#[path = "api_wasm.rs"]
mod api;
#[allow(dead_code)]
#[path = "../../art.rs"]
mod art;
#[allow(dead_code)]
#[path = "../../general.rs"]
mod general;
mod draw;
// path form so sim.rs's own `mod ai;` resolves to battle/ai/ (as in the engine and the AI lab)
#[path = "sim.rs"]
mod sim;
mod sound;
mod music;
mod platform_time;
mod storage;

use art::*;
use draw::Iso;
use macroquad::prelude::*;
use sim::{Battle, Kind, Params, DEFAULTS};
use std::collections::HashMap;

// unit animation lengths (seconds) and kinds
const ANIM_FIRE: f32 = 1.4;
const ANIM_HURT: f32 = 0.6;
const ANIM_DIE: f32 = 2.0;
const ANIM_KIND_FIRE: u8 = 1;
const ANIM_KIND_MELEE: u8 = 3;
const ANIM_MELEE: f32 = 0.85;
const NATION_KEYS: [&str; 10] = ["spain", "portugal", "britain", "france", "dutch", "denmark-norway", "sweden", "prussia", "russia", "natives"];
const ANIM_KIND_HURT: u8 = 2;

/// Display name for a nation key (as stored in `App::nations`).
fn nation_key_label(k: &str) -> String {
    match k {
        "natives" => "Native".into(),
        "britain" => "Great Britain".into(),
        "dutch" => "Dutch Republic".into(),
        "denmark-norway" => "Denmark-Norway".into(),
        _ => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// AI script picker order: the Elo leaderboard ranking (v1.3 round robin, docs/AI_LEADERBOARD.md),
/// weakest first: Attrition, Rabble, Greedy, Gunline, Aggressor, Swarm, Flanker, Opportunist,
/// General, Marshal, Strategist. Shown after Random, three to a row.
const AI_PICKER_ORDER: [usize; 11] = [6, 12, 1, 3, 2, 13, 5, 7, 10, 11, 14];

/// Hardware-entropy index, for the Setup screen's "Random" picker choices.
fn rand_index(n: usize) -> usize {
    sim::hw_below(n)
}

/// Pick a random nation key, avoiding `avoid` (the other team's nation) when possible.
fn random_nation_excluding(avoid: Option<&str>) -> String {
    let filtered: Vec<&str> = NATION_KEYS.iter().copied().filter(|k| Some(*k) != avoid).collect();
    let pool: &[&str] = if filtered.is_empty() { &NATION_KEYS } else { &filtered };
    pool[rand_index(pool.len())].to_string()
}

const PANEL_BG: Color = Color::new(0.13, 0.11, 0.09, 0.95);
const PANEL_EDGE: Color = Color::new(0.55, 0.45, 0.25, 0.9);
const TEXT: Color = Color::new(0.88, 0.85, 0.78, 1.0);
const DIM: Color = Color::new(0.65, 0.62, 0.55, 1.0);
const ERROR: Color = Color::new(0.85, 0.40, 0.32, 1.0);
const PANEL_W: f32 = 360.0;
const ROW_H: f32 = 22.0;
const SETUP_KEYS: [(&str, &str); 8] = [
    ("leadership", "Total leadership attacks"),
    ("infantry", "Total infantry"),
    ("cavalry", "Total cavalry"),
    ("artillery", "Total artillery"),
    ("level", "Soldier level (1-4)"),
    ("gunpowder", "Gunpowder level (1-4)"),
    ("powder", "Total gunpowder"),
    ("food", "Total food"),
];

#[derive(PartialEq)]
enum Screen {
    Setup,
    Deploy,
    Battle,
}

/// Width reserved at the left of the map for the reserve trays.
const TRAY_W: f32 = 210.0;

struct App {
    p: Params,
    screen: Screen,
    b: Battle,
    sel: Option<u32>,
    /// extra units added with Shift/Ctrl-click (only meaningful while `sel` is set)
    multi: Vec<u32>,
    /// API stand-in for holding Shift
    api_add: bool,
    bufs: Vec<String>,
    focus: Option<usize>,
    fresh: bool,
    click: Option<Vec2>,
    panel_open: bool,
    scroll: f32,
    msg: String,
    msg_err: bool,
    auto_play: bool,
    ai_timer: f32,
    /// Who plays each team (AI or human), fixed from Deploy / battle start to the end.
    ai_lock: [bool; 2],
    /// team of the API request being served (`viewer=`), for fog filtering of /state
    api_viewer: Option<u8>,
    iso: Iso,
    sfx: sound::Sfx,
    /// Sounds window open; holds the choice to restore on Cancel
    sounds_win: Option<sound::Choice>,
    want_sfx_reload: bool,
    music: music::Music,
    music_skip: bool,
    music_backup: Option<(bool, f32)>,
    /// team nations from the command line (--t1 <nation> --t2 <nation>), e.g. from the main game
    nations: [Option<String>; 2],
    /// the Setup screen's "Random" choice: a fresh nation / AI script is drawn for each new battle
    nation_random: [bool; 2],
    ai_random: [bool; 2],
    anims: HashMap<u32, (u8, f32)>,
    ghosts: Vec<(sim::Unit, f32)>,
    snap: HashMap<u32, sim::Unit>,
    /// unit picked in a roster / reserve tray, waiting for a square to be placed on
    pick: Option<u32>,
    /// deployment: extra reserve units Shift-clicked in the tray, placed together into one block
    picks: Vec<u32>,
    /// scroll offset (pixels) of each team's reserve list
    tray_scroll: [f32; 2],
    /// Campaign battle (`--scenario` / `--campaign`): true when launched from campaign mode.
    campaign_mode: bool,
    /// Where to write the outcome (`--result` / `--out`), and whether it has been written.
    result_path: Option<String>,
    result_written: bool,
    /// This battle's log was written to battle_logs/.
    log_saved: bool,
    /// Title of the campaign battle (from the scenario), shown on screen.
    campaign_title: Option<String>,
    /// An open nation / AI-script picker dialog (Setup screen), and which team it edits.
    picker: Option<Picker>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Nation(u8),
    AiScript(u8),
}

fn fmt(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn panel_rect() -> Rect {
    Rect::new(screen_width() - PANEL_W - 10.0, 10.0, PANEL_W, screen_height() - 20.0)
}

/// Sound slots listed in the Sounds window: hurt / die are not played yet, so they are hidden.
fn shown_slots() -> Vec<usize> {
    (0..sound::SLOTS.len()).filter(|&i| !sound::SLOTS[i].ends_with("_hurt") && !sound::SLOTS[i].ends_with("_die")).collect()
}

fn frame_box(r: Rect) {
    draw_rectangle(r.x + 4.0, r.y + 5.0, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.25));
    draw_rectangle(r.x, r.y, r.w, r.h, PANEL_BG);
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, PANEL_EDGE);
}

impl App {
    fn new(sfx: sound::Sfx) -> Self {
        let p = Params::from_text(&storage::read(sim::PARAMS_FILE).unwrap_or_default());
        let b = Battle::new(&p);
        let bufs = p.vals.iter().map(|v| fmt(*v)).collect();
        let app = App {
            p,
            screen: Screen::Setup,
            b,
            sel: None,
            multi: vec![],
            api_add: false,
            bufs,
            focus: None,
            fresh: false,
            click: None,
            panel_open: true,
            scroll: 0.0,
            msg: String::new(),
            msg_err: false,
            auto_play: false,
            ai_timer: 0.0,
            ai_lock: [false; 2],
            api_viewer: None,
            iso: Iso { o: Vec2::ZERO, s: 1.0 },
            sfx,
            sounds_win: None,
            want_sfx_reload: false,
            music: music::Music::new(),
            music_skip: false,
            music_backup: None,
            nation_random: team_nations_from_args().map(|n| n.is_none()),
            ai_random: [true, true],
            nations: team_nations_from_args(),
            anims: HashMap::new(),
            ghosts: vec![],
            snap: HashMap::new(),
            pick: None,
            picks: Vec::new(),
            tray_scroll: [0.0; 2],
            campaign_mode: false,
            result_path: None,
            result_written: false,
            log_saved: false,
            campaign_title: None,
            picker: None,
        };
        app.sync_draw_nations();
        app
    }

    fn sync_draw_nations(&self) {
        draw::set_team_nations([
            self.nations[0].as_deref().and_then(draw::Nation::from_key),
            self.nations[1].as_deref().and_then(draw::Nation::from_key),
        ]);
    }

    /// Campaign entry point: take the battle's forces from a scenario file written by the main
    /// game (`key = value` lines or flat JSON: any battle parameter, plus t1_nation, t2_nation, title)
    /// and go straight to the battle, skipping the setup screen. battle_params.ini is not touched.
    fn load_scenario(&mut self, path: &str) -> Result<(), String> {
        let txt = std::fs::read_to_string(path).map_err(|e| format!("cannot read scenario {path}: {e}"))?;
        let trimmed = txt.trim_start();
        if trimmed.starts_with('{') {
            for (k, v) in parse_flat_json(trimmed) {
                self.apply_scenario_kv(&k, &v);
            }
        } else {
            for line in txt.lines() {
                let line = line.split('#').next().unwrap_or("").trim();
                let Some((k, v)) = line.split_once('=') else { continue };
                self.apply_scenario_kv(k.trim(), v.trim());
            }
        }
        self.sync_draw_nations();
        self.sync_bufs();
        // the forces come from the campaign: no parameter editing during this battle
        self.panel_open = false;
        self.campaign_mode = true;
        self.start_battle();
        self.note(self.campaign_title.clone().unwrap_or("Campaign battle".into()), false);
        Ok(())
    }

    fn apply_scenario_kv(&mut self, k: &str, v: &str) {
        match k {
            "t1_nation" | "team1_nation" => { self.nations[0] = Some(v.to_lowercase()); self.nation_random[0] = false; }
            "t2_nation" | "team2_nation" => { self.nations[1] = Some(v.to_lowercase()); self.nation_random[1] = false; }
            "title" => self.campaign_title = Some(v.to_string()),
            _ => {
                if let Ok(x) = v.parse::<f32>() {
                    self.p.set(k, x);
                }
            }
        }
    }

    /// Survivors per team and arm (on the field and in reserve).
    fn survivors(&self) -> [[u32; 3]; 2] {
        let mut s = [[0u32; 3]; 2];
        for u in self.b.units.iter().chain(self.b.reserve.iter()).filter(|u| u.hp > 0) {
            let k = match u.kind {
                Kind::Infantry => 0,
                Kind::Cavalry => 1,
                Kind::Artillery => 2,
            };
            if (1..=2).contains(&u.team) {
                s[(u.team - 1) as usize][k] += 1;
            }
        }
        s
    }

    /// Write the campaign battle's outcome once a winner is known (read back by the main game).
    fn write_result(&mut self) {
        let (Some(path), Some(w)) = (self.result_path.clone(), self.b.winner) else { return };
        if self.result_written {
            return;
        }
        let s = self.survivors();
        let txt = format!(
            "winner = {w}\nturns = {}\nt1_infantry = {}\nt1_cavalry = {}\nt1_artillery = {}\nt2_infantry = {}\nt2_cavalry = {}\nt2_artillery = {}\n",
            self.b.turn, s[0][0], s[0][1], s[0][2], s[1][0], s[1][1], s[1][2]
        );
        let tmp = format!("{path}.tmp");
        if std::fs::write(&tmp, txt).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            self.result_written = true;
        }
    }

    /// Save the battle's full log to battle_logs/battle_<time>.log (once per battle): a header
    /// with the setup, the result and survivors, then every action in order.
    fn save_battle_log(&mut self, why: &str) {
        // desktop only, and only when the battle_log parameter is turned on (off by default)
        if cfg!(target_arch = "wasm32") || self.p.i("battle_log") == 0 {
            return;
        }
        if self.log_saved || self.screen != Screen::Battle {
            return;
        }
        self.log_saved = true;
        let secs = platform_time::epoch_secs();
        let dir = std::path::Path::new("battle_logs");
        let _ = std::fs::create_dir_all(dir);
        let stamp = platform_time::local_stamp();
        let mut path = dir.join(format!("battle_{stamp}.log"));
        let mut k = 2;
        while path.exists() {
            path = dir.join(format!("battle_{stamp}_{k}.log"));
            k += 1;
        }
        let side = |t: u8| {
            let who = if self.p.team(t, "ai") != 0 { format!("AI {}", sim::ai_style_name(self.p.team(t, "ai_style"))) } else { "human".into() };
            format!(
                "T{t}: {who}, nation {}, leadership {}, {} inf / {} cav / {} art, level {}, gunpowder level {}, total gunpowder {}, total food {}",
                self.nation_label(t),
                self.p.team(t, "leadership"),
                self.p.team(t, "infantry"),
                self.p.team(t, "cavalry"),
                self.p.team(t, "artillery"),
                self.p.team(t, "level"),
                self.p.team(t, "gunpowder"),
                self.p.team(t, "powder"),
                self.p.team(t, "food")
            )
        };
        let s = self.survivors();
        let result = match self.b.winner {
            Some(0) => "draw".to_string(),
            Some(w) => format!("team {w} won"),
            None => "not finished".to_string(),
        };
        let mut txt = format!(
            "# The Age of Colonials - battle log\n# saved: {why} (unix time {secs})\n# {}\n# {}\n# map {}x{} blocks, max_turns {}\n# result: {result} after {} turns\n# survivors: T1 {} inf / {} cav / {} art, T2 {} inf / {} cav / {} art\n\n",
            side(1),
            side(2),
            self.p.i("blocks_x"),
            self.p.i("blocks_y"),
            self.p.i("max_turns"),
            self.b.turn,
            s[0][0], s[0][1], s[0][2], s[1][0], s[1][1], s[1][2]
        );
        // one file per side: only what that side could know (fog of war), plus its memory
        self.b.view_flush();
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut res = Ok(());
        for t in [1u8, 2] {
            let mut v = txt.clone();
            v = v.replacen("# The Age of Colonials - battle log\n", &format!("# The Age of Colonials - battle log, team {t} perspective (what team {t} could see and remember)\n"), 1);
            for l in &self.b.views[(t - 1) as usize] {
                v += l;
                v.push('\n');
            }
            v += &format!("# final {}\n", self.b.mem[(t - 1) as usize].summary(self.b.turn));
            let r = std::fs::write(path.with_file_name(format!("{stem}_T{t}.log")), v);
            if r.is_err() {
                res = r;
            }
        }
        for l in &self.b.log {
            txt += l;
            txt.push('\n');
        }
        if res.is_ok() {
            res = std::fs::write(&path, txt);
        }
        match res {
            Ok(_) => self.note(format!("Battle logs saved: {} (+ _T1, _T2)", path.display()), false),
            Err(e) => self.note(format!("Cannot save battle log: {e}"), true),
        }
    }

    fn sync_bufs(&mut self) {
        self.bufs = self.p.vals.iter().map(|v| fmt(*v)).collect();
        self.focus = None;
    }

    fn note(&mut self, m: impl Into<String>, err: bool) {
        self.msg = m.into();
        self.msg_err = err;
    }

    /// Parse every edited buffer; on success apply + persist.
    fn apply_values(&mut self) -> bool {
        let mut np = self.p.clone();
        for (i, b) in self.bufs.iter().enumerate() {
            match b.trim().parse::<f32>() {
                Ok(v) if v.is_finite() => np.vals[i] = v,
                _ => {
                    let m = format!("Invalid value for {}: '{}'", DEFAULTS[i].0, b);
                    self.note(m, true);
                    return false;
                }
            }
        }
        self.p = np;
        save_params(&self.p);
        self.sync_bufs();
        self.note("Values applied and saved to battle_params.ini", false);
        true
    }

    /// Start immediately with every unit deployed (the old flow; used by /setup without deploy=1).
    /// Params for a new battle with nation rules applied: Natives field no artillery, so
    /// their gun count is added to (carbine) cavalry instead. The saved params are untouched.
    fn nation_params(&self) -> Params {
        let mut p = self.p.clone();
        for t in 1..=2u8 {
            if self.nations[(t - 1) as usize].as_deref() == Some("natives") {
                let art = p.get(&format!("t{t}_artillery"));
                let cav = p.get(&format!("t{t}_cavalry"));
                p.set(&format!("t{t}_cavalry"), cav + art);
                p.set(&format!("t{t}_artillery"), 0.0);
            }
        }
        p
    }

    /// Apply each team's nation modifiers to a freshly-built `self.b` (call right after every
    /// `Battle::new`, before any damage happens).
    fn apply_nation_mods(&mut self) {
        for t in 1..=2u8 {
            let key = self.nations[(t - 1) as usize].clone();
            self.b.apply_nation(t, key.as_deref());
        }
    }

    fn nation_label(&self, team: u8) -> String {
        match self.nations[(team - 1) as usize].as_deref() {
            Some(k) => nation_key_label(k),
            None => format!("T{team}"),
        }
    }

    /// Teams may not share the same nation: if `changed_team`'s new pick matches the other
    /// team's, bump the other team to a random (different) nation instead.
    fn resolve_nation_conflict(&mut self, changed_team: u8) {
        let idx = (changed_team - 1) as usize;
        let other_idx = 1 - idx;
        if self.nations[idx].is_some() && self.nations[idx] == self.nations[other_idx] {
            let avoid = self.nations[idx].clone();
            self.nations[other_idx] = Some(random_nation_excluding(avoid.as_deref()));
            let other_team = (other_idx + 1) as u8;
            self.note(format!("Team {other_team} nation matched Team {changed_team}; set to {} at random", self.nation_label(other_team)), false);
        }
    }

    /// Nation / AI-script picker dialog opened from the Setup screen.
    fn draw_picker_window(&mut self) {
        let Some(picker) = self.picker else { return };
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.35));
        let (title, team, options): (&str, u8, Vec<String>) = match picker {
            Picker::Nation(team) => {
                let mut opts: Vec<String> = vec!["Default".to_string()];
                opts.extend(NATION_KEYS.iter().map(|k| nation_key_label(k)));
                opts.push("Random".to_string());
                ("Select nation", team, opts)
            }
            Picker::AiScript(team) => {
                // Random first, then the scripts in Elo leaderboard order, weakest first
                let mut opts = vec!["Random".to_string()];
                opts.extend(AI_PICKER_ORDER.iter().map(|&s| sim::ai_style_name(s as i32).to_string()));
                ("Select AI script", team, opts)
            }
        };
        let cols = 3usize;
        let (bw, bh, gap) = (180.0, 34.0, 10.0);
        let rows = options.len().div_ceil(cols);
        let w = cols as f32 * bw + (cols as f32 + 1.0) * gap;
        let h = 90.0 + rows as f32 * (bh + gap);
        let r = Rect::new(((screen_width() - w) / 2.0).round(), ((screen_height() - h) / 2.0).round(), w, h);
        frame_box(r);
        draw_text(title, r.x + 20.0, r.y + 34.0, 24.0, TEXT);
        draw_text(&format!("Team {team}"), r.x + w - 90.0, r.y + 34.0, 18.0, DIM);
        let mut picked: Option<usize> = None;
        for (i, label) in options.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let bx = r.x + gap + col as f32 * (bw + gap);
            let by = r.y + 56.0 + row as f32 * (bh + gap);
            if self.button(Rect::new(bx, by, bw, bh), label, false) {
                picked = Some(i);
            }
        }
        if self.button(Rect::new(r.x + w - 116.0, r.y + h - 44.0, 96.0, 32.0), "Cancel", false) {
            self.picker = None;
        }
        if let Some(i) = picked {
            self.apply_picker_choice(picker, i, options.len());
            self.picker = None;
        }
        // the picker window is modal: swallow any other click
        self.click = None;
    }

    fn apply_picker_choice(&mut self, picker: Picker, i: usize, option_count: usize) {
        let random_i = option_count - 1;
        match picker {
            Picker::Nation(team) => {
                let idx = (team - 1) as usize;
                // Random stays "Random" on the Setup screen; the nation is drawn at each battle start
                self.nation_random[idx] = i == random_i;
                self.nations[idx] = if i == 0 || i == random_i { None } else { Some(NATION_KEYS[i - 1].to_string()) };
                self.resolve_nation_conflict(team);
                self.sync_draw_nations();
                let label = if self.nation_random[idx] {
                    "Random".into()
                } else if self.nations[idx].is_some() {
                    self.nation_label(team)
                } else {
                    "Default".into()
                };
                self.note(format!("Team {team} nation: {label}"), false);
            }
            Picker::AiScript(team) => {
                // Random stays "Random" on the Setup screen; the script is drawn at each battle start
                // option 0 is Random, the rest follow AI_PICKER_ORDER
                let random = i == 0;
                self.ai_random[(team - 1) as usize] = random;
                let style = if random { 0 } else { AI_PICKER_ORDER[i - 1] as i32 };
                if !random {
                    let pi = Params::index(&format!("t{team}_ai_style")).unwrap();
                    self.p.vals[pi] = style as f32;
                    self.bufs[pi] = fmt(style as f32);
                    save_params(&self.p);
                }
                let name = if random { "Random" } else { sim::ai_style_name(style) };
                self.note(format!("Team {team} AI script: {name}"), false);
            }
        }
    }

    /// Draw the nation / AI script of every team set to "Random", once per new battle. The AI
    /// pick goes into the live parameters only (battle_params.ini is not rewritten).
    fn resolve_randoms(&mut self) {
        for idx in 0..2 {
            if self.nation_random[idx] {
                let other = if self.nation_random[1 - idx] && idx == 0 { None } else { self.nations[1 - idx].clone() };
                self.nations[idx] = Some(random_nation_excluding(other.as_deref()));
            }
            // a saved script that was retired (or any unknown number) becomes Random
            if !sim::ai_style_valid(self.p.team(idx as u8 + 1, "ai_style")) {
                self.ai_random[idx] = true;
            }
            if self.ai_random[idx] {
                let style = sim::AI_STYLE_IDS[rand_index(sim::AI_STYLE_IDS.len())] as f32;
                let pi = Params::index(&format!("t{}_ai_style", idx + 1)).unwrap();
                self.p.vals[pi] = style;
                self.bufs[pi] = fmt(style);
            }
        }
    }

    fn start_battle(&mut self) {
        self.save_battle_log("abandoned (new battle)");
        self.log_saved = false;
        self.resolve_randoms();
        self.sync_draw_nations();
        self.b = Battle::new(&self.nation_params());
        self.apply_nation_mods();
        self.lock_players();
        self.sel = None;
        self.pick = None;
        self.auto_play = false;
        self.screen = Screen::Battle;
        self.sfx.rebase();
        self.note("Battle started", false);
    }

    /// Setup -> deployment phase. AI-controlled teams auto-place at once.
    fn start_deploy(&mut self) {
        self.save_battle_log("abandoned (new battle)");
        self.log_saved = false;
        self.resolve_randoms();
        self.sync_draw_nations();
        self.b = Battle::new(&self.nation_params());
        self.apply_nation_mods();
        self.b.begin_deployment();
        self.lock_players();
        for t in [1u8, 2] {
            if self.ai_lock[(t - 1) as usize] {
                self.b.auto_place(&self.p, t).ok();
            }
        }
        self.sel = None;
        self.pick = None;
        self.auto_play = false;
        self.screen = Screen::Deploy;
        self.sfx.rebase();
        self.note("Deployment: pick a unit, then a row 1/2 square", false);
    }

    /// Deployment -> battle. AI-controlled teams auto-reinforce.
    fn begin_fight(&mut self) -> Result<String, String> {
        let m = self.b.finish_deployment(&self.p)?;
        for t in [1u8, 2] {
            if self.ai_lock[(t - 1) as usize] {
                self.b.auto_reinforce[(t - 1) as usize] = true;
            }
        }
        self.sel = None;
        self.pick = None;
        self.screen = Screen::Battle;
        self.sfx.rebase();
        self.note("Battle started", false);
        Ok(m)
    }

    /// Place the picked unit at (x, y) (or with its head one square up, for 2-long units).
    fn place_pick(&mut self, x: i32, y: i32) -> Result<String, String> {
        let id = self.pick.ok_or("nothing picked")?;
        let r = match self.b.deploy(&self.p, id, x, y) {
            Ok(m) => Ok(m),
            Err(e) => self.b.deploy(&self.p, id, x, y - 1).map_err(|_| e),
        };
        match &r {
            Ok(m) => {
                self.pick = None;
                self.note(m.clone(), false);
            }
            Err(e) => self.note(e.clone(), true),
        }
        r
    }

    /// Shift-picked reserve units: place them all into the clicked square's block,
    /// clicked square first, then the block's other squares.
    fn place_picks_in_block(&mut self, x: i32, y: i32) -> String {
        let mut ids: Vec<u32> = self.pick.into_iter().collect();
        ids.extend(self.picks.iter().copied().filter(|id| Some(*id) != self.pick));
        let (bw, bh) = (self.p.i("block_w").max(1), self.p.i("block_h").max(1));
        let (bx, by) = self.b.block_of(x, y);
        let mut squares = vec![(x, y)];
        for sy in by * bh..(by + 1) * bh {
            for sx in bx * bw..(bx + 1) * bw {
                if (sx, sy) != (x, y) {
                    squares.push((sx, sy));
                }
            }
        }
        let (mut placed, mut left) = (0, 0);
        for id in ids {
            // every square of the block first; only then the "head one square up" placement for
            // 2-long units, and only where the unit still ends inside the clicked block (an
            // infantry man must never spill into the block above)
            let ok = squares.iter().any(|&(sx, sy)| self.b.deploy(&self.p, id, sx, sy).is_ok())
                || squares.iter().any(|&(sx, sy)| self.b.block_of(sx, sy - 1) == (bx, by) && self.b.deploy(&self.p, id, sx, sy - 1).is_ok());
            if ok { placed += 1 } else { left += 1 }
        }
        self.pick = None;
        self.picks.clear();
        let m = if left == 0 {
            format!("Placed {placed} unit(s) in the block")
        } else {
            format!("Placed {placed} unit(s); {left} did not fit and stay in reserve")
        };
        self.note(m.clone(), left > 0 && placed == 0);
        m
    }

    /// Map click during the deployment phase.
    fn click_deploy(&mut self, x: i32, y: i32) -> String {
        if self.pick.is_some() && !self.picks.is_empty() {
            return self.place_picks_in_block(x, y);
        }
        if self.pick.is_some() {
            return self.place_pick(x, y).unwrap_or_else(|e| e);
        }
        match self.b.unit_at(x, y) {
            Some(i) => {
                let id = self.b.units[i].id;
                self.b.undeploy(id).unwrap_or_else(|e| e)
            }
            None => "nothing picked".into(),
        }
    }

    fn reset(&mut self) {
        self.save_battle_log("abandoned (reset)");
        self.log_saved = false;
        self.screen = Screen::Setup;
        self.sel = None;
        self.pick = None;
        self.auto_play = false;
        self.b = Battle::new(&self.nation_params());
        self.apply_nation_mods();
        self.sfx.rebase();
        self.note("Reset - back to setup (values remembered)", false);
    }

    /// Human vs AI: the AI side's reserve and soldier counts are kept from the human.
    /// AI vs AI and human vs human show both sides in full.
    fn strength_hidden(&self, team: u8) -> bool {
        self.ai_on(1) != self.ai_on(2) && self.ai_on(team)
    }

    fn ai_on(&self, team: u8) -> bool {
        if self.screen == Screen::Setup {
            return self.p.team(team, "ai") != 0;
        }
        self.ai_lock[(team - 1) as usize]
    }

    /// Fix who plays each side for the coming battle.
    fn lock_players(&mut self) {
        self.ai_lock = [1u8, 2].map(|t| self.p.team(t, "ai") != 0);
    }

    /// Is unit `u` drawn for the people at the screen? Fog off, or no human side (AI vs AI):
    /// everything. Otherwise human sides always see their own units, and an enemy shows when
    /// a human side sees it (or has "enemy visible in fog" set).
    fn shown(&self, u: &sim::Unit) -> bool {
        if !Battle::fog_on(&self.p) || self.screen == Screen::Setup {
            return true;
        }
        let humans: Vec<u8> = [1u8, 2].into_iter().filter(|&t| !self.ai_on(t)).collect();
        if humans.is_empty() || humans.contains(&u.team) {
            return true;
        }
        humans.iter().any(|&h| self.p.team(h, "see_enemy") != 0 || self.b.sees(&self.p, h, u))
    }

    /// Is block `blk` lit (inside a human side's vision)? Used for the fog overlay.
    fn block_lit(&self, blk: (i32, i32)) -> bool {
        let humans: Vec<u8> = [1u8, 2].into_iter().filter(|&t| !self.ai_on(t)).collect();
        if !Battle::fog_on(&self.p) || humans.is_empty() {
            return true;
        }
        let r = self.p.i("fog_range").max(0);
        self.b.units.iter().filter(|u| humans.contains(&u.team)).any(|u| {
            (0..u.kind.len()).any(|d| {
                let b = self.b.block_of(u.x, u.y + d);
                (b.0 - blk.0).abs().max((b.1 - blk.1).abs()) <= r
            })
        })
    }

    /// May any gun in `ids` fire blind at block `blk`? (fog on, gun can attack, block in range
    /// and in line, and no own unit standing there)
    fn blind_fire_ok(&self, ids: &[u32], blk: (i32, i32)) -> bool {
        if !Battle::fog_on(&self.p) {
            return false;
        }
        let own_there = self.b.units.iter().any(|u| u.team == self.b.active && (0..u.kind.len()).any(|d| self.b.block_of(u.x, u.y + d) == blk));
        if own_there {
            return false;
        }
        ids.iter().filter_map(|&id| self.b.idx(id)).any(|i| {
            let u = &self.b.units[i];
            if u.kind != Kind::Artillery || !self.b.can_attack(&self.p, i) {
                return false;
            }
            let (lo, hi) = Battle::range(&self.p, u);
            let ub = self.b.block_of(u.x, u.y);
            let line = sim::Battle::art_line_ok(&self.p, ub, blk);
            let (dx, dy) = ((ub.0 - blk.0).abs(), (ub.1 - blk.1).abs());
            let d = if self.p.i("diagonal") != 0 { dx.max(dy) } else { dx + dy };
            line && d >= lo && d <= hi
        })
    }

    /// Unit on square (x, y) that the screen shows (hidden enemies count as empty ground).
    fn shown_at(&self, x: i32, y: i32) -> Option<usize> {
        self.b.unit_at(x, y).filter(|&j| self.shown(&self.b.units[j]))
    }

    fn end_turn(&mut self) {
        self.sel = None;
        self.multi.clear();
        self.pick = None;
        self.b.end_turn(&self.p);
    }

    // ---------------------------------------------------------------- widgets
    fn take_click(&mut self, r: Rect) -> bool {
        if let Some(c) = self.click {
            if r.contains(c) {
                self.click = None;
                return true;
            }
        }
        false
    }

    fn button(&mut self, r: Rect, label: &str, active: bool) -> bool {
        let hover = r.contains(Vec2::from(mouse_position()));
        let base = if active { Color::new(0.36, 0.28, 0.14, 1.0) } else { Color::new(0.24, 0.20, 0.15, 1.0) };
        let bg = if hover { mix(base, HIGHLIGHT_TINT, 0.12) } else { base };
        draw_rectangle(r.x, r.y, r.w, r.h, bg);
        draw_rectangle(r.x, r.y, r.w, 2.0, with_alpha(HIGHLIGHT_TINT, 0.15));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, PANEL_EDGE);
        let tw = measure_text(label, None, 18, 1.0).width;
        draw_text(label, r.x + (r.w - tw) / 2.0, r.y + r.h / 2.0 + 6.0, 18.0, TEXT);
        self.take_click(r)
    }

    fn field(&mut self, r: Rect, i: usize) {
        let focused = self.focus == Some(i);
        let changed = self.bufs[i].trim().parse::<f32>().map(|v| v != self.p.vals[i]).unwrap_or(true);
        draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.07, 0.06, 0.05, 1.0));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, if focused { GOLD_BRAID } else { with_alpha(PANEL_EDGE, 0.5) });
        if focused && self.fresh {
            let tw = measure_text(&self.bufs[i], None, 18, 1.0).width;
            draw_rectangle(r.x + 4.0, r.y + 3.0, tw + 2.0, r.h - 6.0, with_alpha(GOLD_BRAID, 0.35));
        }
        let col = if changed { Color::new(0.95, 0.80, 0.45, 1.0) } else { TEXT };
        draw_text(&self.bufs[i], r.x + 5.0, r.y + r.h - 5.0, 18.0, col);
        if focused && !self.fresh && (get_time() * 2.0) as i64 % 2 == 0 {
            let tw = measure_text(&self.bufs[i], None, 18, 1.0).width;
            draw_line(r.x + 6.0 + tw, r.y + 3.0, r.x + 6.0 + tw, r.y + r.h - 3.0, 1.0, TEXT);
        }
        if self.take_click(r) {
            self.focus = Some(i);
            self.fresh = true;
        }
    }

    fn keyboard(&mut self) {
        let Some(i) = self.focus else {
            while get_char_pressed().is_some() {}
            return;
        };
        while let Some(c) = get_char_pressed() {
            if c.is_ascii_digit() || c == '.' || c == '-' {
                if self.fresh {
                    self.bufs[i].clear();
                    self.fresh = false;
                }
                if self.bufs[i].len() < 8 {
                    self.bufs[i].push(c);
                }
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            if self.fresh {
                self.bufs[i].clear();
                self.fresh = false;
            } else {
                self.bufs[i].pop();
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            self.focus = Some((i + 1) % self.bufs.len());
            self.fresh = true;
        }
        if is_key_pressed(KeyCode::Escape) {
            self.bufs[i] = fmt(self.p.vals[i]);
            self.focus = None;
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            self.apply_values();
        }
    }

    // ---------------------------------------------------------------- panels
    /// Parameters panel shows during setup, hidden once deploy/battle starts (bigger map); not
    /// user-configurable.
    fn panel_hidden(&self) -> bool {
        self.screen != Screen::Setup
    }

    fn draw_param_panel(&mut self) {
        if self.campaign_mode || self.panel_hidden() {
            return;
        }
        if !self.panel_open {
            let r = Rect::new(screen_width() - 130.0, 10.0, 120.0, 32.0);
            if self.button(r, "Parameters >", false) {
                self.panel_open = true;
            }
            return;
        }
        let pr = panel_rect();
        frame_box(pr);
        draw_text("Parameters", pr.x + 14.0, pr.y + 26.0, 24.0, TEXT);
        if self.button(Rect::new(pr.x + pr.w - 40.0, pr.y + 8.0, 30.0, 26.0), "x", false) {
            self.panel_open = false;
        }
        let list = Rect::new(pr.x + 8.0, pr.y + 42.0, pr.w - 16.0, pr.h - 42.0 - 92.0);
        let content_h = DEFAULTS.len() as f32 * ROW_H;
        let m = Vec2::from(mouse_position());
        let wheel = mouse_wheel().1;
        // note: 0.0.signum() is 1.0 in Rust, so only react to real wheel movement
        if list.contains(m) && wheel != 0.0 {
            self.scroll -= wheel.signum() * ROW_H * 3.0;
        }
        self.scroll = self.scroll.clamp(0.0, (content_h - list.h).max(0.0));
        let first = (self.scroll / ROW_H) as usize;
        let visible = (list.h / ROW_H) as usize;
        for i in first..(first + visible).min(DEFAULTS.len()) {
            let y = list.y + (i - first) as f32 * ROW_H;
            if i % 2 == 0 {
                draw_rectangle(list.x, y, list.w, ROW_H, Color::new(1.0, 1.0, 1.0, 0.03));
            }
            let (k, _, help) = DEFAULTS[i];
            draw_text(k, list.x + 4.0, y + 15.0, 17.0, TEXT);
            draw_text(help, list.x + 150.0, y + 15.0, 14.0, DIM);
            // help text sits behind the input on narrow panel; input on the right
            let r = Rect::new(list.x + list.w - 64.0, y + 1.0, 60.0, ROW_H - 2.0);
            draw_rectangle(r.x - 6.0, y, 70.0, ROW_H, PANEL_BG);
            self.field(r, i);
        }
        // scrollbar
        if content_h > list.h {
            let t = self.scroll / (content_h - list.h);
            let bh = list.h * list.h / content_h;
            draw_rectangle(list.x + list.w + 1.0, list.y + t * (list.h - bh), 4.0, bh, with_alpha(PANEL_EDGE, 0.7));
        }
        let by = pr.y + pr.h - 84.0;
        draw_text("Edit, then Apply (Enter). Wheel scrolls.", pr.x + 14.0, by, 15.0, DIM);
        if self.button(Rect::new(pr.x + 14.0, by + 10.0, 150.0, 34.0), "Apply Values", true) {
            self.apply_values();
        }
        if self.button(Rect::new(pr.x + 176.0, by + 10.0, 110.0, 34.0), "Defaults", false) {
            self.bufs = Params::defaults().vals.iter().map(|v| fmt(*v)).collect();
            self.note("Defaults loaded into the panel - press Apply Values", false);
        }
        let col = if self.msg_err { ERROR } else { DIM };
        let msg: String = self.msg.chars().take(48).collect();
        draw_text(&msg, pr.x + 14.0, pr.y + pr.h - 14.0, 15.0, col);
    }

    fn map_area(&self) -> Rect {
        let right = if self.campaign_mode || self.panel_hidden() {
            screen_width()
        } else if self.panel_open {
            panel_rect().x - 10.0
        } else {
            screen_width() - 140.0
        };
        Rect::new(0.0, 0.0, right, screen_height())
    }

    /// Current value of a 0/1 parameter, reading the edit buffer first.
    fn param_on(&self, k: &str) -> bool {
        let i = Params::index(k).unwrap();
        self.bufs[i].trim().parse::<f32>().unwrap_or(self.p.vals[i]) != 0.0
    }

    fn set_param(&mut self, k: &str, on: bool) {
        let i = Params::index(k).unwrap();
        let v = if on { 1.0 } else { 0.0 };
        self.p.vals[i] = v;
        self.bufs[i] = fmt(v);
        save_params(&self.p);
    }

    fn draw_setup(&mut self) {
        self.sync_draw_nations();
        let area = self.map_area();
        // rows shrink to fit short windows (e.g. 1366x768 browsers): 13 rows + header + footer
        let rs = ((area.h - 16.0 - 168.0) / 13.0).clamp(26.0, 36.0);
        let bh = (rs - 4.0).min(28.0);
        let row_y = |k: usize| 88.0 + k as f32 * rs;
        let (w, h) = (600.0, 88.0 + 13.0 * rs + 80.0);
        let r = Rect::new((area.x + (area.w - w) / 2.0).round(), ((area.h - h) / 2.0).round(), w, h);
        frame_box(r);
        draw_text("Prepare for Battle", r.x + 24.0, r.y + 38.0, 30.0, TEXT);
        let c1 = r.x + 290.0;
        let c2 = r.x + 440.0;
        draw_rectangle(c1, r.y + 62.0, 14.0, 10.0, draw::team_coat(1));
        draw_text("Team 1", c1 + 20.0, r.y + 72.0, 20.0, TEXT);
        draw_rectangle(c2, r.y + 62.0, 14.0, 10.0, draw::team_coat(2));
        draw_text("Team 2", c2 + 20.0, r.y + 72.0, 20.0, TEXT);
        // Nation selector per team
        let ny = r.y + row_y(0);
        draw_text("Nation", r.x + 24.0, ny + bh * 0.75, 20.0, TEXT);
        for (team, cx) in [(1u8, c1), (2u8, c2)] {
            let idx = (team - 1) as usize;
            let btn = Rect::new(cx, ny, 136.0, bh);
            let is_custom = self.nations[idx].is_some() || self.nation_random[idx];
            let label = if self.nation_random[idx] {
                "Random".into()
            } else if is_custom {
                self.nation_label(team)
            } else {
                "Default".into()
            };
            let clicked = self.button(btn, "", is_custom);
            draw_rectangle(btn.x + 7.0, btn.y + (bh - 14.0) / 2.0, 14.0, 14.0, draw::team_coat(team));
            draw_rectangle_lines(btn.x + 7.0, btn.y + (bh - 14.0) / 2.0, 14.0, 14.0, 1.0, PANEL_EDGE);
            draw_text(&label, btn.x + 27.0, btn.y + bh * 0.68, 16.0, TEXT);
            if clicked {
                self.picker = Some(Picker::Nation(team));
            }
        }
        for (row, (k, label)) in SETUP_KEYS.iter().enumerate() {
            let y = r.y + row_y(row + 1);
            draw_text(label, r.x + 24.0, y + bh * 0.75, 20.0, TEXT);
            for (team, cx) in [(1, c1), (2, c2)] {
                let i = Params::index(&format!("t{team}_{k}")).unwrap();
                self.field(Rect::new(cx, y, 90.0, bh), i);
            }
        }
        // Player per team: human or AI, fixed for the whole battle. An AI side places and
        // reinforces automatically.
        let py = r.y + row_y(SETUP_KEYS.len() + 1);
        draw_text("Player", r.x + 24.0, py + bh * 0.75, 20.0, TEXT);
        for (team, cx) in [(1u8, c1), (2u8, c2)] {
            let k = format!("t{team}_ai");
            let ai = self.param_on(&k);
            if self.button(Rect::new(cx, py, 136.0, bh), if ai { "AI (auto place)" } else { "Human" }, ai) {
                self.set_param(&k, !ai);
                self.note(format!("Team {team}: {} (auto placement + auto reinforce {})", if ai { "human" } else { "AI" }, if ai { "off" } else { "on" }), false);
            }
        }
        // fog of war (vision range in blocks) and what a human side sees in it
        let fy = py + rs;
        draw_text("Fog of war", r.x + 24.0, fy + bh * 0.75, 20.0, TEXT);
        let fog = self.param_on("fog_of_war");
        if self.button(Rect::new(c1, fy, 136.0, bh), if fog { "On" } else { "Off" }, fog) {
            self.set_param("fog_of_war", !fog);
        }
        draw_text("range", c2, fy + bh * 0.72, 16.0, DIM);
        let ri = Params::index("fog_range").unwrap();
        self.field(Rect::new(c2 + 46.0, fy, 60.0, bh), ri);
        draw_text("blk", c2 + 112.0, fy + bh * 0.72, 16.0, DIM);
        let vy = fy + rs;
        draw_text("Enemy visible in fog", r.x + 24.0, vy + bh * 0.75, 20.0, if fog { TEXT } else { DIM });
        for (team, cx) in [(1u8, c1), (2u8, c2)] {
            let k = format!("t{team}_see_enemy");
            let on = self.param_on(&k);
            let human = !self.param_on(&format!("t{team}_ai"));
            let label = if !human { "n/a (AI)" } else if on { "Visible" } else { "Hidden" };
            if self.button(Rect::new(cx, vy, 136.0, bh), label, on && human) && human {
                self.set_param(&k, !on);
            }
        }
        // AI battle script selector per team
        let sy = vy + rs;
        draw_text("AI Script", r.x + 24.0, sy + bh * 0.75, 20.0, TEXT);
        for (team, cx) in [(1u8, c1), (2u8, c2)] {
            let i = Params::index(&format!("t{team}_ai_style")).unwrap();
            let cur = self.bufs[i].trim().parse::<f32>().unwrap_or(self.p.vals[i]).round() as i32;
            if !sim::ai_style_valid(cur) {
                self.ai_random[(team - 1) as usize] = true; // retired / unknown script: Random
            }
            let rnd = self.ai_random[(team - 1) as usize];
            let name = if rnd { "Random" } else { sim::ai_style_name(cur) };
            if self.button(Rect::new(cx, sy, 136.0, bh), name, cur > 0 || rnd) {
                self.picker = Some(Picker::AiScript(team));
            }
        }
        draw_text("Next: deploy into rows 1-2 (or Auto placement); the rest stay in reserve.", r.x + 24.0, r.y + h - 66.0, 15.0, DIM);
        if self.button(Rect::new(r.x + 24.0, r.y + h - 52.0, 100.0, 38.0), "Sounds", self.sounds_win.is_some()) {
            self.toggle_sounds();
        }
        if self.button(Rect::new(r.x + w - 190.0, r.y + h - 52.0, 166.0, 38.0), "Deploy >", true) && self.apply_values() {
            self.start_deploy();
        }
    }

    // ---------------------------------------------------------------- battle view
    fn layout_iso(&mut self) {
        let a = self.map_area();
        let a = Rect::new(a.x + TRAY_W, a.y, a.w - TRAY_W, a.h);
        let (c, r) = (self.b.cols as f32, self.b.rows as f32);
        let top = 70.0;
        let bottom = 30.0; // only the small hint box sits at the bottom (right corner)
        let s = ((a.w - 120.0) / ((c + r) * TILE_W * 0.5)).min((a.h - top - bottom - 40.0) / ((c + r) * TILE_H * 0.5)).clamp(0.3, 1.5);
        let wpx = (c + r) * TILE_W * 0.5 * s;
        let hpx = (c + r) * TILE_H * 0.5 * s;
        let ox = a.x + (a.w - wpx) / 2.0 + r * TILE_W * 0.5 * s;
        let oy = top + 30.0 + ((a.h - top - bottom - 40.0) - hpx).max(0.0) / 2.0;
        self.iso = Iso { o: vec2(ox, oy), s };
    }

    fn draw_unit(&self, u: &sim::Unit, pose: draw::Pose, time: f32) {
        let us = self.iso.s * 1.3;
        let (ra, fb) = self.unit_anchor(u);
        let seed = hash(u.id);
        match u.kind {
            // one soldier per infantry unit, a little larger now he stands alone
            Kind::Infantry => draw::soldier(self.iso.center(u.x, u.y) + vec2(0.0, 4.0 * self.iso.s), us * 1.25, u.team, true, seed, time, pose),
            Kind::Cavalry => draw::cavalry(ra, fb, us * 1.28, u.team, seed, time, pose),
            Kind::Artillery => draw::artillery(ra, fb, us * 1.2, u.team, seed, time, pose),
        }
    }

    fn pose_of(&self, id: u32, time: f32) -> draw::Pose {
        match self.anims.get(&id) {
            Some(&(ANIM_KIND_FIRE, t0)) if time - t0 < ANIM_FIRE => draw::Pose::Fire((time - t0) / ANIM_FIRE),
            Some(&(ANIM_KIND_MELEE, t0)) if time - t0 < ANIM_MELEE => draw::Pose::Melee((time - t0) / ANIM_MELEE),
            Some(&(ANIM_KIND_HURT, t0)) if time - t0 < ANIM_HURT => draw::Pose::Hurt((time - t0) / ANIM_HURT),
            _ => draw::Pose::Idle,
        }
    }

    /// True if `u`'s attack this frame is a close-quarters melee strike. Cavalry's primary
    /// weapon is the carbine: an attack that spent powder is always shown as firing. With
    /// powder tracked, an attack that spent none was a bayonet / sabre charge; otherwise only a
    /// same-block (dist == 0) clash is shown as melee.
    fn is_melee_attack(&self, u: &sim::Unit, old: &sim::Unit, now: &HashMap<u32, sim::Unit>) -> bool {
        if u.kind == Kind::Artillery || u.ammo < old.ammo {
            return false;
        }
        if u.ammo >= 0 {
            return true;
        }
        let max_dist = 0;
        let diag = self.p.i("diagonal") != 0;
        let unit_dist = |e: &sim::Unit| -> i32 {
            let mut best = i32::MAX;
            for d1 in 0..u.kind.len() {
                for d2 in 0..e.kind.len() {
                    let (p1, p2) = if self.b.range_blocks {
                        (self.b.block_of(u.x, u.y + d1), self.b.block_of(e.x, e.y + d2))
                    } else {
                        ((u.x, u.y + d1), (e.x, e.y + d2))
                    };
                    let (dx, dy) = ((p1.0 - p2.0).abs(), (p1.1 - p2.1).abs());
                    best = best.min(if diag { dx.max(dy) } else { dx + dy });
                }
            }
            best
        };
        let hit: Vec<&sim::Unit> = self
            .snap
            .values()
            .filter(|e| e.team != u.team && now.get(&e.id).map(|cur| cur.hp < e.hp).unwrap_or(true))
            .collect();
        if !hit.is_empty() {
            hit.into_iter().any(|e| unit_dist(e) <= max_dist)
        } else {
            self.snap.values().filter(|e| e.team != u.team).any(|e| unit_dist(e) <= max_dist)
        }
    }

    /// Compare units with last frame: attacks went up = firing/melee, hp went down = hurt,
    /// vanished = dying (kept as a ghost until the death animation ends).
    fn track_anims(&mut self, time: f32) {
        let now: HashMap<u32, sim::Unit> = self.b.units.iter().map(|u| (u.id, u.clone())).collect();
        for (id, old) in &self.snap {
            match now.get(id) {
                None => self.ghosts.push((old.clone(), time)),
                Some(u) if u.hp < old.hp => {
                    self.anims.insert(*id, (ANIM_KIND_HURT, time));
                }
                Some(u) if u.attacks > old.attacks => {
                    let kind = if self.is_melee_attack(u, old, &now) { ANIM_KIND_MELEE } else { ANIM_KIND_FIRE };
                    self.anims.insert(*id, (kind, time));
                }
                _ => {}
            }
        }
        self.snap = now;
        self.ghosts.retain(|(_, t0)| time - t0 < ANIM_DIE);
        self.anims.retain(|_, (_, t0)| time - *t0 < ANIM_FIRE.max(ANIM_HURT).max(ANIM_MELEE));
    }

    /// Seconds until every running animation (fire, melee, hurt, death) has finished.
    fn anim_left(&self, time: f32) -> f32 {
        let len = |kind: u8| match kind {
            ANIM_KIND_FIRE => ANIM_FIRE,
            ANIM_KIND_MELEE => ANIM_MELEE,
            ANIM_KIND_HURT => ANIM_HURT,
            _ => 0.0,
        };
        let a = self.anims.values().map(|&(k, t0)| len(k) - (time - t0)).fold(0.0, f32::max);
        let d = self.ghosts.iter().map(|(_, t0)| ANIM_DIE - (time - t0)).fold(0.0, f32::max);
        a.max(d)
    }

    fn reset_anims(&mut self) {
        self.snap = self.b.units.iter().map(|u| (u.id, u.clone())).collect();
        self.ghosts.clear();
        self.anims.clear();
    }

    fn unit_anchor(&self, u: &sim::Unit) -> (Vec2, Vec2) {
        let a = self.iso.center(u.x, u.y);
        let b = self.iso.center(u.x, u.y + u.kind.len() - 1);
        if u.team == 1 {
            (a, b)
        } else {
            (b, a)
        }
    }

    fn draw_battle(&mut self, time: f32) {
        self.layout_iso();
        let iso = self.iso;
        let p = &self.p;
        let b = &self.b;
        draw::draw_field(&iso, b.cols, b.rows, p.i("block_w"), p.i("block_h"));
        // fog of war: blocks outside the human sides' vision are veiled
        if Battle::fog_on(p) {
            for y in 0..b.rows {
                for x in 0..b.cols {
                    if !self.block_lit(b.block_of(x, y)) {
                        draw::diamond(&iso, x, y, 0.0, Color::new(0.55, 0.58, 0.62, 0.42));
                    }
                }
            }
        }
        // deployment rows: rows 1-2 of both teams before the battle; row 1 of the active team
        // (if it has reserves) during it. Row 1 is tinted stronger.
        for team in [1u8, 2] {
            let has_res = b.reserve.iter().any(|u| u.team == team);
            let max_row = if b.deploying { 2 } else if team == b.active && has_res && b.winner.is_none() { 1 } else { 0 };
            for y in 0..b.rows {
                let row = b.row_of(team, y);
                if row < 1 || row > max_row {
                    continue;
                }
                let a = if row == 1 { 0.16 } else { 0.08 };
                for x in 0..b.cols {
                    draw::diamond(&iso, x, y, 0.06, with_alpha(draw::team_coat(team), a));
                }
            }
        }
        if let Some(u) = self.pick.and_then(|id| b.any_unit(id)) {
            for (x, y) in b.deploy_slots(p, u.id) {
                for d in 0..u.kind.len() {
                    draw::diamond(&iso, x, y + d, 0.10, with_alpha(GOLD_BRAID, 0.22));
                    draw::diamond_outline(&iso, x, y + d, 0.10, 1.5, with_alpha(GOLD_BRAID, 0.85));
                }
            }
        }
        // selection overlays
        let sel = self.sel.and_then(|id| b.idx(id));
        // group members (Shift/Ctrl-selected): gold glow; dimmed if they can't fire anymore
        for id in self.group().into_iter().skip(1) {
            if let Some(k) = b.idx(id) {
                let u = &b.units[k];
                let c = if b.can_attack(p, k) { GOLD_BRAID } else { with_alpha(GOLD_BRAID, 0.4) };
                for d in 0..u.kind.len() {
                    diamond_glow(&iso, u.x, u.y + d, c);
                }
            }
        }
        if let Some(i) = sel {
            let reach = b.reachable(p, i);
            let targets = b.targets(p, i);
            let u = &b.units[i];
            for d in 0..u.kind.len() {
                diamond_glow(&iso, u.x, u.y + d, GOLD_BRAID);
            }
            for (&(x, y), _) in reach.iter() {
                draw::diamond(&iso, x, y, 0.08, with_alpha(HIGHLIGHT_TINT, 0.22));
                draw::diamond_outline(&iso, x, y, 0.08, 1.0, with_alpha(HIGHLIGHT_TINT, 0.45));
            }
            if b.can_attack(p, i) {
                // range band for ranged units
                let (lo, hi) = Battle::range(p, u);
                if hi > 1 {
                    for y in 0..b.rows {
                        for x in 0..b.cols {
                            let d = (0..u.kind.len())
                                .map(|k| {
                                    let (dx, dy) = ((x - u.x).abs(), (y - u.y - k).abs());
                                    if p.i("diagonal") != 0 {
                                        dx.max(dy)
                                    } else {
                                        dx + dy
                                    }
                                })
                                .min()
                                .unwrap_or(0);
                            let line_ok = u.kind != Kind::Artillery || sim::Battle::art_line_ok(p, b.block_of(u.x, u.y), b.block_of(x, y));
                            if d >= lo && d <= hi && line_ok {
                                draw::diamond(&iso, x, y, 0.3, Color::new(0.75, 0.35, 0.25, 0.10));
                            }
                        }
                    }
                }
            }
            for &j in targets.iter().filter(|&&j| self.shown(&b.units[j])) {
                let t = &b.units[j];
                for d in 0..t.kind.len() {
                    draw::diamond(&iso, t.x, t.y + d, 0.05, Color::new(0.75, 0.22, 0.15, 0.35));
                    draw::diamond_outline(&iso, t.x, t.y + d, 0.05, 2.0, Color::new(0.85, 0.30, 0.20, 0.8));
                }
            }
        }
        // hover
        if let Some((hx, hy)) = self.hover_square() {
            draw::diamond_outline(&iso, hx, hy, 0.02, 1.5, with_alpha(WHITE_WOOL, 0.5));
        }
        // flags + generals beside the field
        self.sync_draw_nations();
        let s = iso.s;
        let f1 = iso.p(b.cols as f32 + 0.6, 0.6);
        let f2 = iso.p(-0.6, b.rows as f32 - 0.6);
        draw::flag(f1, s, 1, time);
        draw::flag(f2, s, 2, time + 1.3);
        general::set_coat(Some(draw::team_coat(1)));
        general::draw_general(f1.x + 30.0 * s, f1.y + 18.0 * s, s * 0.9, general::Facing::SW, 0.0, false, b.active == 1, time);
        general::set_coat(Some(draw::team_coat(2)));
        general::draw_general(f2.x - 22.0 * s, f2.y + 4.0 * s, s * 0.9, general::Facing::NE, 0.0, false, b.active == 2, time);
        general::set_coat(None);
        // each army's attack quota (refilled every turn) and gunpowder reserve (never refilled)
        if !b.deploying {
            for (team, at) in [(1u8, vec2(f1.x + 30.0 * s, f1.y + 40.0 * s)), (2u8, vec2(f2.x - 22.0 * s, f2.y - 46.0 * s - 100.0))] {
                if self.strength_hidden(team) {
                    continue; // human vs AI: the AI's supplies stay secret
                }
                let t = (team - 1) as usize;
                let quota = p.team(team, "leadership").max(0);
                let powder = if b.powder[t] < 0 { "unlimited".to_string() } else { b.powder[t].to_string() };
                let food = if b.food[t] < 0 { "unlimited".to_string() } else { b.food[t].to_string() };
                // AI vs AI: name each side's script (and Marshal's plan for this turn)
                let script = if self.ai_on(1) && self.ai_on(2) {
                    let style = p.team(team, "ai_style") as i32;
                    let mut n = format!("AI: {}", sim::ai_style_name(style));
                    if (style == 11 || style == 14) && b.ai_plan[t].0 == b.turn {
                        let plan = b.ai_plan[t].1;
                        n += &format!(" ({})", sim::marshal_plan_name(plan));
                    }
                    Some(n)
                } else {
                    None
                };
                // header rows: the nation first, then the AI script (AI vs AI only)
                let nation = match self.nations[t].as_deref() {
                    Some(k) => format!("Nation: {}", nation_key_label(k)),
                    None => "Nation: Default".to_string(),
                };
                let mut lines = vec![nation];
                if let Some(n) = &script {
                    lines.push(n.clone());
                }
                lines.extend([format!("Total attacks: {} / {quota}", b.pool[t]), format!("Total gunpowder: {powder}"), format!("Total food: {food}")]);
                let wmax = lines.iter().map(|l| measure_text(l, None, 15, 1.0).width).fold(0.0, f32::max);
                // keep it on screen and clear of the reserve trays on the left
                let right = self.map_area().w - wmax - 24.0;
                let x = (at.x - wmax / 2.0 - 8.0).min(right).max(TRAY_W.min(right));
                let o = lines.len() - 3; // header rows above the three supply rows
                let extra = 18.0 * o as f32;
                // team 2's box sits above its general: grow it upwards
                let y = if team == 2 { at.y - extra } else { at.y };
                let r = Rect::new(x.round(), y.round(), wmax + 16.0, 60.0 + extra);
                draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.55));
                draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, draw::team_coat(team));
                let low = b.powder[t] >= 0 && b.powder[t] < b.powder_start[t] / 5;
                for (k, line) in lines.iter().take(o).enumerate() {
                    draw_text(line, r.x + 8.0, r.y + 17.0 + 18.0 * k as f32, 15.0, GOLD_BRAID);
                }
                let ty = r.y + extra;
                draw_text(&lines[o], r.x + 8.0, ty + 17.0, 15.0, TEXT);
                draw_text(&lines[o + 1], r.x + 8.0, ty + 35.0, 15.0, if low { ERROR } else { TEXT });
                // red once less than two turns of food are left for the soldiers still alive
                let hungry = b.food[t] >= 0 && b.food[t] < b.food_per_turn(team) * 2;
                draw_text(&lines[o + 2], r.x + 8.0, ty + 53.0, 15.0, if hungry { ERROR } else { TEXT });
            }
        }
        let us = s * 1.3;
        // units, back to front
        let mut order: Vec<usize> = (0..b.units.len()).filter(|&i| self.shown(&b.units[i])).collect();
        order.sort_by_key(|&i| {
            let u = &b.units[i];
            (u.x + u.y + u.kind.len() - 1, u.x)
        });
        // the fallen first (they lie on the ground under everyone else)
        for (u, t0) in self.ghosts.iter().filter(|(u, _)| self.shown(u)) {
            let t = ((time - t0) / ANIM_DIE).min(1.0);
            self.draw_unit(u, draw::Pose::Die(t), time);
        }
        for i in order {
            let u = &b.units[i];
            let (ra, fb) = self.unit_anchor(u);
            self.draw_unit(u, self.pose_of(u.id, time), time);
            let (maxhp, _, _) = Battle::stats(p, u.team, u.kind);
            let top = (ra + fb) * 0.5 - vec2(0.0, match u.kind { Kind::Cavalry => 58.0, Kind::Artillery => 50.0, Kind::Infantry => 46.0 } * us);
            let spent = !b.deploying && b.winner.is_none() && u.team == b.active && b.travel_left(p, i) == 0 && !b.can_attack(p, i);
            draw::hp_plaque(top, u.hp, maxhp, u.team, spent);
            if u.team == b.active && !b.deploying && b.winner.is_none() {
                draw::draw_unit_indicators(
                    top,
                    b.travel_left(p, i),
                    Battle::travel_max(p, u.kind),
                    b.can_attack(p, i),
                    b.pool[(b.active - 1) as usize] > 0,
                );
            }
        }
        // spent units of the active side: grey wash over their squares (they can't be selected);
        // never for a unit hidden in the fog, or the wash would give its position away
        for (i, u) in b.units.iter().enumerate() {
            if self.shown(u) && !b.deploying && b.winner.is_none() && u.team == b.active && b.travel_left(p, i) == 0 && !b.can_attack(p, i) {
                for d in 0..u.kind.len() {
                    draw::diamond(&iso, u.x, u.y + d, 0.04, Color::new(0.12, 0.12, 0.12, 0.38));
                }
            }
        }
    }

    fn hover_square(&self) -> Option<(i32, i32)> {
        let (fx, fy) = self.iso.to_grid(Vec2::from(mouse_position()));
        let (x, y) = (fx.floor() as i32, fy.floor() as i32);
        (x >= 0 && y >= 0 && x < self.b.cols && y < self.b.rows && self.screen != Screen::Setup).then_some((x, y))
    }

    fn draw_hud(&mut self) {
        self.sync_draw_nations();
        let a = self.map_area();
        let bar = Rect::new(10.0, 10.0, a.w - 20.0, 56.0);
        frame_box(bar);
        let compact = bar.w < 1260.0;
        let b = &self.b;
        let active_str = if self.nations[(b.active - 1) as usize].is_some() {
            format!("{} (Team {})", self.nation_label(b.active), b.active)
        } else {
            format!("Team {} ({})", b.active, if b.active == 1 { "blue" } else { "red" })
        };
        let t = format!("Turn {}   Active: {active_str}", b.turn);
        let t_sz = if compact { 20.0 } else { 22.0 };
        draw_text(&t, bar.x + 14.0, bar.y + 21.0, t_sz, TEXT);
        let t_w = measure_text(&t, None, t_sz as u16, 1.0).width;

        // Active team Travel Quota Indicator pill on row 1
        let (travel_rem, travel_cap) = b
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.team == b.active)
            .fold((0, 0), |(rem, cap), (i, u)| (rem + b.travel_left(&self.p, i), cap + Battle::travel_max(&self.p, u.kind)));
        let (tr_txt, tr_col, tr_bg, tr_edge) = if travel_rem > 0 {
            (
                format!("travel ready: {travel_rem}/{travel_cap}"),
                Color::new(0.28, 0.90, 0.94, 1.0),
                Color::new(0.07, 0.14, 0.15, 0.9),
                Color::new(0.20, 0.68, 0.72, 0.75),
            )
        } else {
            (
                "NO TRAVEL LEFT".to_string(),
                Color::new(0.90, 0.44, 0.36, 1.0),
                Color::new(0.16, 0.08, 0.07, 0.9),
                Color::new(0.65, 0.28, 0.24, 0.75),
            )
        };
        let tr_x = bar.x + 14.0 + t_w + 16.0;
        let tr_tw = measure_text(&tr_txt, None, 15, 1.0).width;
        let tr_pill = Rect::new(tr_x, bar.y + 6.0, tr_tw + 14.0, 20.0);
        draw_rectangle(tr_pill.x, tr_pill.y, tr_pill.w, tr_pill.h, tr_bg);
        draw_rectangle_lines(tr_pill.x, tr_pill.y, tr_pill.w, tr_pill.h, 1.0, tr_edge);
        draw_text(&tr_txt, tr_pill.x + 7.0, tr_pill.y + 15.0, 15.0, tr_col);

        // Row 2: Team 1 & Team 2 attack quota + unit counts
        let mut x_cursor = bar.x + 14.0;
        let row2_sz = if compact { 14.0 } else { 15.0 };
        for team in [1u8, 2] {
            draw_rectangle(x_cursor, bar.y + 36.0, 12.0, 9.0, draw::team_coat(team));
            let pool = b.pool[(team - 1) as usize];
            let n = b.units.iter().filter(|u| u.team == team).count();
            let r = b.reserve.iter().filter(|u| u.team == team).count();
            let out = pool <= 0 && team == b.active;
            let s = if self.strength_hidden(team) {
                format!("{}: {pool} attacks left", self.nation_label(team))
            } else if out {
                if compact {
                    format!("{}: 0 attacks left (OUT), {n}u+{r}r", self.nation_label(team))
                } else {
                    format!("{}: OUT OF ATTACKS (0 attacks left), {n} units +{r} res", self.nation_label(team))
                }
            } else if compact {
                format!("{}: {pool} attacks left, {n}u+{r}r", self.nation_label(team))
            } else {
                format!("{}: {pool} attacks left, {n} units +{r} res", self.nation_label(team))
            };
            let col = if out {
                Color::new(0.95, 0.42, 0.30, 1.0)
            } else if team == b.active {
                TEXT
            } else {
                DIM
            };
            draw_text(&s, x_cursor + 17.0, bar.y + 45.0, row2_sz, col);
            let tw = measure_text(&s, None, row2_sz as u16, 1.0).width;
            x_cursor += 17.0 + tw + if compact { 14.0 } else { 22.0 };
        }
        let mut x = bar.x + bar.w - 8.0;
        let mut bx = |w: f32| {
            x -= w + 6.0;
            Rect::new(x, bar.y + 11.0, w, 34.0)
        };
        if !self.campaign_mode {
            let r_reset = bx(if compact { 62.0 } else { 70.0 });
            if self.button(r_reset, "Reset", false) {
                self.reset();
                return;
            }
        }
        let (r_end, r_ai2, r_ai1, r_snd) = if compact {
            (bx(82.0), bx(78.0), bx(78.0), bx(70.0))
        } else {
            (bx(96.0), bx(80.0), bx(80.0), bx(80.0))
        };
        if self.button(r_snd, "Sounds", self.sounds_win.is_some()) {
            self.toggle_sounds();
        }
        // only a human side may end its own turn
        if self.button(r_end, "End turn", true) && self.b.winner.is_none() && !self.ai_on(self.b.active) {
            self.end_turn();
        }
        // players are fixed for the whole battle (chosen at setup): labels, not toggles
        for (team, r) in [(1u8, r_ai1), (2, r_ai2)] {
            let ai = self.ai_on(team);
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.25));
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, draw::team_coat(team));
            let s = format!("T{team}: {}", if ai { "AI" } else { "Human" });
            let tw = measure_text(&s, None, 16, 1.0).width;
            draw_text(&s, r.x + (r.w - tw) / 2.0, r.y + 22.0, 16.0, if ai { DIM } else { TEXT });
        }
        // selection info / hints, a small box in the bottom-right corner (no move log on screen)
        let lr = Rect::new(a.w - 440.0, a.h - 102.0, 430.0, 92.0);
        frame_box(lr);
        let b = &self.b;
        if let Some(i) = self.sel.and_then(|id| b.idx(id)) {
            let u = &b.units[i];
            let (mx, off, def) = Battle::stats(&self.p, u.team, u.kind);
            let (lo, hi) = Battle::range(&self.p, u);
            let tl = b.travel_left(&self.p, i);
            let tmax = Battle::travel_max(&self.p, u.kind);
            let al = b.attacks_left(&self.p, i);
            let team_pool = b.pool[(u.team - 1) as usize];
            let ix = lr.x + 14.0;
            draw_text(&format!("#{} T{} {}   HP {}/{}", u.id, u.team, u.kind.name(), u.hp, mx), ix, lr.y + 18.0, 17.0, TEXT);
            draw_text(&format!("off {off}  def {def}  range {lo}-{hi}"), ix, lr.y + 38.0, 16.0, TEXT);
            let (t_line, t_col) = if tl > 0 {
                (format!("Travel quota: {tl}/{tmax}"), Color::new(0.28, 0.90, 0.94, 1.0))
            } else {
                (format!("Travel quota: 0/{tmax}  OUT OF TRAVEL"), Color::new(0.90, 0.44, 0.36, 1.0))
            };
            draw_text(&t_line, ix, lr.y + 58.0, 16.0, t_col);
            let (a_line, a_col) = if b.can_attack(&self.p, i) {
                (format!("Attack: READY (attacks left: {al}, team quota {team_pool})"), GOLD_BRAID)
            } else if team_pool <= 0 {
                (format!("Attack: OUT OF ATTACKS (attacks left: {al})"), Color::new(0.95, 0.42, 0.30, 1.0))
            } else {
                (format!("Attack: USED (attacks left: {al}, team quota {team_pool})"), DIM)
            };
            draw_text(&a_line, ix, lr.y + 78.0, 16.0, a_col);
        } else {
            let hx = lr.x + 14.0;
            draw_text("Click a unit to select; click highlighted square to march,", hx, lr.y + 26.0, 15.0, DIM);
            draw_text("a red-marked enemy to attack. Right-click/Esc deselects.", hx, lr.y + 44.0, 15.0, DIM);
            let lg1 = "> Teal: travel quota";
            let lg_sep = "  |  ";
            let lg2 = "<> Gold: attack ready";
            draw_text(lg1, hx, lr.y + 68.0, 15.0, Color::new(0.28, 0.90, 0.94, 1.0));
            let w1 = measure_text(lg1, None, 15, 1.0).width;
            draw_text(lg_sep, hx + w1, lr.y + 68.0, 15.0, DIM);
            let w2 = measure_text(lg_sep, None, 15, 1.0).width;
            draw_text(lg2, hx + w1 + w2, lr.y + 68.0, 15.0, GOLD_BRAID);
        }
        if let Some(w) = self.b.winner {
            let reason = self.b.win_reason.clone();
            let rw = (measure_text(&reason, None, 18, 1.0).width + 40.0).max(420.0);
            let r = Rect::new(a.w / 2.0 - rw / 2.0, a.h / 2.0 - 80.0, rw, 174.0);
            frame_box(r);
            let rsw = measure_text(&reason, None, 18, 1.0).width;
            draw_text(&reason, r.x + (r.w - rsw) / 2.0, r.y + 102.0, 18.0, GOLD_BRAID);
            let t = if w == 0 {
                "A draw".to_string()
            } else if self.nations[(w - 1) as usize].is_some() {
                format!("{} is victorious!", self.nation_label(w))
            } else {
                format!("Team {w} ({}) is victorious!", if w == 1 { "blue" } else { "red" })
            };
            let tw = measure_text(&t, None, 28, 1.0).width;
            draw_text(&t, r.x + (r.w - tw) / 2.0, r.y + 50.0, 28.0, TEXT);
            let n = self.b.units.len();
            let st = format!("after {} turns, {n} units standing", self.b.turn);
            let sw = measure_text(&st, None, 18, 1.0).width;
            draw_text(&st, r.x + (r.w - sw) / 2.0, r.y + 78.0, 18.0, DIM);
            let btn = Rect::new(r.x + (r.w - 120.0) / 2.0, r.y + 120.0, 120.0, 36.0);
            if self.campaign_mode {
                if self.button(btn, "End", true) {
                    self.write_result();
                    std::process::exit(0);
                }
            } else if self.button(btn, "Close", true) {
                self.reset();
            }
        }
    }

    /// Reserve trays (left of the map), one per team. Deployment: roster summary + reserve
    /// list (click to pick). Battle: reserve list + Auto reinforce toggle; only the active,
    /// human-controlled team may pick.
    fn draw_trays(&mut self, time: f32) {
        let a = self.map_area();
        let top = 70.0;
        let total_h = a.h - top - 10.0;
        let hh = (total_h - 8.0) / 2.0;
        let deploying = self.b.deploying;
        for team in [1u8, 2] {
            let r = Rect::new(10.0, top + (team - 1) as f32 * (hh + 8.0), TRAY_W - 20.0, hh);
            frame_box(r);
            draw_rectangle(r.x + 10.0, r.y + 12.0, 12.0, 9.0, draw::team_coat(team));
            let res: Vec<sim::Unit> = self.b.reserve.iter().filter(|u| u.team == team).cloned().collect();
            if self.strength_hidden(team) {
                // human vs AI: the human may not count the AI's reserve or its field strength
                let name = if self.nations[(team - 1) as usize].is_some() { self.nation_label(team) } else { format!("Team {team}") };
                draw_text(&format!("{name} (AI)"), r.x + 28.0, r.y + 22.0, 18.0, TEXT);
                draw_text("Reserve hidden", r.x + 10.0, r.y + 44.0, 15.0, DIM);
                continue;
            }
            let lbl = if self.nations[(team - 1) as usize].is_some() {
                format!("{}: {} res", self.nation_label(team), res.len())
            } else {
                format!("Team {team} reserve: {}", res.len())
            };
            draw_text(&lbl, r.x + 28.0, r.y + 22.0, 18.0, TEXT);
            let mut y = r.y + 30.0;
            if deploying {
                let c = |k: Kind| self.b.units.iter().filter(|u| u.team == team && u.kind == k).count();
                let s = format!("field: {} inf {} cav {} art", c(Kind::Infantry), c(Kind::Cavalry), c(Kind::Artillery));
                draw_text(&s, r.x + 10.0, y + 14.0, 15.0, DIM);
                y += 22.0;
                if self.button(Rect::new(r.x + 10.0, y, r.w - 20.0, 26.0), "Auto placement", false) {
                    let m = self.b.auto_place(&self.p, team).unwrap_or_else(|e| e);
                    self.pick = None;
                    self.note(m, false);
                }
                y += 32.0;
            } else {
                let on = self.b.auto_reinforce[(team - 1) as usize];
                let ai = self.ai_on(team);
                let lbl = if ai { "Auto reinforce: on (AI)".to_string() } else { format!("Auto reinforce: {}", if on { "on" } else { "off" }) };
                // an AI side always reinforces: its toggle is locked on
                if self.button(Rect::new(r.x + 10.0, y, r.w - 20.0, 26.0), &lbl, on || ai) && !ai {
                    self.b.auto_reinforce[(team - 1) as usize] = !on;
                }
                y += 32.0;
            }
            let can_pick = deploying || (team == self.b.active && !self.ai_on(team) && self.b.winner.is_none());
            // full reserve list, scrolled with the mouse wheel
            let list = Rect::new(r.x, y, r.w, (r.y + r.h - y - 4.0).max(0.0));
            let fit = (list.h / 24.0).max(0.0) as usize;
            let ti = (team - 1) as usize;
            let wheel = mouse_wheel().1;
            if list.contains(Vec2::from(mouse_position())) && wheel != 0.0 {
                self.tray_scroll[ti] -= wheel.signum() * 24.0 * 3.0;
            }
            let max_scroll = (res.len() as f32 * 24.0 - fit as f32 * 24.0).max(0.0);
            self.tray_scroll[ti] = (self.tray_scroll[ti] / 24.0).round().clamp(0.0, max_scroll / 24.0) * 24.0;
            let first = (self.tray_scroll[ti] / 24.0) as usize;
            if res.len() > fit && list.h > 0.0 {
                // scrollbar
                let bx = r.x + r.w - 5.0;
                draw_rectangle(bx, list.y, 3.0, list.h, Color::new(1.0, 1.0, 1.0, 0.08));
                let th = (list.h * fit as f32 / res.len() as f32).max(12.0);
                let ty = list.y + (list.h - th) * (first as f32 / (res.len() - fit) as f32);
                draw_rectangle(bx, ty, 3.0, th, with_alpha(GOLD_BRAID, 0.7));
            }
            for (k, u) in res.iter().enumerate().skip(first).take(fit) {
                let row = Rect::new(r.x + 6.0, y + (k - first) as f32 * 24.0, r.w - 14.0, 22.0);
                let picked = self.pick == Some(u.id) || (deploying && self.picks.contains(&u.id));
                let hover = row.contains(Vec2::from(mouse_position()));
                if picked {
                    draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(GOLD_BRAID, 0.30));
                    draw_rectangle_lines(row.x, row.y, row.w, row.h, 1.5, GOLD_BRAID);
                } else if hover && can_pick {
                    draw_rectangle(row.x, row.y, row.w, row.h, Color::new(1.0, 1.0, 1.0, 0.06));
                }
                draw::unit_icon(vec2(row.x + 16.0, row.y + 19.0), 0.55, team, u.kind, hash(u.id), time);
                let (mx, _, _) = Battle::stats(&self.p, team, u.kind);
                let col = if can_pick { TEXT } else { DIM };
                draw_text(&format!("#{} {}  {}/{}", u.id, u.kind.name(), u.hp, mx), row.x + 36.0, row.y + 16.0, 16.0, col);
                if self.take_click(row) && can_pick {
                    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                    if deploying && shift {
                        // Shift: add/remove from a multi-pick (the first one picked included)
                        if self.pick.is_none() {
                            self.picks.clear(); // pick was cancelled or placed meanwhile
                        }
                        if let Some(p0) = self.pick.filter(|p0| !self.picks.contains(p0)) {
                            self.picks.push(p0);
                        }
                        if let Some(k) = self.picks.iter().position(|&v| v == u.id) {
                            self.picks.remove(k);
                        } else {
                            self.picks.push(u.id);
                        }
                        self.pick = self.picks.first().copied();
                    } else {
                        self.picks.clear();
                        self.pick = if picked { None } else { Some(u.id) };
                    }
                }
            }
        }
    }

    /// Deployment phase top bar + help/log box.
    fn draw_deploy_hud(&mut self) {
        let a = self.map_area();
        let bar = Rect::new(10.0, 10.0, a.w - 20.0, 52.0);
        frame_box(bar);
        draw_text("Deployment", bar.x + 14.0, bar.y + 22.0, 22.0, TEXT);
        draw_text("Rows 1-2 at each edge (row 1 = edge). Unplaced units stay in reserve.", bar.x + 14.0, bar.y + 44.0, 15.0, DIM);
        let mut x = bar.x + bar.w - 8.0;
        let mut bx = |w: f32| {
            x -= w + 8.0;
            Rect::new(x, bar.y + 9.0, w, 34.0)
        };
        let (r_start, r_back, r_auto) = (bx(140.0), bx(80.0), bx(170.0));
        if self.button(r_auto, "Auto placement", false) {
            for t in [1u8, 2] {
                self.b.auto_place(&self.p, t).ok();
            }
            self.pick = None;
            self.note("Auto placement for both teams", false);
        }
        if self.button(r_back, "Back", false) {
            self.reset();
            return;
        }
        if self.button(r_start, "Start battle", true) {
            if let Err(e) = self.begin_fight() {
                self.note(e, true);
            }
            return;
        }
        // hint box in the bottom-right corner (no move log on screen)
        let lr = Rect::new(a.w - 440.0, a.h - 76.0, 430.0, 66.0);
        frame_box(lr);
        let (h1, h2) = if self.picks.len() > 1 {
            ("Click a square: all picked units go into its block.", "Shift+click a reserve unit to add/remove it.")
        } else if self.pick.is_some() {
            ("Click a gold-marked square to place the picked unit.", "Right-click cancels.")
        } else {
            ("Click a reserve unit, then a row 1/2 square.", "Click a placed unit to send it back.")
        };
        draw_text(h1, lr.x + 14.0, lr.y + 24.0, 15.0, DIM);
        if self.msg_err {
            draw_text(&self.msg, lr.x + 14.0, lr.y + 46.0, 15.0, ERROR);
        } else {
            draw_text(h2, lr.x + 14.0, lr.y + 46.0, 15.0, DIM);
        }
    }

    /// Map click at grid square.
    /// Selected group: primary selection first, then Shift/Ctrl-added units (still alive).
    fn group(&self) -> Vec<u32> {
        let Some(s) = self.sel.filter(|id| self.b.idx(*id).is_some()) else { return vec![] };
        let mut g = vec![s];
        g.extend(self.multi.iter().copied().filter(|id| *id != s && self.b.idx(*id).is_some()));
        g
    }

    fn click_square(&mut self, x: i32, y: i32) -> String {
        if self.b.winner.is_some() || self.ai_on(self.b.active) {
            return "ignored".into();
        }
        // enemies hidden in the fog are not clickable: their square reads as empty ground
        let at = self.shown_at(x, y);
        if let Some(pid) = self.pick {
            if !self.b.reserve.iter().any(|u| u.id == pid && u.team == self.b.active) {
                // the picked unit was placed (e.g. by auto reinforce) or belongs to the other side
                self.pick = None;
            } else {
                // a reserve unit is picked: this click places it on row 1; a failed placement
                // onto an occupied square drops the pick so units stay clickable
                match self.place_pick(x, y) {
                    Ok(m) => return m,
                    Err(e) if at.is_none() => return e,
                    Err(_) => self.pick = None,
                }
            }
        }
        let adding = self.api_add || is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift) || is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);

        // own units with no travel or attack left can't be selected (they may still be removed from a group)
        if let Some(j) = at.filter(|&j| self.b.units[j].team == self.b.active && self.b.travel_left(&self.p, j) == 0 && !self.b.can_attack(&self.p, j)) {
            let id = self.b.units[j].id;
            if !(adding && self.group().contains(&id)) {
                return format!("#{id} has no travel or attack left");
            }
        }

        // Shift/Ctrl-click an own unit: add it to / remove it from the selected group
        if adding {
            if let Some(j) = at.filter(|&j| self.b.units[j].team == self.b.active) {
                let id = self.b.units[j].id;
                if self.sel.is_none() {
                    self.sel = Some(id);
                    self.multi.clear();
                } else if self.sel == Some(id) {
                    // removing the primary: promote the next group member
                    let g = self.group();
                    self.sel = g.get(1).copied();
                    self.multi.retain(|m| Some(*m) != self.sel && *m != id);
                } else if let Some(k) = self.multi.iter().position(|m| *m == id) {
                    self.multi.remove(k);
                } else {
                    self.multi.push(id);
                }
                return format!("group: {:?}", self.group());
            }
        }

        // Group of 2+: clicking any square of a block holding enemies = concentrated volley
        let group = self.group();
        if group.len() > 1 {
            let blk = self.b.block_of(x, y);
            let enemy = (0..self.b.units.len()).find(|&k| {
                let u = &self.b.units[k];
                u.team != self.b.active && self.shown(u) && (0..u.kind.len()).any(|d| self.b.block_of(u.x, u.y + d) == blk)
            });
            // no visible enemy there: guns in the group may fire blind into it
            if enemy.is_none() && at.is_none() && self.blind_fire_ok(&group, blk) {
                return self.b.do_blind_fire(&self.p, &group, blk).unwrap_or_else(|e| e);
            }
            if let Some(k) = enemy {
                let t = self.b.units[k].id;
                let r = self.b.do_volley(&self.p, &group, t).unwrap_or_else(|e| e);
                // keep only members that can still act
                let alive: Vec<u32> = self.group().into_iter().filter(|id| self.b.idx(*id).map(|i| self.b.can_attack(&self.p, i) || self.b.travel_left(&self.p, i) > 0).unwrap_or(false)).collect();
                self.sel = alive.first().copied();
                self.multi = alive.into_iter().skip(1).collect();
                return r;
            }
            // ...or any empty square of a block without enemies = group march into that block
            if at.is_none() {
                return match self.b.do_group_move(&self.p, &group, blk) {
                    Ok(m) => m,
                    Err(e) => {
                        self.note(&e, true);
                        e
                    }
                };
            }
        }
        if at.is_none() || at.map(|j| self.b.units[j].team == self.b.active).unwrap_or(false) {
            self.multi.clear(); // a plain click starts a new single selection
        }
        if let Some(i) = self.sel.and_then(|id| self.b.idx(id)) {
            let id = self.b.units[i].id;
            if let Some(j) = at {
                if self.b.targets(&self.p, i).contains(&j) {
                    let t = self.b.units[j].id;
                    let r = self.b.do_attack(&self.p, id, t).unwrap_or_else(|e| e);
                    if self.b.idx(id).map(|i| !self.b.can_attack(&self.p, i) && self.b.travel_left(&self.p, i) == 0).unwrap_or(true) {
                        self.sel = None;
                    }
                    return r;
                }
            } else if self.b.reachable(&self.p, i).contains_key(&(x, y)) {
                return self.b.do_move(&self.p, id, x, y).unwrap_or_else(|e| e);
            } else if let Some(&(hx, hy)) = [(x, y - 1)].iter().find(|q| self.b.units[i].kind.len() == 2 && self.b.reachable(&self.p, i).contains_key(q)) {
                // clicking the rear square of a 2-long footprint destination
                return self.b.do_move(&self.p, id, hx, hy).unwrap_or_else(|e| e);
            } else if self.blind_fire_ok(&[id], self.b.block_of(x, y)) {
                // a gun fires at a block it cannot see into (or that looks empty)
                let r = self.b.do_blind_fire(&self.p, &[id], self.b.block_of(x, y)).unwrap_or_else(|e| e);
                self.sel = None;
                return r;
            }
        }
        match at {
            Some(j) => {
                self.sel = Some(self.b.units[j].id);
                format!("selected #{}", self.b.units[j].id)
            }
            None => {
                self.sel = None;
                "deselected".into()
            }
        }
    }

    // ---------------------------------------------------------------- sounds window
    fn toggle_sounds(&mut self) {
        match self.sounds_win.take() {
            Some(orig) => {
                // closing via the button = Cancel
                self.sfx.c = orig;
                if let Some((on, v)) = self.music_backup.take() {
                    self.music.cfg.enabled = on;
                    self.music.cfg.volume = v;
                }
            }
            None => {
                self.sounds_win = Some(self.sfx.c.clone());
                self.music_backup = Some((self.music.cfg.enabled, self.music.cfg.volume));
            }
        }
    }

    /// One audio category row: label, [On/Off], volume - bar + and percentage.
    fn audio_row(&mut self, x: f32, y: f32, label: &str, on: bool, vol: f32) -> (bool, f32) {
        let (mut on, mut vol) = (on, vol);
        draw_text(label, x, y + 22.0, 18.0, TEXT);
        if self.button(Rect::new(x + 130.0, y, 64.0, 32.0), if on { "On" } else { "Off" }, on) {
            on = !on;
        }
        draw_text("Volume", x + 206.0, y + 22.0, 16.0, DIM);
        if self.button(Rect::new(x + 266.0, y, 28.0, 32.0), "-", false) {
            vol = ((vol * 10.0).round() - 1.0).max(0.0) / 10.0;
        }
        let bar = Rect::new(x + 300.0, y + 10.0, 130.0, 12.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.07, 0.06, 0.05, 1.0));
        draw_rectangle(bar.x, bar.y, bar.w * vol, bar.h, if on { GOLD_BRAID } else { with_alpha(GOLD_BRAID, 0.35) });
        draw_rectangle_lines(bar.x, bar.y, bar.w, bar.h, 1.0, PANEL_EDGE);
        if let Some(c) = self.click {
            if Rect::new(bar.x, bar.y - 8.0, bar.w, bar.h + 16.0).contains(c) {
                self.click = None;
                vol = (((c.x - bar.x) / bar.w).clamp(0.0, 1.0) * 20.0).round() / 20.0;
            }
        }
        if self.button(Rect::new(x + 436.0, y, 28.0, 32.0), "+", false) {
            vol = ((vol * 10.0).round() + 1.0).min(10.0) / 10.0;
        }
        draw_text(&format!("{}%", (vol * 100.0).round()), x + 470.0, y + 22.0, 16.0, TEXT);
        (on, vol)
    }

    fn sounds_rect(&self) -> Rect {
        let a = self.map_area();
        let (w, h) = (640.0, shown_slots().len() as f32 * 30.0 + 218.0);
        Rect::new((a.x + (a.w - w) / 2.0).round(), ((a.h - h) / 2.0).round(), w, h)
    }

    fn draw_sounds_window(&mut self) {
        if self.sounds_win.is_none() {
            return;
        }
        let r = self.sounds_rect();
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.35));
        frame_box(r);
        draw_text("Battle sounds", r.x + 18.0, r.y + 30.0, 26.0, TEXT);
        draw_text("> plays a file, the circle picks it (Picked mode)", r.x + 200.0, r.y + 28.0, 15.0, DIM);
        let top = r.y + 48.0;
        for (row, i) in shown_slots().into_iter().enumerate() {
            let slot = sound::SLOTS[i];
            let y = top + row as f32 * 30.0;
            if row % 2 == 0 {
                draw_rectangle(r.x + 8.0, y - 2.0, r.w - 16.0, 30.0, Color::new(1.0, 1.0, 1.0, 0.03));
            }
            draw_text(&slot.replace('_', " "), r.x + 18.0, y + 21.0, 18.0, TEXT);
            for n in 0..sound::VARIANTS {
                let x = r.x + 190.0 + n as f32 * 108.0;
                let have = self.sfx.has(i, n);
                // radio
                let rr = Rect::new(x, y + 4.0, 24.0, 24.0);
                let picked = self.sfx.c.pick[i] == n;
                draw_circle_lines(x + 12.0, y + 16.0, 8.0, 1.5, if have { PANEL_EDGE } else { with_alpha(PANEL_EDGE, 0.3) });
                if picked {
                    draw_circle(x + 12.0, y + 16.0, 5.0, GOLD_BRAID);
                }
                if self.take_click(rr) && have {
                    self.sfx.c.pick[i] = n;
                }
                let label = if have { format!("> {}", n + 1) } else { format!("- {}", n + 1) };
                if self.button(Rect::new(x + 28.0, y + 2.0, 64.0, 28.0), &label, picked) && have {
                    self.sfx.audition(i, n);
                }
            }
        }
        let by = top + shown_slots().len() as f32 * 30.0 + 10.0;
        // two categories: sound effects and music, each with on/off and volume
        let (on, vol) = self.audio_row(r.x + 18.0, by, "Sound effects", self.sfx.c.enabled, self.sfx.c.volume);
        self.sfx.c.enabled = on;
        self.sfx.c.volume = vol;
        let rnd = self.sfx.c.random;
        if self.button(Rect::new(r.x + 540.0, by, 84.0, 32.0), if rnd { "Random" } else { "Picked" }, rnd) {
            self.sfx.c.random = !rnd;
        }
        let my = by + 42.0;
        let (mon, mvol) = self.audio_row(r.x + 18.0, my, "Music", self.music.cfg.enabled, self.music.cfg.volume);
        self.music.cfg.enabled = mon;
        self.music.cfg.volume = mvol;
        let by = my;
        let fy = by + 46.0;
        if self.button(Rect::new(r.x + r.w - 236.0, fy, 100.0, 34.0), "Save", true) {
            let ok = self.sfx.save_ini() & self.music.save_ini();
            self.sounds_win = None;
            self.music_backup = None;
            self.note(if ok { "Sound choices saved to battle_sounds.ini" } else { "Cannot write battle_sounds.ini" }, !ok);
        }
        if self.button(Rect::new(r.x + r.w - 124.0, fy, 100.0, 34.0), "Cancel", false) {
            self.toggle_sounds();
        }
        // the window is modal: swallow any other click
        self.click = None;
    }

    // ---------------------------------------------------------------- API
    /// `viewer`: with fog of war, list only the units that team can see.
    fn state_json(&self) -> String {
        let viewer = self.api_viewer.filter(|_| Battle::fog_on(&self.p) && self.screen != Screen::Setup);
        let b = &self.b;
        let units: Vec<String> = b
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| viewer.map(|v| b.sees(&self.p, v, u)).unwrap_or(true))
            .map(|(i, u)| {
                let (mx, off, def) = Battle::stats(&self.p, u.team, u.kind);
                let (lo, hi) = Battle::range(&self.p, u);
                format!(
                    "{{\"id\":{},\"team\":{},\"type\":\"{}\",\"hp\":{},\"max_hp\":{mx},\"off\":{off},\"def\":{def},\"x\":{},\"y\":{},\"len\":{},\"range\":[{lo},{hi}],\"moves_left\":{},\"attacks_left\":{},\"travel_left\":{},\"travel_max\":{},\"can_attack\":{}}}",
                    u.id,
                    u.team,
                    u.kind.name(),
                    u.hp,
                    u.x,
                    u.y,
                    u.kind.len(),
                    b.moves_left(&self.p, i),
                    b.attacks_left(&self.p, i),
                    b.travel_left(&self.p, i),
                    Battle::travel_max(&self.p, u.kind),
                    b.can_attack(&self.p, i)
                )
            })
            .collect();
        let w = b.winner.map(|w| w.to_string()).unwrap_or("null".into());
        let sel = self.sel.map(|w| w.to_string()).unwrap_or("null".into());
        let last = b.log.last().cloned().unwrap_or_default().replace('"', "'");
        let n_json = |n: &Option<String>| n.as_deref().map(|s| format!("\"{s}\"")).unwrap_or_else(|| "null".into());
        format!(
            "{{\"screen\":\"{}\",\"turn\":{},\"active\":{},\"pool\":[{},{}],\"powder\":[{},{}],\"win_reason\":\"{}\",\"winner\":{w},\"selected\":{sel},\"cols\":{},\"rows\":{},\"block_w\":{},\"block_h\":{},\"log_len\":{},\"auto\":{},\"nations\":[{},{}],\"last_log\":\"{last}\",\"last_sounds\":{},{},\"units\":[{}]}}",
            match self.screen { Screen::Setup => "setup", Screen::Deploy => "deploy", Screen::Battle => "battle" },
            b.turn,
            b.active,
            b.pool[0],
            b.pool[1],
            b.powder[0],
            b.powder[1],
            b.win_reason.replace('"', "'"),
            b.cols,
            b.rows,
            b.bw,
            b.bh,
            b.log.len(),
            self.auto_play,
            n_json(&self.nations[0]),
            n_json(&self.nations[1]),
            self.sfx.last_json(),
            self.reserve_fields(),
            units.join(",")
        )
    }

    /// Reserve info shared by /state and /reserve (JSON fields, no braces).
    fn reserve_fields(&self) -> String {
        let b = &self.b;
        let res: Vec<String> = b
            .reserve
            .iter()
            .map(|u| format!("{{\"id\":{},\"team\":{},\"type\":\"{}\",\"hp\":{},\"len\":{}}}", u.id, u.team, u.kind.name(), u.hp, u.kind.len()))
            .collect();
        let pick = self.pick.map(|w| w.to_string()).unwrap_or("null".into());
        format!(
            "\"deploying\":{},\"reserve\":[{}],\"auto_reinforce\":[{},{}],\"placed_turn\":[{},{}],\"picked\":{pick}",
            b.deploying,
            res.join(","),
            b.auto_reinforce[0],
            b.auto_reinforce[1],
            b.placed_turn[0],
            b.placed_turn[1]
        )
    }

    fn handle(&mut self, req: &api::Request, shots: &mut Vec<(String, std::sync::mpsc::Sender<String>)>, waits: &mut Vec<(u32, std::sync::mpsc::Sender<String>)>) -> Option<String> {
        let gi = |k: &str| req.f(k).map(|v| v as i32);
        // API client playing one side under fog: `viewer=<team>` hides what that team can't see
        self.api_viewer = gi("viewer").filter(|v| *v == 1 || *v == 2).map(|v| v as u8);
        let res = |r: Result<String, String>| match r {
            Ok(m) => format!("{{\"ok\":true,\"msg\":\"{m}\"}}"),
            Err(e) => format!("{{\"ok\":false,\"error\":\"{e}\"}}"),
        };
        let out = match req.path.as_str() {
            "/state" => self.state_json(),
            "/click" => {
                if let (Some(x), Some(y)) = (gi("gx"), gi("gy")) {
                    let m = self.click_square(x, y);
                    format!("{{\"ok\":true,\"msg\":\"{m}\"}}")
                } else if let (Some(x), Some(y)) = (req.f("x"), req.f("y")) {
                    self.click = Some(vec2(x, y));
                    "{\"ok\":true,\"msg\":\"queued screen click\"}".into()
                } else {
                    "{\"ok\":false}".into()
                }
            }
            "/grid_to_screen" => {
                let p = self.iso.center(gi("gx").unwrap_or(0), gi("gy").unwrap_or(0));
                format!("{{\"x\":{},\"y\":{}}}", p.x, p.y)
            }
            "/select" => {
                let id = gi("id").map(|v| v as u32).filter(|id| {
                    self.b.idx(*id).map(|j| !(self.b.units[j].team == self.b.active && self.b.travel_left(&self.p, j) == 0 && !self.b.can_attack(&self.p, j))).unwrap_or(false)
                });
                if gi("add") == Some(1) && self.sel.is_some() {
                    if let Some(id) = id {
                        if !self.multi.contains(&id) {
                            self.multi.push(id);
                        }
                    }
                } else {
                    self.sel = id;
                    self.multi.clear();
                }
                format!("{{\"ok\":{},\"group\":{:?}}}", self.sel.is_some(), self.group())
            }
            "/shift" => {
                self.api_add = gi("on") != Some(0);
                format!("{{\"ok\":true,\"shift\":{}}}", self.api_add)
            }
            "/volley" => {
                let ids: Vec<u32> = req.s("ids").unwrap_or("").split(',').filter_map(|s| s.trim().parse().ok()).collect();
                match gi("target") {
                    Some(t) => res(self.b.do_volley(&self.p, &ids, t as u32)),
                    None => res(Err("need ids=1,2,3&target=".into())),
                }
            }
            "/reachable" => {
                let i = gi("id").and_then(|id| self.b.idx(id as u32));
                let (r, t) = i.map(|i| (self.b.reachable(&self.p, i), self.b.targets(&self.p, i))).unwrap_or_default();
                let r: Vec<String> = r.iter().map(|((x, y), c)| format!("[{x},{y},{c}]")).collect();
                let t: Vec<String> = t.iter().map(|&j| self.b.units[j].id.to_string()).collect();
                format!("{{\"reach\":[{}],\"targets\":[{}]}}", r.join(","), t.join(","))
            }
            "/move" => match (gi("id"), gi("x"), gi("y")) {
                (Some(id), Some(x), Some(y)) if self.b.idx(id as u32).map(|i| self.b.units[i].team == self.b.active).unwrap_or(false) => res(self.b.do_move(&self.p, id as u32, x, y)),
                _ => res(Err("need id,x,y of an active-team unit".into())),
            },
            "/attack" => match (gi("id"), gi("target")) {
                (Some(id), Some(t)) => res(self.b.do_attack(&self.p, id as u32, t as u32)),
                _ => res(Err("need id,target".into())),
            },
            "/end_turn" => {
                self.end_turn();
                self.state_json()
            }
            "/ai_turn" => {
                self.b.ai_turn(&self.p);
                self.state_json()
            }
            "/deploy" => match (gi("id"), gi("x"), gi("y")) {
                (Some(id), Some(x), Some(y)) => res(self.b.deploy(&self.p, id as u32, x, y)),
                _ => res(Err("need id,x,y".into())),
            },
            "/undeploy" => match gi("id") {
                Some(id) => res(self.b.undeploy(id as u32)),
                None => res(Err("need id".into())),
            },
            "/auto_place" => {
                let teams: Vec<u8> = match gi("team") {
                    Some(t @ 1..=2) => vec![t as u8],
                    _ => vec![1, 2],
                };
                let mut r = Ok(String::new());
                for t in teams {
                    r = self.b.auto_place(&self.p, t);
                    if r.is_err() {
                        break;
                    }
                }
                self.pick = None;
                res(r)
            }
            "/reserve" => {
                // optional id=: also list that unit's valid placement squares
                let slots = gi("id").map(|id| {
                    let s: Vec<String> = self.b.deploy_slots(&self.p, id as u32).iter().map(|(x, y)| format!("[{x},{y}]")).collect();
                    format!(",\"slots\":[{}]", s.join(","))
                });
                format!("{{{}{}}}", self.reserve_fields(), slots.unwrap_or_default())
            }
            "/auto_reinforce" => match gi("team") {
                Some(t @ 1..=2) => {
                    let k = (t - 1) as usize;
                    self.b.auto_reinforce[k] = gi("on").map(|v| v != 0).unwrap_or(!self.b.auto_reinforce[k]);
                    format!("{{\"ok\":true,\"team\":{t},\"on\":{}}}", self.b.auto_reinforce[k])
                }
                _ => res(Err("need team=1|2&on=0|1".into())),
            },
            "/pick" => {
                self.pick = gi("id").map(|v| v as u32).filter(|id| self.b.any_unit(*id).is_some());
                format!("{{\"ok\":true,\"picked\":{}}}", self.pick.map(|w| w.to_string()).unwrap_or("null".into()))
            }
            "/begin_deploy" => {
                self.start_deploy();
                self.state_json()
            }
            "/start_battle" => match self.begin_fight() {
                Ok(_) => self.state_json(),
                Err(e) => res(Err(e)),
            },
            "/auto" => {
                if self.screen == Screen::Setup {
                    self.start_battle();
                }
                if self.screen == Screen::Deploy {
                    if let Err(e) = self.begin_fight() {
                        return Some(res(Err(e)));
                    }
                }
                self.b.auto_reinforce = [true, true];
                self.b.run_to_end(&self.p);
                self.sel = None;
                self.state_json()
            }
            "/reset" => {
                if !self.campaign_mode {
                    self.reset();
                }
                self.state_json()
            }
            "/setup" => {
                let mut bad = vec![];
                for (k, v) in &req.params {
                    if k == "start" || k == "deploy" {
                        continue;
                    }
                    let nation_slot = match k.as_str() {
                        "t1_nation" | "team1_nation" | "1_nation" => Some(0usize),
                        "t2_nation" | "team2_nation" | "2_nation" => Some(1usize),
                        _ => None,
                    };
                    if let Some(slot) = nation_slot {
                        let low = v.trim().to_lowercase();
                        self.nation_random[slot] = low == "random";
                        if low.is_empty() || low == "none" || low == "default" || low == "random" {
                            self.nations[slot] = None;
                        } else if let Some(n) = draw::Nation::from_key(&low) {
                            let canonical = match n {
                                draw::Nation::Spain => "spain",
                                draw::Nation::Portugal => "portugal",
                                draw::Nation::Britain => "britain",
                                draw::Nation::France => "france",
                                draw::Nation::Dutch => "dutch",
                                draw::Nation::DenmarkNorway => "denmark-norway",
                                draw::Nation::Sweden => "sweden",
                                draw::Nation::Prussia => "prussia",
                                draw::Nation::Russia => "russia",
                                draw::Nation::Natives => "natives",
                            };
                            self.nations[slot] = Some(canonical.to_string());
                        } else {
                            bad.push(k.clone());
                        }
                        continue;
                    }
                    let key = if Params::index(k).is_some() { k.clone() } else { format!("t{}", k) };
                    match v.parse::<f32>() {
                        Ok(v) if self.p.set(&key, v) => {
                            // an explicit AI script replaces the Setup screen's "Random"
                            if let Some(t) = key.strip_suffix("_ai_style").and_then(|s| s.strip_prefix('t')).and_then(|s| s.parse::<usize>().ok()) {
                                if (1..=2).contains(&t) {
                                    self.ai_random[t - 1] = false;
                                }
                            }
                        }
                        _ => bad.push(k.clone()),
                    }
                }
                self.sync_draw_nations();
                save_params(&self.p);
                self.sync_bufs();
                if req.s("start") != Some("0") {
                    if req.s("deploy") == Some("1") {
                        self.start_deploy();
                    } else {
                        self.start_battle();
                    }
                }
                if bad.is_empty() {
                    self.state_json()
                } else {
                    format!("{{\"ok\":false,\"unknown\":\"{}\"}}", bad.join(","))
                }
            }
            "/param" => {
                let k = req.s("key").unwrap_or("");
                match req.s("value").and_then(|v| v.parse::<f32>().ok()) {
                    Some(v) if self.p.set(k, v) => {
                        save_params(&self.p);
                        self.sync_bufs();
                        format!("{{\"ok\":true,\"{k}\":{v}}}")
                    }
                    None if Params::index(k).is_some() => format!("{{\"{k}\":{}}}", self.p.get(k)),
                    _ => "{\"ok\":false,\"error\":\"unknown key or bad value\"}".into(),
                }
            }
            "/edit" => {
                // type into the panel buffer without applying (tests Apply Values)
                match (req.s("key").and_then(Params::index), req.s("value")) {
                    (Some(i), Some(v)) => {
                        self.bufs[i] = v.to_string();
                        "{\"ok\":true}".into()
                    }
                    _ => "{\"ok\":false}".into(),
                }
            }
            "/apply" => format!("{{\"ok\":{}}}", self.apply_values()),
            "/sounds" => self.sfx.json(self.sounds_win.is_some()),
            "/sound_play" | "/sound_choose" => {
                let slot = req.s("slot").and_then(|s| sound::SLOTS.iter().position(|k| *k == s));
                let n = gi("n").filter(|n| (1..=sound::VARIANTS as i32).contains(n)).map(|n| n as usize - 1);
                match (slot, n) {
                    (Some(s), Some(n)) if self.sfx.has(s, n) => {
                        if req.path == "/sound_play" {
                            self.sfx.audition(s, n);
                        } else {
                            self.sfx.c.pick[s] = n;
                        }
                        format!("{{\"ok\":true,\"slot\":\"{}\",\"n\":{}}}", sound::SLOTS[s], n + 1)
                    }
                    _ => res(Err("need slot=<infantry_attack..artillery_die>&n=1..4 (file must be loaded)".into())),
                }
            }
            "/sound_set" => {
                if let Some(e) = gi("enabled") {
                    self.sfx.c.enabled = e != 0;
                }
                if let Some(v) = req.f("volume") {
                    self.sfx.c.volume = v.clamp(0.0, 1.0);
                }
                if let Some(r) = gi("random") {
                    self.sfx.c.random = r != 0;
                }
                self.sfx.json(self.sounds_win.is_some())
            }
            "/group_move" => {
                let ids: Vec<u32> = req.s("ids").unwrap_or("").split(',').filter_map(|s| s.trim().parse().ok()).collect();
                match (gi("bx"), gi("by")) {
                    (Some(bx), Some(by)) => match self.b.do_group_move(&self.p, &ids, (bx, by)) {
                        Ok(m) => format!("{{\"ok\":true,\"msg\":\"{}\"}}", m.replace('"', "'")),
                        Err(e) => format!("{{\"ok\":false,\"msg\":\"{}\"}}", e),
                    },
                    _ => "{\"ok\":false,\"msg\":\"need ids=1,2,3&bx=&by=\"}".into(),
                }
            }
            "/music" => self.music.json(),
            "/music_set" => {
                let m = &mut self.music.cfg;
                if let Some(n) = req.s("nation") {
                    m.nation = n.to_lowercase();
                }
                if let Some(v) = req.f("volume") {
                    m.volume = v.clamp(0.0, 1.0);
                }
                if let Some(e) = gi("enabled") {
                    m.enabled = e != 0;
                }
                if let Some(v) = req.f("nation_max") {
                    m.nation_max = v.max(0.0);
                }
                if let Some(v) = req.f("fade_out") {
                    m.fade_out = v.max(0.0);
                }
                if let Some(v) = req.f("cut_early") {
                    m.cut_early = v.max(0.0);
                }
                if gi("save") == Some(1) {
                    self.music.save_ini();
                }
                self.music.json()
            }
            "/music_skip" => {
                self.music_skip = true;
                "{\"ok\":true}".into()
            }
            "/sound_reload" => {
                self.want_sfx_reload = true;
                "{\"ok\":true,\"msg\":\"reloading on next frame\"}".into()
            }
            "/sound_save" => {
                let ok = self.sfx.save_ini();
                if ok {
                    self.sounds_win = None;
                }
                format!("{{\"ok\":{ok}}}")
            }
            "/sounds_window" => {
                let want = gi("open").map(|v| v != 0).unwrap_or(self.sounds_win.is_none());
                if want != self.sounds_win.is_some() {
                    self.toggle_sounds();
                }
                format!("{{\"ok\":true,\"window\":{}}}", self.sounds_win.is_some())
            }
            "/log" => {
                // battle log lines from index `from` (default: the last 30)
                let n = self.b.log.len();
                let from = gi("from").map(|v| (v.max(0) as usize).min(n)).unwrap_or(n.saturating_sub(30));
                let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
                let lines: Vec<String> = self.b.log[from..].iter().map(|l| format!("\"{}\"", esc(l))).collect();
                format!("{{\"from\":{from},\"len\":{n},\"lines\":[{}]}}", lines.join(","))
            }
            "/screenshot" => {
                shots.push((req.s("path").unwrap_or("battle.png").to_string(), req.reply.clone()));
                return None;
            }
            "/wait" => {
                waits.push((gi("frames").unwrap_or(1).max(1) as u32, req.reply.clone()));
                return None;
            }
            _ => "{\"error\":\"unknown endpoint\"}".into(),
        };
        Some(out)
    }
}

/// `--t1 <nation> --t2 <nation>` (keys: spain portugal britain france dutch natives).
fn team_nations_from_args() -> [Option<String>; 2] {
    let args: Vec<String> = std::env::args().collect();
    let get = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(|v| v.to_lowercase());
    [get("--t1"), get("--t2")]
}

fn diamond_glow(iso: &Iso, x: i32, y: i32, c: Color) {
    draw::diamond(iso, x, y, 0.04, with_alpha(c, 0.25));
    draw::diamond_outline(iso, x, y, 0.04, 2.0, with_alpha(c, 0.9));
}

fn parse_flat_json(txt: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let body = txt.trim().trim_start_matches('{').trim_end_matches('}');
    let mut items = vec![];
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    for ch in body.chars() {
        if esc {
            cur.push(ch);
            esc = false;
            continue;
        }
        if ch == '\\' && in_str {
            esc = true;
            continue;
        }
        if ch == '"' {
            in_str = !in_str;
            cur.push(ch);
            continue;
        }
        if ch == ',' && !in_str {
            items.push(std::mem::take(&mut cur));
            continue;
        }
        cur.push(ch);
    }
    if !cur.trim().is_empty() {
        items.push(cur);
    }
    for item in items {
        let Some((k, v)) = item.split_once(':') else { continue };
        let k = k.trim().trim_matches('"').trim().to_string();
        let v = v.trim().trim_matches('"').trim().to_string();
        if !k.is_empty() {
            out.push((k, v));
        }
    }
    out
}

fn window_conf() -> Conf {
    Conf { window_title: "The Age of Colonials - Battle".into(), window_width: 1500, window_height: 820, high_dpi: false, ..Default::default() }
}

/// Parameters go to battle_params.ini on desktop, localStorage in the browser.
fn save_params(p: &Params) {
    if !storage::write(sim::PARAMS_FILE, &p.to_text()) {
        eprintln!("cannot save {}", sim::PARAMS_FILE);
    }
}

/// Battle-scene wallpaper: the website's hero-poster.jpg, if one is found next to the build.
/// wasm: fetched relative to play/index.html (the site root holds it); desktop: cwd or website/.
async fn load_wallpaper() -> Option<Texture2D> {
    let paths: &[&str] = if cfg!(target_arch = "wasm32") {
        &["../hero-poster.jpg", "hero-poster.jpg"]
    } else {
        &["hero-poster.jpg", "website/hero-poster.jpg", "assets/hero-poster.jpg"]
    };
    for p in paths {
        if let Ok(bytes) = load_file(p).await {
            if let Ok(img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg) {
                let rgba = img.to_rgba8();
                let tex = Texture2D::from_rgba8(rgba.width() as u16, rgba.height() as u16, &rgba);
                tex.set_filter(FilterMode::Linear);
                return Some(tex);
            }
        }
    }
    None
}

#[macroquad::main(window_conf)]
async fn main() {
    // browser build: battle rolls and AI votes draw on crypto.getRandomValues (no RDRAND in wasm)
    #[cfg(target_arch = "wasm32")]
    sim::set_entropy_hook(storage::crypto_u64);
    if let Ok(font) = load_ttf_font_from_bytes(include_bytes!("../../../assets/fonts/PTSerif-Regular.ttf")) {
        set_default_font(font);
    }
    // BATTLE_API_PORT lets a second instance run its API elsewhere (default 7879)
    let port = std::env::var("BATTLE_API_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(7879);
    let rx = api::start(port);
    let sfx = sound::Sfx::load().await;
    let mut app = App::new(sfx);
    app.music.load_list().await;
    // campaign battle: --scenario <file> | --campaign [file] [--result <file> | --out <file>] skips the setup screen
    let args: Vec<String> = std::env::args().collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).filter(|v| !v.starts_with("--")).cloned();
    let has_flag = |flag: &str| args.iter().any(|a| a == flag);
    let res_arg = arg("--result").or_else(|| arg("--out"));
    if res_arg.is_some() || has_flag("--campaign") || has_flag("--scenario") {
        app.campaign_mode = true;
        app.result_path = res_arg;
    }
    if let Some(sc) = arg("--scenario").or_else(|| arg("--campaign")) {
        if let Err(e) = app.load_scenario(&sc) {
            app.note(e, true);
        }
    } else if app.campaign_mode {
        app.panel_open = false;
        app.start_battle();
    }
    let mut shots: Vec<(String, std::sync::mpsc::Sender<String>)> = vec![];
    let mut waits: Vec<(u32, std::sync::mpsc::Sender<String>)> = vec![];
    let mut api_click: Option<Vec2> = None;
    // None until the first frame, so the first screen (Setup, or Battle in campaign mode) starts its music
    let mut was_battle: Option<bool> = None;
    let wallpaper = load_wallpaper().await;
    loop {
        let time = get_time() as f32;
        while let Ok(req) = rx.try_recv() {
            if let Some(out) = app.handle(&req, &mut shots, &mut waits) {
                let _ = req.reply.send(out);
            }
            if let Some(c) = app.click.take() {
                api_click = Some(c);
            }
        }
        app.click = api_click.take();
        if is_mouse_button_pressed(MouseButton::Left) {
            app.click = Some(Vec2::from(mouse_position()));
        }
        if is_mouse_button_pressed(MouseButton::Right) || (is_key_pressed(KeyCode::Escape) && app.focus.is_none()) {
            app.sel = None;
            app.pick = None;
        }
        let focus_before = app.focus;
        app.keyboard();

        // AI / auto-battle pacing
        if app.screen == Screen::Battle && app.b.winner.is_none() && app.ai_on(app.b.active) {
            // capped: a long frame (a slow AI think) must not eat the next gap and fire a burst
            app.ai_timer -= get_frame_time().min(0.1);
            // the gap after an action is the longer of its delay parameter and the animations it
            // started (fire, melee, hurt, death), so every animation plays out before the next
            // action; auto-play keeps its fast pace
            if app.ai_timer <= 0.0 && (app.auto_play || app.anim_left(time) <= 0.0) {
                app.ai_timer = if app.auto_play { 0.04 } else { 0.25 };
                let p = app.p.clone();
                // AI-controlled sides always reinforce from their reserve
                let a = (app.b.active - 1) as usize;
                app.b.auto_reinforce[a] = true;
                let fired = |b: &Battle| b.units.iter().filter(|u| u.team == a as u8 + 1).map(|u| u.attacks).sum::<i32>();
                let before = fired(&app.b);
                let marched = |b: &Battle| b.units.iter().filter(|u| u.team == a as u8 + 1).map(|u| u.traveled as i64 + ((u.x as i64) << 20) + ((u.y as i64) << 40)).sum::<i64>();
                let moved_before = marched(&app.b);
                if !app.b.ai_step(&p) {
                    app.end_turn();
                } else if !app.auto_play {
                    // the next batch waits a fixed gap after this one starts; the animations
                    // never block it, so the previous batch keeps playing while the next begins
                    if fired(&app.b) > before {
                        app.ai_timer = p.get("ai_attack_delay_ms").max(0.0) / 1000.0;
                    } else if marched(&app.b) != moved_before {
                        app.ai_timer = p.get("ai_move_delay_ms").max(0.0) / 1000.0;
                    }
                }
            }
        }
        // human side with Auto reinforce on: the policy places (at most one unit per turn)
        if app.screen == Screen::Battle && app.b.winner.is_none() && !app.ai_on(app.b.active) && app.b.auto_reinforce[(app.b.active - 1) as usize] {
            let p = app.p.clone();
            app.b.ai_reinforce(&p);
        }
        // per-side perspective logs are kept only for the real battle, and only when logging is on
        app.b.record = !cfg!(target_arch = "wasm32") && app.p.i("battle_log") != 0;
        app.b.explain = app.b.record;
        if app.b.winner.is_some() {
            app.auto_play = false;
            app.save_battle_log("finished");
        }
        if app.want_sfx_reload {
            app.want_sfx_reload = false;
            app.sfx.reload().await;
            let n = app.sfx.errors.len();
            app.note(&if n == 0 { "Sounds reloaded".to_string() } else { format!("Sounds reloaded, {n} problem(s) - see the Sounds window") }, n > 0);
        }
        // battle sounds: diff against last frame (catches clicks, API calls and AI steps)
        if app.screen == Screen::Battle {
            app.sfx.observe(&app.b, sim::VolleySound::from_params(&app.p), app.p.get("volley_sound_gap_ms") / 1000.0);
        } else {
            app.sfx.rebase();
        }
        // music: during a battle the part 1 (nation) -> part 2 (war music) loop; on the Setup and
        // Deployment screens random war music only
        let in_battle = app.screen == Screen::Battle;
        if was_battle != Some(in_battle) {
            if in_battle {
                app.music.start_battle_for(app.nations[1].as_deref());
                app.reset_anims();
            } else {
                app.music.start_menu();
            }
        }
        was_battle = Some(in_battle);
        if app.music_skip {
            app.music_skip = false;
            app.music.stop();
        }
        if in_battle {
            app.track_anims(time);
        }
        app.music.update(get_frame_time()).await;

        clear_background(Color::new(0.16, 0.17, 0.14, 1.0));
        // vignette backdrop: darker toward the lower-right
        let (sw, sh) = (screen_width(), screen_height());
        draw_triangle(vec2(sw, 0.0), vec2(sw, sh), vec2(0.0, sh), Color::new(0.05, 0.06, 0.08, 0.25));
        // wallpaper on every screen (hero-poster.jpg when found), cover-fitted and dimmed so units stay readable
        if let Some(tex) = &wallpaper {
            let s = (sw / tex.width()).max(sh / tex.height());
            let (w, h) = (tex.width() * s, tex.height() * s);
            draw_texture_ex(tex, (sw - w) / 2.0, (sh - h) / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(w, h)), ..Default::default() });
            draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.05, 0.05, 0.04, 0.55));
        }

        // the Sounds and nation/AI-script picker windows are modal: widgets underneath don't get the click
        let modal_click = if app.sounds_win.is_some() || app.picker.is_some() { app.click.take() } else { None };
        if app.screen == Screen::Battle {
            app.draw_battle(time);
            app.draw_hud();
            if app.screen == Screen::Battle {
                app.draw_trays(time);
            }
        } else if app.screen == Screen::Deploy {
            app.draw_battle(time);
            app.draw_deploy_hud();
            if app.screen == Screen::Deploy {
                app.draw_trays(time);
            }
        } else {
            app.layout_iso();
            app.draw_setup();
        }
        app.draw_param_panel();
        if modal_click.is_some() {
            app.click = modal_click;
        }
        app.draw_sounds_window();
        app.draw_picker_window();
        // campaign battle: banner, and once decided write the outcome
        if app.campaign_mode {
            if let Some(t) = app.campaign_title.clone() {
                let ma = app.map_area();
                let tw = measure_text(&t, None, 20, 1.0).width;
                let cx = ma.x + ma.w / 2.0;
                draw_rectangle(cx - tw / 2.0 - 12.0, 68.0, tw + 24.0, 28.0, PANEL_BG);
                draw_rectangle_lines(cx - tw / 2.0 - 12.0, 68.0, tw + 24.0, 28.0, 1.0, PANEL_EDGE);
                draw_text(&t, cx - tw / 2.0, 88.0, 20.0, GOLD_BRAID);
            }
            if app.b.winner.is_some() {
                app.write_result();
            }
        }
        // a click that landed on no widget
        if let Some(c) = app.click.take() {
            if app.focus == focus_before && app.focus.is_some() {
                app.focus = None;
            }
            if app.screen != Screen::Setup && app.map_area().contains(c) {
                let (fx, fy) = app.iso.to_grid(c);
                let (x, y) = (fx.floor() as i32, fy.floor() as i32);
                if x >= 0 && y >= 0 && x < app.b.cols && y < app.b.rows {
                    if app.screen == Screen::Deploy {
                        app.click_deploy(x, y);
                    } else {
                        app.click_square(x, y);
                    }
                }
            }
        }

        if !shots.is_empty() {
            let img = get_screen_data();
            let (w, h) = (img.width as usize, img.height as usize);
            for (path, reply) in shots.drain(..) {
                eprintln!("screenshot -> {path:?}");
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| img.export_png(&path))).is_err() {
                    let _ = reply.send("{\"error\":\"cannot write png\"}".into());
                    continue;
                }
                let _ = reply.send(format!("{{\"saved\":\"{}\",\"w\":{w},\"h\":{h}}}", path.replace('\\', "/")));
            }
        }
        waits.retain_mut(|(n, reply)| {
            if *n <= 1 {
                let _ = reply.send("{\"ok\":true}".into());
                false
            } else {
                *n -= 1;
                true
            }
        });
        next_frame().await;
    }
}
