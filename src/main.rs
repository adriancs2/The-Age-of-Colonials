//! The Age of Colonials â€” rendering proof of concept.
//! Isometric map, one General you can select and order to march.
mod api;
mod art;
mod buildings;
mod city;
mod city_ui;
#[allow(dead_code)]
mod economy;
#[allow(dead_code)]
mod human_time;
mod general;
mod terrain;
mod campaign_ui;
mod start_screen;
mod ui;

use art::{TILE_H, TILE_W};
use general::{draw_general, Facing};
use macroquad::prelude::*;
use std::collections::{BinaryHeap, HashMap};
use terrain::{draw_feature, draw_ground, move_cost, Neighbors, Terrain};

const N: i32 = 48;
const WALK_SPEED: f32 = 1.6; // tiles per second on open ground

// ---------------------------------------------------------------- map gen
fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let r = |a: i32, b: i32| art::rand01(seed, (a as u32).wrapping_mul(73_856_093) ^ (b as u32).wrapping_mul(19_349_663));
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let top = r(xi, yi) + (r(xi + 1, yi) - r(xi, yi)) * sx;
    let bot = r(xi, yi + 1) + (r(xi + 1, yi + 1) - r(xi, yi + 1)) * sx;
    top + (bot - top) * sy
}

fn fbm(x: f32, y: f32, seed: u32) -> f32 {
    let mut v = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    for o in 0..4 {
        v += vnoise(x * f, y * f, seed + o) * amp;
        amp *= 0.5;
        f *= 2.0;
    }
    v / 0.9375
}

struct Map {
    tiles: Vec<Terrain>,
}

impl Map {
    fn get(&self, x: i32, y: i32) -> Option<Terrain> {
        if x < 0 || y < 0 || x >= N || y >= N {
            None
        } else {
            Some(self.tiles[(y * N + x) as usize])
        }
    }

    fn generate(seed: u32) -> Map {
        let mut elev = vec![0.0f32; (N * N) as usize];
        let mut tiles = vec![Terrain::Grassland; (N * N) as usize];
        for y in 0..N {
            for x in 0..N {
                let (fx, fy) = (x as f32 / N as f32, y as f32 / N as f32);
                // Ocean along the east (high x) side.
                let mut e = fbm(x as f32 * 0.11, y as f32 * 0.11, seed) + 0.36 - fx * 0.62;
                // Mountain spine in the west.
                e += (1.0 - ((fx - 0.12).abs() * 8.0).min(1.0)) * 0.18;
                let m = fbm(x as f32 * 0.09 + 40.0, y as f32 * 0.09, seed + 100);
                let cold = fy; // small y = far north
                let warm = fy;
                elev[(y * N + x) as usize] = e;
                tiles[(y * N + x) as usize] = if e < 0.28 {
                    Terrain::DeepOcean
                } else if e < 0.36 {
                    Terrain::CoastShallows
                } else if e > 0.90 {
                    Terrain::Mountain
                } else if cold < 0.12 {
                    Terrain::Arctic
                } else if cold < 0.24 {
                    Terrain::Tundra
                } else if e > 0.84 {
                    Terrain::Hills
                } else if warm > 0.75 && m < 0.5 {
                    Terrain::Desert
                } else if m > 0.62 {
                    Terrain::Forest
                } else {
                    Terrain::Grassland
                };
            }
        }
        let mut map = Map { tiles };

        // River: from the highest land point near the middle latitudes, flow downhill to the sea.
        let mut best = (0, 0, f32::MIN);
        for y in N / 4..N * 3 / 4 {
            for x in 0..N / 2 {
                let e = elev[(y * N + x) as usize];
                if e > best.2 && map.get(x, y) != Some(Terrain::Mountain) {
                    best = (x, y, e);
                }
            }
        }
        let (mut x, mut y) = (best.0, best.1);
        let mut visited = std::collections::HashSet::new();
        for _ in 0..200 {
            visited.insert((x, y));
            match map.get(x, y) {
                Some(Terrain::DeepOcean) | Some(Terrain::CoastShallows) | None => break,
                _ => {}
            }
            map.tiles[(y * N + x) as usize] = Terrain::River;
            // Rivers move in 4-connected steps so banks connect visually.
            let mut next = None;
            let mut lowest = f32::MAX;
            for (dx, dy) in [(1, 0), (0, 1), (0, -1), (-1, 0)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= N || ny >= N || visited.contains(&(nx, ny)) {
                    continue;
                }
                // bias eastward toward the sea
                let e = elev[(ny * N + nx) as usize] - dx as f32 * 0.04;
                if e < lowest {
                    lowest = e;
                    next = Some((nx, ny));
                }
            }
            match next {
                Some(p) => (x, y) = p,
                None => break,
            }
        }

        // Make sure the General starts on dry land.
        let c = N / 2;
        for yy in c - 1..=c + 1 {
            for xx in c - 1..=c + 1 {
                let t = map.tiles[(yy * N + xx) as usize];
                if move_cost(t).is_infinite() || t == Terrain::River {
                    map.tiles[(yy * N + xx) as usize] = Terrain::Grassland;
                }
            }
        }
        map
    }

