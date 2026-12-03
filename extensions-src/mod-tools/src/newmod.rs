//! 新しい Mod を作るフォーム（エディタのタブ、`new@form`）。
//!
//! 作るのは公式の道具（`cargo sunrise-mod new` / `cargo horizon-mod new`）に任せる。ひな形をこちらで持たないので、
//! SDK の版が変わっても直す必要がない。フォームは道具の選択肢を分かりやすく並べ、終わったら作者・説明・PlutoLib を
//! マニフェストに書き足して、そのフォルダを開く。

use nucleus_extension_api::{
    host,
    ui::{
        ButtonVariant, El, FieldKind, Size, Tone, UiEvent, button, choice, field, form_field, h_stack, input, pane,
        scroll, section, text, v_stack,
    },
};

use crate::project::{Platform, check_id, folder_from_id, id_from_name};

pub const VIEW: &str = "new@form";
const TASK: &str = "new";

#[derive(Default)]
pub struct NewMod {
    pub platform: Option<Platform>,
    /// コードの Mod（Rust）。
    pub native: bool,
    pub name: String,
    pub id: String,
    /// ID を自分で書き換えた（名前から作らない）。
    pub id_edited: bool,
    /// ID の入力欄を書き換えるとき増やす。
    pub id_rev: u32,
    /// 作る場所（絶対パス）。
    pub parent: Option<String>,
    pub sunrise_build: String,
    pub horizon_commit: String,
    pub pluto: bool,
    pub author: String,
    pub description: String,
    pub busy: bool,
    pub error: Option<String>,
    /// 道具が入っていないようだ。
    pub missing_tool: bool,
}

impl NewMod {
    fn platform(&self) -> Platform {
        self.platform.unwrap_or(Platform::Sunrise)
    }

    /// 作るフォルダ（絶対パス）。
    fn target(&self) -> Option<String> {
        let parent = self.parent.as_ref()?;
        let sep = if parent.contains('\\') && !parent.contains('/') {
            '\\'
        } else {
            '/'
        };
        Some(format!(
            "{}{sep}{}",
            parent.trim_end_matches(['/', '\\']),
            folder_from_id(&self.id)
        ))
    }

    /// 作れない理由。
    fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Give the mod a name.".into());
        }
        if let Some(e) = check_id(&self.id) {
            return Some(e.into());
        }
        let parent = self.parent.as_ref()?;
        if let Ok(entries) = host::list_dir(parent)
            && entries.iter().any(|e| e.name == folder_from_id(&self.id))
        {
            return Some(format!("`{}` already exists in this folder.", folder_from_id(&self.id)));
        }
        if self.native && self.platform() == Platform::Sunrise && !build_ok(&self.sunrise_build) {
            return Some("The Sunrise build is a release tag (nightly-…, 26.3-0.1.0, dev-…) or a commit.".into());
        }
        if self.native && self.platform() == Platform::Horizon && !commit_ok(&self.horizon_commit) {
            return Some("The Horizon commit is 7 to 40 hexadecimal characters.".into());
        }
        None
    }

    /// 道具に渡す引数（`cargo` の後ろ）。
    pub fn args(&self) -> Vec<String> {
        let p = self.platform();
        let mut a = vec![p.tool().to_string(), "new".into(), folder_from_id(&self.id)];
        a.push("--name".into());
        a.push(self.name.trim().to_string());
        if self.native {
            a.push("--template".into());
            a.push("native".into());
            match p {
                Platform::Sunrise if !self.sunrise_build.trim().is_empty() => {
                    a.push("--sunrise".into());
                    a.push(self.sunrise_build.trim().to_string());
                }
                Platform::Horizon if !self.horizon_commit.trim().is_empty() => {
                    a.push("--horizon".into());
                    a.push(self.horizon_commit.trim().to_string());
                }
                _ => {}
            }
        }
        a
    }
}

