//! Start-of-game screen: pick your starting nation and your enemy nation
//! (five European major powers or the Natives).
//! Runs its own frame loop before the map; also answers the control API so it can be
//! driven headlessly (/start_screen, /state, /pick?nation=&enemy=, /start, /screenshot).

use crate::api::Request;
use crate::art::*;
use crate::ui::{draw_button, PANEL_BG, PANEL_EDGE, TEXT};
use age_of_colonials::engine::nations::{default_mods, Nation, NationMods, NATIONS};
use macroquad::prelude::*;
use std::sync::mpsc::Receiver;

const DIM: Color = Color::new(0.66, 0.62, 0.55, 1.0);
const ENEMY_ACCENT: Color = Color::new(0.86, 0.36, 0.30, 1.0);
const ENEMY_BG: Color = Color::new(0.22, 0.11, 0.11, 0.97);
const ENEMY_BADGE_BG: Color = Color::new(0.62, 0.18, 0.16, 1.0);
const SETTINGS: &str = "settings.ini";

/// Coat colour of a nation's troops (used for the General on the map).
pub fn coat(n: Nation) -> Color {
    match n {
        Nation::Spain => Color::new(0.80, 0.77, 0.68, 1.0),   // white coats
        Nation::Portugal => Color::new(0.10, 0.13, 0.30, 1.0), // dark blue
        Nation::Britain => Color::new(0.55, 0.12, 0.10, 1.0),  // redcoats
        Nation::France => Color::new(0.14, 0.24, 0.52, 1.0),   // royal blue
        Nation::Dutch => Color::new(0.22, 0.25, 0.32, 1.0),    // grey-blue
        Nation::Natives => Color::new(0.52, 0.38, 0.24, 1.0),  // buckskin
    }
}

fn blurb(n: Nation) -> [&'static str; 3] {
    match n {
        Nation::Spain => ["Silver of the Americas fills the treasury.", "Hardy tercio infantry.", "Gold mines richer, trade a little weaker."],
        Nation::Portugal => ["A trading-post empire of carracks.", "Fast ships, bigger cargoes.", "Infantry a little lighter."],
        Nation::Britain => ["The Royal Navy rules the sea lanes.", "Disciplined musketry.", "Less bullion from the mines."],
        Nation::France => ["Vauban's forts and fine gunnery.", "Spirited officers: +1 leadership in battle.", "Trade and gold a little weaker."],
        Nation::Dutch => ["Capital of the great trading companies.", "Polder engineers build cheap roads.", "Drilled musketeers, lighter infantry."],
        Nation::Natives => ["Masters of the land, swift and frugal.", "No artillery: cavalry fire carbines,", "infantry carry guns. No motherland trade."],
    }
}

/// Small flag for the nation card (simplified period colours).
fn flag(x: f32, y: f32, w: f32, h: f32, n: Nation) {
    let r = |x0: f32, y0: f32, x1: f32, y1: f32, c: Color| draw_rectangle(x + x0 * w, y + y0 * h, (x1 - x0) * w, (y1 - y0) * h, c);
    let red = Color::new(0.70, 0.14, 0.12, 1.0);
    let white = Color::new(0.93, 0.91, 0.85, 1.0);
    let blue = Color::new(0.12, 0.22, 0.50, 1.0);
    match n {
        Nation::Spain => {
            r(0.0, 0.0, 1.0, 1.0, white);
            draw_line(x, y, x + w, y + h, h * 0.14, red);
            draw_line(x + w, y, x, y + h, h * 0.14, red);
        }
        Nation::Portugal => {
            r(0.0, 0.0, 0.5, 1.0, blue);
            r(0.5, 0.0, 1.0, 1.0, white);
            draw_circle(x + w * 0.5, y + h * 0.5, h * 0.22, Color::new(0.80, 0.65, 0.25, 1.0));
        }
        Nation::Britain => {
            r(0.0, 0.0, 1.0, 1.0, blue);
            draw_line(x, y, x + w, y + h, h * 0.16, white);
            draw_line(x + w, y, x, y + h, h * 0.16, white);
            r(0.42, 0.0, 0.58, 1.0, white);
            r(0.0, 0.36, 1.0, 0.64, white);
            r(0.46, 0.0, 0.54, 1.0, red);
            r(0.0, 0.42, 1.0, 0.58, red);
        }
        Nation::France => {
            r(0.0, 0.0, 1.0, 1.0, white);
            let g = Color::new(0.80, 0.65, 0.25, 1.0);
            for (fx, fy) in [(0.3, 0.35), (0.7, 0.35), (0.5, 0.68)] {
                draw_circle(x + w * fx, y + h * fy, h * 0.09, g);
            }
        }
        Nation::Dutch => {
            r(0.0, 0.0, 1.0, 0.34, Color::new(0.88, 0.48, 0.12, 1.0));
            r(0.0, 0.34, 1.0, 0.67, white);
            r(0.0, 0.67, 1.0, 1.0, blue);
        }
        Nation::Natives => {
            r(0.0, 0.0, 1.0, 1.0, Color::new(0.55, 0.40, 0.26, 1.0));
            for k in 0..3 {
                let fx = x + w * (0.3 + k as f32 * 0.2);
                draw_triangle(vec2(fx, y + h * 0.2), vec2(fx - w * 0.06, y + h * 0.8), vec2(fx + w * 0.06, y + h * 0.8), if k == 1 { red } else { white });
            }
        }
    }
    draw_rectangle_lines(x, y, w, h, 1.5, PANEL_EDGE);
}

