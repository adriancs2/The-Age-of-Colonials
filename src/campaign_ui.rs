//! Campaign map: the headless strategic engine (`age_of_colonials::engine`) wired to the UI.
//! Planning phase: select units/cities and give orders (move, found a city, build, train).
//! End Turn: the engine executes the days (all sides move at once) and the despatches show.
//! Control API on the same port as before (grid coordinates): /state, /tile?x=&y=,
//! /click?x=&y=[&button=right], /found, /build?kind=, /train?kind=&n=, /settler,
//! /end_turn, /close_report, /ascii, /screenshot?path=.

use crate::api::Request;
use crate::art::{self, TILE_H, TILE_W};
use crate::general::{draw_general, set_coat, Facing};
use crate::start_screen::coat;
use crate::terrain::{draw_feature, draw_ground, Neighbors, Terrain as UiTerrain};
use crate::ui::{draw_button, PANEL_BG, PANEL_EDGE, TEXT};
use age_of_colonials::engine::economy::{self as eco, BuildingKind, Stock, ALL_BUILDINGS, RESOURCE_KEYS};
use age_of_colonials::engine::{
    BuildAction, EngineParams, ExecStep, FigKind, GenUpgrade, Nation, Order, OrderKind, PendingBattle,
    Phase, RetreatAt, RouteKind, ScenarioCfg, Stance, TacticalResult, Terrain, Tile, TurnExec, TurnLength,
    World,
};
use macroquad::prelude::*;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;

mod dialogs;

/// The campaign save (one slot; the control API can name another path).
pub const SAVE_PATH: &str = "saves/campaign.sav";
/// Bumped when the save layout changes incompatibly.
const SAVE_VERSION: u32 = 1;

pub fn save_exists() -> bool {
    std::path::Path::new(SAVE_PATH).exists()
}

/// Everything needed to continue a campaign: the whole engine world plus the UI's own state.
#[derive(serde::Serialize, serde::Deserialize)]
struct SaveFile {
    version: u32,
    nation: Nation,
    rival: Nation,
    world: World,
    building_tiles: Vec<(usize, BuildingKind, Tile)>,
    turn_len: TurnLength,
    auto_persist: bool,
    train_level: u8,
    cam: (f32, f32, f32),
}

/// On-screen marching speed of battalions and settlers during Execution Phase (tiles per second).
const ANIM_SPEED: f32 = 5.5;

fn is_water(t: Terrain) -> bool {
    matches!(t, Terrain::DeepOcean | Terrain::CoastShallows)
}

/// Engine building kind -> the art module's kind (same names).
fn art_kind(k: BuildingKind) -> Option<crate::economy::BuildingKind> {
    crate::economy::BuildingKind::from_key(k.key())
}

const DIM: Color = Color::new(0.66, 0.62, 0.55, 1.0);
const BAD: Color = Color::new(0.88, 0.45, 0.35, 1.0);
const PLAYER: usize = 0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sel {
    None,
    Bat(u32),
    Settler(u32),
    City(usize),
}

fn ui_terrain(t: Terrain) -> UiTerrain {
    match t {
        Terrain::Grassland => UiTerrain::Grassland,
        Terrain::Hills => UiTerrain::Hills,
        Terrain::River => UiTerrain::River,
        Terrain::Forest => UiTerrain::Forest,
        Terrain::Mountain => UiTerrain::Mountain,
        Terrain::Desert => UiTerrain::Desert,
        Terrain::DeepOcean => UiTerrain::DeepOcean,
        Terrain::CoastShallows => UiTerrain::CoastShallows,
        Terrain::Tundra => UiTerrain::Tundra,
        Terrain::Arctic => UiTerrain::Arctic,
    }
}

struct Cam {
    offset: Vec2,
    zoom: f32,
}

impl Cam {
    fn to_screen(&self, g: Vec2) -> Vec2 {
        vec2((g.x - g.y) * TILE_W * 0.5, (g.x + g.y) * TILE_H * 0.5) * self.zoom + self.offset
    }
    fn to_grid(&self, s: Vec2) -> Vec2 {
        let w = (s - self.offset) / self.zoom;
        let (a, b) = (w.x / (TILE_W * 0.5), w.y / (TILE_H * 0.5));
        vec2((a + b) * 0.5, (b - a) * 0.5)
    }
    fn tile(&self, s: Vec2) -> Tile {
        let g = self.to_grid(s);
        (g.x.round() as i32, g.y.round() as i32)
    }
    fn centre_on(&mut self, t: Tile) {
        let c = self.to_screen(vec2(t.0 as f32, t.1 as f32)) - self.offset;
        self.offset = vec2(screen_width() * 0.45, screen_height() * 0.5) - c;
    }
}

struct Game {
    w: World,
    nation: Nation,
    rival: Nation,
    sel: Sel,
    cam: Cam,
    /// Despatches of the last executed turn (shown until closed).
    report: Option<Vec<String>>,
    report_scroll: usize,
    /// Active step-able Execution Phase when paused on a player battle.
    turn_exec: Option<TurnExec>,
    pending_battle: Option<PendingBattle>,
    /// Player's chosen turn length for End Turn.
    turn_len: TurnLength,
    /// Selected Fort training level (1..=max_train_level).
    train_level: u8,
    /// Active building placement mode: `(city_id, building_kind)` awaiting a tile click inside the city boundary.
    placing: Option<(usize, BuildingKind)>,
    /// Player-chosen tile locations for buildings: `(city_id, building_kind, tile)`.
    building_tiles: Vec<(usize, BuildingKind, Tile)>,
    /// Hover tooltip text (e.g., resource cost) rendered on top of the HUD.
    tooltip: Option<(Vec2, String)>,
    tooltip_col: Color,
    msg: String,
    msg_err: bool,
    click: Option<Vec2>,
    /// Drawn (animated) grid position of each battalion (player and visible enemy).
    disp: HashMap<u32, Vec2>,
    /// Drawn (animated) grid position of each settler (player and visible enemy).
    settler_disp: HashMap<u32, Vec2>,
    /// Re-run the auto-planner at the start of every planning phase.
    auto_persist: bool,
    /// World (and placed tiles) as they were just before the auto-plan: Cancel restores it.
    autoplan_undo: Option<(World, Vec<(usize, BuildingKind, Tile)>)>,
    /// What the last auto-plan did (shown until End Turn).
    autoplan_lines: Vec<String>,
    /// City Hall budget dialog: (city, selected row, details scroll).
    budget: Option<(usize, usize, f32)>,
    /// Army dialog: (city, battalion open in the editor).
    army: Option<(usize, Option<u32>)>,
    /// A tactical battle is being fought in the battle program: its result file.
    tactical: Option<String>,
    /// Set by the top-bar Menu button to return to the start screen.
    return_to_menu: bool,
    /// Last-drawn interactive widget rects for hover guards and control API inspection.
    ui_rects: HashMap<&'static str, Rect>,
}

impl Game {
    fn new(nation: Nation, rival: Nation) -> Game {
        let seed = 1765 + nation.idx() as u64;
        let cfg = ScenarioCfg { nations: [nation, rival], ai: [false, true], settler_start: true, ..Default::default() };
        let mut w = World::scenario(seed, EngineParams::load(), &cfg);
        w.sides[PLAYER].name = nation.name().into();
        w.sides[1].name = rival.name().into();
        w.pause_on_battle_for = Some(PLAYER);
        let mut cam = Cam { offset: Vec2::ZERO, zoom: 0.62 };
        let start = w.settlers.iter().find(|s| s.side == PLAYER).map(|s| s.tile).unwrap_or((4, 14));
        cam.centre_on(start);
        let sel = w.settlers.iter().find(|s| s.side == PLAYER).map(|s| Sel::Settler(s.id)).unwrap_or(Sel::None);
        Game {
            w,
            nation,
            rival,
            sel,
            cam,
            report: None,
            report_scroll: 0,
            turn_exec: None,
            pending_battle: None,
            turn_len: TurnLength::Auto,
            train_level: 1,
            placing: None,
            building_tiles: vec![],
            tooltip: None,
            tooltip_col: TEXT,
            msg: "Choose a site for your first city: move the Settler, then Found city.".into(),
            msg_err: false,
            click: None,
            disp: HashMap::new(),
            settler_disp: HashMap::new(),
            auto_persist: false,
            autoplan_undo: None,
            autoplan_lines: vec![],
            budget: None,
            army: None,
            tactical: None,
            return_to_menu: false,
            ui_rects: HashMap::new(),
        }
    }

