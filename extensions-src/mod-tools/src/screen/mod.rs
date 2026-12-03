//! GUI エディタ（Android Studio の Layout Editor にならう）。`*.screen.json` をエディタのタブで開く。
//!
//! ```text
//! ┌ [デザイン|分割|コード]  − 3× +  格子  [プレビュー]  ↶ ↷  [テキストで開く]  [コードを作る] ┐
//! ├ 部品・部品の木 ┬───────── キャンバス ─────────┬ 属性 ┤
//! ```
//! - 部品を押してからキャンバスを押すと置く。ドラッグで動かす・取っ手で大きさを変える・何もない所から範囲で選ぶ。
//!   動かすと、ほかの部品の端や真ん中、画面の真ん中にそろう（合わせ線が出る）。
//! - キー: Delete・矢印（Shift で 9 画素）・Ctrl+Z / Ctrl+Shift+Z・Ctrl+C / V / X / D・Ctrl+A・Esc。
//! - プレビュー: スロットにダミーのアイテムを置く・取る・半分（右クリック）、ボタンを押す、文字を打つ、進み具合が動く。

pub mod codegen;
mod draw;
pub mod model;

use std::collections::{BTreeMap, HashMap};

use nucleus_extension_api::{
    host,
    ui::{
        ButtonVariant, CanvasEvent, El, FieldKind, PointerKind, Size, Tone, UiEvent, button, canvas, canvas_input,
        canvas_options, choice, field, form_field, h_stack, input, list_item, pane, section, text, v_stack,
    },
};

use self::{
    draw::{Xf, handles, inventory_slots},
    model::{Direction, Kind, Screen, SlotRole, Widget},
};

const CANVAS: &str = "canvas";
const CODE: &str = "code";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Design,
    Split,
    Code,
}

#[derive(Clone, Debug)]
enum Drag {
    /// 動かす: 押した所（GUI）と、動かす前の位置。
    Move {
        start: (f32, f32),
        before: Screen,
        origins: Vec<(String, i32, i32)>,
    },
    Resize {
        id: String,
        handle: u8,
        start: (f32, f32),
        before: Screen,
        rect: (i32, i32, u32, u32),
    },
    /// 範囲で選ぶ（キャンバスの px）。
    Marquee { start: (f32, f32) },
}

pub struct Editor {
    pub path: String,
    pub screen: Result<Screen, String>,
    /// 保存してある中身（変わったかを見る）。
    saved: String,
    dirty: bool,
    undo: Vec<Screen>,
    redo: Vec<Screen>,
    /// 直前に属性を書き換えた欄（続けて打つ間は元に戻すを 1 つにまとめる）。
    last_edit: Option<String>,
    pub selected: Vec<String>,
    pub mode: Mode,
    pub preview: bool,
    pub grid: bool,
    /// GUI の倍率（整数）。None なら画面に合わせる。
    zoom: Option<f32>,
    canvas: (f32, f32),
    code_canvas: (f32, f32),
    pub code_scroll: f32,
    /// コードの表示を最後に合わせた選択（選択が変わったら、その行が見えるまで送る）。
    code_shown: Option<(Vec<String>, Mode)>,
    drag: Option<Drag>,
    pub placing: Option<Kind>,
    pub mouse: Option<(f32, f32)>,
    pub hover_id: Option<String>,
    pub guides: Vec<(bool, f32)>,
    pub marquee: Option<((f32, f32), (f32, f32))>,
    /// 属性の入力欄を書き換えるとき増やす。
    rev: u32,
    /// テクスチャを読み直すとき増やす。
    pub texture_version: u64,
    // プレビュー
    pub items: BTreeMap<u32, (String, u32)>,
    pub carried: Option<(String, u32)>,
    pub hover_slot: Option<(i32, i32)>,
    pub tooltip: Option<String>,
    /// プレビューでカーソルの下にあるスロット（右の欄に出す）。
    hover_info: Option<String>,
    pub pressed: Option<String>,
    pub focus: Option<String>,
    pub typed: HashMap<String, String>,
    /// 置くダミーのアイテム。
    dummy: String,
    tick: u32,
    message: Option<String>,
}

fn load(path: &str) -> (Result<Screen, String>, String) {
    match host::read_file(path) {
        Ok(text) => (Screen::parse(&text), text),
        Err(e) => (Err(e), String::new()),
    }
}

impl Editor {
    pub fn open(path: &str) -> Editor {
        let (screen, saved) = load(path);
        Editor {
            path: path.to_string(),
            screen,
            saved,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            selected: Vec::new(),
            mode: Mode::Design,
            preview: false,
            grid: true,
            zoom: None,
            canvas: (0.0, 0.0),
            code_canvas: (0.0, 0.0),
            code_scroll: 0.0,
            code_shown: None,
            drag: None,
            placing: None,
            mouse: None,
            hover_id: None,
            guides: Vec::new(),
            marquee: None,
            rev: 0,
            texture_version: 1,
            items: BTreeMap::new(),
            carried: None,
            hover_slot: None,
            tooltip: None,
            hover_info: None,
            pressed: None,
            focus: None,
            typed: HashMap::new(),
            dummy: "stone".into(),
            tick: 0,
            message: None,
        }
    }

    fn title(&self) -> String {
        self.path.rsplit('/').next().unwrap_or(&self.path).to_string()
    }

    /// 中身が変わった: 未保存の印を合わせる。
    fn changed(&mut self) {
        let Ok(s) = &self.screen else { return };
        let dirty = s.to_json() != self.saved;
        if dirty != self.dirty {
            self.dirty = dirty;
            host::set_tab("screen", &self.path, &self.title(), dirty);
        }
    }

