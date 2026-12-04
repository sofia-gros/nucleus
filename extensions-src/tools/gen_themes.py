import json, os
ROOT = "/home/user/nucleus/extensions-src"

def theme(name, mode, p):
    dark = mode == "dark"
    s = p["syntax"]; a = p["ansi"]
    c = {
        "background": p["bg"], "foreground": p["fg"], "border": p["border"],
        "muted.background": p["panel2"], "muted.foreground": p["dim"],
        "accent.background": p["hover"], "accent.foreground": p["strong"],
        "primary.background": p["accent"], "primary.foreground": p["accent_fg"],
        "primary.hover.background": p["accent_hover"], "primary.active.background": p["accent_active"],
        "secondary.background": p["panel2"], "secondary.foreground": p["strong"],
        "secondary.hover.background": p["hover"], "secondary.active.background": p["active"],
        "input.border": p["input_border"], "ring": p["accent"], "caret": p["caret"],
        "selection.background": p["selection"], "link": p["link"],
        "overlay": "#00000066" if dark else "#00000033", "window.border": p["border"],
        "drag.border": "$primary.background", "drop_target.background": "$primary.background/15%",
        "skeleton.background": p["panel2"], "switch.background": p["active"],
        "danger.background": p["red"], "danger.foreground": "#ffffff",
        "success.background": p["green"], "success.foreground": p["bg"] if dark else "#ffffff",
        "warning.background": p["yellow"], "warning.foreground": p["bg"] if dark else "#000000",
        "info.background": p["blue"], "info.foreground": p["bg"] if dark else "#ffffff",
        "popover.background": p["popover"], "popover.foreground": p["fg"],
        "list.background": p["panel"], "list.hover.background": p["hover"], "list.active.background": p["active"],
        "list.active.border": p["accent"], "list.even.background": "$muted.background/40%",
        "list.head.background": "$muted.background", "list.highlight.foreground": p["link"],
        "sidebar.background": p["panel"], "sidebar.foreground": p["sidebar_fg"], "sidebar.border": p["border"],
        "sidebar.accent.background": p["hover"], "sidebar.accent.foreground": p["strong"],
        "sidebar.primary.background": "$primary.background", "sidebar.primary.foreground": "$primary.foreground",
        "tab_bar.background": p["tabbar"], "tab.background": "#00000000", "tab.foreground": p["dim"],
        "tab.active.background": p["bg"], "tab.active.foreground": p["strong"],
        "title_bar.background": p["title"], "title_bar.border": p["border"],
        "status_bar.background": p["status"], "status_bar.border": p["border"],
        "scrollbar.background": "#00000000", "scrollbar.thumb.background": p["thumb"],
        "scrollbar.thumb.hover.background": p["thumb_hover"],
        "highlight.editor.background": "$background", "highlight.editor.foreground": p.get("code_fg", "$foreground"),
        "highlight.editor.active_line.background": p["active_line"],
        "highlight.editor.line_number": p["line_number"], "highlight.editor.active_line_number": p["strong"],
        "highlight.editor.invisible": p["invisible"],
        "highlight.editor.indent_guide": p["invisible"],
        "highlight.editor.indent_guide.active": p["line_number"],
        "highlight.created": p["green"], "highlight.modified": p["modified"], "highlight.deleted": p["red"],
        "highlight.created.background": "$highlight.created/14%", "highlight.deleted.background": "$highlight.deleted/14%",
        "highlight.error": p["red"], "highlight.error.background": "$highlight.error/15%",
        "highlight.warning": p["yellow"], "highlight.warning.background": "$highlight.warning/15%",
        "highlight.info": p["blue"], "highlight.hint": p["dim"],
    }
    for k in ["keyword", "function", "string", "string.escape", "number", "boolean", "type", "constructor", "comment",
              "comment.doc", "variable", "variable.special", "property", "constant", "attribute", "operator",
              "punctuation", "tag", "label", "preproc"]:
        c["highlight.syntax." + k] = s[k]
    c.update({"terminal.background": "$background", "terminal.foreground": "$foreground", "terminal.cursor": "$caret"})
    names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"]
    for i, n in enumerate(names):
        c["terminal.ansi." + n] = a[i]
        c["terminal.ansi.bright_" + n] = a[i + 8]
    return {"name": name, "mode": mode, "colors": c}

