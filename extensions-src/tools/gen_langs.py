"""言語の拡張機能（extensions-src/lang-*。lang-rust は手で書いたもの）の extension.yaml とスニペットを作る。

文法（grammars/*.wasm）と問い合わせ（queries/）は build_grammars.py が作る。ここではそれを宣言に書くだけ。
使い方: python3 extensions-src/tools/gen_langs.py
"""
import json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_grammars
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")

def S(prefix, body, desc):
    return {"prefix": prefix, "body": body if isinstance(body, list) else [body], "description": desc}

L = {}

# 言語サーバーが見つからないときに利用者に見せる入れ方（コマンド名ごと）。
INSTALL = {
    "yaml-language-server": "npm i -g yaml-language-server",
    "taplo": "npm i -g @taplo/cli",
    "typescript-language-server": "npm i -g typescript-language-server typescript",
    "jdtls": "https://github.com/eclipse-jdtls/eclipse.jdt.ls",
    "vscode-html-language-server": "npm i -g vscode-langservers-extracted",
    "vscode-css-language-server": "npm i -g vscode-langservers-extracted",
    "vscode-json-language-server": "npm i -g vscode-langservers-extracted",
    "pyright-langserver": "npm i -g pyright",
    "gopls": "go install golang.org/x/tools/gopls@latest",
    "clangd": "https://clangd.llvm.org/installation",
    "bash-language-server": "npm i -g bash-language-server",
    "lua-language-server": "https://luals.github.io/#install",
    "marksman": "https://github.com/artempyanykh/marksman/releases",
    "zls": "https://github.com/zigtools/zls/releases",
    "vue-language-server": "npm i -g @vue/language-server@2 typescript",
    "csharp-ls": "dotnet tool install --global csharp-ls",
    "kotlin-language-server": "https://github.com/fwcd/kotlin-language-server/releases",
    "intelephense": "npm i -g intelephense",
    "ruby-lsp": "gem install ruby-lsp",
    "sqls": "go install github.com/sqls-server/sqls@latest",
}

L["yaml"] = dict(
    name="YAML", desc="YAML support: completion, validation and hover from JSON Schemas (GitHub Actions, Kubernetes, docker-compose…) via yaml-language-server, plus snippets.",
    note="yaml-language-server（npm i -g yaml-language-server）を PATH から使う。",
    languages=[("yaml", ["yml", "yaml"], [])],
    servers=[("yaml", "yaml-language-server", ["--stdio"])],
    snippets={"yaml": {
        "Key: value": S("key", "${1:key}: ${2:value}", "A key and its value"),
        "Mapping": S("map", ["${1:key}:", "\t${2:child}: ${3:value}"], "A nested mapping"),
        "List": S("list", ["${1:key}:", "\t- ${2:item}", "\t- ${3:item}"], "A key with a list"),
        "Multi-line string": S(["block", "|"], ["${1:key}: |", "\t${0}"], "A literal block (keeps newlines)"),
        "Folded string": S(["folded", ">"], ["${1:key}: >", "\t${0}"], "A folded block (joins lines)"),
        "Anchor": S("anchor", ["${1:defaults}: &${1:defaults}", "\t${2:key}: ${3:value}"], "Define an anchor"),
        "Merge anchor": S("merge", ["${1:name}:", "\t<<: *${2:defaults}", "\t${3:key}: ${4:value}"], "Merge an anchor into a mapping"),
        "Document": S("---", ["---", "$0"], "Start a new document"),
        "Schema comment": S("schema", "# yaml-language-server: \\$schema=${1:https://json.schemastore.org/}$0", "Pick the JSON Schema for this file"),
        "GitHub Actions workflow": S("workflow", ["name: ${1:CI}", "", "on:", "\tpush:", "\t\tbranches: [${2:main}]", "\tpull_request:", "", "jobs:", "\t${3:build}:", "\t\truns-on: ${4:ubuntu-latest}", "\t\tsteps:", "\t\t\t- uses: actions/checkout@v4", "\t\t\t- run: ${5:echo hello}"], "A GitHub Actions workflow"),
        "GitHub Actions step": S("step", ["- name: ${1:Step}", "\trun: ${0}"], "A workflow step"),
        "docker-compose service": S("service", ["${1:web}:", "\timage: ${2:nginx:latest}", "\tports:", "\t\t- \"${3:8080}:${4:80}\"", "\tenvironment:", "\t\t${5:KEY}: ${6:value}"], "A docker-compose service"),
        "Kubernetes Deployment": S("deployment", ["apiVersion: apps/v1", "kind: Deployment", "metadata:", "\tname: ${1:app}", "spec:", "\treplicas: ${2:1}", "\tselector:", "\t\tmatchLabels:", "\t\t\tapp: ${1:app}", "\ttemplate:", "\t\tmetadata:", "\t\t\tlabels:", "\t\t\t\tapp: ${1:app}", "\t\tspec:", "\t\t\tcontainers:", "\t\t\t\t- name: ${1:app}", "\t\t\t\t\timage: ${3:image}", "\t\t\t\t\tports:", "\t\t\t\t\t\t- containerPort: ${4:80}"], "A Kubernetes Deployment"),
    }},
)

L["toml"] = dict(
    name="TOML", desc="TOML support: validation, completion and formatting via Taplo (with schemas for Cargo.toml, pyproject.toml…), plus snippets.",
    note="Taplo の CLI（cargo install taplo-cli --locked、または npm i -g @taplo/cli）を PATH から使う。",
    languages=[("toml", ["toml"], ["Cargo.lock"])],
    servers=[("toml", "taplo", ["lsp", "stdio"])],
    snippets={"toml": {
        "Table": S("table", ["[${1:table}]", "${2:key} = ${3:\"value\"}"], "A table"),
        "Array of tables": S("array-table", ["[[${1:items}]]", "${2:key} = ${3:\"value\"}"], "An array of tables"),
        "Key": S("key", "${1:key} = ${2:\"value\"}", "A key and its value"),
        "Inline table": S("inline", "${1:key} = { ${2:a} = ${3:1}, ${4:b} = ${5:2} }", "An inline table"),
        "Multi-line string": S("multiline", ["${1:key} = \"\"\"", "${0}", "\"\"\""], "A multi-line string"),
        "Cargo package": S("package", ["[package]", "name = \"${1:name}\"", "version = \"${2:0.1.0}\"", "edition = \"${3:2024}\"", "", "[dependencies]", "$0"], "Cargo.toml: the package"),
        "Cargo dependency": S("dep", "${1:serde} = { version = \"${2:1}\", features = [${3:\"derive\"}] }", "Cargo.toml: a dependency with features"),
        "Cargo workspace": S("workspace", ["[workspace]", "resolver = \"3\"", "members = [\"${1:crates/*}\"]"], "Cargo.toml: a workspace"),
        "pyproject": S("project", ["[project]", "name = \"${1:name}\"", "version = \"${2:0.1.0}\"", "requires-python = \">=${3:3.10}\"", "dependencies = [$0]"], "pyproject.toml: the project"),
    }},
)

L["ini"] = dict(
    name="INI / Config", desc="Syntax colours and snippets for INI-style config files (.ini, .cfg, .conf, .cnf, .properties, .editorconfig, my.cnf, php.ini, .gitconfig).",
    note="言語サーバーは無い（色付けはエディタの文法、スニペットだけ）。",
    languages=[("ini", ["ini", "cfg", "cnf", "conf", "properties", "inf"], [".editorconfig", ".gitconfig", ".npmrc", "my.cnf", "php.ini"])],
    servers=[],
    snippets={"ini": {
        "Section": S("section", ["[${1:section}]", "${2:key} = ${3:value}"], "A section"),
        "Key": S("key", "${1:key} = ${2:value}", "A key and its value"),
        "Comment": S("comment", "; ${0}", "A comment"),
        "editorconfig": S("editorconfig", ["root = true", "", "[*]", "charset = utf-8", "end_of_line = ${1|lf,crlf|}", "indent_style = ${2|space,tab|}", "indent_size = ${3:4}", "insert_final_newline = true", "trim_trailing_whitespace = true"], ".editorconfig: the usual settings"),
        "MySQL [mysqld]": S("mysqld", ["[mysqld]", "port = ${1:3306}", "bind-address = ${2:127.0.0.1}", "character-set-server = utf8mb4", "max_connections = ${3:151}"], "my.cnf: the server section"),
        "MySQL [client]": S("client", ["[client]", "user = ${1:root}", "host = ${2:localhost}", "port = ${3:3306}"], "my.cnf: the client section"),
        "Git user": S("user", ["[user]", "\tname = ${1:Your Name}", "\temail = ${2:you@example.com}"], ".gitconfig: who you are"),
        "Git alias": S("alias", ["[alias]", "\t${1:st} = ${2:status}"], ".gitconfig: an alias"),
    }},
)

