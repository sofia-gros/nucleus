#!/usr/bin/env python3
"""言語の拡張機能（extensions-src/lang-*）の色分けの文法を作る。

tree-sitter の文法のクレート（crates.io）を取ってきて、parser.c（と scanner.c）を WASM にし、
`lang-*/grammars/<文法>.wasm` に置く。色分けの問い合わせ（highlights.scm など）は
`lang-*/queries/<言語>/` に置く。

要るもの: clang（wasm32 の出力ができるもの）・wasm-ld・wasi-libc のヘッダ（Ubuntu: apt install clang lld wasi-libc）。
問い合わせの出どころ:
  vendor:<パス>   vendor/gpui-component/src/highlighter/languages/<パス>（gpui-kit の調整済みのもの）
  crate:<パス>    文法のクレートの中のファイル
  crate:<クレート>@<版>:<パス>  別の文法のクレートのファイル
  local:<パス>    extensions-src/tools/queries/<パス>
複数を `+` でつなぐと、順に並べる（TypeScript は JavaScript の上に書く、など）。

使い方: python3 extensions-src/tools/build_grammars.py [言語名…]   （省くと全部）
"""
import io, os, subprocess, sys, tarfile, urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXT = os.path.join(ROOT, "extensions-src")
VENDOR = os.path.join(ROOT, "vendor", "gpui-component", "src", "highlighter", "languages")
CACHE = os.environ.get("GRAMMAR_CACHE", os.path.join(ROOT, "target", "grammar-crates"))

# (拡張機能, 言語名, クレート, 版, 文法のフォルダ, 文法の名前, highlights, injections, locals)
JS_INJECT = "vendor:javascript/injections.scm"
GRAMMARS = [
    ("lang-bash", "bash", "tree-sitter-bash", "0.23.3", "src", "bash", "crate:queries/highlights.scm", "", ""),
    ("lang-c", "c", "tree-sitter-c", "0.24.2", "src", "c", "crate:queries/highlights.scm", "", ""),
    ("lang-c", "cpp", "tree-sitter-cpp", "0.23.4", "src", "cpp",
     "crate:tree-sitter-c@0.24.2:queries/highlights.scm+crate:queries/highlights.scm", "", ""),
    ("lang-csharp", "csharp", "tree-sitter-c-sharp", "0.23.5", "src", "c_sharp", "crate:queries/highlights.scm", "", ""),
    ("lang-cmake", "cmake", "tree-sitter-cmake", "0.7.6", "src", "cmake", "crate:queries/highlights.scm", "", ""),
    ("lang-css", "css", "tree-sitter-css", "0.23.2", "src", "css", "crate:queries/highlights.scm", "", ""),
    ("lang-diff", "diff", "tree-sitter-diff", "0.1.0", "src", "diff", "crate:queries/highlights.scm", "", ""),
    ("lang-go", "go", "tree-sitter-go", "0.23.4", "src", "go", "vendor:go/highlights.scm", "", ""),
    ("lang-html", "html", "tree-sitter-html", "0.23.2", "src", "html",
     "vendor:html/highlights.scm", "vendor:html/injections.scm", ""),
    ("lang-ini", "ini", "tree-sitter-ini", "1.4.0", "src", "ini", "local:ini/highlights.scm", "", ""),
    ("lang-java", "java", "tree-sitter-java", "0.23.5", "src", "java", "crate:queries/highlights.scm", "", ""),
    ("lang-javascript", "javascript", "tree-sitter-javascript", "0.23.1", "src", "javascript",
     "vendor:javascript/highlights.scm", JS_INJECT, "crate:queries/locals.scm"),
    ("lang-javascript", "typescript", "tree-sitter-typescript", "0.23.2", "typescript/src", "typescript",
     "vendor:typescript/highlights.scm", JS_INJECT, "crate:queries/locals.scm"),
    ("lang-javascript", "tsx", "tree-sitter-typescript", "0.23.2", "tsx/src", "tsx",
     "vendor:typescript/highlights.scm+crate:tree-sitter-javascript@0.23.1:queries/highlights-jsx.scm", JS_INJECT,
     "crate:queries/locals.scm"),
    ("lang-json", "json", "tree-sitter-json", "0.24.8", "src", "json", "vendor:json/highlights.scm", "", ""),
    ("lang-kotlin", "kotlin", "tree-sitter-kotlin-sg", "0.4.1", "src", "kotlin", "vendor:kotlin/highlights.scm", "", ""),
    ("lang-lua", "lua", "tree-sitter-lua", "0.4.1", "src", "lua",
     "vendor:lua/highlights.scm", "crate:queries/injections.scm", "crate:queries/locals.scm"),
    ("lang-make", "make", "tree-sitter-make", "1.1.1", "src", "make", "crate:queries/highlights.scm", "", ""),
    ("lang-markdown", "markdown", "tree-sitter-md", "0.5.4", "tree-sitter-markdown/src", "markdown",
     "vendor:markdown/highlights.scm", "vendor:markdown/injections.scm", ""),
    ("lang-markdown", "markdown_inline", "tree-sitter-md", "0.5.4", "tree-sitter-markdown-inline/src", "markdown_inline",
     "vendor:markdown_inline/highlights.scm", "", ""),
    ("lang-php", "php", "tree-sitter-php", "0.24.2", "php/src", "php",
     "crate:queries/highlights.scm", "vendor:php/injections.scm", ""),
    ("lang-powershell", "powershell", "tree-sitter-powershell", "0.26.6", "src", "powershell",
     "local:powershell/highlights.scm", "", ""),
    ("lang-python", "python", "tree-sitter-python", "0.23.6", "src", "python", "crate:queries/highlights.scm", "", ""),
    ("lang-ruby", "ruby", "tree-sitter-ruby", "0.23.1", "src", "ruby",
     "crate:queries/highlights.scm", "", "crate:queries/locals.scm"),
    ("lang-rust", "rust", "tree-sitter-rust", "0.24.2", "src", "rust",
     "vendor:rust/highlights.scm", "vendor:rust/injections.scm", ""),
    ("lang-sql", "sql", "tree-sitter-sequel", "0.3.13", "src", "sql", "crate:queries/highlights.scm", "", ""),
    ("lang-toml", "toml", "tree-sitter-toml-ng", "0.7.0", "src", "toml", "crate:queries/highlights.scm", "", ""),
    ("lang-yaml", "yaml", "tree-sitter-yaml", "0.7.2", "src", "yaml", "crate:queries/highlights.scm", "", ""),
    ("lang-zig", "zig", "tree-sitter-zig", "1.1.2", "src", "zig",
     "vendor:zig/highlights.scm", "vendor:zig/injections.scm", ""),
]

