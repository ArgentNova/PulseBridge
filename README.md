<p align="center"><img src="user-guide/images/logo.png" width="92" alt="PulseBridge"></p>
<h1 align="center">PulseBridge</h1>
<p align="center"><strong>Read iPhone notifications on Windows over Bluetooth.</strong></p>
<p align="center">
  <a href="https://github.com/ArgentNova/PulseBridge/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/ArgentNova/PulseBridge?color=076bd9"></a>
  <img alt="Windows 11 x64" src="https://img.shields.io/badge/Windows_11-x64-076bd9">
  <img alt="Bluetooth Low Energy" src="https://img.shields.io/badge/Bluetooth_LE-ANCS-00836c">
  <a href="src"><img alt="Rust" src="https://img.shields.io/badge/Rust-native-353b47"></a>
</p>

<p align="center"><strong>English</strong> · <a href="user-guide/README.zh-CN.md">简体中文</a> · <a href="user-guide/README.zh-TW.md">繁體中文</a> · <a href="user-guide/README.ja.md">日本語</a></p>

PulseBridge brings Messages, WeChat, Mail and other iPhone alerts to the corner of your desktop. Keep the full text of a calendar reminder, show just the sender of a message, or silence a noisy app on your PC. Your iPhone settings stay as they are.

It runs in the Windows tray and connects directly to your iPhone through [Apple Notification Center Service (ANCS)](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html). No jailbreak, companion app, account or cloud relay is required.