def syn(keyword, function, string, number, type_, comment, variable, property_, constant, tag, attribute,
        punctuation, operator=None, escape=None, special=None, preproc=None, label=None, boolean=None, doc=None):
    return {"keyword": keyword, "function": function, "string": string, "string.escape": escape or constant,
            "number": number, "boolean": boolean or keyword, "type": type_, "constructor": type_,
            "comment": comment, "comment.doc": doc or comment, "variable": variable,
            "variable.special": special or keyword, "property": property_, "constant": constant,
            "attribute": attribute, "operator": operator or punctuation, "punctuation": punctuation,
            "tag": tag, "label": label or tag, "preproc": preproc or keyword}

T = {}
# ---- GitHub (Primer) ----
T["github"] = ("GitHub Theme", "Colours of GitHub's Primer themes: GitHub Dark and GitHub Light.", [
 ("GitHub Dark", "dark", dict(bg="#0d1117", fg="#e6edf3", strong="#f0f6fc", dim="#7d8590", sidebar_fg="#c9d1d9",
   border="#30363d", input_border="#30363d", panel="#010409", panel2="#161b22", popover="#161b22", tabbar="#010409",
   title="#010409", status="#010409", hover="#1f2428", active="#262c36", active_line="#161b22",
   selection="#264f78", caret="#2f81f7", accent="#1f6feb", accent_fg="#ffffff", accent_hover="#388bfd",
   accent_active="#1158c7", link="#2f81f7", line_number="#6e7681", invisible="#484f58", thumb="#484f5866",
   thumb_hover="#6e7681", red="#f85149", green="#3fb950", yellow="#d29922", blue="#58a6ff", modified="#d29922",
   syntax=syn("#ff7b72", "#d2a8ff", "#a5d6ff", "#79c0ff", "#ffa657", "#8b949e", "#e6edf3", "#79c0ff", "#79c0ff",
              "#7ee787", "#79c0ff", "#e6edf3", escape="#7ee787", special="#ffa657", label="#ffa657"),
   ansi=["#484f58", "#ff7b72", "#3fb950", "#d29922", "#58a6ff", "#bc8cff", "#39c5cf", "#b1bac4",
         "#6e7681", "#ffa198", "#56d364", "#e3b341", "#79c0ff", "#d2a8ff", "#56d4dd", "#ffffff"])),
 ("GitHub Light", "light", dict(bg="#ffffff", fg="#1f2328", strong="#1f2328", dim="#656d76", sidebar_fg="#1f2328",
   border="#d0d7de", input_border="#d0d7de", panel="#f6f8fa", panel2="#f6f8fa", popover="#ffffff", tabbar="#f6f8fa",
   title="#f6f8fa", status="#f6f8fa", hover="#eaeef2", active="#dde3ea", active_line="#f6f8fa",
   selection="#b6e3ff", caret="#0969da", accent="#0969da", accent_fg="#ffffff", accent_hover="#0860ca",
   accent_active="#0757ba", link="#0969da", line_number="#8c959f", invisible="#d0d7de", thumb="#8c959f66",
   thumb_hover="#8c959f", red="#cf222e", green="#1a7f37", yellow="#9a6700", blue="#0969da", modified="#9a6700",
   syntax=syn("#cf222e", "#8250df", "#0a3069", "#0550ae", "#953800", "#6e7781", "#1f2328", "#0550ae", "#0550ae",
              "#116329", "#0550ae", "#1f2328", escape="#116329", special="#953800", label="#953800"),
   ansi=["#24292f", "#cf222e", "#116329", "#4d2d00", "#0969da", "#8250df", "#1b7c83", "#6e7781",
         "#57606a", "#a40e26", "#1a7f37", "#633c01", "#218bff", "#a475f9", "#3192aa", "#8c959f"])),
])
# ---- VS Code (Dark Modern / Light Modern + Dark+/Light+ syntax) ----
T["vscode"] = ("VS Code Theme", "Colours of Visual Studio Code's default themes: VS Code Dark (Dark Modern) and VS Code Light (Light Modern).", [
 ("VS Code Dark", "dark", dict(bg="#1f1f1f", fg="#cccccc", strong="#ffffff", dim="#9d9d9d", sidebar_fg="#cccccc",
   border="#2b2b2b", input_border="#3c3c3c", panel="#181818", panel2="#2b2b2b", popover="#202020", tabbar="#181818",
   title="#181818", status="#181818", hover="#2a2d2e", active="#37373d", active_line="#282828",
   selection="#264f78", caret="#aeafad", accent="#0078d4", accent_fg="#ffffff", accent_hover="#026ec1",
   accent_active="#005ba4", link="#4daafc", line_number="#6e7681", invisible="#3b3b3b", thumb="#79797966",
   thumb_hover="#646464b3", red="#f14c4c", green="#2ea043", yellow="#cca700", blue="#3794ff", modified="#0078d4",
   code_fg="#d4d4d4",
   syntax=syn("#569cd6", "#dcdcaa", "#ce9178", "#b5cea8", "#4ec9b0", "#6a9955", "#9cdcfe", "#9cdcfe", "#4fc1ff",
              "#569cd6", "#9cdcfe", "#d4d4d4", escape="#d7ba7d", special="#569cd6", preproc="#c586c0",
              label="#c8c8c8"),
   ansi=["#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5",
         "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#e5e5e5"])),
 ("VS Code Light", "light", dict(bg="#ffffff", fg="#3b3b3b", strong="#1f1f1f", dim="#616161", sidebar_fg="#3b3b3b",
   border="#e5e5e5", input_border="#cecece", panel="#f8f8f8", panel2="#f2f2f2", popover="#f8f8f8", tabbar="#f8f8f8",
   title="#f8f8f8", status="#f8f8f8", hover="#f2f2f2", active="#e4e6f1", active_line="#f5f5f5",
   selection="#add6ff", caret="#000000", accent="#005fb8", accent_fg="#ffffff", accent_hover="#0258a8",
   accent_active="#004b91", link="#005fb8", line_number="#6e7681", invisible="#d3d3d3", thumb="#64646466",
   thumb_hover="#646464b3", red="#e51400", green="#2ea043", yellow="#bf8803", blue="#1a85ff", modified="#005fb8",
   code_fg="#000000",
   syntax=syn("#0000ff", "#795e26", "#a31515", "#098658", "#267f99", "#008000", "#001080", "#001080", "#0070c1",
              "#800000", "#e50000", "#000000", escape="#ee0000", special="#0000ff", preproc="#af00db",
              label="#000000"),
   ansi=["#000000", "#cd3131", "#00bc00", "#949800", "#0451a5", "#bc05bc", "#0598bc", "#555555",
         "#666666", "#cd3131", "#14ce14", "#b5ba00", "#0451a5", "#bc05bc", "#0598bc", "#a5a5a5"])),
])
# ---- Discord ----
T["discord"] = ("Discord Theme", "Colours of Discord's app themes: Discord Dark and Discord Light (blurple accents).", [
 ("Discord Dark", "dark", dict(bg="#313338", fg="#dbdee1", strong="#f2f3f5", dim="#949ba4", sidebar_fg="#b5bac1",
   border="#1e1f22", input_border="#1e1f22", panel="#2b2d31", panel2="#383a40", popover="#111214", tabbar="#2b2d31",
   title="#1e1f22", status="#232428", hover="#35373c", active="#404249", active_line="#2e3035",
   selection="#5865f24d", caret="#dbdee1", accent="#5865f2", accent_fg="#ffffff", accent_hover="#4752c4",
   accent_active="#3c45a5", link="#00a8fc", line_number="#6d6f78", invisible="#4e5058", thumb="#1a1b1e",
   thumb_hover="#202225", red="#f23f43", green="#23a55a", yellow="#f0b232", blue="#00a8fc", modified="#f0b232",
   syntax=syn("#949cf7", "#00a8fc", "#57f287", "#f0b232", "#eb459e", "#80848e", "#dbdee1", "#c9cdfb", "#f0b232",
              "#949cf7", "#fee75c", "#b5bac1", special="#eb459e", escape="#fee75c"),
   ansi=["#1e1f22", "#f23f43", "#23a55a", "#f0b232", "#5865f2", "#eb459e", "#00a8fc", "#dbdee1",
         "#4e5058", "#fa777c", "#57f287", "#fee75c", "#949cf7", "#f47fff", "#5ad5ff", "#ffffff"])),
 ("Discord Light", "light", dict(bg="#ffffff", fg="#313338", strong="#060607", dim="#5c5e66", sidebar_fg="#4e5058",
   border="#e1e2e4", input_border="#d4d7dc", panel="#f2f3f5", panel2="#ebedef", popover="#ffffff", tabbar="#f2f3f5",
   title="#e3e5e8", status="#ebedef", hover="#e8e9ec", active="#d4d7dc", active_line="#f6f6f7",
   selection="#5865f233", caret="#313338", accent="#5865f2", accent_fg="#ffffff", accent_hover="#4752c4",
   accent_active="#3c45a5", link="#006ce7", line_number="#949ba4", invisible="#d4d7dc", thumb="#c4c9ce",
   thumb_hover="#a2a7ad", red="#da373c", green="#248046", yellow="#c27c0e", blue="#006ce7", modified="#c27c0e",
   syntax=syn("#4752c4", "#006ce7", "#248046", "#c27c0e", "#c1166b", "#80848e", "#313338", "#3c45a5", "#c27c0e",
              "#4752c4", "#a65c00", "#4e5058", special="#c1166b", escape="#a65c00"),
   ansi=["#313338", "#da373c", "#248046", "#c27c0e", "#4752c4", "#c1166b", "#006ce7", "#80848e",
         "#4e5058", "#f23f43", "#23a55a", "#f0b232", "#5865f2", "#eb459e", "#00a8fc", "#949ba4"])),
])
# ---- JetBrains (New UI Dark / Light) ----
T["jetbrains"] = ("JetBrains Theme", "Colours of the JetBrains IDEs' new UI: JetBrains Dark and JetBrains Light.", [
 ("JetBrains Dark", "dark", dict(bg="#1e1f22", fg="#bcbec4", strong="#dfe1e5", dim="#868a91", sidebar_fg="#bcbec4",
   border="#393b40", input_border="#4e5157", panel="#2b2d30", panel2="#393b40", popover="#2b2d30", tabbar="#2b2d30",
   title="#2b2d30", status="#2b2d30", hover="#393b40", active="#2e436e", active_line="#26282e",
   selection="#214283", caret="#ced0d6", accent="#3574f0", accent_fg="#ffffff", accent_hover="#467ff2",
   accent_active="#2e5fc4", link="#548af7", line_number="#4b5059", invisible="#3f4146", thumb="#4e515766",
   thumb_hover="#5a5d63", red="#f75464", green="#5fb865", yellow="#e0b351", blue="#548af7", modified="#548af7",
   syntax=syn("#cf8e6d", "#56a8f5", "#6aab73", "#2aacb8", "#bcbec4", "#7a7e85", "#bcbec4", "#c77dbb", "#c77dbb",
              "#d5b778", "#bababa", "#bcbec4", escape="#cf8e6d", special="#94558d", preproc="#b3ae60",
              label="#32b8af", doc="#5f826b"),
   ansi=["#1e1f22", "#f0524f", "#5c962c", "#a68a0d", "#3993d4", "#a771bf", "#00a3a3", "#808080",
         "#595959", "#ff4050", "#4fc414", "#e5bf00", "#1fb0ff", "#ed7eed", "#00e5e5", "#ffffff"])),
 ("JetBrains Light", "light", dict(bg="#ffffff", fg="#080808", strong="#000000", dim="#6c707e", sidebar_fg="#000000",
   border="#ebecf0", input_border="#c9ccd6", panel="#f7f8fa", panel2="#ebecf0", popover="#ffffff", tabbar="#f7f8fa",
   title="#f7f8fa", status="#f7f8fa", hover="#dfe1e5", active="#d4e2ff", active_line="#f5f8fe",
   selection="#a6d2ff", caret="#000000", accent="#3574f0", accent_fg="#ffffff", accent_hover="#3369d6",
   accent_active="#315fbd", link="#2e55a3", line_number="#aeb3c2", invisible="#d3d5db", thumb="#c9ccd6",
   thumb_hover="#a8adbd", red="#e55765", green="#5fb865", yellow="#d1a43b", blue="#3574f0", modified="#3574f0",
   syntax=syn("#0033b3", "#00627a", "#067d17", "#1750eb", "#000000", "#8c8c8c", "#080808", "#871094", "#871094",
              "#0033b3", "#174ad4", "#080808", escape="#0037a6", special="#851691", preproc="#9e880d",
              label="#000000", doc="#8c8c8c"),
   ansi=["#000000", "#f2223d", "#00ab43", "#a68a0d", "#2f65ca", "#a95eff", "#00a5a5", "#adadad",
         "#545454", "#ff6b6b", "#00c94c", "#e5bf00", "#4e8eff", "#c47eff", "#00d6d6", "#ffffff"])),
])

