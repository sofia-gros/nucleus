//! 実行の設定（エディタのタブ `run@settings`）。プロジェクトごとに `.nucleus/mod-tools.json` に置く。
//!
//! ▶（Run）を速くするための選択:
//! - 開くワールドとクリエイティブ（タイトル画面を飛ばして、すぐ遊べる）。
//! - Horizon のコードの Mod のビルドの種類（`dev` は Mod の変更の再ビルドが約 6 倍速い。ゲームは遅め）と、
//!   ビルドを入れるインスタンス（ふだん遊ぶものと分けられる）。
//! - Sunrise のコードの Mod の、用意したリソースのフォルダ（`run` に必須）。
//! - コンテンツの Mod のゲームの実行ファイル（PATH に無いとき）と、ゲームに渡す引数。

use nucleus_extension_api::{
    host,
    ui::{
        El, FieldKind, Size, Tone, UiEvent, button, choice, field, form_field, h_stack, input, scroll, text, v_stack,
    },
};
use serde::{Deserialize, Serialize};

use crate::project::{Platform, Project};

pub const VIEW: &str = "run@settings";
pub const FILE: &str = ".nucleus/mod-tools.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunSettings {
    /// 開くワールド（`saves/` のフォルダの名前。空ならタイトル画面）。
    pub world: String,
    pub creative: bool,
    /// Horizon のコードの Mod: `dev`・`performance`・`release`。
    pub profile: String,
    /// Horizon のコードの Mod: ビルドを入れて遊ぶインスタンス（空なら選んでいるもの）。
    pub instance: String,
    /// Sunrise のコードの Mod: 用意したリソースのフォルダ（絶対パス）。
    pub resources: String,
    /// コンテンツの Mod: ゲームの実行ファイル（空なら PATH の `horizon-client`・`sunrise-client`）。
    pub game: String,
    /// ゲームに渡すほかの引数（空白で区切る）。
    pub args: String,
}

impl Default for RunSettings {
    fn default() -> Self {
        RunSettings {
            world: "Dev".into(),
            creative: true,
            profile: "dev".into(),
            instance: String::new(),
            resources: String::new(),
            game: String::new(),
            args: String::new(),
        }
    }
}

impl RunSettings {
    pub fn load() -> RunSettings {
        host::read_file(FILE)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        host::write_file(FILE, &serde_json::to_string_pretty(self).unwrap_or_default())
    }

    /// ワールドの名前（1 つのフォルダの名前だけ。それ以外は使わない）。
    pub fn world(&self) -> Option<&str> {
        let w = self.world.trim();
        (!w.is_empty() && !w.contains(['/', '\\']) && w != "." && w != "..").then_some(w)
    }

    /// ワールド・クリエイティブ・ほかの引数を、ゲームの引数に。
    pub fn game_args(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(w) = self.world() {
            out.push("--world".into());
            out.push(w.into());
            if self.creative {
                out.push("--creative".into());
            }
        }
        out.extend(self.args.split_whitespace().map(str::to_string));
        out
    }

    pub fn profile(&self) -> &str {
        match self.profile.as_str() {
            p @ ("dev" | "performance" | "release") => p,
            _ => "dev",
        }
    }
}

/// 設定のタブの状態。
#[derive(Default)]
pub struct Form {
    pub settings: RunSettings,
    pub error: Option<String>,
    /// 入力欄を外から書き換えたとき増やす。
    pub rev: u32,
}

pub fn open(f: &mut Form) {
    f.settings = RunSettings::load();
    f.rev = f.rev.wrapping_add(1);
    if let Err(e) = host::open_tab("run", "settings", "Run Settings") {
        host::notify(host::NotificationLevel::Error, &e);
    }
}

/// 変わったら保存する。保存したら true（▶ の構成を作り直す）。
pub fn handle(f: &mut Form, key: &str, event: UiEvent) -> bool {
    let s = &mut f.settings;
    match (key, event) {
        ("world", UiEvent::Change(v)) => s.world = v,
        ("creative", UiEvent::Change(v)) => s.creative = v == "true",
        ("profile", UiEvent::Change(v)) => s.profile = v,
        ("instance", UiEvent::Change(v)) => s.instance = v,
        ("resources", UiEvent::Change(v)) => s.resources = v,
        ("game", UiEvent::Change(v)) => s.game = v,
        ("args", UiEvent::Change(v)) => s.args = v,
        ("browse-resources", UiEvent::Click) => {
            host::pick_folder(VIEW, "resources-picked", "Choose the prepared resources folder");
            return false;
        }
        ("resources-picked", UiEvent::Submit(path)) => {
            s.resources = path;
            f.rev = f.rev.wrapping_add(1);
        }
        _ => return false,
    }
    match f.settings.save() {
        Ok(()) => {
            f.error = None;
            true
        }
        Err(e) => {
            f.error = Some(e);
            false
        }
    }
}

fn label(t: &str) -> El {
    text(t).bold().size(Size::Xs).tone(Tone::Muted)
}

fn hint(t: impl Into<String>) -> El {
    text(t.into()).size(Size::Xs).tone(Tone::Muted)
}