**[Get started](#get-started)** · [Per-app controls](#per-app-controls) · [Troubleshooting](#troubleshooting) · [Download source](https://github.com/ArgentNova/PulseBridge/archive/refs/heads/main.zip) · [Report an issue](https://github.com/ArgentNova/PulseBridge/issues)

![PulseBridge connected to an iPhone with a sample WeChat notification](user-guide/images/pulsebridge.png)

*Windows screenshots from the current source build with simulated data. The desktop UI is in Simplified Chinese. The latest release may look different.*

## Get started

You need **Windows 11 x64**, a Bluetooth Low Energy adapter and a nearby iPhone that supports ANCS. PulseBridge is read-only: you can dismiss the PC popup without clearing the notification on your phone. Replies are not supported.

### 1. Run PulseBridge

**[Download for Windows x64](https://github.com/ArgentNova/PulseBridge/releases/latest/download/PulseBridge-Windows-x64.zip)** · [Release notes and checksum](https://github.com/ArgentNova/PulseBridge/releases/latest)

Exit any older version from the tray, extract the portable ZIP to a new folder and run `PulseBridge.exe`. Your pairing and settings carry over. The build is unsigned.

**Updates:** Starting in v0.4.0, PulseBridge checks GitHub at launch and every 24 hours. Open **关于与更新** (About & updates) to check manually, turn off automatic checks, snooze for a day or skip a version. A tray alert and a red dot indicate a new release. Downloads open in your browser. GitHub receives your IP address; checks send no messages or device IDs. Users of v0.3.9 and earlier must upgrade manually once.

To build from this repository, install [stable Rust](https://rustup.rs/) with the MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. In PowerShell:

```powershell
git clone https://github.com/ArgentNova/PulseBridge.git
cd PulseBridge
cargo test --locked
.\build.ps1 release
.\dist\PulseBridge.exe
```

If you downloaded the source ZIP, open the extracted project folder and start with `cargo test --locked`. For a local UI demo without pairing, run `.\dist\PulseBridge.exe --ui-test` with the regular app closed.

### 2. Pair once

1. Turn on Bluetooth on both devices. Unlock your iPhone and open **Settings → Bluetooth**.
2. Click the round **＋** on the left (配对新 iPhone, Pair new iPhone). Select your phone in Windows and confirm that the codes match. Already paired? Select the phone under **我的设备** (My devices) if prompted.
3. On the iPhone, tap **ⓘ** beside the PC and enable **Share System Notifications** if available. Allow the notification-sharing prompt.
4. Wait for **通知已就绪** (Notifications ready), then send a new message to the phone. **已连接** (Connected) means the Bluetooth link is up; subscription can take a little longer.

Press `F1` for the [pairing guide](user-guide/images/pairing.png). Closing the main window leaves PulseBridge in the tray. On startup it looks for the last successfully subscribed iPhone and retries after disconnection.

### 3. Use the dashboard

Open **我的设备** (My devices). The tinted card identifies the connected iPhone. Use **»** at the bottom left to show navigation labels. The **通知弹窗** switch at the top silences desktop popups. In narrow windows, use **通知设置** (Notification settings) instead.

When the iPhone offers media controls, the media card lets you skip tracks, play or pause and adjust the phone’s volume. Audio stays on the iPhone’s selected output. Notifications still work when media controls are unavailable.

## Per-app controls

In the **应用通知** (App notifications) card, select **管理** (Manage). You can also go to **通知设置 → 应用通知 → 管理**. The list starts with 15 common apps and learns new sources as notifications arrive.

![The same example as a full preview, title only and app only](user-guide/images/privacy.png)

| Setting | What appears on Windows |
| --- | --- |
| 完整内容 · Full | App, title and body, as shared by iOS |
| 仅标题 · Title only | App and title; the body stays hidden |
| 仅应用 · App only | App name with a generic alert |
| 屏蔽 · Block | No popup; the received count still increases |

- **Long messages:** click **展开** to expand and scroll. The timer pauses until you collapse the popup. With the popup focused, `Enter` or `Space` toggles expansion and `Esc` closes it. A new alert can replace the current preview.
- **WeChat:** click anywhere outside the buttons on a real iPhone WeChat popup to bring WeChat for Windows to the foreground or start the installed client. PulseBridge passes no message or contact details. Choose the conversation and reply in WeChat. Test popups keep their usual behavior.
- **Icons:** ANCS supplies an app identifier. PulseBridge uses a local icon or initial, or you can choose a PNG/JPG (up to 8 MB, longest side 4096 px).
- **Appearance:** choose Ocean, Jade or Violet under **外观设置**. Use `--reduce-motion` to skip animations for one session.

<details>
<summary>See app controls and all three themes</summary>

![WeChat muted while other apps remain enabled](user-guide/images/apps.png)
![Ocean, Jade and Violet themes](user-guide/images/themes.png)

</details>

## Privacy and limits

Notifications travel over the local Bluetooth link. PulseBridge keeps no message history. It saves the last device ID, popup preference, theme, modified app rules and custom icon thumbnails in `%LOCALAPPDATA%\PulseBridge`. Rules apply across iPhones on this PC.

**Before sharing your screen**, turn off **通知弹窗**. Popups can appear above other windows and request keyboard focus. Locking Windows hides the current preview. Muting popups still allows receipt and counting.

iOS decides what it shares. PulseBridge requests up to 192 UTF-8 bytes for the title and 1024 for the body. Expanding cannot reveal hidden content. The time in **连接详情 → 运行监控与诊断** measures processing after Windows receives the event, excluding iOS delivery and screen rendering.

Starting in v0.5.0, PulseBridge keeps local performance statistics and categorized events for up to seven days by default. **监控设置** lets you choose 24 hours or session only, clear records or disable monitoring. Use **导出近 7 日日志报告** to save the available data as a JSON file. Review it before sharing. Reports exclude message content, app sources and device identifiers. Nothing is automatically uploaded for diagnostics.

## Troubleshooting

| Symptom | Try this |
| --- | --- |
| Connected, but never ready | Unlock the phone, check notification sharing, then reconnect from the device row. If another ANCS client is running, try closing it temporarily. |
| Ready, but no popup | Try **通知设置 → 测试弹窗**. This tests local display only. Check the global and per-app switches, Focus, full-screen mode and iOS preview permissions, then test with a **new** notification. |
| Phone missing after pairing again | Select it again under **我的设备**. Windows may have assigned a new device ID. |

For Bluetooth diagnostics, exit PulseBridge from the tray before running `.\dist\ancs-probe.exe doctor`. See the [full Chinese guide](user-guide/guide.zh-CN.md) for probe commands, troubleshooting and latency measurement.

## Contributing

Bug reports and translations are welcome. Include Windows and iOS versions, adapter model, the last connection status and steps to reproduce. Remove device identifiers and private messages. For code changes, run `cargo fmt --check`, `cargo clippy --locked` and `cargo test --locked`. The [UI tests](tools/ui_test.py) use Python, Pillow and simulated notifications.

## License

PulseBridge source and tools use the [MIT license](LICENSE-MIT), as declared in [Cargo.toml](Cargo.toml). The repository's original [Apache License 2.0](LICENSE) is preserved separately.