def syntax_theme(t):
    """UI テーマの色分けの色だけを取り出した syntax テーマ（UI テーマとは別に選べる）。"""
    pre = "highlight.syntax."
    return {
        "name": t["name"],
        "mode": t["mode"],
        "syntax": {k[len(pre):]: v for k, v in t["colors"].items() if k.startswith(pre)},
    }


def write_syntax(folder, fn, t):
    os.makedirs(os.path.join(folder, "syntax"), exist_ok=True)
    with open(os.path.join(folder, fn), "w") as f:
        json.dump(syntax_theme(t), f, indent=2); f.write("\n")


for key, (title, desc, themes) in T.items():
    folder = os.path.join(ROOT, f"theme-{key}")
    os.makedirs(os.path.join(folder, "themes"), exist_ok=True)
    files, syntax_files = [], []
    for name, mode, pal in themes:
        stem = name.lower().replace(" ", "-") + ".json"
        t = theme(name, mode, pal)
        with open(os.path.join(folder, "themes/" + stem), "w") as f:
            json.dump(t, f, indent=2); f.write("\n")
        files.append("themes/" + stem)
        write_syntax(folder, "syntax/" + stem, t)
        syntax_files.append("syntax/" + stem)
    with open(os.path.join(folder, "extension.yaml"), "w") as f:
        f.write(f"""# {title}（データだけ。拡張機能の一覧から入れる）。色はそれぞれの製品の既定のテーマにならったもので、公式のものではない。
# syntax/ は同じ色分けの色だけの syntax テーマ（UI テーマとは別に選べる）。tools/gen_themes.py で作る。
id: nucleus.theme-{key}
name: {title}
version: 1.1.0
publisher: nucleus
description: {json.dumps(desc + " Includes matching syntax themes (code colors). Not affiliated with the product's maker.")}
api: {{ core: 1 }}
permissions:
  theme: [colors, syntax]
themes:
""" + "".join(f"  - {fn}\n" for fn in files) + "syntax_themes:\n" + "".join(f"  - {fn}\n" for fn in syntax_files))
    print(folder, files, syntax_files)

# Nord は手で作ったテーマ: syntax テーマだけここで作る。
nord = os.path.join(ROOT, "theme-nord")
write_syntax(nord, "syntax/nord.json", json.load(open(os.path.join(nord, "themes/nord.json"))))
