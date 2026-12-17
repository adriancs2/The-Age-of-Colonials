//! City Hall dialogs: the budget & income report, and army management with the battalion editor.

use super::*;
use age_of_colonials::engine::budget::{city_budget, CityBudget};

const ROW_H: f32 = 30.0;
const KINDS: [FigKind; 3] = [FigKind::Infantry, FigKind::Cavalry, FigKind::Artillery];

/// 12345.6 -> "12,346"
pub(super) fn fmt_num(v: f32) -> String {
    let n = v.round().abs() as u64;
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// +1,234 / -1,234, or plain 0 when nothing.
fn signed(v: f32, sign: char) -> String {
    if v.round() == 0.0 { "0".into() } else { format!("{sign}{}", fmt_num(v)) }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn kind_label(k: FigKind) -> &'static str {
    match k {
        FigKind::Infantry => "Infantry",
        FigKind::Cavalry => "Cavalry",
        FigKind::Artillery => "Artillery",
        FigKind::General => "General",
    }
}

/// One line of the details pane: (indent, text, amount text, colour).
type DLine = (f32, String, String, Color);

fn detail_lines(b: &CityBudget, row: usize) -> Vec<DLine> {
    let r = &b.rows[row];
    let good = Color::new(0.55, 0.85, 0.45, 1.0);
    let mut v: Vec<DLine> = vec![];
    v.push((0.0, "(plus) production + income".into(), format!("+{}", fmt_num(r.income_total())), art::GOLD_BRAID));
    for (i, s) in r.income.iter().enumerate() {
        v.push((14.0, format!("section {}: {}", i + 1, s.title), signed(s.total(), '+'), TEXT));
        if s.items.is_empty() {
            v.push((32.0, "(none)".into(), String::new(), DIM));
        }
        for it in &s.items {
            v.push((32.0, it.label.clone(), format!("+{}", fmt_num(it.amount)), good));
        }
    }
    v.push((0.0, String::new(), String::new(), TEXT));
    v.push((0.0, "(minus) expenses".into(), format!("-{}", fmt_num(r.expense_total())), art::GOLD_BRAID));
    for (i, s) in r.expense.iter().enumerate() {
        v.push((14.0, format!("section {}: {}", i + 1, s.title), signed(s.total(), '-'), TEXT));
        if s.items.is_empty() {
            v.push((32.0, "(none)".into(), String::new(), DIM));
        }
        for it in &s.items {
            v.push((32.0, it.label.clone(), format!("-{}", fmt_num(it.amount)), BAD));
        }
    }
    v.push((0.0, String::new(), String::new(), TEXT));
    v.push((
        0.0,
        format!("Balance: {} stock + {} - {} =", fmt_num(r.stock), fmt_num(r.income_total()), fmt_num(r.expense_total())),
        fmt_num(r.next),
        art::GOLD_BRAID,
    ));
    if let Some(w) = &r.warning {
        v.push((0.0, format!("! {w}"), String::new(), BAD));
    }
    v
}

impl Game {
    pub(super) fn dialog_open(&self) -> bool {
        self.budget.is_some() || self.army.is_some()
    }

    pub(super) fn open_budget(&mut self, c: usize) {
        self.placing = None;
        self.army = None;
        self.budget = Some((c, 0, 0.0));
    }

    pub(super) fn open_army(&mut self, c: usize) {
        self.placing = None;
        self.budget = None;
        let first = self.w.battalions.iter().find(|b| b.side == PLAYER && b.tile == self.w.cities[c].tile).map(|b| b.id);
        self.army = Some((c, first));
    }

    fn dialog_frame(&mut self, title: &str) -> Option<Rect> {
        let (sw, sh) = (screen_width(), screen_height());
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.5));
        let r = Rect::new((sw / 2.0 - 480.0).max(8.0), 52.0, 960.0f32.min(sw - 16.0), sh - 96.0);
        Self::panel(r, title);
        let close = self.button(Rect::new(r.x + r.w - 104.0, r.y + 8.0, 92.0, 28.0), "Close");
        if close || is_key_pressed(KeyCode::Escape) {
            return None;
        }
        Some(r)
    }

    // ----------------------------------------------------------------- budget

    pub(super) fn budget_json(&self, c: usize) -> String {
        let b = city_budget(&self.w, c, self.w.turn_days(self.turn_len));
        let rows: Vec<String> = b
            .rows
            .iter()
            .map(|r| {
                let secs = |v: &Vec<age_of_colonials::engine::budget::Section>| {
                    v.iter()
                        .map(|s| format!("{{\"title\":\"{}\",\"total\":{:.1},\"items\":[{}]}}", s.title, s.total(), s.items.iter().map(|i| format!("{{\"label\":\"{}\",\"amount\":{:.1}}}", i.label.replace('"', "'"), i.amount)).collect::<Vec<_>>().join(",")))
                        .collect::<Vec<_>>()
                        .join(",")
                };
                format!(
                    "{{\"resource\":\"{}\",\"production\":{:.1},\"expenses\":{:.1},\"stock\":{:.1},\"next\":{:.1},\"warning\":{},\"income\":[{}],\"expense\":[{}]}}",
                    r.key,
                    r.income_total(),
                    r.expense_total(),
                    r.stock,
                    r.next,
                    r.warning.as_ref().map(|w| format!("\"{}\"", w.replace('"', "'"))).unwrap_or("null".into()),
                    secs(&r.income),
                    secs(&r.expense)
                )
            })
            .collect();
        format!("{{\"city\":\"{}\",\"days\":{},\"rows\":[{}]}}", b.name, b.days, rows.join(","))
    }

    pub(super) fn draw_budget(&mut self) {
        let Some((c, mut sel, mut scroll)) = self.budget else { return };
        let days = self.w.turn_days(self.turn_len);
        let b = city_budget(&self.w, c, days);
        let Some(r) = self.dialog_frame(&format!("City Hall budget - {}   (next turn: {days} days)", b.name)) else {
            self.budget = None;
            self.click = None;
            return;
        };
        let mouse = Vec2::from(mouse_position());
        // table
        let cols = [r.x + 16.0, r.x + 140.0, r.x + 300.0, r.x + 460.0, r.x + 620.0, r.x + 780.0];
        let hy = r.y + 64.0;
        for (i, h) in ["view details", "resource", "production", "expenses", "current stock", "next turn"].iter().enumerate() {
            draw_text(h, cols[i], hy, 16.0, DIM);
        }
        draw_line(r.x + 12.0, hy + 8.0, r.x + r.w - 12.0, hy + 8.0, 1.0, PANEL_EDGE);
        for (i, row) in b.rows.iter().enumerate() {
            let y = hy + 14.0 + i as f32 * ROW_H;
            if i == sel {
                draw_rectangle(r.x + 10.0, y, r.w - 20.0, ROW_H - 2.0, Color::new(0.85, 0.70, 0.30, 0.12));
            }
            if self.button(Rect::new(cols[0], y + 2.0, 110.0, ROW_H - 6.0), "view details") {
                sel = i;
                scroll = 0.0;
            }
            let ty = y + 20.0;
            draw_text(&cap(row.key), cols[1], ty, 18.0, TEXT);
            draw_text(&format!("+{}", fmt_num(row.income_total())), cols[2], ty, 18.0, Color::new(0.55, 0.85, 0.45, 1.0));
            draw_text(&format!("-{}", fmt_num(row.expense_total())), cols[3], ty, 18.0, BAD);
            draw_text(&fmt_num(row.stock), cols[4], ty, 18.0, TEXT);
            draw_text(&fmt_num(row.next), cols[5], ty, 18.0, if row.warning.is_some() { BAD } else { TEXT });
            if row.warning.is_some() {
                draw_text("!", cols[5] + 90.0, ty, 18.0, BAD);
            }
        }
        // details
        let dy = hy + 22.0 + b.rows.len() as f32 * ROW_H;
        let dr = Rect::new(r.x + 12.0, dy, r.w - 24.0, r.y + r.h - dy - 12.0);
        draw_rectangle(dr.x, dr.y, dr.w, dr.h, Color::new(0.05, 0.045, 0.04, 0.9));
        draw_rectangle_lines(dr.x, dr.y, dr.w, dr.h, 1.0, PANEL_EDGE);
        draw_text(&format!("Details: {}", cap(b.rows[sel].key)), dr.x + 12.0, dr.y + 24.0, 20.0, art::GOLD_BRAID);
        let lines = detail_lines(&b, sel);
        let lh = 20.0;
        let view = ((dr.h - 44.0) / lh).floor().max(1.0) as usize;
        let max_scroll = lines.len().saturating_sub(view) as f32;
        if dr.contains(mouse) {
            let wh = mouse_wheel().1;
            if wh != 0.0 {
                scroll = (scroll - wh.signum() * 3.0).clamp(0.0, max_scroll);
            }
        }
        scroll = scroll.clamp(0.0, max_scroll);
        for (i, (ind, text, amt, col)) in lines.iter().skip(scroll as usize).take(view).enumerate() {
            let y = dr.y + 48.0 + i as f32 * lh;
            draw_text(text, dr.x + 14.0 + ind, y, 16.0, *col);
            if !amt.is_empty() {
                let tw = measure_text(amt, None, 16, 1.0).width;
                draw_text(amt, dr.x + dr.w - 24.0 - tw, y, 16.0, *col);
            }
        }
        if max_scroll > 0.0 {
            draw_text(&format!("wheel to scroll  {:.0}/{:.0}", scroll, max_scroll), dr.x + dr.w - 190.0, dr.y + 22.0, 14.0, DIM);
        }
        self.budget = Some((c, sel, scroll));
        self.click = None; // modal
    }

    // ----------------------------------------------------------------- army

    /// Send a battalion to attack the nearest enemy city it can reach (Engage stance).
    pub(super) fn attack_nearest(&mut self, id: u32) -> String {
        let Some(b) = self.w.bat(id) else { return "no battalion".into() };
        if !self.w.cities.iter().any(|c| c.side != PLAYER) {
            self.note("No enemy city founded yet.", true);
            return "no enemy city".into();
        }
        let (from, retreat) = (b.tile, b.order.retreat);
        let target = self
            .w
            .cities
            .iter()
            .filter(|c| c.side != PLAYER)
            .filter_map(|c| self.w.map.find_path(from, c.tile, &|_| 0.0).map(|p| (p.len(), c.name.clone(), p)))
            .min_by_key(|x| x.0);
        let Some((_, name, path)) = target else {
            self.note("No enemy city reachable by land.", true);
            return "no target".into();
        };
        match self.w.set_order(id, Order::new(OrderKind::Move { path }, Stance::Engage, retreat)) {
            Ok(()) => {
                self.note(format!("Attack ordered on {name} (Engage stance): marches at End Turn."), false);
                format!("attack {name}")
            }
            Err(e) => {
                self.note(e.clone(), true);
                e
            }
        }
    }

    pub(super) fn new_battalion(&mut self, c: usize) -> Result<u32, String> {
        // trained soldiers join the garrison daily, so the depot is often empty: then the new
        // general comes from a garrison battalion (its best infantryman steps out)
        if self.w.cities[c].depot.is_empty() {
            let tile = self.w.cities[c].tile;
            let donor = self.w.battalions.iter().filter(|b| b.side == PLAYER && b.tile == tile && b.count(FigKind::Infantry) > 0).max_by_key(|b| b.count(FigKind::Infantry)).map(|b| b.id);
            if let Some(d) = donor {
                let _ = self.w.battalion_to_depot(d, FigKind::Infantry, 1);
            }
        }
        let r = self.w.promote_general(PLAYER, c, None, None);
        match &r {
            Ok(id) => {
                let n = self.w.bat(*id).map(|b| b.name.clone()).unwrap_or_default();
                self.note(format!("{n} raised: a soldier from the depot is promoted general. Assign soldiers, then march out."), false);
            }
            Err(e) => self.note(format!("Cannot raise a battalion: {e} (needs a soldier in the depot, 300 gold, 100 goods)"), true),
        }
        r
    }

    pub(super) fn assign(&mut self, id: u32, k: FigKind, n: i32) -> String {
        let r = if n >= 0 { self.w.depot_to_battalion(id, k, n as u32) } else { self.w.battalion_to_depot(id, k, (-n) as u32) };
        match r {
            Ok(m) => format!("moved {m}"),
            Err(e) => {
                self.note(e.clone(), true);
                e
            }
        }
    }

    pub(super) fn draw_army(&mut self) {
        let Some((c, mut sel)) = self.army else { return };
        let city = self.w.cities[c].clone();
        let fort = self.w.max_train_level(c);
        let Some(r) = self.dialog_frame(&format!("Army - {}   (Fort L{fort})", city.name)) else {
            self.army = None;
            self.click = None;
            return;
        };
        let planning = self.planning();
        let mouse = Vec2::from(mouse_position());
        let kinds: Vec<FigKind> = if self.w.side_has_artillery(PLAYER) { KINDS.to_vec() } else { KINDS[..2].to_vec() };
        // ---------------- left: garrison, depot, training, field
        let lx = r.x + 16.0;
        let lw = 440.0;
        let mut y = r.y + 64.0;
        draw_text("Battalions in the city", lx, y, 17.0, art::GOLD_BRAID);
        y += 8.0;
        let garrison: Vec<(u32, String)> = self
            .w
            .battalions
            .iter()
            .filter(|b| b.side == PLAYER && b.tile == city.tile)
            .map(|b| {
                (
                    b.id,
                    format!(
                        "{}  (Gen L{})  {}/{}/{}  HP {:.0}%",
                        b.name,
                        b.general.level,
                        b.count(FigKind::Infantry),
                        b.count(FigKind::Cavalry),
                        b.count(FigKind::Artillery),
                        b.hp_frac() * 100.0
                    ),
                )
            })
            .collect();
        if garrison.is_empty() {
            draw_text("(none - raise one below)", lx + 8.0, y + 18.0, 15.0, DIM);
            y += 26.0;
        }
        for (id, label) in &garrison {
            let br = Rect::new(lx, y, lw, 26.0);
            if Some(*id) == sel {
                draw_rectangle(br.x - 2.0, br.y - 2.0, br.w + 4.0, br.h + 4.0, Color::new(0.85, 0.70, 0.30, 0.25));
            }
            if self.button(br, label) {
                sel = Some(*id);
            }
            y += 30.0;
        }
        let nb = Rect::new(lx, y + 4.0, lw, 28.0);
        if nb.contains(mouse) {
            self.tooltip = Some((mouse, "Promote the best depot soldier: 300 gold, 100 goods".into()));
        }
        if planning && self.button(nb, "+ Raise new battalion (promote a general)") {
            if let Ok(id) = self.new_battalion(c) {
                sel = Some(id);
            }
        }
        y += 50.0;
        // depot
        draw_text(&format!("Depot: {} trained soldiers waiting", city.depot.len()), lx, y, 17.0, art::GOLD_BRAID);
        y += 22.0;
        for &k in &kinds {
            let mut lv: Vec<(u8, u32)> = vec![];
            for f in city.depot.iter().filter(|f| f.kind == k) {
                match lv.iter_mut().find(|x| x.0 == f.level) {
                    Some(x) => x.1 += 1,
                    None => lv.push((f.level, 1)),
                }
            }
            lv.sort();
            let detail = if lv.is_empty() { "-".to_string() } else { lv.iter().map(|(l, n)| format!("L{l} x{n}")).collect::<Vec<_>>().join(", ") };
            draw_text(&format!("{:<10} {}", kind_label(k), detail), lx + 8.0, y, 15.0, TEXT);
            y += 19.0;
        }
        y += 10.0;
        // training
        let queued: u32 = city.train_queue.iter().map(|o| o.n).sum();
        draw_text(&format!("Fort training queue: {queued}"), lx, y, 17.0, art::GOLD_BRAID);
        y += 20.0;
        for o in &city.train_queue {
            draw_text(&format!("{} L{} x{}", kind_label(o.kind), o.level, o.n), lx + 8.0, y, 15.0, TEXT);
            y += 18.0;
        }
        let tl = self.train_level.clamp(1, fort.max(1));
        let bw = (lw - 16.0) / kinds.len() as f32;
        for (i, &k) in kinds.iter().enumerate() {
            let br = Rect::new(lx + i as f32 * (bw + 8.0), y + 4.0, bw, 26.0);
            if br.contains(mouse) {
                let mut cost = self.w.train_cost(PLAYER, k, tl);
                for v in &mut cost {
                    *v *= 5.0;
                }
                self.tooltip = Some((mouse, format!("5x L{tl}: {}", fmt_cost(&cost))));
            }
            if planning && self.button(br, &format!("+5 {}", kind_label(k).to_lowercase())) {
                match self.w.order_training(PLAYER, c, k, tl, 5) {
                    Ok(()) => self.note(format!("5 {} queued at the Fort.", kind_label(k).to_lowercase()), false),
                    Err(e) => self.note(e, true),
                }
            }
        }
        y += 46.0;
        // field battalions of this city
        let field: Vec<(u32, String, Tile)> = self
            .w
            .battalions
            .iter()
            .filter(|b| b.side == PLAYER && b.home == c && b.tile != city.tile)
            .map(|b| (b.id, format!("{}  {} figs  at ({},{})  {}", b.name, b.tooth(), b.tile.0, b.tile.1, order_name(&b.order.kind)), b.tile))
            .collect();
        draw_text("In the field (click to select on the map)", lx, y, 17.0, art::GOLD_BRAID);
        y += 8.0;
        if field.is_empty() {
            draw_text("(none)", lx + 8.0, y + 18.0, 15.0, DIM);
        }
        for (id, label, t) in field {
            if y + 26.0 > r.y + r.h - 8.0 {
                break;
            }
            if self.button(Rect::new(lx, y, lw, 24.0), &label) {
                self.select(Sel::Bat(id));
                self.cam.centre_on(t);
                self.army = None;
                self.click = None;
                return;
            }
            y += 28.0;
        }

        // ---------------- right: battalion editor
        let rx = r.x + 480.0;
        let rw = r.w - 496.0;
        draw_line(rx - 12.0, r.y + 48.0, rx - 12.0, r.y + r.h - 12.0, 1.0, PANEL_EDGE);
        let Some(id) = sel.filter(|id| self.w.bat(*id).map(|b| b.tile == city.tile).unwrap_or(false)) else {
            draw_text("Battalion editor", rx, r.y + 64.0, 17.0, art::GOLD_BRAID);
            draw_text("Select or raise a battalion in the city to edit it.", rx, r.y + 90.0, 15.0, DIM);
            self.army = Some((c, None));
            self.click = None;
            return;
        };
        let b = self.w.bat(id).cloned().unwrap_or_else(|| unreachable!());
        let mut y = r.y + 64.0;
        draw_text(&format!("Battalion editor: {}", b.name), rx, y, 17.0, art::GOLD_BRAID);
        y += 24.0;
        let capn = b.general.slot_cap(&self.w.p);
        let max_range = self.w.battalion_max_travel_range(id);
        let path = self.planned_path(id);
        let travel_line = if !path.is_empty() {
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
        for l in [
            format!("General {} (L{}, XP {}), from {:?}", b.general.name, b.general.level, b.general.xp, b.general.origin),
            format!("Slots {}/{}   HP {}/{}", b.slots_used(), capn, b.hp(), b.max_hp()),
            format!("Food {}   Powder {}   Wagons {}   Explorers {}", b.food, b.powder, b.tail, b.explorers),
            travel_line,
        ] {
            draw_text(&l, rx, y, 15.0, TEXT);
            y += 19.0;
        }
        draw_text(
            &format!(
                "Scales: City Hall +{}, Fort +{}, Gen +Range +{} tiles/lvl",
                self.w.p.travel_range_per_city_hall.round() as i32,
                self.w.p.travel_range_per_fort.round() as i32,
                self.w.p.travel_range_per_xp_upgrade.round() as i32,
            ),
            rx,
            y,
            13.0,
            DIM,
        );
        y += 16.0;
        // slot bar
        let frac = (b.slots_used() as f32 / capn.max(1) as f32).min(1.0);
        draw_rectangle(rx, y - 4.0, rw, 8.0, Color::new(0.1, 0.09, 0.08, 1.0));
        draw_rectangle(rx, y - 4.0, rw * frac, 8.0, art::GOLD_BRAID);
        y += 10.0;
        let r_lvl = b.general.upgrade_level(GenUpgrade::Range);
        let r_lbl = match b.general.upgrade_cost(GenUpgrade::Range, &self.w.p) {
            Some(cost) => format!("+Range L{r_lvl} ({cost} XP)"),
            None => format!("+Range L{r_lvl} (MAX)"),
        };
        let rbtn = Rect::new(rx, y, rw, 24.0);
        if rbtn.contains(mouse) {
            let bonus = b.general.travel_range_bonus(&self.w.p);
            let per_lvl = self.w.p.travel_range_per_xp_upgrade.round() as i32;
            self.tooltip = Some((mouse, format!("General +Range (+{per_lvl} tiles/lvl): +{bonus} tiles/turn active (have {} XP)", b.general.xp)));
        }
        if planning && self.button(rbtn, &r_lbl) {
            match self.w.upgrade_battalion_travel_range(id) {
                Ok(()) => self.note(format!("General upgraded (+Range): travel now {} tiles/turn.", self.w.battalion_max_travel_range(id)), false),
                Err(e) => self.note(format!("Cannot upgrade +Range: {e}"), true),
            }
        } else if !planning {
            draw_button(rbtn, &r_lbl, false);
        }
        y += 42.0;
        draw_text("Soldiers  (in battalion / in depot)", rx, y, 15.0, DIM);
        y += 8.0;
        for &k in &kinds {
            let have = b.count(k);
            let dep = city.depot.iter().filter(|f| f.kind == k).count();
            draw_text(&format!("{:<10} {:>3}   depot {:>3}", kind_label(k), have, dep), rx, y + 19.0, 16.0, TEXT);
            let bx = rx + rw - 4.0 * 48.0;
            for (j, (lbl, n)) in [("-5", -5), ("-1", -1), ("+1", 1), ("+5", 5)].into_iter().enumerate() {
                if planning && self.button(Rect::new(bx + j as f32 * 48.0, y + 2.0, 44.0, 24.0), lbl) {
                    self.assign(id, k, n);
                }
            }
            y += 30.0;
        }
        // ---- supplies: wagons (the logistics tail) and explorers
        y += 4.0;
        draw_text("Supplies (loaded when the battalion leaves the city)", rx, y + 14.0, 15.0, DIM);
        y += 22.0;
        let tmax = self.w.p.tail_max as u32;
        let wagons = b.pack_tail.unwrap_or(self.w.p.tail_default as u32).min(tmax);
        let (food, powder, days) = self.w.wagon_load(id, wagons);
        draw_text(&format!("Wagons {wagons:>2}/{tmax}  ({wagons} drivers from the city)"), rx, y + 19.0, 16.0, TEXT);
        let bx = rx + rw - 2.0 * 48.0;
        for (j, (lbl, d)) in [("-1", -1i32), ("+1", 1)].into_iter().enumerate() {
            if planning && self.button(Rect::new(bx + j as f32 * 48.0, y + 2.0, 44.0, 24.0), lbl) {
                let n = (wagons as i32 + d).clamp(0, tmax as i32) as u32;
                if let Some(bm) = self.w.bat_mut(id) {
                    bm.pack_tail = Some(n);
                }
            }
        }
        y += 28.0;
        let cost = self.w.wagon_cost(wagons);
        let short = (0..5).any(|k| self.w.available(c)[k] < cost[k]);
        draw_text(&format!("Carries {food} rations, {powder} powder: ~{days:.0} days of march"), rx + 8.0, y + 14.0, 14.0, TEXT);
        y += 18.0;
        draw_text(&format!("City pays: {}{}", fmt_cost(&cost), if short { "  (stock short: fewer wagons)" } else { "" }), rx + 8.0, y + 14.0, 14.0, if short { BAD } else { DIM });
        y += 22.0;
        draw_text(&format!("Explorers {:>2}   city pool {}", b.explorers, city.explorers), rx, y + 19.0, 16.0, TEXT);
        if planning && self.button(Rect::new(bx, y + 2.0, 44.0, 24.0), "-1") && b.explorers > 0 {
            if let Some(bm) = self.w.bat_mut(id) {
                bm.explorers -= 1;
            }
            self.w.cities[c].explorers += 1;
        }
        if planning && self.button(Rect::new(bx + 48.0, y + 2.0, 44.0, 24.0), "+1") && self.w.embed_from_city(id, 1) == 0 {
            self.note("No explorer in the city pool: recruit one (needs a Tavern).", true);
        }
        y += 32.0;
        if planning && self.button(Rect::new(rx, y, rw, 28.0), "Fill from depot (standard 24:3:3 mix)") {
            let before = self.w.bat(id).map(|b| b.slots_used()).unwrap_or(0);
            self.w.spawn_battalions(c);
            let after = self.w.bat(id).map(|b| b.slots_used()).unwrap_or(0);
            self.note(if after > before { format!("Filled: {} slots added.", after - before) } else { "Nothing to add (depot empty or battalion full).".into() }, after <= before);
        }
        y += 36.0;
        // stance / retreat
        let half = (rw - 8.0) / 2.0;
        let st = match b.order.stance {
            Stance::Engage => "Stance: Engage",
            Stance::Hold => "Stance: Hold",
            Stance::Avoid => "Stance: Avoid",
            Stance::Ignore => "Stance: Ignore",
        };
        if planning && self.button(Rect::new(rx, y, half, 28.0), st) {
            let mut o = b.order.clone();
            o.stance = match o.stance {
                Stance::Engage => Stance::Hold,
                Stance::Hold => Stance::Avoid,
                Stance::Avoid => Stance::Ignore,
                Stance::Ignore => Stance::Engage,
            };
            let _ = self.w.set_order(id, o);
        }
        let rt = match b.order.retreat {
            RetreatAt::Never => "Retreat: Never",
            RetreatAt::Heavy => "Retreat: Heavy",
            RetreatAt::Moderate => "Retreat: Moderate",
            RetreatAt::Light => "Retreat: Light",
        };
        if planning && self.button(Rect::new(rx + half + 8.0, y, half, 28.0), rt) {
            let mut o = b.order.clone();
            o.retreat = match o.retreat {
                RetreatAt::Never => RetreatAt::Heavy,
                RetreatAt::Heavy => RetreatAt::Moderate,
                RetreatAt::Moderate => RetreatAt::Light,
                RetreatAt::Light => RetreatAt::Never,
            };
            let _ = self.w.set_order(id, o);
        }
        y += 46.0;
        // move out
        draw_text("Move out of the city", rx, y, 17.0, art::GOLD_BRAID);
        y += 10.0;
        if planning && self.button(Rect::new(rx, y, rw, 34.0), "March out: pick a tile or enemy city on the map") {
            self.select(Sel::Bat(id));
            self.note(format!("{} selected: click a tile to march, or an enemy city to attack (executes at End Turn).", b.name), false);
            self.army = None;
            self.click = None;
            return;
        }
        y += 40.0;
        let has_enemy_city = self.w.cities.iter().any(|c| c.side != PLAYER);
        let atk_rect = Rect::new(rx, y, rw, 34.0);
        if planning {
            if has_enemy_city {
                if self.button(atk_rect, "Attack the nearest enemy city") {
                    self.attack_nearest(id);
                    self.select(Sel::Bat(id));
                    self.army = None;
                    self.click = None;
                    return;
                }
            } else {
                draw_rectangle(atk_rect.x, atk_rect.y, atk_rect.w, atk_rect.h, Color::new(0.12, 0.11, 0.09, 0.75));
                draw_rectangle_lines(atk_rect.x, atk_rect.y, atk_rect.w, atk_rect.h, 1.5, Color::new(0.35, 0.30, 0.22, 0.6));
                let lbl = "Attack nearest enemy city (none founded yet)";
                let tw = measure_text(lbl, None, 17, 1.0).width;
                draw_text(lbl, atk_rect.x + (atk_rect.w - tw) / 2.0, atk_rect.y + 22.0, 17.0, DIM);
                if atk_rect.contains(mouse) {
                    self.tooltip = Some((mouse, "No enemy city founded yet.".into()));
                }
                if self.take(atk_rect) {
                    self.note("No enemy city founded yet.", true);
                }
            }
        }
        y += 42.0;
        if b.slots_used() == 0 {
            draw_text("! The battalion has only its general: assign soldiers first.", rx, y + 10.0, 15.0, BAD);
        }
        self.army = Some((c, sel));
        self.click = None; // modal
    }
}
