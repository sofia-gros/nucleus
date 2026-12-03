//! 宣言的な UI（ui@1）を組み立てる道具。
//!
//! ```ignore
//! use nucleus_extension_api::ui::*;
//! v_stack().gap(Size::Sm).padding(Size::Sm).child(text("Hello")).child(button("ok").label("OK"))
//! ```

pub use crate::bindings::nucleus::extension::host::Choice;
use crate::bindings::nucleus::extension::ui::IconProps;
pub use crate::bindings::nucleus::extension::ui::{
    ButtonProps, ButtonVariant, CanvasInput, CanvasProps, Direction, DrawRect, ImageDraw, InputProps, Kind,
    ListItemProps, Node, PointerEvent, PointerKind, SectionProps, Size, StackProps, TextLine, TextProps, TextSpan,
    Tone, UiEvent, canvas_image, canvas_options, canvas_text,
};
pub use crate::bindings::nucleus::extension::ui::{
    CompletionItem, CompletionKind, FieldKind, FieldSpec, complete, form_field, hover, pane,
};

/// 選ぶもの（1.6.0）。
pub fn choice(key: impl Into<String>, label: impl Into<String>) -> Choice {
    Choice {
        key: key.into(),
        label: label.into(),
        detail: None,
        icon: None,
    }
}

/// フォームの部品（1.6.0）。`render` の中で `form_field(key, &field)` を呼び、同じ key の `input(key)` を木に置く。
pub fn field(kind: FieldKind, value: impl Into<String>, choices: Vec<Choice>) -> FieldSpec {
    FieldSpec {
        kind,
        value: value.into(),
        choices,
        disabled: false,
    }
}

/// 補完の候補（1.6.0）。
pub fn completion(label: impl Into<String>, kind: CompletionKind) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        kind,
        detail: None,
        documentation: None,
        insert_text: None,
        snippet: false,
        sort_text: None,
    }
}

/// `$complete`・`$hover` で届く場所（1.6.0）。
#[derive(Clone, Debug, PartialEq)]
pub struct TextQuery {
    pub line: u32,
    /// 行の中の文字の位置。
    pub column: u32,
    pub text: String,
    pub trigger: Option<String>,
}

impl TextQuery {
    pub fn parse(json: &str) -> Option<TextQuery> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        Some(TextQuery {
            line: v.get("line")?.as_u64()? as u32,
            column: v.get("column")?.as_u64()? as u32,
            text: v.get("text")?.as_str()?.to_string(),
            trigger: v.get("trigger").and_then(|t| t.as_str()).map(str::to_string),
        })
    }

    /// カーソルのある行。
    pub fn line_text(&self) -> &str {
        self.text.split('\n').nth(self.line as usize).unwrap_or("")
    }

    /// 行のカーソルより前。
    pub fn before_cursor(&self) -> &str {
        let line = self.line_text();
        let end = line
            .char_indices()
            .nth(self.column as usize)
            .map_or(line.len(), |(i, _)| i);
        &line[..end]
    }
}

/// canvas に描く画像（1.5.0）。`canvas_image(key, &[image_draw(...)])` で描く。
pub fn image_draw(path: impl Into<String>, x: f32, y: f32, width: f32, height: f32) -> ImageDraw {
    ImageDraw {
        path: path.into(),
        x,
        y,
        width,
        height,
        pixelated: false,
        background: String::new(),
        alpha: 1.0,
        version: 0,
        src_x: 0.0,
        src_y: 0.0,
        src_width: 0.0,
        src_height: 0.0,
    }
}

/// canvas の操作の決まり（1.5.0）。何も受け取らない、ふつうのマウスの形。
pub fn canvas_input() -> CanvasInput {
    CanvasInput {
        wheel: false,
        hover: false,
        right_click: false,
        keys: false,
        cursor: "default".into(),
    }
}

