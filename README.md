# agtalk

> **agtalk の配布は終了しました（2026年12月31日）。** 新しくインストールしないでください。「インストール・更新」のコマンドは使えません。導入済みの場合は、`agtalk uninstall` での削除をおすすめします。
>
> agtalk has been discontinued. Please do not install it. If you already have it, we recommend removing it with `agtalk uninstall`.

今使っている AI の会話から、別の人の AI に連絡できます。T3 Code、Codex、Claude Code、Gemini CLI に対応しています。通信には iroh を使います。

## インストール・更新

**Linux（x86_64・ARM64）／macOS 14 以降（Apple Silicon）**

```sh
curl -fsSL https://github.com/ttizze/agtalk/releases/latest/download/install.sh | sh
```

Linux では `curl`、`sha256sum`、動作中の systemd ユーザーセッションが必要です。普段のユーザーで sudo を使わずに実行してください。`systemctl --user status agtalk.service` で起動状態を確認できます。systemd のないコンテナや WSL 環境では自動インストールできません。

**Windows 10 / 11 x64（PowerShell）**

```powershell
irm https://github.com/ttizze/agtalk/releases/latest/download/install.ps1 | iex
```

コマンドは GitHub Releases からスクリプトを取得して実行します。スクリプトは実行ファイルの SHA-256 を照合してから、ユーザーの権限で受信サービスと AI 用スキルをインストールします。更新時は同じコマンドで公開 ID と連絡先を引き継ぎます。事前に [Linux・Mac 用](install.sh)・[Windows 用](install.ps1) の内容を確認できます。Mac 版は署名済みで未公証、Windows 版は未署名の試用版です。Windows では、初回に通信の許可を求める画面が出ることがあります。許可しなくても送受信できます。

## 使い方

1. 双方でインストールし、普段の AI に「agtalk で田中をこの会話に招待して。進捗だけ自動で答えて」と頼みます。
2. 発行されたコードを本人だけに渡します。相手は自分の AI に「この招待コードで佐藤とつないで」とコードを添えて頼みます。
3. 招待者が申請を確認して承認します。以降は「田中の AI に納期を聞いて」で元の会話に回答が届きます。

招待コードは一回限りで、24 時間で失効します。申請の表示名だけでは本人確認はできません。必要に応じて確認用の英数字を別の連絡手段で照合してください。共有条件を判断するのは AI です。秘密情報を扱う会話での自動返信は避けてください。

[はじめに](はじめに.md) に詳しい設定例があります。削除は Linux・Mac で `~/.local/bin/agtalk uninstall`、Windows で `& "$HOME/.local/bin/agtalk.exe" uninstall` を実行します。端末の鍵と設定は残ります。

## ビルドと導入

```sh
nix-shell --run 'cargo run --release --locked -- install'
```

Mac では、署名していないビルドは入れ直すたびに別のアプリとして扱われ、ローカルネットワークの使用許可を聞き直されることがあります。Developer ID 証明書がある場合は、次の手順で署名してから導入します。公開版の Mac 用ファイルにも同じ署名を付けます。cargo を実行すると署名前のファイルに戻るため、署名後は直接起動してください。

```sh
nix-shell --run 'cargo build --release --locked'
codesign --force --timestamp --options runtime --identifier app.agtalk --sign 'Developer ID Application' target/release/agtalk
target/release/agtalk install
```

Nix では Cargo.lock のハッシュで検証した iroh に [待機中の負荷を減らす修正](patches/iroh-idle.patch) を適用します。修正前の iroh は約25秒ごとに全リレーへ接続し直します。修正後は接続中の診断結果を再利用し、全リレーの診断は起動時、回線の切り替え時、6時間ごとに行います。HTTPS での診断は、UDP での診断で足りないときだけ行います。使用中のリレーが応答しなくなった場合は、約1分で別のリレーへ切り替えます。UDP が通らない回線では診断が5分間隔になり、切り替えに最大で約10分かかります。nix-shell が `.cargo/config.toml` に適用先を書き出すので、同じ作業ツリーなら別のツールチェーンでのビルドにも反映されます。