/// Modifier lines that differ from neutral, e.g. "gold mine output +15%".
pub fn modifier_lines(m: &NationMods) -> Vec<String> {
    let n = NationMods::neutral();
    let mut out = vec![];
    for (f, help) in NationMods::FIELDS {
        let (v, base) = (m.get(f).unwrap_or(0.0), n.get(f).unwrap_or(0.0));
        if (v - base).abs() < 1e-4 {
            continue;
        }
        let label = help.split(':').last().unwrap_or(help).split('(').next().unwrap_or("").trim().replace(" multiplier", "");
        let txt = if base == 1.0 { format!("{:+.0}%", (v - 1.0) * 100.0) } else { format!("{v:+}") };
        out.push(format!("{label}  {txt}"));
    }
    out
}

fn load_setting_nation(key_name: &str) -> Option<Nation> {
    let txt = std::fs::read_to_string(SETTINGS).ok()?;
    let key = txt.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key_name).then(|| v.trim().to_string())
    })?;
    NATIONS.iter().copied().find(|n| n.key() == key)
}

pub fn load_nation() -> Option<Nation> {
    load_setting_nation("nation")
}

pub fn load_enemy_nation() -> Option<Nation> {
    load_setting_nation("enemy_nation")
}

/// Sensible rival nation when `enemy_nation` is unset or equals the player's nation.
pub fn default_enemy_for(player: Nation) -> Nation {
    match player {
        Nation::Britain => Nation::France,
        Nation::France => Nation::Britain,
        Nation::Spain => Nation::Britain,
        Nation::Portugal => Nation::Spain,
        Nation::Dutch | Nation::Natives => Nation::Britain,
    }
}

fn store_nations(player: Nation, enemy: Nation) {
    let txt = std::fs::read_to_string(SETTINGS).unwrap_or_default();
    let mut lines: Vec<String> = txt
        .lines()
        .filter(|l| {
            let k = l.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
            k != "nation" && k != "enemy_nation"
        })
        .map(String::from)
        .collect();
    lines.push(format!("nation = {}", player.key()));
    lines.push(format!("enemy_nation = {}", enemy.key()));
    let _ = std::fs::write(SETTINGS, lines.join("\n") + "\n");
}

fn find_nation(key: &str) -> Option<Nation> {
    NATIONS.iter().copied().find(|n| n.key() == key)
}

fn grid_x0() -> f32 {
    let total_w = 3.0 * 300.0 + 2.0 * 18.0;
    (screen_width() - 360.0 - total_w) / 2.0
}

fn grid_rect(i: usize, y0: f32, ch: f32, vgap: f32) -> Rect {
    let (cw, hgap) = (300.0, 18.0);
    let (col, row) = (i % 3, i / 3);
    Rect::new(grid_x0() + col as f32 * (cw + hgap), y0 + row as f32 * (ch + vgap), cw, ch)
}

fn player_card_rect(i: usize) -> Rect {
    grid_rect(i, 122.0, 144.0, 16.0)
}

fn enemy_card_rect(i: usize) -> Rect {
    grid_rect(i, 488.0, 78.0, 14.0)
}

fn draw_badge(right_x: f32, y: f32, label: &str, bg: Color, fg: Color) {
    let tw = measure_text(label, None, 13, 1.0).width;
    let bw = tw + 12.0;
    let bx = right_x - bw;
    draw_rectangle(bx, y, bw, 18.0, bg);
    draw_text(label, bx + 6.0, y + 13.0, 13.0, fg);
}

