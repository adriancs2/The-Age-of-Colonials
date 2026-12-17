//! [Setup] button and the Settings dialog.
use crate::art::*;
use macroquad::prelude::*;

pub const SPEED_MIN: f32 = 0.5;
pub const SPEED_MAX: f32 = 15.0;
const LABEL: &str = "Walking speed when shift key pressed:";
const FONT: u16 = 20;

pub const PANEL_BG: Color = Color::new(0.13, 0.11, 0.09, 0.97);
pub const PANEL_EDGE: Color = Color::new(0.55, 0.45, 0.25, 0.9);
pub const TEXT: Color = Color::new(0.88, 0.85, 0.78, 1.0);
pub const ERROR: Color = Color::new(0.85, 0.40, 0.32, 1.0);

pub struct SetupUi {
    pub open: bool,
    pub text: String,
    pub error: Option<String>,
    pub fresh: bool, // text is "selected": first keystroke replaces it
}

fn button_rect() -> Rect {
    Rect::new(screen_width() - 120.0, 12.0, 104.0, 34.0)
}
fn panel_rect() -> Rect {
    let (w, h) = (520.0, 210.0);
    Rect::new(((screen_width() - w) / 2.0).round(), ((screen_height() - h) / 2.0).round(), w, h)
}
fn input_rect(p: Rect) -> Rect {
    let lw = measure_text(LABEL, None, FONT, 1.0).width;
    Rect::new(p.x + 24.0 + lw + 10.0, p.y + 66.0, 80.0, 34.0)
}
fn save_rect(p: Rect) -> Rect {
    Rect::new(p.x + p.w - 232.0, p.y + p.h - 54.0, 100.0, 36.0)
}
fn cancel_rect(p: Rect) -> Rect {
    Rect::new(p.x + p.w - 120.0, p.y + p.h - 54.0, 100.0, 36.0)
}

const SETTINGS_FILE: &str = "settings.ini";
const DEFAULT_MUL: f32 = 5.0;

/// Load the Shift speed multiplier from settings.ini (default 5 if missing/invalid).
pub fn load_mul() -> f32 {
    std::fs::read_to_string(SETTINGS_FILE)
        .ok()
        .and_then(|s| {
            s.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == "shift_walk_speed")
                .and_then(|(_, v)| v.trim().parse::<f32>().ok())
        })
        .filter(|v| (SPEED_MIN..=SPEED_MAX).contains(v))
        .map(|v| (v * 10.0).round() / 10.0)
        .unwrap_or(DEFAULT_MUL)
}

fn store_mul(v: f32) {
    let body = format!("# The Age of Colonials settings\nshift_walk_speed = {}\n", format_mul(v));
    if let Err(e) = std::fs::write(SETTINGS_FILE, body) {
        eprintln!("could not save {SETTINGS_FILE}: {e}");
    }
}

