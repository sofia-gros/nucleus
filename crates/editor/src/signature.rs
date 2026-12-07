//! 引数のヒント（signature help）: 関数を呼ぶ `(` や `,` を打つと、カーソルの上に関数の形を出し、
//! いま書いている引数を太字にする（VS Code・JetBrains と同じ）。`)` を打つか、Escape・ほかの行へ動くと閉じる。
//!
//! 言語サーバーへの問い合わせは Workspace が [`SignatureHelp`] として渡す（エディタは LSP を知らない）。

use std::{ops::Range, path::Path, rc::Rc};

use gpui_kit::{
    Anchor, AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Task, Window, actions, anchored, deferred, div, point, px,
};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

actions!(editor, [ShowSignatureHelp, HideSignatureHelp]);

/// 1 つの関数の形。
#[derive(Clone, Debug, PartialEq)]
pub struct SignatureInfo {
    /// 例: `fn add(a: i32, b: i32) -> i32`
    pub label: String,
    /// いまの引数の、`label` の中のバイトの範囲。
    pub active: Option<Range<usize>>,
    /// 説明（はじめの段落だけ）。
    pub doc: Option<String>,
    /// 同じ名前の形がいくつあるか（オーバーロード）と、いま見せているのは何番目か（0 から）。
    pub index: usize,
    pub count: usize,
}

/// 引数のヒントを言語サーバーに問い合わせる（Workspace が置く）。ファイルと本文とカーソルのバイト位置を渡す。
/// 問い合わせられなければ None。
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct SignatureHelp(
    pub Rc<dyn Fn(&Path, &gpui_kit::component::input::Rope, usize, &mut App) -> Option<Task<Option<SignatureInfo>>>>,
);

impl gpui_kit::Global for SignatureHelp {}

#[derive(Default)]
pub(crate) struct SignatureState {
    info: Option<SignatureInfo>,
    /// 開いたときの行（ほかの行へ動いたら閉じる）。
    line: u32,
    /// 最後に見た編集の番号（変わっていれば文字を打った）。
    seen_version: u64,
    task: Option<Task<()>>,
}

/// 打った文字で、どうするか。
#[derive(Debug, PartialEq)]
pub(crate) enum Trigger {
    Open,
    Close,
    /// 開いていれば、いまの引数を問い合わせ直す。
    Update,
}

pub(crate) fn trigger_for(typed: Option<char>) -> Trigger {
    match typed {
        Some('(' | ',' | '<') => Trigger::Open,
        Some(')') => Trigger::Close,
        _ => Trigger::Update,
    }
}

impl EditorPanel {
    /// エディタの状態が変わったときに呼ぶ。文字が変わっていればカーソルの前の 1 文字で開く・閉じるを決め、
    /// カーソルが動いただけなら、ほかの行へ行ったときに閉じる。
    pub(crate) fn signature_on_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.version != self.signature.seen_version {
            self.signature.seen_version = self.version;
            self.signature_on_change(window, cx);
        } else if self.signature.info.is_some() && self.cursor(cx).line != self.signature.line {
            self.hide_signature(cx);
        }
    }

    fn signature_on_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let cursor = state.cursor();
        let text = state.text();
        let typed = (cursor > 0 && cursor <= text.len()).then(|| {
            let mut start = cursor - 1;
            while start > 0 && !text.is_char_boundary(start) {
                start -= 1;
            }
            text.char(start)
        });
        match trigger_for(typed) {
            Trigger::Open => self.request_signature(window, cx),
            Trigger::Close => self.hide_signature(cx),
            Trigger::Update if self.signature.info.is_some() => self.request_signature(window, cx),
            Trigger::Update => {}
        }
    }

    /// Ctrl+Shift+Space: いまの位置で引数のヒントを出す。
    pub(crate) fn request_signature(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.state.read(cx).cursor();
        let text = self.state.read(cx).text().clone();
        let Some(task) = cx
            .try_global::<SignatureHelp>()
            .cloned()
            .and_then(|f| (f.0)(&self.path.clone(), &text, offset, cx))
        else {
            return;
        };
        let line = self.cursor(cx).line;
        self.signature.task = Some(cx.spawn_in(window, async move |this, cx| {
            let info = task.await;
            this.update(cx, |this, cx| {
                this.signature.info = info;
                this.signature.line = line;
                cx.notify();
            })
            .ok();
        }));
    }

    pub(crate) fn hide_signature(&mut self, cx: &mut Context<Self>) {
        self.signature.task = None;
        if self.signature.info.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn signature_is_open(&self) -> bool {
        self.signature.info.is_some()
    }

    /// カーソルの上に出す板。
    pub(crate) fn render_signature(&self, cx: &App) -> Option<AnyElement> {
        let info = self.signature.info.as_ref()?;
        let state = self.state.read(cx);
        let cursor = state.cursor();
        let bounds = state.range_to_bounds(&(cursor..cursor))?;
        let at = point(bounds.origin.x, bounds.origin.y - px(4.));

        let mut label = div().flex().flex_row().flex_wrap();
        let parts: Vec<(String, bool)> = match &info.active {
            Some(r)
                if r.end <= info.label.len()
                    && info.label.is_char_boundary(r.start)
                    && info.label.is_char_boundary(r.end) =>
            {
                vec![
                    (info.label[..r.start].to_string(), false),
                    (info.label[r.clone()].to_string(), true),
                    (info.label[r.end..].to_string(), false),
                ]
            }
            _ => vec![(info.label.clone(), false)],
        };
        for (text, active) in parts.into_iter().filter(|(t, _)| !t.is_empty()) {
            let part = div().child(text);
            label = label.child(if active {
                part.font_weight(FontWeight::BOLD)
                    .text_color(cx.token(Token::PrimaryBackground))
                    .underline()
            } else {
                part
            });
        }
        let counter = (info.count > 1).then(|| {
            div()
                .flex_none()
                .text_color(cx.token(Token::MutedForeground))
                .child(format!("{}/{}", info.index + 1, info.count))
        });
        let panel = div()
            .id("signature-help")
            .max_w(px(640.))
            .px_2()
            .py_1()
            .border_1()
            .border_color(cx.token(Token::Border))
            .rounded_md()
            .bg(cx.token(Token::PopoverBackground))
            .text_color(cx.token(Token::PopoverForeground))
            .text_sm()
            .shadow_md()
            .child(div().flex().flex_row().gap_2().children(counter).child(label))
            .children(info.doc.clone().map(|d| {
                div()
                    .mt_1()
                    .text_xs()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(d)
            }));
        Some(
            deferred(anchored().position(at).anchor(Anchor::BottomLeft).child(panel))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_on_paren_and_comma_and_closes_on_paren() {
        assert_eq!(trigger_for(Some('(')), Trigger::Open);
        assert_eq!(trigger_for(Some(',')), Trigger::Open);
        assert_eq!(trigger_for(Some(')')), Trigger::Close);
        assert_eq!(trigger_for(Some('a')), Trigger::Update);
        assert_eq!(trigger_for(None), Trigger::Update);
    }
}