fn handle_pick(req: &Request, player: &mut Nation, enemy: &mut Nation) -> String {
    let nation_param = req.s("nation");
    let enemy_param = req.s("enemy");
    if nation_param.is_none() && enemy_param.is_none() {
        return "{\"ok\":false,\"error\":\"need nation= and/or enemy= (spain|portugal|britain|france|dutch|natives)\"}".into();
    }
    let parsed_player = match nation_param {
        Some(k) => match find_nation(k) {
            Some(n) => Some(n),
            None => return "{\"ok\":false,\"error\":\"nation=spain|portugal|britain|france|dutch|natives\"}".into(),
        },
        None => None,
    };
    let parsed_enemy = match enemy_param {
        Some(k) => match find_nation(k) {
            Some(n) => Some(n),
            None => return "{\"ok\":false,\"error\":\"enemy=spain|portugal|britain|france|dutch|natives\"}".into(),
        },
        None => None,
    };
    match (parsed_player, parsed_enemy) {
        (Some(np), Some(ne)) => {
            if np == ne {
                return "{\"ok\":false,\"error\":\"player and enemy nations must differ\"}".into();
            }
            *player = np;
            *enemy = ne;
        }
        (Some(np), None) => {
            if np == *enemy {
                *enemy = *player;
            }
            *player = np;
        }
        (None, Some(ne)) => {
            if ne == *player {
                return "{\"ok\":false,\"error\":\"enemy nation must differ from player nation\"}".into();
            }
            *enemy = ne;
        }
        (None, None) => unreachable!(),
    }
    format!("{{\"ok\":true,\"selected\":\"{}\",\"enemy\":\"{}\"}}", player.key(), enemy.key())
}