pub fn format_mul(v: f32) -> String {
    if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

impl SetupUi {
    pub fn new() -> Self {
        SetupUi { open: false, text: String::new(), error: None, fresh: false }
    }

    fn open_with(&mut self, mul: f32) {
        self.open = true;
        self.text = format_mul(mul);
        self.fresh = true;
        self.error = None;
    }

    fn type_char(&mut self, c: char) {
        if !(c.is_ascii_digit() || c == '.') {
            return;
        }
        let mut t = if self.fresh { String::new() } else { self.text.clone() };
        self.fresh = false;
        if c == '.' && t.contains('.') {
            return;
        }
        if let Some(i) = t.find('.') {
            if c != '.' && t.len() - i - 1 >= 1 {
                return; // only one decimal place
            }
        }
        if t.len() >= 5 {
            return;
        }
        t.push(c);
        self.text = t;
        self.error = None;
    }

    fn save(&mut self, mul: &mut f32) {
        match self.text.parse::<f32>() {
            Ok(v) if !self.text.ends_with('.') => {
                if !(SPEED_MIN..=SPEED_MAX).contains(&v) {
                    self.error = Some(format!("Must be between {SPEED_MIN} and {SPEED_MAX}."));
                } else {
                    *mul = (v * 10.0).round() / 10.0;
                    store_mul(*mul);
                    self.open = false;
                }
            }
            _ => self.error = Some("Enter a number, e.g. 5 or 7.5".into()),
        }
    }

    /// Process input. Returns the clicks the UI did not consume (for the map).
    pub fn handle(
        &mut self,
        clicks: Vec<(Vec2, bool)>,
        mul: &mut f32,
        api_chars: Vec<char>,
        api_keys: Vec<String>,
    ) -> Vec<(Vec2, bool)> {
        let mut rest = vec![];
        if self.open {
            let mut chars = api_chars;
            while let Some(c) = get_char_pressed() {
                chars.push(c);
            }
            let mut keys = api_keys;
            if is_key_pressed(KeyCode::Backspace) { keys.push("backspace".into()); }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) { keys.push("enter".into()); }
            if is_key_pressed(KeyCode::Escape) { keys.push("escape".into()); }
            for c in chars {
                self.type_char(c);
            }
            for k in keys {
                if !self.open { break; }
                match k.as_str() {
                    "backspace" => {
                        if self.fresh { self.text.clear(); } else { self.text.pop(); }
                        self.fresh = false;
                        self.error = None;
                    }
                    "enter" => self.save(mul),
                    "escape" => self.open = false,
                    _ => {}
                }
            }
            let p = panel_rect();
            for (pos, right) in clicks {
                if right || !self.open { continue; }
                if save_rect(p).contains(pos) {
                    self.save(mul);
                } else if cancel_rect(p).contains(pos) {
                    self.open = false;
                } else if input_rect(p).contains(pos) {
                    self.fresh = false; // place caret at end
                }
            }
            // every click is consumed while the dialog is open (modal)
        } else {
            while get_char_pressed().is_some() {}
            for (pos, right) in clicks {
                if !right && button_rect().contains(pos) {
                    self.open_with(*mul);
                } else {
                    rest.push((pos, right));
                }
            }
        }
        rest
    }

    pub fn draw(&self, time: f32) {
        let mouse = Vec2::from(mouse_position());
        let b = button_rect();
        draw_button(b, "Setup", b.contains(mouse) && !self.open);
        if !self.open {
            return;
        }
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.45));
        let p = panel_rect();
        draw_rectangle(p.x + 6.0, p.y + 8.0, p.w, p.h, Color::new(0.0, 0.0, 0.0, 0.35));
        draw_rectangle(p.x, p.y, p.w, p.h, PANEL_BG);
        draw_rectangle_lines(p.x, p.y, p.w, p.h, 1.5, PANEL_EDGE);

        let title = "Settings";
        let tw = measure_text(title, None, 26, 1.0).width;
        draw_text(title, p.x + (p.w - tw) / 2.0, p.y + 34.0, 26.0, shade(GOLD_BRAID, 0.25));
        draw_line(p.x + 20.0, p.y + 46.0, p.x + p.w - 20.0, p.y + 46.0, 1.0, with_alpha(PANEL_EDGE, 0.6));

        draw_text(LABEL, p.x + 24.0, p.y + 89.0, FONT as f32, TEXT);
        let r = input_rect(p);
        draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.91, 0.88, 0.80, 1.0));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, GOLD_BRAID);
        let txt_w = measure_text(&self.text, None, 22, 1.0).width;
        if self.fresh && !self.text.is_empty() {
            draw_rectangle(r.x + 7.0, r.y + 7.0, txt_w + 2.0, r.h - 14.0, Color::new(0.45, 0.55, 0.70, 0.6));
        }
        draw_text(&self.text, r.x + 8.0, r.y + 24.0, 22.0, Color::new(0.12, 0.10, 0.08, 1.0));
        if !self.fresh && (time * 2.0).fract() < 0.55 {
            let cx = r.x + 9.0 + txt_w;
            draw_line(cx, r.y + 7.0, cx, r.y + r.h - 7.0, 1.5, Color::new(0.12, 0.10, 0.08, 1.0));
        }
        draw_text("x", r.x + r.w + 8.0, p.y + 89.0, FONT as f32, TEXT);

        let hint = format!("Range {SPEED_MIN} - {SPEED_MAX}, one decimal place allowed.");
        draw_text(&hint, p.x + 24.0, p.y + 124.0, 16.0, with_alpha(TEXT, 0.6));
        if let Some(e) = &self.error {
            draw_text(e, p.x + 24.0, p.y + p.h - 30.0, 18.0, ERROR);
        }
        draw_button(save_rect(p), "Save", save_rect(p).contains(mouse));
        draw_button(cancel_rect(p), "Cancel", cancel_rect(p).contains(mouse));
    }
}

pub fn draw_button(r: Rect, label: &str, hover: bool) {
    let bg = if hover { Color::new(0.30, 0.25, 0.17, 0.95) } else { Color::new(0.18, 0.15, 0.11, 0.92) };
    draw_rectangle(r.x, r.y, r.w, r.h, bg);
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, PANEL_EDGE);
    let w = measure_text(label, None, 20, 1.0).width;
    draw_text(label, r.x + (r.w - w) / 2.0, r.y + r.h / 2.0 + 6.0, 20.0, TEXT);
}
