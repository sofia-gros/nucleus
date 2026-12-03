//! キャンバスに描く: Minecraft の見た目の画面・部品と、選択・取っ手・合わせ線・プレビュー、JSON の表示。

use nucleus_extension_api::ui::{DrawRect, TextLine, TextSpan, canvas_image, canvas_text, image_draw, rect};

use super::{
    Editor, Mode,
    model::{Direction, Kind, Screen, Widget},
};

/// Minecraft の文字の高さ（GUI の画素）。
const FONT: f32 = 8.0;

/// 描くものを貯める（四角形・文字・画像）。
#[derive(Default)]
pub struct Paint {
    pub rects: Vec<DrawRect>,
    pub texts: Vec<TextLine>,
    pub images: Vec<nucleus_extension_api::ui::ImageDraw>,
}

impl Paint {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: &str, alpha: f32) {
        if w > 0.0 && h > 0.0 {
            self.rects.push(rect(x, y, w, h, color, alpha));
        }
    }

    /// 枠（内側に `t` の太さ）。
    #[allow(clippy::too_many_arguments)]
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, color: &str, alpha: f32) {
        self.fill(x, y, w, t, color, alpha);
        self.fill(x, y + h - t, w, t, color, alpha);
        self.fill(x, y + t, t, h - 2.0 * t, color, alpha);
        self.fill(x + w - t, y + t, t, h - 2.0 * t, color, alpha);
    }

    fn text(&mut self, x: f32, y: f32, size: f32, color: &str, s: &str) {
        self.texts.push(TextLine {
            x,
            y,
            size,
            alpha: 1.0,
            spans: vec![TextSpan {
                text: s.to_string(),
                color: color.to_string(),
            }],
        });
    }

    pub fn flush(self, key: &str) -> Vec<DrawRect> {
        canvas_text(key, &self.texts);
        canvas_image(key, &self.images);
        self.rects
    }
}

/// GUI の座標 → キャンバスの px。
#[derive(Clone, Copy)]
pub struct Xf {
    pub ox: f32,
    pub oy: f32,
    pub z: f32,
}

impl Xf {
    pub fn x(&self, gx: f32) -> f32 {
        self.ox + gx * self.z
    }
    pub fn y(&self, gy: f32) -> f32 {
        self.oy + gy * self.z
    }
    pub fn gui_at(self, px: f32, py: f32) -> (f32, f32) {
        ((px - self.ox) / self.z, (py - self.oy) / self.z)
    }
}

/// テクスチャの ID → ワークスペースのパス（`ns:gui/x` → `assets/ns/textures/gui/x.png`）。
pub fn texture_path(id: &str) -> Option<String> {
    let (ns, p) = id.split_once(':').unwrap_or(("minecraft", id));
    if ns.is_empty() || p.is_empty() || p.contains("..") {
        return None;
    }
    Some(format!("assets/{ns}/textures/{p}.png"))
}

/// バニラの板（明るい縁と暗い縁）。
fn panel(p: &mut Paint, t: &Xf, w: f32, h: f32) {
    let z = t.z;
    let (x, y) = (t.x(0.0), t.y(0.0));
    p.fill(x, y, w * z, h * z, "#000000", 1.0);
    p.fill(x + z, y + z, w * z - 2.0 * z, h * z - 2.0 * z, "#c6c6c6", 1.0);
    p.fill(x + z, y + z, w * z - 3.0 * z, 2.0 * z, "#ffffff", 1.0);
    p.fill(x + z, y + z, 2.0 * z, h * z - 3.0 * z, "#ffffff", 1.0);
    p.fill(
        x + 2.0 * z,
        y + h * z - 3.0 * z,
        w * z - 3.0 * z,
        2.0 * z,
        "#555555",
        1.0,
    );
    p.fill(
        x + w * z - 3.0 * z,
        y + 2.0 * z,
        2.0 * z,
        h * z - 3.0 * z,
        "#555555",
        1.0,
    );
}

