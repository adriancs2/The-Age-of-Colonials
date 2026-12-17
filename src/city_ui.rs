//! City-building UI: resource bar, tick buttons, build menu, building info panel,
//! and the [Variables] dialog. Same look as ui.rs (Setup / Settings).
use crate::art::*;
use crate::city::{cost_label, City};
use crate::economy::{spec, BuildingKind, EconParams, ALL_BUILDINGS, MAX_LEVEL, RESOURCE_KEYS};
use crate::ui::{draw_button, ERROR, PANEL_BG, PANEL_EDGE, TEXT};
use macroquad::prelude::*;

/// What the main loop should do after UI input.
pub enum Action {
    Tick(u32),
    Reset,
    Upgrade(i32, i32),
    Apply(EconParams),
}

/// Build menu order: City Hall first, then the rest.
pub fn menu_kinds() -> Vec<BuildingKind> {
    use BuildingKind::*;
    vec![CityHall, Housing, Farm, Mill, MetalMine, GoldMine, Commerce, Fort, PowderMill, WarCollege, Tavern, Port, Culture]
}

pub fn tick_rect() -> Rect {
    Rect::new(screen_width() - 516.0, 54.0, 110.0, 32.0)
}
pub fn tick10_rect() -> Rect {
    Rect::new(screen_width() - 400.0, 54.0, 60.0, 32.0)
}
pub fn reset_rect() -> Rect {
    Rect::new(screen_width() - 334.0, 54.0, 196.0, 32.0)
}
pub fn vars_rect() -> Rect {
    Rect::new(screen_width() - 132.0, 54.0, 116.0, 32.0)
}
pub fn menu_rect(i: usize) -> Rect {
    Rect::new(10.0, 96.0 + i as f32 * 41.0, 220.0, 38.0)
}
pub fn info_rect() -> Rect {
    Rect::new(screen_width() - 436.0, screen_height() - 276.0, 420.0, 260.0)
}
pub fn upgrade_rect() -> Rect {
    let p = info_rect();
    Rect::new(p.x + 16.0, p.y + p.h - 46.0, 150.0, 34.0)
}
pub fn info_close_rect() -> Rect {
    let p = info_rect();
    Rect::new(p.x + p.w - 30.0, p.y + 6.0, 24.0, 24.0)
}

pub struct CityUi {
    pub build: Option<BuildingKind>,
    pub selected: Option<(i32, i32)>,
    pub msg: Option<(String, f32, bool)>, // text, time left, is_error
    pub vars: VarsDialog,
}

impl CityUi {
    pub fn new() -> Self {
        CityUi { build: None, selected: None, msg: None, vars: VarsDialog::new() }
    }

    pub fn say(&mut self, s: impl Into<String>, err: bool) {
        self.msg = Some((s.into(), 3.0, err));
    }

    /// Clicks on city widgets. Returns unconsumed clicks and actions.
    pub fn handle(&mut self, clicks: Vec<(Vec2, bool)>, params: &EconParams) -> (Vec<(Vec2, bool)>, Vec<Action>) {
        let mut rest = vec![];
        let mut acts = vec![];
        for (pos, right) in clicks {
            if right {
                if self.build.is_some() {
                    self.build = None; // right click cancels build mode
                    continue;
                }
                rest.push((pos, right));
                continue;
            }
            if tick_rect().contains(pos) {
                acts.push(Action::Tick(1));
            } else if tick10_rect().contains(pos) {
                acts.push(Action::Tick(10));
            } else if reset_rect().contains(pos) {
                acts.push(Action::Reset);
            } else if vars_rect().contains(pos) {
                self.vars.open_with(params);
            } else if let Some(i) = (0..menu_kinds().len()).find(|&i| menu_rect(i).contains(pos)) {
                let k = menu_kinds()[i];
                self.build = if self.build == Some(k) { None } else { Some(k) };
                self.selected = None;
            } else if self.selected.is_some() && info_rect().contains(pos) {
                if upgrade_rect().contains(pos) {
                    let (x, y) = self.selected.unwrap();
                    acts.push(Action::Upgrade(x, y));
                } else if info_close_rect().contains(pos) {
                    self.selected = None;
                }
            } else {
                rest.push((pos, right));
            }
        }
        (rest, acts)
    }

