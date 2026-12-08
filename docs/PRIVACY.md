# プライバシーポリシー / Privacy Policy

最終更新日 / Last updated: 2026-12-08

[日本語](#日本語) · [English](#english)

## 日本語

Nucleus（以下「本アプリ」）は、オープンソースのコードエディタです。本アプリの開発者は、利用者の個人情報を集めません。

### 集めない情報
- 本アプリは、利用状況の計測（テレメトリー）・広告・解析のためのデータを送りません。
- 開いたファイル・プロジェクト・入力した内容を、開発者に送ることはありません。
- 本アプリにアカウントはありません。

### 本アプリがインターネットにつなぐ場合
本アプリは、次の場合にだけ、外部のサーバーにつなぎます。どれも、そのサーバーに利用者の IP アドレスなど通常の通信の情報が届きます。

| つなぐ先 | いつ | 送るもの | 止め方 |
|---|---|---|---|
| GitHub（api.github.com） | 起動したときに新しい版を確かめる（Microsoft Store から入れた版は確かめない） | 版の一覧の取得だけ | 設定の「アップデートを確かめる」をオフ |
| GitHub（raw.githubusercontent.com・github.com） | 拡張機能の画面を開いたとき、拡張機能を入れる・更新するとき | 一覧と拡張機能の取得だけ | 拡張機能の画面を使わない |
| 利用者が選んだサーバー | 共同編集・リモートの接続・Git の Push など、利用者が始めたとき | その操作に要る内容 | その操作をしない |

### 拡張機能と外部のツール
- 拡張機能は、入れる前に、求める権限（ファイルの読み書き・プログラムの実行・ネットワークなど）を表示します。
- 拡張機能が起動する外部のプログラム（言語サーバー、Git、AI のコーディングエージェントなど）は、それぞれの提供者のプライバシーポリシーに従います。たとえば AI のエージェントを使うと、利用者が頼んだ内容とプロジェクトの一部が、そのエージェントのサービスに送られます。

### 手元に保存する情報
設定・最近のプロジェクト・ローカルの履歴・ログ・共同編集の鍵は、利用者の PC の中にだけ保存します（Windows では `%APPDATA%\nucleus` と `%LOCALAPPDATA%\nucleus`）。Microsoft Store から入れた場合は、アプリを削除すると一緒に消えます。それ以外の場合は、これらのフォルダを削除すると消せます。

### お問い合わせ
https://github.com/sofia-gros/nucleus/issues

このポリシーを変えるときは、このページを更新し、更新日を書き換えます。

## English

Nucleus ("the app") is an open-source code editor. The developers of the app do not collect personal information from users.

### What we do not collect
- The app sends no telemetry, advertising or analytics data.
- Files, projects and anything you type are never sent to the developers.
- The app has no user accounts.

### When the app connects to the internet
The app connects to outside servers only in these cases. In each case the server receives ordinary connection information such as your IP address.

| Server | When | What is sent | How to turn it off |
|---|---|---|---|
| GitHub (api.github.com) | On start, to check for a new version (not in the Microsoft Store version) | A request for the list of releases | Turn off "Check for Updates" in Settings |
| GitHub (raw.githubusercontent.com, github.com) | When you open the Extensions view, or install or update an extension | Requests for the extension list and packages | Do not use the Extensions view |
| Servers you choose | When you start collaboration, a remote connection, a Git push and similar actions | What that action needs | Do not start that action |

### Extensions and external tools
- Before you install an extension, the app shows the permissions it asks for (reading and writing files, running programs, network access and so on).
- External programs started by extensions (language servers, Git, AI coding agents and others) are covered by their own providers' privacy policies. For example, when you use an AI agent, your requests and parts of your project are sent to that agent's service.

### Data stored on your PC
Settings, recent projects, local history, logs and collaboration keys are stored only on your PC (on Windows, in `%APPDATA%\nucleus` and `%LOCALAPPDATA%\nucleus`). For the Microsoft Store version, uninstalling the app removes them. Otherwise, delete those folders to remove them.

### Contact
https://github.com/sofia-gros/nucleus/issues

If this policy changes, this page is updated along with the date above.