    /// Save the campaign (planning phase only: a turn in progress is not saved half-way).
    fn save_game(&mut self, path: &str) -> Result<String, String> {
        if !self.planning() || self.turn_exec.is_some() {
            return Err("Save during the planning phase (finish the turn first).".into());
        }
        let f = SaveFile {
            version: SAVE_VERSION,
            nation: self.nation,
            rival: self.rival,
            world: self.w.clone(),
            building_tiles: self.building_tiles.clone(),
            turn_len: self.turn_len,
            auto_persist: self.auto_persist,
            train_level: self.train_level,
            cam: (self.cam.offset.x, self.cam.offset.y, self.cam.zoom),
        };
        let bytes = bincode::serialize(&f).map_err(|e| format!("save failed: {e}"))?;
        if let Some(dir) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("save failed: {e}"))?;
        }
        // write then rename, so a crash never leaves a half-written save
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| format!("save failed: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("save failed: {e}"))?;
        let m = format!("Saved: turn {}, day {} ({} KB) -> {path}", self.w.turn, self.w.day, bytes.len() / 1024);
        self.note(m.clone(), false);
        Ok(m)
    }

    /// Read a save into a fresh game state.
    fn from_save(path: &str) -> Result<Game, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        let f: SaveFile = bincode::deserialize(&bytes).map_err(|_| "the save is from an older or newer version of the game and cannot be read".to_string())?;
        if f.version != SAVE_VERSION {
            return Err(format!("save version {} is not supported (this build reads {SAVE_VERSION})", f.version));
        }
        let mut g = Game::new(f.nation, f.rival);
        g.w = f.world;
        g.rival = f.rival;
        g.building_tiles = f.building_tiles;
        g.turn_len = f.turn_len;
        g.auto_persist = f.auto_persist;
        g.train_level = f.train_level;
        g.cam.offset = vec2(f.cam.0, f.cam.1);
        g.cam.zoom = f.cam.2;
        g.select(g.w.cities.iter().find(|c| c.side == PLAYER).map(|c| Sel::City(c.id)).unwrap_or(Sel::None));
        g.note(format!("Loaded: turn {}, day {}.", g.w.turn, g.w.day), false);
        Ok(g)
    }

    fn load_game(&mut self, path: &str) -> Result<String, String> {
        match Game::from_save(path) {
            Ok(g) => {
                *self = g;
                set_coat(Some(coat(self.nation)));
                Ok(self.msg.clone())
            }
            Err(e) => {
                self.note(e.clone(), true);
                Err(e)
            }
        }
    }

    /// Fill this planning phase with the auto-planner (builds, upgrades, gunpowder, Fort
    /// training, trade, settlers). Re-running it starts again from the pre-auto-plan state.
    fn auto_plan(&mut self) -> String {
        if !self.planning() {
            return "not in planning".into();
        }
        self.placing = None;
        if let Some((w, bt)) = self.autoplan_undo.take() {
            self.w = w;
            self.building_tiles = bt;
        }
        self.autoplan_undo = Some((self.w.clone(), self.building_tiles.clone()));
        self.autoplan_lines = age_of_colonials::engine::ai::auto_plan_player(&mut self.w, PLAYER);
        self.fix_selection();
        self.note("Auto-plan ready: review it, Undo single builds or Cancel auto-plan, then End Turn.", false);
        "auto-planned".into()
    }

    /// Throw the whole auto-plan away (everything it ordered, not just builds).
    fn cancel_auto_plan(&mut self) -> String {
        self.placing = None;
        match self.autoplan_undo.take() {
            Some((w, bt)) if self.planning() => {
                self.w = w;
                self.building_tiles = bt;
                self.autoplan_lines.clear();
                self.fix_selection();
                self.note(if self.auto_persist { "Auto-plan cancelled for this turn (Auto-persist plans again next turn)." } else { "Auto-plan cancelled." }, false);
                "cancelled".into()
            }
            other => {
                self.autoplan_undo = other;
                "nothing to cancel".into()
            }
        }
    }

    /// Auto-persist on: plan right away (if not already auto-planned this turn), and every turn after.
    fn set_persist(&mut self, on: bool) {
        self.auto_persist = on;
        if on && self.autoplan_undo.is_none() {
            self.auto_plan();
        } else {
            self.note(if on { "Auto-persist on: every turn is auto-planned." } else { "Auto-persist off." }, false);
        }
    }

    /// Change the active selection and clear any pending building placement mode.
    fn select(&mut self, s: Sel) {
        self.sel = s;
        self.placing = None;
    }

    fn fix_selection(&mut self) {
        self.placing = None;
        self.sel = match self.sel {
            Sel::Bat(id) if self.w.bat(id).is_none() => Sel::None,
            Sel::Settler(id) if self.w.settler(id).is_none() => Sel::None,
            s => s,
        };
    }

    /// Remaining route a battalion will follow from its current tile.
    fn planned_path(&self, id: u32) -> Vec<Tile> {
        let Some(b) = self.w.bat(id) else { return vec![] };
        if !b.route.is_empty() {
            return b.route.clone();
        }
        match &b.order.kind {
            OrderKind::Move { path } | OrderKind::MoveAndHold { path, .. } => {
                if path.first().is_some_and(|&n| (n.0 - b.tile.0).abs().max((n.1 - b.tile.1).abs()) == 1) {
                    path.clone()
                } else if let Some(idx) = path.iter().position(|&t| t == b.tile) {
                    path[idx + 1..].to_vec()
                } else if let Some(&goal) = path.last().filter(|&&g| g != b.tile) {
                    self.w.map.find_path(b.tile, goal, &|_| 0.0).unwrap_or_default()
                } else {
                    vec![]
                }
            }
            OrderKind::Garrison { city } => match self.w.cities.get(*city) {
                Some(c) if c.tile != b.tile => self.w.map.find_path(b.tile, c.tile, &|_| 0.0).unwrap_or_default(),
                _ => vec![],
            },
            OrderKind::Retreat { to } if *to != b.tile => {
                self.w.map.find_path(b.tile, *to, &|_| 0.0).unwrap_or_default()
            }
            _ => vec![],
        }
    }

    fn sync_disp(&mut self) {
        self.disp = self
            .w
            .battalions
            .iter()
            .map(|b| (b.id, vec2(b.tile.0 as f32, b.tile.1 as f32)))
            .collect();
        self.settler_disp = self
            .w
            .settlers
            .iter()
            .map(|s| (s.id, vec2(s.tile.0 as f32, s.tile.1 as f32)))
            .collect();
    }

    fn sync_disp_missing(&mut self) {
        self.disp.retain(|id, _| self.w.battalions.iter().any(|b| b.id == *id));
        for b in &self.w.battalions {
            self.disp.entry(b.id).or_insert_with(|| vec2(b.tile.0 as f32, b.tile.1 as f32));
        }
        self.settler_disp.retain(|id, _| self.w.settlers.iter().any(|s| s.id == *id));
        for s in &self.w.settlers {
            self.settler_disp.entry(s.id).or_insert_with(|| vec2(s.tile.0 as f32, s.tile.1 as f32));
        }
    }

    fn anim_busy(&self) -> bool {
        let bat_busy = self.w.battalions.iter().any(|b| {
            self.disp
                .get(&b.id)
                .is_some_and(|&p| p.distance(vec2(b.tile.0 as f32, b.tile.1 as f32)) > 0.01)
        });
        if bat_busy {
            return true;
        }
        self.w.settlers.iter().any(|s| {
            self.settler_disp
                .get(&s.id)
                .is_some_and(|&p| p.distance(vec2(s.tile.0 as f32, s.tile.1 as f32)) > 0.01)
        })
    }

    fn step_towards(pos: Vec2, goal: Vec2, step: f32) -> Vec2 {
        let d = goal - pos;
        let l = d.length();
        if l <= step || l <= 0.001 {
            goal
        } else {
            pos + d / l * step
        }
    }

    /// Smoothly interpolate every battalion and settler (both nations) toward its current engine tile.
    fn update_anim(&mut self, dt: f32) {
        self.sync_disp_missing();
        let step = ANIM_SPEED * dt;
        for b in &self.w.battalions {
            let goal = vec2(b.tile.0 as f32, b.tile.1 as f32);
            if let Some(pos) = self.disp.get_mut(&b.id) {
                *pos = Self::step_towards(*pos, goal, step);
            }
        }
        for s in &self.w.settlers {
            let goal = vec2(s.tile.0 as f32, s.tile.1 as f32);
            if let Some(pos) = self.settler_disp.get_mut(&s.id) {
                *pos = Self::step_towards(*pos, goal, step);
            }
        }
    }

    fn coastal(&self, t: Tile) -> bool {
        [(1, 0), (0, 1), (-1, 0), (0, -1)].iter().any(|d| {
            let n = (t.0 + d.0, t.1 + d.1);
            self.w.map.inside(n) && is_water(self.w.map.at(n))
        })
    }

    fn water_dir(&self, t: Tile) -> (i32, i32) {
        for d in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let n = (t.0 + d.0, t.1 + d.1);
            if self.w.map.inside(n) && is_water(self.w.map.at(n)) {
                return d;
            }
        }
        (1, 0)
    }

    /// Where every building of every city stands: tile -> (kind, level, still planned).
    /// Player-placed tiles first, then free land tiles inside the boundary.
    fn building_layout(&self) -> HashMap<Tile, (BuildingKind, u8, bool)> {
        let w = &self.w;
        let mut out = HashMap::new();
        for city in &w.cities {
            let c = city.id;
            let (center, r) = (city.tile, w.city_radius(c));
            let mut fallback: Vec<Tile> = vec![];
            for dist in 1..=r {
                for dy in -dist..=dist {
                    for dx in -dist..=dist {
                        let t = (center.0 + dx, center.1 + dy);
                        if dx.abs().max(dy.abs()) == dist && w.map.inside(t) && !is_water(w.map.at(t)) {
                            fallback.push(t);
                        }
                    }
                }
            }
            let mut chosen: Vec<(BuildingKind, Tile)> = self.building_tiles.iter().filter(|(cid, _, _)| *cid == c).map(|(_, k, t)| (*k, *t)).collect();
            let mut used: Vec<Tile> = chosen.iter().map(|(_, t)| *t).collect();
            let mut take = |kind: BuildingKind| -> Option<Tile> {
                if let Some(i) = chosen.iter().position(|(k, _)| *k == kind) {
                    return Some(chosen.remove(i).1);
                }
                let free = |t: &&Tile| !used.contains(t);
                let t = if kind == BuildingKind::Port { fallback.iter().filter(free).find(|t| self.coastal(**t)) } else { None }
                    .or_else(|| fallback.iter().find(free))
                    .copied()?;
                used.push(t);
                Some(t)
            };
            let mut items: Vec<(BuildingKind, u8, bool)> = city.econ.buildings.iter().filter(|(k, _)| *k != BuildingKind::CityHall).map(|&(k, l)| (k, l, false)).collect();
            for pb in w.builds.iter().filter(|b| b.city == c) {
                if let BuildAction::Build(k) = pb.action {
                    if k != BuildingKind::CityHall {
                        items.push((k, 1, true));
                    }
                }
            }
            for (k, l, pending) in items {
                if let Some(t) = take(k) {
                    out.insert(t, (k, l, pending));
                }
            }
        }
        out
    }

    /// Can building `k` of city `c` go on tile `t`?
    fn placement_ok(&self, c: usize, k: BuildingKind, t: Tile, layout: &HashMap<Tile, (BuildingKind, u8, bool)>) -> Result<(), String> {
        let center = self.w.cities[c].tile;
        let r = self.w.city_radius(c);
        if !self.w.map.inside(t) || (t.0 - center.0).abs() > r || (t.1 - center.1).abs() > r {
            return Err("Pick a tile inside the city boundary (or Right-click to cancel).".into());
        }
        if self.w.cities.iter().any(|ci| ci.tile == t) {
            return Err("Choose a tile around the City Hall, not on the City Hall itself.".into());
        }
        if is_water(self.w.map.at(t)) {
            return Err("Buildings need dry land.".into());
        }
        if layout.contains_key(&t) {
            return Err("That tile already has a building.".into());
        }
        if k == BuildingKind::Port && !self.coastal(t) {
            return Err("A Port must stand next to the water.".into());
        }
        Ok(())
    }

    fn note(&mut self, m: impl Into<String>, err: bool) {
        self.msg = m.into();
        self.msg_err = err;
    }

    fn nation_of(&self, side: usize) -> Nation {
        self.w.sides.get(side).map(|s| s.nation).unwrap_or(Nation::Spain)
    }

    /// Take a pending click inside `r` (buttons eat the click so the map doesn't see it).
    fn take(&mut self, r: Rect) -> bool {
        match self.click {
            Some(c) if r.contains(c) => {
                self.click = None;
                true
            }
            _ => false,
        }
    }

    fn button(&mut self, r: Rect, label: &str) -> bool {
        draw_button(r, label, r.contains(Vec2::from(mouse_position())));
        self.take(r)
    }

    fn planning(&self) -> bool {
        self.w.phase == Phase::Planning
            && self.report.is_none()
            && self.pending_battle.is_none()
            && self.w.metrics.winner.is_none()
    }

    // ------------------------------------------------------------- orders

    fn click_tile(&mut self, t: Tile, right: bool) -> String {
        if right {
            if self.placing.is_some() {
                self.placing = None;
                self.note("Building placement cancelled.", false);
                return "placement cancelled".into();
            }
            self.sel = Sel::None;
            return "deselected".into();
        }
        if !self.planning() {
            return "not in planning".into();
        }
        // If placing a building, clicking a tile inside the city's boundary places it there
        if let Some((c, k)) = self.placing {
            let layout = self.building_layout();
            if let Err(e) = self.placement_ok(c, k, t, &layout) {
                self.note(e.clone(), true);
                return e;
            }
            self.placing = None;
            let res = self.plan_building(c, k);
            if res == "planned" {
                self.building_tiles.push((c, k, t));
            }
            return res;
        }
        let w = &self.w;
        // own unit (not hidden inside a friendly city) or city on the tile -> select
        let own_city_here = w.cities.iter().any(|c| c.side == PLAYER && c.tile == t);
        if !own_city_here {
            if let Some(b) = w.battalions.iter().find(|b| b.side == PLAYER && b.tile == t) {
                let bname = b.name.clone();
                self.select(Sel::Bat(b.id));
                return format!("selected {bname}");
            }
        }
        if let Some(s) = w.settlers.iter().find(|s| s.side == PLAYER && s.tile == t) {
            self.select(Sel::Settler(s.id));
            return "selected settler".into();
        }
        if let Some(c) = w.cities.iter().find(|c| c.side == PLAYER && c.tile == t) {
            let cid = c.id;
            let cname = c.name.clone();
            if let Sel::Bat(id) = self.sel {
                let (stance, retreat) = w.bat(id).map(|b| (b.order.stance, b.order.retreat)).unwrap_or((Stance::Engage, RetreatAt::Moderate));
                let ord = Order::new(OrderKind::Garrison { city: cid }, stance, retreat);
                return match self.w.set_order(id, ord) {
                    Ok(()) => {
                        self.note(format!("Ordered to move into {cname} (garrison)."), false);
                        format!("garrison {cname}")
                    }
                    Err(e) => {
                        self.note(e.clone(), true);
                        e
                    }
                };
            }
            self.select(Sel::City(cid));
            return format!("selected {cname}");
        }
        if !w.map.inside(t) {
            return "outside the map".into();
        }
        // otherwise: order the selected unit there
        match self.sel {
            Sel::Bat(id) => {
                let Some(b) = w.bat(id) else { return "no unit".into() };
                let (from, mut stance, retreat) = (b.tile, b.order.stance, b.order.retreat);
                let enemy_city = w.cities.iter().find(|c| c.side != PLAYER && c.tile == t).map(|c| c.name.clone());
                if enemy_city.is_some() {
                    stance = Stance::Engage;
                }
                match w.map.find_path(from, t, &|_| 0.0) {
                    Some(path) => {
                        let dist = path.len() as u32;
                        let max_r = self.w.battalion_max_travel_range(id).max(1);
                        let turns = (dist + max_r - 1) / max_r;
                        let order = Order::new(OrderKind::Move { path }, stance, retreat);
                        match self.w.set_order(id, order) {
                            Ok(()) => {
                                if let Some(cn) = enemy_city {
                                    if turns > 1 {
                                        self.note(format!("Attack ordered on {cn} ({dist} tiles, ~{turns} turns; executes at End Turn)."), false);
                                    } else {
                                        self.note(format!("Attack ordered on {cn}! (Engage stance set; executes at End Turn)"), false);
                                    }
                                    format!("attack {cn} planned")
                                } else {
                                    if turns > 1 {
                                        self.note(format!("March ordered ({dist} tiles, ~{turns} turns; executes at End Turn)."), false);
                                    } else {
                                        self.note("March ordered (executes at End Turn).", false);
                                    }
                                    "march planned".into()
                                }
                            }
                            Err(e) => {
                                self.note(e.clone(), true);
                                e
                            }
                        }
                    }
                    None => {
                        self.note("No land route there.", true);
                        "no route".into()
                    }
                }
            }
            Sel::Settler(id) => match self.w.order_settler(id, t, false) {
                Ok(()) => {
                    self.note("Settler will travel there at End Turn. Press Found city when it arrives.", false);
                    "settler move planned".into()
                }
                Err(e) => {
                    self.note(e.clone(), true);
                    e
                }
            },
            _ => {
                self.sel = Sel::None;
                "nothing selected".into()
            }
        }
    }

    fn found_city(&mut self) -> String {
        let Sel::Settler(id) = self.sel else { return "select a settler".into() };
        let n = self.w.cities.iter().filter(|c| c.side == PLAYER).count();
        let name = city_name(self.nation, n);
        match self.w.found_city(id, Some(name.clone())) {
            Ok(c) => {
                self.select(Sel::City(c));
                self.note(format!("{name} founded. Plan buildings in the city panel, then End Turn."), false);
                format!("founded {name}")
            }
            Err(e) => {
                self.note(e.clone(), true);
                e
            }
        }
    }

    fn plan_building(&mut self, c: usize, k: BuildingKind) -> String {
        let econ = &self.w.cities[c].econ;
        let action = if k == BuildingKind::CityHall {
            BuildAction::CityHall
        } else {
            // upgrade the lowest one if allowed, else build a new one
            let low = econ.buildings.iter().enumerate().filter(|(_, b)| b.0 == k && eco::can_upgrade(k, b.1, econ.ch)).min_by_key(|(_, b)| b.1).map(|(i, _)| i);
            match low {
                Some(i) if is_key_down(KeyCode::LeftShift) => BuildAction::Upgrade(i),
                _ => BuildAction::Build(k),
            }
        };
        match self.w.plan_build(PLAYER, c, action) {
            Ok(_) => {
                self.note(format!("{} planned: cost reserved, built at End Turn.", k.key()), false);
                "planned".into()
            }
            Err(e) => {
                self.note(e.clone(), true);
                e
            }
        }
    }

    fn end_turn(&mut self) -> String {
        if !self.planning() {
            return "not in planning".into();
        }
        self.placing = None;
        self.autoplan_undo = None;
        self.autoplan_lines.clear();
        self.sync_disp();
        let mut exec = self.w.begin_turn(self.turn_len);
        let step = self.w.step_execution_frame(&mut exec);
        match step {
            ExecStep::EconomyDone => {
                self.turn_exec = Some(exec);
                self.sync_disp_missing();
                self.note("Execution: economy & consumption done - marching...", false);
                "executing".into()
            }
            ExecStep::Moved { .. } => {
                self.turn_exec = Some(exec);
                self.sync_disp_missing();
                "executing".into()
            }
            ExecStep::Paused(pb) => {
                self.turn_exec = Some(exec);
                self.on_exec_paused(pb)
            }
            ExecStep::Finished(t) => self.on_exec_finished(t),
        }
    }

    fn on_exec_paused(&mut self, pb: PendingBattle) -> String {
        self.sync_disp();
        self.cam.centre_on(pb.tile);
        self.pending_battle = Some(pb);
        self.note("Battle triggered! Choose how to proceed.", false);
        "battle paused".into()
    }

    fn on_exec_finished(&mut self, t: age_of_colonials::engine::TurnSummary) -> String {
        self.turn_exec = None;
        self.sync_disp();
        let lines: Vec<String> = self.w.log[t.reports.clone()]
            .iter()
            .filter(|r| r.side.is_none() || r.side == Some(PLAYER))
            .map(|r| format!("Day {}: {}", r.day, r.text))
            .collect();
        let mut out = vec![format!("Turn {} - {} days ({} battles)", t.turn, t.days, t.battles)];
        out.extend(lines);
        if let Some(wn) = self.w.metrics.winner {
            out.push(if wn == PLAYER {
                "VICTORY: the rival has no cities or settlers left.".into()
            } else {
                "DEFEAT: you have no cities or settlers left.".into()
            });
        }
        let n = out.len();
        self.report_scroll = 0;
        self.report = Some(out);
        self.note(format!("Turn {} complete - review Despatches.", t.turn), false);
        // a selected unit may have died
        self.sel = match self.sel {
            Sel::Bat(id) if self.w.bat(id).is_none() => Sel::None,
            Sel::Settler(id) if self.w.settler(id).is_none() => Sel::None,
            s => s,
        };
        format!("turn done, {n} despatch lines")
    }

    /// Advance the Execution Phase by one simultaneous 1-tile round (called once current animations settle).
    fn step_execution(&mut self) -> String {
        let Some(mut exec) = self.turn_exec.take() else {
            return "not executing".into();
        };
        let step = self.w.step_execution_frame(&mut exec);
        match step {
            ExecStep::EconomyDone => {
                self.turn_exec = Some(exec);
                self.sync_disp_missing();
                "executing".into()
            }
            ExecStep::Moved { any_moved: true } => {
                self.turn_exec = Some(exec);
                self.sync_disp_missing();
                "moved".into()
            }
            ExecStep::Moved { any_moved: false } => {
                let step2 = self.w.step_execution_frame(&mut exec);
                match step2 {
                    ExecStep::Paused(pb) => {
                        self.turn_exec = Some(exec);
                        self.on_exec_paused(pb)
                    }
                    ExecStep::Finished(t) => self.on_exec_finished(t),
                    _ => {
                        self.turn_exec = Some(exec);
                        "executing".into()
                    }
                }
            }
            ExecStep::Paused(pb) => {
                self.turn_exec = Some(exec);
                self.on_exec_paused(pb)
            }
            ExecStep::Finished(t) => self.on_exec_finished(t),
        }
    }

    /// Fast-forward the remaining Execution Phase animation until a battle pauses or the turn finishes.
    fn skip_execution(&mut self) -> String {
        let Some(mut exec) = self.turn_exec.take() else {
            return "not executing".into();
        };
        self.sync_disp();
        loop {
            match self.w.step_execution_frame(&mut exec) {
                ExecStep::EconomyDone | ExecStep::Moved { .. } => continue,
                ExecStep::Paused(pb) => {
                    self.turn_exec = Some(exec);
                    return self.on_exec_paused(pb);
                }
                ExecStep::Finished(t) => return self.on_exec_finished(t),
            }
        }
    }

    fn resolve_battle(&mut self, retreat_override: Option<RetreatAt>, withdraw: bool) {
        if let Some(mut exec) = self.turn_exec.take() {
            self.w.resolve_pending_battle(&mut exec, PLAYER, retreat_override, withdraw);
            self.pending_battle = None;
            self.turn_exec = Some(exec);
            self.sync_disp_missing();
            self.note("Battle resolved - continuing march...", false);
        }
    }

    /// Campaign battle -> battle scene. Writes a scenario from the battalions in the paused
    /// battle (soldiers per arm, best level, leadership, gunpowder) and starts the battle program
    /// straight into the fight (no setup screen). The player commands team 1, the AI the enemy.
    /// The outcome comes back through the result file (see `poll_tactical`).
    fn launch_tactical_battle(&mut self, pb: &PendingBattle) {
        let w = &self.w;
        let enemy = if pb.att_side == PLAYER { pb.def_side } else { pb.att_side };
        let side_setup = |side: usize| -> ([usize; 3], u8, f32, u8) {
            let bats: Vec<_> = pb.members.iter().filter_map(|id| w.bat(*id)).filter(|b| b.side == side).collect();
            let mut n = [0usize; 3];
            let mut lvl = 1u8;
            for b in &bats {
                n[0] += b.count(FigKind::Infantry) as usize;
                n[1] += b.count(FigKind::Cavalry) as usize;
                n[2] += b.count(FigKind::Artillery) as usize;
                lvl = lvl.max(b.figures.iter().filter(|f| f.kind != FigKind::General).map(|f| f.level).max().unwrap_or(1));
            }
            // leadership: the best general (+ nation bonus) and a little per extra battalion
            let best = bats.iter().map(|b| b.general.leadership(&w.p) + w.mods(b.side).lead_bonus).fold(0.0f32, f32::max);
            let lead = (best + w.p.battle_leadership_per_extra * (bats.len() as f32 - 1.0).max(0.0)).round().max(1.0);
            // gunpowder: the side's best Powder Mill (level 1 without one)
            let gp = w.cities.iter().filter(|c| c.side == side).map(|c| c.building_level(BuildingKind::PowderMill)).max().unwrap_or(0).clamp(1, 4);
            (n, lvl.clamp(1, 4), lead, gp)
        };
        let (pn, plv, plead, pgp) = side_setup(PLAYER);
        let (en, elv, elead, egp) = side_setup(enemy);
        let role = if pb.att_side == PLAYER { "attacks" } else { "is attacked by" };
        let place = w.cities.iter().find(|c| c.tile == pb.tile).map(|c| format!(" at {}", c.name)).unwrap_or(format!(" at ({},{})", pb.tile.0, pb.tile.1));
        let title = format!("{} {role} {}{place} - day {}", self.nation.name(), self.rival.name(), w.day);
        let scen = format!(
            "# written by the campaign for one battle\ntitle = {title}\nt1_nation = {}\nt2_nation = {}\n\
             t1_infantry = {}\nt1_cavalry = {}\nt1_artillery = {}\nt1_level = {plv}\nt1_gunpowder = {pgp}\nt1_leadership = {plead}\nt1_ai = 0\n\
             t2_infantry = {}\nt2_cavalry = {}\nt2_artillery = {}\nt2_level = {elv}\nt2_gunpowder = {egp}\nt2_leadership = {elead}\nt2_ai = 1\n",
            self.nation.key(),
            self.nation_of(enemy).key(),
            pn[0], pn[1], pn[2], en[0], en[1], en[2]
        );
        let dir = std::path::Path::new("battles");
        let _ = std::fs::create_dir_all(dir);
        let (scen_path, res_path) = (dir.join("scenario.ini"), dir.join("result.ini"));
        let _ = std::fs::remove_file(&res_path);
        if let Err(e) = std::fs::write(&scen_path, scen) {
            self.note(format!("Cannot write the battle scenario: {e}"), true);
            return;
        }
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "battle.exe" } else { "battle" })));
        let spawned = exe.as_ref().filter(|p| p.exists()).and_then(|p| {
            std::process::Command::new(p)
                .args(["--t1", self.nation.key(), "--t2", self.nation_of(enemy).key()])
                .arg("--scenario")
                .arg(&scen_path)
                .arg("--result")
                .arg(&res_path)
                .spawn()
                .ok()
        });
        if spawned.is_some() {
            self.tactical = Some(res_path.to_string_lossy().into_owned());
            self.note("Battle scene opened: fight it, then press Return to campaign. The outcome is applied here.", false);
        } else {
            self.note("Build `cargo build --bin battle` first to fight battles; use Auto-Resolve meanwhile.", true);
        }
    }

    /// Waiting for a tactical battle: once its result file appears, apply it to the campaign and
    /// continue the turn. Returns true when a result was applied.
    fn poll_tactical(&mut self) -> bool {
        let Some(path) = self.tactical.clone() else { return false };
        let Ok(txt) = std::fs::read_to_string(&path) else { return false };
        let get = |k: &str| -> u32 {
            txt.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).and_then(|(_, v)| v.trim().parse().ok())).unwrap_or(0)
        };
        let Some(pb) = self.pending_battle.clone() else {
            self.tactical = None;
            return false;
        };
        // team 1 = the player; map to attacker / defender
        let t1 = [get("t1_infantry"), get("t1_cavalry"), get("t1_artillery")];
        let t2 = [get("t2_infantry"), get("t2_cavalry"), get("t2_artillery")];
        let player_att = pb.att_side == PLAYER;
        let winner = get("winner"); // 1 = player, 2 = enemy, 0 = draw
        let att_won = match winner {
            1 => Some(player_att),
            2 => Some(!player_att),
            _ => None,
        };
        let r = TacticalResult { att_won, survivors: if player_att { [t1, t2] } else { [t2, t1] } };
        let _ = std::fs::remove_file(&path);
        self.tactical = None;
        if let Some(mut exec) = self.turn_exec.take() {
            self.w.resolve_pending_battle_tactical(&mut exec, r);
            self.pending_battle = None;
            self.turn_exec = Some(exec);
            let who = match winner {
                1 => "Victory in the field!",
                2 => "Defeat in the field.",
                _ => "The battle ended in a draw.",
            };
            self.note(format!("{who} The battle's outcome is applied; continuing march..."), winner == 2);
            self.sync_disp_missing();
        }
        true
    }

    fn cycle_selection(&mut self) {
        self.placing = None;
        let mut items: Vec<(Sel, Tile)> = vec![];
        for s in self.w.settlers.iter().filter(|s| s.side == PLAYER) {
            items.push((Sel::Settler(s.id), s.tile));
        }
        for b in self.w.battalions.iter().filter(|b| b.side == PLAYER) {
            items.push((Sel::Bat(b.id), b.tile));
        }
        for c in self.w.cities.iter().filter(|c| c.side == PLAYER) {
            items.push((Sel::City(c.id), c.tile));
        }
        if items.is_empty() {
            return;
        }
        let idx = items.iter().position(|(s, _)| *s == self.sel).map(|i| (i + 1) % items.len()).unwrap_or(0);
        let (next_sel, tile) = items[idx];
        self.select(next_sel);
        self.cam.centre_on(tile);
    }

    fn close_report(&mut self) {
        self.report = None;
        self.report_scroll = 0;
        self.w.close_report();
        if self.auto_persist {
            self.auto_plan();
        }
    }

    // ------------------------------------------------------------- drawing

    fn draw_map(&self, time: f32) {
        let w = &self.w;
        let z = self.cam.zoom;
        let (mw, mh) = (w.map.w, w.map.h);
        let get = |x: i32, y: i32| if w.map.inside((x, y)) { ui_terrain(w.map.at((x, y))) } else { UiTerrain::DeepOcean };
        let mut order: Vec<Tile> = (0..mh).flat_map(|y| (0..mw).map(move |x| (x, y))).collect();
        order.sort_by_key(|&(x, y)| (x + y, x));
        let on_screen = |p: Vec2| p.x > -120.0 && p.x < screen_width() + 120.0 && p.y > -120.0 && p.y < screen_height() + 160.0;
        let observers = w.observer_circles(PLAYER);
        let tile_visible = |t: Tile| -> bool {
            observers.iter().any(|&(ot, r)| (ot.0 - t.0).abs().max((ot.1 - t.1).abs()) <= r)
        };
        for &(x, y) in &order {
            let p = self.cam.to_screen(vec2(x as f32, y as f32));
            if !on_screen(p) {
                continue;
            }
            let n = Neighbors { edges: [get(x, y - 1), get(x + 1, y), get(x, y + 1), get(x - 1, y)] };
            draw_ground(get(x, y), p.x, p.y, z, art::hash2(x as u32, y as u32), time, &n);
            if w.map.road((x, y)) {
                draw_ellipse(p.x, p.y, 26.0 * z, 9.0 * z, 0.0, Color::new(0.45, 0.36, 0.24, 0.85));
            }
            if !tile_visible((x, y)) {
                let (hw, hh) = (TILE_W * 0.5 * z, TILE_H * 0.5 * z);
                let fog = Color::new(0.03, 0.04, 0.06, 0.38);
                draw_triangle(vec2(p.x, p.y - hh), vec2(p.x + hw, p.y), vec2(p.x, p.y + hh), fog);
                draw_triangle(vec2(p.x, p.y - hh), vec2(p.x, p.y + hh), vec2(p.x - hw, p.y), fog);
            }
        }
        // city areas
        for c in &w.cities {
            let r = w.city_radius(c.id) as f32 + 0.5;
            let (cx, cy) = (c.tile.0 as f32, c.tile.1 as f32);
            let col = if c.side == PLAYER { art::GOLD_BRAID } else { Color::new(0.75, 0.25, 0.20, 1.0) };
            let pts = [vec2(cx - r, cy - r), vec2(cx + r, cy - r), vec2(cx + r, cy + r), vec2(cx - r, cy + r)].map(|g| self.cam.to_screen(g));
            for i in 0..4 {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                draw_line(a.x, a.y, b.x, b.y, 2.0 * z.max(0.6), art::with_alpha(col, 0.6));
            }
        }
        // per-turn travel range boundary centered on the selected battalion's current tile
        if let Sel::Bat(bat_id) = self.sel {
            if self.planning() {
                if let Some(b) = w.bat(bat_id) {
                    let max_r = w.battalion_max_travel_range(bat_id);
                    if max_r > 0 {
                        let r = max_r as f32 + 0.5;
                        let (ox, oy) = (b.tile.0 as f32, b.tile.1 as f32);
                        let min_x = (ox - r).max(-0.5);
                        let max_x = (ox + r).min(mw as f32 - 0.5);
                        let min_y = (oy - r).max(-0.5);
                        let max_y = (oy + r).min(mh as f32 - 0.5);
                        let pts = [vec2(min_x, min_y), vec2(max_x, min_y), vec2(max_x, max_y), vec2(min_x, max_y)].map(|g| self.cam.to_screen(g));
                        let col = Color::new(0.92, 0.72, 0.28, 0.58);
                        let dash = 9.0 * z.max(0.5);
                        let gap = 6.0 * z.max(0.5);
                        for i in 0..4 {
                            draw_dashed_seg(pts[i], pts[(i + 1) % 4], dash, gap, 2.0 * z.max(0.6), col);
                        }
                    }
                }
            }
        }
        // planned routes (own units, two-tone for multi-turn battalion marches)
        let executing = matches!(w.phase, Phase::Executing { .. });
        for b in w.battalions.iter().filter(|b| b.side == PLAYER) {
            let goal = vec2(b.tile.0 as f32, b.tile.1 as f32);
            let d = self.disp.get(&b.id).copied().unwrap_or(goal);
            let walking_step = d.distance(goal) > 0.02;
            let path = self.planned_path(b.id);
            let rem_turn = if executing {
                w.battalion_remaining_travel(b.id) as usize
            } else {
                w.battalion_max_travel_range(b.id) as usize
            };
            self.draw_bat_route(d, b.tile, walking_step, &path, rem_turn, time, Sel::Bat(b.id) == self.sel);
        }
        for s in w.settlers.iter().filter(|s| s.side == PLAYER) {
            let goal = vec2(s.tile.0 as f32, s.tile.1 as f32);
            let d = self.settler_disp.get(&s.id).copied().unwrap_or(goal);
            let walking_step = d.distance(goal) > 0.02;
            let mut path = Vec::new();
            if walking_step {
                path.push(s.tile);
            }
            if !s.route.is_empty() {
                path.extend_from_slice(&s.route);
            } else if let Some(t) = s.target {
                if let Some(p) = w.map.find_path(s.tile, t, &|_| 0.0) {
                    path.extend(p);
                }
            }
            self.dashed(d, &path, time, Sel::Settler(s.id) == self.sel);
        }
        // features + cities + units back-to-front
        let intel = &w.sides[PLAYER].intel;
        let layout = self.building_layout();
        for &(x, y) in &order {
            let t = (x, y);
            let p = self.cam.to_screen(vec2(x as f32, y as f32));
            if !on_screen(p) {
                continue;
            }
            let seed = art::hash2(x as u32, y as u32);
            let city = w.cities.iter().find(|c| c.tile == t);
            match (city, layout.get(&t)) {
                (Some(c), _) => self.draw_city(c.id, p, time),
                (None, Some(&(k, lv, pending))) => {
                    if let Some(ak) = art_kind(k) {
                        crate::buildings::draw_building(ak, lv, p.x, p.y, z, seed, time, self.water_dir(t));
                    }
                    if pending {
                        // planned, built at End Turn: breathing yellow ring + scaffold tag
                        let a = 0.35 + 0.45 * (time * 3.0).sin().abs();
                        draw_ellipse_lines(p.x, p.y, 34.0 * z, 17.0 * z, 0.0, 2.5, Color::new(1.0, 0.85, 0.30, a));
                        draw_building_icon(p + vec2(0.0, 14.0 * z), z, k, true, time);
                    }
                }
                (None, None) => draw_feature(get(x, y), p.x, p.y, z, seed, time),
            }
            for s in w.settlers.iter() {
                let goal = vec2(s.tile.0 as f32, s.tile.1 as f32);
                let d = self.settler_disp.get(&s.id).copied().unwrap_or(goal);
                if (d.x.round() as i32, d.y.round() as i32) != t {
                    continue;
                }
                if s.side != PLAYER && !tile_visible(s.tile) && !tile_visible(t) {
                    continue;
                }
                let sp = self.cam.to_screen(d);
                let walking = d.distance(goal) > 0.02;
                let face = if walking {
                    let v = goal - d;
                    Facing::from_dir(vec2(v.x - v.y, (v.x + v.y) * 0.5))
                } else if s.side == PLAYER {
                    Facing::SE
                } else {
                    Facing::NW
                };
                let shared = w.battalions.iter().any(|b| {
                    let bd = self.disp.get(&b.id).copied().unwrap_or(vec2(b.tile.0 as f32, b.tile.1 as f32));
                    (bd.x.round() as i32, bd.y.round() as i32) == t && b.side == s.side
                });
                self.draw_settler(
                    if shared { sp + vec2(-26.0 * z, 8.0 * z) } else { sp },
                    s.side,
                    Sel::Settler(s.id) == self.sel,
                    face,
                    walking,
                    time,
                );
            }
            for b in w.battalions.iter() {
                // drawn where its on-screen walk has got to (depth-sorted by that tile)
                let goal = vec2(b.tile.0 as f32, b.tile.1 as f32);
                let d = self.disp.get(&b.id).copied().unwrap_or(goal);
                if (d.x.round() as i32, d.y.round() as i32) != t {
                    continue;
                }
                let walking = d.distance(goal) > 0.02;
                // Battalions marching into their own city stay visible until their interpolation arrives
                if !walking && w.cities.iter().any(|c| c.side == b.side && c.tile == b.tile) {
                    continue;
                }
                let seen = b.side == PLAYER
                    || w.sides[PLAYER].seen_since.contains_key(&b.id)
                    || intel.ghosts.get(&b.id).map(|g| g.tile == b.tile && g.day >= w.day.saturating_sub(1)).unwrap_or(false);
                if !seen {
                    continue;
                }
                let p = self.cam.to_screen(d);
                set_coat(Some(coat(self.nation_of(b.side))));
                let face = if walking {
                    let v = goal - d;
                    Facing::from_dir(vec2(v.x - v.y, (v.x + v.y) * 0.5))
                } else if b.side == PLAYER {
                    Facing::SE
                } else {
                    Facing::NW
                };
                draw_general(p.x, p.y + 4.0 * z, z * 1.1, face, time * 9.0, walking, Sel::Bat(b.id) == self.sel, time);
                let warn = b.side == PLAYER && (b.starve > 0 || b.food == 0 || b.powder == 0);
                let label = if warn { format!("{} !", b.tooth()) } else { format!("{}", b.tooth()) };
                let lp = p - vec2(0.0, 58.0 * z);
                let tw = measure_text(&label, None, 16, 1.0).width + 8.0;
                draw_rectangle(lp.x - tw / 2.0, lp.y - 13.0, tw, 16.0, Color::new(0.08, 0.07, 0.06, 0.85));
                draw_rectangle(lp.x - tw / 2.0, lp.y + 1.0, tw * b.hp_frac(), 2.0, coat(self.nation_of(b.side)));
                draw_text(&label, lp.x - tw / 2.0 + 4.0, lp.y, 16.0, if warn { BAD } else { TEXT });
            }
        }
        // enemy ghosts: last known positions with age
        for (id, g) in &intel.ghosts {
            let fresh = w.battalions.iter().any(|b| b.id == *id && b.tile == g.tile && g.day >= w.day.saturating_sub(1));
            if fresh {
                continue;
            }
            let p = self.cam.to_screen(vec2(g.tile.0 as f32, g.tile.1 as f32));
            let age = w.day.saturating_sub(g.day);
            draw_circle_lines(p.x, p.y, (14.0 + age.min(20) as f32) * z, 1.5, Color::new(0.85, 0.30, 0.25, 0.55));
            draw_text(&format!("? {:.0}-{:.0}  {age}d ago", g.strength.0, g.strength.1), p.x - 30.0, p.y - 20.0 * z, 14.0, Color::new(0.95, 0.55, 0.45, 0.9));
        }
        set_coat(None);
        // hover (with building placement preview if placing)
        let ht = self.cam.tile(Vec2::from(mouse_position()));
        if w.map.inside(ht) {
            let p = self.cam.to_screen(vec2(ht.0 as f32, ht.1 as f32));
            let (hw, hh) = (TILE_W * 0.5 * z, TILE_H * 0.5 * z);
            let q = [vec2(p.x - hw, p.y), vec2(p.x, p.y - hh), vec2(p.x + hw, p.y), vec2(p.x, p.y + hh)];
            if let Some((cid, kind)) = self.placing {
                let valid = self.placement_ok(cid, kind, ht, &layout).is_ok();
                let col = if valid { art::GOLD_BRAID } else { BAD };
                let fill = if valid { Color::new(0.45, 0.75, 0.40, 0.30) } else { Color::new(0.80, 0.25, 0.20, 0.30) };
                draw_triangle(q[0], q[1], q[2], fill);
                draw_triangle(q[0], q[3], q[2], fill);
                for i in 0..4 {
                    draw_line(q[i].x, q[i].y, q[(i + 1) % 4].x, q[(i + 1) % 4].y, 2.2, col);
                }
                if valid {
                    // preview of the actual building on the hovered tile
                    if let Some(ak) = art_kind(kind) {
                        crate::buildings::draw_building(ak, 1, p.x, p.y, z, art::hash2(ht.0 as u32, ht.1 as u32), time, self.water_dir(ht));
                    }
                }
            } else {
                let far_tile = match self.sel {
                    Sel::Bat(bat_id) if self.planning() && !self.dialog_open() => {
                        if let Some(b) = w.bat(bat_id) {
                            let dist = (b.tile.0 - ht.0).abs().max((b.tile.1 - ht.1).abs()) as u32;
                            !is_water(w.map.at(ht)) && dist > w.battalion_max_travel_range(bat_id)
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if far_tile {
                    let c = Color::new(0.90, 0.74, 0.34, 0.65);
                    for i in 0..4 {
                        draw_line(q[i].x, q[i].y, q[(i + 1) % 4].x, q[(i + 1) % 4].y, 1.5, c);
                    }
                } else {
                    let c = art::with_alpha(art::WHITE_WOOL, 0.5);
                    for i in 0..4 {
                        draw_line(q[i].x, q[i].y, q[(i + 1) % 4].x, q[(i + 1) % 4].y, 1.2, c);
                    }
                }
            }
        }
    }

    fn draw_dashed_pts(&self, pts: &[Vec2], time: f32, col: Color, width: f32, dash_len: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut phase = (time * 30.0) % (dash_len * 2.0);
        for seg in pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let len = a.distance(b);
            let dir = (b - a) / len.max(1e-3);
            let mut d = -phase;
            while d < len {
                let s = d.max(0.0);
                let e = (d + dash_len).min(len);
                if e > s {
                    let (p0, p1) = (a + dir * s, a + dir * e);
                    draw_line(p0.x, p0.y, p1.x, p1.y, width, col);
                }
                d += dash_len * 2.0;
            }
            phase = (phase + len) % (dash_len * 2.0);
        }
    }

    fn draw_bat_route(&self, from: Vec2, cur_tile: Tile, walking_step: bool, path: &[Tile], rem_turn: usize, time: f32, hi: bool) {
        if !walking_step && path.is_empty() {
            return;
        }
        let z = self.cam.zoom;
        let split = rem_turn.min(path.len());
        let mut this_pts = vec![self.cam.to_screen(from)];
        if walking_step {
            this_pts.push(self.cam.to_screen(vec2(cur_tile.0 as f32, cur_tile.1 as f32)));
        }
        this_pts.extend(path[..split].iter().map(|t| self.cam.to_screen(vec2(t.0 as f32, t.1 as f32))));

        let this_col = if hi {
            Color::new(0.32, 0.90, 0.96, 0.95)
        } else {
            Color::new(0.32, 0.90, 0.96, 0.48)
        };
        let future_col = if hi {
            Color::new(0.88, 0.72, 0.36, 0.45)
        } else {
            Color::new(0.88, 0.72, 0.36, 0.24)
        };
        let dash = 10.0 * z.max(0.5);
        self.draw_dashed_pts(&this_pts, time, this_col, 2.6 * z.max(0.6), dash);

        if split < path.len() {
            let mut fut_pts = vec![*this_pts.last().unwrap()];
            fut_pts.extend(path[split..].iter().map(|t| self.cam.to_screen(vec2(t.0 as f32, t.1 as f32))));
            self.draw_dashed_pts(&fut_pts, time * 0.5, future_col, 1.9 * z.max(0.5), dash * 0.85);
            // Turn-1 waypoint marker where this turn's march ends
            if split > 0 || walking_step {
                let wp = *this_pts.last().unwrap();
                draw_circle_lines(wp.x, wp.y, 7.0 * z, 2.0, if hi { art::GOLD_BRAID } else { art::with_alpha(art::GOLD_BRAID, 0.55) });
                draw_circle(wp.x, wp.y, 3.2 * z, this_col);
            }
            let end = *fut_pts.last().unwrap();
            draw_circle_lines(end.x, end.y, 9.0 * z, 1.8, future_col);
        } else if let Some(&end) = this_pts.last() {
            if this_pts.len() >= 2 {
                draw_circle_lines(end.x, end.y, 9.0 * z, 2.0, this_col);
            }
        }
    }

    fn dashed(&self, from: Vec2, path: &[Tile], time: f32, hi: bool) {
        if path.is_empty() {
            return;
        }
        let z = self.cam.zoom;
        let mut pts = vec![self.cam.to_screen(from)];
        pts.extend(path.iter().map(|t| self.cam.to_screen(vec2(t.0 as f32, t.1 as f32))));
        let col = if hi { art::GOLD_BRAID } else { art::with_alpha(art::GOLD_BRAID, 0.55) };
        let dash = 10.0 * z.max(0.5);
        self.draw_dashed_pts(&pts, time, col, 2.5 * z.max(0.6), dash);
        let end = *pts.last().unwrap();
        draw_circle_lines(end.x, end.y, 9.0 * z, 2.0, col);
    }

    fn draw_city(&self, c: usize, p: Vec2, time: f32) {
        let w = &self.w;
        let city = &w.cities[c];
        let z = self.cam.zoom;
        let seed = art::hash2(city.tile.0 as u32, city.tile.1 as u32);
        if let Some(ak) = art_kind(BuildingKind::CityHall) {
            crate::buildings::draw_building(ak, city.econ.ch.max(1), p.x, p.y, z, seed, time, self.water_dir(city.tile));
        }
        // flag pole in the nation's coat colour, beside the hall
        let fp = p + vec2(-30.0 * z, 4.0 * z);
        draw_line(fp.x, fp.y, fp.x, fp.y - 34.0 * z, 1.5, art::WHITE_WOOL);
        let wave = (time * 2.0).sin() * 2.0 * z;
        draw_triangle(vec2(fp.x, fp.y - 34.0 * z), vec2(fp.x, fp.y - 24.0 * z), vec2(fp.x + 16.0 * z, fp.y - 29.0 * z + wave), coat(self.nation_of(city.side)));
        let gar_n = w.battalions.iter().filter(|b| b.side == city.side && b.tile == city.tile).count();
        let label = if gar_n > 0 && city.side == PLAYER {
            format!("{}  L{}  [{} bat]", city.name, city.econ.ch, gar_n)
        } else {
            format!("{}  L{}", city.name, city.econ.ch)
        };
        let tw = measure_text(&label, None, 17, 1.0).width;
        let lp = p + vec2(-tw / 2.0, 26.0 * z + 14.0);
        draw_rectangle(lp.x - 4.0, lp.y - 14.0, tw + 8.0, 18.0, Color::new(0.08, 0.07, 0.06, 0.8));
        draw_text(&label, lp.x, lp.y, 17.0, if Sel::City(c) == self.sel { art::GOLD_BRAID } else { TEXT });
        // pending builds breathe in yellow
        if w.builds.iter().any(|b| b.city == c) {
            let a = 0.35 + 0.35 * (time * 3.0).sin().abs();
            draw_ellipse_lines(p.x, p.y, 46.0 * z, 23.0 * z, 0.0, 3.0, Color::new(1.0, 0.85, 0.30, a));
        }
    }

    fn draw_settler(&self, p: Vec2, side: usize, sel: bool, face: Facing, walking: bool, time: f32) {
        let z = self.cam.zoom;
        if sel {
            let pulse = 0.5 + 0.5 * (time * 2.5).sin();
            draw_ellipse_lines(p.x, p.y, 26.0 * z, 13.0 * z, 0.0, 2.0, art::with_alpha(art::GOLD_BRAID, 0.6 + 0.4 * pulse));
        }
        draw_ellipse(p.x + 4.0 * z, p.y + 2.0 * z, 20.0 * z, 6.0 * z, 0.0, art::CAST_SHADOW);
        // covered wagon
        draw_rectangle(p.x - 14.0 * z, p.y - 12.0 * z, 26.0 * z, 8.0 * z, Color::new(0.42, 0.29, 0.17, 1.0));
        draw_ellipse(p.x - 1.0 * z, p.y - 16.0 * z, 13.0 * z, 9.0 * z, 0.0, Color::new(0.90, 0.87, 0.78, 1.0));
        draw_ellipse(p.x + 3.0 * z, p.y - 16.0 * z, 7.0 * z, 8.0 * z, 0.0, Color::new(0.76, 0.73, 0.64, 1.0));
        for wx in [-9.0, 7.0] {
            draw_circle_lines(p.x + wx * z, p.y - 3.0 * z, 4.5 * z, 1.5, Color::new(0.30, 0.20, 0.12, 1.0));
        }
        set_coat(Some(coat(self.nation_of(side))));
        draw_general(p.x + 20.0 * z, p.y + 2.0 * z, z * 0.8, face, time * 9.0, walking, false, time);
    }

    fn draw_hud(&mut self) {
        self.tooltip = None;
        self.tooltip_col = TEXT;
        self.ui_rects.clear();
        let (sw, sh) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, sw, 40.0, Color::new(0.08, 0.07, 0.06, 0.92));
        let phase = if self.pending_battle.is_some() {
            "BATTLE"
        } else {
            match self.w.phase {
                Phase::Planning => "Planning",
                Phase::Executing { .. } => "Executing",
                Phase::Report => "Despatches",
            }
        };
        let head = format!("{}   vs   {}      Turn {}   Day {}   ({phase})", self.nation.name(), self.rival.name(), self.w.turn, self.w.day);
        draw_text(&head, 14.0, 26.0, 22.0, if self.pending_battle.is_some() { BAD } else { TEXT });
        let mine = self.w.cities.iter().filter(|c| c.side == PLAYER).count();
        let bats = self.w.battalions.iter().filter(|b| b.side == PLAYER).count();
        let stl = self.w.settlers.iter().filter(|s| s.side == PLAYER).count();
        draw_text(&format!("Cities {mine}   Battalions {bats}   Settlers {stl}"), sw - 640.0, 26.0, 18.0, DIM);
        let menu_r = Rect::new(sw - 104.0, 5.0, 90.0, 30.0);
        self.ui_rects.insert("menu", menu_r);
        if menu_r.contains(Vec2::from(mouse_position())) {
            self.tooltip = Some((Vec2::from(mouse_position()), "Return to nation selection menu".into()));
        }
        if self.button(menu_r, "Menu") {
            self.placing = None;
            self.return_to_menu = true;
            return;
        }

        // Quick roster / Undo / Redo bar (top-left below header)
        if self.planning() {
            let next_r = Rect::new(14.0, 48.0, 110.0, 30.0);
            self.ui_rects.insert("next_tab", next_r);
            if self.button(next_r, "Next [Tab]") {
                self.cycle_selection();
            }
            if self.button(Rect::new(132.0, 48.0, 76.0, 30.0), "Undo") {
                self.placing = None;
                if self.w.undo() {
                    self.note("Undid last planning action.", false);
                } else {
                    self.note("Nothing to undo.", true);
                }
            }
            if self.button(Rect::new(216.0, 48.0, 76.0, 30.0), "Redo") {
                self.placing = None;
                if self.w.redo() {
                    self.note("Redid planning action.", false);
                } else {
                    self.note("Nothing to redo.", true);
                }
            }
            // --- auto-planning
            if self.button(Rect::new(300.0, 48.0, 110.0, 30.0), "Auto-plan") {
                self.auto_plan();
            }
            let cb = Rect::new(420.0, 54.0, 18.0, 18.0);
            draw_rectangle(cb.x, cb.y, cb.w, cb.h, Color::new(0.07, 0.06, 0.05, 1.0));
            draw_rectangle_lines(cb.x, cb.y, cb.w, cb.h, 1.5, PANEL_EDGE);
            if self.auto_persist {
                draw_line(cb.x + 4.0, cb.y + 9.0, cb.x + 8.0, cb.y + 14.0, 2.5, art::GOLD_BRAID);
                draw_line(cb.x + 8.0, cb.y + 14.0, cb.x + 15.0, cb.y + 4.0, 2.5, art::GOLD_BRAID);
            }
            draw_text("Auto-persist", cb.x + 26.0, cb.y + 14.0, 16.0, TEXT);
            if self.take(Rect::new(cb.x, cb.y - 6.0, 130.0, 30.0)) {
                self.placing = None;
                self.set_persist(!self.auto_persist);
            }
            if self.autoplan_undo.is_some() && self.button(Rect::new(560.0, 48.0, 160.0, 30.0), "Cancel auto-plan") {
                self.cancel_auto_plan();
            }
            // save / load (one slot)
            if self.button(Rect::new(sw - 500.0, 48.0, 70.0, 46.0), "Save") {
                self.placing = None;
                let _ = self.save_game(SAVE_PATH);
            }
            if save_exists() && self.button(Rect::new(sw - 422.0, 48.0, 70.0, 46.0), "Load") {
                self.placing = None;
                let _ = self.load_game(SAVE_PATH);
                return;
            }
        }
        // what the auto-plan did this turn
        if !self.autoplan_lines.is_empty() && self.report.is_none() {
            let lines = self.autoplan_lines.clone();
            let w = lines.iter().map(|l| measure_text(l, None, 15, 1.0).width).fold(240.0f32, f32::max) + 24.0;
            let r = Rect::new(14.0, 86.0, w.min(sw - 400.0), 30.0 + lines.len() as f32 * 19.0);
            draw_rectangle(r.x, r.y, r.w, r.h, PANEL_BG);
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, PANEL_EDGE);
            draw_text("Auto-plan (executes at End Turn)", r.x + 10.0, r.y + 20.0, 16.0, art::GOLD_BRAID);
            for (i, l) in lines.iter().enumerate() {
                draw_text(l, r.x + 12.0, r.y + 40.0 + i as f32 * 19.0, 15.0, TEXT);
            }
        }

        // Bottom message & tile inspector bar
        let mouse = Vec2::from(mouse_position());
        let ht = self.cam.tile(mouse);
        let (short_info, full_info) = if self.w.map.inside(ht) {
            let ter = self.w.map.at(ht);
            let road = if self.w.map.road(ht) { " [Road]" } else { "" };
            let site = if matches!(self.sel, Sel::Settler(_)) {
                match self.w.site_valid(ht) {
                    Ok(()) => format!("  | Site OK ({:.0})", self.w.site_score(ht, ht)),
                    Err(_) => "  | Invalid site".into(),
                }
            } else {
                String::new()
            };
            let short = format!("({},{}) {:?}{road}{site}", ht.0, ht.1, ter);
            let full = format!("{short}   |   Tab: cycle  WASD: pan");
            (short, full)
        } else {
            (String::new(), "Left: select / order   Right: deselect   Tab: cycle   WASD pan".to_string())
        };
        let full_w = measure_text(&full_info, None, 15, 1.0).width;
        let msg_w = measure_text(&self.msg, None, 17, 1.0).width;
        let tile_info = if msg_w + full_w + 40.0 > sw { &short_info } else { &full_info };
        let tiw = measure_text(tile_info, None, 15, 1.0).width;
        let avail_msg_w = (sw - tiw - 36.0).max(200.0);
        let msg_lines = wrap_text(&self.msg, 17, avail_msg_w);
        let bar_h = if msg_lines.len() > 1 { 48.0 } else { 30.0 };
        draw_rectangle(0.0, sh - bar_h, sw, bar_h, Color::new(0.08, 0.07, 0.06, 0.90));
        let msg_col = if self.msg_err { BAD } else { TEXT };
        for (i, line) in msg_lines.iter().take(2).enumerate() {
            draw_text(line, 14.0, sh - bar_h + 20.0 + i as f32 * 18.0, 17.0, msg_col);
        }
        if !tile_info.is_empty() {
            draw_text(tile_info, sw - tiw - 14.0, sh - 10.0, 15.0, DIM);
        }

        // Turn length selector + End Turn (or New Campaign if game over)
        if self.w.metrics.winner.is_some() && self.report.is_none() {
            let r = Rect::new(sw - 190.0, 48.0, 176.0, 46.0);
            if self.button(r, "New Campaign") {
                let (n, r) = (self.nation, self.rival);
                *self = Game::new(n, r);
                return;
            }
        } else if self.planning() {
            let tl_label = match self.turn_len {
                TurnLength::Auto => "Len: Auto",
                TurnLength::Days(5) => "Len: 5d",
                TurnLength::Days(15) => "Len: 15d",
                TurnLength::Days(30) => "Len: 30d",
                TurnLength::UntilEvent => "Len: Event",
                TurnLength::Days(d) => if d <= 5 { "Len: 5d" } else { "Len: Custom" },
            };
            if self.button(Rect::new(sw - 340.0, 48.0, 140.0, 46.0), tl_label) {
                self.turn_len = match self.turn_len {
                    TurnLength::Auto => TurnLength::Days(5),
                    TurnLength::Days(5) => TurnLength::Days(15),
                    TurnLength::Days(15) => TurnLength::Days(30),
                    TurnLength::Days(30) => TurnLength::UntilEvent,
                    _ => TurnLength::Auto,
                };
            }
            let r = Rect::new(sw - 190.0, 48.0, 176.0, 46.0);
            self.ui_rects.insert("end_turn", r);
            if self.button(r, "End Turn") {
                self.end_turn();
            }
        } else if self.turn_exec.is_some() && self.pending_battle.is_none() && self.report.is_none() {
            let round = self.turn_exec.as_ref().map(|e| e.round).unwrap_or(0);
            let badge = Rect::new(14.0, 48.0, 290.0, 32.0);
            draw_rectangle(badge.x, badge.y, badge.w, badge.h, PANEL_BG);
            draw_rectangle_lines(badge.x, badge.y, badge.w, badge.h, 1.5, art::GOLD_BRAID);
            draw_text(&format!("Executing: Simultaneous March (Step {round})"), badge.x + 12.0, badge.y + 21.0, 16.0, art::GOLD_BRAID);
            let r = Rect::new(sw - 190.0, 48.0, 176.0, 46.0);
            self.ui_rects.insert("skip_anim", r);
            if self.button(r, "Skip Anim [Space]") {
                self.skip_execution();
            }
        }

        // Minimap (bottom-left above status bar)
        self.draw_minimap();

        // Selection panel
        let pr = Rect::new(sw - 360.0, 104.0, 346.0, sh - 144.0);
        match self.sel {
            Sel::None => {}
            Sel::Settler(id) => self.settler_panel(pr, id),
            Sel::Bat(id) => self.bat_panel(pr, id),
            Sel::City(c) => self.city_panel(pr, c),
        }

        // Map hover tooltip showing travel distance and estimated turns for multi-turn destinations
        let over_panel = self.ui_rects.get("panel").is_some_and(|p| p.contains(mouse));
        let over_minimap = self.minimap_rect().contains(mouse);
        if self.tooltip.is_none()
            && self.placing.is_none()
            && self.planning()
            && !self.dialog_open()
            && !over_panel
            && !over_minimap
            && mouse.y > 96.0
            && mouse.y < sh - bar_h - 4.0
        {
            if let Sel::Bat(bat_id) = self.sel {
                if self.w.map.inside(ht) && !is_water(self.w.map.at(ht)) {
                    if let Some(b) = self.w.bat(bat_id) {
                        let dist = (b.tile.0 - ht.0).abs().max((b.tile.1 - ht.1).abs()) as u32;
                        let max_r = self.w.battalion_max_travel_range(bat_id).max(1);
                        if dist > max_r {
                            let turns = (dist + max_r - 1) / max_r;
                            self.tooltip_col = Color::new(0.94, 0.78, 0.40, 1.0);
                            self.tooltip = Some((mouse, format!("{dist} tiles (~{turns} turns at {max_r} tiles/turn)")));
                        }
                    }
                }
            }
        }

        // Hover tooltip
        self.draw_tooltip();
    }

    fn panel(r: Rect, title: &str) {
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_BG);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, PANEL_EDGE);
        draw_text(title, r.x + 14.0, r.y + 28.0, 22.0, art::GOLD_BRAID);
    }

    fn settler_panel(&mut self, r: Rect, id: u32) {
        let Some(s) = self.w.settler(id).cloned() else { return };
        let r = Rect::new(r.x, r.y, r.w, 230.0);
        self.ui_rects.insert("panel", r);
        Self::panel(r, "Settler");
        draw_text(&format!("{:.0} colonists with wagons", s.pop), r.x + 14.0, r.y + 56.0, 16.0, TEXT);
        let site = self.w.site_valid(s.tile);
        let (txt, col) = match &site {
            Ok(()) => (format!("Site here: good (score {:.0})", self.w.site_score(s.tile, s.tile)), TEXT),
            Err(e) => (format!("Site here: {e}"), BAD),
        };
        draw_text(&txt, r.x + 14.0, r.y + 80.0, 16.0, col);
        draw_text("Click a tile to travel there.", r.x + 14.0, r.y + 104.0, 15.0, DIM);
        let found_r = Rect::new(r.x + 14.0, r.y + 124.0, r.w - 28.0, 40.0);
        self.ui_rects.insert("found_city", found_r);
        if self.planning() && self.button(found_r, "Found city here") {
            self.found_city();
        }
        if self.planning() && self.button(Rect::new(r.x + 14.0, r.y + 172.0, r.w - 28.0, 40.0), "Suggest a good site") {
            if let Some(t) = self.w.best_site(s.tile, 6, &[]) {
                let _ = self.w.order_settler(id, t, false);
                self.note(format!("Best nearby site at {t:?}: settler ordered there."), false);
            }
        }
    }

    fn bat_panel(&mut self, r: Rect, id: u32) {
        let Some(b) = self.w.bat(id).cloned() else { return };
        let planning = self.planning();
        let in_city = self.w.friendly_city_at(PLAYER, b.tile);
        let merge_target = self.w.battalions.iter().find(|o| o.side == PLAYER && o.id != id && o.tile == b.tile).map(|o| (o.id, o.name.clone()));
        let has_warn = b.starve > 0 || b.food == 0 || b.powder == 0;
        let ph: f32 = 446.0 + if has_warn { 20.0 } else { 0.0 } + if merge_target.is_some() { 34.0 } else { 0.0 };
        let r = Rect::new(r.x, r.y, r.w, ph.min(r.h));
        self.ui_rects.insert("panel", r);
        Self::panel(r, &b.name);
        let max_range = self.w.battalion_max_travel_range(id);
        let path = self.planned_path(id);
        let travel_text = if !path.is_empty() {
            let rem = path.len() as u32;
            let r = max_range.max(1);
            let turns = (rem + r - 1) / r;
            if turns > 1 {
                format!("Travel: {max_range} tiles/turn ({rem} tiles, ~{turns} turns)")
            } else {
                format!("Travel: {max_range} tiles/turn ({rem} tiles)")
            }
        } else {
            format!("Travel: {max_range} tiles/turn")
        };
        let mut y = r.y + 52.0;
        let lines = [
            format!("Gen {}  L{}  XP {} ({} tot)", b.general.name, b.general.level, b.general.xp, b.general.xp_total),
            format!("Inf {}   Cav {}   Art {}", b.count(FigKind::Infantry), b.count(FigKind::Cavalry), b.count(FigKind::Artillery)),
            format!("HP {}/{}   slots {}/{}", b.hp(), b.max_hp(), b.slots_used(), b.general.slot_cap(&self.w.p)),
            format!("Food {}  Powder {}  Tail {}  Exp {}", b.food, b.powder, b.tail, b.explorers),
            format!("Order: {}", order_name(&b.order.kind)),
            travel_text,
        ];
        for (idx, l) in lines.iter().enumerate() {
            draw_text(l, r.x + 14.0, y, if idx == 5 { 15.0 } else { 16.0 }, TEXT);
            y += 20.0;
        }
        draw_text(
            &format!(
                "Scales: City Hall +{}, Fort +{}, +Range +{} /lvl",
                self.w.p.travel_range_per_city_hall.round() as i32,
                self.w.p.travel_range_per_fort.round() as i32,
                self.w.p.travel_range_per_xp_upgrade.round() as i32,
            ),
            r.x + 14.0,
            y - 2.0,
            13.0,
            DIM,
        );
        y += 16.0;
        if has_warn {
            let warn = if b.starve > 0 {
                format!("WARNING: Starving ({}d) - garrison or resupply!", b.starve)
            } else if b.food == 0 {
                "WARNING: Out of food rations!".into()
            } else {
                "WARNING: Out of gunpowder (melee only)!".into()
            };
            draw_text(&warn, r.x + 14.0, y, 15.0, BAD);
            y += 20.0;
        }
        draw_text("Click enemy city to attack | Click own city to enter", r.x + 14.0, y + 2.0, 13.0, DIM);
        y += 14.0;

        // Stance & Retreat toggles
        let half = (r.w - 36.0) / 2.0;
        let stance_lbl = match b.order.stance {
            Stance::Engage => "Stance: Engage",
            Stance::Hold => "Stance: Hold",
            Stance::Avoid => "Stance: Avoid",
            Stance::Ignore => "Stance: Ignore",
        };
        if planning && self.button(Rect::new(r.x + 14.0, y, half, 28.0), stance_lbl) {
            let mut ord = b.order.clone();
            ord.stance = match ord.stance {
                Stance::Engage => Stance::Hold,
                Stance::Hold => Stance::Avoid,
                Stance::Avoid => Stance::Ignore,
                Stance::Ignore => Stance::Engage,
            };
            let _ = self.w.set_order(id, ord);
        }
        let ret_lbl = match b.order.retreat {
            RetreatAt::Never => "Retreat: Never",
            RetreatAt::Heavy => "Retreat: Heavy",
            RetreatAt::Moderate => "Retreat: Mod",
            RetreatAt::Light => "Retreat: Light",
        };
        if planning && self.button(Rect::new(r.x + 22.0 + half, y, half, 28.0), ret_lbl) {
            let mut ord = b.order.clone();
            ord.retreat = match ord.retreat {
                RetreatAt::Never => RetreatAt::Heavy,
                RetreatAt::Heavy => RetreatAt::Moderate,
                RetreatAt::Moderate => RetreatAt::Light,
                RetreatAt::Light => RetreatAt::Never,
            };
            let _ = self.w.set_order(id, ord);
        }
        y += 34.0;

        // Hold / Garrison / Retreat to city
        let third = (r.w - 44.0) / 3.0;
        if planning && self.button(Rect::new(r.x + 14.0, y, third, 28.0), "Hold") {
            let _ = self.w.set_order(id, Order::hold());
            self.note("Battalion will hold.", false);
        }
        if planning && self.button(Rect::new(r.x + 22.0 + third, y, third, 28.0), "Garrison") {
            if let Some(c) = in_city.or_else(|| self.w.nearest_friendly_city(PLAYER, b.tile)) {
                let ord = Order::new(OrderKind::Garrison { city: c }, b.order.stance, b.order.retreat);
                match self.w.set_order(id, ord) {
                    Ok(()) => self.note("Ordered to garrison city.", false),
                    Err(e) => self.note(e, true),
                }
            } else {
                self.note("No friendly city to garrison.", true);
            }
        }
        if planning && self.button(Rect::new(r.x + 30.0 + third * 2.0, y, third, 28.0), "Retreat") {
            if let Some(c) = self.w.nearest_friendly_city(PLAYER, b.tile) {
                let ord = Order::new(OrderKind::Retreat { to: self.w.cities[c].tile }, Stance::Avoid, RetreatAt::Light);
                match self.w.set_order(id, ord) {
                    Ok(()) => self.note("Ordered to retreat to nearest city.", false),
                    Err(e) => self.note(e, true),
                }
            } else {
                self.note("No friendly city to retreat to.", true);
            }
        }
        y += 34.0;

        // General upgrades & Fort training (2x2 grid including +Range)
        draw_text("General XP Upgrades / Training:", r.x + 14.0, y + 12.0, 14.0, DIM);
        y += 18.0;
        let mouse = Vec2::from(mouse_position());
        let upgrades = [
            (GenUpgrade::Travel, "+March", "upg_travel", "March speed"),
            (GenUpgrade::Leadership, "+Lead", "upg_lead", "Battle leadership"),
            (GenUpgrade::Command, "+Slots", "upg_slots", "Soldier slots"),
            (GenUpgrade::Range, "+Range", "upg_range", "Max travel range"),
        ];
        for (i, (u, short_lbl, rect_key, desc)) in upgrades.into_iter().enumerate() {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            let br = Rect::new(r.x + 14.0 + col * (half + 8.0), y + row * 30.0, half, 26.0);
            self.ui_rects.insert(rect_key, br);
            let lvl = b.general.upgrade_level(u);
            let cost = b.general.upgrade_cost(u, &self.w.p);
            let btn_lbl = match cost {
                Some(c) => format!("{short_lbl} L{lvl} ({c})"),
                None => format!("{short_lbl} MAX"),
            };
            if br.contains(mouse) {
                let extra = if u == GenUpgrade::Range {
                    format!(
                        " (+{} tiles/lvl, now +{} tiles)",
                        self.w.p.travel_range_per_xp_upgrade.round() as i32,
                        b.general.travel_range_bonus(&self.w.p)
                    )
                } else {
                    String::new()
                };
                let tip = match cost {
                    Some(c) => format!("{desc}{extra}: {c} XP (have {} XP)", b.general.xp),
                    None => format!("{desc}{extra}: at max level ({lvl})"),
                };
                self.tooltip = Some((mouse, tip));
            }
            if planning && self.button(br, &btn_lbl) {
                let res = if u == GenUpgrade::Range {
                    self.w.upgrade_battalion_travel_range(id)
                } else {
                    self.w.general_upgrade(id, u)
                };
                match res {
                    Ok(()) => {
                        if u == GenUpgrade::Range {
                            self.note(format!("General upgraded (+Range): travel now {} tiles/turn.", self.w.battalion_max_travel_range(id)), false);
                        } else {
                            self.note(format!("General upgraded ({short_lbl})."), false);
                        }
                    }
                    Err(e) => self.note(format!("Cannot upgrade {short_lbl}: {e}"), true),
                }
            } else if !planning {
                draw_button(br, &btn_lbl, false);
            }
        }
        y += 62.0;
        if planning && self.button(Rect::new(r.x + 14.0, y, r.w - 28.0, 26.0), "Train General at Fort") {
            match self.w.order_general_training(id) {
                Ok(()) => self.note("General training ordered at the Fort.", false),
                Err(e) => self.note(e, true),
            }
        }
        y += 32.0;

        // Merge with co-located friendly battalion
        if let Some((other_id, other_name)) = merge_target {
            if planning && self.button(Rect::new(r.x + 14.0, y, r.w - 28.0, 28.0), &format!("Merge with {other_name}")) {
                match self.w.merge_battalions(id, other_id) {
                    Ok(()) => self.note("Battalions merged.", false),
                    Err(e) => self.note(e, true),
                }
            }
        }
    }

    fn city_panel(&mut self, r: Rect, c: usize) {
        let city = self.w.cities[c].clone();
        self.ui_rects.insert("panel", r);
        Self::panel(r, &format!("{}  - City Hall L{}", city.name, city.econ.ch));
        let bw3 = (r.w - 28.0 - 8.0) / 2.0;
        let budget_r = Rect::new(r.x + 14.0, r.y + 38.0, bw3, 26.0);
        let army_r = Rect::new(r.x + 22.0 + bw3, r.y + 38.0, bw3, 26.0);
        self.ui_rects.insert("budget", budget_r);
        self.ui_rects.insert("army", army_r);
        if self.button(budget_r, "Budget & income") {
            self.open_budget(c);
        }
        if self.button(army_r, "Army & battalions") {
            self.open_army(c);
        }
        let av = self.w.available(c);
        let gold_net = self.w.gold_net(c);
        let mut y = r.y + 84.0;
        let res: Vec<String> = (0..5).map(|i| format!("{} {:.0}", RESOURCE_KEYS[i], av[i])).collect();
        draw_text(&res[..3].join("  "), r.x + 14.0, y, 16.0, TEXT);
        y += 20.0;
        draw_text(&format!("{}  ({:+.1}g/d)  pop {:.0}", res[3..].join("  "), gold_net, city.econ.pop), r.x + 14.0, y, 15.0, TEXT);
        y += 24.0;
        // auto-build checkbox: the governor builds/upgrades each day; End Turn stays manual
        let planning = self.planning();
        let cb = Rect::new(r.x + 14.0, y - 12.0, 18.0, 18.0);
        let on = city.auto_build;
        draw_rectangle(cb.x, cb.y, cb.w, cb.h, Color::new(0.07, 0.06, 0.05, 1.0));
        draw_rectangle_lines(cb.x, cb.y, cb.w, cb.h, 1.5, PANEL_EDGE);
        if on {
            draw_line(cb.x + 4.0, cb.y + 9.0, cb.x + 8.0, cb.y + 14.0, 2.5, art::GOLD_BRAID);
            draw_line(cb.x + 8.0, cb.y + 14.0, cb.x + 15.0, cb.y + 4.0, 2.5, art::GOLD_BRAID);
        }
        draw_text("Auto-build this city", cb.x + 26.0, cb.y + 14.0, 16.0, TEXT);
        if planning && self.take(Rect::new(cb.x, cb.y, 220.0, cb.h)) {
            self.w.cities[c].auto_build = !on;
            self.note(if on { "Auto-build off: only your planned buildings are built." } else { "Auto-build on: the governor builds and upgrades each day. You still press End Turn." }, false);
        }
        y += 24.0;
        draw_text(if on { "Buildings (governor active; you may still plan)" } else { "Buildings (click = build, Shift = upgrade)" }, r.x + 14.0, y, 15.0, DIM);
        y += 8.0;
        let mouse = Vec2::from(mouse_position());
        for k in ALL_BUILDINGS {
            let have: Vec<u8> = city.econ.buildings.iter().filter(|b| b.0 == k).map(|b| b.1).collect();
            let pending = self.w.builds.iter().filter(|b| b.city == c && matches!(b.action, BuildAction::Build(x) if x == k) || (b.city == c && k == BuildingKind::CityHall && b.action == BuildAction::CityHall)).count();
            let br = Rect::new(r.x + 14.0, y + 2.0, r.w - 28.0, 22.0);
            let label = if k == BuildingKind::CityHall {
                format!("City Hall  L{}  -> raise", city.econ.ch)
            } else {
                let lv = match (have.iter().min(), have.iter().max()) {
                    (Some(a), Some(b)) if a == b => format!("L{a}"),
                    (Some(a), Some(b)) => format!("L{a}-{b}"),
                    _ => "-".into(),
                };
                format!("{}  x{}  {lv}{}", k.key().replace('_', " "), have.len(), if pending > 0 { format!("  +{pending} planned") } else { String::new() })
            };
            if br.contains(mouse) {
                let act = if k == BuildingKind::CityHall {
                    BuildAction::CityHall
                } else {
                    let low = city.econ.buildings.iter().enumerate().filter(|(_, b)| b.0 == k && eco::can_upgrade(k, b.1, city.econ.ch)).min_by_key(|(_, b)| b.1).map(|(i, _)| i);
                    match low {
                        Some(i) if is_key_down(KeyCode::LeftShift) => BuildAction::Upgrade(i),
                        _ => BuildAction::Build(k),
                    }
                };
                let range_note = match k {
                    BuildingKind::CityHall => format!("  |  +{} travel range/lvl", self.w.p.travel_range_per_city_hall.round() as i32),
                    BuildingKind::Fort => format!("  |  +{} travel range/lvl", self.w.p.travel_range_per_fort.round() as i32),
                    _ => String::new(),
                };
                let tip = match self.w.build_cost(c, act) {
                    Ok(cost) => format!("Cost: {}{range_note}", fmt_cost(&cost)),
                    Err(e) => format!("{e}{range_note}"),
                };
                self.tooltip = Some((mouse, tip));
            }
            if k == BuildingKind::Farm {
                self.ui_rects.insert("bldg_farm", br);
            }
            if planning && self.button(br, &label) {
                if k == BuildingKind::CityHall || is_key_down(KeyCode::LeftShift) {
                    self.placing = None;
                    self.plan_building(c, k);
                } else {
                    self.placing = Some((c, k));
                    self.note(format!("Click a tile inside {}'s boundary to place {} (Right-click/Esc to cancel).", city.name, k.key().replace('_', " ")), false);
                }
            } else if !planning {
                draw_button(br, &label, false);
            }
            if pending > 0 {
                let a = 0.4 + 0.4 * (get_time() as f32 * 3.0).sin().abs();
                draw_rectangle_lines(br.x - 1.0, br.y - 1.0, br.w + 2.0, br.h + 2.0, 2.0, Color::new(1.0, 0.85, 0.3, a));
            }
            y += 24.0;
        }
        // Cancel pending build if any in this city
        if planning {
            if let Some(bid) = self.w.builds.iter().rev().find(|b| b.city == c).map(|b| b.id) {
                if self.button(Rect::new(r.x + 14.0, y + 2.0, r.w - 28.0, 22.0), "Cancel last planned build") {
                    self.placing = None;
                    self.w.cancel_build(bid);
                    self.note("Cancelled last planned build.", false);
                }
                y += 26.0;
            }
        }
        y += 8.0;
        let fort = self.w.max_train_level(c);
        self.train_level = self.train_level.clamp(1, fort.max(1));
        draw_text(&format!("Fort L{fort}   depot {}   queue {}", city.depot.len(), city.train_queue.iter().map(|o| o.n).sum::<u32>()), r.x + 14.0, y, 14.0, DIM);
        if planning && fort > 1 && self.button(Rect::new(r.x + r.w - 94.0, y - 14.0, 80.0, 20.0), &format!("Lv: L{}", self.train_level)) {
            self.train_level = if self.train_level >= fort { 1 } else { self.train_level + 1 };
        }
        y += 8.0;
        let bw = (r.w - 28.0 - 16.0) / 3.0;
        let kinds: Vec<FigKind> = if self.w.side_has_artillery(PLAYER) { vec![FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery] } else { vec![FigKind::Infantry, FigKind::Cavalry] };
        let tl = self.train_level;
        for (i, k) in kinds.into_iter().enumerate() {
            let br = Rect::new(r.x + 14.0 + i as f32 * (bw + 8.0), y + 2.0, bw, 24.0);
            if br.contains(mouse) {
                let mut cost = self.w.train_cost(PLAYER, k, tl);
                for v in &mut cost {
                    *v *= 5.0;
                }
                self.tooltip = Some((mouse, format!("5x L{tl} cost: {}", fmt_cost(&cost))));
            }
            let label = format!("+5 {}", match k { FigKind::Infantry => "inf", FigKind::Cavalry => "cav", _ => "art" });
            if planning && self.button(br, &label) {
                self.placing = None;
                match self.w.order_training(PLAYER, c, k, tl, 5) {
                    Ok(()) => self.note(format!("Ordered 5x L{tl} training at Fort."), false),
                    Err(e) => self.note(e, true),
                }
            }
        }
        y += 30.0;
        let half = (r.w - 36.0) / 2.0;
        if planning && self.button(Rect::new(r.x + 14.0, y, half, 26.0), "Train Settler") {
            self.placing = None;
            match self.w.build_settler(c) {
                Ok(_) => self.note("A Settler leaves the city.", false),
                Err(e) => self.note(e, true),
            }
        }
        if planning && self.button(Rect::new(r.x + 22.0 + half, y, half, 26.0), "Promote General") {
            self.placing = None;
            match self.w.promote_general(PLAYER, c, None, None) {
                Ok(_) => self.note("A soldier is promoted: new battalion raised.", false),
                Err(e) => self.note(e, true),
            }
        }
        y += 30.0;
        if planning && self.button(Rect::new(r.x + 14.0, y, half, 24.0), "Recruit Explorer") {
            self.placing = None;
            if self.w.recruit_explorer(c) {
                self.note("Explorer recruited in city.", false);
            } else {
                self.note("Cannot recruit explorer (need Tavern & stock).", true);
            }
        }
        // Build Road to nearest other friendly city, or Open Motherland Trade if coastal port
        let other_city = self.w.cities.iter().filter(|o| o.side == PLAYER && o.id != c).min_by_key(|o| (o.tile.0 - city.tile.0).abs() + (o.tile.1 - city.tile.1).abs()).map(|o| o.id);
        if planning {
            if let Some(oc) = other_city {
                let br = Rect::new(r.x + 22.0 + half, y, half, 24.0);
                if br.contains(mouse) {
                    if let Some((cost, days)) = self.w.road_estimate(PLAYER, c, oc) {
                        self.tooltip = Some((mouse, format!("Road ({days:.0}d): {}", fmt_cost(&cost))));
                    }
                }
                if self.button(br, "Build Road") {
                    self.placing = None;
                    match self.w.plan_road(PLAYER, c, oc) {
                        Ok(_) => self.note("Road project planned.", false),
                        Err(e) => self.note(e, true),
                    }
                }
            } else if self.w.usable_port(c) > 0 {
                if self.button(Rect::new(r.x + 22.0 + half, y, half, 24.0), "Motherland Trade") {
                    self.placing = None;
                    match self.w.open_route(PLAYER, RouteKind::Motherland, c, None, vec![], vec![]) {
                        Ok(_) => self.note("Motherland trade route opened.", false),
                        Err(e) => self.note(e, true),
                    }
                }
            }
        }
        if planning && self.w.city_under_attack(c) {
            y += 28.0;
            if self.button(Rect::new(r.x + 14.0, y, r.w - 28.0, 26.0), "EMERGENCY DRAFT!") {
                self.placing = None;
                match self.w.emergency_draft(c, 0) {
                    Some(_) => self.note("Emergency militia drafted!", false),
                    None => self.note("Emergency draft unavailable.", true),
                }
            }
        }
        // Garrisoned battalions inside this city (click to select and deploy out)
        let garrisoned: Vec<(u32, String, u32)> = self
            .w
            .battalions
            .iter()
            .filter(|b| b.side == PLAYER && b.tile == city.tile)
            .map(|b| (b.id, b.name.clone(), b.tooth()))
            .collect();
        if !garrisoned.is_empty() {
            y += 40.0;
            draw_text("Garrisoned Battalions (click to deploy):", r.x + 14.0, y, 14.0, art::GOLD_BRAID);
            y += 6.0;
            for (bid, bname, figs) in garrisoned {
                if y + 24.0 > r.y + r.h - 6.0 {
                    break;
                }
                if self.button(Rect::new(r.x + 14.0, y, r.w - 28.0, 22.0), &format!("{bname} ({figs} figs)")) {
                    self.select(Sel::Bat(bid));
                    self.note(format!("Selected {bname}. Click a tile to march out."), false);
                }
                y += 25.0;
            }
        }
    }

    fn draw_battle_modal(&mut self) {
        let Some(pb) = self.pending_battle.clone() else { return };
        let (sw, sh) = (screen_width(), screen_height());
        let r = Rect::new(sw / 2.0 - 340.0, sh / 2.0 - 200.0, 680.0, 400.0);
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.55));
        Self::panel(r, "BATTLE TRIGGERED - Command Decision");
        let ter = self.w.map.at(pb.tile);
        let role = if pb.att_side == PLAYER { "You are attacking" } else { "Enemy is attacking you" };
        draw_text(&format!("Day {} at ({},{}) [{:?}]  -  {role}", self.w.day, pb.tile.0, pb.tile.1, ter), r.x + 18.0, r.y + 56.0, 17.0, TEXT);

        let summarize = |side: usize| -> Vec<String> {
            let mut out = vec![];
            for &id in &pb.members {
                if let Some(b) = self.w.bat(id) {
                    if b.side == side {
                        out.push(format!(
                            "{} (Gen {} L{}) - {} inf, {} cav, {} art",
                            b.name,
                            b.general.name,
                            b.general.level,
                            b.count(FigKind::Infantry),
                            b.count(FigKind::Cavalry),
                            b.count(FigKind::Artillery)
                        ));
                    }
                }
            }
            out
        };
        let enemy_side = if pb.att_side == PLAYER { pb.def_side } else { pb.att_side };
        let mut y = r.y + 88.0;
        draw_text("Your Forces:", r.x + 18.0, y, 17.0, art::GOLD_BRAID);
        y += 22.0;
        for line in summarize(PLAYER).into_iter().take(3) {
            draw_text(&line, r.x + 24.0, y, 15.0, TEXT);
            y += 20.0;
        }
        y += 8.0;
        draw_text("Enemy Forces:", r.x + 18.0, y, 17.0, BAD);
        y += 22.0;
        for line in summarize(enemy_side).into_iter().take(3) {
            draw_text(&line, r.x + 24.0, y, 15.0, TEXT);
            y += 20.0;
        }

        // Decision buttons
        let by = r.y + r.h - 108.0;
        let half = (r.w - 44.0) / 2.0;
        if self.button(Rect::new(r.x + 18.0, by, half, 38.0), "Auto-Resolve (No Retreat)") {
            self.resolve_battle(Some(RetreatAt::Never), false);
            return;
        }
        if self.button(Rect::new(r.x + 26.0 + half, by, half, 38.0), "Auto-Resolve (Moderate)") {
            self.resolve_battle(Some(RetreatAt::Moderate), false);
            return;
        }
        let by2 = by + 48.0;
        let third = (r.w - 52.0) / 3.0;
        if self.button(Rect::new(r.x + 18.0, by2, third, 38.0), "Skirmish (Light)") {
            self.resolve_battle(Some(RetreatAt::Light), false);
            return;
        }
        if self.button(Rect::new(r.x + 26.0 + third, by2, third, 38.0), "Withdraw") {
            self.resolve_battle(None, true);
            return;
        }
        if self.button(Rect::new(r.x + 34.0 + third * 2.0, by2, third, 38.0), "Tactical Battle") {
            self.launch_tactical_battle(&pb);
        }
        if self.tactical.is_some() {
            let a = 0.6 + 0.4 * (get_time() as f32 * 3.0).sin().abs();
            draw_text("Battle in progress in the battle window... its outcome will be applied here.", r.x + 18.0, by - 14.0, 16.0, Color::new(1.0, 0.85, 0.3, a));
        }
        self.click = None; // modal
    }

    fn minimap_rect(&self) -> Rect {
        let (mw, mh) = (self.w.map.w, self.w.map.h);
        let cell = 3.5;
        let (w, h) = (mw as f32 * cell, mh as f32 * cell);
        Rect::new(14.0, screen_height() - h - 52.0, w, h)
    }

    fn draw_minimap(&mut self) {
        let (mw, mh) = (self.w.map.w, self.w.map.h);
        let cell = 3.5;
        let mr = self.minimap_rect();
        draw_rectangle(mr.x - 2.0, mr.y - 2.0, mr.w + 4.0, mr.h + 4.0, PANEL_BG);
        draw_rectangle_lines(mr.x - 2.0, mr.y - 2.0, mr.w + 4.0, mr.h + 4.0, 1.5, PANEL_EDGE);
        for y in 0..mh {
            for x in 0..mw {
                let col = match self.w.map.at((x, y)) {
                    Terrain::DeepOcean => Color::new(0.08, 0.16, 0.28, 1.0),
                    Terrain::CoastShallows => Color::new(0.16, 0.30, 0.42, 1.0),
                    Terrain::River => Color::new(0.18, 0.36, 0.55, 1.0),
                    Terrain::Grassland => Color::new(0.28, 0.42, 0.22, 1.0),
                    Terrain::Forest => Color::new(0.16, 0.30, 0.16, 1.0),
                    Terrain::Hills => Color::new(0.42, 0.38, 0.26, 1.0),
                    Terrain::Mountain => Color::new(0.45, 0.44, 0.46, 1.0),
                    Terrain::Desert => Color::new(0.68, 0.58, 0.36, 1.0),
                    Terrain::Tundra => Color::new(0.45, 0.48, 0.46, 1.0),
                    Terrain::Arctic => Color::new(0.75, 0.80, 0.84, 1.0),
                };
                draw_rectangle(mr.x + x as f32 * cell, mr.y + y as f32 * cell, cell, cell, col);
            }
        }
        for c in &self.w.cities {
            let col = if c.side == PLAYER { art::GOLD_BRAID } else { BAD };
            draw_rectangle(mr.x + c.tile.0 as f32 * cell - 1.5, mr.y + c.tile.1 as f32 * cell - 1.5, cell + 3.0, cell + 3.0, col);
        }
        for b in self.w.battalions.iter().filter(|b| b.side == PLAYER) {
            draw_circle(mr.x + (b.tile.0 as f32 + 0.5) * cell, mr.y + (b.tile.1 as f32 + 0.5) * cell, 2.5, Color::new(0.3, 0.9, 1.0, 1.0));
        }
        for s in self.w.settlers.iter().filter(|s| s.side == PLAYER) {
            draw_circle(mr.x + (s.tile.0 as f32 + 0.5) * cell, mr.y + (s.tile.1 as f32 + 0.5) * cell, 2.5, art::WHITE_WOOL);
        }
        // Click minimap to jump camera
        if self.take(mr) {
            let m = Vec2::from(mouse_position());
            let gx = ((m.x - mr.x) / cell).clamp(0.0, (mw - 1) as f32) as i32;
            let gy = ((m.y - mr.y) / cell).clamp(0.0, (mh - 1) as f32) as i32;
            self.cam.centre_on((gx, gy));
        }
    }

    fn draw_tooltip(&self) {
        let Some((pos, text)) = &self.tooltip else { return };
        let tw = measure_text(text, None, 15, 1.0).width + 16.0;
        let x = (pos.x - tw - 12.0).max(8.0);
        let y = (pos.y - 26.0).max(44.0);
        draw_rectangle(x, y, tw, 24.0, Color::new(0.08, 0.07, 0.06, 0.95));
        draw_rectangle_lines(x, y, tw, 24.0, 1.0, art::GOLD_BRAID);
        draw_text(text, x + 8.0, y + 17.0, 15.0, self.tooltip_col);
    }

    fn draw_report(&mut self) {
        let Some(lines) = self.report.clone() else { return };
        let (sw, sh) = (screen_width(), screen_height());
        let r = Rect::new(sw / 2.0 - 380.0, 80.0, 760.0, (sh - 160.0).min(110.0 + lines.len() as f32 * 20.0).max(220.0));
        let max_rows = ((r.h - 116.0) / 20.0).max(1.0) as usize;
        let max_scroll = lines.len().saturating_sub(max_rows);
        let wheel = mouse_wheel().1;
        if wheel != 0.0 {
            if wheel < 0.0 {
                self.report_scroll = (self.report_scroll + 2).min(max_scroll);
            } else {
                self.report_scroll = self.report_scroll.saturating_sub(2);
            }
        }
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.35));
        Self::panel(r, &format!("Despatches ({} lines)", lines.len()));
        let mut y = r.y + 56.0;
        for l in lines.iter().skip(self.report_scroll).take(max_rows) {
            draw_text(l, r.x + 16.0, y, 15.0, TEXT);
            y += 20.0;
        }
        if max_scroll > 0 {
            draw_text(&format!("Scroll {}/{} (mouse wheel)", self.report_scroll, max_scroll), r.x + 16.0, r.y + r.h - 24.0, 14.0, DIM);
        }
        if self.button(Rect::new(r.x + r.w - 170.0, r.y + r.h - 50.0, 150.0, 38.0), "Continue") || is_key_pressed(KeyCode::Enter) {
            self.close_report();
        }
        self.click = None; // modal
    }

    fn state_json(&self) -> String {
        let w = &self.w;
        let bats: Vec<String> = w
            .battalions
            .iter()
            .filter(|b| b.side == PLAYER)
            .map(|b| {
                let max_r = w.battalion_max_travel_range(b.id);
                let rem_r = w.battalion_remaining_travel(b.id);
                let orig = w
                    .battalion_travel_origin_city(b.id)
                    .map(|c| format!("\"{}\"", w.cities[c].name))
                    .unwrap_or("null".into());
                format!(
                    "{{\"id\":{},\"tile\":[{},{}],\"figs\":{},\"order\":\"{}\",\"max_range\":{},\"remaining_travel\":{},\"turn_tiles_moved\":{},\"range_origin\":{},\"xp\":{},\"range_lvl\":{}}}",
                    b.id,
                    b.tile.0,
                    b.tile.1,
                    b.tooth(),
                    order_name(&b.order.kind),
                    max_r,
                    rem_r,
                    b.turn_tiles_moved,
                    orig,
                    b.general.xp,
                    b.general.travel_range_level
                )
            })
            .collect();
        let stl: Vec<String> = w.settlers.iter().filter(|s| s.side == PLAYER).map(|s| format!("{{\"id\":{},\"tile\":[{},{}]}}", s.id, s.tile.0, s.tile.1)).collect();
        let arr = |s: &Stock| format!("[{}]", s.iter().map(|v| format!("{v:.1}")).collect::<Vec<_>>().join(","));
        let cities: Vec<String> = w
            .cities
            .iter()
            .map(|c| {
                let l = c.econ.ledger(false);
                let mut kinds: Vec<String> = vec![];
                for k in ALL_BUILDINGS {
                    let n = c.econ.buildings.iter().filter(|b| b.0 == k).count();
                    if n > 0 {
                        kinds.push(format!("\"{}\":{n}", k.key()));
                    }
                }
                format!(
                    "{{\"id\":{},\"side\":{},\"name\":\"{}\",\"tile\":[{},{}],\"ch\":{},\"auto_build\":{},\"buildings\":{},\"kinds\":{{{}}},\"pop\":{:.0},\"stock\":{},\"production\":{},\"net\":{},\"workforce\":{:.0},\"workers_needed\":{:.0}}}",
                    c.id, c.side, c.name, c.tile.0, c.tile.1, c.econ.ch, c.auto_build, c.econ.buildings.len(), kinds.join(","), c.econ.pop, arr(&c.econ.stock), arr(&l.production), arr(&l.net), l.workforce, l.workers_needed
                )
            })
            .collect();
        let placing = self
            .placing
            .map(|(c, k)| format!("{{\"city\":{c},\"kind\":\"{}\"}}", k.key()))
            .unwrap_or("null".into());
        format!(
            "{{\"screen\":\"campaign\",\"nation\":\"{}\",\"rival\":\"{}\",\"turn\":{},\"day\":{},\"phase\":\"{:?}\",\"report_open\":{},\"sel\":\"{:?}\",\"placing\":{},\"battalions\":[{}],\"settlers\":[{}],\"cities\":[{}],\"pending_builds\":{},\"winner\":{},\"msg\":\"{}\",\"msg_err\":{},\"auto_persist\":{},\"autoplan\":[{}],\"routes\":[{}]}}",
            self.nation.key(),
            self.rival.key(),
            w.turn,
            w.day,
            w.phase,
            self.report.is_some(),
            self.sel,
            placing,
            bats.join(","),
            stl.join(","),
            cities.join(","),
            w.builds.len(),
            w.metrics.winner.map(|x| x.to_string()).unwrap_or("null".into()),
            self.msg.replace('"', "'"),
            self.msg_err,
            self.auto_persist,
            self.autoplan_lines.iter().map(|l| format!("\"{}\"", l.replace('"', "'"))).collect::<Vec<_>>().join(","),
            w.routes
                .iter()
                .filter(|r| r.side == PLAYER)
                .map(|r| format!(
                    "{{\"id\":{},\"kind\":\"{:?}\",\"from\":{},\"cargo\":\"{:?}\",\"buy\":\"{:?}\",\"timer\":{},\"trip_days\":{},\"trips\":{},\"in_transit\":{},\"gold_due\":{:.0}}}",
                    r.id, r.kind, r.from, r.cargo, r.buy, r.timer, r.trip_days, r.trips, arr(&r.in_transit), r.gold_due
                ))
                .collect::<Vec<_>>()
                .join(",")
        )
    }

    fn handle(&mut self, req: &Request, shots: &mut Vec<(String, std::sync::mpsc::Sender<String>)>) -> Option<String> {
        let gi = |k: &str| req.s(k).and_then(|v| v.parse::<i32>().ok());
        let ok = |m: String| format!("{{\"result\":\"{}\"}}", m.replace('"', "'"));
        Some(match req.path.as_str() {
            "/state" => self.state_json(),
            "/click" => match (gi("x"), gi("y")) {
                (Some(x), Some(y)) => ok(self.click_tile((x, y), req.s("button") == Some("right"))),
                _ => "{\"error\":\"need x,y (grid)\"}".into(),
            },
            "/tile" => match (gi("x"), gi("y")) {
                (Some(x), Some(y)) if self.w.map.inside((x, y)) => format!("{{\"terrain\":\"{:?}\",\"site\":\"{}\"}}", self.w.map.at((x, y)), self.w.site_valid((x, y)).err().unwrap_or("ok".into())),
                _ => "{\"error\":\"bad tile\"}".into(),
            },
            "/found" => ok(self.found_city()),
            "/suggest_site" => match self.sel {
                Sel::Settler(id) => {
                    let from = self.w.settler(id).map(|s| s.tile).unwrap_or((0, 0));
                    match self.w.best_site(from, 6, &[]) {
                        Some(t) => format!("{{\"tile\":[{},{}]}}", t.0, t.1),
                        None => "{\"tile\":null}".into(),
                    }
                }
                _ => "{\"error\":\"select a settler\"}".into(),
            },
            "/build" => match (self.sel, req.s("kind").and_then(|k| ALL_BUILDINGS.iter().copied().find(|b| b.key() == k))) {
                (Sel::City(c), Some(k)) => ok(self.plan_building(c, k)),
                _ => "{\"error\":\"select a city; kind=farm|mill|...\"}".into(),
            },
            "/auto_plan" => {
                let r = self.auto_plan();
                format!("{{\"result\":\"{r}\",\"lines\":[{}]}}", self.autoplan_lines.iter().map(|l| format!("\"{}\"", l.replace('"', "'"))).collect::<Vec<_>>().join(","))
            }
            "/budget" => {
                let c = gi("city").map(|c| c as usize).or(match self.sel {
                    Sel::City(c) => Some(c),
                    _ => self.w.cities.iter().find(|c| c.side == PLAYER).map(|c| c.id),
                });
                match c.filter(|&c| c < self.w.cities.len()) {
                    Some(c) => self.budget_json(c),
                    None => "{\"error\":\"no city\"}".into(),
                }
            }
            // open a dialog: name=budget|army|close [&row=n] [&bat=id]
            "/dialog" => {
                let c = match self.sel {
                    Sel::City(c) => Some(c),
                    _ => self.w.cities.iter().find(|c| c.side == PLAYER).map(|c| c.id),
                };
                match (req.s("name"), c) {
                    (Some("close"), _) => {
                        self.budget = None;
                        self.army = None;
                        ok("closed".into())
                    }
                    (Some("budget"), Some(c)) => {
                        self.open_budget(c);
                        if let Some(r) = gi("row") {
                            self.budget = Some((c, (r as usize).min(5), 0.0));
                        }
                        ok("budget".into())
                    }
                    (Some("army"), Some(c)) => {
                        self.open_army(c);
                        if let Some(b) = gi("bat") {
                            self.army = Some((c, Some(b as u32)));
                        }
                        ok("army".into())
                    }
                    _ => "{\"error\":\"name=budget|army|close and a city of yours\"}".into(),
                }
            }
            "/battalion_new" => {
                let c = match self.sel {
                    Sel::City(c) => Some(c),
                    _ => self.w.cities.iter().find(|c| c.side == PLAYER).map(|c| c.id),
                };
                match c.map(|c| self.new_battalion(c)) {
                    Some(Ok(id)) => {
                        if let Some((ac, _)) = self.army {
                            self.army = Some((ac, Some(id)));
                        }
                        format!("{{\"id\":{id}}}")
                    }
                    Some(Err(e)) => format!("{{\"error\":\"{e}\"}}"),
                    None => "{\"error\":\"no city\"}".into(),
                }
            }
            // n > 0: depot -> battalion, n < 0: battalion -> depot
            "/battalion_assign" => {
                let k = match req.s("kind") {
                    Some("cavalry") => FigKind::Cavalry,
                    Some("artillery") => FigKind::Artillery,
                    _ => FigKind::Infantry,
                };
                match (gi("bat"), gi("n")) {
                    (Some(b), Some(n)) => ok(self.assign(b as u32, k, n)),
                    _ => "{\"error\":\"need bat, n (kind=infantry|cavalry|artillery)\"}".into(),
                }
            }
            "/battalion_attack" => match gi("bat") {
                Some(b) => ok(self.attack_nearest(b as u32)),
                None => "{\"error\":\"need bat\"}".into(),
            },
            "/save" => match self.save_game(req.s("path").unwrap_or(SAVE_PATH)) {
                Ok(m) => ok(m),
                Err(e) => format!("{{\"error\":\"{}\"}}", e.replace('"', "'")),
            },
            "/load" => match self.load_game(req.s("path").unwrap_or(SAVE_PATH)) {
                Ok(m) => ok(m),
                Err(e) => format!("{{\"error\":\"{}\"}}", e.replace('"', "'")),
            },
            "/tactical" => match self.pending_battle.clone() {
                Some(pb) => {
                    self.launch_tactical_battle(&pb);
                    format!("{{\"launched\":{},\"msg\":\"{}\"}}", self.tactical.is_some(), self.msg.replace('"', "'"))
                }
                None => "{\"error\":\"no battle\"}".into(),
            },
            "/resolve" => {
                if self.pending_battle.is_none() {
                    return Some("{\"error\":\"no battle\"}".into());
                }
                self.resolve_battle(Some(RetreatAt::Moderate), false);
                ok("resolved".into())
            }
            "/cancel_auto_plan" =>ok(self.cancel_auto_plan()),
            "/auto_persist" => {
                self.set_persist(req.s("on") != Some("0"));
                format!("{{\"auto_persist\":{},\"lines\":{}}}", self.auto_persist, self.autoplan_lines.len())
            }
            "/undo" => ok(if self.w.undo() { "undone".into() } else { "nothing to undo".into() }),
            "/select_bat" => match gi("id") {
                Some(id) if self.w.bat(id as u32).map(|b| b.side == PLAYER).unwrap_or(false) => {
                    self.select(Sel::Bat(id as u32));
                    ok("selected".into())
                }
                _ => "{\"error\":\"need id of one of your battalions\"}".into(),
            },
            "/screen_click" => match (req.f("x"), req.f("y")) {
                (Some(x), Some(y)) => {
                    if req.s("button") == Some("right") {
                        ok(self.click_tile((0, 0), true))
                    } else {
                        self.click = Some(vec2(x, y));
                        ok("clicked".into())
                    }
                }
                _ => "{\"error\":\"need x,y (screen px)\"}".into(),
            },
            "/grid_to_screen" => match (req.f("x"), req.f("y")) {
                (Some(x), Some(y)) => {
                    let p = self.cam.to_screen(vec2(x, y));
                    format!("{{\"x\":{:.1},\"y\":{:.1}}}", p.x, p.y)
                }
                _ => "{\"error\":\"need x,y (grid)\"}".into(),
            },
            "/ui" => {
                let mut entries: Vec<String> = self
                    .ui_rects
                    .iter()
                    .map(|(k, r)| {
                        format!(
                            "\"{k}\":{{\"x\":{:.0},\"y\":{:.0},\"w\":{:.0},\"h\":{:.0},\"cx\":{:.0},\"cy\":{:.0}}}",
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            r.x + r.w * 0.5,
                            r.y + r.h * 0.5
                        )
                    })
                    .collect();
                entries.sort();
                format!("{{{}}}", entries.join(","))
            },
            "/menu" => {
                self.placing = None;
                self.return_to_menu = true;
                ok("menu".into())
            }
            // same as picking a building in the city panel, then clicking tile x,y
            "/place" => match (self.sel, req.s("kind").and_then(|k| ALL_BUILDINGS.iter().copied().find(|b| b.key() == k)), gi("x"), gi("y")) {
                (Sel::City(c), Some(k), Some(x), Some(y)) => {
                    self.placing = Some((c, k));
                    let r = self.click_tile((x, y), false);
                    self.placing = None;
                    ok(r)
                }
                _ => "{\"error\":\"select a city; kind=farm|...; x,y\"}".into(),
            },
            "/train" => match self.sel {
                Sel::City(c) => {
                    let k = match req.s("kind") {
                        Some("cavalry") => FigKind::Cavalry,
                        Some("artillery") => FigKind::Artillery,
                        _ => FigKind::Infantry,
                    };
                    ok(match self.w.order_training(PLAYER, c, k, 1, gi("n").unwrap_or(5).max(1) as u32) {
                        Ok(()) => "ordered".into(),
                        Err(e) => e,
                    })
                }
                _ => "{\"error\":\"select a city\"}".into(),
            },
            "/auto_build" => match self.sel {
                Sel::City(c) => {
                    let on = req.s("on").map(|v| v != "0").unwrap_or(!self.w.cities[c].auto_build);
                    self.w.cities[c].auto_build = on;
                    format!("{{\"auto_build\":{on}}}")
                }
                _ => "{\"error\":\"select a city\"}".into(),
            },
            "/end_turn" => {
                let res = self.end_turn();
                if req.s("sync") == Some("1") && self.turn_exec.is_some() && self.pending_battle.is_none() && self.report.is_none() {
                    ok(self.skip_execution())
                } else {
                    ok(res)
                }
            }
            "/skip_exec" => ok(self.skip_execution()),
            "/report" => format!("[{}]", self.report.clone().unwrap_or_default().iter().map(|l| format!("\"{}\"", l.replace('"', "'"))).collect::<Vec<_>>().join(",")),
            "/close_report" => {
                self.close_report();
                ok("closed".into())
            }
            "/ascii" => format!("{{\"map\":\"{}\"}}", self.w.ascii(Some(PLAYER)).replace('\n', "\\n")),
            "/centre" => match (gi("x"), gi("y")) {
                (Some(x), Some(y)) => {
                    self.cam.centre_on((x, y));
                    ok("ok".into())
                }
                _ => "{\"error\":\"need x,y\"}".into(),
            },
            "/screenshot" => {
                shots.push((req.s("path").unwrap_or("campaign.png").to_string(), req.reply.clone()));
                return None;
            }
            _ => "{\"error\":\"unknown endpoint\"}".into(),
        })
    }
}

