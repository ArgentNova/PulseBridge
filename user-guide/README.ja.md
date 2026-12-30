<p align="center"><img src="images/logo.png" width="92" alt="PulseBridge"></p>
<h1 align="center">PulseBridge</h1>
<p align="center"><strong>iPhone の通知を Bluetooth 経由で Windows のデスクトップに表示。</strong></p>
<p align="center">
  <a href="https://github.com/ArgentNova/PulseBridge/releases/latest"><img alt="最新版" src="https://img.shields.io/github/v/release/ArgentNova/PulseBridge?color=076bd9"></a>
  <img alt="Windows 11 x64" src="https://img.shields.io/badge/Windows_11-x64-076bd9">
  <img alt="Bluetooth Low Energy" src="https://img.shields.io/badge/Bluetooth_LE-ANCS-00836c">
  <a href="../src"><img alt="Rust" src="https://img.shields.io/badge/Rust-native-353b47"></a>
</p>

<p align="center"><a href="../README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <strong>日本語</strong></p>

PulseBridge は、iPhone に届いたメッセージや WeChat、メールなどの通知を PC 画面の右下に表示します。カレンダーは予定の詳細まで、チャットはタイトルだけ、といった設定がアプリごとにできます。PC で通知をオフにしても、iPhone にはこれまでどおり届きます。

Windows の通知領域に常駐し、Apple の [ANCS（Apple Notification Center Service）](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html) を使って iPhone と直接通信します。脱獄、iPhone への専用アプリのインストール、アカウント登録、クラウドサービスは不要です。

