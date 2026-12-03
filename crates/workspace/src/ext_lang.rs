//! 拡張機能の言語機能（1.6.0）: 補完・ホバー（`contributes.completions`）、問題（`set-diagnostics`）、
//! カーソルへの挿入（`insert-text`）。
//!
//! 補完とホバーは、言語サーバーのものがあればそれと合わせて出す（拡張機能だけ、言語サーバーだけ、両方のどれでもよい）。

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use anyhow::Result;
use editor::EditorPanel;
use gpui_kit::{
    App, Context, Entity, EntityId, Task, Window,
    component::input::{CompletionProvider, HoverProvider, Rope, RopeExt as _},
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit, Documentation,
    Hover, HoverContents, MarkupContent, MarkupKind, Position, Range, TextEdit,
};

use extension_host::ui::{self as ext_ui, QueryResult};

use crate::Workspace;

/// 補完・ホバーを出す拡張機能（ID と、打つと補完を出す文字）。
#[derive(Clone)]
struct Source {
    extension: String,
    triggers: Vec<String>,
    hover: bool,
}

/// 付けた補完と説明。
type Attached = (Option<Rc<dyn CompletionProvider>>, Option<Rc<dyn HoverProvider>>);

/// エディタに付けた補完・ホバー（同じものを二重に包まないため、付けたものを覚えておく）。
#[derive(Default)]
pub(crate) struct ExtLang {
    attached: HashMap<EntityId, Attached>,
    /// 拡張機能の問題（パス → 拡張機能ごと）。
    pub(crate) diagnostics: HashMap<PathBuf, Vec<(String, Vec<lsp_types::Diagnostic>)>>,
}

fn same<T: ?Sized>(a: &Option<Rc<T>>, b: &Option<Rc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b)),
        (None, None) => true,
        _ => false,
    }
}

fn sources_for(file_name: &str, cx: &App) -> Vec<Source> {
    let Some(store) = extension_host::ExtensionStore::get(cx) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in store.enabled() {
        for c in &e.manifest.contributes.completions {
            if c.matches(file_name) {
                out.push(Source {
                    extension: e.manifest.id.clone(),
                    triggers: c.triggers.clone(),
                    hover: c.hover,
                });
                break;
            }
        }
    }
    out
}

impl Workspace {
    /// エディタに拡張機能の補完・ホバーを付ける（言語サーバーのものがあれば包む）。何度呼んでもよい。
    pub(crate) fn ext_lang_attach(&mut self, editor: Entity<EditorPanel>, cx: &mut Context<Self>) {
        let path = editor.read(cx).path().to_path_buf();
        // 問題はいつも出し直す（言語サーバーの分と合わせる）。
        self.push_diagnostics(&path, cx);
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        let sources = sources_for(&name, cx);
        if sources.is_empty() {
            return;
        }
        let Some(rel) = self.project.read(cx).root().and_then(|r| {
            path.strip_prefix(&r)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        }) else {
            return;
        };
        let id = editor.entity_id();
        let state = editor.read(cx).state().clone();
        let (current_c, current_h) = {
            let s = state.read(cx);
            let lsp = s.lsp();
            (lsp.completion_provider.clone(), lsp.hover_provider.clone())
        };
        if let Some((c, h)) = self.ext_lang.attached.get(&id)
            && same(c, &current_c)
            && same(h, &current_h)
        {
            return;
        }
        let completion: Rc<dyn CompletionProvider> = Rc::new(ExtCompletion {
            sources: sources.clone(),
            rel: rel.clone(),
            inner: current_c,
        });
        let hover_sources: Vec<Source> = sources.into_iter().filter(|s| s.hover).collect();
        let hover: Option<Rc<dyn HoverProvider>> = if hover_sources.is_empty() {
            current_h
        } else {
            Some(Rc::new(ExtHover {
                sources: hover_sources,
                rel,
                inner: current_h,
            }))
        };
        state.update(cx, |s, cx| {
            let lsp = s.lsp_mut();
            lsp.completion_provider = Some(completion.clone());
            lsp.hover_provider = hover.clone();
            cx.notify();
        });
        self.ext_lang.attached.insert(id, (Some(completion), hover));
    }

    /// 拡張機能の問題を置き換える。
    pub(crate) fn set_ext_diagnostics(
        &mut self,
        extension: String,
        path: PathBuf,
        items: Vec<ext_ui::Diagnostic>,
        cx: &mut Context<Self>,
    ) {
        let list = self.ext_lang.diagnostics.entry(path.clone()).or_default();
        list.retain(|(e, _)| *e != extension);
        if !items.is_empty() {
            list.push((
                extension.clone(),
                items.into_iter().map(|d| to_lsp(d, &extension)).collect(),
            ));
        }
        if list.is_empty() {
            self.ext_lang.diagnostics.remove(&path);
        }
        self.push_diagnostics(&path, cx);
        self.refresh_problems(cx);
    }

