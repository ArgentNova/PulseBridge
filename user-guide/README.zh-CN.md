<p align="center"><img src="images/logo.png" width="92" alt="PulseBridge"></p>
<h1 align="center">PulseBridge</h1>
<p align="center"><strong>通过蓝牙，在 Windows 桌面查看 iPhone 通知。</strong></p>
<p align="center">
  <a href="https://github.com/ArgentNova/PulseBridge/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/ArgentNova/PulseBridge?color=076bd9"></a>
  <img alt="Windows 11 x64" src="https://img.shields.io/badge/Windows_11-x64-076bd9">
  <img alt="低功耗蓝牙" src="https://img.shields.io/badge/Bluetooth_LE-ANCS-00836c">
  <a href="../src"><img alt="Rust" src="https://img.shields.io/badge/Rust-native-353b47"></a>
</p>

<p align="center"><a href="../README.md">English</a> · <strong>简体中文</strong> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a></p>

工作时把手机放在一旁，微信、短信、邮件等新通知会出现在电脑桌面右下角。你可以让日历显示完整日程，让聊天软件只显示标题，也可以单独屏蔽某个应用的电脑弹窗，iPhone 上的提醒照常保留。

PulseBridge 常驻 Windows 托盘，通过苹果的 [ANCS 通知服务](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html)与 iPhone 直接通信。无需越狱、安装手机端 App、注册账号或连接云服务器。

