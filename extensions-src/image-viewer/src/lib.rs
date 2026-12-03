//! 公式の画像ビューア。画像のファイルをエディタのタブで開く（API 1.5.0 の Custom Editor）。
//!
//! - 拡大はドット絵のために色をぼかさない（1 倍以上）。全体を表示するときは整数倍に合わせる。
//! - Ctrl＋ホイールで、マウスの下を中心に拡大・縮小。ホイールとドラッグで動かす。
//! - ピクセルの格子、テクスチャの単位（16 など）の格子、下に敷くもの（市松・暗い・明るい）。
//! - ステータスバー: 大きさ・ファイルの大きさ・倍率・マウスの下の座標と色（押すとコピー）。
//! - 同じ名前の `.png.mcmeta` があれば、Minecraft のアニメーションを再生する（コマ送りも）。
//!
//! `build.sh` で WASM にして extensions/nucleus.image-viewer/ に置く。

use std::{cell::RefCell, collections::HashMap};

use nucleus_extension_api::{
    Extension, WorkspaceEvent, export_extension, host,
    ui::{
        ButtonVariant, CanvasEvent, DrawRect, El, PointerKind, Size, Tone, UiEvent, button, canvas, canvas_image,
        canvas_input, canvas_options, h_stack, image_draw, rect, text, v_stack,
    },
};

mod anim;
mod view;

use anim::Animation;
use view::{Background, View};

const CANVAS: &str = "canvas";

/// 読み込んだ画像。
struct Picture {
    width: u32,
    height: u32,
    /// 色を読むための RGBA（1 コマ目）。
    rgba: Vec<u8>,
    bytes: usize,
    /// 中身が変わると変わる（描き直しのため）。
    version: u64,
    format: &'static str,
    anim: Option<Animation>,
    /// `.mcmeta` を読めなかったときの理由。
    anim_error: Option<String>,
}

/// 開いているタブ 1 つ。
struct Tab {
    path: String,
    picture: Result<Picture, String>,
    view: View,
    /// アニメーションの再生。
    playing: bool,
    /// 再生している順番の位置と、そのコマの残りの tick。
    step: usize,
    left: u32,
    /// マウスの下の画素（表示しているコマの中の座標）。外へ出ても残す（ステータスバーの色を押せるように）。
    hover: Option<(u32, u32)>,
    /// マウスが画像の上にある（画素の枠を描く）。
    inside: bool,
    /// ドラッグを始めたときのマウスの位置と、そのときの中心。
    drag: Option<((f32, f32), (f32, f32))>,
}

#[derive(Default)]
struct State {
    /// `<view>@<path>` ごと。
    tabs: HashMap<String, Tab>,
    /// 前に出ているタブ。
    active: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// FNV-1a（中身が変わったかを見るだけ）。
fn hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn format_name(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "PNG",
        "jpg" | "jpeg" => "JPEG",
        "gif" => "GIF",
        "webp" => "WebP",
        "bmp" => "BMP",
        "ico" => "ICO",
        _ => "Image",
    }
}

fn load(path: &str) -> Result<Picture, String> {
    let bytes = host::read_binary(path)?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("画像を読めない: {e}"))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    let (anim, anim_error) = if path.to_ascii_lowercase().ends_with(".png") {
        match host::read_file(&format!("{path}.mcmeta")) {
            Ok(text) => match anim::parse(&text, width, height) {
                Ok(a) => (a, None),
                Err(e) => (None, Some(e)),
            },
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };
    Ok(Picture {
        width,
        height,
        rgba: rgba.into_raw(),
        bytes: bytes.len(),
        version: hash(&bytes),
        format: format_name(path),
        anim,
        anim_error,
    })
}

impl Picture {
    /// 表示する大きさ（アニメーションなら 1 コマ）。
    fn shown(&self) -> (u32, u32) {
        match &self.anim {
            Some(a) => (a.frame_w, a.frame_h),
            None => (self.width, self.height),
        }
    }

    fn color(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba.get(i..i + 4).map(|p| [p[0], p[1], p[2], p[3]])
    }
}

