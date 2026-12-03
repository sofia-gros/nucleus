//! 拡張機能の canvas に描く画像（1.5.0 の `canvas-image`）。
//!
//! ファイルはホスト（リモートのときは相手）から読み、背景で画像にして、パスと版ごとにとっておく。
//! ドット絵のために、`pixelated` は 1 画素ずつ四角で描く（gpui の画像は線形でぼかして引き伸ばすため）。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    App, Bounds, Context, Corners, Global, Hsla, Image, ImageFormat, Pixels, RenderImage, Window, fill, point, px, size,
};
use remote::RemoteExt as _;

use extension_host::ui::CanvasImage;

/// とっておく画像の数（超えたら古いものから捨てる）。
const MAX_CACHED: usize = 48;
/// 読む画像の大きさの上限。
const MAX_FILE: u64 = 64 << 20;
/// 1 画素ずつ描く四角の数の上限（超えたら、ぼかしてでも 1 枚の画像として描く）。
const MAX_QUADS: usize = 120_000;

enum Slot {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

struct Entry {
    version: u64,
    slot: Slot,
    used: u64,
}

#[derive(Default)]
struct ImageCache {
    map: HashMap<PathBuf, Entry>,
    clock: u64,
}

impl Global for ImageCache {}

/// 画像の形式（拡張子から）。
fn format_of(path: &Path) -> Option<ImageFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        "ico" => ImageFormat::Ico,
        _ => return None,
    })
}

/// 描ける画像を返す。まだなら読み始めて None（読み終わったら `T` を描き直す）。
pub(crate) fn get<T: 'static>(path: &Path, version: u64, cx: &mut Context<T>) -> Option<Arc<RenderImage>> {
    let cache = cx.default_global::<ImageCache>();
    cache.clock += 1;
    let clock = cache.clock;
    if let Some(e) = cache.map.get_mut(path)
        && e.version == version
    {
        e.used = clock;
        return match &e.slot {
            Slot::Ready(img) => Some(img.clone()),
            Slot::Loading | Slot::Failed => None,
        };
    }
    let old = cache.map.insert(
        path.to_path_buf(),
        Entry {
            version,
            slot: Slot::Loading,
            used: clock,
        },
    );
    let mut dropped: Vec<Arc<RenderImage>> = Vec::new();
    if let Some(Entry {
        slot: Slot::Ready(img), ..
    }) = old
    {
        dropped.push(img);
    }
    if cache.map.len() > MAX_CACHED {
        let mut by_age: Vec<(u64, PathBuf)> = cache.map.iter().map(|(p, e)| (e.used, p.clone())).collect();
        by_age.sort();
        for (_, p) in by_age.into_iter().take(cache.map.len() - MAX_CACHED) {
            if let Some(Entry {
                slot: Slot::Ready(img), ..
            }) = cache.map.remove(&p)
            {
                dropped.push(img);
            }
        }
    }
    for img in dropped {
        cx.drop_image(img, None);
    }
    let Some(format) = format_of(path) else {
        set(path, version, Slot::Failed, cx);
        return None;
    };
    let client = cx.remote();
    let svg = cx.svg_renderer();
    let path = path.to_path_buf();
    let read = {
        let path = path.clone();
        async move { client.read_file(&path, MAX_FILE).await.map_err(|e| e.to_string()) }
    };
    cx.spawn(async move |this, cx| {
        let slot = match read.await {
            Ok(bytes) => {
                let decode = cx
                    .background_executor()
                    .spawn(async move { Image::from_bytes(format, bytes).to_image_data(svg) })
                    .await;
                match decode {
                    Ok(img) => Slot::Ready(img),
                    Err(e) => {
                        log::info!("画像を読めない {}: {e}", path.display());
                        Slot::Failed
                    }
                }
            }
            Err(e) => {
                log::info!("画像のファイルを読めない {}: {e}", path.display());
                Slot::Failed
            }
        };
        this.update(cx, |_, cx| {
            set(&path, version, slot, cx);
            cx.refresh_windows();
        })
        .ok();
    })
    .detach();
    None
}