**[快速开始](#快速开始)** · [按应用管理](#按应用管理) · [常见问题](#常见问题) · [完整使用指南](guide.zh-CN.md) · [下载源码](https://github.com/ArgentNova/PulseBridge/archive/refs/heads/main.zip) · [反馈问题](https://github.com/ArgentNova/PulseBridge/issues)

![iPhone 连接就绪，桌面右下角收到微信通知](images/pulsebridge.png)

*截图来自当前源码构建的 Windows 版，使用模拟数据。已发布版本的界面可能略有不同。*

## 快速开始

准备一台支持低功耗蓝牙（BLE）的 **Windows 11 x64** 电脑，以及一部支持 ANCS 的 iPhone。当前为单向同步：关闭电脑弹窗不会清除手机通知，暂不支持在电脑上回复。

### 1. 启动程序

**[下载 Windows x64 便携版](https://github.com/ArgentNova/PulseBridge/releases/latest/download/PulseBridge-Windows-x64.zip)** · [版本说明与校验值](https://github.com/ArgentNova/PulseBridge/releases/latest)

从托盘退出旧版，将 ZIP 解压到新文件夹，双击 `PulseBridge.exe`，原有配对和设置会保留。程序尚未签名。

**更新提醒**：从 v0.4.0 起，默认在启动时及每 24 小时检查 GitHub 正式版。发现新版时会有托盘提醒和侧栏红点。在「关于与更新」可手动检查、关闭自动检查、稍后提醒（24 小时）或跳过此版本。点击「前往下载」会在浏览器打开发布页。GitHub 可看到请求的 IP 地址，检查时不会上传通知或设备标识。v0.3.9 及更早版本需先手动升级一次。

如需从源码构建，请先安装 [Rust stable](https://rustup.rs/)（MSVC 工具链）、Visual Studio C++ 生成工具和 Windows SDK，然后在 PowerShell 中运行：

```powershell
git clone https://github.com/ArgentNova/PulseBridge.git
cd PulseBridge
cargo test --locked
.\build.ps1 release
.\dist\PulseBridge.exe
```

下载源码 ZIP 的用户可在解压后的项目目录中从 `cargo test --locked` 开始。想先体验界面？退出正式程序后运行 `.\dist\PulseBridge.exe --ui-test`，即可用模拟通知试用，无需配对。

想了解连接原理或修改重连逻辑，请阅读[蓝牙连接技术实现与维护指南](../docs/capyflow/features/bluetooth/design.md)。其他模块见 [CapyFlow 技术文档索引](../docs/capyflow/README.md)。

### 2. 首次配对

1. 两端开启蓝牙，解锁 iPhone 并停留在 **设置 → 蓝牙**。
2. 点击左侧的圆形 **＋**（配对新 iPhone），在 Windows 里选择手机，核对两端配对码后确认。已经配对过的设备可在 **我的设备** 中直接选择。
3. 在 iPhone 上允许共享通知。如有需要，点蓝牙列表中电脑名称旁的 **ⓘ**，打开 **共享系统通知**。
4. **已连接** 表示蓝牙已接通。等手机名称下方显示 **通知已就绪**，再给手机发一条新消息测试。

按 `F1` 可打开[配对教程](images/pairing.png)。关闭主窗口后程序留在托盘中。下次启动会寻找上次成功订阅的 iPhone，断开后会自动尝试重连。

### 3. 使用「我的设备」

浅色卡片标出当前连接的 iPhone。点左下角的 **»** 展开导航文字。共享屏幕前，可关闭顶部的 **通知弹窗** 开关；窗口较窄时，可在 **通知设置** 中操作。

手机提供媒体控制时，可在 **iPhone 媒体** 卡片上切歌、播放或暂停，调节手机音量。声音仍从手机原来的扬声器或耳机输出。没有媒体控制时也能接收通知。

## 按应用管理

点击 **我的设备** 页中 **应用通知** 卡片右上角的 **管理**，也可从 **通知设置 → 应用通知 → 管理** 进入。列表预置 15 个常用应用，收到新来源的通知后会自动添加。

![同一条微信通知，依次显示完整内容、仅标题、仅应用](images/privacy.png)

| 选项 | 电脑上能看到什么 |
| --- | --- |
| 完整内容 | 应用、标题和 iOS 允许共享的正文 |
| 仅标题 | 应用和标题，隐藏正文 |
| 仅应用 | 应用名称和通用提示，隐藏标题与正文 |
| 屏蔽 | 不弹窗，接收计数仍会增加 |

- **长消息**：点「展开」后可滚动阅读，收起后恢复自动关闭计时。弹窗获得焦点时，`Enter` 或空格切换展开，`Esc` 关闭。新通知可能替换正在阅读的消息。
- **应用图标**：ANCS 提供应用标识。程序在本地绘制简化图标或首字母，也可以自选 PNG/JPG 图片（最大 8 MB，最长边 4096 像素）。
- **外观**：在「外观设置」切换海蓝、青绿或紫罗兰。启动参数 `--reduce-motion` 可临时关闭动画。

<details>
<summary>查看应用管理界面与三种主题</summary>

![屏蔽微信后，信息和邮件仍然允许弹窗](images/apps.png)
![海蓝、青绿、紫罗兰三种主题](images/themes.png)

</details>

## 隐私与限制

通知通过本地蓝牙传输，程序不保存消息历史。`%LOCALAPPDATA%\PulseBridge` 中保存上次连接的设备标识、弹窗开关、主题、修改过的应用规则和自选图标缩略图。同一台电脑上连接的各部 iPhone 共用应用规则。

**共享屏幕前请关闭「通知弹窗」**。弹窗会显示在其他窗口上方，并尝试获取键盘焦点。锁定 Windows 时，当前预览会立即隐藏。关闭弹窗后，程序仍会接收通知并计数。

可见内容由 iOS 决定。标题最多请求 192 个 UTF-8 字节，正文最多 1024 个字节，展开也无法显示已隐藏的内容。「连接详情 → 运行监控与诊断」中的耗时从 Windows 收到通知事件开始计算，不含 iOS 派发和屏幕显示时间。

从 v0.5.0 起，单击 iPhone 微信弹窗的按钮外区域即可打开电脑版微信，无需移动托盘图标。PulseBridge 不向微信传递消息内容或联系人。

本地监控默认保留最多 7 天的性能统计和分类事件，可在「监控设置」改为 24 小时、仅本次运行、清空或关闭。导出的 JSON 报告不含通知内容、应用来源和设备标识，不会自动上传。详见[使用指南](guide.zh-CN.md)。

## 常见问题

| 现象 | 建议操作 |
| --- | --- |
| 显示已连接，但通知一直未就绪 | 解锁手机，检查共享系统通知权限，点设备行的重连按钮。若同时使用其他 ANCS 客户端，可临时退出后重试。 |
| 已就绪，仍没有弹窗 | 先用「通知设置 → 测试弹窗」单独检查电脑显示。再检查全局与应用开关、专注模式、全屏状态和 iOS 预览权限，用一条**新通知**测试。 |
| 重新配对后找不到原来的手机 | Windows 可能分配了新的设备标识，请在「我的设备」中重新选择。 |

运行蓝牙诊断前，先从托盘退出 PulseBridge，再执行 `.\dist\ancs-probe.exe doctor`。更多命令与延迟测量方法见[完整使用指南](guide.zh-CN.md)。

## 参与贡献

欢迎提交问题、改进代码或补充翻译。反馈时请附上 Windows 和 iOS 版本、蓝牙适配器型号、最后显示的连接状态及复现步骤，隐去设备标识和私人消息。提交代码前请运行 `cargo fmt --check`、`cargo clippy --locked` 和 `cargo test --locked`。[界面测试](../tools/ui_test.py)使用 Python、Pillow 和模拟通知。

## 许可证

PulseBridge 源码与工具采用 [MIT 许可证](../LICENSE-MIT)，与 [Cargo.toml](../Cargo.toml) 中的声明一致。仓库原有的 [Apache License 2.0](../LICENSE) 单独保留。