    fn neighbors(&self, x: i32, y: i32) -> Neighbors {
        let me = self.get(x, y).unwrap();
        // Diamond edges in screen space: NE edge = (x, y-1), SE = (x+1, y), SW = (x, y+1), NW = (x-1, y)
        let g = |dx, dy| self.get(x + dx, y + dy).unwrap_or(me);
        Neighbors { edges: [g(0, -1), g(1, 0), g(0, 1), g(-1, 0)] }
    }

    /// Terrain mapped onto the economy's land kinds.
    fn land(&self, x: i32, y: i32) -> Option<economy::Land> {
        use economy::Land as L;
        Some(match self.get(x, y)? {
            Terrain::Grassland => L::Grassland,
            Terrain::Hills => L::Hills,
            Terrain::River => L::River,
            Terrain::Forest => L::Forest,
            Terrain::Mountain => L::Mountain,
            Terrain::Desert => L::Desert,
            Terrain::DeepOcean => L::Ocean,
            Terrain::CoastShallows => L::Coast,
            Terrain::Tundra => L::Tundra,
            Terrain::Arctic => L::Arctic,
        })
    }

    /// Direction of a water neighbour (for the Port pier), preferring the 4 edges.
    fn water_dir(&self, x: i32, y: i32) -> (i32, i32) {
        let water = |dx: i32, dy: i32| matches!(self.get(x + dx, y + dy), Some(Terrain::DeepOcean | Terrain::CoastShallows));
        for d in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            if water(d.0, d.1) {
                return if d.0 != 0 { (d.0, 0) } else { d };
            }
        }
        (1, 0)
    }
}

/// Apply a city UI / API action. Returns a message (ok or error).
fn city_action(a: city_ui::Action, c: &mut city::City, params: &mut economy::EconParams) -> Result<String, String> {
    use city_ui::Action;
    match a {
        Action::Tick(n) => {
            for _ in 0..n {
                c.step(params);
            }
            Ok(format!("Tick {}", c.tick))
        }
        Action::Reset => {
            *c = city::City::new(params);
            Ok("All buildings cleared, economy reset".into())
        }
        Action::Upgrade(x, y) => {
            let name = c.at(x, y).map(|i| economy::spec(c.buildings[i].kind).name).unwrap_or("");
            c.upgrade(params, x, y).map(|l| format!("{name} upgraded to level {l}"))
        }
        Action::Apply(p) => {
            *params = p;
            params.save();
            Ok("Economy variables applied".into())
        }
    }
}