/// スロットの枠（18×18）。
fn slot(p: &mut Paint, t: &Xf, gx: f32, gy: f32) {
    let z = t.z;
    let (x, y) = (t.x(gx), t.y(gy));
    p.fill(x, y, 18.0 * z, 18.0 * z, "#8b8b8b", 1.0);
    p.fill(x, y, 17.0 * z, z, "#373737", 1.0);
    p.fill(x, y, z, 17.0 * z, "#373737", 1.0);
    p.fill(x + z, y + 17.0 * z, 17.0 * z, z, "#ffffff", 1.0);
    p.fill(x + 17.0 * z, y + z, z, 17.0 * z, "#ffffff", 1.0);
}

/// 持ち物のスロットの位置（GUI の座標、枠の左上）。
pub fn inventory_slots(w: &Widget) -> Vec<(i32, i32)> {
    let mut v = Vec::with_capacity(36);
    for r in 0..3 {
        for c in 0..9 {
            v.push((w.x + c * 18, w.y + r * 18));
        }
    }
    for c in 0..9 {
        v.push((w.x + c * 18, w.y + 58));
    }
    v
}

/// 文字の大まかな幅（Minecraft の文字は 6 画素ほど）。
pub fn text_width(s: &str) -> f32 {
    s.chars().count() as f32 * 6.0
}

fn label_text(w: &Widget) -> String {
    w.text.clone().unwrap_or_default()
}

/// ダミーのアイテムの色と頭文字。
pub const DUMMY: &[(&str, &str, &str)] = &[
    ("stone", "Stone", "#7f7f7f"),
    ("iron_ingot", "Iron Ingot", "#d8d8d8"),
    ("gold_ingot", "Gold Ingot", "#f5d33b"),
    ("diamond", "Diamond", "#4aeadc"),
    ("coal", "Coal", "#2b2b2b"),
    ("redstone", "Redstone", "#c81e1e"),
    ("oak_log", "Oak Log", "#9c7a49"),
    ("water_bucket", "Water Bucket", "#3f76e4"),
];

fn dummy(id: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    DUMMY.iter().find(|d| d.0 == id)
}

/// アイテム（ダミー）を、スロットの中の 16×16 に描く。
fn item(p: &mut Paint, t: &Xf, gx: f32, gy: f32, id: &str, count: u32) {
    let Some((_, name, color)) = dummy(id) else { return };
    let z = t.z;
    let (x, y) = (t.x(gx + 2.0), t.y(gy + 2.0));
    p.fill(x, y, 14.0 * z, 14.0 * z, color, 1.0);
    p.frame(x, y, 14.0 * z, 14.0 * z, z.max(1.0), "#000000", 0.35);
    // 頭文字は左上に小さく、個数は Minecraft と同じく右下に影つきで（重ならない）。
    let initial: String = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
    p.text(
        x + z,
        y,
        FONT * 0.75 * z,
        if is_light(color) { "#000000" } else { "#ffffff" },
        &initial,
    );
    if count > 1 {
        let s = count.to_string();
        let (cx, cy) = (gx + 18.0 - text_width(&s), gy + 9.0);
        p.text(t.x(cx + 1.0), t.y(cy + 1.0), FONT * z, "#3f3f3f", &s);
        p.text(t.x(cx), t.y(cy), FONT * z, "#ffffff", &s);
    }
}

/// `#rrggbb` が明るい色か（上に載せる文字の色を決める）。
fn is_light(hex: &str) -> bool {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let (r, g, b) = ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff);
    r * 299 + g * 587 + b * 114 > 128_000
}