    /// 言語サーバーと拡張機能の問題を合わせたもの。
    pub(crate) fn all_diagnostics(&self, path: &Path) -> Vec<lsp_types::Diagnostic> {
        let mut out = self.lsp.diagnostics.get(path).cloned().unwrap_or_default();
        if let Some(list) = self.ext_lang.diagnostics.get(path) {
            for (_, d) in list {
                out.extend(d.iter().cloned());
            }
        }
        out
    }

    /// 開いているエディタに問題を出し直す。
    pub(crate) fn push_diagnostics(&self, path: &Path, cx: &mut Context<Self>) {
        if let Some(editor) = self.editors.get(path).and_then(|e| e.upgrade()) {
            let d = self.all_diagnostics(path);
            editor.update(cx, |e, cx| e.set_diagnostics(&d, cx));
        }
    }

    /// 前のエディタのカーソルに文字を入れる。
    pub(crate) fn insert_at_cursor(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let editor = self.active_editor(cx).ok_or("ファイルが開かれていない")?;
        let state = editor.read(cx).state().clone();
        state.update(cx, |s, cx| {
            use gpui_kit::EntityInputHandler as _;
            s.replace_text_in_range(None, &text, window, cx);
            s.focus(window, cx);
        });
        Ok(())
    }
}

fn to_lsp(d: ext_ui::Diagnostic, extension: &str) -> lsp_types::Diagnostic {
    use lsp_types::DiagnosticSeverity as S;
    lsp_types::Diagnostic {
        range: Range {
            start: Position::new(d.line, d.column),
            end: Position::new(d.end_line, d.end_column),
        },
        severity: Some(match d.severity {
            ext_ui::Severity::Error => S::ERROR,
            ext_ui::Severity::Warning => S::WARNING,
            ext_ui::Severity::Info => S::INFORMATION,
            ext_ui::Severity::Hint => S::HINT,
        }),
        source: Some(
            d.source
                .unwrap_or_else(|| extension.rsplit('.').next().unwrap_or(extension).to_string()),
        ),
        message: d.message,
        ..Default::default()
    }
}

/// カーソルの位置（行、行の中の文字の数）。
fn position(text: &Rope, offset: usize) -> (u32, u32) {
    let p = text.offset_to_position(offset);
    (p.line, p.character)
}

fn query_json(text: &Rope, offset: usize, trigger: Option<&str>) -> String {
    let (line, column) = position(text, offset);
    serde_json::json!({ "line": line, "column": column, "text": text.to_string(), "trigger": trigger }).to_string()
}

/// 置き換える語（カーソルの前の英数字・`_`・`.`・`:`・`/`・`-`。WIT の説明と同じ）の始まり（行の中の文字の数）。
/// Minecraft の ID（`minecraft:block/stone`）やパスをまとめて置き換えられるように。
fn word_start(text: &Rope, offset: usize) -> u32 {
    let (line, col) = position(text, offset);
    let line_text: String = text.slice_line(line as usize).chars().take(col as usize).collect();
    let n = line_text
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '-'))
        .count();
    col - n as u32
}

