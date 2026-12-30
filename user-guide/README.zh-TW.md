<p align="center"><img src="images/logo.png" width="92" alt="PulseBridge"></p>
<h1 align="center">PulseBridge</h1>
<p align="center"><strong>透過藍牙，在 Windows 桌面查看 iPhone 通知。</strong></p>
<p align="center">
  <a href="https://github.com/ArgentNova/PulseBridge/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/ArgentNova/PulseBridge?color=076bd9"></a>
  <img alt="Windows 11 x64" src="https://img.shields.io/badge/Windows_11-x64-076bd9">
  <img alt="低功耗藍牙" src="https://img.shields.io/badge/Bluetooth_LE-ANCS-00836c">
  <a href="../src"><img alt="Rust" src="https://img.shields.io/badge/Rust-native-353b47"></a>
</p>

<p align="center"><a href="../README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <strong>繁體中文</strong> · <a href="README.ja.md">日本語</a></p>

把手機放在一旁，也能在電腦螢幕右下角看到 iPhone 收到的訊息、微信和郵件。你可以讓行事曆顯示完整的提醒、讓通訊軟體只顯示標題，或關閉特定 App 在電腦上的通知視窗。手機上的提醒不受影響。

PulseBridge 常駐 Windows 系統匣，透過 Apple 的 [ANCS 通知服務](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html)直接連線至 iPhone。無須越獄、在手機安裝 App、註冊帳號或使用雲端服務。