/// 1 つの部品を描く。`progress` はプレビューの進み具合（0〜1）。
fn widget(p: &mut Paint, t: &Xf, w: &Widget, ed: &Editor, progress: f32) {
    let z = t.z;
    let (x, y, ww, hh) = w.rect();
    let (px, py, pw, ph) = (t.x(x as f32), t.y(y as f32), ww as f32 * z, hh as f32 * z);
    match w.kind {
        Kind::Slot => {
            slot(p, t, x as f32, y as f32);
            if ed.preview
                && let Some((id, n)) = w.slot.and_then(|s| ed.items.get(&s))
            {
                item(p, t, x as f32, y as f32, id, *n);
            }
        }
        Kind::PlayerInventory => {
            for (sx, sy) in inventory_slots(w) {
                slot(p, t, sx as f32, sy as f32);
            }
        }
        Kind::Label => {
            let s = label_text(w);
            let color = w.color.clone().unwrap_or_else(|| "#404040".into());
            p.text(px, py, FONT * z, &color, &s);
        }
        Kind::Button => {
            let pressed = ed.preview && ed.pressed.as_deref() == Some(w.id.as_str());
            let hover = ed.preview && ed.hover_id.as_deref() == Some(w.id.as_str());
            p.fill(px, py, pw, ph, "#000000", 1.0);
            let face = if pressed {
                "#5a5a5a"
            } else if hover {
                "#7b86c4"
            } else {
                "#6f6f6f"
            };
            p.fill(px + z, py + z, pw - 2.0 * z, ph - 2.0 * z, face, 1.0);
            p.fill(px + z, py + z, pw - 2.0 * z, z, "#aaaaaa", 1.0);
            p.fill(px + z, py + ph - 2.0 * z, pw - 2.0 * z, z, "#3c3c3c", 1.0);
            let s = label_text(w);
            let tw = text_width(&s) * z;
            p.text(
                px + (pw - tw) / 2.0,
                py + (ph - FONT * z) / 2.0,
                FONT * z,
                "#ffffff",
                &s,
            );
        }
        Kind::Image | Kind::Progress => {
            let fraction = if w.kind == Kind::Progress {
                if ed.preview { progress } else { 0.5 }
            } else {
                1.0
            };
            match w.texture.as_deref().and_then(texture_path) {
                Some(path) => {
                    let (fx, fy, fw, fh) = clip(w.direction, ww as f32, hh as f32, fraction);
                    if w.kind == Kind::Progress {
                        // 空の部分（薄く）。
                        p.fill(px, py, pw, ph, "#8b8b8b", 0.35);
                    }
                    let mut img = image_draw(path, t.x(x as f32 + fx), t.y(y as f32 + fy), fw * z, fh * z);
                    img.pixelated = true;
                    img.version = ed.texture_version;
                    img.src_x = w.u as f32 + fx;
                    img.src_y = w.v as f32 + fy;
                    img.src_width = fw.max(0.01);
                    img.src_height = fh.max(0.01);
                    if fw > 0.0 && fh > 0.0 {
                        p.images.push(img);
                    }
                }
                None => {
                    // テクスチャが無ければ、形の分かる仮の絵。
                    p.fill(px, py, pw, ph, "#8b8b8b", 0.6);
                    let (fx, fy, fw, fh) = clip(w.direction, ww as f32, hh as f32, fraction);
                    let c = if w.kind == Kind::Progress { "#ffffff" } else { "#a0a0a0" };
                    p.fill(t.x(x as f32 + fx), t.y(y as f32 + fy), fw * z, fh * z, c, 0.8);
                    p.frame(px, py, pw, ph, z.max(1.0), "#555555", 1.0);
                }
            }
        }
        Kind::TextField => {
            p.fill(px, py, pw, ph, "#a0a0a0", 1.0);
            p.fill(px + z, py + z, pw - 2.0 * z, ph - 2.0 * z, "#000000", 1.0);
            let typed = ed
                .preview
                .then(|| ed.typed.get(&w.id).cloned())
                .flatten()
                .unwrap_or_default();
            let focused = ed.preview && ed.focus.as_deref() == Some(w.id.as_str());
            let (s, color) = if typed.is_empty() {
                (w.text.clone().unwrap_or_default(), "#707070")
            } else {
                (typed.clone(), "#e0e0e0")
            };
            let ty = py + (ph - FONT * z) / 2.0;
            p.text(px + 4.0 * z, ty, FONT * z, color, &s);
            if focused {
                let cx = px + 4.0 * z + text_width(&typed) * z;
                p.fill(cx, ty, z.max(1.0), FONT * z, "#e0e0e0", 1.0);
            }
        }
    }
}