    pub fn draw(&mut self, city: &City, params: &EconParams, dt: f32) {
        let mouse = Vec2::from(mouse_position());
        let modal = self.vars.open;
        let hov = |r: Rect| !modal && r.contains(mouse);
        let l = city.ledger(params);

        // resource bar
        let bar = Rect::new(450.0, 10.0, screen_width() - 450.0 - 132.0, 36.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.08, 0.07, 0.06, 0.82));
        draw_rectangle_lines(bar.x, bar.y, bar.w, bar.h, 1.0, with_alpha(PANEL_EDGE, 0.6));
        let mut x = bar.x + 10.0;
        let names = ["Wood", "Metal", "Gold", "Food", "Goods"];
        for i in 0..5 {
            let n = l.net[i];
            let s = format!("{} {}", names[i], amount(city.stock[i]));
            draw_text(&s, x, bar.y + 17.0, 17.0, TEXT);
            let ns = format!("{}{:.1}", if n >= 0.0 { "+" } else { "" }, n);
            let nc = if n >= 0.0 { Color::new(0.55, 0.72, 0.45, 1.0) } else { ERROR };
            draw_text(&ns, x, bar.y + 31.0, 13.0, nc);
            x += measure_text(&s, None, 17, 1.0).width.max(70.0) + 12.0;
        }
        let pop = format!("Pop {}/{}", amount(city.pop), amount(city.capacity(params)));
        draw_text(&pop, x, bar.y + 17.0, 17.0, TEXT);
        let mig = format!("{}{:.1}/tick", if city.last_migration >= 0.0 { "+" } else { "" }, city.last_migration);
        draw_text(&mig, x, bar.y + 31.0, 13.0, with_alpha(TEXT, 0.7));
        x += measure_text(&pop, None, 17, 1.0).width + 16.0;
        let wk = format!("Workers {}/{}", amount(l.workers_needed), amount(l.workforce));
        draw_text(&wk, x, bar.y + 17.0, 17.0, if l.workers_needed > l.workforce { ERROR } else { TEXT });
        draw_text("needed / available", x, bar.y + 31.0, 13.0, with_alpha(TEXT, 0.6));
        x += measure_text(&wk, None, 17, 1.0).width + 16.0;
        draw_text(&format!("Tick {}", city.tick), x, bar.y + 17.0, 17.0, shade(GOLD_BRAID, 0.25));
        draw_text(&format!("City Hall L{}", city.ch_level()), x, bar.y + 31.0, 13.0, with_alpha(TEXT, 0.7));

        draw_button(tick_rect(), "Next tick", hov(tick_rect()));
        draw_button(tick10_rect(), "x10", hov(tick10_rect()));
        draw_button(reset_rect(), "Clear all & reset", hov(reset_rect()));
        draw_button(vars_rect(), "Variables", hov(vars_rect()));