L["powershell"] = dict(
    name="PowerShell", desc="PowerShell syntax colours and snippets (functions, parameters, pipelines, try/catch, classes).",
    note="色付けはエディタの文法（tree-sitter-powershell）。言語サーバー（PowerShell Editor Services）は起動に場所の指定が要るので、今は入れない。",
    languages=[("powershell", ["ps1", "psm1", "psd1"], [])],
    servers=[],
    snippets={"powershell": {
        "Function": S("function", ["function ${1:Verb-Noun} {", "\tparam(", "\t\t[Parameter(Mandatory)]", "\t\t[string]\\$${2:Name}", "\t)", "\t$0", "}"], "A function with a parameter"),
        "Advanced function": S("cmdlet", ["function ${1:Verb-Noun} {", "\t[CmdletBinding()]", "\tparam(", "\t\t[Parameter(Mandatory, ValueFromPipeline)]", "\t\t[string]\\$${2:InputObject}", "\t)", "\tbegin {}", "\tprocess {", "\t\t$0", "\t}", "\tend {}", "}"], "A function that works in a pipeline"),
        "Parameter": S("param", "[Parameter(${1:Mandatory})][${2:string}]\\$${3:Name}", "A parameter"),
        "If": S("if", ["if (${1:\\$condition}) {", "\t$0", "}"], "if"),
        "If / else": S("ifelse", ["if (${1:\\$condition}) {", "\t$2", "} else {", "\t$0", "}"], "if … else"),
        "Foreach": S("foreach", ["foreach (\\$${1:item} in \\$${2:items}) {", "\t$0", "}"], "Loop over a collection"),
        "ForEach-Object": S("%", "${1:\\$items} | ForEach-Object { ${0:\\$_} }", "Do something with each pipeline item"),
        "Where-Object": S("?", "${1:\\$items} | Where-Object { \\$_.${2:Name} -${3:eq} ${4:'value'} }", "Filter the pipeline"),
        "For": S("for", ["for (\\$${1:i} = 0; \\$${1:i} -lt ${2:10}; \\$${1:i}++) {", "\t$0", "}"], "A counting loop"),
        "Switch": S("switch", ["switch (${1:\\$value}) {", "\t${2:'a'} { $3 }", "\tdefault { $0 }", "}"], "switch"),
        "Try / catch": S("try", ["try {", "\t$1", "} catch {", "\tWrite-Error \\$_", "} finally {", "\t$0", "}"], "Handle errors"),
        "Class": S("class", ["class ${1:Name} {", "\t[${2:string}]\\$${3:Property}", "", "\t${1:Name}([${2:string}]\\$${4:value}) {", "\t\t\\$this.${3:Property} = \\$${4:value}", "\t}", "}"], "A class"),
        "Hashtable": S("hash", ["\\$${1:table} = @{", "\t${2:Key} = ${3:'value'}", "}"], "A hashtable"),
        "PSCustomObject": S("pscustom", ["[PSCustomObject]@{", "\t${1:Name} = ${2:'value'}", "}"], "A custom object"),
        "Comment-based help": S("help", ["<#", ".SYNOPSIS", "\t${1:What it does}", ".DESCRIPTION", "\t${2:More detail}", ".EXAMPLE", "\t${3:Verb-Noun -Name x}", "#>"], "Help for a script or function"),
        "Script header": S("strict", ["#Requires -Version ${1:7.0}", "Set-StrictMode -Version Latest", "\\$ErrorActionPreference = 'Stop'", "$0"], "Strict mode and stop on errors"),
    }},
)

js_common = {
    "Function": S("function", ["function ${1:name}(${2:params}) {", "\t$0", "}"], "A function"),
    "Arrow function": S("arrow", "const ${1:name} = (${2:params}) => {\n\t$0\n};", "An arrow function"),
    "Async function": S("async", ["async function ${1:name}(${2:params}) {", "\t$0", "}"], "An async function"),
    "Class": S("class", ["class ${1:Name} {", "\tconstructor(${2:params}) {", "\t\t$0", "\t}", "}"], "A class"),
    "If": S("if", ["if (${1:condition}) {", "\t$0", "}"], "if"),
    "If / else": S("ifelse", ["if (${1:condition}) {", "\t$2", "} else {", "\t$0", "}"], "if … else"),
    "For of": S("forof", ["for (const ${1:item} of ${2:items}) {", "\t$0", "}"], "Loop over values"),
    "For in": S("forin", ["for (const ${1:key} in ${2:object}) {", "\t$0", "}"], "Loop over keys"),
    "For": S("for", ["for (let ${1:i} = 0; ${1:i} < ${2:items}.length; ${1:i}++) {", "\t$0", "}"], "A counting loop"),
    "Try / catch": S("try", ["try {", "\t$1", "} catch (${2:error}) {", "\t$0", "}"], "Handle errors"),
    "Import": S("import", "import { ${2:name} } from '${1:module}';", "Import names from a module"),
    "Import default": S("importd", "import ${2:name} from '${1:module}';", "Import the default export"),
    "Export function": S("exportf", ["export function ${1:name}(${2:params}) {", "\t$0", "}"], "Export a function"),
    "Console log": S("log", "console.log(${0});", "Print to the console"),
    "Promise": S("promise", ["new Promise((resolve, reject) => {", "\t$0", "});"], "A new promise"),
    "Fetch JSON": S("fetch", ["const ${1:res} = await fetch(${2:url});", "const ${3:data} = await ${1:res}.json();"], "Fetch and read JSON"),
    "setTimeout": S("timeout", ["setTimeout(() => {", "\t$0", "}, ${1:1000});"], "Run later"),
    "Test": S("test", ["test('${1:does something}', () => {", "\t$0", "});"], "A test (Jest / Vitest / node:test)"),
    "Describe": S("describe", ["describe('${1:thing}', () => {", "\t$0", "});"], "A group of tests"),
}
ts_extra = {
    "Interface": S("interface", ["interface ${1:Name} {", "\t${2:key}: ${3:string};", "}"], "An interface"),
    "Type alias": S("type", "type ${1:Name} = ${0};", "A type alias"),
    "Enum": S("enum", ["enum ${1:Name} {", "\t${2:A},", "}"], "An enum"),
    "Typed function": S("tfunction", ["function ${1:name}(${2:arg}: ${3:string}): ${4:void} {", "\t$0", "}"], "A function with types"),
}
react = {
    "React component": S("rfc", ["export function ${1:Component}(${2:props}) {", "\treturn (", "\t\t<div>$0</div>", "\t);", "}"], "A React function component"),
    "useState": S("usestate", "const [${1:value}, ${2:setValue}] = useState(${3:initial});", "A React state hook"),
    "useEffect": S("useeffect", ["useEffect(() => {", "\t$0", "}, [${1}]);"], "A React effect hook"),
    "useRef": S("useref", "const ${1:ref} = useRef(${2:null});", "A React ref hook"),
    "useMemo": S("usememo", ["const ${1:value} = useMemo(() => ${2:compute()}, [${3}]);"], "A memoized value"),
    "useCallback": S("usecallback", ["const ${1:handle} = useCallback((${2}) => {", "\t$0", "}, [${3}]);"], "A memoized callback"),
    "useContext": S("usecontext", "const ${1:value} = useContext(${2:Context});", "Read a React context"),
    "useReducer": S("usereducer", "const [${1:state}, ${2:dispatch}] = useReducer(${3:reducer}, ${4:initial});", "A React reducer hook"),
    "createContext": S("createcontext", "export const ${1:Name}Context = createContext(${2:null});", "Create a React context"),
    "Import React": S("imr", "import { ${1:useState} } from \"react\";", "Import from React"),
    "Default export component": S("rfce", ["export default function ${1:Component}() {", "\treturn (", "\t\t<div>$0</div>", "\t);", "}"], "A default-exported React component"),
    "Arrow component": S("rafc", ["export const ${1:Component} = (${2:props}) => {", "\treturn <div>$0</div>;", "};"], "A React arrow function component"),
    "Map to elements": S("rmap", ["{${1:items}.map((${2:item}) => (", "\t<${3:li} key={${2:item}.id}>$0</${3:li}>", "))}"], "Render a list"),
    "Conditional render": S("rcond", "{${1:condition} && ${2:<p>Shown</p>}}", "Render when a condition holds"),
    "Fragment": S("frag", ["<>", "\t$0", "</>"], "A React fragment"),
    "Custom hook": S("rhook", ["export function use${1:Thing}(${2}) {", "\tconst [${3:value}, ${4:setValue}] = useState(${5:null});", "\t$0", "\treturn ${3:value};", "}"], "A custom React hook"),
}
react_ts = {
    "Typed component": S("rfct", ["type ${1:Component}Props = {", "\t${2:title}: ${3:string};", "};", "", "export function ${1:Component}({ ${2:title} }: ${1:Component}Props) {", "\treturn <div>{${2:title}}</div>;", "}"], "A React component with typed props"),
    "Typed useState": S("usestatet", "const [${1:value}, ${2:setValue}] = useState<${3:string}>(${4:\"\"});", "A typed React state hook"),
}
L["javascript"] = dict(
    name="JavaScript / TypeScript", desc="JavaScript, TypeScript, JSX and TSX (React): errors, completion, hover, go to definition, rename and formatting via typescript-language-server, plus snippets.",
    note="typescript-language-server と typescript（npm i -g typescript-language-server typescript）を PATH から使う。js・jsx・ts・tsx を 1 つのサーバーで。React のスニペット付き。",
    languages=[("javascript", ["js", "mjs", "cjs"], []), ("jsx", ["jsx"], []), ("typescript", ["ts", "mts", "cts"], []), ("tsx", ["tsx"], [])],
    servers=[(l, "typescript-language-server", ["--stdio"]) for l in ["javascript", "jsx", "typescript", "tsx"]],
    # Deno のプロジェクトでは、Node.js / Bun / Deno の拡張機能の `deno lsp` に任せる。
    server_extra="unless_root_has: [deno.json, deno.jsonc]",
    # テストは Node.js の組み込みのテストランナー（node --test）。結果は spec の書式で読む。
    test_runners=[{
        "id": "node-test", "label": "node --test",
        "patterns": ["*.test.js", "*.test.mjs", "*.test.cjs", "*.spec.js", "*.spec.mjs", "*.spec.cjs"],
        "tests": ["(?m)^[ \\t]*(?:it|test)(?:\\.only)?\\([ \\t]*[\"'`](?P<name>[^\"'`]+)"],
        "suites": ["(?m)^[ \\t]*(?:describe|suite)\\([ \\t]*[\"'`](?P<name>[^\"'`]+)"],
        "command": "node",
        "run_all": ["--test", "--test-reporter=spec"],
        "run_file": ["--test", "--test-reporter=spec", "${file}"],
        "run_test": ["--test", "--test-reporter=spec", "--test-name-pattern", "^${name}$", "${file}"],
        "results": {
            "passed": "^\\s*✔ (?P<name>.+?)(?: \\([\\d.]+m?s\\))?$",
            "failed": "^\\s*✖ (?P<name>.+?)(?: \\([\\d.]+m?s\\))?$",
            "skipped": "^\\s*﹣ (?P<name>.+?)(?: \\([\\d.]+m?s\\))? # SKIP",
        },
    }],
    snippets={"javascript": js_common, "jsx": {**js_common, **react}, "typescript": {**js_common, **ts_extra}, "tsx": {**js_common, **ts_extra, **react, **react_ts}},
)