**[使い始める](#使い始める)** · [アプリ別の設定](#アプリ別の設定) · [よくある質問](#よくある質問) · [ソースをダウンロード](https://github.com/ArgentNova/PulseBridge/archive/refs/heads/main.zip) · [問題を報告](https://github.com/ArgentNova/PulseBridge/issues)

![iPhone と接続した PulseBridge と WeChat の通知例](images/pulsebridge.png)

*現在のソースからビルドした Windows 版で、テストデータを使って撮影した画面です。表示言語は簡体字中国語です。リリース版とは画面が異なる場合があります。*

## 使い始める

Bluetooth Low Energy（BLE）対応の **Windows 11 x64** PC と、ANCS 対応の iPhone を用意してください。現在は通知の閲覧のみ可能です。PC のポップアップを閉じても iPhone の通知は消えません。PC からの返信には対応していません。

### 1. 起動する

**[Windows x64 版をダウンロード](https://github.com/ArgentNova/PulseBridge/releases/latest/download/PulseBridge-Windows-x64.zip)** · [リリースノートとチェックサム](https://github.com/ArgentNova/PulseBridge/releases/latest)

通知領域から旧バージョンを終了し、ZIP を新しいフォルダーに展開して `PulseBridge.exe` を起動します。ペアリングと設定は引き継がれます。デジタル署名はありません。

**更新通知**：v0.4.0 から、起動時と 24 時間ごとに GitHub の正式版を確認します。新版があると通知領域にお知らせが届き、サイドバーに赤い点が付きます。「关于与更新」では手動での確認、自動確認の無効化、通知の 24 時間延期、特定バージョンのスキップができます。ダウンロードページはブラウザーで開きます。GitHub には IP アドレスが伝わりますが、通知内容やデバイス識別子は送信しません。v0.3.9 以前からは一度手動で更新してください。

ソースからビルドする場合は [Rust 安定版](https://rustup.rs/)（MSVC ツールチェーン）、Visual Studio の C++ ビルドツール、Windows SDK をインストールし、PowerShell で次のコマンドを実行します。

```powershell
git clone https://github.com/ArgentNova/PulseBridge.git
cd PulseBridge
cargo test --locked
.\build.ps1 release
.\dist\PulseBridge.exe
```

ソースを ZIP でダウンロードした場合は、展開先のプロジェクトフォルダーで `cargo test --locked` から始めます。ペアリング前に画面を試すには、通常のアプリを終了してから `.\dist\PulseBridge.exe --ui-test` を実行してください。

### 2. 初回のペアリング

1. 両方のデバイスで Bluetooth をオンにします。iPhone のロックを解除し、**設定 → Bluetooth** を開いたままにします。
2. 左側の丸い **＋**（配对新 iPhone、新しい iPhone をペアリング）をクリックし、Windows 側で iPhone を選びます。両方の画面のコードが一致することを確認して承認します。ペアリング済みなら **我的设备**（マイデバイス）から選べます。
3. iPhone で通知の共有を許可します。必要に応じて PC 名の横の **ⓘ** をタップし、**システム通知を共有** をオンにします。
4. **已连接** は Bluetooth が接続された状態です。**通知已就绪**（通知の受信準備完了）と表示されてから、iPhone に新しいメッセージを送ってみてください。

`F1` で[ペアリング手順](images/pairing.png)を表示できます。メインウィンドウを閉じてもアプリは通知領域に残ります。起動時には前回通知の受信準備が完了した iPhone を探し、接続が切れると自動で再接続を試みます。

### 3. 「我的设备」の使い方

接続中の iPhone は淡い色のカードで表示されます。左下の **»** をクリックすると、ナビゲーションに項目名が表示されます。画面を共有する前に、上部の **通知弹窗** をオフにできます。ウィンドウが狭い場合は **通知设置** から切り替えられます。

iPhone がメディア操作に対応している場合は、**iPhone 媒体** カードで曲の切り替え、再生・一時停止、電話の音量調整ができます。音声の出力先は変わりません。メディア操作が使えなくても通知は受信できます。

## アプリ別の設定

**我的设备** の **应用通知** カードで **管理** をクリックします。**通知设置 → 应用通知 → 管理** からも開けます。初期状態では主なアプリが 15 件登録されており、ほかのアプリから通知が届くと一覧に追加されます。

![同じ通知を全文、タイトルのみ、アプリ名のみで表示した例](images/privacy.png)

| 画面上の設定 | Windows に表示される内容 |
| --- | --- |
| 完整内容 | アプリ名、タイトル、iOS が共有した本文 |
| 仅标题 | アプリ名とタイトルのみ。本文は非表示 |
| 仅应用 | アプリ名と新着のお知らせ。タイトルと本文は非表示 |
| 屏蔽 | ポップアップを表示せず、受信件数にのみ加算 |

- **長いメッセージ**：「展开」で展開すると、スクロールして読めます。折りたたむまで自動で閉じません。通知にフォーカスがあるときは `Enter` またはスペースで展開・折りたたみ、`Esc` で閉じます。新しい通知が届くと、表示中の内容が入れ替わることがあります。
- **アイコン**：ANCS が伝えるアプリ識別子をもとに、内蔵アイコンや頭文字を表示します。自分で PNG または JPG を選ぶこともできます（最大 8 MB、長辺 4096 ピクセル）。
- **テーマ**：「外观设置」でブルー、グリーン、バイオレットから選べます。起動時に `--reduce-motion` を指定すると、その回だけアニメーションを無効にできます。

<details>
<summary>アプリ別の設定画面と 3 種類のテーマを見る</summary>

![WeChat だけを非表示にして、メッセージとメールを許可した例](images/apps.png)
![ブルー、グリーン、バイオレットのテーマ](images/themes.png)

</details>

## プライバシーと制限事項

通知は Bluetooth 経由で届き、メッセージの履歴は保存されません。前回のデバイス識別子、通知のオン・オフ、テーマ、変更したアプリ別の設定、カスタムアイコンのサムネイルは `%LOCALAPPDATA%\PulseBridge` に保存されます。同じ PC に接続する iPhone には共通のルールが適用されます。

**画面共有を始める前に「通知弹窗」をオフにしてください。** 通知がほかのウィンドウの手前に表示され、キーボードのフォーカスが移ることがあります。Windows をロックするとプレビューは消えます。ポップアップをオフにしても受信と件数の集計は続きます。

表示できる内容は iOS の設定によって異なります。要求する長さの上限は UTF-8 でタイトルが 192 バイト、本文が 1024 バイトです。展開しても非公開の内容は表示されません。「连接详情 → 运行监控与诊断」の処理時間は Windows がイベントを受け取った時点からの値で、iOS 側の配信や画面描画にかかる時間は含みません。

v0.5.0 から、iPhone の WeChat 通知でボタン以外の部分をクリックすると、Windows 版 WeChat を開けます。通知領域のアイコンを移動する必要はありません。メッセージの内容や連絡先は WeChat に渡しません。

既定で最長 7 日間、性能統計とイベントの分類を PC に保存します。「监控设置」で 24 時間または今回の起動中のみに変更したり、履歴の削除や監視の停止ができます。エクスポートした JSON レポートには通知の内容、送信元アプリ、端末 ID は含まれません。自動送信もありません。

## よくある質問

| 症状 | 確認すること |
| --- | --- |
| 接続済みのまま受信準備が完了しない | iPhone のロックを解除して通知共有の許可を確認し、デバイス一覧から再接続します。別の ANCS クライアントが動作中なら一時的に終了してみてください。 |
| 受信準備は完了したのに通知が出ない | 「通知设置 → 测试弹窗」で PC 側の表示を確認します。次に全体とアプリ別の設定、集中モード、全画面表示、iOS のプレビュー設定を確認し、**新しい通知**で試してください。 |
| 再ペアリング後に iPhone が見つからない | Windows が新しい識別子を割り当てた可能性があります。「我的设备」で選び直してください。 |

Bluetooth を診断するには、通知領域からアプリを終了して `.\dist\ancs-probe.exe doctor` を実行します。ほかのコマンドや遅延の測定方法は[詳細ガイド（簡体字中国語）](guide.zh-CN.md)をご覧ください。

## 開発への参加

不具合の報告や翻訳を歓迎します。報告には Windows と iOS のバージョン、Bluetooth アダプターの型番、最後に表示された接続状態、再現手順を添え、デバイス識別子や私的なメッセージは削除してください。コードの変更時は `cargo fmt --check`、`cargo clippy --locked`、`cargo test --locked` を実行してください。[UI テスト](../tools/ui_test.py)には Python、Pillow、テスト用の通知を使用します。

## ライセンス

PulseBridge のソースコードとツールには、[Cargo.toml](../Cargo.toml) に記載の [MIT ライセンス](../LICENSE-MIT)が適用されます。リポジトリに当初からある [Apache License 2.0](../LICENSE) も別途収録しています。