/// 進み具合の見える部分（部品の中の位置と大きさ）。
fn clip(d: Direction, w: f32, h: f32, f: f32) -> (f32, f32, f32, f32) {
    let f = f.clamp(0.0, 1.0);
    match d {
        Direction::Right => (0.0, 0.0, (w * f).round(), h),
        Direction::Left => (w - (w * f).round(), 0.0, (w * f).round(), h),
        Direction::Up => (0.0, h - (h * f).round(), w, (h * f).round()),
        Direction::Down => (0.0, 0.0, w, (h * f).round()),
    }
}

/// 大きさを変える取っ手（GUI の座標の位置: 0〜8、左上から時計回り）。画面の上で小さい辺には、
/// 真ん中の取っ手を置かない（Figma と同じく、取っ手が部品を覆わないように）。`z` は GUI の倍率。
pub fn handles(w: &Widget, z: f32) -> Vec<(u8, f32, f32)> {
    const MIN: f32 = 32.0;
    let (x, y, ww, hh) = w.rect();
    let (x, y, ww, hh) = (x as f32, y as f32, ww as f32, hh as f32);
    let wide = ww * z >= MIN;
    let tall = hh * z >= MIN;
    let all = vec![
        (0, x, y),
        (1, x + ww / 2.0, y),
        (2, x + ww, y),
        (3, x + ww, y + hh / 2.0),
        (4, x + ww, y + hh),
        (5, x + ww / 2.0, y + hh),
        (6, x, y + hh),
        (7, x, y + hh / 2.0),
    ];
    all.into_iter()
        .filter(|(h, _, _)| match h {
            1 | 5 => wide,
            3 | 7 => tall,
            _ => true,
        })
        .collect()
}