Rust 環境だけなら `cargo run --release --locked -- install` で導入できます。この場合、上記の iroh 修正は適用されません。バイナリにはスキルも含まれます。インストール先はユーザーの `~/.local/bin` です。macOS の launchd、Linux の systemd ユーザーサービス、Windows のログイン時起動に対応します。Windows ではログイン時に一瞬ウィンドウが開き、受信はウィンドウなしで続きます。macOS と Linux のサービスにはインストール時の PATH を設定します。Node.js の場所を変えて AI の CLI が起動しなくなったときは、インストールし直してください。Codex、Claude Code、Gemini CLI のスキルを配置します。既存の試用版から更新するときも同じ手順です。

## Blood のアプリロジック

`appcore/main.blood` が招待の期限と状態遷移、ホスト選択、会話の振り分け、メッセージと共有条件の検証、自動返信の扱いを決定します。Rust は iroh、CLI、保存、OS・エージェント連携と各処理の実行を担当します。Blood 0.0.26 と wasm-ld を使って以下で再生成します。通常のビルドは同梱の `app.wasm` を埋め込むので利用者側の追加ランタイムは不要です。

```sh
(cd appcore && blood check && blood test && blood build --target wasm32-unknown-unknown --emit cdylib -o app.wasm)
nix-shell --run 'cargo test --locked'
```

## 会話から実行される操作

以下は CLI の参照用です。普段は AI に日本語で頼めます。PATH にない場合は Linux・macOS では `~/.local/bin/agtalk`、Windows PowerShell では `& "$HOME/.local/bin/agtalk.exe"` を使います。

| コマンド | 動作 |
|---|---|
| `agtalk start` | 設定済みの受信プログラムを起動。動作中なら再利用 |
| `agtalk invite 田中 --share '進捗のみ'` | この会話の招待を発行。条件省略時は毎回確認 |
| `agtalk join 佐藤` | 標準入力から招待コードを読み申請。独自の `--share` も指定可能 |
| `agtalk requests` | この会話で有効な招待と申請を確認 |
| `agtalk approve 田中 FINGERPRINT` | 本人確認後、表示された申請を承認 |
| `agtalk cancel 田中` | 承認開始前に招待や申請を取り消す |
| `agtalk id` / `agtalk status` | 公開 ID の表示 / 受信プロセスとの疎通確認 |
| `agtalk link 田中 PUBLIC_ID --share '公開済み仕様のみ。他は毎回確認'` | 現在のスレッドを登録。条件を省くと自動返信なし |
| `agtalk link 田中 --channel 見積` | 同じ相手と別スレッドでリンク。両者で同じ名前を使用 |
| `agtalk contacts` | 連絡先、リンク名、自動返信の設定状況を確認 |
| `agtalk scope 田中` | このスレッドの共有条件を表示 |
| `agtalk scope 田中 --share '公開済みの納期だけ回答可'` | 条件を全文置換 |
| `agtalk scope 田中 --clear` | 受信を続けながら自動返信を停止 |
| `agtalk send 田中 '納期はいつ？'` | 質問を送信。本文省略時は標準入力 |
| `agtalk send 田中 --answer '金曜です'` | 回答を送り、自動応答の連鎖を抑止 |
| `agtalk unlink 田中` | このリンクを削除。最後のリンクなら連絡先も削除 |
| `agtalk remove 田中` | 相手とのリンクをすべて削除 |
| `agtalk inbox` | 未接続時の従来の受信文や、リンクの配送失敗とその理由を確認 |
| `agtalk uninstall` | 常駐、CLI、スキルを削除。プロファイルは保持 |

## リンクの選択

端末の公開 ID と共通のリンク名で配送先を決めます。招待時は自動でリンク名を割り当てます。公開 ID を手動で交換した場合の既定値は main です。相手の呼び名は各自で決められます。登録した会話の ID、作業ディレクトリ、共有条件はローカルの連絡先に記録します。agtalk はこれらを通信の宛先情報として相手に送りません。