        // build menu
        let has_hall = city.hall().is_some();
        for (i, k) in menu_kinds().into_iter().enumerate() {
            let r = menu_rect(i);
            let active = self.build == Some(k);
            let enabled = if k == BuildingKind::CityHall { !has_hall } else { has_hall };
            let bg = if active {
                Color::new(0.42, 0.33, 0.18, 0.96)
            } else if hov(r) {
                Color::new(0.30, 0.25, 0.17, 0.95)
            } else {
                Color::new(0.18, 0.15, 0.11, 0.90)
            };
            draw_rectangle(r.x, r.y, r.w, r.h, bg);
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if active { 2.0 } else { 1.0 }, PANEL_EDGE);
            let tc = if enabled { TEXT } else { with_alpha(TEXT, 0.45) };
            draw_text(spec(k).name, r.x + 8.0, r.y + 16.0, 18.0, tc);
            let c = cost_label(&params.cost_to_level(k, 1));
            draw_text(&c, r.x + 8.0, r.y + 32.0, 13.0, with_alpha(tc, 0.75));
        }
        let hint = if self.build.is_some() { "Click a tile to place. Right click cancels." } else { "Build: pick a building, then a tile." };
        draw_text(hint, 12.0, menu_rect(menu_kinds().len()).y + 14.0, 14.0, with_alpha(TEXT, 0.7));

        // info panel
        if let Some((gx, gy)) = self.selected {
            if let Some(i) = city.at(gx, gy) {
                let b = &city.buildings[i];
                let p = info_rect();
                draw_rectangle(p.x + 5.0, p.y + 6.0, p.w, p.h, Color::new(0.0, 0.0, 0.0, 0.3));
                draw_rectangle(p.x, p.y, p.w, p.h, PANEL_BG);
                draw_rectangle_lines(p.x, p.y, p.w, p.h, 1.5, PANEL_EDGE);
                draw_text(&format!("{}  (level {})", spec(b.kind).name, b.level), p.x + 16.0, p.y + 26.0, 22.0, shade(GOLD_BRAID, 0.25));
                draw_button(info_close_rect(), "x", hov(info_close_rect()));
                let sp = spec(b.kind);
                let mut lines = vec![format!("Tile ({}, {})  land: {:?}", gx, gy, b.own)];
                lines.push(format!("Workers: {:.0} needed, staffed {:.0}%", params.workers_needed(b.kind, b.level), l.staffing[i] * 100.0));
                match sp.produces {
                    Some(r) => {
                        lines.push(format!("Output: {:.1} {} / tick", l.output[i], RESOURCE_KEYS[r.idx()]));
                        lines.push(format!("Land modifier: x{:.2}", b.land_mod(params)));
                    }
                    None if b.kind == BuildingKind::Housing => lines.push(format!("Houses {:.0} people", params.housing_cap[b.level as usize])),
                    None if b.kind == BuildingKind::CityHall => lines.push(format!("City radius {} tiles", params.radius(b.level))),
                    None => lines.push("Produces no resources".into()),
                }
                let up = params.bp(b.kind).upkeep_per_level.map(|v| v * b.level as f32);
                lines.push(format!("Upkeep: {}", cost_label(&up).replace("free", "none")));
                let block = city.upgrade_block(params, i);
                if b.level < MAX_LEVEL {
                    let c = params.cost_to_level(b.kind, b.level + 1);
                    lines.push(format!("Upgrade to L{}: {}", b.level + 1, cost_label(&c)));
                    if b.kind == BuildingKind::CityHall {
                        lines.push(format!("Requires population {:.0}", params.city_hall_pop_req[b.level as usize + 1]));
                    }
                }
                for (j, s) in lines.iter().enumerate() {
                    draw_text(s, p.x + 16.0, p.y + 52.0 + j as f32 * 20.0, 16.0, TEXT);
                }
                let ur = upgrade_rect();
                draw_button(ur, "Upgrade", hov(ur) && block.is_none());
                if block.is_some() {
                    draw_rectangle(ur.x, ur.y, ur.w, ur.h, Color::new(0.1, 0.09, 0.08, 0.5));
                }
                if let Some(e) = block {
                    draw_text(&e, p.x + 16.0, ur.y - 8.0, 15.0, ERROR);
                }
            } else {
                self.selected = None;
            }
        }

        // message toast
        if let Some((m, t, err)) = self.msg.as_mut() {
            let m = m.as_str();
            let w = measure_text(m, None, 20, 1.0).width + 30.0;
            let r = Rect::new((screen_width() - w) / 2.0, 100.0, w, 34.0);
            let a = t.min(1.0);
            draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.10, 0.08, 0.07, 0.9 * a));
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, with_alpha(if *err { ERROR } else { PANEL_EDGE }, a));
            draw_text(m, r.x + 15.0, r.y + 23.0, 20.0, with_alpha(if *err { ERROR } else { TEXT }, a));
            *t -= dt;
            if *t <= 0.0 {
                self.msg = None;
            }
        }
    }
}