impl Tab {
    fn open(key: &str) -> Tab {
        let path = key.split_once('@').map_or(key, |(_, p)| p).to_string();
        let picture = load(&path);
        let mut tab = Tab {
            path,
            picture,
            view: View::default(),
            playing: false,
            step: 0,
            left: 0,
            hover: None,
            inside: false,
            drag: None,
        };
        tab.reset_animation();
        tab
    }

    fn reset_animation(&mut self) {
        let anim = self.picture.as_ref().ok().and_then(|p| p.anim.as_ref());
        self.step = 0;
        self.left = anim.map_or(0, |a| a.frames[0].1);
        self.playing = anim.is_some_and(|a| a.frames.len() > 1);
    }

    /// 表示しているコマの、画像の中の左上。
    fn frame_origin(&self) -> (u32, u32) {
        match self.picture.as_ref().ok().and_then(|p| p.anim.as_ref()) {
            Some(a) => a.origin(a.frames[self.step.min(a.frames.len() - 1)].0),
            None => (0, 0),
        }
    }

    fn shown(&self) -> (u32, u32) {
        self.picture.as_ref().map_or((1, 1), Picture::shown)
    }

    /// 外で書き換わっていたら読み直す（見ている場所はそのまま）。
    fn reload_if_changed(&mut self) -> bool {
        let Ok(bytes) = host::read_binary(&self.path) else {
            return false;
        };
        let now = hash(&bytes);
        if self.picture.as_ref().is_ok_and(|p| p.version == now) {
            return false;
        }
        self.picture = load(&self.path);
        self.reset_animation();
        true
    }

    /// 1 tick（50 ms）進める。
    fn tick(&mut self) {
        let Some(a) = self.picture.as_ref().ok().and_then(|p| p.anim.as_ref()) else {
            return;
        };
        if self.left > 1 {
            self.left -= 1;
            return;
        }
        self.step = (self.step + 1) % a.frames.len();
        self.left = a.frames[self.step].1;
    }

    /// コマ送り（`delta` は ±1）。止める。
    fn step_by(&mut self, delta: i32) {
        let Some(a) = self.picture.as_ref().ok().and_then(|p| p.anim.as_ref()) else {
            return;
        };
        let n = a.frames.len() as i32;
        self.step = (self.step as i32 + delta).rem_euclid(n) as usize;
        self.left = a.frames[self.step].1;
        self.playing = false;
    }
}

fn human_size(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.1} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// ステータスバーを、前に出ているタブの内容にする。
fn update_status(s: &State) {
    let Some(tab) = s.active.as_ref().and_then(|k| s.tabs.get(k)) else {
        host::set_status(&[]);
        return;
    };
    let item = |key: &str, text: String, tooltip: Option<&str>, icon: Option<&str>| host::StatusItem {
        key: key.into(),
        text,
        tooltip: tooltip.map(Into::into),
        icon: icon.map(Into::into),
    };
    let Ok(p) = &tab.picture else {
        host::set_status(&[]);
        return;
    };
    let mut items = vec![
        item("size", format!("{} × {}", p.width, p.height), Some("Image size (pixels)"), Some("image")),
        item("bytes", human_size(p.bytes), Some(p.format), None),
        item("zoom", tab.view.zoom_label(), Some("Zoom (click: zoom to fit)"), Some("zoom-in")),
    ];
    if let Some((x, y)) = tab.hover {
        let (ox, oy) = tab.frame_origin();
        if let Some([r, g, b, a]) = p.color(ox + x, oy + y) {
            items.push(item("pos", format!("{x}, {y}"), Some("Pixel under the cursor"), Some("crosshair")));
            items.push(item(
                "color",
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
                Some("Color under the cursor (click to copy)"),
                Some("pipette"),
            ));
        }
    }
    host::set_status(&items);
}

/// 前に出ているタブで何かする（コマンド用）。
fn on_active(f: impl FnOnce(&mut Tab)) {
    with(|s| {
        let Some(key) = s.active.clone() else { return };
        if let Some(tab) = s.tabs.get_mut(&key) {
            f(tab);
        }
        update_status(s);
    });
}

struct ImageViewer;