fn set(path: &Path, version: u64, slot: Slot, cx: &mut App) {
    let cache = cx.default_global::<ImageCache>();
    if let Some(e) = cache.map.get_mut(path)
        && e.version == version
    {
        e.slot = slot;
    }
}

/// 透明なところの市松模様の 2 色。
pub(crate) fn checker_colors(cx: &App) -> (Hsla, Hsla) {
    let dark = cx.global::<theme::ActiveTheme>().resolved.mode == theme::Mode::Dark;
    let (a, b) = if dark { (0x2a, 0x36) } else { (0xff, 0xe4) };
    (gray(a), gray(b))
}

#[allow(clippy::disallowed_types)]
fn gray(v: u8) -> Hsla {
    let c = v as f32 / 255.;
    gpui_kit::Rgba {
        r: c,
        g: c,
        b: c,
        a: 1.,
    }
    .into()
}

/// 1 つの画像を canvas（`bounds`）に描く。
pub(crate) fn paint(
    bounds: Bounds<Pixels>,
    d: &CanvasImage,
    img: Option<&Arc<RenderImage>>,
    checker: (Hsla, Hsla),
    background: Hsla,
    window: &mut Window,
) {
    let dest = Bounds::new(
        bounds.origin + point(px(d.x), px(d.y)),
        size(px(d.width.max(0.)), px(d.height.max(0.))),
    );
    let visible = dest.intersect(&bounds);
    if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
        return;
    }
    let alpha = d.alpha.clamp(0., 1.);
    match d.background.as_str() {
        "" => {}
        "checker" => paint_checker(dest, visible, checker, alpha, window),
        _ => window.paint_quad(fill(visible, background.opacity(alpha))),
    }
    let Some(img) = img else { return };
    let s = img.size(0);
    let (iw, ih) = (s.width.0.max(0) as f32, s.height.0.max(0) as f32);
    if iw < 1. || ih < 1. {
        return;
    }
    let [mut sx, mut sy, mut sw, mut sh] = d.src;
    if sw <= 0. || sh <= 0. {
        (sx, sy, sw, sh) = (0., 0., iw, ih);
    }
    let (scale_x, scale_y) = (d.width / sw, d.height / sh);
    if !(scale_x.is_finite() && scale_y.is_finite()) || scale_x <= 0. || scale_y <= 0. {
        return;
    }
    if d.pixelated
        && paint_pixels(
            dest,
            visible,
            img,
            (iw, ih),
            [sx, sy, sw, sh],
            (scale_x, scale_y),
            alpha,
            window,
        )
    {
        return;
    }
    let image_bounds = Bounds::new(
        dest.origin - point(px(sx * scale_x), px(sy * scale_y)),
        size(px(iw * scale_x), px(ih * scale_y)),
    );
    let _ = window.paint_image(visible, image_bounds, Corners::default(), img.clone(), 0, false);
}

fn paint_checker(dest: Bounds<Pixels>, visible: Bounds<Pixels>, (a, b): (Hsla, Hsla), alpha: f32, window: &mut Window) {
    const CELL: f32 = 8.;
    window.paint_quad(fill(visible, a.opacity(alpha)));
    let ox = f32::from(dest.origin.x);
    let oy = f32::from(dest.origin.y);
    let (vx0, vy0) = (f32::from(visible.origin.x), f32::from(visible.origin.y));
    let (vx1, vy1) = (
        vx0 + f32::from(visible.size.width),
        vy0 + f32::from(visible.size.height),
    );
    let c0 = ((vx0 - ox) / CELL).floor() as i64;
    let c1 = ((vx1 - ox) / CELL).ceil() as i64;
    let r0 = ((vy0 - oy) / CELL).floor() as i64;
    let r1 = ((vy1 - oy) / CELL).ceil() as i64;
    for r in r0..r1 {
        for c in c0..c1 {
            if (r + c) % 2 == 0 {
                continue;
            }
            let cell = Bounds::new(
                point(px(ox + c as f32 * CELL), px(oy + r as f32 * CELL)),
                size(px(CELL), px(CELL)),
            )
            .intersect(&visible);
            if cell.size.width > px(0.) && cell.size.height > px(0.) {
                window.paint_quad(fill(cell, b.opacity(alpha)));
            }
        }
    }
}