// ---------------------------------------------------------------- pathfinding
fn find_path(map: &Map, from: (i32, i32), to: (i32, i32)) -> Option<Vec<(i32, i32)>> {
    if move_cost(map.get(to.0, to.1)?).is_infinite() {
        return None;
    }
    #[derive(PartialEq)]
    struct Node(f32, (i32, i32));
    impl Eq for Node {}
    impl PartialOrd for Node {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for Node {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering {
            o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
        }
    }
    let h = |p: (i32, i32)| (((p.0 - to.0).pow(2) + (p.1 - to.1).pow(2)) as f32).sqrt();
    let mut open = BinaryHeap::new();
    let mut g: HashMap<(i32, i32), f32> = HashMap::new();
    let mut came: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
    g.insert(from, 0.0);
    open.push(Node(h(from), from));
    while let Some(Node(_, p)) = open.pop() {
        if p == to {
            let mut path = vec![p];
            let mut c = p;
            while let Some(&prev) = came.get(&c) {
                path.push(prev);
                c = prev;
            }
            path.reverse();
            return Some(path);
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let q = (p.0 + dx, p.1 + dy);
                let Some(t) = map.get(q.0, q.1) else { continue };
                let c = move_cost(t);
                if c.is_infinite() {
                    continue;
                }
                // no corner cutting across water
                if dx != 0 && dy != 0 {
                    let a = map.get(p.0 + dx, p.1).map(move_cost).unwrap_or(f32::INFINITY);
                    let b = map.get(p.0, p.1 + dy).map(move_cost).unwrap_or(f32::INFINITY);
                    if a.is_infinite() || b.is_infinite() {
                        continue;
                    }
                }
                let step = if dx != 0 && dy != 0 { 1.414 } else { 1.0 };
                let ng = g[&p] + step * c;
                if ng < *g.get(&q).unwrap_or(&f32::MAX) {
                    g.insert(q, ng);
                    came.insert(q, p);
                    open.push(Node(ng + h(q), q));
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------- camera / projection
struct Cam {
    offset: Vec2, // screen position of grid origin
    zoom: f32,
}

impl Cam {
    fn to_screen(&self, g: Vec2) -> Vec2 {
        vec2((g.x - g.y) * TILE_W * 0.5, (g.x + g.y) * TILE_H * 0.5) * self.zoom + self.offset
    }
    fn to_grid(&self, s: Vec2) -> Vec2 {
        let w = (s - self.offset) / self.zoom;
        let a = w.x / (TILE_W * 0.5);
        let b = w.y / (TILE_H * 0.5);
        vec2((a + b) * 0.5, (b - a) * 0.5)
    }
}

// ---------------------------------------------------------------- unit
struct General {
    pos: Vec2, // grid coords; tile (i,j) centre = (i,j)
    path: Vec<(i32, i32)>,
    facing: Facing,
    walk_phase: f32,
    selected: bool,
}

impl General {
    fn tile(&self) -> (i32, i32) {
        (self.pos.x.round() as i32, self.pos.y.round() as i32)
    }
    fn moving(&self) -> bool {
        !self.path.is_empty()
    }
    fn update(&mut self, map: &Map, dt: f32, speed_mul: f32) {
        let Some(&next) = self.path.first() else { return };
        let target = vec2(next.0 as f32, next.1 as f32);
        let d = target - self.pos;
        let here = map.get(self.tile().0, self.tile().1).unwrap_or(Terrain::Grassland);
        let speed = WALK_SPEED * speed_mul / move_cost(here).max(1.0);
        let step = speed * dt;
        // screen-space direction for facing
        let sd = vec2(d.x - d.y, (d.x + d.y) * 0.5);
        if sd.length() > 0.001 {
            self.facing = Facing::from_dir(sd);
        }
        self.walk_phase += step * 7.0;
        if d.length() <= step {
            self.pos = target;
            self.path.remove(0);
        } else {
            self.pos += d.normalize() * step;
        }
    }
}

/// Animated dashed polyline ("marching ants") along screen points.
fn draw_marquee(pts: &[Vec2], z: f32, time: f32) {
    let (dash, gap) = (9.0 * z, 6.0 * z);
    let period = dash + gap;
    let mut along = -(time * 28.0 * z) % period; // phase scroll toward the destination
    let w = (2.0 * z).max(1.2);
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = a.distance(b);
        if len < 0.01 { continue; }
        let dir = (b - a) / len;
        let mut s = 0.0;
        while s < len {
            let k = (along + s).rem_euclid(period);
            let run = if k < dash { (dash - k).min(len - s) } else { (period - k).min(len - s) };
            if k < dash {
                let (p, q) = (a + dir * s, a + dir * (s + run));
                draw_line(p.x + 1.0, p.y + 1.0, q.x + 1.0, q.y + 1.0, w, Color::new(0.05, 0.06, 0.10, 0.45));
                draw_line(p.x, p.y, q.x, q.y, w, art::with_alpha(art::WHITE_WOOL, 0.9));
            }
            s += run.max(0.01);
        }
        along += len;
    }
}

/// Rect as JSON [x, y, w, h] plus its centre, for clicking via /click.
fn rect_json(r: Rect) -> String {
    format!("{{\"x\":{:.0},\"y\":{:.0},\"w\":{:.0},\"h\":{:.0},\"cx\":{:.0},\"cy\":{:.0}}}", r.x, r.y, r.w, r.h, r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Open the battle simulator with the player's nation (team 1) against the chosen rival (team 2).
fn launch_field_battle(
    nation: age_of_colonials::engine::nations::Nation,
    rival: age_of_colonials::engine::nations::Nation,
) -> String {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "battle.exe" } else { "battle" })));
    match exe.map(|e| std::process::Command::new(e).args(["--t1", nation.key(), "--t2", rival.key()]).spawn()) {
        Some(Ok(_)) => format!("{{\"ok\":true,\"t1\":\"{}\",\"t2\":\"{}\"}}", nation.key(), rival.key()),
        Some(Err(e)) => format!("{{\"ok\":false,\"error\":\"{}\"}}", e.to_string().replace('"', "'")),
        None => "{\"ok\":false,\"error\":\"battle program not found\"}".into(),
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "The Age of Colonials â€” PoC".to_owned(),
        window_width: 1400,
        window_height: 860,
        high_dpi: true,
        sample_count: 4,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    if let Ok(font) = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/PTSerif-Regular.ttf")) {
        set_default_font(font);
    }
    let map = Map::generate(1765);
    let mut gen = General {
        pos: vec2((N / 2) as f32, (N / 2) as f32),
        path: vec![],
        facing: Facing::S,
        walk_phase: 0.0,
        selected: false,
    };
    let mut cam = Cam { offset: Vec2::ZERO, zoom: 1.0 };
    // centre camera on the General
    let centre = cam.to_screen(gen.pos);
    cam.offset = vec2(screen_width() / 2.0, screen_height() / 2.0) - centre;
    let mut drag_last: Option<Vec2> = None;
    let mut order_flash: Option<(Vec2, f32, bool)> = None; // (grid pos, time left, valid)
    // GAME_API_PORT lets a second instance run its control API elsewhere (default 7878)
    let port = std::env::var("GAME_API_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(7878);
    let api_rx = api::start(port);
    let poc = std::env::args().any(|a| a == "--poc");
    // start-of-game screen: pick nations, then the campaign map opens (Menu in campaign returns here)
    let (nation, enemy_nation) = loop {
        let (nation, enemy_nation, load) = start_screen::run(&api_rx).await;
        general::set_coat(Some(start_screen::coat(nation)));
        if poc {
            break (nation, enemy_nation);
        }
        campaign_ui::run(&api_rx, nation, enemy_nation, load).await;
    };
    let mut api_fast = false; // API stand-in for holding Shift
    let mut fast_mul: f32 = ui::load_mul(); // Shift walking-speed multiplier (Settings dialog)
    let mut ui = ui::SetupUi::new();
    let mut api_chars: Vec<char> = vec![];
    let mut api_keys: Vec<String> = vec![];
    let mut shots: Vec<(String, std::sync::mpsc::Sender<String>)> = vec![];
    let mut waits: Vec<(u32, std::sync::mpsc::Sender<String>)> = vec![];
    let mut params = economy::EconParams::load();
    let mut city = city::City::new(&params);
    let mut cui = city_ui::CityUi::new();
    let mut api_wheel = 0.0f32;

    // tiles ordered back-to-front
    let mut order: Vec<(i32, i32)> = (0..N).flat_map(|y| (0..N).map(move |x| (x, y))).collect();
    order.sort_by_key(|&(x, y)| (x + y, x));

    loop {
        let dt = get_frame_time().min(0.05);
        let time = get_time() as f32;
        let mouse = Vec2::from(mouse_position());

        // ---- camera controls
        let modal = ui.open || cui.vars.open;
        let pan = if modal { 0.0 } else { 700.0 * dt };
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) { cam.offset.x += pan; }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) { cam.offset.x -= pan; }
        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) { cam.offset.y += pan; }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) { cam.offset.y -= pan; }
        let raw_wheel = mouse_wheel().1;
        let wheel = if modal { 0.0 } else { raw_wheel };
        if wheel != 0.0 {
            let before = cam.to_grid(mouse);
            cam.zoom = (cam.zoom * if wheel > 0.0 { 1.12 } else { 1.0 / 1.12 }).clamp(0.4, 3.0);
            cam.offset += mouse - cam.to_screen(before);
        }
        if is_mouse_button_down(MouseButton::Middle) && !modal {
            if let Some(l) = drag_last { cam.offset += mouse - l; }
            drag_last = Some(mouse);
        } else {
            drag_last = None;
        }
        if is_key_pressed(KeyCode::Escape) && !modal { gen.selected = false; cui.build = None; }

        // ---- clicks: real mouse + API-simulated
        let mut clicks: Vec<(Vec2, bool)> = vec![]; // (screen pos, is_right)
        let fb_rect = Rect::new(20.0, 92.0, 150.0, 30.0);
        if is_mouse_button_pressed(MouseButton::Left) {
            if fb_rect.contains(mouse) && !modal { launch_field_battle(nation, enemy_nation); } else { clicks.push((mouse, false)); }
        }
        if is_mouse_button_pressed(MouseButton::Right) { clicks.push((mouse, true)); }

        // ---- control API
        while let Ok(req) = api_rx.try_recv() {
            let reply = match req.path.as_str() {
                "/field_battle" => Some(launch_field_battle(nation, enemy_nation)),
                "/nation" => Some(format!("{{\"nation\":\"{}\",\"name\":\"{}\",\"artillery\":{}}}", nation.key(), nation.name(), nation.has_artillery())),
                "/state" => None,
                "/click" => {
                    match (req.f("x"), req.f("y")) {
                        (Some(x), Some(y)) => { clicks.push((vec2(x, y), req.s("button") == Some("right"))); None }
                        _ => Some("{\"error\":\"need x,y\"}".to_string()),
                    }
                }
                "/type" => { api_chars.extend(req.s("text").unwrap_or("").chars()); None }
                "/key" => { api_keys.push(req.s("k").unwrap_or("").to_lowercase()); None }
                "/fast" => { api_fast = req.s("on") != Some("0"); None }
                "/select" => { gen.selected = req.s("on") != Some("0"); None }
                "/move" => match (req.f("gx"), req.f("gy")) {
                    (Some(x), Some(y)) => {
                        let t = (x as i32, y as i32);
                        match find_path(&map, gen.tile(), t) {
                            Some(mut p) => { if !p.is_empty() { p.remove(0); } gen.path = p; None }
                            None => Some("{\"error\":\"unreachable\"}".to_string()),
                        }
                    }
                    _ => Some("{\"error\":\"need gx,gy\"}".to_string()),
                },
                "/camera" => {
                    if let Some(z) = req.f("zoom") { cam.zoom = z.clamp(0.4, 3.0); }
                    let g = vec2(req.f("x").unwrap_or(gen.pos.x), req.f("y").unwrap_or(gen.pos.y));
                    cam.offset = vec2(screen_width() / 2.0, screen_height() / 2.0) - (cam.to_screen(g) - cam.offset);
                    None
                }
                "/stats" => {
                    let mut counts: Vec<(String, usize)> = vec![];
                    for t in &map.tiles {
                        let k = format!("{t:?}");
                        match counts.iter_mut().find(|(n, _)| *n == k) {
                            Some(c) => c.1 += 1,
                            None => counts.push((k, 1)),
                        }
                    }
                    counts.sort_by(|a, b| b.1.cmp(&a.1));
                    let body: Vec<String> = counts.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
                    Some(format!("{{{}}}", body.join(",")))
                }
                "/tile" => {
                    let t = map.get(req.f("gx").unwrap_or(0.0) as i32, req.f("gy").unwrap_or(0.0) as i32);
                    Some(format!("{{\"terrain\":\"{}\"}}", t.map(|t| format!("{t:?}")).unwrap_or("none".into())))
                }
                "/grid_to_screen" => {
                    let p = cam.to_screen(vec2(req.f("gx").unwrap_or(0.0), req.f("gy").unwrap_or(0.0)));
                    Some(format!("{{\"x\":{:.1},\"y\":{:.1}}}", p.x, p.y))
                }
                "/city" => Some(city.json(&params)),
                "/build" => {
                    let kind = req.s("kind").and_then(economy::BuildingKind::from_key);
                    match (kind, req.f("gx"), req.f("gy")) {
                        (Some(k), Some(x), Some(y)) => {
                            let r = city.build(&params, k, x as i32, y as i32, |a, b| map.land(a, b));
                            Some(match r {
                                Ok(()) => { cui.say(format!("{} built", economy::spec(k).name), false); "{\"ok\":true}".to_string() }
                                Err(e) => { cui.say(e.clone(), true); format!("{{\"error\":\"{e}\"}}") }
                            })
                        }
                        (None, _, _) => Some("{\"error\":\"need kind (e.g. city_hall, farm, mill, metal_mine, gold_mine, commerce, housing, fort, powder_mill, war_college, tavern, port, culture)\"}".to_string()),
                        _ => Some("{\"error\":\"need gx,gy\"}".to_string()),
                    }
                }
                "/upgrade" | "/tick" | "/reset" => {
                    let a = match req.path.as_str() {
                        "/upgrade" => city_ui::Action::Upgrade(req.f("gx").unwrap_or(-1.0) as i32, req.f("gy").unwrap_or(-1.0) as i32),
                        "/tick" => city_ui::Action::Tick(req.f("n").unwrap_or(1.0).clamp(1.0, 100_000.0) as u32),
                        _ => city_ui::Action::Reset,
                    };
                    Some(match city_action(a, &mut city, &mut params) {
                        Ok(m) => { cui.say(m.clone(), false); format!("{{\"ok\":true,\"msg\":\"{m}\",\"tick\":{}}}", city.tick) }
                        Err(e) => { cui.say(e.clone(), true); format!("{{\"error\":\"{e}\"}}") }
                    })
                }
                "/params" => {
                    let v: Vec<String> = params.entries().iter().map(|(_, k, v)| format!("\"{k}\":{v}")).collect();
                    Some(format!("{{{}}}", v.join(",")))
                }
                "/param" => match (req.s("key"), req.f("value")) {
                    (Some(k), Some(v)) => {
                        let k = k.to_string();
                        Some(match params.set(&k, v) {
                            Ok(()) => { params.save(); format!("{{\"ok\":true,\"{k}\":{v}}}") }
                            Err(e) => format!("{{\"error\":\"{e}\"}}"),
                        })
                    }
                    _ => Some("{\"error\":\"need key, value\"}".to_string()),
                },
                "/scroll" => { api_wheel += req.f("dy").unwrap_or(0.0); None }
                "/ui" => Some(format!(
                    "{{\"build\":{},\"selected\":{},\"vars_open\":{},\"vars_focus\":{},\"vars_scroll\":{:.0},\"vars_error\":\"{}\",\"msg\":\"{}\",\"buttons\":{{\"tick\":{},\"tick10\":{},\"reset\":{},\"variables\":{},\"upgrade\":{},\"vars_apply\":{},\"vars_cancel\":{},\"vars_defaults\":{}}},\"menu\":[{}]}}",
                    cui.build.map(|k| format!("\"{}\"", k.key())).unwrap_or("null".into()),
                    cui.selected.map(|s| format!("[{},{}]", s.0, s.1)).unwrap_or("null".into()),
                    cui.vars.open,
                    cui.vars.focus.map(|i| format!("\"{}\"", cui.vars.keys[i])).unwrap_or("null".into()),
                    cui.vars.scroll,
                    cui.vars.error.clone().unwrap_or_default(),
                    cui.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default(),
                    rect_json(city_ui::tick_rect()), rect_json(city_ui::tick10_rect()), rect_json(city_ui::reset_rect()), rect_json(city_ui::vars_rect()),
                    rect_json(city_ui::upgrade_rect()), rect_json(city_ui::vapply_rect()), rect_json(city_ui::vcancel_rect()), rect_json(city_ui::vdefaults_rect()),
                    city_ui::menu_kinds().iter().enumerate().map(|(i, k)| format!("{{\"kind\":\"{}\",\"rect\":{}}}", k.key(), rect_json(city_ui::menu_rect(i)))).collect::<Vec<_>>().join(","),
                )),
                "/screenshot" => {
                    shots.push((req.s("path").unwrap_or("screenshot.png").to_string(), req.reply.clone()));
                    continue;
                }
                "/wait" => {
                    waits.push((req.f("frames").unwrap_or(1.0) as u32, req.reply.clone()));
                    continue;
                }
                _ => Some("{\"error\":\"unknown endpoint\"}".to_string()),
            };
            let body = reply.unwrap_or_else(|| {
                let path: Vec<String> = gen.path.iter().map(|p| format!("[{},{}]", p.0, p.1)).collect();
                let s = cam.to_screen(gen.pos);
                let t = gen.tile();
                format!(
                    "{{\"general\":{{\"gx\":{:.3},\"gy\":{:.3},\"tile\":[{},{}],\"terrain\":\"{:?}\",\"screen\":[{:.1},{:.1}],\"selected\":{},\"moving\":{},\"facing\":\"{:?}\",\"path\":[{}]}},\"camera\":{{\"zoom\":{:.2}}},\"screen\":[{},{}],\"fps\":{},\"fast_mul\":{},\"setup\":{{\"fresh\":{},\"open\":{},\"text\":\"{}\",\"error\":\"{}\"}}}}",
                    gen.pos.x, gen.pos.y, t.0, t.1, map.get(t.0, t.1).unwrap_or(Terrain::Grassland),
                    s.x, s.y, gen.selected, gen.moving(), gen.facing, path.join(","),
                    cam.zoom, screen_width(), screen_height(), get_fps(),
                    fast_mul, ui.fresh, ui.open, ui.text, ui.error.clone().unwrap_or_default()
                )
            });
            let _ = req.reply.send(body);
        }

        // ---- Setup button / Settings dialog get first pick of input
        // (the Variables dialog is modal and takes everything while open)
        let vwheel = raw_wheel + std::mem::take(&mut api_wheel);
        let clicks = if cui.vars.open {
            if let Some(p) = cui.vars.handle(clicks, &params, std::mem::take(&mut api_chars), std::mem::take(&mut api_keys), vwheel) {
                if let Ok(m) = city_action(city_ui::Action::Apply(p), &mut city, &mut params) { cui.say(m, false); }
            }
            vec![]
        } else {
            ui.handle(clicks, &mut fast_mul, std::mem::take(&mut api_chars), std::mem::take(&mut api_keys))
        };
        // ---- city widgets (toolbar, tick buttons, info panel)
        let clicks = if ui.open || cui.vars.open {
            vec![]
        } else {
            let (rest, acts) = cui.handle(clicks, &params);
            for a in acts {
                match city_action(a, &mut city, &mut params) {
                    Ok(m) => cui.say(m, false),
                    Err(e) => cui.say(e, true),
                }
            }
            rest
        };

        // ---- selection & orders
        for (click, is_right) in clicks {
            let g = cam.to_grid(click);
            let tile = (g.x.round() as i32, g.y.round() as i32);
            if !is_right {
                if let Some(k) = cui.build {
                    match city.build(&params, k, tile.0, tile.1, |a, b| map.land(a, b)) {
                        Ok(()) => {
                            cui.say(format!("{} built", economy::spec(k).name), false);
                            if k == economy::BuildingKind::CityHall { cui.build = None; }
                        }
                        Err(e) => cui.say(e, true),
                    }
                    continue;
                }
                if !gen.selected && !general::hit_test(cam.to_screen(gen.pos), cam.zoom, click) {
                    // buildings are tall: also accept a click on the roof (one tile in front)
                    let hit = [tile, (tile.0 + 1, tile.1 + 1), (tile.0 + 1, tile.1), (tile.0, tile.1 + 1)].into_iter().find(|t| city.at(t.0, t.1).is_some());
                    cui.selected = hit;
                    if hit.is_some() { continue; }
                }
            }
            let gen_screen = cam.to_screen(gen.pos);
            let left = !is_right;
            if left && general::hit_test(gen_screen, cam.zoom, click) {
                gen.selected = !gen.selected;
            } else if gen.selected {
                let g = cam.to_grid(click);
                let t = (g.x.round() as i32, g.y.round() as i32);
                let path = find_path(&map, gen.tile(), t);
                let valid = path.is_some();
                if let Some(mut p) = path {
                    // walk from current float position: drop the starting tile
                    if !p.is_empty() { p.remove(0); }
                    gen.path = p;
                }
                order_flash = Some((vec2(t.0 as f32, t.1 as f32), 0.8, valid));
            } else if left {
                gen.selected = false;
            }
        }

        let fast = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift) || api_fast;
        gen.update(&map, dt, if fast { fast_mul } else { 1.0 });

        // ---- draw
        clear_background(Color::new(0.06, 0.07, 0.09, 1.0));
        let z = cam.zoom;
        let (sw, sh) = (screen_width(), screen_height());
        let visible = |p: Vec2| p.x > -TILE_W * z * 2.0 && p.x < sw + TILE_W * z * 2.0 && p.y > -TILE_H * z * 6.0 && p.y < sh + TILE_H * z * 3.0;

        for &(x, y) in &order {
            let p = cam.to_screen(vec2(x as f32, y as f32));
            if !visible(p) { continue; }
            let seed = art::hash2(x as u32, y as u32);
            draw_ground(map.get(x, y).unwrap(), p.x, p.y, z, seed, time, &map.neighbors(x, y));
        }

        // city area outline (Chebyshev square around the City Hall) + build cursor
        if let Some(h) = city.hall() {
            let r = params.radius(h.level) as f32 + 0.5;
            let (hx, hy) = (h.gx as f32, h.gy as f32);
            let c = [vec2(hx - r, hy - r), vec2(hx + r, hy - r), vec2(hx + r, hy + r), vec2(hx - r, hy + r)].map(|g| cam.to_screen(g));
            for i in 0..4 {
                let (a, b) = (c[i], c[(i + 1) % 4]);
                draw_line(a.x + 1.0, a.y + 1.0, b.x + 1.0, b.y + 1.0, 2.5 * z, Color::new(0.05, 0.06, 0.10, 0.35));
                draw_line(a.x, a.y, b.x, b.y, 2.0 * z, art::with_alpha(art::GOLD_BRAID, 0.75));
            }
        }
        if let (Some(k), false) = (cui.build, modal) {
            let g = cam.to_grid(mouse);
            let t = (g.x.round() as i32, g.y.round() as i32);
            if map.get(t.0, t.1).is_some() {
                let ok = city.check_build(&params, k, t.0, t.1, |a, b| map.land(a, b)).is_ok();
                let col = if ok { Color::new(0.45, 0.75, 0.40, 0.35) } else { Color::new(0.80, 0.25, 0.20, 0.35) };
                let p = cam.to_screen(vec2(t.0 as f32, t.1 as f32));
                let (hw, hh) = (TILE_W * 0.5 * z, TILE_H * 0.5 * z);
                draw_triangle(vec2(p.x - hw, p.y), vec2(p.x, p.y - hh), vec2(p.x + hw, p.y), col);
                draw_triangle(vec2(p.x - hw, p.y), vec2(p.x, p.y + hh), vec2(p.x + hw, p.y), col);
            }
        }
        if let Some((sx, sy)) = cui.selected {
            let p = cam.to_screen(vec2(sx as f32, sy as f32));
            draw_ellipse_lines(p.x, p.y, 40.0 * z, 20.0 * z, 0.0, 2.0, art::with_alpha(art::GOLD_BRAID, 0.9));
        }

        // target / path markers on the ground
        if gen.selected {
            if let Some(&last) = gen.path.last() {
                let p = cam.to_screen(vec2(last.0 as f32, last.1 as f32));
                draw_ellipse_lines(p.x, p.y, 14.0 * z, 7.0 * z, 0.0, 1.5, art::with_alpha(art::GOLD_BRAID, 0.8));
            }
        }
        // marching-ants dashed line from the General to his destination (gone on arrival)
        if gen.moving() {
            let mut pts = vec![cam.to_screen(gen.pos)];
            pts.extend(gen.path.iter().map(|p| cam.to_screen(vec2(p.0 as f32, p.1 as f32))));
            draw_marquee(&pts, z, time);
        }
        if let Some((g, t, valid)) = order_flash.as_mut() {
            let p = cam.to_screen(*g);
            let c = if *valid { art::with_alpha(art::WHITE_WOOL, *t) } else { Color::new(0.7, 0.2, 0.15, *t) };
            let r = (1.0 - *t) * 10.0 + 8.0;
            draw_ellipse_lines(p.x, p.y, r * z, r * 0.5 * z, 0.0, 2.0, c);
            *t -= dt;
            if *t <= 0.0 { order_flash = None; }
        }

        // features + unit, depth sorted by x+y
        let gen_depth = gen.pos.x + gen.pos.y;
        let mut gen_drawn = false;
        let draw_gen = |gen: &General| {
            let s = cam.to_screen(gen.pos);
            draw_general(s.x, s.y, z, gen.facing, gen.walk_phase, gen.moving(), gen.selected, time);
        };
        for &(x, y) in &order {
            if !gen_drawn && (x + y) as f32 > gen_depth + 0.01 {
                draw_gen(&gen);
                gen_drawn = true;
            }
            let p = cam.to_screen(vec2(x as f32, y as f32));
            if !visible(p) { continue; }
            let seed = art::hash2(x as u32, y as u32);
            match city.at(x, y) {
                Some(i) => {
                    let b = &city.buildings[i];
                    buildings::draw_building(b.kind, b.level, p.x, p.y, z, seed, time, map.water_dir(x, y));
                }
                None => draw_feature(map.get(x, y).unwrap(), p.x, p.y, z, seed, time),
            }
        }
        if !gen_drawn { draw_gen(&gen); }

        // HUD
        let hover = cam.to_grid(mouse);
        let ht = map.get(hover.x.round() as i32, hover.y.round() as i32);
        draw_rectangle(10.0, 10.0, 430.0, 74.0, Color::new(0.08, 0.07, 0.06, 0.75));
        draw_text(&format!("The Age of Colonials - {}", nation.name()), 20.0, 32.0, 22.0, art::WHITE_WOOL);
        draw_text(&format!("Click General to select, click/right-click map to march (hold Shift = {}x). Esc deselect.", ui::format_mul(fast_mul)), 20.0, 52.0, 16.0, art::shade(art::WHITE_WOOL, -0.2));
        draw_text(&format!("WASD/arrows pan, wheel zoom, middle-drag.   Terrain: {}", ht.map(|t| format!("{t:?}")).unwrap_or("-".into())), 20.0, 72.0, 16.0, art::shade(art::WHITE_WOOL, -0.2));

        ui::draw_button(fb_rect, "Field battle", fb_rect.contains(mouse));
        cui.draw(&city, &params, dt);
        ui.draw(time);
        cui.vars.draw(time);

        // API screenshots
        if !shots.is_empty() {
            let img = get_screen_data();
            let (w, h) = (img.width as usize, img.height as usize);
            for (path, reply) in shots.drain(..) {
                img.export_png(&path);
                let _ = reply.send(format!("{{\"saved\":\"{}\",\"w\":{w},\"h\":{h}}}", path.replace('\\', "/")));
            }
        }
        waits.retain_mut(|(n, reply)| {
            if *n <= 1 { let _ = reply.send("{\"ok\":true}".into()); false } else { *n -= 1; true }
        });

        next_frame().await;
    }
}