/// Show the start screen until the player starts a new campaign (picked player and enemy nations)
/// or loads the saved one. Returns `(player_nation, enemy_nation, load_saved)`.
pub async fn run(rx: &Receiver<Request>) -> (Nation, Nation, bool) {
    let mut player = load_nation().unwrap_or(Nation::Britain);
    let mut enemy = load_enemy_nation().filter(|&e| e != player).unwrap_or_else(|| default_enemy_for(player));
    let mut load = false;
    loop {
        let time = get_time() as f32;
        let mouse = Vec2::from(mouse_position());
        let mut start = false;
        let has_save = crate::campaign_ui::save_exists();
        let mut shots: Vec<(String, std::sync::mpsc::Sender<String>)> = vec![];
        while let Ok(req) = rx.try_recv() {
            let reply = match req.path.as_str() {
                "/start_screen" | "/state" => format!(
                    "{{\"screen\":\"start\",\"selected\":\"{}\",\"enemy\":\"{}\",\"nations\":[{}]}}",
                    player.key(),
                    enemy.key(),
                    NATIONS.iter().map(|n| format!("\"{}\"", n.key())).collect::<Vec<_>>().join(",")
                ),
                "/pick" => handle_pick(&req, &mut player, &mut enemy),
                "/start" => {
                    start = true;
                    format!("{{\"ok\":true,\"nation\":\"{}\",\"enemy\":\"{}\"}}", player.key(), enemy.key())
                }
                "/load_game" if has_save => {
                    start = true;
                    load = true;
                    "{\"ok\":true,\"loading\":true}".to_string()
                }
                "/load_game" => "{\"ok\":false,\"error\":\"no saved game\"}".to_string(),
                "/screenshot" => {
                    shots.push((req.s("path").unwrap_or("start.png").to_string(), req.reply.clone()));
                    continue;
                }
                _ => "{\"error\":\"on the start screen: use /pick?nation=&enemy= and /start\"}".into(),
            };
            let _ = req.reply.send(reply);
        }

        clear_background(Color::new(0.07, 0.07, 0.08, 1.0));
        // faint map-like backdrop
        for k in 0..14 {
            let y = 90.0 + k as f32 * 60.0;
            draw_line(0.0, y, screen_width(), y + 40.0, 1.0, Color::new(0.5, 0.45, 0.3, 0.05));
        }
        let title = "The Age of Colonials";
        let tw = measure_text(title, None, 50, 1.0).width;
        draw_text(title, (screen_width() - 360.0 - tw) / 2.0, 58.0, 50.0, GOLD_BRAID);

        let x0 = grid_x0();
        draw_text("1. Your Nation", x0, 104.0, 22.0, GOLD_BRAID);
        draw_text("- Choose the nation you will lead", x0 + 160.0, 104.0, 18.0, DIM);

        let mut hover: Option<Nation> = None;
        let pulse = 0.75 + 0.25 * (time * 3.0).sin();
        for (i, &n) in NATIONS.iter().enumerate() {
            let r = player_card_rect(i);
            let over = r.contains(mouse);
            if over {
                hover = Some(n);
            }
            let picked = n == player;
            let is_enemy = n == enemy;
            draw_rectangle(r.x, r.y, r.w, r.h, if picked { Color::new(0.20, 0.17, 0.11, 0.97) } else { PANEL_BG });
            let edge = if picked {
                with_alpha(GOLD_BRAID, pulse)
            } else if over {
                with_alpha(GOLD_BRAID, 0.6)
            } else if is_enemy {
                with_alpha(ENEMY_ACCENT, 0.55)
            } else {
                PANEL_EDGE
            };
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if picked { 3.0 } else { 1.5 }, edge);
            flag(r.x + 14.0, r.y + 12.0, 58.0, 38.0, n);
            draw_text(n.name(), r.x + 84.0, r.y + 32.0, 23.0, TEXT);
            let tag = if n.is_major_power() { "Major power" } else { "Native nation" };
            draw_text(tag, r.x + 84.0, r.y + 51.0, 15.0, DIM);
            draw_rectangle(r.x + r.w - 22.0, r.y + 13.0, 10.0, 20.0, coat(n));
            if picked {
                draw_badge(r.x + r.w - 28.0, r.y + 14.0, "YOU", GOLD_BRAID, Color::new(0.10, 0.08, 0.06, 1.0));
            } else if is_enemy {
                draw_badge(r.x + r.w - 28.0, r.y + 14.0, "ENEMY", ENEMY_BADGE_BG, TEXT);
            }
            for (k, line) in blurb(n).iter().enumerate() {
                draw_text(line, r.x + 14.0, r.y + 78.0 + k as f32 * 20.0, 15.0, TEXT);
            }
            if over && is_mouse_button_pressed(MouseButton::Left) {
                if n == enemy {
                    enemy = player;
                }
                player = n;
            }
        }

        draw_text("2. Enemy Nation", x0, 470.0, 22.0, ENEMY_ACCENT);
        draw_text("- Choose the rival power you will face", x0 + 184.0, 470.0, 18.0, DIM);

        for (i, &n) in NATIONS.iter().enumerate() {
            let r = enemy_card_rect(i);
            let over = r.contains(mouse);
            if over {
                hover = Some(n);
            }
            let is_player = n == player;
            let is_enemy = n == enemy;
            let bg = if is_enemy {
                ENEMY_BG
            } else if is_player {
                Color::new(0.10, 0.09, 0.08, 0.72)
            } else {
                PANEL_BG
            };
            draw_rectangle(r.x, r.y, r.w, r.h, bg);
            let edge = if is_enemy {
                with_alpha(ENEMY_ACCENT, pulse)
            } else if over && !is_player {
                with_alpha(ENEMY_ACCENT, 0.65)
            } else {
                with_alpha(PANEL_EDGE, if is_player { 0.4 } else { 0.9 })
            };
            draw_rectangle_lines(r.x, r.y, r.w, r.h, if is_enemy { 3.0 } else { 1.5 }, edge);
            flag(r.x + 14.0, r.y + 20.0, 56.0, 38.0, n);
            draw_text(n.name(), r.x + 82.0, r.y + 36.0, 22.0, if is_player { DIM } else { TEXT });
            let sub = if is_player {
                "Your nation"
            } else if is_enemy {
                "Selected enemy"
            } else if n.is_major_power() {
                "Major power"
            } else {
                "Native nation"
            };
            draw_text(sub, r.x + 82.0, r.y + 56.0, 14.0, DIM);
            draw_rectangle(r.x + r.w - 22.0, r.y + 14.0, 10.0, 20.0, coat(n));
            if is_enemy {
                draw_badge(r.x + r.w - 28.0, r.y + 15.0, "ENEMY", ENEMY_BADGE_BG, TEXT);
            } else if is_player {
                draw_badge(r.x + r.w - 28.0, r.y + 15.0, "YOU", with_alpha(GOLD_BRAID, 0.35), DIM);
            }
            if over && !is_player && is_mouse_button_pressed(MouseButton::Left) {
                enemy = n;
            }
        }

        // detail panel
        let p = Rect::new(screen_width() - 340.0, 40.0, 320.0, screen_height() - 80.0);
        draw_rectangle(p.x, p.y, p.w, p.h, PANEL_BG);
        draw_rectangle_lines(p.x, p.y, p.w, p.h, 1.5, PANEL_EDGE);
        let show = hover.unwrap_or(player);
        flag(p.x + 20.0, p.y + 20.0, 90.0, 60.0, show);
        draw_text(show.name(), p.x + 126.0, p.y + 50.0, 26.0, TEXT);
        let (status_txt, status_col) = if show == player {
            ("your nation", GOLD_BRAID)
        } else if show == enemy {
            ("enemy nation", ENEMY_ACCENT)
        } else {
            ("(hover)", DIM)
        };
        draw_text(status_txt, p.x + 126.0, p.y + 72.0, 15.0, status_col);
        let mut y = p.y + 114.0;
        draw_text("National traits", p.x + 20.0, y, 20.0, GOLD_BRAID);
        y += 24.0;
        for line in modifier_lines(&default_mods(show)) {
            draw_text(&line, p.x + 24.0, y, 16.0, TEXT);
            y += 21.0;
        }
        y += 12.0;
        draw_text("Army", p.x + 20.0, y, 20.0, GOLD_BRAID);
        y += 24.0;
        let army: &[&str] = if show.has_artillery() {
            &["Infantry, cavalry and artillery", "Standard battalion: 24 inf, 3 cav, 3 guns"]
        } else {
            &["Infantry with guns, carbine cavalry", "No artillery: gun slots become cavalry", "Standard band: 24 inf, 6 cav"]
        };
        for line in army {
            draw_text(line, p.x + 24.0, y, 16.0, TEXT);
            y += 21.0;
        }
        y += 12.0;
        draw_text("You begin with", p.x + 20.0, y, 20.0, GOLD_BRAID);
        y += 24.0;
        for line in ["a Settler to found your first city", "a small battalion under a General"] {
            draw_text(line, p.x + 24.0, y, 16.0, TEXT);
            y += 21.0;
        }

        // matchup summary above start/load buttons
        let box_y = p.y + p.h - if has_save { 226.0 } else { 170.0 };
        let mb = Rect::new(p.x + 20.0, box_y, p.w - 40.0, 82.0);
        draw_rectangle(mb.x, mb.y, mb.w, mb.h, Color::new(0.10, 0.09, 0.08, 0.9));
        draw_rectangle_lines(mb.x, mb.y, mb.w, mb.h, 1.0, with_alpha(PANEL_EDGE, 0.7));
        draw_text("Matchup", mb.x + 12.0, mb.y + 18.0, 15.0, DIM);
        draw_text("You:", mb.x + 12.0, mb.y + 42.0, 17.0, DIM);
        flag(mb.x + 76.0, mb.y + 27.0, 28.0, 18.0, player);
        draw_text(player.name(), mb.x + 112.0, mb.y + 42.0, 18.0, GOLD_BRAID);
        draw_text("Enemy:", mb.x + 12.0, mb.y + 68.0, 17.0, DIM);
        flag(mb.x + 76.0, mb.y + 53.0, 28.0, 18.0, enemy);
        draw_text(enemy.name(), mb.x + 112.0, mb.y + 68.0, 18.0, ENEMY_ACCENT);

        let b = Rect::new(p.x + 20.0, p.y + p.h - 70.0, p.w - 40.0, 50.0);
        draw_button(b, "Start Campaign", b.contains(mouse));
        if b.contains(mouse) && is_mouse_button_pressed(MouseButton::Left) {
            start = true;
        }
        if is_key_pressed(KeyCode::Enter) {
            start = true;
        }
        if has_save {
            let lb = Rect::new(p.x + 20.0, p.y + p.h - 128.0, p.w - 40.0, 44.0);
            draw_button(lb, "Load saved game", lb.contains(mouse));
            if lb.contains(mouse) && is_mouse_button_pressed(MouseButton::Left) {
                start = true;
                load = true;
            }
        }

        if !shots.is_empty() {
            let img = get_screen_data();
            for (path, reply) in shots.drain(..) {
                img.export_png(&path);
                let _ = reply.send(format!("{{\"saved\":\"{}\"}}", path.replace('\\', "/")));
            }
        }
        if start {
            if !load {
                store_nations(player, enemy);
            }
            next_frame().await;
            return (player, enemy, load);
        }
        next_frame().await;
    }
}