fn draw_building_icon(p: Vec2, z: f32, k: BuildingKind, pending: bool, time: f32) {
    let rad = (9.0 * z).clamp(6.0, 13.0);
    let (bg, tag) = match k {
        BuildingKind::Housing => (Color::new(0.55, 0.42, 0.28, 0.92), "H"),
        BuildingKind::Farm => (Color::new(0.32, 0.56, 0.22, 0.92), "F"),
        BuildingKind::Mill => (Color::new(0.48, 0.36, 0.20, 0.92), "M"),
        BuildingKind::MetalMine => (Color::new(0.36, 0.40, 0.48, 0.92), "Fe"),
        BuildingKind::GoldMine => (Color::new(0.76, 0.60, 0.16, 0.92), "Au"),
        BuildingKind::Commerce => (Color::new(0.24, 0.50, 0.58, 0.92), "$"),
        BuildingKind::Fort => (Color::new(0.58, 0.22, 0.20, 0.92), "Ft"),
        BuildingKind::PowderMill => (Color::new(0.30, 0.26, 0.28, 0.92), "Pw"),
        BuildingKind::WarCollege => (Color::new(0.46, 0.22, 0.48, 0.92), "WC"),
        BuildingKind::Tavern => (Color::new(0.62, 0.38, 0.18, 0.92), "Tv"),
        BuildingKind::Port => (Color::new(0.18, 0.38, 0.66, 0.92), "Pt"),
        BuildingKind::Culture => (Color::new(0.64, 0.34, 0.52, 0.92), "Cu"),
        BuildingKind::CityHall => (Color::new(0.72, 0.58, 0.22, 0.92), "CH"),
    };
    let fill = if pending {
        let pulse = 0.55 + 0.45 * (time * 4.0).sin().abs();
        Color::new(bg.r, bg.g, bg.b, 0.55 * pulse)
    } else {
        bg
    };
    let edge = if pending {
        Color::new(1.0, 0.88, 0.30, 0.95)
    } else {
        PANEL_EDGE
    };
    draw_circle(p.x, p.y, rad, fill);
    draw_circle_lines(p.x, p.y, rad, if pending { 2.0 } else { 1.2 }, edge);
    let fs = (rad * 1.25).clamp(10.0, 15.0);
    let tw = measure_text(tag, None, fs as u16, 1.0).width;
    draw_text(tag, p.x - tw * 0.5, p.y + fs * 0.34, fs, art::WHITE_WOOL);
}