L["java"] = dict(
    name="Java", desc="Java support via Eclipse JDT Language Server (errors, completion, hover, go to definition, refactoring for Maven and Gradle projects), plus snippets.",
    note="Eclipse JDT Language Server の `jdtls` コマンド（brew install jdtls など。Java 21 以降が要る）を PATH から使う。",
    languages=[("java", ["java"], [])],
    servers=[("java", "jdtls", [])],
    snippets={"java": {
        "Class": S("class", ["public class ${1:Name} {", "\t$0", "}"], "A class"),
        "Main": S(["main", "psvm"], ["public static void main(String[] args) {", "\t$0", "}"], "The main method"),
        "Println": S(["sout", "println"], "System.out.println(${0});", "Print a line"),
        "Method": S("method", ["${1:public} ${2:void} ${3:name}(${4}) {", "\t$0", "}"], "A method"),
        "Constructor": S("ctor", ["public ${1:Name}(${2}) {", "\t$0", "}"], "A constructor"),
        "Field": S("field", "private ${1:String} ${2:name};", "A private field"),
        "Getter and setter": S("getset", ["public ${1:String} get${2:Name}() {", "\treturn ${3:name};", "}", "", "public void set${2:Name}(${1:String} ${3:name}) {", "\tthis.${3:name} = ${3:name};", "}"], "A getter and a setter"),
        "Interface": S("interface", ["public interface ${1:Name} {", "\t$0", "}"], "An interface"),
        "Record": S("record", "public record ${1:Name}(${2:String name}) {}", "A record"),
        "Enum": S("enum", ["public enum ${1:Name} {", "\t${2:A}, ${3:B}", "}"], "An enum"),
        "If": S("if", ["if (${1:condition}) {", "\t$0", "}"], "if"),
        "For each": S(["foreach", "fore"], ["for (${1:var} ${2:item} : ${3:items}) {", "\t$0", "}"], "Loop over a collection"),
        "For": S(["for", "fori"], ["for (int ${1:i} = 0; ${1:i} < ${2:n}; ${1:i}++) {", "\t$0", "}"], "A counting loop"),
        "While": S("while", ["while (${1:condition}) {", "\t$0", "}"], "while"),
        "Switch": S("switch", ["switch (${1:value}) {", "\tcase ${2:A} -> ${3};", "\tdefault -> ${0};", "}"], "A switch with arrows"),
        "Try / catch": S("try", ["try {", "\t$1", "} catch (${2:Exception} ${3:e}) {", "\t$0", "}"], "Handle an exception"),
        "Try with resources": S("trywr", ["try (${1:var} ${2:in} = ${3}) {", "\t$0", "}"], "Close a resource for you"),
        "Lambda": S("lambda", "(${1:x}) -> ${0}", "A lambda"),
        "Override": S("override", ["@Override", "public ${1:String} ${2:toString}() {", "\t$0", "}"], "Override a method"),
        "JUnit test": S("test", ["@Test", "void ${1:doesSomething}() {", "\t$0", "}"], "A JUnit 5 test"),
    }},
)