/// Compact number for the resource bar: 950, 12.3k, 8.8M.
fn amount(v: f32) -> String {
    let a = v.abs();
    if a >= 1.0e6 {
        format!("{:.1}M", v / 1.0e6)
    } else if a >= 1.0e4 {
        format!("{:.1}k", v / 1.0e3)
    } else {
        format!("{:.0}", v)
    }
}

// ---------------------------------------------------------------- Variables dialog

enum Row {
    Header(String),
    Field(usize),
}

pub struct VarsDialog {
    pub open: bool,
    pub keys: Vec<String>,
    pub texts: Vec<String>,
    rows: Vec<Row>,
    pub focus: Option<usize>,
    pub fresh: bool,
    pub scroll: f32,
    pub error: Option<String>,
    bad: Option<usize>,
}

const ROW_H: f32 = 28.0;

fn vpanel() -> Rect {
    let (w, h) = (760.0, (screen_height() - 80.0).min(780.0));
    Rect::new(((screen_width() - w) / 2.0).round(), ((screen_height() - h) / 2.0).round(), w, h)
}
fn vlist(p: Rect) -> Rect {
    Rect::new(p.x + 16.0, p.y + 56.0, p.w - 32.0, p.h - 56.0 - 70.0)
}
pub fn vapply_rect() -> Rect {
    let p = vpanel();
    Rect::new(p.x + p.w - 232.0, p.y + p.h - 52.0, 100.0, 36.0)
}
pub fn vcancel_rect() -> Rect {
    let p = vpanel();
    Rect::new(p.x + p.w - 120.0, p.y + p.h - 52.0, 100.0, 36.0)
}
pub fn vdefaults_rect() -> Rect {
    let p = vpanel();
    Rect::new(p.x + p.w - 344.0, p.y + p.h - 52.0, 100.0, 36.0)
}

fn fmt_num(v: f32) -> String {
    format!("{v}")
}

impl VarsDialog {
    pub fn new() -> Self {
        VarsDialog { open: false, keys: vec![], texts: vec![], rows: vec![], focus: None, fresh: false, scroll: 0.0, error: None, bad: None }
    }

    fn fill(&mut self, params: &EconParams) {
        self.keys.clear();
        self.texts.clear();
        self.rows.clear();
        let mut group = String::new();
        for (g, k, v) in params.entries() {
            if g != group {
                self.rows.push(Row::Header(g.clone()));
                group = g;
            }
            self.rows.push(Row::Field(self.keys.len()));
            self.keys.push(k);
            self.texts.push(fmt_num(v));
        }
    }

    pub fn open_with(&mut self, params: &EconParams) {
        self.fill(params);
        self.open = true;
        self.focus = None;
        self.scroll = 0.0;
        self.error = None;
        self.bad = None;
    }

