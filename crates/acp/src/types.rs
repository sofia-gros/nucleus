//! ACP（Agent Client Protocol）の型のうち、Nucleus が使うもの。
//!
//! 届くものは、知らない欄や知らない種類があっても読めるように、ゆるく読む（[`Update::parse`] など）。
//! 決まりは <https://agentclientprotocol.com> の v1。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 話せる決まりの版。
pub const PROTOCOL_VERSION: u16 = 1;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResponse {
    #[serde(default)]
    pub protocol_version: u16,
    #[serde(default)]
    pub agent_capabilities: AgentCapabilities,
    #[serde(default)]
    pub auth_methods: Vec<AuthMethod>,
    #[serde(default)]
    pub agent_info: Option<Implementation>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    #[serde(default)]
    pub load_session: bool,
    #[serde(default)]
    pub prompt_capabilities: PromptCapabilities,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCapabilities {
    #[serde(default)]
    pub image: bool,
    #[serde(default)]
    pub embedded_context: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Implementation {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// ログインのしかた。
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionResponse {
    pub session_id: String,
    #[serde(default)]
    pub modes: Option<SessionModeState>,
}

/// 会話のモード（例: 「すべて聞く」「編集は聞かない」「計画だけ」）。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModeState {
    pub current_mode_id: String,
    #[serde(default)]
    pub available_modes: Vec<SessionMode>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SessionMode {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// 1 回のやり取りが終わったわけ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    Other(String),
}

impl StopReason {
    pub fn parse(s: &str) -> StopReason {
        match s {
            "end_turn" => StopReason::EndTurn,
            "max_tokens" => StopReason::MaxTokens,
            "max_turn_requests" => StopReason::MaxTurnRequests,
            "refusal" => StopReason::Refusal,
            "cancelled" => StopReason::Cancelled,
            other => StopReason::Other(other.to_string()),
        }
    }
}

/// こちらから送る中身（プロンプト）。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    /// ファイルへの参照（中身は AI が読む）。
    ResourceLink {
        name: String,
        uri: String,
    },
    /// ファイルの中身をそのまま渡す（`embeddedContext` が使えるとき）。
    Resource {
        resource: TextResource,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextResource {
    pub uri: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// 届いた中身（文・画像・ファイルへの参照）。
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    Image,
    Link { name: String, uri: String },
    Other,
}

impl Content {
    pub fn parse(v: &Value) -> Content {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        match v.get("type").and_then(Value::as_str) {
            Some("text") => Content::Text(s("text").unwrap_or_default()),
            Some("image") => Content::Image,
            Some("resource_link") => Content::Link {
                name: s("name").unwrap_or_default(),
                uri: s("uri").unwrap_or_default(),
            },
            Some("resource") => {
                let r = v.get("resource");
                let uri = r
                    .and_then(|r| r.get("uri"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                Content::Link {
                    name: uri.rsplit('/').next().unwrap_or_default().to_string(),
                    uri,
                }
            }
            _ => Content::Other,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Content::Text(t) => Some(t),
            _ => None,
        }
    }
}

/// ツールの実行の中身。
#[derive(Clone, Debug, PartialEq)]
pub enum ToolContent {
    Content(Content),
    /// ファイルの変更（`old_text` が無ければ新しいファイル）。
    Diff {
        path: String,
        old_text: Option<String>,
        new_text: String,
    },
    Terminal(String),
    Other,
}

impl ToolContent {
    fn parse(v: &Value) -> ToolContent {
        match v.get("type").and_then(Value::as_str) {
            Some("content") => ToolContent::Content(v.get("content").map(Content::parse).unwrap_or(Content::Other)),
            Some("diff") => ToolContent::Diff {
                path: str_of(v, "path").unwrap_or_default(),
                old_text: str_of(v, "oldText"),
                new_text: str_of(v, "newText").unwrap_or_default(),
            },
            Some("terminal") => ToolContent::Terminal(str_of(v, "terminalId").unwrap_or_default()),
            _ => ToolContent::Other,
        }
    }
}

/// ツールが触るファイルの場所。
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub path: String,
    pub line: Option<u32>,
}

/// ツールの実行の状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ToolStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl ToolStatus {
    fn parse(s: &str) -> Option<ToolStatus> {
        Some(match s {
            "pending" => ToolStatus::Pending,
            "in_progress" => ToolStatus::InProgress,
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => return None,
        })
    }
}

/// ツールの実行（新しく始まったもの・変わったところ）。変わったところでは、届いた欄だけが Some。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub title: Option<String>,
    /// `read`・`edit`・`delete`・`move`・`search`・`execute`・`think`・`fetch`・`other` など。
    pub kind: Option<String>,
    pub status: Option<ToolStatus>,
    pub content: Option<Vec<ToolContent>>,
    pub locations: Option<Vec<Location>>,
    pub raw_input: Option<Value>,
}

impl ToolCall {
    pub fn parse(v: &Value) -> ToolCall {
        ToolCall {
            id: str_of(v, "toolCallId").unwrap_or_default(),
            title: str_of(v, "title"),
            kind: str_of(v, "kind"),
            status: v.get("status").and_then(Value::as_str).and_then(ToolStatus::parse),
            content: v
                .get("content")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(ToolContent::parse).collect()),
            locations: v.get("locations").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|l| {
                        Some(Location {
                            path: str_of(l, "path")?,
                            line: l.get("line").and_then(Value::as_u64).map(|n| n as u32),
                        })
                    })
                    .collect()
            }),
            raw_input: v.get("rawInput").filter(|r| !r.is_null()).cloned(),
        }
    }

    /// 変わったところを重ねる。
    pub fn merge(&mut self, update: ToolCall) {
        if update.title.is_some() {
            self.title = update.title;
        }
        if update.kind.is_some() {
            self.kind = update.kind;
        }
        if update.status.is_some() {
            self.status = update.status;
        }
        if update.content.is_some() {
            self.content = update.content;
        }
        if update.locations.is_some() {
            self.locations = update.locations;
        }
        if update.raw_input.is_some() {
            self.raw_input = update.raw_input;
        }
    }
}

