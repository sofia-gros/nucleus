# Microsoft Store に出す手順

Nucleus を Microsoft Store に出すための準備と手順です。
リポジトリの側（パッケージ・アイコン・説明文・画面写真・プライバシーポリシー）はそろっています。
残りは、Partner Center（Microsoft の開発者向けの画面）で、アカウントを持つ人がする作業です。

## そろっているもの

| もの | 場所 |
|---|---|
| MSIX パッケージの説明（マニフェスト） | `packaging/windows/AppxManifest.xml` |
| MSIX を作るスクリプト | `packaging/windows/make-msix.ps1` |
| タイル・ロゴの画像（50 枚） | `packaging/windows/Assets/`（`node scripts/make-icons.js` で作り直せる） |
| 実行ファイルのアイコン | `packaging/icons/nucleus.ico`（`crates/nucleus/build.rs` が入れる） |
| リリースで MSIX を作る段 | `.github/workflows/release.yml` の `msix` |
| ストアの説明文（日本語・英語） | `docs/store/listing.md` |
| 画面写真（1920×1080、日本語・英語 4 枚ずつ） | `docs/store/screenshots/ja/`・`docs/store/screenshots/en/` |
| ストアのロゴ（300×300・1080×1080） | `docs/store/images/` |
| プライバシーポリシー | `docs/PRIVACY.md`（URL は下） |

Store から入れた版は、アプリの中の「アップデート」を出しません（Store が更新するため）。

## 手順

### 1. 開発者アカウントを作る
1. https://partner.microsoft.com/dashboard を開き、Microsoft アカウントでサインインする。
2. 「アプリとゲーム」の開発者として登録する（個人か会社かを選ぶ。料金は登録の画面の案内に従う）。
3. 個人の場合は本人確認、会社の場合は会社の確認があり、数日かかることがある。

### 2. 名前を予約する
1. 「アプリとゲーム」→「新しい製品」→「MSIX または PWA アプリ」。
2. 名前に「Nucleus」を入れて「製品名を確認」。使われていたら「Nucleus Editor」「Nucleus Code Editor」などにする。

### 3. 製品の ID を GitHub に書く
1. Partner Center の製品の画面で「製品の管理」→「製品 ID」（Product identity）を開く。
2. そこにある 4 つの値を、GitHub のリポジトリの「Settings」→「Secrets and variables」→「Actions」→「Variables」タブ
   →「New repository variable」で登録する（秘密の値ではないので Variables でよい）。

| GitHub の変数の名前 | Partner Center の項目 | 例 |
|---|---|---|
| `MSSTORE_IDENTITY_NAME` | Package/Identity/Name | `12345Example.Nucleus` |
| `MSSTORE_PUBLISHER` | Package/Identity/Publisher | `CN=ABCD1234-...` |
| `MSSTORE_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName | 登録した名前 |
| `MSSTORE_DISPLAY_NAME` | 予約した製品名 | `Nucleus` |

### 4. Store 用の MSIX を作る
変数を登録したあとにリリースを動かすと、リリースに `nucleus-windows-x86_64.msix` が付きます
（変数が無いときは、試し用の ID で作るだけで、リリースには付けません）。
新しい版を出すときに一緒にできます。今の版（1.4.0）で作り直したいときは、Actions の「Release」を
タグ `v1.4.0` でもう一度動かします。

MSIX の版は、タグから 4 つの数にします（`v1.4.0` → `1.4.0.0`）。Store には、前より大きい版しか出せません。

### 5. 申請する
Partner Center の製品の画面で「申請を開始」して、次の項目を埋めます。

**価格と使用可能状況**
- 価格: 無料。市場: すべて（または選ぶ）。公開: 認定のあとすぐ、など好きなもの。

**プロパティ**
- カテゴリ: 開発者ツール（Developer tools）。
- プライバシーポリシーの URL: `https://github.com/sofia-gros/nucleus/blob/master/docs/PRIVACY.md`
- Web サイト: `https://github.com/sofia-gros/nucleus`
- サポートの連絡先: `https://github.com/sofia-gros/nucleus/issues`
- 「個人情報にアクセス・収集・送信するか」: はい（Git の Push・共同編集・AI のエージェントで、利用者の内容を利用者が選んだ先へ送るため。上のプライバシーポリシーで説明している）。
- システム要件: キーボード・マウスを「推奨」、メモリ 4 GB を「推奨」。

