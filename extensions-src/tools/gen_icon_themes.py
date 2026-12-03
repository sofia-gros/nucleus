"""アイコンテーマの拡張機能を作る（icons-material と icons-jetbrains）。

使い方:
    python3 gen_icon_themes.py material <material-icon-theme のパッケージのフォルダ>
    python3 gen_icon_themes.py jetbrains <intellij-community の git の clone> <Apache-2.0 の本文>

- Material: npm の `material-icon-theme`（MIT）の `dist/material-icons.json` と `icons/` を Nucleus の形に直す。
- JetBrains: intellij-community（Apache 2.0）の新しい UI（expui）のアイコンを使う。
  `x_dark.svg` を暗いテーマ（既定）、`x.svg` を明るいテーマのアイコンにする。
  clone は `--filter=blob:none` でもよい（`git show` で 1 つずつ取る）。
"""

import json
import os
import shutil
import subprocess
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")


def write_json(path, data):
    with open(path, "w") as f:
        json.dump(data, f, indent=1, sort_keys=True, ensure_ascii=False)
        f.write("\n")


def fresh(dir_):
    out = os.path.join(ROOT, dir_)
    shutil.rmtree(os.path.join(out, "icons"), ignore_errors=True)
    os.makedirs(os.path.join(out, "icons"), exist_ok=True)
    return out


# ---------------------------------------------------------------- Material


def material(pkg):
    src = json.load(open(os.path.join(pkg, "dist", "material-icons.json")))
    version = json.load(open(os.path.join(pkg, "package.json")))["version"]
    out = fresh("icons-material")
    defs = src["iconDefinitions"]

    def path_of(name):
        return "icons/" + os.path.basename(defs[name]["iconPath"])

    icons = {}
    for name, d in defs.items():
        base = os.path.basename(d["iconPath"])
        shutil.copyfile(os.path.join(pkg, "icons", base), os.path.join(out, "icons", base))
        icons[name] = path_of(name)

    # 明るいテーマ: `x_light` があれば `x` を差し替える。`light` の対応が別の名前を指すものも足す。
    light_icons = {}
    for name in defs:
        if name.endswith("_light") and name[: -len("_light")] in defs:
            light_icons[name[: -len("_light")]] = path_of(name)
    light = src.get("light", {})
    for key, normal in [
        ("fileExtensions", src["fileExtensions"]),
        ("fileNames", src["fileNames"]),
        ("folderNames", src["folderNames"]),
        ("folderNamesExpanded", src["folderNamesExpanded"]),
    ]:
        for k, v in light.get(key, {}).items():
            base = normal.get(k)
            if base and base != v and v in defs and base not in light_icons:
                light_icons[base] = path_of(v)

    theme = {
        "name": "Material Icons",
        "icons": icons,
        "light_icons": light_icons,
        "file": src["file"],
        "folder": src["folder"],
        "folder_open": src["folderExpanded"],
        "file_names": src["fileNames"],
        "extensions": src["fileExtensions"],
        "folder_names": src["folderNames"],
        "folder_names_open": src["folderNamesExpanded"],
    }
    write_json(os.path.join(out, "material.json"), theme)
    shutil.copyfile(os.path.join(pkg, "LICENSE"), os.path.join(out, "LICENSE"))
    with open(os.path.join(out, "extension.yaml"), "w") as f:
        f.write(
            f"""# Material Icons（データだけ。拡張機能の一覧から入れる）。
# アイコンは material-icon-theme {version}（MIT、LICENSE）から。tools/gen_icon_themes.py で作る。
id: nucleus.icons-material
name: Material Icons
version: 1.0.0
publisher: nucleus
description: "File and folder icons from the Material Icon Theme project (MIT). Not affiliated with its authors."
api: {{ core: 1 }}
permissions:
  theme: [icons]
icon_themes:
  - material.json
"""
        )
    print(f"icons-material: {len(icons)} 個のアイコン、明るいテーマ用 {len(light_icons)} 個")


# ---------------------------------------------------------------- JetBrains

EXPUI = "platform/icons/src/expui"
KOTLIN = "plugins/kotlin/base/resources/resources/org/jetbrains/kotlin/idea/icons/expui"
PYTHON = "python/python-parser/resources/icons/com/jetbrains/python/parser/expui"