pub fn render(f: &Form, project: Option<&Project>) -> El {
    let s = &f.settings;
    let Some(p) = project else {
        return v_stack()
            .padding(Size::Lg)
            .child(text("Open a Horizon or Sunrise mod to set how it runs.").tone(Tone::Muted));
    };
    let mut form = v_stack()
        .padding(Size::Lg)
        .gap(Size::Md)
        .child(text("Run settings").bold().size(Size::Lg))
        .child(hint(format!(
            "What ▶ does for {} ({}). Saved in {FILE}.",
            if p.name.is_empty() { &p.id } else { &p.name },
            p.platform.name()
        )));

    // ワールド（どの種類の Mod でも）。
    form_field(
        "creative",
        &field(FieldKind::Checkbox, if s.creative { "true" } else { "false" }, vec![]),
    );
    form = form
        .child(label("World"))
        .child(input("world").placeholder("Title screen").value(s.world.clone()).revision(f.rev))
        .child(hint(
            "The game opens this world at once (made the first time), skipping the title screen. Empty: the title screen.",
        ))
        .child(h_stack().gap(Size::Sm).child(input("creative")).child(text("Creative mode for a new world")));
    if !s.world.trim().is_empty() && s.world().is_none() {
        form = form.child(
            text("A world is one folder name, not a path.")
                .size(Size::Xs)
                .tone(Tone::Danger),
        );
    }

    match (p.platform, p.native) {
        (Platform::Horizon, true) => {
            form_field(
                "profile",
                &field(
                    FieldKind::Cards,
                    s.profile(),
                    vec![
                        detail(
                            choice("dev", "Dev"),
                            "zap",
                            "Rebuilds a mod edit about 6× faster; the game runs up to 2× slower",
                        ),
                        detail(
                            choice("performance", "Performance"),
                            "gauge",
                            "Incremental, a normal-speed game",
                        ),
                        detail(
                            choice("release", "Release"),
                            "package",
                            "Slowest to build, slightly faster game",
                        ),
                    ],
                ),
            );
            form = form
                .child(label("Build"))
                .child(input("profile"))
                .child(hint(
                    "Once the game is built, ▶ only recompiles what your mod changed (nothing when it didn't change), then plays.",
                ))
                .child(label("Instance"))
                .child(input("instance").placeholder("The selected instance").value(s.instance.clone()).revision(f.rev))
                .child(hint(
                    "The build replaces the native mods this instance plays. Make one for development (horizon-launcher instance create \"Mod Dev\") to keep your own.",
                ));
            if p.pluto {
                form = form.child(hint(format!(
                    "PlutoLib is built with your mod (from {}/), so it needn't be installed in the instance.",
                    crate::pluto::DEV
                )));
            }
        }
        (Platform::Sunrise, true) => {
            form = form
                .child(label("Prepared resources"))
                .child(
                    h_stack()
                        .gap(Size::Sm)
                        .child(
                            input("resources")
                                .placeholder("Made by sunrise-prepare")
                                .value(s.resources.clone())
                                .revision(f.rev),
                        )
                        .child(button("browse-resources").label("Browse…").icon("folder-open")),
                )
                .child(hint(
                    "Needed to run: sunrise-prepare --prepare --output <folder> makes it from your own Minecraft 26.3. Only your mod is compiled (against the prebuilt game), and the run keeps its world in target/sunrise-mod/run/.",
                ));
        }
        (platform, false) => {
            form = form
                .child(label("Game"))
                .child(
                    input("game")
                        .placeholder(if platform == Platform::Horizon {
                            "horizon-client"
                        } else {
                            "sunrise-client"
                        })
                        .value(s.game.clone())
                        .revision(f.rev),
                )
                .child(hint("The game's executable, when it isn't on PATH."));
            if platform == Platform::Sunrise {
                form = form.child(label("Prepared resources")).child(
                    h_stack()
                        .gap(Size::Sm)
                        .child(input("resources").value(s.resources.clone()).revision(f.rev))
                        .child(button("browse-resources").label("Browse…").icon("folder-open")),
                );
            }
        }
    }
    form = form.child(label("More game arguments")).child(
        input("args")
            .placeholder("--width 1600 --height 900")
            .value(s.args.clone())
            .revision(f.rev),
    );
    if let Some(e) = &f.error {
        form = form.child(text(e.clone()).tone(Tone::Danger).size(Size::Xs));
    }
    scroll().child(form)
}

fn detail(mut c: host::Choice, icon: &str, d: &str) -> host::Choice {
    c.icon = Some(icon.into());
    c.detail = Some(d.into());
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_args_from_settings() {
        let mut s = RunSettings::default();
        assert_eq!(s.game_args(), ["--world", "Dev", "--creative"]);
        s.creative = false;
        s.args = " --width 1600  --height 900 ".into();
        assert_eq!(s.game_args(), ["--world", "Dev", "--width", "1600", "--height", "900"]);
        s.world = "../x".into();
        assert!(s.world().is_none());
        assert_eq!(s.game_args(), ["--width", "1600", "--height", "900"]);
        s.profile = "fast".into();
        assert_eq!(s.profile(), "dev");
        let back: RunSettings = serde_json::from_str(r#"{"world": "A"}"#).unwrap();
        assert_eq!(
            (back.world.as_str(), back.creative, back.profile.as_str()),
            ("A", true, "dev")
        );
    }
}