**年齢区分**（IARC のアンケート）
- 種類: ゲームではないアプリ（「その他」または「生産性」）。
- 暴力・性的な表現・ギャンブルなど: すべていいえ。
- 「利用者どうしがやり取り・内容を共有できるか」: はい（共同編集）。
- 「位置情報を共有するか」「デジタルの購入があるか」: いいえ。
- 結果は「3 歳以上」相当になる見込み（共同編集のため「ユーザーの交流あり」の印が付くことがある）。

**パッケージ**
- 手順 4 の `nucleus-windows-x86_64.msix` をアップロードする。
- デバイスの種類: デスクトップ（Windows 10/11）だけ。

**ストア登録情報**（日本語と英語の 2 つを足す）
- 説明・短い説明・新機能・製品の機能・検索キーワード・著作権: `docs/store/listing.md` から貼る。
- 画面写真: 日本語は `docs/store/screenshots/ja/`、英語は `docs/store/screenshots/en/` の 4 枚。
- ストアのロゴ: 1:1 のボックスアートに `docs/store/images/logo-1080.png`、
  アプリのタイルのアイコン（300×300）に `docs/store/images/logo-300.png`。

**申請のオプション**
- 「制限付きの機能」の理由（`runFullTrust`）に、次をそのまま書く:

  > Nucleus is a desktop code editor. It needs full trust to open and save the user's project files anywhere on disk, to run the integrated terminal, and to start language servers, debuggers, Git and build tools as child processes. It is a Win32 application packaged as MSIX.

- 「認定の注意事項」（テストする人への説明）に、次を書く:

  > No account or sign-in is needed. Open any folder with File > Open Folder to try the editor, terminal (Ctrl+`) and search (Ctrl+Shift+F). Language features, themes and tools are installed from the Extensions view (Ctrl+Shift+X); extensions run in a WebAssembly sandbox and show the permissions they need before installing, and they are part of the app's described functionality. The AI panel requires third-party AI agent accounts and is optional. The in-app updater is disabled when the app is installed from the Store.

最後に「Store に提出」。認定には数日かかることがあります。落ちたときは、理由が Partner Center に出ます。

## 次の版から
1. いつもどおりリリースする（変数が登録してあれば、MSIX もリリースに付く）。
2. Partner Center で「更新」→ 新しい申請 →「パッケージ」で古い MSIX を消して新しい MSIX を入れる →「新機能」を書き換える → 提出。

## 自分の PC で試す（任意）
Store に出す前に MSIX を入れて試せます。Windows SDK（Visual Studio の「Windows アプリ SDK」か単体の Windows SDK）を入れ、
管理者の PowerShell で:

```powershell
cargo build --release -p nucleus
pwsh packaging/windows/make-msix.ps1 -Exe target/release/nucleus.exe -Tag v1.4.0 -Out nucleus-test.msix -TestSign
Add-AppxPackage nucleus-test.msix
```

`-TestSign` は自分で作った証明書で署名し、この PC で信頼させます（Store に出すパッケージは署名しない。Store が署名する）。
Microsoft の「Windows App Certification Kit」（Windows SDK に入っている）で、認定と同じ確かめも前もってできます。

## 気をつけること
- Store の版と zip の版は、設定などの保存場所が別になります（MSIX は AppData をパッケージごとに分けるため）。
- Store の版はアプリの中で更新しません。設定の「アップデートを確かめる」は効きません。
- 説明文・画面写真を変えたら `docs/store/` を直して、Partner Center の申請にも反映します。
