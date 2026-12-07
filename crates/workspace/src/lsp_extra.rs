//! 言語サーバーの追加の機能: 色の見本（`textDocument/documentColor`）と、意味による色分け
//! （`textDocument/semanticTokens/full`）。エディタ部品（gpui-kit）の受け口に渡す。
//!
//! 部品は位置を「文字（コードポイント）単位」で読むので、UTF-16 で話すサーバーの位置は直してから渡す。

use std::{ops::Range, rc::Rc};

use anyhow::Result;
use gpui_kit::{
    App, AppContext as _, Task, Window,
    component::input::{DocumentColorProvider, DocumentRangeSemanticTokensProvider, Rope, RopeExt as _},
};
use lsp_types::{
    ColorInformation, DocumentColorParams, Position, SemanticToken, SemanticTokenType, SemanticTokens,
    SemanticTokensLegend, SemanticTokensParams, SemanticTokensResult, TextDocumentIdentifier,
    request::{DocumentColor, SemanticTokensFullRequest},
};

use crate::language_support::{DocSync, lsp_offset};

/// UTF-16 の位置を文字単位にする（UTF-32 のサーバーならそのまま）。
fn to_chars(text: &Rope, p: Position, utf32: bool) -> Position {
    if utf32 {
        p
    } else {
        text.offset_to_position(lsp_offset(text, p, false))
    }
}

pub(crate) struct LspColors {
    pub doc: Rc<DocSync>,
}

impl DocumentColorProvider for LspColors {
    fn document_colors(&self, text: &Rope, _: &mut Window, cx: &mut App) -> Task<Result<Vec<ColorInformation>>> {
        self.doc.sync(text);
        let params = DocumentColorParams {
            text_document: TextDocumentIdentifier {
                uri: self.doc.uri.clone(),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let server = self.doc.server.clone();
        let utf32 = server.uses_utf32();
        let text = text.clone();
        cx.background_spawn(async move {
            let mut colors = server.request::<DocumentColor>(params).await?;
            for c in &mut colors {
                c.range.start = to_chars(&text, c.range.start, utf32);
                c.range.end = to_chars(&text, c.range.end, utf32);
            }
            Ok(colors)
        })
    }
}

pub(crate) struct LspSemanticTokens {
    pub doc: Rc<DocSync>,
    pub legend: SemanticTokensLegend,
}

impl DocumentRangeSemanticTokensProvider for LspSemanticTokens {
    /// 部品は種類の名前をそのまま色分けのテーマで探すので、LSP の種類をテーマの名前に直して渡す。
    fn legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: self
                .legend
                .token_types
                .iter()
                .map(|t| SemanticTokenType::new(theme_name(t.as_str())))
                .collect(),
            token_modifiers: self.legend.token_modifiers.clone(),
        }
    }

    fn semantic_tokens(
        &self,
        text: &Rope,
        _: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<SemanticTokens>> {
        if !settings::ActiveSettings::get(cx).editor.semantic_highlighting {
            return Task::ready(Ok(SemanticTokens::default()));
        }
        self.doc.sync(text);
        let params = SemanticTokensParams {
            text_document: TextDocumentIdentifier {
                uri: self.doc.uri.clone(),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let server = self.doc.server.clone();
        let utf32 = server.uses_utf32();
        let text = text.clone();
        cx.background_spawn(async move {
            let tokens = match server.request::<SemanticTokensFullRequest>(params).await? {
                Some(SemanticTokensResult::Tokens(t)) => t,
                Some(SemanticTokensResult::Partial(p)) => SemanticTokens {
                    result_id: None,
                    data: p.data,
                },
                None => SemanticTokens::default(),
            };
            Ok(if utf32 {
                tokens
            } else {
                utf16_tokens_to_chars(&text, tokens)
            })
        })
    }
}

impl crate::Workspace {
    /// 引数のヒント（`textDocument/signatureHelp`）。サーバーが答えられなければ None。
    pub(crate) fn lsp_signature_help(
        &self,
        path: &std::path::Path,
        rope: &Rope,
        offset: usize,
        cx: &App,
    ) -> Option<Task<Option<editor::SignatureInfo>>> {
        let doc = self.lsp.docs.get(path)?.clone();
        doc.server.capabilities.signature_help_provider.as_ref()?;
        doc.sync(rope);
        let params = lsp_types::SignatureHelpParams {
            context: None,
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: doc.uri.clone() },
                position: doc.position(rope, offset),
            },
            work_done_progress_params: Default::default(),
        };
        let server = doc.server.clone();
        Some(cx.background_spawn(async move {
            let help = server
                .request::<lsp_types::request::SignatureHelpRequest>(params)
                .await
                .ok()??;
            signature_info(help)
        }))
    }
}

/// LSP の答えを、エディタが出す形にする。
pub(crate) fn signature_info(help: lsp_types::SignatureHelp) -> Option<editor::SignatureInfo> {
    let count = help.signatures.len();
    let index = (help.active_signature.unwrap_or(0) as usize).min(count.checked_sub(1)?);
    let sig = help.signatures.into_iter().nth(index)?;
    let active_param = sig.active_parameter.or(help.active_parameter).unwrap_or(0) as usize;
    let active = sig
        .parameters
        .as_ref()
        .and_then(|ps| ps.get(active_param))
        .and_then(|p| match &p.label {
            lsp_types::ParameterLabel::Simple(name) => {
                // 引数の名前は、`(` より後ろから探す（関数名と同じ名前の引数のため）。
                let from = sig.label.find('(').unwrap_or(0);
                sig.label[from..]
                    .find(name.as_str())
                    .map(|i| from + i..from + i + name.len())
            }
            lsp_types::ParameterLabel::LabelOffsets([a, b]) => {
                Some(utf16_to_byte(&sig.label, *a)..utf16_to_byte(&sig.label, *b))
            }
        });
    let doc = sig.documentation.map(|d| match d {
        lsp_types::Documentation::String(s) => s,
        lsp_types::Documentation::MarkupContent(m) => m.value,
    });
    let doc = doc
        .and_then(|d| d.split("\n\n").next().map(|p| p.trim().to_string()))
        .filter(|d| !d.is_empty());
    Some(editor::SignatureInfo {
        label: sig.label,
        active,
        doc,
        index,
        count,
    })
}

/// 文字列の中の UTF-16 の位置を、バイトの位置にする。
fn utf16_to_byte(s: &str, units: u32) -> usize {
    let mut seen = 0u32;
    for (i, c) in s.char_indices() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16() as u32;
    }
    s.len()
}