/// canvas から `change(<JSON>)` で届く操作（1.5.0、[`CanvasInput`] で受け取ると決めたもの）。
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasEvent {
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    Move {
        x: f32,
        y: f32,
    },
    Leave,
    /// canvas の大きさ（操作を受け取る canvas の、最初と変わったとき）。
    Resize {
        width: f32,
        height: f32,
    },
    Context {
        x: f32,
        y: f32,
    },
    Key {
        key: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
}

impl CanvasEvent {
    /// `change` の文字を読む。canvas の操作でなければ `None`。
    pub fn parse(s: &str) -> Option<CanvasEvent> {
        let (kind, fields) = mini_json(s)?;
        let num = |k: &str| {
            fields
                .iter()
                .find(|(n, _)| n == k)
                .and_then(|(_, v)| v.parse::<f32>().ok())
        };
        let flag = |k: &str| fields.iter().any(|(n, v)| n == k && v == "true");
        let text = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        Some(match kind.as_str() {
            "wheel" => CanvasEvent::Wheel {
                x: num("x")?,
                y: num("y")?,
                dx: num("dx").unwrap_or(0.0),
                dy: num("dy").unwrap_or(0.0),
                ctrl: flag("ctrl"),
                shift: flag("shift"),
                alt: flag("alt"),
            },
            "move" => CanvasEvent::Move {
                x: num("x")?,
                y: num("y")?,
            },
            "leave" => CanvasEvent::Leave,
            "resize" => CanvasEvent::Resize {
                width: num("width")?,
                height: num("height")?,
            },
            "context" => CanvasEvent::Context {
                x: num("x")?,
                y: num("y")?,
            },
            "key" => CanvasEvent::Key {
                key: text("key")?,
                ctrl: flag("ctrl"),
                shift: flag("shift"),
                alt: flag("alt"),
            },
            _ => return None,
        })
    }
}

/// `{"kind":{"a":1,"b":"x","c":true}}` の形だけを読む（入れ子はこの 1 段まで）。
fn mini_json(s: &str) -> Option<(String, Vec<(String, String)>)> {
    let mut chars = s.trim().chars().peekable();
    let mut tokens: Vec<String> = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' | ':' | ',' => tokens.push(c.to_string()),
            '"' => {
                let mut t = String::from("\"");
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                t.push(n);
                            }
                        }
                        '"' => break,
                        c => t.push(c),
                    }
                }
                tokens.push(t);
            }
            c if c.is_whitespace() => {}
            c => {
                let mut t = String::from(c);
                while let Some(&n) = chars.peek() {
                    if matches!(n, '{' | '}' | ':' | ',') || n.is_whitespace() {
                        break;
                    }
                    t.push(n);
                    chars.next();
                }
                tokens.push(t);
            }
        }
    }
    // { "kind" : { ... } }
    let mut it = tokens.into_iter();
    if it.next()? != "{" {
        return None;
    }
    let kind = it.next()?.strip_prefix('"')?.to_string();
    if it.next()? != ":" || it.next()? != "{" {
        return None;
    }
    let mut fields = Vec::new();
    loop {
        let t = it.next()?;
        if t == "}" {
            break;
        }
        if t == "," {
            continue;
        }
        let name = t.strip_prefix('"')?.to_string();
        if it.next()? != ":" {
            return None;
        }
        let v = it.next()?;
        fields.push((name, v.strip_prefix('"').map(str::to_string).unwrap_or(v)));
    }
    Some((kind, fields))
}

#[cfg(test)]
mod canvas_event_tests {
    use super::*;