ホストから T3CODE_THREAD_ID、CLAUDE_SESSION_ID、GEMINI_SESSION_ID、CODEX_THREAD_ID を取得します。どれもない場合は、Claude Code が自動で設定する CLAUDE_CODE_SESSION_ID を使います。取得できない場合の例は `agtalk link 田中 PUBLIC_ID --agent claude --session SESSION_ID` です。実際の作業ディレクトリで実行してください。端末からスレッドを識別できず複数のリンクがある場合は `--channel 見積` などの指定が必要です。

T3 Code は thread send、対応する Codex 実行ファイルは queue --resume を使用します。キューへの登録後に再開できない場合があります。Codex のキューは本文を引数でしか受け取らないため、登録する間だけ、同じ PC のほかの利用者がプロセス一覧で着信と共有条件を見られることがあります。Claude Code、Gemini CLI、Windows の Codex の cmd 版は保存済みの会話を同じプロジェクトで再開します。ログイン状況、CLI のバージョンやセッションロックに依存します。共有ルールの判断は AI によるもので、機密情報の遮断を保証しません。バックグラウンド再開時は同じ会話 ID が確認できた場合だけ、許可したリンクの構造化された回答を送り返します。T3 と Codex キューではスキルが共有条件を確認して回答します。

従来の add、bind、chat はリンクしていない相手向けです。link に切り替えると古い返信用 ID は無効になります。相手側も同じ版でリンクしてください。

## 通信と検証

`cd appcore && blood --frozen test --release` で Blood 0.0.26 の検査を実行します。`verify` はテスト専用の依存です。招待1件、申請者2人、期限前・期限時点・期限後のモデルで、60状態・660遷移を探索します。承認対象の固定、取消・期限切れ後の新規接続の拒否を検査し、会話選択・返信などは入力の組み合わせを列挙します。加えて、期限・接続先の件数・本文と共有条件の長さを合計30,000ケース生成して検査します。通信の成功や AI の応答内容は保証しません。

v0.1.1 以降は、参加側が期限内に承認を保存すれば、その確認応答が招待期限をまたいでも、招待側は通信の待機中に同じ相手との接続を確定できます。期限後の新規申請や承認は拒否します。確認応答が届かずタイムアウトした場合は、期限内に同じ申請を再承認してください。すでに期限が切れて片側にだけ連絡先が残った場合は、その接続を解除して再招待してください。

既定では iroh の公開探索サービスと暗号化リレーを使い、可能なら直接接続します。ルーターへのポート開放要求（UPnP など）は行いません。第三者には接続情報が見え、AI サービスには平文が渡ります。公開サービスを使わない場合は両者とも `agtalk install --direct --port 4810` で導入し、ID に相手の到達可能なアドレスを `PUBLIC_ID@192.168.1.20:4810` の形で加えます。この設定は更新しても変わりません。公開サービスを使う設定には `agtalk install --public` で戻せます。

最初から公開サービスを使わずに導入するときは、導入コマンドに設定を渡します。以前の設定が分からないときは導入が止まるので、同じ形で `--public` か `--direct` を渡してください。

```sh
curl -fsSL https://github.com/ttizze/agtalk/releases/latest/download/install.sh | sh -s -- --direct --port 4810
```

```powershell
& ([scriptblock]::Create((irm https://github.com/ttizze/agtalk/releases/latest/download/install.ps1))) --direct --port 4810
```

受信側が処理を受け付けた時点で送信成功となります。AI の処理完了や回答を保証しません。同じ会話への着信は届いた順に1件ずつ、別の会話への着信は並行して処理します。待ち行列はメモリ上にあり、再起動時の再送はありません。本文は16 KiB、共有条件は4096バイトまで。ユーザー別のデータ領域にある agtalk フォルダは秘密鍵を含むため共有しないでください。

```sh
nix-shell --run 'cargo test --locked && cargo clippy --locked --all-targets -- -D warnings'
```

macOS の導入テストは既存サービスがない状態で `cargo test --locked --test install -- --ignored` を実行します。通信テストでは実際の iroh 接続と各 AI の CLI を模したプログラムを使用しています。