impl Extension for ImageViewer {
    fn run_command(id: String) -> Result<(), String> {
        match id.as_str() {
            "image-viewer.zoom-in" => on_active(|t| {
                let size = t.shown();
                t.view.zoom_step(1, None, size)
            }),
            "image-viewer.zoom-out" => on_active(|t| {
                let size = t.shown();
                t.view.zoom_step(-1, None, size)
            }),
            "image-viewer.fit" => on_active(|t| {
                let size = t.shown();
                t.view.fit(size)
            }),
            "image-viewer.actual-size" => on_active(|t| {
                let size = t.shown();
                t.view.set_zoom(1.0, None, size)
            }),
            "image-viewer.toggle-grid" => on_active(|t| t.view.grid = !t.view.grid),
            _ => return Err(format!("unknown command `{id}`")),
        }
        Ok(())
    }

    fn on_event(event: WorkspaceEvent) {
        // 外で書き換えられた画像を読み直す（保存したとき・ウィンドウに戻ったとき）。
        let check = match &event {
            WorkspaceEvent::FileSaved(p) => Some(p.clone()),
            WorkspaceEvent::WindowFocused => None,
            WorkspaceEvent::RootChanged(_) => return,
        };
        with(|s| {
            for tab in s.tabs.values_mut() {
                let saved = check
                    .as_deref()
                    .is_none_or(|p| p == tab.path || p == format!("{}.mcmeta", tab.path));
                if saved {
                    tab.reload_if_changed();
                }
            }
            update_status(s);
        });
    }

    fn handle_ui_event(view: String, key: String, event: UiEvent) -> Result<(), String> {
        if view == "$status" {
            if key == "color" {
                with(|s| {
                    let tab = s.active.as_ref().and_then(|k| s.tabs.get(k))?;
                    let p = tab.picture.as_ref().ok()?;
                    let (x, y) = tab.hover?;
                    let (ox, oy) = tab.frame_origin();
                    let [r, g, b, a] = p.color(ox + x, oy + y)?;
                    host::copy_text(&format!("#{r:02x}{g:02x}{b:02x}{a:02x}"));
                    Some(())
                });
            } else if key == "zoom" {
                on_active(|t| {
                    let size = t.shown();
                    t.view.fit(size)
                });
            }
            return Ok(());
        }
        with(|s| {
            match key.as_str() {
                "$tab" => {
                    if let UiEvent::Toggle(true) = event {
                        s.active = Some(view.clone());
                        s.tabs.entry(view.clone()).or_insert_with(|| Tab::open(&view));
                    } else if s.active.as_deref() == Some(view.as_str()) {
                        s.active = None;
                    }
                }
                "$closed" => {
                    s.tabs.remove(&view);
                    if s.active.as_deref() == Some(view.as_str()) {
                        s.active = None;
                    }
                }
                _ => {
                    let tab = s.tabs.entry(view.clone()).or_insert_with(|| Tab::open(&view));
                    handle(tab, &view, &key, event);
                }
            }
            update_status(s);
        });
        Ok(())
    }

    fn render(view: String) -> El {
        with(|s| {
            let tab = s.tabs.entry(view.clone()).or_insert_with(|| Tab::open(&view));
            if tab.playing {
                // 再生中は次のコマを頼む（待っているものがあれば Nucleus が重ねない）。
                host::set_timer(&view, 50);
            }
            render(tab)
        })
    }
}

