Nucleus server (remote / browser version)
=========================================

日本語
------
このマシンのファイル・ターミナル・Git・言語サーバー・拡張機能を、ブラウザの Nucleus から使えるようにします。

1. 起動する
     Linux / macOS:  ./start.sh 0.0.0.0 8443
     Windows:        start.cmd 0.0.0.0 8443
   1 つ目は待ち受ける IP アドレス（0.0.0.0 はすべて、127.0.0.1 はこのマシンだけ）、2 つ目はポートです。
2. パスワード
   環境変数 NUCLEUS_PASSWORD で渡します。渡さなければ、起動のたびに作って画面に表示します。
     Linux / macOS:  NUCLEUS_PASSWORD='好きなパスワード' ./start.sh 0.0.0.0 8443
     Windows:        set NUCLEUS_PASSWORD=好きなパスワード  →  start.cmd 0.0.0.0 8443
3. ブラウザで https://<このマシンの IP>:8443/ を開き、パスワードを入れます。
   最初の 1 回だけ「この接続は保護されていません」と出ます（サーバーが自分で作った証明書のため）。
   起動時に表示される「証明書の指紋」と、ブラウザの証明書の表示が同じなら、「詳細」→「進む」で開けます。

  - 持っている証明書を使う:  nucleus-server --tls-cert cert.pem --tls-key key.pem
  - リバースプロキシ（HTTPS）の後ろに置く:  nucleus-server --no-tls --host 127.0.0.1
  - Chrome / Edge / Firefox / Safari の新しい版で動きます（WebGPU。なければ URL に ?webgl を付けると WebGL で描きます）。

English
-------
Lets you use this machine's files, terminals, git, language servers and extensions from Nucleus in a browser.

1. Start:     ./start.sh 0.0.0.0 8443        (Windows: start.cmd 0.0.0.0 8443)
2. Password:  set NUCLEUS_PASSWORD; without it, one is generated and printed at each start.
3. Open https://<this machine>:8443/ and log in. The first visit warns about the self-signed certificate;
   compare the fingerprint printed at start with the one the browser shows, then continue.
   Use --tls-cert/--tls-key for your own certificate, or --no-tls behind an HTTPS reverse proxy.