# 同じ文法を別の言語名で使う（文法の WASM を写し、問い合わせは元の言語のもの）。
ALIASES = [
    ("lang-javascript", "jsx", "lang-javascript", "javascript",
     "vendor:javascript/highlights.scm+crate:tree-sitter-javascript@0.23.1:queries/highlights-jsx.scm"),
    ("lang-vue", "vue", "lang-html", "html", None),
]


def crate_dir(name, version):
    path = os.path.join(CACHE, f"{name}-{version}")
    if not os.path.isdir(path):
        os.makedirs(CACHE, exist_ok=True)
        url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        print(f"  取ってくる {url}")
        data = urllib.request.urlopen(url).read()
        with tarfile.open(fileobj=io.BytesIO(data)) as t:
            t.extractall(CACHE, filter="data")
    return path


def query(spec, crate):
    if not spec:
        return ""
    parts = []
    for one in spec.split("+"):
        kind, _, rest = one.partition(":")
        if kind == "vendor":
            path = os.path.join(VENDOR, rest)
        elif kind == "local":
            path = os.path.join(EXT, "tools", "queries", rest)
        elif kind == "crate" and "@" in rest.split(":")[0] and ":" in rest:
            other, _, file = rest.partition(":")
            n, _, v = other.partition("@")
            path = os.path.join(crate_dir(n, v), file)
        elif kind == "crate":
            path = os.path.join(crate, rest)
        else:
            raise SystemExit(f"問い合わせの出どころが読めない: {one}")
        with open(path, encoding="utf-8") as f:
            parts.append(f.read().rstrip() + "\n")
    return "\n".join(parts)


def compile_wasm(src, symbol, out):
    files = ["parser.c"] + [f for f in ("scanner.c",) if os.path.exists(os.path.join(src, f))]
    cmd = [
        "clang", "--target=wasm32-wasi", "--sysroot=/usr", "-isystem", "/usr/include/wasm32-wasi",
        "-o", out, "-fPIC", "-shared", "-Os", f"-Wl,--export=tree_sitter_{symbol}", "-Wl,--allow-undefined",
        "-Wl,--no-entry", "-nostdlib", "-fno-exceptions", "-fvisibility=hidden", "-w", "-I", ".",
    ] + files
    subprocess.run(cmd, cwd=src, check=True)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


# gpui-kit に文法が組み込まれている言語（本体が色分けする。拡張機能には文法を入れない）。
# crates/editor/src/languages.rs の BUILTIN と合わせる。
BUILTIN = {
    "astro", "bash", "c", "cmake", "cpp", "csharp", "css", "diff", "ejs", "elixir", "erb", "go", "graphql",
    "html", "java", "javascript", "jsx", "json", "kotlin", "lua", "make", "markdown", "markdown_inline", "php",
    "proto", "python", "ruby", "rust", "scala", "sql", "svelte", "swift", "toml", "tsx", "typescript", "yaml", "zig",
}


def main():
    only = set(sys.argv[1:])
    for ext, lang, crate, version, srcdir, symbol, hl, inj, loc in GRAMMARS:
        if lang in BUILTIN or (only and lang not in only):
            continue
        print(f"{ext}: {lang}")
        c = crate_dir(crate, version)
        out = os.path.join(EXT, ext, "grammars", f"{symbol}.wasm")
        os.makedirs(os.path.dirname(out), exist_ok=True)
        compile_wasm(os.path.join(c, srcdir), symbol, out)
        qdir = os.path.join(EXT, ext, "queries", lang)
        for name, spec in (("highlights.scm", hl), ("injections.scm", inj), ("locals.scm", loc)):
            text = query(spec, c)
            path = os.path.join(qdir, name)
            if text:
                write(path, text)
            elif os.path.exists(path):
                os.remove(path)
    by_lang = {g[1]: g for g in GRAMMARS}
    for ext, lang, src_ext, src_lang, hl in ALIASES:
        if lang in BUILTIN or (only and lang not in only):
            continue
        g = by_lang[src_lang]
        print(f"{ext}: {lang}（{src_lang} の文法）")
        c = crate_dir(g[2], g[3])
        out = os.path.join(EXT, ext, "grammars", f"{g[5]}.wasm")
        os.makedirs(os.path.dirname(out), exist_ok=True)
        compile_wasm(os.path.join(c, g[4]), g[5], out)
        for name, spec in (("highlights.scm", hl or g[6]), ("injections.scm", g[7]), ("locals.scm", g[8])):
            text = query(spec, c)
            if text:
                write(os.path.join(EXT, ext, "queries", lang, name), text)


if __name__ == "__main__":
    main()