fn build_ok(b: &str) -> bool {
    let b = b.trim();
    b.is_empty()
        || b.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

fn commit_ok(c: &str) -> bool {
    let c = c.trim();
    c.is_empty() || ((7..=40).contains(&c.len()) && c.chars().all(|c| c.is_ascii_hexdigit()))
}

/// フォームを開く。
pub fn open(m: &mut NewMod) {
    if m.parent.is_none() && crate::project::detect().is_none() {
        m.parent = host::workspace_root();
    }
    if let Err(e) = host::open_tab("new", "form", "New Mod") {
        host::notify(host::NotificationLevel::Error, &e);
    }
}

pub fn handle(m: &mut NewMod, key: &str, event: UiEvent) {
    match (key, event) {
        ("platform", UiEvent::Change(v)) => {
            m.platform = Some(if v == "horizon" {
                Platform::Horizon
            } else {
                Platform::Sunrise
            });
        }
        ("kind", UiEvent::Change(v)) => m.native = v == "code",
        ("name", UiEvent::Change(v)) => {
            m.name = v;
            if !m.id_edited {
                m.id = id_from_name(&m.name);
                m.id_rev = m.id_rev.wrapping_add(1);
            }
        }
        ("id", UiEvent::Change(v)) => {
            if v != m.id {
                m.id = v;
                m.id_edited = true;
            }
        }
        ("build", UiEvent::Change(v)) => m.sunrise_build = v,
        ("commit", UiEvent::Change(v)) => m.horizon_commit = v,
        ("pluto", UiEvent::Change(v)) => m.pluto = v == "true",
        ("author", UiEvent::Change(v)) => m.author = v,
        ("description", UiEvent::Change(v)) => m.description = v,
        ("browse", UiEvent::Click) => host::pick_folder(VIEW, "parent", "Choose where to make the mod"),
        ("parent", UiEvent::Submit(path)) => m.parent = Some(path),
        ("create", UiEvent::Click) => create(m),
        ("stop", UiEvent::Click) => host::stop_task(TASK),
        ("install-horizon", UiEvent::Click) => {
            let args = [
                "install",
                "--git",
                "https://github.com/horizon-rust/horizon",
                "cargo-horizon-mod",
            ];
            if let Err(e) = host::run_in_terminal("Install cargo-horizon-mod", "cargo", &args.map(String::from), None) {
                m.error = Some(e);
            }
        }
        _ => {}
    }
}

fn create(m: &mut NewMod) {
    if m.busy || m.problem().is_some() {
        return;
    }
    let Some(parent) = m.parent.clone() else { return };
    m.error = None;
    m.missing_tool = false;
    let title = format!("New mod: {}", m.name.trim());
    match host::spawn_task(TASK, &title, "cargo", &m.args(), Some(&parent)) {
        Ok(()) => m.busy = true,
        Err(e) => m.error = Some(e),
    }
}

/// `$task` の `new` が終わった。作れたら、作ったフォルダ。
pub fn finished(m: &mut NewMod, code: i32, output: &str) -> Option<String> {
    m.busy = false;
    if code != 0 {
        let lower = output.to_ascii_lowercase();
        m.missing_tool = lower.contains("no such command") || lower.contains("no such subcommand");
        let last = output
            .lines()
            .rev()
            .find(|l| l.trim_start().starts_with("error"))
            .unwrap_or("The tool stopped with an error. See the Output panel.");
        m.error = Some(last.trim().to_string());
        return None;
    }
    let target = m.target()?;
    if let Err(e) = finish_files(m, &target) {
        host::notify(host::NotificationLevel::Warning, &format!("The mod was made, but: {e}"));
    }
    if let Err(e) = host::open_folder(&target) {
        m.error = Some(e);
    }
    Some(target)
}

/// 道具が作ったマニフェストに、作者・説明・PlutoLib を書き足す。
fn finish_files(m: &NewMod, target: &str) -> Result<(), String> {
    let p = m.platform();
    if p == Platform::Horizon && m.native {
        if m.pluto {
            let path = format!("{target}/horizon-mixin.toml");
            let text = host::read_file(&path)?;
            host::write_file(&path, &add_dependency(&text, "pluto_lib", "\"^0.1\""))?;
        }
        return Ok(());
    }
    let path = format!(
        "{target}/{}",
        if p == Platform::Sunrise {
            "sunrise-mod.toml"
        } else {
            "horizon-mod.toml"
        }
    );
    let mut text = host::read_file(&path)?;
    if !m.description.trim().is_empty() {
        text = set_top_key(&text, "description", &toml_string(m.description.trim()));
    }
    if !m.author.trim().is_empty() {
        text = set_top_key(&text, "authors", &format!("[{}]", toml_string(m.author.trim())));
    }
    host::write_file(&path, &text)
}

pub fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// いちばん上（最初の `[表]` の前）のキーを置き換える。無ければ `name` の次（無ければ表の前）に足す。
pub fn set_top_key(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let end = lines
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .unwrap_or(lines.len());
    let is_key = |l: &str, k: &str| {
        let t = l.trim_start();
        t.strip_prefix(k).is_some_and(|r| r.trim_start().starts_with('='))
    };
    let new = format!("{key} = {value}");
    if let Some(i) = (0..end).find(|&i| is_key(&lines[i], key)) {
        lines[i] = new;
    } else {
        let at = (0..end).find(|&i| is_key(&lines[i], "name")).map_or_else(
            || {
                // 表の前の空行の手前に入れる。
                let mut e = end;
                while e > 0 && lines[e - 1].trim().is_empty() {
                    e -= 1;
                }
                e
            },
            |i| i + 1,
        );
        lines.insert(at, new);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `[dependencies]` に足す（無ければ表を作る）。もうあれば何もしない。
pub fn add_dependency(text: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = lines.iter().position(|l| l.trim() == "[dependencies]");
    let entry = format!("{name} = {value}");
    match header {
        Some(h) => {
            let end = (h + 1..lines.len())
                .find(|&i| lines[i].trim_start().starts_with('['))
                .unwrap_or(lines.len());
            if (h + 1..end).any(|i| lines[i].trim_start().starts_with(name)) {
                return text.to_string();
            }
            let mut at = end;
            while at > h + 1 && lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            lines.insert(at, entry);
        }
        None => {
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push("[dependencies]".into());
            lines.push(entry);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// 作られるものの木（道具の版で少し違うことがある）。行と、その説明（無ければ空）。
fn preview(m: &NewMod) -> Vec<(String, &'static str)> {
    let id = if m.id.is_empty() {
        "my_mod".to_string()
    } else {
        m.id.clone()
    };
    let dir = folder_from_id(&id);
    let mut t: Vec<(String, &'static str)> = vec![(format!("{dir}/"), "")];
    let mut add = |l: String, note: &'static str| t.push((l, note));
    match (m.platform(), m.native) {
        (Platform::Sunrise, false) => {
            add("├ sunrise-mod.toml".into(), "");
            add("├ page.toml, page/".into(), "your mod's page");
            add(format!("├ assets/{id}/"), "models, lang");
            add(format!("└ data/{id}/"), "blocks, loot, recipes");
        }
        (Platform::Sunrise, true) => {
            add("├ sunrise-mod.toml".into(), "[native] pins the build");
            add("├ Cargo.toml".into(), "the SDK's API crate");
            add("├ src/lib.rs".into(), "your hooks");
            add("├ page.toml, page/".into(), "");
            add("├ assets/  data/".into(), "");
            add("└ .sunrise/sdk/".into(), "fetched, not committed");
        }
        (Platform::Horizon, false) => {
            add("├ horizon-mod.toml".into(), "");
            add(format!("├ assets/{id}/"), "models, lang");
            add(format!("└ data/{id}/"), "blocks, loot, recipes");
        }
        (Platform::Horizon, true) => {
            add("├ horizon-mixin.toml".into(), "pinned Horizon commit");
            add("└ [api] crate".into(), "Cargo.toml, src/lib.rs");
            if m.pluto {
                add("  + pluto_lib = \"^0.1\"".into(), "PlutoLib");
            }
        }
    }
    t
}

pub fn render(m: &NewMod) -> El {
    let p = m.platform();
    form_field(
        "platform",
        &field(
            FieldKind::Cards,
            if p == Platform::Horizon { "horizon" } else { "sunrise" },
            vec![
                with_detail(
                    choice("sunrise", "Sunrise"),
                    "sun",
                    "Hooks with NeoForge / Fabric names, a signed SDK per build",
                ),
                with_detail(
                    choice("horizon", "Horizon"),
                    "rocket",
                    "Content mods and native trait mods",
                ),
            ],
        ),
    );
    form_field(
        "kind",
        &field(
            FieldKind::Cards,
            if m.native { "code" } else { "content" },
            vec![
                with_detail(
                    choice("content", "Content"),
                    "blocks",
                    "Blocks, items, recipes and loot — JSON only",
                ),
                with_detail(choice("code", "Code"), "code", "Rust that runs in the game"),
            ],
        ),
    );
    let mut form = v_stack()
        .padding(Size::Lg)
        .gap(Size::Md)
        .child(text("New mod").bold().size(Size::Lg))
        .child(
            text(format!(
                "The official tool (cargo {}) makes the project, so it always matches the game's SDK.",
                p.tool()
            ))
            .tone(Tone::Muted),
        )
        .child(label("Game"))
        .child(input("platform"))
        .child(label("Kind"))
        .child(input("kind"))
        .child(label("Name"))
        .child(input("name").placeholder("Glowing Blocks").value(m.name.clone()))
        .child(label("Mod ID"))
        .child(
            input("id")
                .placeholder("glowing_blocks")
                .value(m.id.clone())
                .revision(m.id_rev),
        );
    form = form.child(
        text(match check_id(&m.id) {
            Some(e) if !m.id.is_empty() || !m.name.is_empty() => e.to_string(),
            _ => format!(
                "Your files live in assets/{0}/ and data/{0}/, and your blocks are {0}:<name>.",
                if m.id.is_empty() { "<id>" } else { &m.id }
            ),
        })
        .size(Size::Xs)
        .tone(if check_id(&m.id).is_some() && !m.name.is_empty() {
            Tone::Danger
        } else {
            Tone::Muted
        }),
    );
    form = form.child(label("Location")).child(
        h_stack()
            .gap(Size::Sm)
            .child(match m.target() {
                Some(t) => text(t).mono(),
                // まだ選んでいないときは、パスではないのでふつうの字で。
                None => text("No folder chosen yet").tone(Tone::Muted),
            })
            .child(button("browse").label("Browse…").icon("folder-open")),
    );
    if m.native {
        match p {
            Platform::Sunrise => {
                form = form
                    .child(label("Sunrise build"))
                    .child(input("build").placeholder("Latest Nightly").value(m.sunrise_build.clone()))
                    .child(
                        text("A release tag (nightly-<date>, 26.3-0.1.0) or a commit. Move it later with cargo sunrise-mod pin.")
                            .size(Size::Xs)
                            .tone(Tone::Muted),
                    );
            }
            Platform::Horizon => {
                form_field(
                    "pluto",
                    &field(FieldKind::Checkbox, if m.pluto { "true" } else { "false" }, vec![]),
                );
                form = form
                    .child(label("Horizon commit"))
                    .child(input("commit").placeholder("Unpinned").value(m.horizon_commit.clone()))
                    .child(
                        h_stack()
                            .gap(Size::Sm)
                            .child(input("pluto"))
                            .child(text("Use PlutoLib — the Fabric API of Horizon")),
                    );
            }
        }
    }
    if !(p == Platform::Horizon && m.native) {
        form = form
            .child(label("Author (optional)"))
            .child(input("author").value(m.author.clone()))
            .child(label("Description (optional)"))
            .child(input("description").value(m.description.clone()));
    }
    let problem = m.problem();
    let mut actions = h_stack().gap(Size::Sm).child(
        button("create")
            .label(if m.busy { "Creating…" } else { "Create" })
            .icon(if m.busy { "loader-circle" } else { "folder-plus" })
            .variant(ButtonVariant::Primary)
            .disabled(m.busy || problem.is_some() || m.parent.is_none()),
    );
    if m.busy {
        actions = actions
            .child(
                button("stop")
                    .label("Stop")
                    .icon("square")
                    .variant(ButtonVariant::Ghost),
            )
            .child(text("Running the tool — see the Output panel.").tone(Tone::Muted));
    } else if let Some(pr) = problem.filter(|_| !m.name.is_empty()) {
        actions = actions.child(text(pr).tone(Tone::Warning).size(Size::Xs));
    } else if m.name.trim().is_empty() {
        // 押せない理由をいつも出す（灰色のボタンだけでは分からない）。
        actions = actions.child(
            text("Give the mod a name to continue.")
                .tone(Tone::Muted)
                .size(Size::Xs),
        );
    } else if m.parent.is_none() {
        actions = actions.child(
            text("Choose where to create it (Browse…).")
                .tone(Tone::Muted)
                .size(Size::Xs),
        );
    }
    form = form.child(actions);
    if let Some(e) = &m.error {
        form = form.child(text(e.clone()).tone(Tone::Danger).mono().size(Size::Xs));
    }
    if m.missing_tool {
        let mut help = v_stack()
            .gap(Size::Xs)
            .child(text(format!("cargo {} is not installed.", p.tool())).bold());
        help = match p {
            Platform::Horizon => help
                .child(text("Install it from Horizon's repository (needs Rust):").tone(Tone::Muted))
                .child(text("cargo install --git https://github.com/horizon-rust/horizon cargo-horizon-mod").mono())
                .child(h_stack().child(button("install-horizon").label("Install in a terminal").icon("terminal"))),
            Platform::Sunrise => help.child(
                text("Take the signed tool from the release the Nightly names — see \"Install the mod tool\" in the Sunrise modding book.")
                    .tone(Tone::Muted),
            ),
        };
        form = form.child(help);
    }
    // VS Code の「新しいプロジェクト」と同じく、右に「作られるもの」の欄（決まった幅）。
    let mut files = section("files", "Files the tool makes");
    for (l, note) in preview(m) {
        let mut row = v_stack().child(text(l).mono().size(Size::Xs));
        if !note.is_empty() {
            row = row.child(text(format!("    {note}")).size(Size::Xs).tone(Tone::Muted));
        }
        files = files.child(row);
    }
    files = files.child(
        text("The exact files come from the tool, so a newer version may add more.")
            .size(Size::Xs)
            .tone(Tone::Muted),
    );
    pane("files", 340.0);
    h_stack().grow().child(scroll().child(form)).child(files)
}

fn label(t: &str) -> El {
    text(t).bold().size(Size::Xs).tone(Tone::Muted)
}

fn with_detail(mut c: host::Choice, icon: &str, detail: &str) -> host::Choice {
    c.icon = Some(icon.into());
    c.detail = Some(detail.into());
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_the_manifest() {
        let t = "id = \"a\"\nname = \"A\"\nversion = \"0.1.0\"\n\n[native]\nsunrise = \"x\"\n";
        let t2 = set_top_key(t, "description", "\"hi\"");
        assert_eq!(
            t2,
            "id = \"a\"\nname = \"A\"\ndescription = \"hi\"\nversion = \"0.1.0\"\n\n[native]\nsunrise = \"x\"\n"
        );
        let t3 = set_top_key(&t2, "description", "\"bye\"");
        assert!(t3.contains("description = \"bye\"") && !t3.contains("hi"));
        assert_eq!(toml_string("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn adds_pluto() {
        let t = "[mod]\nid = \"x\"\n";
        let t2 = add_dependency(t, "pluto_lib", "\"^0.1\"");
        assert_eq!(t2, "[mod]\nid = \"x\"\n\n[dependencies]\npluto_lib = \"^0.1\"\n");
        assert_eq!(add_dependency(&t2, "pluto_lib", "\"^0.1\""), t2);
        let t3 = "[dependencies]\nother = \"1\"\n\n[api]\npath = \"engine\"\n";
        assert_eq!(
            add_dependency(t3, "pluto_lib", "\"^0.1\""),
            "[dependencies]\nother = \"1\"\npluto_lib = \"^0.1\"\n\n[api]\npath = \"engine\"\n"
        );
    }

    #[test]
    fn tool_arguments() {
        let m = NewMod {
            platform: Some(Platform::Sunrise),
            native: true,
            name: "Greeter".into(),
            id: "greeter".into(),
            sunrise_build: "nightly-2026-12-01".into(),
            ..Default::default()
        };
        assert_eq!(
            m.args(),
            [
                "sunrise-mod",
                "new",
                "greeter",
                "--name",
                "Greeter",
                "--template",
                "native",
                "--sunrise",
                "nightly-2026-12-01"
            ]
        );
        assert!(commit_ok("441f49d") && !commit_ok("xyz1234"));
    }
}