/// 設計の画面（とプレビュー）。
pub fn design(ed: &Editor, s: &Screen, t: &Xf, canvas: (f32, f32), progress: f32) -> Paint {
    let mut p = Paint::default();
    let z = t.z;
    // 下地。
    p.fill(0.0, 0.0, canvas.0, canvas.1, "muted.background", 1.0);
    let (w, h) = (s.width as f32, s.height as f32);
    match s.background.as_deref().and_then(texture_path) {
        Some(path) => {
            let mut img = image_draw(path, t.x(0.0), t.y(0.0), w * z, h * z);
            img.pixelated = true;
            img.version = ed.texture_version;
            img.src_width = w;
            img.src_height = h;
            p.images.push(img);
        }
        None => panel(&mut p, t, w, h),
    }
    if let Some(title) = &s.title {
        p.text(t.x(8.0), t.y(6.0), FONT * z, "#404040", title);
    }
    // 格子（9 画素ごと、スロットの半分）。
    if ed.grid && !ed.preview && z >= 2.0 {
        let mut gx = 9.0;
        while gx < w {
            p.fill(t.x(gx), t.y(0.0), 1.0, h * z, "#000000", 0.08);
            gx += 9.0;
        }
        let mut gy = 9.0;
        while gy < h {
            p.fill(t.x(0.0), t.y(gy), w * z, 1.0, "#000000", 0.08);
            gy += 9.0;
        }
    }
    for wd in &s.widgets {
        widget(&mut p, t, wd, ed, progress);
    }
    if ed.preview {
        // マウスの下のスロットを明るく。
        if let Some((gx, gy)) = ed.hover_slot {
            p.fill(
                t.x(gx as f32 + 1.0),
                t.y(gy as f32 + 1.0),
                16.0 * z,
                16.0 * z,
                "#ffffff",
                0.45,
            );
        }
        if let Some((id, n)) = &ed.carried
            && let Some((mx, my)) = ed.mouse
        {
            let (gx, gy) = t.gui_at(mx, my);
            item(&mut p, t, gx - 9.0, gy - 9.0, id, *n);
        }
        if let Some(tip) = &ed.tooltip
            && let Some((mx, my)) = ed.mouse
        {
            let tw = text_width(tip) * z.min(3.0) + 8.0;
            let th = FONT * z.min(3.0) + 8.0;
            let (tx, ty) = (mx + 12.0, my - th - 4.0);
            p.fill(tx, ty, tw, th, "#100010", 0.94);
            p.frame(tx, ty, tw, th, 1.0, "#5000ff", 0.5);
            p.text(tx + 4.0, ty + 4.0, FONT * z.min(3.0), "#ffffff", tip);
        }
        return p;
    }
    // 選択の枠と取っ手。
    for id in &ed.selected {
        let Some(wd) = s.find(id) else { continue };
        let (x, y, ww, hh) = wd.rect();
        p.frame(
            t.x(x as f32) - 1.0,
            t.y(y as f32) - 1.0,
            ww as f32 * z + 2.0,
            hh as f32 * z + 2.0,
            2.0,
            "primary.background",
            1.0,
        );
        if ed.selected.len() == 1 && wd.kind.resizable() {
            for (_, hx, hy) in handles(wd, z) {
                let (cx, cy) = (t.x(hx), t.y(hy));
                p.fill(cx - 4.0, cy - 4.0, 8.0, 8.0, "primary.background", 1.0);
                p.fill(cx - 3.0, cy - 3.0, 6.0, 6.0, "#ffffff", 1.0);
            }
        }
    }
    if let Some(id) = &ed.hover_id
        && !ed.selected.contains(id)
        && let Some(wd) = s.find(id)
    {
        let (x, y, ww, hh) = wd.rect();
        p.frame(
            t.x(x as f32),
            t.y(y as f32),
            ww as f32 * z,
            hh as f32 * z,
            1.0,
            "primary.background",
            0.6,
        );
    }
    // 合わせ線（ほかの部品の端・真ん中にそろったとき）。
    for g in &ed.guides {
        match *g {
            (true, v) => p.fill(t.x(v), 0.0, 1.0, canvas.1, "#ff3ea5", 0.9),
            (false, v) => p.fill(0.0, t.y(v), canvas.0, 1.0, "#ff3ea5", 0.9),
        }
    }
    // 範囲で選ぶ。
    if let Some(((ax, ay), (bx, by))) = ed.marquee {
        let (x0, y0, x1, y1) = (ax.min(bx), ay.min(by), ax.max(bx), ay.max(by));
        p.fill(x0, y0, x1 - x0, y1 - y0, "primary.background", 0.12);
        p.frame(x0, y0, x1 - x0, y1 - y0, 1.0, "primary.background", 0.8);
    }
    // 置こうとしている部品の影。
    if let (Some(kind), Some((mx, my))) = (ed.placing, ed.mouse) {
        let (gx, gy) = t.gui_at(mx, my);
        let (w, h) = kind.default_size();
        p.fill(
            t.x(gx.floor()),
            t.y(gy.floor()),
            w as f32 * z,
            h as f32 * z,
            "primary.background",
            0.3,
        );
    }
    // 大きさの表示（左上の外）。
    p.text(
        t.x(0.0),
        t.y(0.0) - 18.0,
        12.0,
        "muted.foreground",
        &format!("{} × {}", s.width, s.height),
    );
    p
}

/// JSON の表示（Code・Split）。選んでいる部品の行を目立たせる。
pub fn code(ed: &Editor, json: &str, canvas: (f32, f32)) -> Paint {
    let mut p = Paint::default();
    const LH: f32 = 18.0;
    const SIZE: f32 = 12.5;
    p.fill(0.0, 0.0, canvas.0, canvas.1, "background", 1.0);
    let lines: Vec<&str> = json.lines().collect();
    let first = (ed.code_scroll / LH).floor().max(0.0) as usize;
    let rows = (canvas.1 / LH).ceil() as usize + 1;
    let ranges = widget_lines(json);
    for (i, line) in lines.iter().enumerate().skip(first).take(rows) {
        let y = i as f32 * LH - ed.code_scroll + 6.0;
        if ranges
            .iter()
            .any(|(id, a, b)| ed.selected.contains(id) && (*a..=*b).contains(&i))
        {
            p.fill(0.0, y - 2.0, canvas.0, LH, "selection.background", 0.6);
        }
        p.texts.push(TextLine {
            x: 48.0,
            y,
            size: SIZE,
            alpha: 1.0,
            spans: highlight(line),
        });
        p.text(8.0, y, SIZE, "muted.foreground", &format!("{:>4}", i + 1));
    }
    if ed.mode == Mode::Code || ed.mode == Mode::Split {
        p.fill(40.0, 0.0, 1.0, canvas.1, "border", 1.0);
    }
    p
}