# アイコンの名前 → (clone の中の場所（`.svg` と `_dark.svg` を除いたもの）, 拡張子, ファイル名)
JB_FILES = {
    "file": (f"{EXPUI}/fileTypes/unknown", [], []),
    "text": (f"{EXPUI}/fileTypes/text", ["txt", "log"], ["license", "licence", "copying"]),
    "archive": (f"{EXPUI}/fileTypes/archive", ["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "war"], []),
    "binary": (f"{EXPUI}/fileTypes/binaryData", ["bin", "dat", "exe", "dll", "so", "dylib", "wasm", "o", "a"], []),
    "c": (f"{EXPUI}/fileTypes/c", ["c"], []),
    "h": (f"{EXPUI}/fileTypes/h", ["h", "hh", "hpp", "hxx"], []),
    "cpp": (f"{EXPUI}/fileTypes/cpp", ["cc", "cpp", "cxx", "c++"], []),
    "csharp": (f"{EXPUI}/fileTypes/Csharp", ["cs", "csx"], []),
    "css": (f"{EXPUI}/fileTypes/css", ["css", "scss", "sass", "less"], []),
    "csv": (f"{EXPUI}/fileTypes/csv", ["csv", "tsv"], []),
    "config": (f"{EXPUI}/fileTypes/config", ["ini", "cfg", "conf", "env"], [".env"]),
    "docker": (f"{EXPUI}/fileTypes/docker", ["dockerfile"], ["dockerfile", "docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml", ".dockerignore"]),
    "editorconfig": (f"{EXPUI}/fileTypes/editorConfig", [], [".editorconfig"]),
    "font": (f"{EXPUI}/fileTypes/font", ["ttf", "otf", "woff", "woff2", "eot"], []),
    "gitignore": (f"{EXPUI}/fileTypes/gitignore", [], [".gitignore", ".gitattributes", ".gitmodules", ".npmignore", ".ignore"]),
    "gradle": (f"{EXPUI}/fileTypes/gradle", ["gradle"], ["gradlew", "gradle.properties"]),
    "graphql": (f"{EXPUI}/fileTypes/graphql", ["graphql", "gql"], []),
    "groovy": (f"{EXPUI}/fileTypes/groovy", ["groovy"], []),
    "html": (f"{EXPUI}/fileTypes/html", ["html", "htm"], []),
    "xhtml": (f"{EXPUI}/fileTypes/xhtml", ["xhtml"], []),
    "http": (f"{EXPUI}/fileTypes/http", ["http", "rest"], []),
    "image": (f"{EXPUI}/fileTypes/image", ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "svg", "tif", "tiff"], []),
    "java": (f"{EXPUI}/fileTypes/java", ["java"], []),
    "java-class": (f"{EXPUI}/fileTypes/javaClass", ["class"], []),
    "javascript": (f"{EXPUI}/fileTypes/javaScript", ["js", "mjs", "cjs", "jsx"], []),
    "json": (f"{EXPUI}/fileTypes/json", ["json", "jsonc", "json5"], []),
    "json-schema": (f"{EXPUI}/fileTypes/jsonSchema", ["schema.json"], []),
    "jsp": (f"{EXPUI}/fileTypes/jsp", ["jsp"], []),
    "jupyter": (f"{EXPUI}/fileTypes/jupyter", ["ipynb"], []),
    "kotlin": (f"{KOTLIN}/kotlin", ["kt"], []),
    "kotlin-script": (f"{KOTLIN}/kotlinScript", ["kts"], []),
    "manifest": (f"{EXPUI}/fileTypes/manifest", ["mf"], []),
    "markdown": (f"{EXPUI}/fileTypes/markdown", ["md", "markdown", "mdx"], []),
    "patch": (f"{EXPUI}/fileTypes/patch", ["patch", "diff"], []),
    "perl": (f"{EXPUI}/fileTypes/perl", ["pl", "pm"], []),
    "php": (f"{EXPUI}/language/php", ["php", "phtml"], []),
    "properties": (f"{EXPUI}/fileTypes/properties", ["properties"], []),
    "python": (f"{PYTHON}/python", ["py", "pyi", "pyw"], []),
    "regexp": (f"{EXPUI}/fileTypes/regexp", ["regexp"], []),
    "rst": (f"{EXPUI}/fileTypes/rst", ["rst"], []),
    "scala": (f"{EXPUI}/language/scala", ["scala", "sc"], []),
    "shell": (f"{EXPUI}/fileTypes/shell", ["sh", "bash", "zsh", "fish"], [".bashrc", ".zshrc", ".profile", ".bash_profile"]),
    "windows": (f"{EXPUI}/fileTypes/microsoftWindows", ["bat", "cmd", "ps1", "psm1", "psd1"], []),
    "source-map": (f"{EXPUI}/fileTypes/sourceMap", ["map"], []),
    "sql": (f"{EXPUI}/fileTypes/sql", ["sql"], []),
    "swift": (f"{EXPUI}/fileTypes/swiftLang", ["swift"], []),
    "terraform": (f"{EXPUI}/fileTypes/terraform", ["tf", "tfvars"], []),
    "toml": (f"{EXPUI}/fileTypes/toml", ["toml"], ["cargo.lock"]),
    "typescript": (f"{EXPUI}/fileTypes/typeScript", ["ts", "mts", "cts", "tsx"], []),
    "vue": (f"{EXPUI}/fileTypes/vue", ["vue"], []),
    "xml": (f"{EXPUI}/fileTypes/xml", ["xml", "plist", "xaml", "csproj", "iml"], []),
    "xsd": (f"{EXPUI}/fileTypes/xsd", ["xsd"], []),
    "yaml": (f"{EXPUI}/fileTypes/yaml", ["yml", "yaml"], []),
}

# フォルダ: アイコンの名前 → (場所, フォルダの名前)
JB_FOLDERS = {
    "folder": (f"{EXPUI}/nodes/folder", []),
    "folder-source": (f"{EXPUI}/nodes/sourceRoot", ["src", "source", "sources"]),
    "folder-resources": (f"{EXPUI}/nodes/resourcesRoot", ["resources", "res", "assets", "static"]),
    "folder-test": (f"{EXPUI}/nodes/testRoot", ["test", "tests", "spec", "specs", "__tests__"]),
    "folder-excluded": (f"{EXPUI}/nodes/excludeRoot", ["target", "build", "out", "dist", "node_modules", ".gradle", "__pycache__", ".venv", "venv"]),
    "folder-library": (f"{EXPUI}/nodes/libraryFolder", ["lib", "libs", "vendor", "packages", "crates"]),
    "folder-log": (f"{EXPUI}/nodes/logFolder", ["log", "logs"]),
    "folder-web": (f"{EXPUI}/nodes/webFolder", ["web", "www", "public", "wwwroot"]),
    "folder-github": (f"{EXPUI}/nodes/folderGithub", [".github"]),
    "folder-docs": (f"{EXPUI}/nodes/javaDocFolder", ["doc", "docs"]),
}


def git_show(clone, path):
    return subprocess.run(["git", "-C", clone, "show", f"HEAD:{path}"], check=True, capture_output=True).stdout


def jetbrains(clone, apache_license):
    commit = subprocess.run(["git", "-C", clone, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
    out = fresh("icons-jetbrains")
    icons, light_icons = {}, {}
    extensions, file_names, folder_names = {}, {}, {}

    def take(name, where):
        # `_dark` が無いもの（css・vue など）は、明暗どちらにも同じ SVG を使う。
        light = git_show(clone, f"{where}.svg")
        try:
            dark = git_show(clone, f"{where}_dark.svg")
        except subprocess.CalledProcessError:
            dark = None
        with open(os.path.join(out, "icons", f"{name}.svg"), "wb") as f:
            f.write(dark or light)
        icons[name] = f"icons/{name}.svg"
        if dark:
            with open(os.path.join(out, "icons", f"{name}_light.svg"), "wb") as f:
                f.write(light)
            light_icons[name] = f"icons/{name}_light.svg"

    for name, (where, exts, files) in JB_FILES.items():
        take(name, where)
        for e in exts:
            extensions[e] = name
        for n in files:
            file_names[n] = name
    for name, (where, names) in JB_FOLDERS.items():
        take(name, where)
        for n in names:
            folder_names[n] = name

    theme = {
        "name": "JetBrains Icons",
        "icons": icons,
        "light_icons": light_icons,
        "file": "file",
        "folder": "folder",
        "folder_open": "folder",
        "file_names": file_names,
        "extensions": extensions,
        "folder_names": folder_names,
    }
    write_json(os.path.join(out, "jetbrains.json"), theme)
    shutil.copyfile(apache_license, os.path.join(out, "LICENSE"))
    with open(os.path.join(out, "NOTICE"), "w") as f:
        f.write(
            "The icons in this extension come from IntelliJ IDEA Community Edition\n"
            "(https://github.com/JetBrains/intellij-community, commit "
            f"{commit}),\n"
            "Copyright (C) JetBrains s.r.o., licensed under the Apache License, Version 2.0 (see LICENSE).\n"
            "The SVG files are unchanged; only their file names differ.\n"
            "This extension is not affiliated with or endorsed by JetBrains.\n"
        )
    with open(os.path.join(out, "extension.yaml"), "w") as f:
        f.write(
            """# JetBrains Icons（データだけ。拡張機能の一覧から入れる）。
# アイコンは intellij-community の新しい UI のもの（Apache 2.0、LICENSE と NOTICE）。tools/gen_icon_themes.py で作る。
id: nucleus.icons-jetbrains
name: JetBrains Icons
version: 1.0.0
publisher: nucleus
description: "File and folder icons from IntelliJ IDEA Community Edition's new UI (Apache 2.0). Not affiliated with JetBrains."
api: { core: 1 }
permissions:
  theme: [icons]
icon_themes:
  - jetbrains.json
"""
        )
    print(f"icons-jetbrains: {len(icons)} 個のアイコン")


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "material":
        material(sys.argv[2])
    elif len(sys.argv) >= 4 and sys.argv[1] == "jetbrains":
        jetbrains(sys.argv[2], sys.argv[3])
    else:
        print(__doc__)
        sys.exit(2)