/// 見えている画素を 1 つずつ四角で描く（横に同じ色が続けば 1 つにまとめる）。多すぎれば false。
#[allow(clippy::too_many_arguments, clippy::disallowed_types)]
fn paint_pixels(
    dest: Bounds<Pixels>,
    visible: Bounds<Pixels>,
    img: &Arc<RenderImage>,
    (iw, ih): (f32, f32),
    [sx, sy, sw, sh]: [f32; 4],
    (scale_x, scale_y): (f32, f32),
    alpha: f32,
    window: &mut Window,
) -> bool {
    let Some(bytes) = img.as_bytes(0) else { return false };
    let ox = f32::from(dest.origin.x);
    let oy = f32::from(dest.origin.y);
    let (vx0, vy0) = (f32::from(visible.origin.x), f32::from(visible.origin.y));
    let (vx1, vy1) = (
        vx0 + f32::from(visible.size.width),
        vy0 + f32::from(visible.size.height),
    );
    let x0 = (sx + (vx0 - ox) / scale_x).floor().max(sx.floor()).max(0.) as usize;
    let x1 = (sx + (vx1 - ox) / scale_x).ceil().min((sx + sw).ceil()).min(iw) as usize;
    let y0 = (sy + (vy0 - oy) / scale_y).floor().max(sy.floor()).max(0.) as usize;
    let y1 = (sy + (vy1 - oy) / scale_y).ceil().min((sy + sh).ceil()).min(ih) as usize;
    if x1 <= x0 || y1 <= y0 {
        return true;
    }
    if (x1 - x0) * (y1 - y0) > MAX_QUADS {
        return false;
    }
    let stride = iw as usize * 4;
    if bytes.len() < stride * ih as usize {
        return false;
    }
    // 画素の境目を画面の画素に合わせる（隙間や重なりの線が出ないように）。
    let sf = window.scale_factor();
    let snap = |v: f32| (v * sf).round() / sf;
    let edge_x = |x: usize| snap(ox + (x as f32 - sx) * scale_x);
    let edge_y = |y: usize| snap(oy + (y as f32 - sy) * scale_y);
    window.with_content_mask(Some(gpui_kit::ContentMask { bounds: visible }), |window| {
        for y in y0..y1 {
            let (top, bottom) = (edge_y(y), edge_y(y + 1));
            if bottom <= top {
                continue;
            }
            let row = &bytes[y * stride..(y + 1) * stride];
            let mut x = x0;
            while x < x1 {
                let px_at = |x: usize| -> [u8; 4] { [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]] };
                let color = px_at(x);
                let mut end = x + 1;
                while end < x1 && px_at(end) == color {
                    end += 1;
                }
                let [b, g, r, a] = color;
                if a != 0 {
                    let (left, right) = (edge_x(x), edge_x(end));
                    if right > left {
                        let c: Hsla = gpui_kit::Rgba {
                            r: r as f32 / 255.,
                            g: g as f32 / 255.,
                            b: b as f32 / 255.,
                            a: a as f32 / 255. * alpha,
                        }
                        .into();
                        window.paint_quad(fill(
                            Bounds::new(point(px(left), px(top)), size(px(right - left), px(bottom - top))),
                            c,
                        ));
                    }
                }
                x = end;
            }
        }
    });
    true
}