/// LSP の種類（`struct`・`parameter` など）を、色分けのテーマの名前にする。
/// テーマに無い種類（括弧・区切りなど）は空にして、文法による色分けをそのまま残す。
fn theme_name(lsp: &str) -> &'static str {
    match lsp {
        "namespace" | "type" | "class" | "interface" | "struct" | "typeParameter" | "builtinType" | "typeAlias"
        | "union" | "trait" => "type",
        "enum" => "enum",
        "enumMember" => "variant",
        "parameter" | "variable" => "variable",
        "selfKeyword" | "selfTypeKeyword" => "variable.special",
        "property" | "event" => "property",
        "function" | "method" | "macro" | "derive" => "function",
        "keyword" | "modifier" => "keyword",
        "comment" => "comment",
        "string" => "string",
        "regexp" => "string.regex",
        "escapeSequence" => "string.escape",
        "number" => "number",
        "boolean" => "boolean",
        "operator" => "operator",
        "decorator" | "attribute" | "builtinAttribute" => "attribute",
        "label" | "lifetime" => "label",
        "constant" => "constant",
        _ => "",
    }
}

/// UTF-16 で数えた token の位置と長さを、文字単位に直す（差分の形のまま）。
pub(crate) fn utf16_tokens_to_chars(text: &Rope, tokens: SemanticTokens) -> SemanticTokens {
    let (mut line, mut start) = (0u32, 0u32);
    // (行, 文字単位の開始) を覚えて、差分に戻す。
    let (mut prev_line, mut prev_start) = (0u32, 0u32);
    let mut out = Vec::with_capacity(tokens.data.len());
    let mut line_text = String::new();
    let mut cached_line = u32::MAX;
    for t in tokens.data {
        if t.delta_line > 0 {
            line += t.delta_line;
            start = t.delta_start;
        } else {
            start += t.delta_start;
        }
        if cached_line != line {
            line_text = text.slice_line(line as usize).to_string();
            cached_line = line;
        }
        let chars_before = utf16_to_chars(&line_text, start);
        let chars_len = utf16_to_chars(&line_text, start + t.length) - chars_before;
        let delta_line = line - prev_line;
        let delta_start = if delta_line == 0 {
            chars_before - prev_start
        } else {
            chars_before
        };
        out.push(SemanticToken {
            delta_line,
            delta_start,
            length: chars_len,
            token_type: t.token_type,
            token_modifiers_bitset: t.token_modifiers_bitset,
        });
        prev_line = line;
        prev_start = chars_before;
    }
    SemanticTokens {
        result_id: tokens.result_id,
        data: out,
    }
}

/// 行の中の UTF-16 の位置を、文字の数にする。
fn utf16_to_chars(line: &str, units: u32) -> u32 {
    let mut seen = 0u32;
    let mut chars = 0u32;
    for c in line.chars() {
        if seen >= units {
            break;
        }
        seen += c.len_utf16() as u32;
        chars += 1;
    }
    chars
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(delta_line: u32, delta_start: u32, length: u32) -> SemanticToken {
        SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type: 0,
            token_modifiers_bitset: 0,
        }
    }

    #[test]
    fn picks_the_active_parameter() {
        let help: lsp_types::SignatureHelp = serde_json::from_value(serde_json::json!({
            "signatures": [{
                "label": "fn add(a: i32, b: i32) -> i32",
                "documentation": {"kind": "markdown", "value": "足す。\n\nくわしく。"},
                "parameters": [{"label": "a: i32"}, {"label": [15, 21]}]
            }],
            "activeSignature": 0,
            "activeParameter": 1
        }))
        .unwrap();
        let info = signature_info(help).unwrap();
        assert_eq!(&info.label[info.active.clone().unwrap()], "b: i32");
        assert_eq!(info.doc.as_deref(), Some("足す。"));
        assert_eq!(info.count, 1);
    }

    #[test]
    fn maps_lsp_types_to_theme_names() {
        assert_eq!(theme_name("struct"), "type");
        assert_eq!(theme_name("parameter"), "variable");
        assert_eq!(theme_name("enumMember"), "variant");
        assert_eq!(theme_name("parenthesis"), "");
    }

    #[test]
    fn converts_utf16_columns_to_chars() {
        // "😀" は UTF-16 で 2 つ分、文字では 1 つ。
        let text = Rope::from("let 😀a = b;\nx");
        let tokens = SemanticTokens {
            result_id: None,
            data: vec![tok(0, 0, 3), tok(0, 4, 3), tok(0, 2, 1), tok(1, 0, 1)],
        };
        let out = utf16_tokens_to_chars(&text, tokens).data;
        assert_eq!(out, vec![tok(0, 0, 3), tok(0, 4, 2), tok(0, 1, 1), tok(1, 0, 1)]);
    }
}