/// 部品ごとの、JSON の中の行の範囲（`"id": "…"` を含む `{ … }`）。
pub fn widget_lines(json: &str) -> Vec<(String, usize, usize)> {
    let lines: Vec<&str> = json.lines().collect();
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut id = String::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        // 部品は 4 つ字下げの `{` で始まる（`to_string_pretty` の形）。
        if t == "{" && l.starts_with("    {") {
            start = Some(i);
            id.clear();
        } else if let Some(rest) = t.strip_prefix("\"id\": \"") {
            id = rest.trim_end_matches(',').trim_end_matches('"').to_string();
        } else if (t == "}" || t == "},")
            && l.starts_with("    }")
            && let Some(s) = start.take()
        {
            out.push((id.clone(), s, i));
        }
    }
    out
}

/// JSON の 1 行に色を付ける。
fn highlight(line: &str) -> Vec<TextSpan> {
    let mut out = Vec::new();
    let span = |t: &str, c: &str| TextSpan {
        text: t.to_string(),
        color: c.to_string(),
    };
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut buf = String::new();
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            if !buf.is_empty() {
                out.push(span(&buf, "highlight.syntax.punctuation"));
                buf.clear();
            }
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '"' {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let s: String = chars[i..(j + 1).min(chars.len())].iter().collect();
            let is_key = chars[(j + 1).min(chars.len())..].iter().find(|c| !c.is_whitespace()) == Some(&':');
            out.push(span(
                &s,
                if is_key {
                    "highlight.syntax.property"
                } else {
                    "highlight.syntax.string"
                },
            ));
            i = j + 1;
            continue;
        }
        if c.is_ascii_digit() || c == '-' {
            if !buf.is_empty() {
                out.push(span(&buf, "highlight.syntax.punctuation"));
                buf.clear();
            }
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || matches!(chars[j], '-' | '.')) {
                j += 1;
            }
            out.push(span(&chars[i..j].iter().collect::<String>(), "highlight.syntax.number"));
            i = j;
            continue;
        }
        if line[line.char_indices().nth(i).map_or(0, |x| x.0)..].starts_with("true")
            || line[line.char_indices().nth(i).map_or(0, |x| x.0)..].starts_with("false")
            || line[line.char_indices().nth(i).map_or(0, |x| x.0)..].starts_with("null")
        {
            if !buf.is_empty() {
                out.push(span(&buf, "highlight.syntax.punctuation"));
                buf.clear();
            }
            let n = if chars[i] == 'f' { 5 } else { 4 };
            out.push(span(
                &chars[i..i + n].iter().collect::<String>(),
                "highlight.syntax.boolean",
            ));
            i += n;
            continue;
        }
        buf.push(c);
        i += 1;
    }
    if !buf.is_empty() {
        out.push(span(&buf, "highlight.syntax.punctuation"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_widget_lines_and_colors() {
        let s = Screen::new("x");
        let json = s.to_json();
        let r = widget_lines(&json);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, "inventory");
        let spans = highlight("    \"x\": 7,");
        assert_eq!(spans[1].color, "highlight.syntax.property");
        assert_eq!(spans[3].text, "7");
        assert_eq!(
            texture_path("my:gui/a").as_deref(),
            Some("assets/my/textures/gui/a.png")
        );
        assert_eq!(
            texture_path("gui/a").as_deref(),
            Some("assets/minecraft/textures/gui/a.png")
        );
        assert_eq!(clip(Direction::Up, 14.0, 14.0, 0.5), (0.0, 7.0, 14.0, 7.0));
    }
}
