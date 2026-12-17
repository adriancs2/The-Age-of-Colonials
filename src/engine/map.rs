//! Grid matrix of terrain tiles: deterministic generator and a plain ASCII loader.
//! `Terrain` mirrors `src/terrain.rs` (which depends on macroquad for drawing) and
//! `move_cost` is a verbatim copy of `terrain::move_cost`.

use super::Rng;

pub type Tile = (i32, i32);

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terrain {
    Grassland,
    Hills,
    River,
    Forest,
    Mountain,
    Desert,
    DeepOcean,
    CoastShallows,
    Tundra,
    Arctic,
}

impl Terrain {
    /// Movement cost multiplier (same as `terrain::move_cost`). INFINITY = impassable on land.
    pub fn move_cost(self) -> f32 {
        match self {
            Terrain::DeepOcean | Terrain::CoastShallows => f32::INFINITY,
            Terrain::Mountain => 3.0,
            Terrain::Hills | Terrain::Forest => 1.8,
            Terrain::River => 1.5,
            _ => 1.0,
        }
    }
    pub fn passable(self) -> bool {
        self.move_cost().is_finite()
    }
    pub fn ch(self) -> char {
        match self {
            Terrain::Grassland => '.',
            Terrain::Hills => 'h',
            Terrain::River => '~',
            Terrain::Forest => 'f',
            Terrain::Mountain => 'M',
            Terrain::Desert => 'd',
            Terrain::DeepOcean => 'O',
            Terrain::CoastShallows => 'o',
            Terrain::Tundra => 't',
            Terrain::Arctic => 'a',
        }
    }
    pub fn from_ch(c: char) -> Option<Terrain> {
        Some(match c {
            '.' | 'g' => Terrain::Grassland,
            'h' => Terrain::Hills,
            '~' | 'r' => Terrain::River,
            'f' => Terrain::Forest,
            'M' | 'm' => Terrain::Mountain,
            'd' => Terrain::Desert,
            'O' => Terrain::DeepOcean,
            'o' => Terrain::CoastShallows,
            't' => Terrain::Tundra,
            'a' => Terrain::Arctic,
            _ => return None,
        })
    }
    /// Economy land class (for completeness; the city model uses a typical land modifier).
    pub fn forage(self) -> bool {
        matches!(self, Terrain::Grassland | Terrain::Forest | Terrain::River)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Map {
    pub w: i32,
    pub h: i32,
    pub tiles: Vec<Terrain>,
    /// Built roads (overlay, same indexing as `tiles`).
    pub roads: Vec<bool>,
    /// Movement cost of a road tile (any terrain).
    pub road_cost: f32,
}

pub fn cheb(a: Tile, b: Tile) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

pub const DIRS8: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

impl Map {
    pub fn filled(w: i32, h: i32, t: Terrain) -> Map {
        Map { w, h, tiles: vec![t; (w * h) as usize], roads: vec![false; (w * h) as usize], road_cost: 0.5 }
    }
    pub fn inside(&self, t: Tile) -> bool {
        t.0 >= 0 && t.1 >= 0 && t.0 < self.w && t.1 < self.h
    }
    pub fn at(&self, t: Tile) -> Terrain {
        self.tiles[(t.1 * self.w + t.0) as usize]
    }
    pub fn set(&mut self, t: Tile, v: Terrain) {
        let w = self.w;
        self.tiles[(t.1 * w + t.0) as usize] = v;
    }
    pub fn road(&self, t: Tile) -> bool {
        self.inside(t) && self.roads[(t.1 * self.w + t.0) as usize]
    }
    pub fn set_road(&mut self, t: Tile, on: bool) {
        let w = self.w;
        if self.inside(t) {
            self.roads[(t.1 * w + t.0) as usize] = on;
        }
    }
    /// Movement cost of entering a tile: terrain cost, or the road cost on a road tile.
    pub fn cost(&self, t: Tile) -> f32 {
        let c = self.at(t).move_cost();
        if c.is_finite() && self.road(t) { c.min(self.road_cost) } else { c }
    }
    pub fn neighbours(&self, t: Tile) -> impl Iterator<Item = Tile> + '_ {
        DIRS8.iter().map(move |d| (t.0 + d.0, t.1 + d.1)).filter(move |&n| self.inside(n))
    }

    /// Plain ASCII: one row per line, characters from `Terrain::ch`. Blank lines ignored.
    pub fn from_ascii(text: &str) -> Result<Map, String> {
        let rows: Vec<&str> = text.lines().map(|l| l.trim_end()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        let h = rows.len() as i32;
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as i32;
        if w == 0 {
            return Err("empty map".into());
        }
        let mut m = Map::filled(w, h, Terrain::DeepOcean);
        for (y, r) in rows.iter().enumerate() {
            for (x, c) in r.chars().enumerate() {
                let t = Terrain::from_ch(c).ok_or(format!("bad map char '{c}' at {x},{y}"))?;
                m.set((x as i32, y as i32), t);
            }
        }
        Ok(m)
    }
    pub fn to_ascii(&self) -> String {
        let mut s = String::new();
        for y in 0..self.h {
            for x in 0..self.w {
                s.push(self.at((x, y)).ch());
            }
            s.push('\n');
        }
        s
    }

    /// Deterministic continent: value noise for height and moisture, ocean border, rivers.
    pub fn generate(w: i32, h: i32, seed: u64) -> Map {
        let mut rng = Rng::new(seed);
        let grid = |rng: &mut Rng, cell: i32| -> (i32, Vec<f32>) {
            let gw = w / cell + 2;
            let gh = h / cell + 2;
            (gw, (0..gw * gh).map(|_| rng.f01()).collect())
        };
        let sample = |g: &(i32, Vec<f32>), cell: i32, x: i32, y: i32| -> f32 {
            let (gw, v) = g;
            let fx = x as f32 / cell as f32;
            let fy = y as f32 / cell as f32;
            let (ix, iy) = (fx as i32, fy as i32);
            let (tx, ty) = (fx - ix as f32, fy - iy as f32);
            let s = |a: f32| a * a * (3.0 - 2.0 * a);
            let at = |i: i32, j: i32| v[(j * gw + i) as usize];
            let a = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * s(tx);
            let b = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * s(tx);
            a + (b - a) * s(ty)
        };
        let h1 = grid(&mut rng, 8);
        let h2 = grid(&mut rng, 3);
        let m1 = grid(&mut rng, 6);
        let mut m = Map::filled(w, h, Terrain::Grassland);
        for y in 0..h {
            for x in 0..w {
                let edge = (x.min(w - 1 - x).min(y.min(h - 1 - y))) as f32;
                let height = 0.65 * sample(&h1, 8, x, y) + 0.35 * sample(&h2, 3, x, y) - if edge < 2.0 { 0.6 } else { 0.0 };
                let moist = sample(&m1, 6, x, y);
                let t = if height < 0.12 {
                    Terrain::DeepOcean
                } else if height < 0.2 {
                    Terrain::CoastShallows
                } else if height > 0.8 {
                    Terrain::Mountain
                } else if height > 0.68 {
                    Terrain::Hills
                } else if moist > 0.62 {
                    Terrain::Forest
                } else if moist < 0.18 {
                    Terrain::Desert
                } else {
                    Terrain::Grassland
                };
                m.set((x, y), t);
            }
        }
        // a couple of rivers running down from random hills, steepest-ish random walk
        for _ in 0..2 {
            let mut p = (2 + rng.below((w - 4) as u64) as i32, 2 + rng.below((h - 4) as u64) as i32);
            for _ in 0..(w + h) {
                if !m.inside(p) || !m.at(p).passable() {
                    break;
                }
                if m.at(p) != Terrain::Mountain {
                    m.set(p, Terrain::River);
                }
                let d = DIRS8[rng.below(4) as usize];
                p = (p.0 + d.0, p.1 + d.1);
            }
        }
        m
    }

    /// Movement path (Dijkstra on move costs, 8-way). `avoid` adds a cost per tile.
    pub fn find_path(&self, from: Tile, to: Tile, avoid: &dyn Fn(Tile) -> f32) -> Option<Vec<Tile>> {
        use std::cmp::Ordering;
        use std::collections::BinaryHeap;
        #[derive(PartialEq)]
        struct N(f32, Tile);
        impl Eq for N {}
        impl PartialOrd for N {
            fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for N {
            fn cmp(&self, o: &Self) -> Ordering {
                o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal).then_with(|| o.1.cmp(&self.1))
            }
        }
        if !self.inside(to) || !self.at(to).passable() {
            return None;
        }
        let n = (self.w * self.h) as usize;
        let idx = |t: Tile| (t.1 * self.w + t.0) as usize;
        let mut dist = vec![f32::INFINITY; n];
        let mut prev: Vec<Option<Tile>> = vec![None; n];
        let mut heap = BinaryHeap::new();
        dist[idx(from)] = 0.0;
        heap.push(N(0.0, from));
        while let Some(N(d, t)) = heap.pop() {
            if t == to {
                break;
            }
            if d > dist[idx(t)] {
                continue;
            }
            for nb in self.neighbours(t) {
                let c = self.cost(nb);
                if !c.is_finite() {
                    continue;
                }
                let diag = if nb.0 != t.0 && nb.1 != t.1 { 1.001 } else { 1.0 };
                let nd = d + c * diag + avoid(nb);
                if nd < dist[idx(nb)] {
                    dist[idx(nb)] = nd;
                    prev[idx(nb)] = Some(t);
                    heap.push(N(nd, nb));
                }
            }
        }
        if !dist[idx(to)].is_finite() {
            return None;
        }
        let mut path = vec![to];
        let mut c = to;
        while let Some(p) = prev[idx(c)] {
            if p == from {
                break;
            }
            path.push(p);
            c = p;
        }
        path.reverse();
        if from == to {
            path.clear();
        }
        Some(path)
    }
}