/// スニペットの印（`$1`・`${1:名前}`・`$0`）を外す（今のエディタは印の間を移れないので、名前だけ残す）。
fn strip_snippet(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            '$' if chars.peek().is_some_and(|c| c.is_ascii_digit()) => {
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
            }
            '$' if chars.peek() == Some(&'{') => {
                chars.next();
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
                if chars.peek() == Some(&':') {
                    chars.next();
                }
                let mut depth = 1;
                for c in chars.by_ref() {
                    match c {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    if depth > 0 {
                        out.push(c);
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn kind(k: ext_ui::CompletionKind) -> CompletionItemKind {
    use ext_ui::CompletionKind as K;
    match k {
        K::Text => CompletionItemKind::TEXT,
        K::Keyword => CompletionItemKind::KEYWORD,
        K::Function => CompletionItemKind::FUNCTION,
        K::Method => CompletionItemKind::METHOD,
        K::Field => CompletionItemKind::FIELD,
        K::Property => CompletionItemKind::PROPERTY,
        K::Value => CompletionItemKind::VALUE,
        K::Constant => CompletionItemKind::CONSTANT,
        K::Enum => CompletionItemKind::ENUM,
        K::Module => CompletionItemKind::MODULE,
        K::File => CompletionItemKind::FILE,
        K::Folder => CompletionItemKind::FOLDER,
        K::Snippet => CompletionItemKind::SNIPPET,
        K::Event => CompletionItemKind::EVENT,
        K::Color => CompletionItemKind::COLOR,
        K::Type => CompletionItemKind::CLASS,
    }
}

fn to_item(i: ext_ui::CompletionItem, range: Range) -> CompletionItem {
    let text = i.insert_text.clone().unwrap_or_else(|| i.label.clone());
    let text = if i.snippet { strip_snippet(&text) } else { text };
    CompletionItem {
        label: i.label.clone(),
        kind: Some(kind(i.kind)),
        detail: i.detail,
        documentation: i.documentation.map(|d| {
            Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: d,
            })
        }),
        sort_text: i.sort_text,
        filter_text: Some(i.label),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit { range, new_text: text })),
        ..Default::default()
    }
}

struct ExtCompletion {
    sources: Vec<Source>,
    rel: String,
    inner: Option<Rc<dyn CompletionProvider>>,
}

impl CompletionProvider for ExtCompletion {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let inner = self
            .inner
            .as_ref()
            .map(|p| p.completions(text, offset, trigger.clone(), window, cx));
        let json = query_json(text, offset, trigger.trigger_character.as_deref());
        let (line, col) = position(text, offset);
        let range = Range {
            start: Position::new(line, word_start(text, offset)),
            end: Position::new(line, col),
        };
        let asks: Vec<_> = self
            .sources
            .iter()
            .filter_map(|s| extension_host::WasmHost::get(&s.extension, cx))
            .map(|e| e.query("$complete", &self.rel, json.clone()))
            .collect();
        cx.spawn(async move |_| {
            let mut items: Vec<CompletionItem> = Vec::new();
            let mut incomplete = false;
            if let Some(inner) = inner {
                match inner.await {
                    Ok(CompletionResponse::Array(a)) => items.extend(a),
                    Ok(CompletionResponse::List(l)) => {
                        incomplete = l.is_incomplete;
                        items.extend(l.items);
                    }
                    Err(e) => log::debug!("言語サーバーの補完: {e:#}"),
                }
            }
            for ask in asks {
                match ask.await {
                    Ok(Ok(QueryResult { completions, .. })) => {
                        items.extend(completions.into_iter().map(|i| to_item(i, range)));
                    }
                    Ok(Err(e)) => log::info!("拡張機能の補完: {e}"),
                    Err(_) => {}
                }
            }
            Ok(CompletionResponse::List(lsp_types::CompletionList {
                is_incomplete: incomplete,
                items,
            }))
        })
    }

    fn is_completion_trigger(&self, offset: usize, new_text: &str, cx: &mut App) -> bool {
        if self
            .inner
            .as_ref()
            .is_some_and(|p| p.is_completion_trigger(offset, new_text, cx))
        {
            return true;
        }
        let Some(c) = new_text.chars().last() else { return false };
        c.is_alphanumeric()
            || c == '_'
            || self.sources.iter().any(|s| {
                s.triggers
                    .iter()
                    .any(|t| !t.is_empty() && new_text.ends_with(t.as_str()))
            })
    }
}

struct ExtHover {
    sources: Vec<Source>,
    rel: String,
    inner: Option<Rc<dyn HoverProvider>>,
}

impl HoverProvider for ExtHover {
    fn hover(&self, text: &Rope, offset: usize, window: &mut Window, cx: &mut App) -> Task<Result<Option<Hover>>> {
        if !settings::ActiveSettings::get(cx).editor.hover {
            return Task::ready(Ok(None));
        }
        let inner = self.inner.as_ref().map(|p| p.hover(text, offset, window, cx));
        let json = query_json(text, offset, None);
        let asks: Vec<_> = self
            .sources
            .iter()
            .filter_map(|s| extension_host::WasmHost::get(&s.extension, cx))
            .map(|e| e.query("$hover", &self.rel, json.clone()))
            .collect();
        cx.spawn(async move |_| {
            let mut parts: Vec<String> = Vec::new();
            for ask in asks {
                if let Ok(Ok(QueryResult { hover: Some(h), .. })) = ask.await
                    && !h.trim().is_empty()
                {
                    parts.push(h);
                }
            }
            let inner = match inner {
                Some(t) => t.await.ok().flatten(),
                None => None,
            };
            if parts.is_empty() {
                return Ok(inner);
            }
            let range = inner.as_ref().and_then(|h| h.range);
            if let Some(h) = inner {
                parts.push(hover_markdown(h.contents));
            }
            Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: parts.join("\n\n---\n\n"),
                }),
                range,
            }))
        })
    }
}

fn hover_markdown(c: HoverContents) -> String {
    use lsp_types::MarkedString;
    let marked = |m: MarkedString| match m {
        MarkedString::String(s) => s,
        MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    };
    match c {
        HoverContents::Scalar(m) => marked(m),
        HoverContents::Array(a) => a.into_iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(m) => m.value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_keep_placeholder_names() {
        assert_eq!(
            strip_snippet("fn ${1:name}(&self) {\n    $0\n}"),
            "fn name(&self) {\n    \n}"
        );
        assert_eq!(strip_snippet("a$1b\\$c"), "ab$c");
    }

    #[test]
    fn word_start_and_position() {
        let r = Rope::from("abc\nfoo.ba");
        assert_eq!(position(&r, 10), (1, 6));
        assert_eq!(word_start(&r, 10), 0);
        let r = Rope::from("\"x\": \"mc:block/st");
        assert_eq!(word_start(&r, 17), 6);
    }
}
