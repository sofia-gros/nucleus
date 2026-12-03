//! 見ている場所と倍率。画面の中心に来る画像の点（画素の座標）と倍率で持つ。

/// 倍率の段（拡大・縮小のボタンとキー）。
const STEPS: &[f32] = &[
    0.05, 0.1, 0.25, 0.5, 0.75, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0,
];
const MIN: f32 = 0.02;
const MAX: f32 = 256.0;
/// 全体を表示するときの周りの余白（px）。
const MARGIN: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Background {
    #[default]
    Checker,
    Dark,
    Light,
}

impl Background {
    pub fn next(self) -> Background {
        match self {
            Background::Checker => Background::Dark,
            Background::Dark => Background::Light,
            Background::Light => Background::Checker,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    /// 全体を表示している（canvas の大きさが変わると合わせ直す）。
    pub fit: bool,
    /// canvas の中心に来る、画像の点。
    pub center: (f32, f32),
    /// canvas の大きさ（px）。
    pub canvas: (f32, f32),
    pub grid: bool,
    pub tiles: bool,
    pub background: Background,
}

impl Default for View {
    fn default() -> Self {
        View {
            zoom: 1.0,
            fit: true,
            center: (0.0, 0.0),
            canvas: (0.0, 0.0),
            grid: false,
            tiles: false,
            background: Background::Checker,
        }
    }
}

impl View {
    pub fn zoom_label(&self) -> String {
        let pct = self.zoom * 100.0;
        if pct >= 10.0 {
            format!("{pct:.0}%")
        } else {
            format!("{pct:.1}%")
        }
    }

    /// 画像を置く場所と大きさ（canvas の中の px）。
    pub fn dest(&self, (w, h): (u32, u32)) -> (f32, f32, f32, f32) {
        let (cw, ch) = self.canvas;
        let x = cw / 2.0 - self.center.0 * self.zoom;
        let y = ch / 2.0 - self.center.1 * self.zoom;
        // 整数倍のときは画面の画素に合わせる（格子と画素がずれないように）。
        (x.round(), y.round(), w as f32 * self.zoom, h as f32 * self.zoom)
    }

    /// 全体が入る倍率（1 倍より大きければ整数倍）。
    fn fit_zoom(&self, (w, h): (u32, u32)) -> f32 {
        let (cw, ch) = self.canvas;
        if cw <= 0.0 || ch <= 0.0 || w == 0 || h == 0 {
            return 1.0;
        }
        let z = ((cw - MARGIN * 2.0).max(16.0) / w as f32).min((ch - MARGIN * 2.0).max(16.0) / h as f32);
        if z >= 1.0 { z.floor().min(MAX) } else { z.max(MIN) }
    }

    pub fn fit(&mut self, size: (u32, u32)) {
        self.fit = true;
        self.zoom = self.fit_zoom(size);
        self.center = (size.0 as f32 / 2.0, size.1 as f32 / 2.0);
    }

    pub fn resize(&mut self, canvas: (f32, f32), size: (u32, u32)) {
        self.canvas = canvas;
        if self.fit {
            self.fit(size);
        } else {
            self.clamp(size);
        }
    }

    /// 倍率を変える。`anchor`（canvas の中の点）の下の画像の点は動かさない（なければ中心）。
    pub fn set_zoom(&mut self, zoom: f32, anchor: Option<(f32, f32)>, size: (u32, u32)) {
        let zoom = zoom.clamp(MIN, MAX);
        let (cw, ch) = self.canvas;
        let anchor = anchor.unwrap_or((cw / 2.0, ch / 2.0));
        let (ax, ay) = (anchor.0 - cw / 2.0, anchor.1 - ch / 2.0);
        let point = (self.center.0 + ax / self.zoom, self.center.1 + ay / self.zoom);
        self.zoom = zoom;
        self.center = (point.0 - ax / zoom, point.1 - ay / zoom);
        self.fit = false;
        self.clamp(size);
    }

    /// 1 段大きく（`dir` > 0）・小さく。
    pub fn zoom_step(&mut self, dir: i32, anchor: Option<(f32, f32)>, size: (u32, u32)) {
        let z = self.zoom;
        let next = if dir > 0 {
            STEPS.iter().copied().find(|s| *s > z * 1.001).unwrap_or(MAX)
        } else {
            STEPS.iter().rev().copied().find(|s| *s < z / 1.001).unwrap_or(MIN)
        };
        self.set_zoom(next, anchor, size);
    }

    /// Ctrl＋ホイール。上へ回すと拡大。
    pub fn zoom_wheel(&mut self, dy: f32, anchor: (f32, f32), size: (u32, u32)) {
        if dy == 0.0 {
            return;
        }
        // トラックパッドの細かい動きは倍率を少しずつ、マウスのホイールは 1 段ずつ。
        if dy.abs() < 10.0 {
            let z = self.zoom * (1.0 + dy * 0.01);
            self.set_zoom(z, Some(anchor), size);
        } else {
            self.zoom_step(if dy > 0.0 { 1 } else { -1 }, Some(anchor), size);
        }
    }

    pub fn pan_by(&mut self, (dx, dy): (f32, f32), size: (u32, u32)) {
        self.center = (self.center.0 - dx / self.zoom, self.center.1 - dy / self.zoom);
        self.fit = false;
        self.clamp(size);
    }

    /// ドラッグ: 始めたときの中心から、マウスが動いた分だけ動かす。
    pub fn pan_from(&mut self, center: (f32, f32), (dx, dy): (f32, f32), size: (u32, u32)) {
        self.center = (center.0 - dx / self.zoom, center.1 - dy / self.zoom);
        self.fit = false;
        self.clamp(size);
    }

    /// 画像が見えなくならないように、中心を画像の中に収める。
    fn clamp(&mut self, (w, h): (u32, u32)) {
        self.center = (self.center.0.clamp(0.0, w as f32), self.center.1.clamp(0.0, h as f32));
    }

    /// canvas の点の下の画素。
    pub fn pixel_at(&self, (x, y): (f32, f32), (w, h): (u32, u32)) -> Option<(u32, u32)> {
        let (dx, dy, _, _) = self.dest((w, h));
        let px = ((x - dx) / self.zoom).floor();
        let py = ((y - dy) / self.zoom).floor();
        (px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32).then_some((px as u32, py as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(canvas: (f32, f32), size: (u32, u32)) -> View {
        let mut v = View::default();
        v.resize(canvas, size);
        v
    }

    #[test]
    fn fit_uses_whole_steps_for_small_images() {
        let v = view((800.0, 600.0), (16, 16));
        assert_eq!(v.zoom, 34.0);
        assert!(v.fit);
        let (x, y, w, h) = v.dest((16, 16));
        assert_eq!((x, y, w, h), (128.0, 28.0, 544.0, 544.0));
        // 大きい画像は縮める（整数にしない）。
        let v = view((800.0, 600.0), (4000, 1000));
        assert!(v.zoom < 1.0 && v.zoom > 0.18);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut v = view((800.0, 600.0), (16, 16));
        let before = v.pixel_at((300.0, 200.0), (16, 16));
        v.zoom_step(1, Some((300.0, 200.0)), (16, 16));
        assert_eq!(v.zoom, 48.0);
        assert!(!v.fit);
        assert_eq!(v.pixel_at((300.0, 200.0), (16, 16)), before);
        v.zoom_step(-1, None, (16, 16));
        assert_eq!(v.zoom, 32.0);
    }

    #[test]
    fn pan_stays_on_the_image_and_hover_reads_pixels() {
        let mut v = view((100.0, 100.0), (10, 10));
        assert_eq!(v.pixel_at((50.0, 50.0), (10, 10)), Some((5, 5)));
        v.pan_by((10_000.0, 0.0), (10, 10));
        assert_eq!(v.center.0, 0.0);
        assert_eq!(v.pixel_at((0.0, 0.0), (10, 10)), None);
        v.set_zoom(1000.0, None, (10, 10));
        assert_eq!(v.zoom, MAX);
    }
}