fn fmt_cost(cost: &Stock) -> String {
    let parts: Vec<String> = (0..5)
        .filter(|&i| cost[i] > 0.01)
        .map(|i| format!("{} {:.0}", RESOURCE_KEYS[i], cost[i]))
        .collect();
    if parts.is_empty() { "free".into() } else { parts.join(", ") }
}

fn order_name(k: &OrderKind) -> &'static str {
    match k {
        OrderKind::Move { .. } => "move",
        OrderKind::MoveAndHold { .. } => "move & hold",
        OrderKind::Hold => "hold",
        OrderKind::Garrison { .. } => "garrison",
        OrderKind::Patrol { .. } => "patrol",
        OrderKind::Intercept { .. } => "intercept",
        OrderKind::Retreat { .. } => "retreat",
        OrderKind::Explore { .. } => "explore",
        OrderKind::DetachExplorers { .. } => "detach explorers",
        OrderKind::Rejoin { .. } => "rejoin",
    }
}

/// Period-flavoured city names for the player's nation.
fn city_name(n: Nation, i: usize) -> String {
    let names: &[&str] = match n {
        Nation::Spain => &["San Miguel", "Santa Fe", "Villa Rica", "San Agustin", "Nueva Cadiz", "Puerto Real"],
        Nation::Portugal => &["Sao Jorge", "Vila Nova", "Santa Cruz", "Porto Seguro", "Nossa Senhora", "Sao Luis"],
        Nation::Britain => &["Jamestown", "Port Royal", "New Bristol", "Charlestown", "Fort George", "Kingsbury"],
        Nation::France => &["Port-Louis", "Saint-Pierre", "Fort Royal", "Ville-Marie", "Beauport", "Sainte-Anne"],
        Nation::Dutch => &["Nieuw Haarlem", "Fort Oranje", "Willemstad", "Nieuw Zeeland", "Beverwijck", "Zuidhaven"],
        Nation::Natives => &["Great Lodge", "River Camp", "Eagle Rock", "Pine Hollow", "Bear Valley", "Long Lake"],
    };
    names.get(i).map(|s| s.to_string()).unwrap_or_else(|| format!("Colony {}", i + 1))
}