    fn checkpoint(&mut self) {
        if let Ok(s) = &self.screen {
            self.undo.push(s.clone());
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last_edit = None;
    }

    fn undo(&mut self) {
        if let (Some(prev), Ok(cur)) = (self.undo.pop(), &self.screen) {
            self.redo.push(cur.clone());
            self.screen = Ok(prev);
            self.after_history();
        }
    }

    fn redo(&mut self) {
        if let (Some(next), Ok(cur)) = (self.redo.pop(), &self.screen) {
            self.undo.push(cur.clone());
            self.screen = Ok(next);
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        if let Ok(s) = &self.screen {
            self.selected.retain(|id| s.find(id).is_some());
        }
        self.last_edit = None;
        self.rev = self.rev.wrapping_add(1);
        self.changed();
    }

    pub fn save(&mut self) {
        let Ok(s) = &self.screen else { return };
        let json = s.to_json();
        match host::write_file(&self.path, &json) {
            Ok(()) => {
                self.saved = json;
                self.changed();
            }
            Err(e) => host::notify(host::NotificationLevel::Error, &e),
        }
    }

    /// 外でファイルが書き換えられた（テキストのエディタで保存した）。
    pub fn reload_from_disk(&mut self) {
        let (screen, saved) = load(&self.path);
        if saved == self.saved {
            return;
        }
        if self.dirty {
            self.message = Some("The file changed on disk. Save to keep your edits, or undo them to reload.".into());
            return;
        }
        if self.screen.is_ok() {
            self.checkpoint();
        }
        self.screen = screen;
        self.saved = saved;
        self.rev = self.rev.wrapping_add(1);
        self.texture_version += 1;
        self.changed();
    }

    fn xf(&self) -> Xf {
        let Ok(s) = &self.screen else {
            return Xf {
                ox: 0.0,
                oy: 0.0,
                z: 1.0,
            };
        };
        let z = self.zoom.unwrap_or_else(|| self.fit_zoom(s));
        let (cw, ch) = self.canvas;
        Xf {
            ox: ((cw - s.width as f32 * z) / 2.0).round(),
            oy: ((ch - s.height as f32 * z) / 2.0).round().max(24.0),
            z,
        }
    }

    fn fit_zoom(&self, s: &Screen) -> f32 {
        let (cw, ch) = self.canvas;
        let z = ((cw - 48.0) / s.width as f32)
            .min((ch - 56.0) / s.height as f32)
            .floor();
        z.clamp(1.0, 8.0)
    }

    fn current_zoom(&self) -> f32 {
        self.xf().z
    }

    /// 選んだ部品が変わったら（コードの表示を開いたときも）、コードの表示をその行が見えるところまで送る。
    /// 見えていれば動かさない（VS Code のアウトラインから飛ぶのと同じく、動きは最小に）。
    fn reveal_code(&mut self) {
        let now = (self.selected.clone(), self.mode);
        if self.mode == Mode::Design || self.code_shown.as_ref() == Some(&now) {
            return;
        }
        self.code_shown = Some(now);
        let (Some(first), Ok(s)) = (self.selected.first(), &self.screen) else {
            return;
        };
        let Some((_, a, b)) = draw::widget_lines(&s.to_json())
            .into_iter()
            .find(|(id, _, _)| id == first)
        else {
            return;
        };
        self.code_scroll = reveal_offset(self.code_scroll, self.code_canvas.1, a, b);
    }

    fn zoom_by(&mut self, step: f32) {
        let z = (self.current_zoom() + step).clamp(1.0, 8.0);
        self.zoom = Some(z);
    }

    fn select_only(&mut self, id: &str) {
        self.selected = vec![id.to_string()];
        self.rev = self.rev.wrapping_add(1);
        self.last_edit = None;
    }

    fn clear_selection(&mut self) {
        if !self.selected.is_empty() {
            self.selected.clear();
            self.rev = self.rev.wrapping_add(1);
        }
    }

    fn add(&mut self, kind: Kind, x: i32, y: i32) {
        self.checkpoint();
        let Ok(s) = &mut self.screen else { return };
        let id = s.fresh_id(kind);
        let mut w = Widget::new(kind, id.clone(), x, y);
        if kind == Kind::Slot {
            w.slot = Some(s.next_slot());
        }
        s.widgets.push(w);
        self.select_only(&id);
        self.changed();
    }

    fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.checkpoint();
        if let Ok(s) = &mut self.screen {
            s.widgets.retain(|w| !self.selected.contains(&w.id));
        }
        self.clear_selection();
        self.changed();
    }

    fn copy(&self) -> Vec<Widget> {
        let Ok(s) = &self.screen else { return Vec::new() };
        s.widgets
            .iter()
            .filter(|w| self.selected.contains(&w.id))
            .cloned()
            .collect()
    }

    fn paste(&mut self, widgets: &[Widget], offset: i32) {
        if widgets.is_empty() {
            return;
        }
        self.checkpoint();
        let Ok(s) = &mut self.screen else { return };
        let mut ids = Vec::new();
        for w in widgets {
            let mut w = w.clone();
            w.id = if s.find(&w.id).is_some() {
                s.fresh_id(w.kind)
            } else {
                w.id
            };
            w.x += offset;
            w.y += offset;
            if w.kind == Kind::Slot {
                w.slot = Some(s.next_slot());
            }
            ids.push(w.id.clone());
            s.widgets.push(w);
        }
        self.selected = ids;
        self.rev = self.rev.wrapping_add(1);
        self.changed();
    }

    fn nudge(&mut self, dx: i32, dy: i32) {
        if self.selected.is_empty() {
            return;
        }
        if self.last_edit.as_deref() != Some("$nudge") {
            self.checkpoint();
            self.last_edit = Some("$nudge".into());
        }
        if let Ok(s) = &mut self.screen {
            for w in s.widgets.iter_mut().filter(|w| self.selected.contains(&w.id)) {
                w.x += dx;
                w.y += dy;
            }
        }
        self.rev = self.rev.wrapping_add(1);
        self.changed();
    }

    /// 重なりの順（前へ・後ろへ）。
    fn reorder(&mut self, id: &str, by: i32) {
        let Ok(s) = &self.screen else { return };
        let Some(i) = s.widgets.iter().position(|w| w.id == id) else {
            return;
        };
        let j = i as i32 + by;
        if j < 0 || j as usize >= s.widgets.len() {
            return;
        }
        self.checkpoint();
        if let Ok(s) = &mut self.screen {
            s.widgets.swap(i, j as usize);
        }
        self.changed();
    }

    /// そろえる・等間隔に並べる。
    fn align(&mut self, how: &str) {
        let Ok(s) = &self.screen else { return };
        let sel: Vec<(String, i32, i32, i32, i32)> = s
            .widgets
            .iter()
            .filter(|w| self.selected.contains(&w.id))
            .map(|w| {
                let (x, y, ww, hh) = w.rect();
                (w.id.clone(), x, y, ww as i32, hh as i32)
            })
            .collect();
        if sel.len() < 2 && !how.starts_with("center-screen") {
            return;
        }
        let left = sel.iter().map(|w| w.1).min().unwrap_or(0);
        let top = sel.iter().map(|w| w.2).min().unwrap_or(0);
        let right = sel.iter().map(|w| w.1 + w.3).max().unwrap_or(0);
        let bottom = sel.iter().map(|w| w.2 + w.4).max().unwrap_or(0);
        let (sw, sh) = (s.width as i32, s.height as i32);
        let mut moves: Vec<(String, i32, i32)> = Vec::new();
        match how {
            "left" => moves = sel.iter().map(|w| (w.0.clone(), left, w.2)).collect(),
            "right" => moves = sel.iter().map(|w| (w.0.clone(), right - w.3, w.2)).collect(),
            "top" => moves = sel.iter().map(|w| (w.0.clone(), w.1, top)).collect(),
            "bottom" => moves = sel.iter().map(|w| (w.0.clone(), w.1, bottom - w.4)).collect(),
            "center-h" => {
                moves = sel
                    .iter()
                    .map(|w| (w.0.clone(), (left + right - w.3) / 2, w.2))
                    .collect()
            }
            "center-v" => {
                moves = sel
                    .iter()
                    .map(|w| (w.0.clone(), w.1, (top + bottom - w.4) / 2))
                    .collect()
            }
            "center-screen" => {
                let dx = (sw - (right - left)) / 2 - left;
                moves = sel.iter().map(|w| (w.0.clone(), w.1 + dx, w.2)).collect();
            }
            "distribute-h" | "distribute-v" => {
                let horizontal = how == "distribute-h";
                let mut order = sel.clone();
                order.sort_by_key(|w| if horizontal { w.1 } else { w.2 });
                let total: i32 = order.iter().map(|w| if horizontal { w.3 } else { w.4 }).sum();
                let span = if horizontal { right - left } else { bottom - top };
                let gap = (span - total) as f32 / (order.len() as f32 - 1.0);
                let mut at = if horizontal { left } else { top } as f32;
                for w in order {
                    if horizontal {
                        moves.push((w.0.clone(), at.round() as i32, w.2));
                        at += w.3 as f32 + gap;
                    } else {
                        moves.push((w.0.clone(), w.1, at.round() as i32));
                        at += w.4 as f32 + gap;
                    }
                }
            }
            _ => {}
        }
        let _ = sh;
        self.checkpoint();
        if let Ok(s) = &mut self.screen {
            for (id, x, y) in moves {
                if let Some(w) = s.find_mut(&id) {
                    w.x = x;
                    w.y = y;
                }
            }
        }
        self.rev = self.rev.wrapping_add(1);
        self.changed();
    }

    /// 属性の欄が変わった。
    fn set_property(&mut self, name: &str, v: &str) {
        let key = format!("{}:{name}", self.selected.join(","));
        if self.last_edit.as_deref() != Some(key.as_str()) {
            self.checkpoint();
            self.last_edit = Some(key);
        }
        let Ok(s) = &mut self.screen else { return };
        let num = |v: &str| v.trim().parse::<i64>().ok();
        let opt = |v: &str| {
            let t = v.trim();
            (!t.is_empty()).then(|| t.to_string())
        };
        if self.selected.is_empty() {
            match name {
                "name" => {
                    if !v.trim().is_empty() {
                        s.name = v.trim().to_string()
                    }
                }
                "width" => {
                    if let Some(n) = num(v).filter(|n| (16..=512).contains(n)) {
                        s.width = n as u32
                    }
                }
                "height" => {
                    if let Some(n) = num(v).filter(|n| (16..=512).contains(n)) {
                        s.height = n as u32
                    }
                }
                "title" => s.title = opt(v),
                "background" => {
                    s.background = opt(v);
                    self.texture_version += 1;
                }
                _ => {}
            }
            self.changed();
            return;
        }
        if self.selected.len() != 1 {
            return;
        }
        let id = self.selected[0].clone();
        if name == "id" {
            let new = v.trim();
            if new.is_empty() || new == id || s.find(new).is_some() {
                return;
            }
            if let Some(w) = s.find_mut(&id) {
                w.id = new.to_string();
            }
            self.selected = vec![new.to_string()];
            // 選びなおしで欄を作り直さないように、rev は変えない。
            self.last_edit = Some(format!("{new}:id"));
            self.changed();
            return;
        }
        let Some(w) = s.find_mut(&id) else { return };
        match name {
            "x" => {
                if let Some(n) = num(v) {
                    w.x = n as i32
                }
            }
            "y" => {
                if let Some(n) = num(v) {
                    w.y = n as i32
                }
            }
            "width" => {
                if let Some(n) = num(v).filter(|n| (1..=512).contains(n)) {
                    w.width = n as u32
                }
            }
            "height" => {
                if let Some(n) = num(v).filter(|n| (1..=512).contains(n)) {
                    w.height = n as u32
                }
            }
            "text" => w.text = opt(v),
            "color" => w.color = opt(v),
            "texture" => {
                w.texture = opt(v);
                self.texture_version += 1;
            }
            "u" => w.u = num(v).unwrap_or(0).max(0) as u32,
            "v" => w.v = num(v).unwrap_or(0).max(0) as u32,
            "slot" => w.slot = num(v).filter(|n| *n >= 0).map(|n| n as u32),
            "role" => {
                w.role = if v == "result" {
                    SlotRole::Result
                } else {
                    SlotRole::Normal
                }
            }
            "data" => w.data = num(v).filter(|n| *n >= 0).map(|n| n as u32),
            "max_data" => w.max_data = num(v).filter(|n| *n >= 0).map(|n| n as u32),
            "direction" => {
                w.direction = Direction::ALL.into_iter().find(|d| d.key() == v).unwrap_or_default();
            }
            "max_length" => w.max_length = num(v).filter(|n| *n > 0).map(|n| n as u32),
            _ => {}
        }
        self.changed();
    }

    /// 合わせ線にそろえる。動かしている範囲の左・真ん中・右（上・真ん中・下）を、ほかの部品と画面にそろえる。
    fn snap(&mut self, s: &Screen, moving: &[String], bbox: (i32, i32, i32, i32)) -> (i32, i32) {
        let z = self.current_zoom();
        let reach = (6.0 / z).max(1.0) as i32;
        let (x, y, w, h) = bbox;
        let mut xs: Vec<i32> = vec![0, s.width as i32 / 2, s.width as i32];
        let mut ys: Vec<i32> = vec![0, s.height as i32 / 2, s.height as i32];
        for o in s.widgets.iter().filter(|o| !moving.contains(&o.id)) {
            let (ox, oy, ow, oh) = o.rect();
            xs.extend([ox, ox + ow as i32 / 2, ox + ow as i32]);
            ys.extend([oy, oy + oh as i32 / 2, oy + oh as i32]);
        }
        self.guides.clear();
        let best = |cands: &[i32], edges: [i32; 3]| -> Option<(i32, i32)> {
            let mut b: Option<(i32, i32)> = None;
            for &c in cands {
                for e in edges {
                    let d = c - e;
                    if d.abs() <= reach && b.is_none_or(|(bd, _)| d.abs() < bd.abs()) {
                        b = Some((d, c));
                    }
                }
            }
            b
        };
        let mut dx = 0;
        let mut dy = 0;
        if let Some((d, line)) = best(&xs, [x, x + w / 2, x + w]) {
            dx = d;
            self.guides.push((true, line as f32));
        }
        if let Some((d, line)) = best(&ys, [y, y + h / 2, y + h]) {
            dy = d;
            self.guides.push((false, line as f32));
        }
        (dx, dy)
    }

    fn pointer_design(&mut self, kind: PointerKind, px: f32, py: f32) {
        let t = self.xf();
        let (gx, gy) = t.gui_at(px, py);
        let Ok(s) = &self.screen else { return };
        match kind {
            PointerKind::Down => {
                self.mouse = Some((px, py));
                if let Some(k) = self.placing.take() {
                    let (w, h) = k.default_size();
                    let x = (gx.floor() as i32).clamp(0, s.width as i32 - w as i32);
                    let y = (gy.floor() as i32).clamp(0, s.height as i32 - h as i32);
                    self.add(k, x, y);
                    return;
                }
                // 選んでいるものの取っ手。
                if self.selected.len() == 1
                    && let Some(w) = s.find(&self.selected[0])
                    && w.kind.resizable()
                {
                    let r = 6.0 / t.z;
                    if let Some((h, _, _)) = handles(w, t.z)
                        .into_iter()
                        .find(|(_, hx, hy)| (gx - hx).abs() <= r && (gy - hy).abs() <= r)
                    {
                        self.drag = Some(Drag::Resize {
                            id: w.id.clone(),
                            handle: h,
                            start: (gx, gy),
                            before: s.clone(),
                            rect: w.rect(),
                        });
                        return;
                    }
                }
                if let Some(w) = s.hit(gx, gy) {
                    let id = w.id.clone();
                    if !self.selected.contains(&id) {
                        self.select_only(&id);
                    }
                    let Ok(s) = &self.screen else { return };
                    let origins = s
                        .widgets
                        .iter()
                        .filter(|w| self.selected.contains(&w.id))
                        .map(|w| (w.id.clone(), w.x, w.y))
                        .collect();
                    self.drag = Some(Drag::Move {
                        start: (gx, gy),
                        before: s.clone(),
                        origins,
                    });
                } else {
                    self.clear_selection();
                    self.drag = Some(Drag::Marquee { start: (px, py) });
                    self.marquee = Some(((px, py), (px, py)));
                }
            }
            PointerKind::Drag => {
                self.mouse = Some((px, py));
                match self.drag.clone() {
                    Some(Drag::Move { start, origins, .. }) => {
                        let (mut dx, mut dy) = ((gx - start.0).round() as i32, (gy - start.1).round() as i32);
                        let s = s.clone();
                        let ids: Vec<String> = origins.iter().map(|o| o.0.clone()).collect();
                        // 動かしたあとの範囲で、合わせ線を探す。
                        let rects: Vec<(i32, i32, u32, u32)> = origins
                            .iter()
                            .filter_map(|(id, x, y)| s.find(id).map(|w| (x + dx, y + dy, w.size().0, w.size().1)))
                            .collect();
                        if let Some(bbox) = bounds(&rects) {
                            let (sx, sy) = self.snap(&s, &ids, bbox);
                            dx += sx;
                            dy += sy;
                        }
                        if let Ok(s) = &mut self.screen {
                            for (id, x, y) in &origins {
                                if let Some(w) = s.find_mut(id) {
                                    w.x = x + dx;
                                    w.y = y + dy;
                                }
                            }
                        }
                    }
                    Some(Drag::Resize {
                        id,
                        handle,
                        start,
                        rect,
                        ..
                    }) => {
                        let (dx, dy) = ((gx - start.0).round() as i32, (gy - start.1).round() as i32);
                        let (mut x, mut y, w, h) = (rect.0, rect.1, rect.2 as i32, rect.3 as i32);
                        let (mut r, mut b) = (x + w, y + h);
                        if matches!(handle, 0 | 6 | 7) {
                            x = (x + dx).min(r - 1);
                        }
                        if matches!(handle, 2..=4) {
                            r = (r + dx).max(x + 1);
                        }
                        if matches!(handle, 0..=2) {
                            y = (y + dy).min(b - 1);
                        }
                        if matches!(handle, 4..=6) {
                            b = (b + dy).max(y + 1);
                        }
                        if let Ok(s) = &mut self.screen
                            && let Some(wd) = s.find_mut(&id)
                        {
                            wd.x = x;
                            wd.y = y;
                            wd.width = (r - x) as u32;
                            wd.height = (b - y) as u32;
                        }
                    }
                    Some(Drag::Marquee { start }) => self.marquee = Some((start, (px, py))),
                    _ => {}
                }
                self.rev = self.rev.wrapping_add(1);
            }
            PointerKind::Up => {
                self.guides.clear();
                match self.drag.take() {
                    Some(Drag::Move { before, .. }) | Some(Drag::Resize { before, .. }) => {
                        if self.screen.as_ref().ok() != Some(&before) {
                            self.undo.push(before);
                            self.redo.clear();
                            self.last_edit = None;
                            self.changed();
                        }
                    }
                    Some(Drag::Marquee { start }) => {
                        let (a, b) = (t.gui_at(start.0, start.1), (gx, gy));
                        let (x0, y0, x1, y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
                        if let Ok(s) = &self.screen {
                            self.selected = s
                                .widgets
                                .iter()
                                .filter(|w| {
                                    let (x, y, ww, hh) = w.rect();
                                    (x as f32) < x1
                                        && (x + ww as i32) as f32 > x0
                                        && (y as f32) < y1
                                        && (y + hh as i32) as f32 > y0
                                })
                                .map(|w| w.id.clone())
                                .collect();
                        }
                        self.marquee = None;
                        self.rev = self.rev.wrapping_add(1);
                    }
                    _ => {}
                }
            }
        }
    }

    /// プレビューのスロット（スロットの番号か、持ち物の何番目か）。
    fn preview_slot_at(&self, gx: f32, gy: f32) -> Option<(Option<u32>, (i32, i32))> {
        let Ok(s) = &self.screen else { return None };
        for w in s.widgets.iter().rev() {
            match w.kind {
                Kind::Slot if w.contains(gx, gy) => return Some((w.slot, (w.x, w.y))),
                Kind::PlayerInventory if w.contains(gx, gy) => {
                    for (sx, sy) in inventory_slots(w) {
                        if gx >= sx as f32 && gy >= sy as f32 && gx < sx as f32 + 18.0 && gy < sy as f32 + 18.0 {
                            return Some((None, (sx, sy)));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn pointer_preview(&mut self, kind: PointerKind, px: f32, py: f32) {
        let t = self.xf();
        let (gx, gy) = t.gui_at(px, py);
        self.mouse = Some((px, py));
        let Ok(s) = &self.screen else { return };
        match kind {
            PointerKind::Down => {
                let hit = s.hit(gx, gy).map(|w| (w.kind, w.id.clone()));
                match hit {
                    Some((Kind::Button, id)) => self.pressed = Some(id),
                    Some((Kind::TextField, id)) => self.focus = Some(id),
                    _ => self.focus = None,
                }
                if let Some((Some(n), _)) = self.preview_slot_at(gx, gy) {
                    self.click_slot(n, false);
                }
            }
            PointerKind::Up => {
                if let Some(id) = self.pressed.take()
                    && s.hit(gx, gy).is_some_and(|w| w.id == id)
                {
                    self.message = Some(format!("Button `{id}` pressed — your code gets this id."));
                }
            }
            PointerKind::Drag => {}
        }
    }

    /// プレビューでスロットを押した（右クリックなら半分）。
    fn click_slot(&mut self, n: u32, half: bool) {
        let result = self
            .screen
            .as_ref()
            .ok()
            .and_then(|s| {
                s.slots()
                    .into_iter()
                    .find(|w| w.slot == Some(n))
                    .map(|w| w.role == SlotRole::Result)
            })
            .unwrap_or(false);
        let here = self.items.get(&n).cloned();
        match (self.carried.take(), here) {
            (None, Some((id, c))) => {
                let take = if half { c.div_ceil(2) } else { c };
                if c > take {
                    self.items.insert(n, (id.clone(), c - take));
                } else {
                    self.items.remove(&n);
                }
                self.carried = Some((id, take));
            }
            (Some(held), _) if result => {
                // 結果のスロットには置けない。
                self.carried = Some(held);
                self.message = Some(format!("Slot {n} is a result slot: players only take from it."));
            }
            (Some((id, c)), None) => {
                let put = if half { 1 } else { c };
                self.items.insert(n, (id.clone(), put));
                if c > put {
                    self.carried = Some((id, c - put));
                }
            }
            (Some((id, c)), Some((hid, hc))) if id == hid => {
                let put = if half { 1 } else { c }.min(64 - hc.min(64));
                self.items.insert(n, (id.clone(), hc + put));
                if c > put {
                    self.carried = Some((id, c - put));
                }
            }
            (Some(held), Some(other)) => {
                self.items.insert(n, held);
                self.carried = Some(other);
            }
            (None, None) => {}
        }
    }

    fn hover_preview(&mut self, px: f32, py: f32) {
        let t = self.xf();
        let (gx, gy) = t.gui_at(px, py);
        self.mouse = Some((px, py));
        self.hover_slot = None;
        self.hover_info = None;
        self.tooltip = None;
        let Ok(s) = &self.screen else { return };
        self.hover_id = s.hit(gx, gy).map(|w| w.id.clone());
        if let Some((n, pos)) = self.preview_slot_at(gx, gy) {
            self.hover_slot = Some(pos);
            // Minecraft と同じく、札はアイテムの上だけ（持っている間は出さない）。スロットの番号は右の欄に。
            self.hover_info = Some(match n {
                Some(n) => format!("Slot #{n}"),
                None => "Player inventory".into(),
            });
            if self.carried.is_none()
                && let Some((id, c)) = n.and_then(|n| self.items.get(&n))
            {
                let name = draw::DUMMY.iter().find(|d| d.0 == id).map_or(id.as_str(), |d| d.1);
                self.tooltip = Some(format!("{name} ×{c}"));
            }
        }
    }

    fn key(&mut self, key: &str, ctrl: bool, shift: bool) {
        if self.preview {
            if let Some(f) = self.focus.clone() {
                let max = self
                    .screen
                    .as_ref()
                    .ok()
                    .and_then(|s| s.find(&f))
                    .and_then(|w| w.max_length)
                    .unwrap_or(32) as usize;
                let t = self.typed.entry(f).or_default();
                match key {
                    "backspace" => {
                        t.pop();
                    }
                    "escape" | "enter" => self.focus = None,
                    "space" if t.chars().count() < max => t.push(' '),
                    k if k.chars().count() == 1 && !ctrl && t.chars().count() < max => {
                        let c = k.chars().next().unwrap_or(' ');
                        t.push(if shift { c.to_ascii_uppercase() } else { c });
                    }
                    _ => {}
                }
            } else if key == "escape" {
                self.preview = false;
            }
            return;
        }
        let step = if shift { 9 } else { 1 };
        match (key, ctrl) {
            ("delete" | "backspace", _) => self.delete_selected(),
            ("left", false) => self.nudge(-step, 0),
            ("right", false) => self.nudge(step, 0),
            ("up", false) => self.nudge(0, -step),
            ("down", false) => self.nudge(0, step),
            ("z", true) if shift => self.redo(),
            ("z", true) => self.undo(),
            ("y", true) => self.redo(),
            ("a", true) => {
                if let Ok(s) = &self.screen {
                    self.selected = s.widgets.iter().map(|w| w.id.clone()).collect();
                    self.rev = self.rev.wrapping_add(1);
                }
            }
            ("c", true) => crate::with_clipboard(|c| *c = self.copy()),
            ("x", true) => {
                crate::with_clipboard(|c| *c = self.copy());
                self.delete_selected();
            }
            ("v", true) => {
                let items = crate::with_clipboard(|c| c.clone());
                self.paste(&items, 9);
            }
            ("d", true) => {
                let items = self.copy();
                self.paste(&items, 9);
            }
            ("escape", _) => {
                self.placing = None;
                self.clear_selection();
            }
            _ => {}
        }
    }

    /// 「コードを作る」。
    fn generate(&mut self) {
        let Ok(s) = self.screen.clone() else { return };
        let Some(p) = crate::project::detect() else {
            self.message = Some("Open the mod's folder (with its manifest) to generate code.".into());
            return;
        };
        let problems = s.problems();
        if !problems.is_empty() {
            self.message = Some(format!("Fix the layout first: {}", problems[0]));
            return;
        }
        let mut written = Vec::new();
        let mut write = |path: String, text: String| match host::write_file(&path, &text) {
            Ok(()) => written.push(path),
            Err(e) => host::notify(host::NotificationLevel::Error, &e),
        };
        use crate::project::Platform;
        match (p.platform, p.native) {
            (Platform::Horizon, native) => {
                let o = codegen::horizon_menu(&s, &p.id);
                write(o.path, o.text);
                if native {
                    let api = host::read_file("horizon-mixin.toml")
                        .ok()
                        .and_then(|t| t.parse::<toml::Table>().ok())
                        .and_then(|t| t.get("api")?.get("path")?.as_str().map(str::to_string))
                        .unwrap_or_else(|| ".".into());
                    let base = if api == "." { String::new() } else { format!("{api}/") };
                    write(
                        format!("{base}src/screens/{}.rs", s.name),
                        codegen::layout_consts(&s, &self.path),
                    );
                }
            }
            (Platform::Sunrise, true) => {
                write(
                    format!("src/screens/{}.rs", s.name),
                    codegen::sunrise_screen(&s, &self.path),
                );
            }
            (Platform::Sunrise, false) => {
                self.message =
                    Some("Screens run code: make a code mod (cargo sunrise-mod new --template native).".into());
                return;
            }
        }
        if !written.is_empty() {
            let rust = written.iter().any(|w| w.ends_with(".rs"));
            self.message = Some(format!(
                "Wrote {}.{}",
                written.join(", "),
                if rust {
                    format!(" Add `mod screens {{ pub mod {}; }}` to your crate root.", s.name)
                } else {
                    String::new()
                }
            ));
            if let Some(first) = written.iter().find(|w| w.ends_with(".rs")).or(written.first()) {
                let _ = host::open_file(first, None);
            }
        }
    }

    /// ステータスバーの項目（タブが前にあるとき）。
    pub fn status_items(&self) -> Vec<host::StatusItem> {
        let Ok(s) = &self.screen else {
            return Vec::new();
        };
        let mut items = vec![host::StatusItem {
            key: "screen-size".into(),
            text: format!("{} × {}  ·  {}×", s.width, s.height, self.current_zoom()),
            tooltip: Some("Layout size and GUI scale (click to fit)".into()),
            icon: Some("layout-template".into()),
        }];
        if let [id] = self.selected.as_slice()
            && let Some(w) = s.find(id)
        {
            let (x, y, ww, hh) = w.rect();
            items.push(host::StatusItem {
                key: "screen-selection".into(),
                text: format!("{id}  {x}, {y}  {ww}×{hh}"),
                tooltip: None,
                icon: Some(w.kind.icon().into()),
            });
        }
        if let Some((mx, my)) = self.mouse {
            let (gx, gy) = self.xf().gui_at(mx, my);
            if gx >= 0.0 && gy >= 0.0 && gx < s.width as f32 && gy < s.height as f32 {
                items.push(host::StatusItem {
                    key: "screen-mouse".into(),
                    text: format!("{}, {}", gx.floor(), gy.floor()),
                    tooltip: None,
                    icon: Some("crosshair".into()),
                });
            }
        }
        let problems = s.problems().len();
        if problems > 0 {
            items.push(host::StatusItem {
                key: "screen-problems".into(),
                text: format!("{problems} layout problem{}", if problems == 1 { "" } else { "s" }),
                tooltip: s.problems().first().cloned(),
                icon: Some("triangle-alert".into()),
            });
        }
        items
    }

    /// ステータスバーの大きさを押した: 画面に合わせる。
    pub fn fit(&mut self) {
        self.zoom = None;
    }
}

/// 行 `a..=b` が見えるようにした送りの量（行の高さ 18、上下に 1 行の余白）。見えていればそのまま。
fn reveal_offset(scroll: f32, height: f32, a: usize, b: usize) -> f32 {
    const LH: f32 = 18.0;
    let top = (a as f32 - 1.0).max(0.0) * LH;
    let bottom = (b as f32 + 2.0) * LH + 6.0;
    if height <= 0.0 {
        return scroll;
    }
    if top < scroll {
        top
    } else if bottom > scroll + height {
        // 下が見えるまで。部品が表示より高ければ、上の端を優先する。
        (bottom - height).min(top)
    } else {
        scroll
    }
}

fn bounds(rects: &[(i32, i32, u32, u32)]) -> Option<(i32, i32, i32, i32)> {
    let x0 = rects.iter().map(|r| r.0).min()?;
    let y0 = rects.iter().map(|r| r.1).min()?;
    let x1 = rects.iter().map(|r| r.0 + r.2 as i32).max()?;
    let y1 = rects.iter().map(|r| r.1 + r.3 as i32).max()?;
    Some((x0, y0, x1 - x0, y1 - y0))
}

/// タブの中の操作。`view` は `screen@<path>`。
pub fn handle(ed: &mut Editor, view: &str, key: &str, event: UiEvent) {
    handle_event(ed, view, key, event);
    ed.reveal_code();
}

fn handle_event(ed: &mut Editor, view: &str, key: &str, event: UiEvent) {
    ed.message = ed
        .message
        .take()
        .filter(|_| matches!(event, UiEvent::Change(_)) && key == CANVAS);
    match (key, event) {
        ("$save", _) => ed.save(),
        ("$timer", _) => {
            if ed.preview {
                ed.tick = ed.tick.wrapping_add(1);
                host::set_timer(view, 50);
            }
        }
        ("mode-design", UiEvent::Click) => ed.mode = Mode::Design,
        ("mode-split", UiEvent::Click) => ed.mode = Mode::Split,
        ("mode-code", UiEvent::Click) => ed.mode = Mode::Code,
        ("zoom-in", UiEvent::Click) => ed.zoom_by(1.0),
        ("zoom-out", UiEvent::Click) => ed.zoom_by(-1.0),
        ("zoom-fit", UiEvent::Click) => ed.zoom = None,
        ("grid", UiEvent::Click) => ed.grid = !ed.grid,
        ("preview", UiEvent::Click) => {
            ed.preview = !ed.preview;
            ed.placing = None;
            ed.focus = None;
            if ed.preview {
                ed.mode = Mode::Design;
                host::set_timer(view, 50);
            }
        }
        ("undo", UiEvent::Click) => ed.undo(),
        ("redo", UiEvent::Click) => ed.redo(),
        ("as-text", UiEvent::Click) => {
            let line = ed
                .screen
                .as_ref()
                .ok()
                .zip(ed.selected.first())
                .and_then(|(s, id)| {
                    draw::widget_lines(&s.to_json())
                        .into_iter()
                        .find(|(i, _, _)| i == id)
                        .map(|(_, a, _)| a as u32 + 1)
                })
                .unwrap_or(1);
            if ed.dirty {
                ed.save();
            }
            let _ = host::open_file(&ed.path, Some(line));
        }
        ("generate", UiEvent::Click) => ed.generate(),
        ("reload", UiEvent::Click) => {
            ed.dirty = false;
            ed.saved.clear();
            ed.reload_from_disk();
        }
        ("delete", UiEvent::Click) => ed.delete_selected(),
        ("clear-items", UiEvent::Click) => {
            ed.items.clear();
            ed.carried = None;
        }
        (k, UiEvent::Click) if k.starts_with("align:") => ed.align(&k[6..]),
        (k, UiEvent::Click) if k.starts_with("add:") => {
            let kind = Kind::from_key(&k[4..]);
            ed.placing = if ed.placing == kind { None } else { kind };
        }
        (k, UiEvent::Click) if k.starts_with("dummy:") => {
            ed.dummy = k[6..].to_string();
            ed.carried = Some((ed.dummy.clone(), 64));
        }
        (k, UiEvent::Click) if k.starts_with("tree:") => ed.select_only(&k[5..]),
        (k, UiEvent::Click) if k.starts_with("del:") => {
            ed.selected = vec![k[4..].to_string()];
            ed.delete_selected();
        }
        (k, UiEvent::Click) if k.starts_with("up:") => ed.reorder(&k[3..], 1),
        (k, UiEvent::Click) if k.starts_with("down:") => ed.reorder(&k[5..], -1),
        (k, UiEvent::Change(v)) if k.starts_with("p:") => ed.set_property(&k[2..], &v),
        (CANVAS, UiEvent::Pointer(p)) => {
            if ed.preview {
                ed.pointer_preview(p.kind, p.x, p.y);
            } else {
                ed.pointer_design(p.kind, p.x, p.y);
            }
        }
        (CANVAS, UiEvent::Change(json)) => match CanvasEvent::parse(&json) {
            Some(CanvasEvent::Resize { width, height }) => ed.canvas = (width, height),
            Some(CanvasEvent::Move { x, y }) => {
                if ed.preview {
                    ed.hover_preview(x, y);
                } else {
                    ed.mouse = Some((x, y));
                    let (gx, gy) = ed.xf().gui_at(x, y);
                    ed.hover_id = ed
                        .screen
                        .as_ref()
                        .ok()
                        .and_then(|s| s.hit(gx, gy))
                        .map(|w| w.id.clone());
                }
            }
            Some(CanvasEvent::Leave) => {
                ed.mouse = None;
                ed.hover_id = None;
                ed.hover_slot = None;
                ed.hover_info = None;
                ed.tooltip = None;
            }
            Some(CanvasEvent::Wheel { dy, ctrl, .. }) if ctrl => ed.zoom_by(if dy < 0.0 { 1.0 } else { -1.0 }),
            Some(CanvasEvent::Context { x, y }) => {
                if ed.preview {
                    let (gx, gy) = ed.xf().gui_at(x, y);
                    if let Some((Some(n), _)) = ed.preview_slot_at(gx, gy) {
                        ed.click_slot(n, true);
                    }
                }
            }
            Some(CanvasEvent::Key { key, ctrl, shift, .. }) => ed.key(&key, ctrl, shift),
            _ => {}
        },
        (CODE, UiEvent::Change(json)) => match CanvasEvent::parse(&json) {
            Some(CanvasEvent::Resize { width, height }) => ed.code_canvas = (width, height),
            Some(CanvasEvent::Wheel { dy, .. }) => {
                let lines = ed.screen.as_ref().map(|s| s.to_json().lines().count()).unwrap_or(0) as f32;
                let max = (lines * 18.0 - ed.code_canvas.1 + 24.0).max(0.0);
                ed.code_scroll = (ed.code_scroll + dy).clamp(0.0, max);
            }
            _ => {}
        },
        (CODE, UiEvent::Pointer(p)) if p.kind == PointerKind::Down => {
            // 押した行を含む部品を選ぶ。
            let line = ((p.y + ed.code_scroll - 6.0) / 18.0).floor().max(0.0) as usize;
            if let Ok(s) = &ed.screen
                && let Some((id, _, _)) = draw::widget_lines(&s.to_json())
                    .into_iter()
                    .find(|(_, a, b)| (*a..=*b).contains(&line))
            {
                ed.select_only(&id);
            }
        }
        _ => {}
    }
}

fn tool(key: &str, icon: &str, tip: &str, on: bool) -> El {
    button(key).icon(icon).tooltip(tip).variant(if on {
        ButtonVariant::Secondary
    } else {
        ButtonVariant::Ghost
    })
}

fn prop(key: &str, label: &str, value: String, rev: u32) -> El {
    labeled(label, input(format!("p:{key}")).value(value).revision(rev))
}

/// 名前を入力の上に置いた 1 行（VS Code の設定と同じ）。どの属性も同じ形なので、入力の左の端がそろい、
/// 欄が狭くても名前が途中で折れない。
fn labeled(label: &str, field: El) -> El {
    v_stack()
        .gap(Size::Xs)
        .child(text(label).size(Size::Xs).tone(Tone::Muted))
        .child(field)
}

fn opt_num(v: Option<u32>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

/// プレビューの間の右の欄: 持っているもの・スロットの中身・入力欄の文字・押したボタン。
fn preview_panel(ed: &Editor, s: &Screen) -> El {
    let mut p = section("props", "Preview");
    pane("props", 250.0);
    let name = |id: &str| {
        draw::DUMMY
            .iter()
            .find(|d| d.0 == id)
            .map(|d| d.1)
            .unwrap_or(id)
            .to_string()
    };
    let held = match &ed.carried {
        Some((id, n)) => format!("{} × {n}", name(id)),
        None => "Nothing".into(),
    };
    p = p.child(labeled("Holding", text(held))).child(labeled(
        "Under the cursor",
        text(ed.hover_info.clone().unwrap_or_else(|| "—".into())),
    ));
    let mut filled = v_stack().gap(Size::Xs);
    if ed.items.is_empty() {
        filled = filled.child(text("No items yet").size(Size::Xs).tone(Tone::Muted));
    }
    for (slot, (id, n)) in &ed.items {
        let role = s
            .slots()
            .into_iter()
            .find(|w| w.slot == Some(*slot))
            .map(|w| w.id.clone())
            .unwrap_or_else(|| "inventory".into());
        filled = filled.child(
            text(format!("#{slot} {role}: {} × {n}", name(id)))
                .size(Size::Xs)
                .mono(),
        );
    }
    p = p.child(labeled("Slots", filled));
    for (id, t) in &ed.typed {
        p = p.child(labeled(&format!("Text field `{id}`"), text(t.clone()).mono()));
    }
    p.child(
        text("Buttons send their id to your code. Data slots (Value / Max) come from the block entity.")
            .size(Size::Xs)
            .tone(Tone::Muted),
    )
}

/// 属性の欄。
fn properties(ed: &Editor, s: &Screen) -> El {
    let r = ed.rev;
    let mut p = section("props", "Attributes");
    pane("props", 250.0);
    match ed.selected.as_slice() {
        [] => {
            p = p
                .child(text("Screen").bold())
                .child(prop("name", "Name", s.name.clone(), r))
                .child(prop("width", "Width", s.width.to_string(), r))
                .child(prop("height", "Height", s.height.to_string(), r))
                .child(prop("title", "Title", s.title.clone().unwrap_or_default(), r))
                .child(prop("background", "Texture", s.background.clone().unwrap_or_default(), r))
                .child(
                    text("Texture: an id like my_mod:gui/grinder (assets/my_mod/textures/gui/grinder.png). Empty draws the vanilla panel.")
                        .size(Size::Xs)
                        .tone(Tone::Muted),
                );
            let problems = s.problems();
            if !problems.is_empty() {
                p = p.child(text("Problems").bold());
                for m in problems {
                    p = p.child(text(m).size(Size::Xs).tone(Tone::Warning));
                }
            }
        }
        [id] => {
            let Some(w) = s.find(id) else { return p };
            p = p
                .child(
                    h_stack()
                        .gap(Size::Sm)
                        .child(nucleus_extension_api::ui::icon(w.kind.icon()))
                        .child(text(w.kind.title()).bold()),
                )
                .child(prop("id", "Id", w.id.clone(), r))
                .child(prop("x", "X", w.x.to_string(), r))
                .child(prop("y", "Y", w.y.to_string(), r));
            if w.kind.resizable() {
                p = p.child(prop("width", "Width", w.width.to_string(), r)).child(prop(
                    "height",
                    "Height",
                    w.height.to_string(),
                    r,
                ));
            }
            match w.kind {
                Kind::Slot => {
                    form_field(
                        "p:role",
                        &field(
                            FieldKind::Select,
                            if w.role == SlotRole::Result { "result" } else { "normal" },
                            vec![
                                choice("normal", "Normal (put and take)"),
                                choice("result", "Result (take only)"),
                            ],
                        ),
                    );
                    p = p
                        .child(prop("slot", "Slot #", opt_num(w.slot), r))
                        .child(labeled("Role", input("p:role")));
                }
                Kind::Label | Kind::Button => {
                    p = p.child(prop("text", "Text", w.text.clone().unwrap_or_default(), r));
                    if w.kind == Kind::Label {
                        p = p.child(prop("color", "Color", w.color.clone().unwrap_or_default(), r));
                    }
                    p = p.child(
                        text("A translation key (gui.my_mod.start) or plain text.")
                            .size(Size::Xs)
                            .tone(Tone::Muted),
                    );
                }
                Kind::Image | Kind::Progress => {
                    p = p
                        .child(prop("texture", "Texture", w.texture.clone().unwrap_or_default(), r))
                        .child(prop("u", "U", w.u.to_string(), r))
                        .child(prop("v", "V", w.v.to_string(), r));
                    if w.kind == Kind::Progress {
                        form_field(
                            "p:direction",
                            &field(
                                FieldKind::Select,
                                w.direction.key(),
                                vec![
                                    choice("right", "Fills to the right (arrow)"),
                                    choice("up", "Fills upward (flame, tank)"),
                                    choice("left", "Fills to the left"),
                                    choice("down", "Fills downward"),
                                ],
                            ),
                        );
                        p = p
                            .child(prop("data", "Value", opt_num(w.data), r))
                            .child(prop("max_data", "Max", opt_num(w.max_data), r))
                            .child(labeled("Fill", input("p:direction")))
                            .child(
                                text("Value and Max are the menu's data slots (the block entity's data).")
                                    .size(Size::Xs)
                                    .tone(Tone::Muted),
                            );
                    }
                }
                Kind::TextField => {
                    p = p
                        .child(prop("text", "Hint", w.text.clone().unwrap_or_default(), r))
                        .child(prop("max_length", "Max", opt_num(w.max_length), r));
                }
                Kind::PlayerInventory => {
                    p = p.child(
                        text("The player's 36 slots come after the menu's own slots.")
                            .size(Size::Xs)
                            .tone(Tone::Muted),
                    );
                }
            }
            p = p.child(
                h_stack().child(
                    button("delete")
                        .label("Delete")
                        .icon("trash")
                        .variant(ButtonVariant::Ghost),
                ),
            );
        }
        many => {
            p = p
                .child(text(format!("{} selected", many.len())).bold())
                .child(text("Align").size(Size::Xs).tone(Tone::Muted))
                .child(
                    h_stack()
                        .gap(Size::Xs)
                        .child(button("align:left").label("Left").variant(ButtonVariant::Ghost))
                        .child(button("align:center-h").label("Center").variant(ButtonVariant::Ghost))
                        .child(button("align:right").label("Right").variant(ButtonVariant::Ghost)),
                )
                .child(
                    h_stack()
                        .gap(Size::Xs)
                        .child(button("align:top").label("Top").variant(ButtonVariant::Ghost))
                        .child(button("align:center-v").label("Middle").variant(ButtonVariant::Ghost))
                        .child(button("align:bottom").label("Bottom").variant(ButtonVariant::Ghost)),
                )
                .child(text("Spread evenly").size(Size::Xs).tone(Tone::Muted))
                .child(
                    h_stack()
                        .gap(Size::Xs)
                        .child(
                            button("align:distribute-h")
                                .label("Across")
                                .variant(ButtonVariant::Ghost),
                        )
                        .child(button("align:distribute-v").label("Down").variant(ButtonVariant::Ghost))
                        .child(
                            button("align:center-screen")
                                .label("Center on screen")
                                .variant(ButtonVariant::Ghost),
                        ),
                )
                .child(
                    h_stack().child(
                        button("delete")
                            .label("Delete")
                            .icon("trash")
                            .variant(ButtonVariant::Ghost),
                    ),
                );
        }
    }
    p
}

/// 左の欄: 部品と部品の木（プレビューではダミーのアイテム）。
fn palette(ed: &Editor, s: &Screen) -> El {
    let mut p = section("palette", if ed.preview { "Dummy items" } else { "Palette" });
    pane("palette", 220.0);
    if ed.preview {
        for (id, name, _) in draw::DUMMY {
            let held = ed.carried.as_ref().is_some_and(|c| c.0 == *id);
            p = p.child(list_item(format!("dummy:{id}"), *name).icon("box").selected(held));
        }
        p = p
            .child(
                text("Pick an item, then click slots. Right-click takes or puts half. Esc leaves the preview.")
                    .size(Size::Xs)
                    .tone(Tone::Muted),
            )
            .child(
                h_stack().child(
                    button("clear-items")
                        .label("Empty all slots")
                        .icon("eraser")
                        .variant(ButtonVariant::Ghost),
                ),
            );
        return p;
    }
    for k in Kind::ALL {
        p = p.child(
            list_item(format!("add:{}", k.key()), k.title())
                .icon(k.icon())
                .detail(k.detail())
                .selected(ed.placing == Some(k)),
        );
    }
    if ed.placing.is_some() {
        p = p.child(
            text("Click on the screen to place it (Esc cancels).")
                .size(Size::Xs)
                .tone(Tone::Accent),
        );
    }
    // 部品の木は、Explorer の欄と同じく、たためる見出しの下に（数も出す）。
    let mut tree = section("tree", "Component tree").count(s.widgets.len() as u32);
    for w in s.widgets.iter().rev() {
        let detail = match (w.kind, w.slot) {
            (Kind::Slot, Some(n)) => format!("slot {n}{}", if w.role == SlotRole::Result { " · result" } else { "" }),
            _ => w.kind.title().to_string(),
        };
        tree = tree.child(
            list_item(format!("tree:{}", w.id), w.id.clone())
                .icon(w.kind.icon())
                .detail(detail)
                .selected(ed.selected.contains(&w.id))
                .action(button(format!("up:{}", w.id)).icon("arrow-up").tooltip("Bring forward"))
                .action(
                    button(format!("down:{}", w.id))
                        .icon("arrow-down")
                        .tooltip("Send backward"),
                )
                .action(button(format!("del:{}", w.id)).icon("trash").tooltip("Delete")),
        );
    }
    p.child(tree)
}

pub fn render(ed: &mut Editor) -> El {
    let s = match &ed.screen {
        Ok(s) => s.clone(),
        Err(e) => {
            return v_stack()
                .grow()
                .padding(Size::Lg)
                .gap(Size::Sm)
                .child(text(format!("Cannot open {}", ed.path)).bold())
                .child(text(e.clone()).tone(Tone::Danger).mono())
                .child(
                    h_stack()
                        .gap(Size::Sm)
                        .child(button("reload").label("Reload").icon("refresh-cw"))
                        .child(button("as-text").label("Open as text").icon("file-code")),
                );
        }
    };
    let z = ed.current_zoom();
    let mut bar = h_stack()
        .gap(Size::Xs)
        .padding(Size::Xs)
        .child(tool(
            "mode-design",
            "layout-template",
            "Design",
            ed.mode == Mode::Design,
        ))
        .child(tool(
            "mode-split",
            "columns-2",
            "Split: design and JSON",
            ed.mode == Mode::Split,
        ))
        .child(tool("mode-code", "braces", "Code: the JSON", ed.mode == Mode::Code))
        .child(text("|").tone(Tone::Muted))
        .child(tool("zoom-out", "zoom-out", "Smaller GUI scale (Ctrl+wheel)", false))
        .child(
            button("zoom-fit")
                .label(format!("{z}×"))
                .tooltip("GUI scale — click to fit")
                .variant(ButtonVariant::Ghost),
        )
        .child(tool("zoom-in", "zoom-in", "Larger GUI scale", false))
        .child(tool("grid", "grid-3x3", "Grid (9 px)", ed.grid))
        .child(text("|").tone(Tone::Muted))
        .child(
            button("preview")
                // 押しても文字と幅は変えない（道具の帯がずれない）。入っている間は色で示す。
                .label("Preview")
                .icon("eye")
                .tooltip(if ed.preview {
                    "Leave the preview (Esc)"
                } else {
                    "Try the screen with dummy items"
                })
                .variant(if ed.preview {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                }),
        )
        .child(tool("undo", "undo-2", "Undo (Ctrl+Z)", false).disabled(ed.undo.is_empty()))
        .child(tool("redo", "redo-2", "Redo (Ctrl+Shift+Z)", false).disabled(ed.redo.is_empty()))
        .child(tool("as-text", "file-code", "Open the JSON as text", false));
    bar = bar.child(
        button("generate")
            .label("Generate code")
            .icon("wand-sparkles")
            .tooltip("Horizon: the menu type (and slot positions). Sunrise: the widgets code.")
            .variant(ButtonVariant::Primary),
    );
    let mut col = v_stack().grow().child(bar);
    if let Some(m) = &ed.message {
        col = col.child(
            h_stack()
                .padding(Size::Xs)
                .child(text(m.clone()).size(Size::Xs).tone(Tone::Info)),
        );
    }

    let progress = ((ed.tick % 60) as f32 / 59.0).min(1.0);
    let design_canvas = || {
        let mut opts = canvas_input();
        opts.wheel = true;
        opts.hover = true;
        opts.keys = true;
        opts.right_click = true;
        opts.cursor = if ed.preview {
            "default"
        } else if ed.placing.is_some() {
            "crosshair"
        } else if matches!(ed.drag, Some(Drag::Move { .. })) {
            "grabbing"
        } else {
            "default"
        }
        .into();
        canvas_options(CANVAS, &opts);
        let t = ed.xf();
        let rects = draw::design(ed, &s, &t, ed.canvas, progress).flush(CANVAS);
        v_stack().grow().child(canvas(CANVAS, 0.0, rects))
    };
    let code_canvas = || {
        let mut opts = canvas_input();
        opts.wheel = true;
        opts.cursor = "text".into();
        canvas_options(CODE, &opts);
        let json = s.to_json();
        let rects = draw::code(ed, &json, ed.code_canvas).flush(CODE);
        v_stack().grow().child(canvas(CODE, 0.0, rects))
    };
    let center = match ed.mode {
        Mode::Design => design_canvas(),
        Mode::Code => code_canvas(),
        Mode::Split => h_stack().grow().child(design_canvas()).child(code_canvas()),
    };
    let body = if ed.mode == Mode::Code {
        h_stack().grow().child(center)
    } else {
        h_stack()
            .grow()
            .child(palette(ed, &s))
            .child(center)
            // プレビューの間も右の欄は残す（キャンバスが横にずれない）。中身はプレビューの様子。
            .child(if ed.preview {
                preview_panel(ed, &s)
            } else {
                properties(ed, &s)
            })
    };
    col.child(body)
}

/// 新しい画面の雛形。
pub fn template(kind: &str, name: &str) -> Screen {
    let mut s = Screen::new(name);
    let slot = |id: &str, n: u32, x: i32, y: i32, role: SlotRole| {
        let mut w = Widget::new(Kind::Slot, id.into(), x, y);
        w.slot = Some(n);
        w.role = role;
        w
    };
    match kind {
        "machine" => {
            s.widgets.push(slot("input", 0, 55, 16, SlotRole::Normal));
            s.widgets.push(slot("fuel", 1, 55, 52, SlotRole::Normal));
            s.widgets.push(slot("output", 2, 115, 34, SlotRole::Result));
            let mut arrow = Widget::new(Kind::Progress, "progress".into(), 79, 34);
            arrow.data = Some(0);
            arrow.max_data = Some(1);
            s.widgets.push(arrow);
            let mut flame = Widget::new(Kind::Progress, "fuel_left".into(), 56, 36);
            flame.width = 14;
            flame.height = 14;
            flame.direction = Direction::Up;
            flame.data = Some(2);
            flame.max_data = Some(3);
            s.widgets.push(flame);
        }
        "chest" => {
            s.height = 168;
            for r in 0..3 {
                for c in 0..9 {
                    let n = (r * 9 + c) as u32;
                    s.widgets
                        .push(slot(&format!("slot_{n}"), n, 7 + c * 18, 17 + r * 18, SlotRole::Normal));
                }
            }
            if let Some(inv) = s.find_mut("inventory") {
                inv.y = 85;
            }
        }
        "settings" => {
            s.widgets.clear();
            s.height = 120;
            let mut f = Widget::new(Kind::TextField, "name".into(), 38, 30);
            f.text = Some(format!("gui.{name}.name_hint"));
            s.widgets.push(f);
            let mut ok = Widget::new(Kind::Button, "done".into(), 38, 80);
            ok.text = Some("gui.done".into());
            ok.width = 48;
            s.widgets.push(ok);
            let mut cancel = Widget::new(Kind::Button, "cancel".into(), 90, 80);
            cancel.text = Some("gui.cancel".into());
            cancel.width = 48;
            s.widgets.push(cancel);
        }
        _ => {}
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_follows_the_selection() {
        // 見えている: 動かさない。
        assert_eq!(reveal_offset(0.0, 360.0, 3, 8), 0.0);
        // 下にある: 部品の終わりが見えるまで。
        assert_eq!(reveal_offset(0.0, 360.0, 28, 34), 36.0 * 18.0 + 6.0 - 360.0);
        // 上にある: 部品の 1 行上まで。
        assert_eq!(reveal_offset(500.0, 360.0, 10, 14), 9.0 * 18.0);
        // 表示より高い部品は、上の端を優先する。
        assert_eq!(reveal_offset(0.0, 60.0, 10, 30), 9.0 * 18.0);
    }

    #[test]
    fn templates_are_valid() {
        for k in ["machine", "chest", "settings", "empty"] {
            let s = template(k, "x");
            assert!(s.problems().is_empty(), "{k}: {:?}", s.problems());
        }
        let m = codegen::horizon_menu(&template("machine", "grinder"), "m");
        let v: serde_json::Value = serde_json::from_str(&m.text).unwrap();
        assert_eq!(v, serde_json::json!({"slots": 3, "data_slots": 4, "results": [2]}));
    }

    #[test]
    fn bounds_of_rects() {
        assert_eq!(bounds(&[(1, 2, 3, 4), (10, 0, 2, 2)]), Some((1, 0, 11, 6)));
    }
}