    fn max_scroll(&self) -> f32 {
        (self.rows.len() as f32 * ROW_H - vlist(vpanel()).h).max(0.0)
    }

    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).clamp(0.0, self.max_scroll());
    }

    fn row_of(&self, field: usize) -> usize {
        self.rows.iter().position(|r| matches!(r, Row::Field(f) if *f == field)).unwrap_or(0)
    }

    fn ensure_visible(&mut self, field: usize) {
        let y = self.row_of(field) as f32 * ROW_H;
        let h = vlist(vpanel()).h;
        if y < self.scroll {
            self.scroll = y;
        } else if y + ROW_H > self.scroll + h {
            self.scroll = y + ROW_H - h;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn input_rect(&self, row: usize) -> Rect {
        let l = vlist(vpanel());
        Rect::new(l.x + l.w - 150.0, l.y + row as f32 * ROW_H - self.scroll + 2.0, 130.0, ROW_H - 4.0)
    }

    fn validate(&mut self, base: &EconParams) -> Option<EconParams> {
        let mut p = base.clone();
        for i in 0..self.keys.len() {
            let t = self.texts[i].trim();
            let err = match t.parse::<f32>() {
                Ok(v) if v.is_finite() && v >= 0.0 && !t.ends_with('.') => p.set(&self.keys[i], v).err(),
                _ => Some(format!("{}: enter a number >= 0", self.keys[i])),
            };
            if let Some(e) = err {
                self.error = Some(e);
                self.bad = Some(i);
                self.focus = Some(i);
                self.fresh = true;
                self.ensure_visible(i);
                return None;
            }
        }
        Some(p)
    }

    fn type_char(&mut self, c: char) {
        let Some(i) = self.focus else { return };
        if !(c.is_ascii_digit() || c == '.') {
            return;
        }
        let mut t = if self.fresh { String::new() } else { self.texts[i].clone() };
        self.fresh = false;
        if c == '.' && t.contains('.') {
            return;
        }
        if t.len() >= 12 {
            return;
        }
        t.push(c);
        self.texts[i] = t;
        self.error = None;
        self.bad = None;
    }

    /// Modal: consumes every click. Returns Some(params) when applied.
    pub fn handle(&mut self, clicks: Vec<(Vec2, bool)>, params: &EconParams, api_chars: Vec<char>, api_keys: Vec<String>, wheel: f32) -> Option<EconParams> {
        let mut out = None;
        let mut chars = api_chars;
        while let Some(c) = get_char_pressed() {
            chars.push(c);
        }
        let mut keys = api_keys;
        if is_key_pressed(KeyCode::Backspace) { keys.push("backspace".into()); }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) { keys.push("enter".into()); }
        if is_key_pressed(KeyCode::Escape) { keys.push("escape".into()); }
        if is_key_pressed(KeyCode::Tab) { keys.push("tab".into()); }
        if is_key_pressed(KeyCode::PageDown) { keys.push("pagedown".into()); }
        if is_key_pressed(KeyCode::PageUp) { keys.push("pageup".into()); }
        if wheel != 0.0 {
            self.scroll_by(-wheel.signum() * ROW_H * 3.0);
        }
        for c in chars {
            self.type_char(c);
        }
        let page = vlist(vpanel()).h - ROW_H;
        for k in keys {
            if !self.open { break; }
            match k.as_str() {
                "backspace" => {
                    if let Some(i) = self.focus {
                        if self.fresh { self.texts[i].clear(); } else { self.texts[i].pop(); }
                        self.fresh = false;
                    }
                }
                "tab" => {
                    let n = self.keys.len();
                    let i = self.focus.map(|i| (i + 1) % n).unwrap_or(0);
                    self.focus = Some(i);
                    self.fresh = true;
                    self.ensure_visible(i);
                }
                "enter" => {
                    if let Some(p) = self.validate(params) {
                        out = Some(p);
                        self.open = false;
                    }
                }
                "escape" => self.open = false,
                "pagedown" => self.scroll_by(page),
                "pageup" => self.scroll_by(-page),
                _ => {}
            }
        }
        let list = vlist(vpanel());
        for (pos, right) in clicks {
            if right || !self.open { continue; }
            if vapply_rect().contains(pos) {
                if let Some(p) = self.validate(params) {
                    out = Some(p);
                    self.open = false;
                }
            } else if vcancel_rect().contains(pos) {
                self.open = false;
            } else if vdefaults_rect().contains(pos) {
                self.fill(&EconParams::default());
                self.error = None;
                self.bad = None;
            } else if list.contains(pos) {
                let hit = self.rows.iter().enumerate().find_map(|(ri, r)| match r {
                    Row::Field(f) if self.input_rect(ri).contains(pos) => Some(*f),
                    _ => None,
                });
                if let Some(f) = hit {
                    self.focus = Some(f);
                    self.fresh = true;
                }
            }
        }
        out
    }

    pub fn draw(&self, time: f32) {
        if !self.open {
            return;
        }
        let mouse = Vec2::from(mouse_position());
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.45));
        let p = vpanel();
        draw_rectangle(p.x + 6.0, p.y + 8.0, p.w, p.h, Color::new(0.0, 0.0, 0.0, 0.35));
        draw_rectangle(p.x, p.y, p.w, p.h, PANEL_BG);
        draw_rectangle_lines(p.x, p.y, p.w, p.h, 1.5, PANEL_EDGE);
        let title = "Economy variables";
        let tw = measure_text(title, None, 26, 1.0).width;
        draw_text(title, p.x + (p.w - tw) / 2.0, p.y + 34.0, 26.0, shade(GOLD_BRAID, 0.25));
        draw_line(p.x + 20.0, p.y + 46.0, p.x + p.w - 20.0, p.y + 46.0, 1.0, with_alpha(PANEL_EDGE, 0.6));

        let l = vlist(p);
        for (ri, row) in self.rows.iter().enumerate() {
            let y = l.y + ri as f32 * ROW_H - self.scroll;
            if y < l.y - 1.0 || y + ROW_H > l.y + l.h + 1.0 {
                continue;
            }
            match row {
                Row::Header(g) => {
                    draw_text(g, l.x + 4.0, y + 20.0, 20.0, shade(GOLD_BRAID, 0.2));
                    draw_line(l.x + 4.0, y + 25.0, l.x + l.w - 20.0, y + 25.0, 1.0, with_alpha(PANEL_EDGE, 0.35));
                }
                Row::Field(f) => {
                    let key = &self.keys[*f];
                    let label = key.replace('_', " ").replace('.', "  ");
                    draw_text(&label, l.x + 22.0, y + 19.0, 17.0, TEXT);
                    let r = self.input_rect(ri);
                    let focused = self.focus == Some(*f);
                    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.91, 0.88, 0.80, 1.0));
                    let edge = if self.bad == Some(*f) { ERROR } else if focused { GOLD_BRAID } else { with_alpha(PANEL_EDGE, 0.6) };
                    draw_rectangle_lines(r.x, r.y, r.w, r.h, if focused { 2.0 } else { 1.0 }, edge);
                    let t = &self.texts[*f];
                    let txt_w = measure_text(t, None, 18, 1.0).width;
                    if focused && self.fresh && !t.is_empty() {
                        draw_rectangle(r.x + 5.0, r.y + 4.0, txt_w + 2.0, r.h - 8.0, Color::new(0.45, 0.55, 0.70, 0.6));
                    }
                    draw_text(t, r.x + 6.0, r.y + 18.0, 18.0, Color::new(0.12, 0.10, 0.08, 1.0));
                    if focused && !self.fresh && (time * 2.0).fract() < 0.55 {
                        let cx = r.x + 7.0 + txt_w;
                        draw_line(cx, r.y + 4.0, cx, r.y + r.h - 4.0, 1.5, Color::new(0.12, 0.10, 0.08, 1.0));
                    }
                }
            }
        }
        // scrollbar
        let total = self.rows.len() as f32 * ROW_H;
        if total > l.h {
            let th = (l.h * l.h / total).max(30.0);
            let ty = l.y + (l.h - th) * (self.scroll / self.max_scroll());
            draw_rectangle(l.x + l.w - 6.0, l.y, 4.0, l.h, with_alpha(PANEL_EDGE, 0.2));
            draw_rectangle(l.x + l.w - 6.0, ty, 4.0, th, with_alpha(PANEL_EDGE, 0.8));
        }
        draw_line(p.x + 20.0, l.y + l.h + 4.0, p.x + p.w - 20.0, l.y + l.h + 4.0, 1.0, with_alpha(PANEL_EDGE, 0.6));
        let hint = "Wheel/PgUp/PgDn scroll. Tab next, Enter apply, Esc cancel.";
        draw_text(hint, p.x + 20.0, p.y + p.h - 46.0, 14.0, with_alpha(TEXT, 0.6));
        if let Some(e) = &self.error {
            let short: String = e.chars().take(40).collect();
            draw_text(&short, p.x + 20.0, p.y + p.h - 24.0, 16.0, ERROR);
        }
        draw_button(vdefaults_rect(), "Defaults", vdefaults_rect().contains(mouse));
        draw_button(vapply_rect(), "Apply", vapply_rect().contains(mouse));
        draw_button(vcancel_rect(), "Cancel", vcancel_rect().contains(mouse));
    }
}

/// Building kinds offered in the menu are all economy buildings.
#[allow(dead_code)]
pub fn all_kinds_covered() -> bool {
    ALL_BUILDINGS.iter().all(|k| menu_kinds().contains(k))
}