fn draw_dashed_seg(a: Vec2, b: Vec2, dash: f32, gap: f32, width: f32, col: Color) {
    let len = a.distance(b);
    if len < 0.5 {
        return;
    }
    let dir = (b - a) / len;
    let period = dash + gap;
    let mut d = 0.0;
    while d < len {
        let e = (d + dash).min(len);
        let (p0, p1) = (a + dir * d, a + dir * e);
        draw_line(p0.x, p0.y, p1.x, p1.y, width, col);
        d += period;
    }
}

fn wrap_text(text: &str, font_size: u16, max_w: f32) -> Vec<String> {
    let mut lines = vec![];
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && measure_text(&cand, None, font_size, 1.0).width > max_w {
            lines.push(cur);
            cur = word.to_string();
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Run the campaign map for the chosen nation and enemy nation. Returns when the player chooses Menu.
pub async fn run(rx: &Receiver<Request>, nation: Nation, enemy_nation: Nation, load: bool) {
    let mut g = Game::new(nation, enemy_nation);
    if load {
        if let Err(e) = g.load_game(SAVE_PATH) {
            g.note(format!("Could not load the saved game ({e}); a new campaign started."), true);
        }
    }
    while get_char_pressed().is_some() {}
    let mut drag_last: Option<Vec2> = None;
    let mut first_frame = true;
    let mut suppress_clicks = true;
    loop {
        let dt = get_frame_time().min(0.05);
        let time = get_time() as f32;
        let mouse = Vec2::from(mouse_position());
        g.click = None;
        let mut shots = vec![];
        while let Ok(req) = rx.try_recv() {
            if let Some(out) = g.handle(&req, &mut shots) {
                let _ = req.reply.send(out);
            }
        }
        // camera
        let pan = 700.0 * dt;
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
            g.cam.offset.x += pan;
        }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
            g.cam.offset.x -= pan;
        }
        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
            g.cam.offset.y += pan;
        }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
            g.cam.offset.y -= pan;
        }
        let wheel = mouse_wheel().1;
        if wheel != 0.0 && g.report.is_none() && g.pending_battle.is_none() && !g.dialog_open() {
            let before = g.cam.to_grid(mouse);
            g.cam.zoom = (g.cam.zoom * if wheel > 0.0 { 1.1 } else { 1.0 / 1.1 }).clamp(0.3, 1.6);
            let after = g.cam.to_screen(before);
            g.cam.offset += mouse - after;
        }
        if is_mouse_button_down(MouseButton::Middle) {
            if let Some(l) = drag_last {
                g.cam.offset += mouse - l;
            }
            drag_last = Some(mouse);
        } else {
            drag_last = None;
        }
        let left_pressed = is_mouse_button_pressed(MouseButton::Left);
        let right_pressed = is_mouse_button_pressed(MouseButton::Right);
        let any_down = is_mouse_button_down(MouseButton::Left) || is_mouse_button_down(MouseButton::Right);
        let right = if first_frame || suppress_clicks {
            g.click = None;
            false
        } else {
            if left_pressed {
                g.click = Some(mouse);
            }
            right_pressed
        };

        // a tactical battle in the battle program: pick up its outcome when it is written
        if g.tactical.is_some() {
            g.poll_tactical();
        }
        // Incremental Execution Phase: step 1 simultaneous round when previous animations settle
        if g.report.is_none() && g.pending_battle.is_none() {
            if !g.anim_busy() && g.turn_exec.is_some() {
                g.step_execution();
            }
            if g.pending_battle.is_none() && g.report.is_none() {
                g.update_anim(dt);
            }
        }
        clear_background(Color::new(0.06, 0.07, 0.09, 1.0));
        g.draw_map(time);
        // a dialog/modal on top owns the click: the HUD underneath must not see it
        let has_modal = g.dialog_open() || g.pending_battle.is_some() || g.report.is_some();
        let dialog_click = if has_modal { g.click.take() } else { None };
        g.draw_hud();
        if has_modal {
            g.click = dialog_click;
        }
        g.draw_budget();
        g.draw_army();
        g.draw_battle_modal();
        g.draw_report();
        // a click no widget took goes to the map
        if let Some(c) = g.click.take() {
            let t = g.cam.tile(c);
            let r = g.click_tile(t, false);
            if r == "nothing selected" {
                g.note("Select a unit or city first.", false);
            }
        }
        if right && g.report.is_none() && g.pending_battle.is_none() && !g.dialog_open() {
            g.click_tile((0, 0), true);
        }
        if !first_frame && g.turn_exec.is_some() && g.pending_battle.is_none() && g.report.is_none() && !g.dialog_open() {
            if is_key_pressed(KeyCode::Space) {
                g.skip_execution();
            }
        }
        if !first_frame && g.planning() && !g.dialog_open() {
            if is_key_pressed(KeyCode::Escape) && g.placing.is_some() {
                g.placing = None;
                g.note("Building placement cancelled.", false);
            }
            if is_key_pressed(KeyCode::F) {
                g.found_city();
            }
            if is_key_pressed(KeyCode::Tab) {
                g.cycle_selection();
            }
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            if ctrl && is_key_pressed(KeyCode::Z) && g.w.undo() {
                g.note("Undid last planning action.", false);
            }
            if ctrl && is_key_pressed(KeyCode::Y) && g.w.redo() {
                g.note("Redid planning action.", false);
            }
        }
        if !shots.is_empty() {
            let img = get_screen_data();
            for (path, reply) in shots.drain(..) {
                img.export_png(&path);
                let _ = reply.send(format!("{{\"saved\":\"{}\"}}", path.replace('\\', "/")));
            }
        }
        if g.return_to_menu {
            loop {
                next_frame().await;
                if !is_mouse_button_down(MouseButton::Left) && !is_mouse_button_down(MouseButton::Right) {
                    break;
                }
            }
            return;
        }
        if suppress_clicks && !any_down && !left_pressed && !right_pressed {
            suppress_clicks = false;
        }
        first_frame = false;
        next_frame().await;
    }
}