/// タブの中の操作。
fn handle(tab: &mut Tab, view: &str, key: &str, event: UiEvent) {
    let size = tab.shown();
    match (key, event) {
        ("$timer", _) => {
            if tab.playing {
                tab.tick();
                host::set_timer(view, 50);
            }
        }
        ("fit", UiEvent::Click) => tab.view.fit(size),
        ("actual", UiEvent::Click) => tab.view.set_zoom(1.0, None, size),
        ("zoom-in", UiEvent::Click) => tab.view.zoom_step(1, None, size),
        ("zoom-out", UiEvent::Click) => tab.view.zoom_step(-1, None, size),
        ("grid", UiEvent::Click) => tab.view.grid = !tab.view.grid,
        ("tiles", UiEvent::Click) => tab.view.tiles = !tab.view.tiles,
        ("background", UiEvent::Click) => tab.view.background = tab.view.background.next(),
        ("play", UiEvent::Click) => {
            tab.playing = !tab.playing;
            if tab.playing {
                host::set_timer(view, 50);
            }
        }
        ("prev", UiEvent::Click) => tab.step_by(-1),
        ("next", UiEvent::Click) => tab.step_by(1),
        ("reload", UiEvent::Click) => {
            tab.picture = load(&tab.path);
            tab.reset_animation();
        }
        (CANVAS, UiEvent::Pointer(p)) => match p.kind {
            PointerKind::Down => tab.drag = Some(((p.x, p.y), tab.view.center)),
            PointerKind::Drag => {
                if let Some((start, center)) = tab.drag {
                    tab.view.pan_from(center, (p.x - start.0, p.y - start.1), size);
                }
            }
            PointerKind::Up => tab.drag = None,
        },
        (CANVAS, UiEvent::Change(json)) => match CanvasEvent::parse(&json) {
            Some(CanvasEvent::Resize { width, height }) => tab.view.resize((width, height), size),
            Some(CanvasEvent::Wheel {
                x, y, dx, dy, ctrl, ..
            }) => {
                if ctrl {
                    tab.view.zoom_wheel(dy, (x, y), size);
                } else {
                    tab.view.pan_by((dx, dy), size);
                }
            }
            Some(CanvasEvent::Move { x, y }) => {
                let p = tab.view.pixel_at((x, y), size);
                tab.inside = p.is_some();
                if p.is_some() {
                    tab.hover = p;
                }
            }
            Some(CanvasEvent::Leave) => tab.inside = false,
            Some(CanvasEvent::Key { key, .. }) => match key.as_str() {
                "+" | "=" => tab.view.zoom_step(1, None, size),
                "-" => tab.view.zoom_step(-1, None, size),
                "0" => tab.view.fit(size),
                "1" => tab.view.set_zoom(1.0, None, size),
                "g" => tab.view.grid = !tab.view.grid,
                "space" => {
                    tab.playing = !tab.playing;
                    if tab.playing {
                        host::set_timer(view, 50);
                    }
                }
                "left" | "," => tab.step_by(-1),
                "right" | "." => tab.step_by(1),
                _ => {}
            },
            _ => {}
        },
        _ => {}
    }
}

