//! Minecraft のテクスチャのアニメーション（`<name>.png.mcmeta`）。
//!
//! ```json
//! { "animation": { "frametime": 2, "interpolate": false, "width": 16, "height": 16,
//!                  "frames": [0, 1, { "index": 2, "time": 5 }] } }
//! ```
//! コマは画像を左上から横へ、行ごとに並べたもの（ふつうは縦に 1 列）。時間は tick（1 tick = 50 ms）。

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// 1 コマの大きさ（画素）。
    pub frame_w: u32,
    pub frame_h: u32,
    /// 並べたコマの数（横 × 縦）。
    pub columns: u32,
    /// 再生する順番（コマの番号, tick）。
    pub frames: Vec<(u32, u32)>,
    pub interpolate: bool,
}

impl Animation {
    /// コマ `index` の、画像の中の場所（x, y）。
    pub fn origin(&self, index: u32) -> (u32, u32) {
        let columns = self.columns.max(1);
        ((index % columns) * self.frame_w, (index / columns) * self.frame_h)
    }
}

/// `.mcmeta` を読む。アニメーションでなければ None、正しくなければ Err。
pub fn parse(text: &str, image_w: u32, image_h: u32) -> Result<Option<Animation>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!(".mcmeta を読めない: {e}"))?;
    let Some(a) = v.get("animation") else {
        return Ok(None);
    };
    let num = |k: &str| a.get(k).and_then(Value::as_u64).map(|n| n as u32);
    let frametime = num("frametime").unwrap_or(1).max(1);
    // 幅と高さを書いていなければ、短い方の辺の正方形（ふつうは縦の帯で、幅が 1 コマ）。
    let side = image_w.min(image_h);
    let frame_w = num("width").unwrap_or(side).clamp(1, image_w.max(1));
    let frame_h = num("height").unwrap_or(side).clamp(1, image_h.max(1));
    let columns = (image_w / frame_w).max(1);
    let rows = (image_h / frame_h).max(1);
    let count = columns * rows;
    let frames: Vec<(u32, u32)> = match a.get("frames").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .filter_map(|f| match f {
                Value::Number(n) => n.as_u64().map(|i| (i as u32, frametime)),
                Value::Object(o) => {
                    let index = o.get("index")?.as_u64()? as u32;
                    let time = o.get("time").and_then(Value::as_u64).map_or(frametime, |t| t as u32);
                    Some((index, time.max(1)))
                }
                _ => None,
            })
            .filter(|(i, _)| *i < count)
            .collect(),
        None => (0..count).map(|i| (i, frametime)).collect(),
    };
    if frames.is_empty() {
        return Err(".mcmeta のコマが画像の中にない".into());
    }
    Ok(Some(Animation {
        frame_w,
        frame_h,
        columns,
        frames,
        interpolate: a.get("interpolate").and_then(Value::as_bool).unwrap_or(false),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_strip_with_custom_frames() {
        let a = parse(r#"{"animation":{"frametime":2,"frames":[0,1,{"index":3,"time":5},9]}}"#, 16, 64)
            .unwrap()
            .unwrap();
        assert_eq!((a.frame_w, a.frame_h, a.columns), (16, 16, 1));
        assert_eq!(a.frames, vec![(0, 2), (1, 2), (3, 5)]);
        assert_eq!(a.origin(3), (0, 48));
    }

    #[test]
    fn all_frames_by_default_and_not_an_animation() {
        let a = parse(r#"{"animation":{}}"#, 16, 48).unwrap().unwrap();
        assert_eq!(a.frames, vec![(0, 1), (1, 1), (2, 1)]);
        assert_eq!(parse(r#"{"texture":{"blur":true}}"#, 16, 16).unwrap(), None);
        assert!(parse("{", 16, 16).is_err());
    }

    #[test]
    fn grid_of_frames() {
        let a = parse(r#"{"animation":{"width":8,"height":8}}"#, 16, 16).unwrap().unwrap();
        assert_eq!(a.columns, 2);
        assert_eq!(a.frames.len(), 4);
        assert_eq!(a.origin(3), (8, 8));
    }
}