L["html"] = dict(
    name="HTML", desc="HTML support: tag and attribute completion, hover, formatting, embedded CSS and JS, plus snippets.",
    note="言語サーバーは npm の vscode-langservers-extracted に入っているもの（npm i -g vscode-langservers-extracted）を PATH から使う。",
    languages=[("html", ["html", "htm"], [])],
    servers=[("html", "vscode-html-language-server", ["--stdio"])],
    init={"provideFormatter": True, "embeddedLanguages": {"css": True, "javascript": True}},
    snippets={"html": {
        "HTML document": S(["html5", "!"], ["<!DOCTYPE html>", "<html lang=\"${1:en}\">", "<head>", "\t<meta charset=\"UTF-8\">", "\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">", "\t<title>${2:Document}</title>", "</head>", "<body>", "\t$0", "</body>", "</html>"], "A whole HTML5 page"),
        "Div": S("div", "<div class=\"${1}\">$0</div>", "A div with a class"),
        "Link": S("a", "<a href=\"${1:#}\">$0</a>", "A link"),
        "Image": S("img", "<img src=\"${1}\" alt=\"${2}\">", "An image"),
        "Stylesheet": S(["link", "css"], "<link rel=\"stylesheet\" href=\"${1:style.css}\">", "Link a stylesheet"),
        "Script": S("script", "<script src=\"${1:main.js}\"${2: defer}></script>", "Load a script"),
        "Module script": S("module", ["<script type=\"module\">", "\t$0", "</script>"], "An inline module script"),
        "Unordered list": S("ul", ["<ul>", "\t<li>$1</li>", "\t<li>$0</li>", "</ul>"], "A list"),
        "Table": S("table", ["<table>", "\t<thead>", "\t\t<tr><th>${1}</th></tr>", "\t</thead>", "\t<tbody>", "\t\t<tr><td>$0</td></tr>", "\t</tbody>", "</table>"], "A table"),
        "Form": S("form", ["<form action=\"${1}\" method=\"${2|post,get|}\">", "\t$0", "\t<button type=\"submit\">${3:Send}</button>", "</form>"], "A form"),
        "Input": S("input", ["<label for=\"${1:name}\">${2:Name}</label>", "<input id=\"${1:name}\" name=\"${1:name}\" type=\"${3|text,email,password,number,checkbox|}\">"], "A labelled input"),
        "Button": S("button", "<button type=\"${1|button,submit|}\">$0</button>", "A button"),
        "Meta": S("meta", "<meta name=\"${1:description}\" content=\"${2}\">", "A meta tag"),
        "Comment": S("comment", "<!-- $0 -->", "A comment"),
    }},
)

L["css"] = dict(
    name="CSS / SCSS", desc="CSS and SCSS support: property and value completion, colour info, errors, hover, plus snippets.",
    note="言語サーバーは npm の vscode-langservers-extracted に入っているもの（npm i -g vscode-langservers-extracted）を PATH から使う。",
    languages=[("css", ["css", "scss"], [])],
    servers=[("css", "vscode-css-language-server", ["--stdio"])],
    init={"provideFormatter": True},
    snippets={"css": {
        "Rule": S("rule", ["${1:selector} {", "\t$0", "}"], "A rule"),
        "Flex row": S("flex", ["display: flex;", "align-items: ${1:center};", "justify-content: ${2:space-between};", "gap: ${3:8px};"], "A flex row"),
        "Grid": S("grid", ["display: grid;", "grid-template-columns: ${1:repeat(3, 1fr)};", "gap: ${2:16px};"], "A grid"),
        "Center": S("center", ["display: grid;", "place-items: center;"], "Centre the contents"),
        "Media query": S("media", ["@media (${1:max-width}: ${2:600px}) {", "\t$0", "}"], "A media query"),
        "Dark mode": S("dark", ["@media (prefers-color-scheme: dark) {", "\t$0", "}"], "Styles for dark mode"),
        "Custom property": S(["var", "--"], "--${1:name}: ${2:value};", "A custom property"),
        "Use variable": S("usevar", "var(--${1:name})", "Use a custom property"),
        "Keyframes": S("keyframes", ["@keyframes ${1:name} {", "\tfrom { ${2} }", "\tto { ${0} }", "}"], "An animation"),
        "Transition": S("transition", "transition: ${1:all} ${2:0.2s} ${3:ease};", "A transition"),
        "Font face": S("fontface", ["@font-face {", "\tfont-family: '${1:Name}';", "\tsrc: url('${2:font.woff2}') format('woff2');", "\tfont-display: swap;", "}"], "Load a font"),
        "Import": S("import", "@import '${1:file}';", "Import another stylesheet"),
    }},
)

L["json"] = dict(
    name="JSON", desc="JSON support: schema validation and completion for package.json, tsconfig.json and more, formatting, plus snippets.",
    note="言語サーバーは npm の vscode-langservers-extracted に入っているもの（npm i -g vscode-langservers-extracted）を PATH から使う。",
    languages=[("json", ["json", "jsonc", "json5"], [])],
    servers=[("json", "vscode-json-language-server", ["--stdio"])],
    init={"provideFormatter": True},
    snippets={"json": {
        "Key": S("key", "\"${1:key}\": ${2:\"value\"}", "A key and its value"),
        "Object": S("object", "\"${1:key}\": {\n\t$0\n}", "A key with an object"),
        "Array": S("array", "\"${1:key}\": [\n\t$0\n]", "A key with an array"),
        "Schema": S("schema", "\"\\$schema\": \"${1:https://json.schemastore.org/}\"", "Pick the JSON Schema"),
        "npm script": S("script", "\"${1:build}\": \"${2:command}\"", "package.json: a script"),
    }},
)

L["python"] = dict(
    name="Python", desc="Python support via Pyright (type checking, completion, hover, go to definition, rename), debugging via debugpy, plus snippets.",
    note="Pyright（npm i -g pyright、または pip install pyright）の pyright-langserver を PATH から使う。",
    languages=[("python", ["py", "pyi"], [])],
    servers=[("python", "pyright-langserver", ["--stdio"])],
    # デバッグは debugpy（pip install debugpy）。アダプターは python3 -m debugpy.adapter。
    debuggers=[{
        "type": "debugpy", "label": "Python (debugpy)", "languages": ["python"],
        "command": "python3", "args": ["-m", "debugpy.adapter"],
        "configurations": [
            {"name": "Python: Current File", "request": "launch", "program": "${file}",
             "cwd": "${workspaceFolder}", "console": "internalConsole", "justMyCode": True},
        ],
    }],
    # テストは pytest（pip install pytest）。-v の「<パス>::<テスト> PASSED」を読む。
    test_runners=[{
        "id": "pytest", "label": "pytest",
        "patterns": ["test_*.py", "*_test.py"],
        "tests": ["(?m)^[ \\t]*(?:async[ \\t]+)?def[ \\t]+(?P<name>test\\w*)"],
        "suites": ["(?m)^[ \\t]*class[ \\t]+(?P<name>Test\\w*)"],
        "command": "python3",
        "run_all": ["-m", "pytest", "-v"],
        "run_file": ["-m", "pytest", "-v", "${file}"],
        "run_test": ["-m", "pytest", "-v", "${file}::${id}"],
        "results": {
            "passed": "^(?P<name>\\S+::\\S+) PASSED",
            "failed": "^(?P<name>\\S+::\\S+) FAILED",
            "skipped": "^(?P<name>\\S+::\\S+) SKIPPED",
        },
    }],
    snippets={"python": {
        "Function": S("def", ["def ${1:name}(${2}) -> ${3:None}:", "\t${0:pass}"], "A function"),
        "Async function": S("adef", ["async def ${1:name}(${2}) -> ${3:None}:", "\t${0:pass}"], "An async function"),
        "Class": S("class", ["class ${1:Name}:", "\tdef __init__(self${2}) -> None:", "\t\t${0:pass}"], "A class"),
        "Dataclass": S("dataclass", ["from dataclasses import dataclass", "", "@dataclass", "class ${1:Name}:", "\t${2:field}: ${3:str}"], "A dataclass"),
        "Main": S(["main", "ifmain"], ["def main() -> None:", "\t${0:pass}", "", "", "if __name__ == \"__main__\":", "\tmain()"], "Run main when the file is run"),
        "If": S("if", ["if ${1:condition}:", "\t${0:pass}"], "if"),
        "For": S("for", ["for ${1:item} in ${2:items}:", "\t${0:pass}"], "Loop"),
        "Try / except": S("try", ["try:", "\t${1:pass}", "except ${2:Exception} as ${3:e}:", "\t${0:raise}"], "Handle an exception"),
        "With open": S("with", ["with open(${1:path}, \"${2|r,w,a,rb,wb|}\", encoding=\"utf-8\") as ${3:f}:", "\t${0:pass}"], "Open a file"),
        "List comprehension": S("lc", "[${1:x} for ${1:x} in ${2:items}${3: if ${4:cond}}]", "Build a list"),
        "Print f-string": S("pf", "print(f\"{${1:value}}\")", "Print an f-string"),
        "Test": S("test", ["def test_${1:name}() -> None:", "\tassert ${0:True}"], "A pytest test"),
    }},
)

L["go"] = dict(
    name="Go", desc="Go support via gopls (errors, completion, hover, go to definition, formatting, imports), plus snippets.",
    note="gopls（go install golang.org/x/tools/gopls@latest）を PATH から使う。",
    languages=[("go", ["go"], [])],
    servers=[("go", "gopls", [])],
    # テストは go test -v の「--- PASS: TestX」を読む。動かすのはファイルのあるパッケージ。
    test_runners=[{
        "id": "go-test", "label": "go test",
        "patterns": ["*_test.go"],
        "tests": ["(?m)^func[ \\t]+(?P<name>Test\\w*)\\("],
        "command": "go",
        "run_all": ["test", "-v", "./..."],
        "run_file": ["test", "-v", "./${dir}"],
        "run_test": ["test", "-v", "./${dir}", "-run", "^${name}$"],
        "results": {
            "passed": "^\\s*--- PASS: (?P<name>\\S+)",
            "failed": "^\\s*--- FAIL: (?P<name>\\S+)",
            "skipped": "^\\s*--- SKIP: (?P<name>\\S+)",
        },
    }],
    snippets={"go": {
        "Main": S("main", ["package main", "", "import \"fmt\"", "", "func main() {", "\tfmt.Println(${0:\"hello\"})", "}"], "A main package"),
        "Function": S("func", ["func ${1:name}(${2}) ${3:error} {", "\t$0", "}"], "A function"),
        "Method": S("meth", ["func (${1:r} *${2:Type}) ${3:Name}(${4}) ${5:error} {", "\t$0", "}"], "A method"),
        "If err": S(["iferr", "ife"], ["if err != nil {", "\treturn ${1:err}", "}"], "Return the error"),
        "Struct": S("struct", ["type ${1:Name} struct {", "\t${2:Field} ${3:string}", "}"], "A struct"),
        "Interface": S("interface", ["type ${1:Name} interface {", "\t${2:Method}() ${3:error}", "}"], "An interface"),
        "For range": S(["forr", "range"], ["for ${1:i}, ${2:v} := range ${3:items} {", "\t$0", "}"], "Loop over a slice or map"),
        "Goroutine": S("go", ["go func() {", "\t$0", "}()"], "Run concurrently"),
        "Test": S("test", ["func Test${1:Name}(t *testing.T) {", "\t$0", "}"], "A test"),
        "Printf": S(["pf", "printf"], "fmt.Printf(\"${1:%v}\\n\", ${2})", "Print formatted"),
    }},
)

L["c"] = dict(
    name="C / C++", desc="C and C++ support via clangd (errors, completion, hover, go to definition, formatting; reads compile_commands.json), plus snippets.",
    note="clangd（LLVM。apt install clangd、brew install llvm、winget install LLVM など）を PATH から使う。",
    languages=[("c", ["c", "h"], []), ("cpp", ["cc", "cpp", "cxx", "hpp", "hh"], [])],
    servers=[("c", "clangd", []), ("cpp", "clangd", [])],
    snippets={
        "c": {
            "Main": S("main", ["#include <stdio.h>", "", "int main(int argc, char *argv[]) {", "\t$0", "\treturn 0;", "}"], "A main function"),
            "Include": S(["inc", "#include"], "#include <${1:stdio.h}>", "Include a header"),
            "Include guard": S(["guard", "once"], ["#ifndef ${1:NAME_H}", "#define ${1:NAME_H}", "", "$0", "", "#endif"], "An include guard"),
            "Function": S("fn", ["${1:void} ${2:name}(${3:void}) {", "\t$0", "}"], "A function"),
            "Struct": S("struct", ["typedef struct {", "\t${2:int x};", "} ${1:Name};"], "A struct type"),
            "For": S("for", ["for (${1:int} ${2:i} = 0; ${2:i} < ${3:n}; ${2:i}++) {", "\t$0", "}"], "A counting loop"),
            "If": S("if", ["if (${1:condition}) {", "\t$0", "}"], "if"),
            "Printf": S("printf", "printf(\"${1:%d}\\n\", ${2});", "Print formatted"),
            "Malloc": S("malloc", ["${1:int} *${2:p} = malloc(sizeof(${1:int}) * ${3:n});", "if (!${2:p}) {", "\treturn ${4:-1};", "}"], "Allocate and check"),
        },
        "cpp": {
            "Main": S("main", ["#include <iostream>", "", "int main() {", "\tstd::cout << ${1:\"hello\"} << '\\n';", "\treturn 0;", "}"], "A main function"),
            "Include": S(["inc", "#include"], "#include <${1:vector}>", "Include a header"),
            "Pragma once": S("once", "#pragma once", "Include once"),
            "Class": S("class", ["class ${1:Name} {", "public:", "\t${1:Name}();", "\t~${1:Name}();", "", "private:", "\t$0", "};"], "A class"),
            "Struct": S("struct", ["struct ${1:Name} {", "\t$0", "};"], "A struct"),
            "Namespace": S("ns", ["namespace ${1:name} {", "", "$0", "", "}  // namespace ${1:name}"], "A namespace"),
            "Range for": S(["for", "forr"], ["for (${1:const auto&} ${2:item} : ${3:items}) {", "\t$0", "}"], "Loop over a range"),
            "If": S("if", ["if (${1:condition}) {", "\t$0", "}"], "if"),
            "Lambda": S("lambda", "[${1:&}](${2}) { $0 }", "A lambda"),
            "Unique pointer": S("unique", "auto ${1:p} = std::make_unique<${2:T}>(${3});", "A unique_ptr"),
            "Cout": S("cout", "std::cout << ${1} << '\\n';", "Print a line"),
        },
    },
)

L["bash"] = dict(
    name="Shell Script", desc="Bash / sh support via bash-language-server (errors with ShellCheck, completion, hover, go to definition), plus snippets.",
    note="bash-language-server（npm i -g bash-language-server）を PATH から使う。ShellCheck があれば問題も出る。",
    languages=[("bash", ["sh", "bash", "zsh"], ["Dockerfile", ".bashrc", ".zshrc", ".profile"])],
    servers=[("bash", "bash-language-server", ["start"])],
    snippets={"bash": {
        "Shebang": S(["bash", "#!"], ["#!/usr/bin/env bash", "set -euo pipefail", "$0"], "A script header that stops on errors"),
        "Function": S("function", ["${1:name}() {", "\t$0", "}"], "A function"),
        "If": S("if", ["if [[ ${1:condition} ]]; then", "\t$0", "fi"], "if"),
        "If / else": S("ifelse", ["if [[ ${1:condition} ]]; then", "\t$2", "else", "\t$0", "fi"], "if … else"),
        "For": S("for", ["for ${1:item} in ${2:\"\\$@\"}; do", "\t$0", "done"], "Loop"),
        "While read": S("read", ["while IFS= read -r ${1:line}; do", "\t$0", "done < ${2:file}"], "Read a file line by line"),
        "Case": S("case", ["case \"${1:\\$1}\" in", "\t${2:a})", "\t\t$3", "\t\t;;", "\t*)", "\t\t$0", "\t\t;;", "esac"], "case"),
        "Script dir": S("dir", "dir=\"\\$(cd \"\\$(dirname \"\\${BASH_SOURCE[0]}\")\" && pwd)\"", "The folder this script is in"),
        "Usage": S("usage", ["usage() {", "\techo \"Usage: \\$0 ${1:<args>}\" >&2", "\texit 1", "}"], "Print usage and exit"),
    }},
)

L["lua"] = dict(
    name="Lua", desc="Lua support via lua-language-server (errors, completion, hover, go to definition), plus snippets.",
    note="lua-language-server（brew install lua-language-server、GitHub のリリースなど）を PATH から使う。",
    languages=[("lua", ["lua"], [])],
    servers=[("lua", "lua-language-server", [])],
    snippets={"lua": {
        "Function": S("function", ["function ${1:name}(${2})", "\t$0", "end"], "A function"),
        "Local function": S("lfunction", ["local function ${1:name}(${2})", "\t$0", "end"], "A local function"),
        "If": S("if", ["if ${1:condition} then", "\t$0", "end"], "if"),
        "For pairs": S("pairs", ["for ${1:k}, ${2:v} in pairs(${3:t}) do", "\t$0", "end"], "Loop over a table"),
        "For ipairs": S("ipairs", ["for ${1:i}, ${2:v} in ipairs(${3:t}) do", "\t$0", "end"], "Loop over a list"),
        "For": S("for", ["for ${1:i} = ${2:1}, ${3:10} do", "\t$0", "end"], "A counting loop"),
        "Module": S("module", ["local M = {}", "", "$0", "", "return M"], "A module"),
    }},
)

L["markdown"] = dict(
    name="Markdown", version="1.2.0", desc="Markdown support: preview (Ctrl+Shift+V), headings in the outline, Marksman (links and headings: completion, go to definition, rename, broken-link errors) and snippets.",
    note="プレビューと見出しのアウトラインは宣言だけ（描くのは Core）。Marksman（brew install marksman、GitHub のリリースなど）を PATH から使う。",
    languages=[("markdown", ["md", "markdown", "mdx"], []), ("markdown_inline", [], [])],
    servers=[("markdown", "marksman", ["server"])],
    previews=[{"languages": ["markdown"], "format": "markdown"}],
    # 見出し（`#` の数で深さ）。コードの囲みの中は数えない。
    outlines=[{
        "languages": ["markdown"],
        "patterns": [r"^\s{0,3}(?P<level>#{1,6})\s+(?P<name>.+?)(?:\s+#+)?\s*$"],
        "fences": ["```", "~~~"],
    }],
    snippets={"markdown": {
        "Code block": S(["code", "```"], ["```${1:rust}", "$0", "```"], "A fenced code block"),
        "Link": S("link", "[${1:text}](${2:url})", "A link"),
        "Image": S("img", "![${1:alt}](${2:path})", "An image"),
        "Table": S("table", ["| ${1:A} | ${2:B} |", "| --- | --- |", "| ${3} | ${0} |"], "A table"),
        "Task": S("task", "- [ ] ${0}", "A task list item"),
        "Details": S("details", ["<details>", "<summary>${1:Summary}</summary>", "", "$0", "", "</details>"], "A collapsible section"),
        "Front matter": S("front", ["---", "title: ${1}", "date: ${CURRENT_YEAR}-${CURRENT_MONTH}-${CURRENT_DATE}", "---", "$0"], "YAML front matter"),
    }},
)

def yaml_list(xs):
    return "[" + ", ".join(json.dumps(x) for x in xs) + "]"

# ソースの場所（詳細の画面にリンクで出す）。
REPOSITORY = "https://github.com/sofia-gros/nucleus/tree/master/extensions-src"
NUCLEUS = ">=1.2.0"
# 言語サーバーの `install` を読める Nucleus。
NUCLEUS_INSTALL = ">=1.2.1"
L["zig"] = dict(
    name="Zig", desc="Zig support via ZLS (errors, completion, hover, go to definition, formatting), plus snippets.",
    note="ZLS の `zls` コマンド（https://github.com/zigtools/zls、Zig 本体と同じ版のもの）を PATH から使う。",
    languages=[("zig", ["zig", "zon"], [])],
    servers=[("zig", "zls", [])],
    snippets={"zig": {
        "Main": S("main", ["const std = @import(\"std\");", "", "pub fn main() !void {", "\t$0", "}"], "A program's entry point"),
        "Import std": S("std", "const std = @import(\"std\");", "Import the standard library"),
        "Import": S("import", "const ${1:name} = @import(\"${2:file.zig}\");", "Import a file or package"),
        "Function": S("fn", ["fn ${1:name}(${2}) ${3:void} {", "\t$0", "}"], "A function"),
        "Public function": S("pfn", ["pub fn ${1:name}(${2}) ${3:void} {", "\t$0", "}"], "A public function"),
        "Struct": S("struct", ["const ${1:Name} = struct {", "\t${2:field}: ${3:u32},", "", "\tpub fn init(${4}) ${1:Name} {", "\t\treturn .{ $0 };", "\t}", "};"], "A struct with init"),
        "Enum": S("enum", ["const ${1:Name} = enum {", "\t${2:a},", "\t${3:b},", "};"], "An enum"),
        "Tagged union": S("union", ["const ${1:Name} = union(enum) {", "\t${2:a}: ${3:u32},", "\t${4:b}: ${5:void},", "};"], "A tagged union"),
        "Error set": S("error", "const ${1:Error} = error{ ${2:Failed} };", "An error set"),
        "Test": S("test", ["test \"${1:name}\" {", "\ttry std.testing.expect(${2:true});$0", "}"], "A test block"),
        "Expect equal": S("expecteq", "try std.testing.expectEqual(${1:expected}, ${2:actual});", "Assert two values are equal"),
        "If": S("if", ["if (${1:condition}) {", "\t$0", "}"], "An if statement"),
        "If optional": S("ifopt", ["if (${1:optional}) |${2:value}| {", "\t$0", "}"], "Unwrap an optional"),
        "For": S("for", ["for (${1:items}) |${2:item}| {", "\t$0", "}"], "Loop over a slice"),
        "For index": S("fori", ["for (${1:items}, 0..) |${2:item}, ${3:i}| {", "\t$0", "}"], "Loop with an index"),
        "While": S("while", ["while (${1:condition}) {", "\t$0", "}"], "A while loop"),
        "Switch": S("switch", ["switch (${1:value}) {", "\t${2:.a} => ${3:{}},", "\telse => ${4:{}},", "}"], "A switch expression"),
        "Catch": S("catch", "${1:call()} catch |${2:err}| ${3:return err};", "Handle an error"),
        "Defer": S("defer", "defer ${1:allocator.free(buf)};", "Run at the end of the scope"),
        "Errdefer": S("errdefer", "errdefer ${1:allocator.free(buf)};", "Run when the scope returns an error"),
        "Allocator": S("gpa", ["var gpa = std.heap.GeneralPurposeAllocator(.{}){};", "defer _ = gpa.deinit();", "const allocator = gpa.allocator();"], "A general purpose allocator"),
        "ArrayList": S("arraylist", ["var ${1:list}: std.ArrayList(${2:u8}) = .empty;", "defer ${1:list}.deinit(${3:allocator});"], "A growable list"),
        "Print": S("print", "std.debug.print(\"{s}\\n\", .{${1:value}});", "Print to stderr"),
        "Log": S("log", "std.log.info(\"${1:message}\", .{${2}});", "Log a message"),
        "build.zig": S("build", ["const std = @import(\"std\");", "", "pub fn build(b: *std.Build) void {", "\tconst target = b.standardTargetOptions(.{});", "\tconst optimize = b.standardOptimizeOption(.{});", "\tconst exe = b.addExecutable(.{", "\t\t.name = \"${1:app}\",", "\t\t.root_module = b.createModule(.{", "\t\t\t.root_source_file = b.path(\"src/main.zig\"),", "\t\t\t.target = target,", "\t\t\t.optimize = optimize,", "\t\t}),", "\t});", "\tb.installArtifact(exe);", "\tconst run = b.addRunArtifact(exe);", "\tb.step(\"run\", \"Run the app\").dependOn(&run.step);", "}"], "A build.zig with a run step"),
    }},
)

L["vue"] = dict(
    name="Vue", desc="Vue single-file components (.vue): errors, completion, hover and go to definition via the Vue language server (@vue/language-server 2.x), plus snippets.",
    note="Vue の言語サーバー（npm i -g @vue/language-server@2 typescript）を PATH から使う。色付けは HTML の文法。",
    languages=[("vue", ["vue"], [])],
    servers=[("vue", "vue-language-server", ["--stdio"])],
    init={"vue": {"hybridMode": False}, "typescript": {"tsdk": "node_modules/typescript/lib"}},
    snippets={"vue": {
        "Single-file component": S("vbase", ["<script setup lang=\"ts\">", "$0", "</script>", "", "<template>", "\t<div></div>", "</template>", "", "<style scoped>", "</style>"], "A <script setup> component"),
        "Script setup": S("vscript", ["<script setup lang=\"${1:ts}\">", "$0", "</script>"], "A <script setup> block"),
        "Template": S("vtemplate", ["<template>", "\t$0", "</template>"], "A template block"),
        "Style scoped": S("vstyle", ["<style scoped>", "$0", "</style>"], "A scoped style block"),
        "ref": S("vref", "const ${1:count} = ref(${2:0});", "A reactive ref"),
        "reactive": S("vreactive", "const ${1:state} = reactive({ ${2:key}: ${3:value} });", "A reactive object"),
        "computed": S("vcomputed", "const ${1:double} = computed(() => ${2:count.value * 2});", "A computed value"),
        "watch": S("vwatch", ["watch(${1:source}, (${2:value}) => {", "\t$0", "});"], "Watch a source"),
        "onMounted": S("vmounted", ["onMounted(() => {", "\t$0", "});"], "Run after mounting"),
        "defineProps": S("vprops", "const props = defineProps<{ ${1:title}: ${2:string} }>();", "Declare props"),
        "defineEmits": S("vemits", "const emit = defineEmits<{ ${1:change}: [${2:value: string}] }>();", "Declare events"),
        "defineModel": S("vmodel", "const ${1:model} = defineModel<${2:string}>();", "A v-model binding"),
        "v-for": S("vfor", "<${1:li} v-for=\"${2:item} in ${3:items}\" :key=\"${2:item}.id\">$0</${1:li}>", "Render a list"),
        "v-if": S("vif", "<${1:div} v-if=\"${2:condition}\">$0</${1:div}>", "Render when a condition holds"),
        "v-model": S("vinput", "<input v-model=\"${1:value}\" />", "An input bound with v-model"),
        "Event handler": S("von", "@${1:click}=\"${2:handler}\"", "Listen to an event"),
        "Import Vue": S("vimport", "import { ${1:ref} } from \"vue\";", "Import from Vue"),
    }},
)

L["csharp"] = dict(
    name="C#", desc="C# support via csharp-ls (errors, completion, hover, go to definition), plus snippets.",
    note="csharp-ls（dotnet tool install --global csharp-ls）を PATH から使う。",
    languages=[("csharp", ["cs", "csx"], [])],
    servers=[("csharp", "csharp-ls", [])],
    snippets={"csharp": {
        "Class": S("class", ["public class ${1:Name}", "{", "\t$0", "}"], "A class"),
        "Record": S("record", "public record ${1:Name}(${2:string Value});", "A record"),
        "Method": S("method", ["public ${1:void} ${2:Name}(${3})", "{", "\t$0", "}"], "A method"),
        "Property": S("prop", "public ${1:string} ${2:Name} { get; set; }", "An auto property"),
        "Main": S("main", ["static void Main(string[] args)", "{", "\t$0", "}"], "The entry point"),
        "Console.WriteLine": S("cw", "Console.WriteLine(${1});", "Write a line"),
        "foreach": S("foreach", ["foreach (var ${1:item} in ${2:items})", "{", "\t$0", "}"], "A foreach loop"),
        "try/catch": S("try", ["try", "{", "\t$0", "}", "catch (${1:Exception} ${2:ex})", "{", "\tthrow;", "}"], "A try/catch block"),
        "async method": S("async", ["public async Task${1:<T>} ${2:Name}Async(${3})", "{", "\t$0", "}"], "An async method"),
    }},
)

L["kotlin"] = dict(
    name="Kotlin", desc="Kotlin support via kotlin-language-server (errors, completion, hover, go to definition), plus snippets.",
    note="kotlin-language-server（https://github.com/fwcd/kotlin-language-server）を PATH から使う。",
    languages=[("kotlin", ["kt", "kts"], [])],
    servers=[("kotlin", "kotlin-language-server", [])],
    snippets={"kotlin": {
        "main": S("main", ["fun main() {", "\t$0", "}"], "The entry point"),
        "Function": S("fun", ["fun ${1:name}(${2}): ${3:Unit} {", "\t$0", "}"], "A function"),
        "Class": S("class", ["class ${1:Name}(${2}) {", "\t$0", "}"], "A class"),
        "Data class": S("data", "data class ${1:Name}(val ${2:value}: ${3:String})", "A data class"),
        "Object": S("object", ["object ${1:Name} {", "\t$0", "}"], "An object"),
        "when": S("when", ["when (${1:value}) {", "\t${2:else} -> ${3}", "}"], "A when expression"),
        "for": S("for", ["for (${1:item} in ${2:items}) {", "\t$0", "}"], "A for loop"),
        "println": S("println", "println(${1})", "Print a line"),
    }},
)

L["php"] = dict(
    name="PHP", desc="PHP support via Intelephense (errors, completion, hover, go to definition, formatting), plus snippets.",
    note="Intelephense（npm i -g intelephense）を PATH から使う。",
    languages=[("php", ["php", "phtml"], [])],
    servers=[("php", "intelephense", ["--stdio"])],
    snippets={"php": {
        "PHP tag": S("php", ["<?php", "", "$0"], "Open a PHP file"),
        "Function": S("function", ["function ${1:name}(${2}): ${3:void}", "{", "\t$0", "}"], "A function"),
        "Class": S("class", ["class ${1:Name}", "{", "\tpublic function __construct(${2})", "\t{", "\t\t$0", "\t}", "}"], "A class"),
        "foreach": S("foreach", ["foreach (\\$${1:items} as \\$${2:item}) {", "\t$0", "}"], "A foreach loop"),
        "echo": S("echo", "echo ${1};", "Echo a value"),
        "Namespace": S("namespace", "namespace ${1:App};", "A namespace"),
    }},
)

L["ruby"] = dict(
    name="Ruby", desc="Ruby support via Ruby LSP (errors, completion, hover, go to definition, formatting), plus snippets.",
    note="Ruby LSP（gem install ruby-lsp）を PATH から使う。",
    languages=[("ruby", ["rb", "rake", "gemspec"], ["Gemfile", "Rakefile"])],
    servers=[("ruby", "ruby-lsp", [])],
    snippets={"ruby": {
        "def": S("def", ["def ${1:name}(${2})", "\t$0", "end"], "A method"),
        "class": S("class", ["class ${1:Name}", "\tdef initialize(${2})", "\t\t$0", "\tend", "end"], "A class"),
        "module": S("module", ["module ${1:Name}", "\t$0", "end"], "A module"),
        "each": S("each", ["${1:items}.each do |${2:item}|", "\t$0", "end"], "Loop over items"),
        "if": S("if", ["if ${1:condition}", "\t$0", "end"], "An if statement"),
        "puts": S("puts", "puts ${1}", "Print a line"),
        "RSpec describe": S("describe", ["describe ${1:Thing} do", "\tit \"${2:works}\" do", "\t\t$0", "\tend", "end"], "An RSpec example group"),
    }},
)

L["sql"] = dict(
    name="SQL", desc="SQL support: completion and formatting via sqls, plus snippets.",
    note="sqls（go install github.com/sqls-server/sqls@latest）を PATH から使う。",
    languages=[("sql", ["sql"], [])],
    servers=[("sql", "sqls", [])],
    snippets={"sql": {
        "SELECT": S("select", ["SELECT ${1:*}", "FROM ${2:table}", "WHERE ${3:condition};"], "A SELECT query"),
        "INSERT": S("insert", ["INSERT INTO ${1:table} (${2:columns})", "VALUES (${3:values});"], "An INSERT statement"),
        "UPDATE": S("update", ["UPDATE ${1:table}", "SET ${2:column} = ${3:value}", "WHERE ${4:condition};"], "An UPDATE statement"),
        "DELETE": S("delete", ["DELETE FROM ${1:table}", "WHERE ${2:condition};"], "A DELETE statement"),
        "CREATE TABLE": S("create", ["CREATE TABLE ${1:name} (", "\tid ${2:INTEGER} PRIMARY KEY,", "\t$0", ");"], "Create a table"),
        "JOIN": S("join", "JOIN ${1:table} ON ${2:a}.${3:id} = ${1:table}.${4:id}", "A join"),
    }},
)

L["cmake"] = dict(
    name="CMake", desc="CMake highlighting and snippets.",
    note="言語サーバーは無い（色分けとスニペット）。",
    languages=[("cmake", ["cmake"], ["CMakeLists.txt"])],
    servers=[],
    snippets={"cmake": {
        "Project": S("project", ["cmake_minimum_required(VERSION ${1:3.20})", "project(${2:app} LANGUAGES ${3:CXX})", "", "add_executable(${2:app} ${4:main.cpp})"], "A minimal CMakeLists.txt"),
        "add_library": S("lib", "add_library(${1:name} ${2:src.cpp})", "A library target"),
        "target_link_libraries": S("link", "target_link_libraries(${1:target} PRIVATE ${2:lib})", "Link libraries"),
    }},
)

L["make"] = dict(
    name="Makefile", desc="Makefile highlighting.",
    note="言語サーバーは無い（色分け）。",
    languages=[("make", ["mk", "mak"], ["Makefile", "makefile", "GNUmakefile"])],
    servers=[],
    snippets={"make": {}},
)

L["diff"] = dict(
    name="Diff", desc="Highlighting for diff and patch files.",
    note="言語サーバーは無い（色分け）。",
    languages=[("diff", ["diff", "patch"], [])],
    servers=[],
    snippets={"diff": {}},
)

# 言語ごとの、エディタと言語サーバーのための情報。
C_LIKE = {"line": "//", "block": ["/*", "*/"]}
HASH = {"line": "#"}
WEB_INJECT = ["jsdoc", "json", "css", "html", "sql", "typescript", "javascript", "tsx", "yaml", "graphql"]
META = {
    "bash": {**HASH, "lsp_id": "shellscript"},
    "c": C_LIKE, "cpp": C_LIKE, "csharp": C_LIKE, "java": C_LIKE, "kotlin": C_LIKE, "go": C_LIKE, "zig": {"line": "//"},
    "javascript": {**C_LIKE, "inject": WEB_INJECT},
    "jsx": {**C_LIKE, "lsp_id": "javascriptreact", "inject": WEB_INJECT},
    "typescript": {**C_LIKE, "inject": WEB_INJECT},
    "tsx": {**C_LIKE, "lsp_id": "typescriptreact", "inject": WEB_INJECT},
    "json": {"line": "//"},
    "css": {"block": ["/*", "*/"]},
    "html": {"block": ["<!--", "-->"], "inject": ["javascript", "css"]},
    "vue": {"block": ["<!--", "-->"], "inject": ["javascript", "css"]},
    "markdown": {"block": ["<!--", "-->"], "inject": ["markdown_inline", "html", "toml", "yaml"]},
    "markdown_inline": {},
    "php": {**C_LIKE, "inject": ["php", "html", "css", "javascript", "json", "jsdoc", "graphql"]},
    "python": HASH, "ruby": HASH, "yaml": HASH, "toml": HASH, "cmake": HASH, "powershell": {"line": "#", "block": ["<#", "#>"]},
    "make": {**HASH, "lsp_id": "makefile"},
    "ini": {"line": ";"},
    "lua": {"line": "--", "block": ["--[[", "]]"]},
    "sql": {"line": "--", "block": ["/*", "*/"]},
    "diff": {},
}

# 画面に出す言語の名前（無ければ先頭を大文字にした名前）。
TITLES = {
    "bash": "Shell Script", "c": "C", "cpp": "C++", "csharp": "C#", "css": "CSS", "html": "HTML", "ini": "INI",
    "javascript": "JavaScript", "jsx": "JavaScript JSX", "json": "JSON", "markdown_inline": "Markdown (inline)",
    "php": "PHP", "powershell": "PowerShell", "sql": "SQL", "toml": "TOML", "tsx": "TypeScript JSX",
    "typescript": "TypeScript", "yaml": "YAML", "cmake": "CMake", "make": "Makefile",
}

# 言語名 → (文法のファイル, 問い合わせのフォルダ)。build_grammars.py の表から。
GRAMMAR_FILES = {}
for ext, lang, _c, _v, _d, symbol, *_ in build_grammars.GRAMMARS:
    GRAMMAR_FILES[lang] = (f"grammars/{symbol}.wasm", f"queries/{lang}")
for ext, lang, _se, src_lang, _hl in build_grammars.ALIASES:
    GRAMMAR_FILES[lang] = (GRAMMAR_FILES[src_lang][0], f"queries/{lang}")
# gpui-kit に文法が組み込まれている言語は、本体が色分けする（拡張機能に文法を入れない）。
for lang in build_grammars.BUILTIN:
    GRAMMAR_FILES.pop(lang, None)

for key, d in L.items():
    ext_id = f"nucleus.lang-{key}"
    folder = os.path.join(ROOT, f"lang-{key}")
    os.makedirs(os.path.join(folder, "snippets"), exist_ok=True)
    has_snippets = any(d["snippets"].values())
    perms_lang = ["grammars"] + (["snippets"] if has_snippets else []) + (["servers"] if d["servers"] else [])
    debuggers = d.get("debuggers", [])
    test_runners = d.get("test_runners", [])
    previews = d.get("previews", [])
    outlines = d.get("outlines", [])
    commands = sorted({s[1] for s in d["servers"]} | {x["command"] for x in debuggers} | {x["command"] for x in test_runners})
    lines = [
        f"# {d['name']} のサポート（公式）。{d['note']}",
        "# 色分けは grammars/ の文法（tree-sitter を WASM にしたもの）と queries/ の問い合わせ（build_grammars.py が作る）、",
        "# スニペットは snippets/ の VS Code と同じ形の JSON（gen_langs.py が作る）。",
        f"id: {ext_id}",
        f"name: {d['name']}",
        # 言語サーバーのあるものは、入れ方（install）を足した 1.1.0（Nucleus 1.2.1 から読める）。
        f"version: {d.get('version', '1.1.0' if d['servers'] else '1.0.0')}",
        "publisher: nucleus",
        f"description: {json.dumps(d['desc'])}",
        f"repository: {REPOSITORY}/lang-{key}",
        "api: { core: 1 }",
        f"nucleus: \"{NUCLEUS_INSTALL if d['servers'] else NUCLEUS}\"",
        "permissions:",
        f"  language: [{', '.join(perms_lang)}]",
    ]
    if commands:
        lines.append(f"  process: [{', '.join(commands)}]")
    if debuggers:
        lines.append("  debug: [adapters]")
    if test_runners:
        lines.append("  test: [runners]")
    editor_perms = (["preview"] if previews else []) + (["outline"] if outlines else [])
    if editor_perms:
        lines.append(f"  editor: [{', '.join(editor_perms)}]")
    lines.append("contributes:")
    lines.append("  languages:")
    for name, exts, files in d["languages"]:
        lines.append(f"    - name: {name}")
        lines.append(f"      title: {json.dumps(TITLES.get(name, name[:1].upper() + name[1:]))}")
        lines.append(f"      extensions: {yaml_list(exts)}")
        if files:
            lines.append(f"      file_names: {yaml_list(files)}")
        m = META.get(name)
        if m is None:
            raise SystemExit(f"META に {name} が無い")
        if m.get("lsp_id"):
            lines.append(f"      lsp_id: {m['lsp_id']}")
        if m.get("line"):
            lines.append(f"      line_comment: {json.dumps(m['line'])}")
        if m.get("block"):
            lines.append(f"      block_comment: {yaml_list(m['block'])}")
        if name in GRAMMAR_FILES:
            g, q = GRAMMAR_FILES[name]
            lines.append(f"      grammar: {g}")
            lines.append(f"      queries: {q}")
        if m.get("inject") and name in GRAMMAR_FILES:
            lines.append(f"      injection_languages: {yaml_list(m['inject'])}")
    if d["servers"]:
        lines.append("  language_servers:")
        install = INSTALL.get(d["servers"][0][1])
        for lang, cmd, args in d["servers"]:
            item = f"    - {{ language: {lang}, command: {cmd}"
            if args:
                item += f", args: {yaml_list(args)}"
            if d.get("init"):
                item += f", initialization_options: {json.dumps(d['init'])}"
            if d.get("server_extra"):
                item += ", " + d["server_extra"]
            if install:
                item += f", install: {json.dumps(install, ensure_ascii=False)}"
            lines.append(item + " }")
    if debuggers:
        # JSON は YAML としても読める（`${file}` などをそのまま書ける）。
        lines.append("  debuggers:")
        for x in debuggers:
            lines.append(f"    - {json.dumps(x, ensure_ascii=False)}")
    if test_runners:
        lines.append("  test_runners:")
        for x in test_runners:
            lines.append(f"    - {json.dumps(x, ensure_ascii=False)}")
    for key, items in (("previews", previews), ("outlines", outlines)):
        if items:
            lines.append(f"  {key}:")
            for x in items:
                lines.append(f"    - {json.dumps(x, ensure_ascii=False)}")
    if has_snippets:
        lines.append("  snippets:")
    for lang, snips in d["snippets"].items():
        if not snips:
            continue
        path = f"snippets/{lang}.json"
        with open(os.path.join(folder, path), "w") as f:
            json.dump(snips, f, ensure_ascii=False, indent=2)
            f.write("\n")
        lines.append(f"    - {{ language: {lang}, path: {path} }}")
    with open(os.path.join(folder, "extension.yaml"), "w") as f:
        f.write("\n".join(lines) + "\n")
    print(ext_id, sum(len(s) for s in d["snippets"].values()), "snippets")