/// 計画の 1 項目。
#[derive(Clone, Debug, PartialEq)]
pub struct PlanEntry {
    pub content: String,
    /// `pending`・`in_progress`・`completed`。
    pub status: String,
}

/// AI が使える「/」のコマンド。
#[derive(Clone, Debug, PartialEq)]
pub struct AvailableCommand {
    pub name: String,
    pub description: String,
}

/// 会話の更新（`session/update`）。
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    UserMessage(Content),
    AgentMessage(Content),
    AgentThought(Content),
    ToolCall(ToolCall),
    ToolCallUpdate(ToolCall),
    Plan(Vec<PlanEntry>),
    CurrentMode(String),
    AvailableCommands(Vec<AvailableCommand>),
    /// 知らない種類（名前だけ）。
    Other(String),
}

impl Update {
    pub fn parse(v: &Value) -> Update {
        let kind = v.get("sessionUpdate").and_then(Value::as_str).unwrap_or_default();
        let content = || v.get("content").map(Content::parse).unwrap_or(Content::Other);
        match kind {
            "user_message_chunk" => Update::UserMessage(content()),
            "agent_message_chunk" => Update::AgentMessage(content()),
            "agent_thought_chunk" => Update::AgentThought(content()),
            "tool_call" => Update::ToolCall(ToolCall::parse(v)),
            "tool_call_update" => Update::ToolCallUpdate(ToolCall::parse(v)),
            "plan" => Update::Plan(plan_entries(v.get("entries"))),
            // 新しい形: `plan_update` の `plan` に `items` か `markdown`。
            "plan_update" => {
                let plan = v.get("plan");
                match plan.and_then(|p| p.get("type")).and_then(Value::as_str) {
                    Some("markdown") => Update::Plan(
                        plan.and_then(|p| str_of(p, "markdown"))
                            .map(|m| {
                                vec![PlanEntry {
                                    content: m,
                                    status: "pending".into(),
                                }]
                            })
                            .unwrap_or_default(),
                    ),
                    _ => Update::Plan(plan_entries(plan.and_then(|p| p.get("entries").or(p.get("items"))))),
                }
            }
            "plan_removed" => Update::Plan(Vec::new()),
            "current_mode_update" => Update::CurrentMode(str_of(v, "currentModeId").unwrap_or_default()),
            "available_commands_update" => Update::AvailableCommands(
                v.get("availableCommands")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|c| {
                                Some(AvailableCommand {
                                    name: str_of(c, "name")?,
                                    description: str_of(c, "description").unwrap_or_default(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            other => Update::Other(other.to_string()),
        }
    }
}

fn plan_entries(v: Option<&Value>) -> Vec<PlanEntry> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some(PlanEntry {
                        content: str_of(e, "content")?,
                        status: str_of(e, "status").unwrap_or_else(|| "pending".into()),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 許可の選択肢。
#[derive(Clone, Debug, PartialEq)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// `allow_once`・`allow_always`・`reject_once`・`reject_always`。
    pub kind: String,
}

impl PermissionOption {
    pub fn allows(&self) -> bool {
        self.kind.starts_with("allow")
    }
}

/// AI からの頼みごと（`session/request_permission`・`fs/*`）。
#[derive(Clone, Debug, PartialEq)]
pub enum AgentCall {
    /// ツールを動かしてよいか聞く。
    RequestPermission {
        session_id: String,
        tool_call: ToolCall,
        options: Vec<PermissionOption>,
    },
    /// ファイルを読む（開いていれば、保存していない中身）。`line` は 1 から。
    ReadTextFile {
        session_id: String,
        path: String,
        line: Option<u32>,
        limit: Option<u32>,
    },
    /// ファイルに書く。
    WriteTextFile {
        session_id: String,
        path: String,
        content: String,
    },
}

impl AgentCall {
    /// 知らない頼みごとは None。
    pub fn parse(method: &str, p: &Value) -> Option<AgentCall> {
        let session_id = str_of(p, "sessionId").unwrap_or_default();
        let u32_of = |k: &str| p.get(k).and_then(Value::as_u64).map(|n| n as u32);
        Some(match method {
            "session/request_permission" => AgentCall::RequestPermission {
                session_id,
                tool_call: p.get("toolCall").map(ToolCall::parse).unwrap_or_default(),
                options: p
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|o| {
                                Some(PermissionOption {
                                    id: str_of(o, "optionId")?,
                                    name: str_of(o, "name").unwrap_or_default(),
                                    kind: str_of(o, "kind").unwrap_or_default(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            "fs/read_text_file" => AgentCall::ReadTextFile {
                session_id,
                path: str_of(p, "path")?,
                line: u32_of("line"),
                limit: u32_of("limit"),
            },
            "fs/write_text_file" => AgentCall::WriteTextFile {
                session_id,
                path: str_of(p, "path")?,
                content: str_of(p, "content")?,
            },
            _ => return None,
        })
    }
}

/// 許可の答え（選んだもの。None は取り消し）。
pub fn permission_outcome(option_id: Option<&str>) -> Value {
    match option_id {
        Some(id) => serde_json::json!({ "outcome": { "outcome": "selected", "optionId": id } }),
        None => serde_json::json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// `line`（1 から）と `limit` で、文の一部を切り出す。
pub fn slice_lines(text: &str, line: Option<u32>, limit: Option<u32>) -> String {
    if line.is_none() && limit.is_none() {
        return text.to_string();
    }
    let start = line.unwrap_or(1).max(1) as usize - 1;
    let take = limit.map_or(usize::MAX, |n| n as usize);
    let mut out = String::new();
    for l in text.split_inclusive('\n').skip(start).take(take) {
        out.push_str(l);
    }
    out
}

fn str_of(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn message_chunks_and_unknown_updates_parse() {
        let u = Update::parse(&json!({
            "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "こんにちは" }
        }));
        assert_eq!(u, Update::AgentMessage(Content::Text("こんにちは".into())));
        let u = Update::parse(&json!({ "sessionUpdate": "usage_update", "used": 3 }));
        assert_eq!(u, Update::Other("usage_update".into()));
    }

    #[test]
    fn tool_calls_parse_and_merge() {
        let Update::ToolCall(mut call) = Update::parse(&json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "t1",
            "title": "Read main.rs",
            "kind": "read",
            "status": "pending",
            "locations": [{ "path": "/p/main.rs", "line": 3 }]
        })) else {
            panic!("tool call");
        };
        assert_eq!(call.kind.as_deref(), Some("read"));
        assert_eq!(call.status, Some(ToolStatus::Pending));
        let Update::ToolCallUpdate(update) = Update::parse(&json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "t1",
            "status": "completed",
            "content": [
                { "type": "diff", "path": "/p/main.rs", "oldText": "a", "newText": "b" },
                { "type": "content", "content": { "type": "text", "text": "ok" } }
            ]
        })) else {
            panic!("update");
        };
        call.merge(update);
        assert_eq!(call.title.as_deref(), Some("Read main.rs"), "届かなかった欄は残る");
        assert_eq!(call.status, Some(ToolStatus::Completed));
        assert_eq!(
            call.content.unwrap(),
            vec![
                ToolContent::Diff {
                    path: "/p/main.rs".into(),
                    old_text: Some("a".into()),
                    new_text: "b".into()
                },
                ToolContent::Content(Content::Text("ok".into())),
            ]
        );
    }

    #[test]
    fn plans_parse_in_both_shapes() {
        let old = Update::parse(&json!({
            "sessionUpdate": "plan",
            "entries": [{ "content": "読む", "priority": "high", "status": "in_progress" }]
        }));
        assert_eq!(
            old,
            Update::Plan(vec![PlanEntry {
                content: "読む".into(),
                status: "in_progress".into()
            }])
        );
        let new = Update::parse(&json!({
            "sessionUpdate": "plan_update",
            "plan": { "type": "items", "entries": [{ "content": "書く", "priority": "low", "status": "pending" }] }
        }));
        assert_eq!(
            new,
            Update::Plan(vec![PlanEntry {
                content: "書く".into(),
                status: "pending".into()
            }])
        );
    }

    #[test]
    fn agent_calls_parse() {
        let call = AgentCall::parse(
            "session/request_permission",
            &json!({
                "sessionId": "s",
                "toolCall": { "toolCallId": "t", "title": "rm -rf build" },
                "options": [
                    { "optionId": "a", "name": "Allow", "kind": "allow_once" },
                    { "optionId": "r", "name": "Reject", "kind": "reject_once" }
                ]
            }),
        )
        .unwrap();
        let AgentCall::RequestPermission { options, tool_call, .. } = call else {
            panic!("permission");
        };
        assert_eq!(tool_call.title.as_deref(), Some("rm -rf build"));
        assert!(options[0].allows() && !options[1].allows());
        assert!(AgentCall::parse("terminal/create", &json!({})).is_none());
        assert_eq!(
            permission_outcome(Some("a")),
            json!({ "outcome": { "outcome": "selected", "optionId": "a" } })
        );
    }

    #[test]
    fn prompts_serialize_as_tagged_blocks() {
        let v = serde_json::to_value(vec![
            ContentBlock::Text { text: "hi".into() },
            ContentBlock::ResourceLink {
                name: "a.rs".into(),
                uri: "file:///a.rs".into(),
            },
        ])
        .unwrap();
        assert_eq!(
            v,
            json!([
                { "type": "text", "text": "hi" },
                { "type": "resource_link", "name": "a.rs", "uri": "file:///a.rs" }
            ])
        );
    }

    #[test]
    fn lines_are_sliced_from_one() {
        let t = "a\nb\nc\n";
        assert_eq!(slice_lines(t, None, None), t);
        assert_eq!(slice_lines(t, Some(2), None), "b\nc\n");
        assert_eq!(slice_lines(t, Some(2), Some(1)), "b\n");
        assert_eq!(slice_lines(t, None, Some(1)), "a\n");
    }
}