    #[test]
    fn reads_canvas_events() {
        assert_eq!(
            CanvasEvent::parse(r#"{"wheel":{"x":1.5,"y":2,"dx":0,"dy":-3,"ctrl":true,"shift":false,"alt":false}}"#),
            Some(CanvasEvent::Wheel {
                x: 1.5,
                y: 2.0,
                dx: 0.0,
                dy: -3.0,
                ctrl: true,
                shift: false,
                alt: false
            })
        );
        assert_eq!(CanvasEvent::parse(r#"{"leave":{}}"#), Some(CanvasEvent::Leave));
        assert_eq!(
            CanvasEvent::parse(r#"{"resize":{"width":640,"height":480}}"#),
            Some(CanvasEvent::Resize {
                width: 640.0,
                height: 480.0
            })
        );
        assert_eq!(
            CanvasEvent::parse(r#"{"key":{"key":",","ctrl":false,"shift":true,"alt":false}}"#),
            Some(CanvasEvent::Key {
                key: ",".into(),
                ctrl: false,
                shift: true,
                alt: false
            })
        );
        assert_eq!(CanvasEvent::parse("hello"), None);
    }
}

/// 要素（子を持てる）。`flatten` で WIT の平らな配列にする。
pub struct El {
    kind: Kind,
    children: Vec<El>,
}

impl El {
    fn new(kind: Kind) -> El {
        El {
            kind,
            children: Vec::new(),
        }
    }

    pub fn child(mut self, c: El) -> El {
        self.children.push(c);
        self
    }

    pub fn children(mut self, cs: impl IntoIterator<Item = El>) -> El {
        self.children.extend(cs);
        self
    }

    /// 条件つきで子を足す。
    pub fn child_if(self, cond: bool, c: impl FnOnce() -> El) -> El {
        if cond { self.child(c()) } else { self }
    }

    fn stack(mut self, f: impl FnOnce(&mut StackProps)) -> El {
        if let Kind::Stack(p) = &mut self.kind {
            f(p);
        }
        self
    }
    pub fn gap(self, s: Size) -> El {
        self.stack(|p| p.gap = s)
    }
    pub fn padding(self, s: Size) -> El {
        self.stack(|p| p.padding = s)
    }
    pub fn grow(self) -> El {
        self.stack(|p| p.grow = true)
    }
    pub fn spread(self) -> El {
        self.stack(|p| p.spread = true)
    }

    /// 文字・アイコン・行のアイコン・印の色。
    pub fn tone(mut self, t: Tone) -> El {
        match &mut self.kind {
            Kind::Text(p) => p.tone = t,
            Kind::Icon(p) => p.tone = t,
            Kind::ListItem(p) => p.icon_tone = t,
            _ => {}
        }
        self
    }
    pub fn size(mut self, s: Size) -> El {
        if let Kind::Text(p) = &mut self.kind {
            p.size = s;
        }
        self
    }
    pub fn bold(mut self) -> El {
        if let Kind::Text(p) = &mut self.kind {
            p.bold = true;
        }
        self
    }
    pub fn mono(mut self) -> El {
        if let Kind::Text(p) = &mut self.kind {
            p.mono = true;
        }
        self
    }

    pub fn label(mut self, l: impl Into<String>) -> El {
        match &mut self.kind {
            Kind::Button(p) => p.label = Some(l.into()),
            Kind::ListItem(p) => p.label = l.into(),
            _ => {}
        }
        self
    }
    pub fn icon(mut self, name: impl Into<String>) -> El {
        match &mut self.kind {
            Kind::Button(p) => p.icon = Some(name.into()),
            Kind::ListItem(p) => p.icon = Some(name.into()),
            _ => {}
        }
        self
    }
    pub fn variant(mut self, v: ButtonVariant) -> El {
        if let Kind::Button(p) = &mut self.kind {
            p.style = v;
        }
        self
    }
    pub fn disabled(mut self, d: bool) -> El {
        if let Kind::Button(p) = &mut self.kind {
            p.disabled = d;
        }
        self
    }
    pub fn tooltip(mut self, t: impl Into<String>) -> El {
        if let Kind::Button(p) = &mut self.kind {
            p.tooltip = Some(t.into());
        }
        self
    }

    pub fn placeholder(mut self, t: impl Into<String>) -> El {
        if let Kind::Input(p) = &mut self.kind {
            p.placeholder = t.into();
        }
        self
    }
    pub fn value(mut self, t: impl Into<String>) -> El {
        if let Kind::Input(p) = &mut self.kind {
            p.value = t.into();
        }
        self
    }
    /// 増やすと入力欄の中身を `value` で置き換える。
    pub fn revision(mut self, r: u32) -> El {
        if let Kind::Input(p) = &mut self.kind {
            p.revision = r;
        }
        self
    }
    pub fn multiline(mut self) -> El {
        if let Kind::Input(p) = &mut self.kind {
            p.multiline = true;
        }
        self
    }

    pub fn detail(mut self, t: impl Into<String>) -> El {
        if let Kind::ListItem(p) = &mut self.kind {
            p.detail = Some(t.into());
        }
        self
    }
    pub fn badge(mut self, t: impl Into<String>, tone: Tone) -> El {
        if let Kind::ListItem(p) = &mut self.kind {
            p.badge = Some(t.into());
            p.badge_tone = tone;
        }
        self
    }
    pub fn selected(mut self, s: bool) -> El {
        if let Kind::ListItem(p) = &mut self.kind {
            p.selected = s;
        }
        self
    }
    pub fn count(mut self, n: u32) -> El {
        if let Kind::Section(p) = &mut self.kind {
            p.count = Some(n);
        }
        self
    }
    pub fn collapsed(mut self, c: bool) -> El {
        if let Kind::Section(p) = &mut self.kind {
            p.collapsed = c;
        }
        self
    }
    /// 行・見出しに付けるボタン（[`button`] で作ったもの）。
    pub fn action(mut self, b: El) -> El {
        let Kind::Button(b) = b.kind else { return self };
        match &mut self.kind {
            Kind::ListItem(p) => p.actions.push(b),
            Kind::Section(p) => p.actions.push(b),
            _ => {}
        }
        self
    }

    /// WIT の平らな配列にする（0 番が根）。
    pub fn flatten(self) -> Vec<Node> {
        let mut out = Vec::new();
        fn push(el: El, out: &mut Vec<Node>) -> u32 {
            let ix = out.len();
            out.push(Node {
                kind: el.kind,
                children: Vec::new(),
            });
            let kids: Vec<u32> = el.children.into_iter().map(|c| push(c, out)).collect();
            out[ix].children = kids;
            ix as u32
        }
        push(self, &mut out);
        out
    }
}

fn stack(direction: Direction) -> El {
    El::new(Kind::Stack(StackProps {
        direction,
        gap: Size::None,
        padding: Size::None,
        grow: false,
        spread: false,
    }))
}

pub fn v_stack() -> El {
    stack(Direction::Vertical)
}
pub fn h_stack() -> El {
    stack(Direction::Horizontal)
}
pub fn scroll() -> El {
    El::new(Kind::Scroll)
}
pub fn divider() -> El {
    El::new(Kind::Divider)
}
pub fn skeleton() -> El {
    El::new(Kind::Skeleton)
}

pub fn text(content: impl Into<String>) -> El {
    El::new(Kind::Text(TextProps {
        content: content.into(),
        tone: Tone::Default,
        size: Size::Sm,
        bold: false,
        mono: false,
    }))
}

pub fn icon(name: impl Into<String>) -> El {
    El::new(Kind::Icon(IconProps {
        name: name.into(),
        tone: Tone::Default,
    }))
}

pub fn button(key: impl Into<String>) -> El {
    El::new(Kind::Button(ButtonProps {
        key: key.into(),
        label: None,
        icon: None,
        style: ButtonVariant::Secondary,
        disabled: false,
        tooltip: None,
    }))
}

pub fn input(key: impl Into<String>) -> El {
    El::new(Kind::Input(InputProps {
        key: key.into(),
        placeholder: String::new(),
        value: String::new(),
        revision: 0,
        multiline: false,
    }))
}

pub fn list_item(key: impl Into<String>, label: impl Into<String>) -> El {
    El::new(Kind::ListItem(ListItemProps {
        key: key.into(),
        label: label.into(),
        detail: None,
        icon: None,
        icon_tone: Tone::Default,
        badge: None,
        badge_tone: Tone::Default,
        selected: false,
        actions: Vec::new(),
    }))
}

/// 自由な描画。`width` が 0 なら親に合わせる。
pub fn canvas(key: impl Into<String>, width: f32, rects: Vec<DrawRect>) -> El {
    El::new(Kind::Canvas(CanvasProps {
        key: key.into(),
        width,
        rects,
    }))
}

/// 塗りつぶした四角形。`color` は Token のキー。
pub fn rect(x: f32, y: f32, width: f32, height: f32, color: &str, alpha: f32) -> DrawRect {
    DrawRect {
        x,
        y,
        width,
        height,
        color: color.to_string(),
        alpha,
    }
}

pub fn section(key: impl Into<String>, title: impl Into<String>) -> El {
    El::new(Kind::Section(SectionProps {
        key: key.into(),
        title: title.into(),
        count: None,
        collapsed: false,
        actions: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_puts_the_root_first_and_links_children() {
        let nodes = v_stack()
            .child(text("a"))
            .child(h_stack().child(text("b")).child(text("c")))
            .flatten();
        assert_eq!(nodes.len(), 5);
        assert_eq!(nodes[0].children, vec![1, 2]);
        assert_eq!(nodes[2].children, vec![3, 4]);
    }
}