**[快速開始](#快速開始)** · [管理個別應用程式](#管理個別應用程式) · [常見問題](#常見問題) · [下載原始碼](https://github.com/ArgentNova/PulseBridge/archive/refs/heads/main.zip) · [回報問題](https://github.com/ArgentNova/PulseBridge/issues)

![iPhone 已連線，桌面右下角顯示微信通知](images/pulsebridge.png)

*上圖使用目前原始碼建置的 Windows 版及模擬資料。介面為簡體中文，已發行版本的畫面可能略有不同。*

## 快速開始

請準備支援低功耗藍牙（BLE）的 **Windows 11 x64** 電腦，以及一支支援 ANCS 的 iPhone。目前為單向同步，關閉電腦上的通知視窗不會清除手機通知，也無法從電腦回覆。

### 1. 啟動程式

**[下載 Windows x64 免安裝版](https://github.com/ArgentNova/PulseBridge/releases/latest/download/PulseBridge-Windows-x64.zip)** · [版本說明與校驗值](https://github.com/ArgentNova/PulseBridge/releases/latest)

請先從系統匣結束舊版，將 ZIP 解壓縮至新資料夾，再執行 `PulseBridge.exe`。原有配對與設定會保留。程式尚未經過數位簽章。

**更新提醒**：從 v0.4.0 起，預設在啟動時及每 24 小時檢查 GitHub 正式版。有新版時，系統匣會發出提醒，側邊欄也會顯示紅點。在「关于与更新」可手動檢查、關閉自動檢查、延後一天提醒或略過此版本。下載頁面會在瀏覽器開啟。GitHub 能看到請求的 IP 位址，檢查時不會上傳通知或裝置識別碼。v0.3.9 及更早版本需先手動升級一次。

若要自行編譯，請安裝 [Rust 穩定版](https://rustup.rs/)（MSVC 工具鏈）、Visual Studio C++ 建置工具和 Windows SDK，然後在 PowerShell 執行：

```powershell
git clone https://github.com/ArgentNova/PulseBridge.git
cd PulseBridge
cargo test --locked
.\build.ps1 release
.\dist\PulseBridge.exe
```

若下載的是原始碼 ZIP，請在解壓縮後的專案資料夾從 `cargo test --locked` 開始。想先試用介面，可在關閉一般版程式後執行 `.\dist\PulseBridge.exe --ui-test`，無須配對即可查看模擬通知。

### 2. 首次配對

1. 開啟兩台裝置的藍牙，將 iPhone 解鎖並停留在 **設定 → 藍牙**。
2. 按左側的圓形 **＋**（配对新 iPhone），在 Windows 選取手機，確認兩端的配對碼相同。已配對的手機可直接在 **我的设备** 選取。
3. 在 iPhone 上允許分享通知。如有需要，點選電腦名稱旁的 **ⓘ**，開啟 **分享系統通知**。
4. 畫面上的 **已连接** 表示藍牙已連線。等手機名稱下方出現 **通知已就绪** 後，再傳一則新訊息到手機測試。

按 `F1` 可開啟[配對教學](images/pairing.png)。關閉主視窗後，程式會留在系統匣。下次啟動會尋找上次成功訂閱通知的 iPhone，連線中斷後也會自動嘗試重新連線。

### 3. 使用「我的设备」

淺色卡片標示目前連線的 iPhone。按左下角的 **»** 展開導覽列文字。分享螢幕前，可關閉上方的 **通知弹窗** 開關；視窗較窄時，可在 **通知设置** 中操作。

當 iPhone 提供媒體控制功能時，可在 **iPhone 媒体** 卡片切換曲目、播放或暫停，以及調整手機音量。音訊仍由手機原本的喇叭或耳機播放。即使無法控制媒體，仍可接收通知。

## 管理個別應用程式

在 **我的设备** 頁面的 **应用通知** 卡片按一下 **管理**，也可以從 **通知设置 → 应用通知 → 管理** 進入。清單預先列出 15 個常用 App，收到其他 App 的通知後會自動加入新來源。

![同一則微信通知依序顯示完整內容、僅標題及僅應用程式](images/privacy.png)

| 畫面選項 | Windows 上顯示的內容 |
| --- | --- |
| 完整内容 | App、標題和 iOS 允許分享的內文 |
| 仅标题 | App 和標題，隱藏內文 |
| 仅应用 | App 名稱與一般提示，隱藏標題和內文 |
| 屏蔽 | 不顯示通知視窗，接收次數仍會累計 |

- **長訊息**：按「展开」後可捲動閱讀，收合後恢復自動關閉倒數。通知視窗取得焦點時，可用 `Enter` 或空白鍵展開與收合，按 `Esc` 關閉。新通知可能取代正在閱讀的訊息。
- **App 圖示**：ANCS 提供 App 識別碼。程式使用本機圖示或首字母，也能自行選擇 PNG/JPG 圖片（最大 8 MB，最長邊 4096 像素）。
- **外觀**：在「外观设置」選擇海藍、青綠或紫羅蘭。啟動時加上 `--reduce-motion` 可暫時停用動畫。

<details>
<summary>查看 App 管理畫面與三種佈景主題</summary>

![關閉微信的電腦通知，保留訊息和郵件](images/apps.png)
![海藍、青綠、紫羅蘭三種主題](images/themes.png)

</details>

## 隱私與限制

通知透過本機藍牙傳輸，程式不保留訊息歷程。`%LOCALAPPDATA%\PulseBridge` 會儲存上次連線的裝置識別碼、通知開關、主題、已修改的 App 規則和自訂圖示縮圖。連到同一台電腦的 iPhone 共用這些規則。

**分享螢幕前請先關閉「通知弹窗」**。通知視窗會顯示在其他視窗上方，並嘗試取得鍵盤焦點。鎖定 Windows 時會立即隱藏預覽。停用通知視窗後，程式仍會接收通知並計數。

可見內容取決於 iOS。標題最多要求 192 個 UTF-8 位元組，內文最多 1024 個位元組。展開後仍無法查看已隱藏的內容。「连接详情 → 运行监控与诊断」顯示的時間從 Windows 收到事件開始計算，未包含 iOS 傳送與螢幕顯示的時間。

從 v0.5.0 起，按一下 iPhone 微信通知視窗中按鈕以外的區域，即可開啟電腦版微信，無須移動系統匣圖示。PulseBridge 不會將訊息內容或聯絡人傳給微信。

預設在本機保留最多 7 天的效能統計和分類事件。可在「监控设置」改為 24 小時或僅限本次執行，也可清除記錄或關閉監控。匯出的 JSON 報告不含通知內容、應用程式來源與裝置識別碼，不會自動上傳。

## 常見問題

| 狀況 | 建議做法 |
| --- | --- |
| 藍牙已連線，通知卻一直沒有就緒 | 解鎖手機並檢查分享系統通知的權限，再按裝置列的重新連線按鈕。若同時使用其他 ANCS 用戶端，可先將其關閉再試。 |
| 通知已就緒，卻沒有跳出視窗 | 先用「通知设置 → 测试弹窗」檢查電腦端顯示。再檢查全域與各 App 的開關、專注模式、全螢幕狀態和 iOS 預覽權限，並用一則**新通知**測試。 |
| 重新配對後找不到手機 | Windows 可能已變更裝置識別碼，請在「我的设备」重新選取手機。 |

執行藍牙診斷前，請先從系統匣結束程式，再執行 `.\dist\ancs-probe.exe doctor`。其他指令和延遲測量方式請參閱[完整指南（簡體中文）](guide.zh-CN.md)。

## 參與貢獻

歡迎回報問題、改善程式碼或協助翻譯。回報時請附上 Windows 與 iOS 版本、藍牙介面卡型號、最後的連線狀態和重現步驟，並移除裝置識別碼與私人訊息。提交前請執行 `cargo fmt --check`、`cargo clippy --locked` 和 `cargo test --locked`。[介面測試](../tools/ui_test.py)使用 Python、Pillow 和模擬通知。

## 授權條款

PulseBridge 原始碼與工具採用 [MIT 授權條款](../LICENSE-MIT)，與 [Cargo.toml](../Cargo.toml) 的宣告一致。儲存庫原有的 [Apache License 2.0](../LICENSE) 另行保留。
