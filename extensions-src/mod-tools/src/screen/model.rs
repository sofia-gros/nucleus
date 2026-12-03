//! GUI の配置のファイル（`*.screen.json`）。宣言のデータだけを持つ（テキストなので Git で差分が見える）。
//!
//! ```json
//! { "format": 1, "name": "grinder", "width": 176, "height": 166, "title": "container.my_mod.grinder",
//!   "widgets": [ { "id": "input", "type": "slot", "x": 55, "y": 34, "slot": 0 },
//!                { "id": "inventory", "type": "player_inventory", "x": 7, "y": 83 } ] }
//! ```
//! 座標は GUI の画素（Minecraft の画面の倍率 1 のとき）。スロットの `x`・`y` は 18×18 の枠の左上
//! （アイテムはその 1 画素内側に描かれる）。

use serde::{Deserialize, Serialize};

pub const FORMAT: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// 入れ物のスロット 1 つ（番号は `slot`）。
    Slot,
    /// プレイヤーの持ち物（3 段＋ホットバー、162×76）。
    PlayerInventory,
    /// 文字（翻訳キーか、そのままの文字）。
    Label,
    Button,
    /// テクスチャの一部を描く。
    Image,
    /// 進み具合（かまどの矢印・燃料の炎・エネルギー）。値はメニューの data slot から。
    Progress,
    /// 文字の入力欄。
    TextField,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Slot,
        Kind::PlayerInventory,
        Kind::Label,
        Kind::Button,
        Kind::Image,
        Kind::Progress,
        Kind::TextField,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Slot => "slot",
            Kind::PlayerInventory => "player_inventory",
            Kind::Label => "label",
            Kind::Button => "button",
            Kind::Image => "image",
            Kind::Progress => "progress",
            Kind::TextField => "text_field",
        }
    }

    pub fn from_key(k: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|x| x.key() == k)
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Slot => "Slot",
            Kind::PlayerInventory => "Player Inventory",
            Kind::Label => "Label",
            Kind::Button => "Button",
            Kind::Image => "Image",
            Kind::Progress => "Progress",
            Kind::TextField => "Text Field",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Slot => "square",
            Kind::PlayerInventory => "grid-3x3",
            Kind::Label => "type",
            Kind::Button => "mouse-pointer-2",
            Kind::Image => "image",
            Kind::Progress => "sliders-horizontal",
            Kind::TextField => "panel-top",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Kind::Slot => "One container slot (18×18)",
            Kind::PlayerInventory => "The player's 27 + 9 slots",
            Kind::Label => "Text or a translation key",
            Kind::Button => "Clickable, with a label",
            Kind::Image => "Part of a texture",
            Kind::Progress => "Arrow, flame or bar from a data slot",
            Kind::TextField => "Typing, with a length limit",
        }
    }

    /// 置いたときの大きさ。
    pub fn default_size(self) -> (u32, u32) {
        match self {
            Kind::Slot => (18, 18),
            Kind::PlayerInventory => (162, 76),
            Kind::Label => (60, 9),
            Kind::Button => (60, 20),
            Kind::Image => (16, 16),
            Kind::Progress => (24, 17),
            Kind::TextField => (100, 20),
        }
    }

    /// 大きさを変えられる。
    pub fn resizable(self) -> bool {
        !matches!(self, Kind::Slot | Kind::PlayerInventory)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotRole {
    /// ふつう（入れる・取る）。
    #[default]
    Normal,
    /// 取るだけ（かまどの結果）。Horizon のメニューの `results`。
    Result,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// 左から右（かまどの矢印）。
    #[default]
    Right,
    /// 下から上（燃料の炎・タンク）。
    Up,
    Left,
    Down,
}

impl Direction {
    pub const ALL: [Direction; 4] = [Direction::Right, Direction::Up, Direction::Left, Direction::Down];

    pub fn key(self) -> &'static str {
        match self {
            Direction::Right => "right",
            Direction::Up => "up",
            Direction::Left => "left",
            Direction::Down => "down",
        }
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub width: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub height: u32,
    /// 文字・ボタン: 翻訳キー（`container.x`）か、そのままの文字。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// 文字の色（`#404040`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// 画像・進み具合: テクスチャ（`my_mod:gui/grinder` → `assets/my_mod/textures/gui/grinder.png`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// テクスチャの中の切り出す左上。
    #[serde(default, skip_serializing_if = "is_default")]
    pub u: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub v: u32,
    /// スロットの番号（入れ物の中の順）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u32>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub role: SlotRole,
    /// 進み具合: 今の値と最大値の data slot。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_data: Option<u32>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub direction: Direction,
    /// 文字の入力欄: 打てる文字の数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
}

impl Widget {
    pub fn new(kind: Kind, id: String, x: i32, y: i32) -> Widget {
        let (w, h) = kind.default_size();
        let mut wd = Widget {
            id,
            kind,
            x,
            y,
            width: if kind.resizable() { w } else { 0 },
            height: if kind.resizable() { h } else { 0 },
            text: None,
            color: None,
            texture: None,
            u: 0,
            v: 0,
            slot: None,
            role: SlotRole::Normal,
            data: None,
            max_data: None,
            direction: Direction::Right,
            max_length: None,
        };
        match kind {
            Kind::Label => {
                wd.text = Some("Label".into());
                wd.color = Some("#404040".into());
            }
            Kind::Button => wd.text = Some("Button".into()),
            Kind::Progress => {
                wd.data = Some(0);
                wd.max_data = Some(1);
            }
            Kind::TextField => wd.max_length = Some(32),
            _ => {}
        }
        wd
    }

    /// 描く大きさ（大きさの決まっている部品は決まった大きさ）。
    pub fn size(&self) -> (u32, u32) {
        if self.kind.resizable() {
            (self.width.max(1), self.height.max(1))
        } else {
            self.kind.default_size()
        }
    }

    pub fn rect(&self) -> (i32, i32, u32, u32) {
        let (w, h) = self.size();
        (self.x, self.y, w, h)
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        let (x, y, w, h) = self.rect();
        px >= x as f32 && py >= y as f32 && px < (x + w as i32) as f32 && py < (y + h as i32) as f32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    #[serde(default = "format")]
    pub format: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// 画面の題（翻訳キーか、そのままの文字）。左上に描く。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 背景のテクスチャ。無ければバニラの灰色の板。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default)]
    pub widgets: Vec<Widget>,
}

fn format() -> u32 {
    FORMAT
}

impl Screen {
    /// 新しい画面（かまどの大きさ、持ち物つき）。
    pub fn new(name: &str) -> Screen {
        Screen {
            format: FORMAT,
            name: name.to_string(),
            width: 176,
            height: 166,
            title: Some(format!("container.{name}")),
            background: None,
            widgets: vec![Widget::new(Kind::PlayerInventory, "inventory".into(), 7, 83)],
        }
    }

    pub fn parse(text: &str) -> Result<Screen, String> {
        let s: Screen = serde_json::from_str(text).map_err(|e| format!("Not a layout: {e}"))?;
        if s.format > FORMAT {
            return Err(format!("This layout is format {}; this version reads up to {FORMAT}.", s.format));
        }
        Ok(s)
    }

    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).unwrap_or_default();
        s.push('\n');
        s
    }

    pub fn find(&self, id: &str) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Widget> {
        self.widgets.iter_mut().find(|w| w.id == id)
    }

    /// まだ使われていない ID（`slot_3`）。
    pub fn fresh_id(&self, kind: Kind) -> String {
        (1..)
            .map(|n| format!("{}_{n}", kind.key()))
            .find(|id| self.find(id).is_none())
            .expect("infinite")
    }

    /// 次のスロットの番号。
    pub fn next_slot(&self) -> u32 {
        self.widgets
            .iter()
            .filter_map(|w| w.slot)
            .max()
            .map_or(0, |m| m + 1)
    }

    /// 入れ物のスロットを番号の順に。
    pub fn slots(&self) -> Vec<&Widget> {
        let mut v: Vec<&Widget> = self.widgets.iter().filter(|w| w.kind == Kind::Slot).collect();
        v.sort_by_key(|w| (w.slot.unwrap_or(u32::MAX), w.y, w.x));
        v
    }

    /// 上（後ろ）にあるものから、その点の部品。
    pub fn hit(&self, x: f32, y: f32) -> Option<&Widget> {
        self.widgets.iter().rev().find(|w| w.contains(x, y))
    }

    /// 問題（番号の重なり・画面の外・ID の重なり）。
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        let mut slots = std::collections::BTreeMap::new();
        for w in &self.widgets {
            if !ids.insert(w.id.as_str()) {
                out.push(format!("Two widgets are called `{}`.", w.id));
            }
            if w.kind == Kind::Slot {
                match w.slot {
                    Some(n) => {
                        if let Some(other) = slots.insert(n, w.id.as_str()) {
                            out.push(format!("`{other}` and `{}` are both slot {n}.", w.id));
                        }
                    }
                    None => out.push(format!("`{}` has no slot number.", w.id)),
                }
            }
            let (x, y, ww, hh) = w.rect();
            if x < 0 || y < 0 || x + ww as i32 > self.width as i32 || y + hh as i32 > self.height as i32 {
                out.push(format!("`{}` is outside the screen.", w.id));
            }
        }
        let n = slots.len() as u32;
        if n > 0 && slots.keys().copied().ne(0..n) {
            out.push("Slot numbers should run 0, 1, 2… without gaps.".into());
        }
        if n > 256 {
            out.push("A menu has at most 256 slots.".into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut s = Screen::new("grinder");
        let mut w = Widget::new(Kind::Slot, "input".into(), 55, 34);
        w.slot = Some(0);
        s.widgets.push(w);
        let json = s.to_json();
        assert!(json.contains("\"type\": \"slot\""));
        assert!(!json.contains("\"width\": 0"));
        assert_eq!(Screen::parse(&json).unwrap(), s);
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        assert_eq!(s.fresh_id(Kind::Slot), "slot_1");
        assert_eq!(s.next_slot(), 1);
        assert_eq!(s.hit(60.0, 40.0).unwrap().id, "input");
        assert_eq!(s.hit(10.0, 90.0).unwrap().id, "inventory");
    }

    #[test]
    fn finds_problems() {
        let mut s = Screen::new("x");
        for (id, n) in [("a", 0), ("b", 0), ("c", 3)] {
            let mut w = Widget::new(Kind::Slot, id.into(), 10, 10);
            w.slot = Some(n);
            s.widgets.push(w);
        }
        let p = s.problems();
        assert!(p.iter().any(|m| m.contains("both slot 0")));
        assert!(p.iter().any(|m| m.contains("without gaps")));
    }
}