fn tool(key: &str, icon: &str, tooltip: &str, on: bool) -> El {
    button(key)
        .icon(icon)
        .tooltip(tooltip)
        .variant(if on { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
}

fn render(tab: &mut Tab) -> El {
    let picture = match &tab.picture {
        Ok(p) => p,
        Err(e) => {
            return v_stack()
                .grow()
                .padding(Size::Lg)
                .gap(Size::Sm)
                .child(text(format!("Cannot show {}", tab.path)).bold())
                .child(text(e.clone()).tone(Tone::Danger))
                .child(h_stack().child(button("reload").label("Retry").icon("refresh-cw")));
        }
    };
    let (sw, sh) = picture.shown();
    let v = &tab.view;
    let mut bar = h_stack()
        .gap(Size::Xs)
        .padding(Size::Xs)
        .child(tool("fit", "maximize", "Zoom to fit (0)", v.fit))
        .child(button("actual").label("1:1").tooltip("Actual size (1)").variant(ButtonVariant::Ghost))
        .child(tool("zoom-out", "zoom-out", "Zoom out (-)", false))
        .child(text(v.zoom_label()).tone(Tone::Muted).mono())
        .child(tool("zoom-in", "zoom-in", "Zoom in (+)", false))
        .child(text("|").tone(Tone::Muted))
        .child(tool("grid", "grid-3x3", "Pixel grid (G)", v.grid))
        .child(tool("tiles", "layout-grid", "Tile grid (16 px or one animation frame)", v.tiles))
        .child(tool("background", v.background.icon(), v.background.label(), false));
    if let Some(a) = &picture.anim {
        bar = bar
            .child(text("|").tone(Tone::Muted))
            .child(tool("prev", "step-back", "Previous frame (←)", false))
            .child(tool(
                "play",
                if tab.playing { "pause" } else { "play" },
                "Play / pause (Space)",
                tab.playing,
            ))
            .child(tool("next", "step-forward", "Next frame (→)", false))
            .child(
                text(format!(
                    "frame {} / {}  ({} ticks)",
                    tab.step + 1,
                    a.frames.len(),
                    a.frames[tab.step.min(a.frames.len() - 1)].1
                ))
                .tone(Tone::Muted)
                .size(Size::Xs),
            );
    }
    if let Some(e) = &picture.anim_error {
        bar = bar.child(text(e.clone()).tone(Tone::Warning).size(Size::Xs));
    }

    // 画像（下）と、その上の格子・印（四角形）。
    let (ox, oy) = tab.frame_origin();
    let (x, y, w, h) = v.dest((sw, sh));
    let mut img = image_draw(tab.path.clone(), x, y, w, h);
    img.pixelated = v.zoom >= 1.0;
    img.background = v.background.key().into();
    img.version = picture.version;
    if picture.anim.is_some() {
        (img.src_x, img.src_y, img.src_width, img.src_height) = (ox as f32, oy as f32, sw as f32, sh as f32);
    }
    canvas_image(CANVAS, &[img]);
    let mut opts = canvas_input();
    opts.wheel = true;
    opts.hover = true;
    opts.keys = true;
    opts.cursor = if tab.drag.is_some() { "grabbing" } else { "grab" }.into();
    canvas_options(CANVAS, &opts);
    let mut rects: Vec<DrawRect> = Vec::new();
    if v.grid && v.zoom >= 6.0 {
        grid_lines(&mut rects, v, (sw, sh), 1, "#80808059");
    }
    if v.tiles {
        let tile = picture.anim.as_ref().map_or(16, |a| a.frame_w.min(a.frame_h)).max(1);
        if v.zoom * tile as f32 >= 6.0 {
            grid_lines(&mut rects, v, (sw, sh), tile, "#3b82f6b3");
        }
    }
    if let Some((hx, hy)) = tab.hover
        && tab.inside
        && v.zoom >= 4.0
    {
        let (px, py) = (x + hx as f32 * v.zoom, y + hy as f32 * v.zoom);
        let z = v.zoom;
        for (rx, ry, rw, rh) in [(px, py, z, 1.0), (px, py + z - 1.0, z, 1.0), (px, py, 1.0, z), (px + z - 1.0, py, 1.0, z)] {
            rects.push(rect(rx, ry, rw, rh, "#ffffff", 0.9));
        }
    }
    v_stack()
        .grow()
        .child(bar)
        .child(v_stack().grow().child(canvas(CANVAS, 0.0, rects)))
}

/// `step` 画素ごとの縦と横の線（見えているところだけ）。
fn grid_lines(out: &mut Vec<DrawRect>, v: &View, (sw, sh): (u32, u32), step: u32, color: &str) {
    let (x, y, w, h) = v.dest((sw, sh));
    let (cw, ch) = v.canvas;
    let (left, top) = (x.max(0.0), y.max(0.0));
    let (right, bottom) = ((x + w).min(cw), (y + h).min(ch));
    if right <= left || bottom <= top {
        return;
    }
    let z = v.zoom;
    let first = |from: f32, origin: f32| (((from - origin) / z / step as f32).floor().max(0.0) as u32) * step;
    let mut i = first(left, x);
    while i <= sw {
        let lx = (x + i as f32 * z).round();
        if lx > right {
            break;
        }
        if lx >= left {
            out.push(rect(lx, top, 1.0, bottom - top, color, 1.0));
        }
        i += step;
    }
    let mut j = first(top, y);
    while j <= sh {
        let ly = (y + j as f32 * z).round();
        if ly > bottom {
            break;
        }
        if ly >= top {
            out.push(rect(left, ly, right - left, 1.0, color, 1.0));
        }
        j += step;
    }
}

impl Background {
    fn key(self) -> &'static str {
        match self {
            Background::Checker => "checker",
            Background::Dark => "#1e1e1e",
            Background::Light => "#ffffff",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Background::Checker => "grid-2x2",
            Background::Dark => "moon",
            Background::Light => "sun",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Background::Checker => "Background: checkerboard (click to change)",
            Background::Dark => "Background: dark (click to change)",
            Background::Light => "Background: light (click to change)",
        }
    }
}

export_extension!(ImageViewer);
