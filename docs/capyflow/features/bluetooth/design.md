---
feature: bluetooth
depends_on:
  - ancs
decisions:
  - ADR-20261228-YUA9ZM
---
# Design: bluetooth

连接线程管理设备选择、持续订阅、重试和会话恢复。

## PulseBridge 蓝牙连接技术实现与维护指南

**首版依据：** [提交 `829919a`](https://github.com/ArgentNova/PulseBridge/tree/829919adedcd0b4479329de0b8667704abf7e3a1) · Windows 11 x64 · Rust 2021。迁移基线见[功能需求](requirements.md)。源码链接相对当前仓库，行号变动后可按函数名查找。

这份文档回答三个问题：电脑怎样找到正确的 iPhone？蓝牙接通后怎样接收一条通知？手机离开再回来时，哪些工作由 Windows 完成，哪些要由我们自己做？

> **版本边界**：`v0.4.0` 每轮先枚举候选手机。`v0.5.0` 优先按已知设备 ID 打开手机，并把辅助广播提前到 ANCS 服务发现之前。长时间离开后已有一次实测仍需手动重启 Windows 蓝牙。本文记录现有实现和验证方法，不把这次恢复算作无人干预重连成功。

### 阅读路线

| 你想做什么 | 从这里开始 |
|---|---|
| 第一次接触蓝牙开发 | [1. 理解连接](#basics) → [2. 找到入口](#architecture) → [3. 选择手机](#selection) |
| 读懂蓝牙接口 | [4. 持有设备与会话](#attachment) → [5. 配对与广播](#advertising) → [6. 订阅通知](#subscription) |
| 跟一条消息走完代码 | [7. 从字节到弹窗](#notification) |
| 修改重连逻辑 | [8. 断线与重试](#recovery) → [9. 时间与资源](#lifetime) |
| 排查现场问题 | [10. 日志与案例](#diagnosis) → [11. 分层测试](#testing) |
| 动手维护 | [12. 修改指南](#maintenance) → [13. 官方资料](#references) |

<a id="basics"></a>

### 1. 先弄清楚“连上了”是哪一步

假设你昨天已经配对，今天启动 PulseBridge，手机名称下方出现“正在启用通知…”。这时 Windows 可能已经能和手机通信，但程序还没订阅苹果的通知服务。**判断通知同步是否可用，要看最后完成了哪一步。**

| 层次 | 直观理解 | 代码或可观察证据 | 还缺什么 |
|---|---|---|---|
| 配对 | 双方认识并保存了配对关系 | `DeviceInformation().Pairing().IsPaired()` | 手机可能根本不在附近 |
| BLE 连接 | 低功耗蓝牙无线链路已接通 | `BluetoothLEDevice.ConnectionStatus()` 返回 `Connected` | 通知服务可能尚不可用 |
| GATT 会话 | Windows 已能通过会话访问设备上的服务 | `GattSession.SessionStatus()` 返回 `Active` | 可能尚未发现或获准访问 ANCS |
| ANCS 服务 | 找到了苹果通知服务并打开了它 | 查询固定 UUID，成功取得 `GattDeviceService` | 还需找到特征、写入订阅配置 |
| 通知就绪 | 两个通知通道都完成了订阅 | `Update::Ready`，日志 `ready DS+NS` | 还没证明一条新消息能到达桌面 |
| 实际送达 | 新通知被解析，满足显示条件时弹窗 | 接收计数增加，桌面显示正确的测试内容 | 还应分别验证再次断线、唤醒等场景 |

这些是观察问题的层次。Windows 的事件有先后差异，实际代码可能在 BLE 仍处于连接过程中就请求访问 GATT 服务。经典蓝牙已连接、系统列表里显示了设备，均不足以证明 ANCS 已就绪。

#### 四个常用术语

- **BLE（Bluetooth Low Energy）**：低功耗蓝牙。Windows 和 iPhone 负责无线通信、链路管理和配对安全，应用通过系统 API 提出请求、接收事件。
- **GATT（Generic Attribute Profile）**：组织和访问蓝牙数据的规则。一个设备可以提供多个**服务**；每个服务包含若干**特征**，特征可支持读、写或订阅。**描述符**保存特征的附加配置。
- **ANCS（Apple Notification Center Service）**：iOS 提供的通知服务。iPhone 提供通知，PulseBridge 消费通知。无需越狱、手机伴侣 App、通知中转服务器或 Phone Link 内部组件。更新检查是独立的 HTTPS 请求。
- **UUID**：标识服务或特征类型的固定编号。所有支持 ANCS 的手机使用同一套编号。要区分两台手机，用 Windows 设备 ID；要区分同一会话中的两条通知，用通知 UID。

容易混淆的还有两组角色：**谁发起无线连接**属于 BLE 连接角色，**谁提供服务、谁访问服务**属于 GATT 角色。就 ANCS 而言，iPhone 是 GATT 服务端，电脑是客户端。电脑也会为辅助连接临时提供一个本地 GATT 服务。两者可以同时存在。

<a id="architecture"></a>

### 2. 从程序入口找到负责连接的代码

先打开 [`main.rs` 的 `main`](../../../../src/main.rs#L1053-L1135)，搜索 `connection::supervise`。正常启动时，主线程创建一个有界消息通道，把连接工作交给后台线程，自己继续处理窗口消息。`ThreadExit` 在连接线程结束时通知本地监控。

```rust
let (tx, rx) = mpsc::sync_channel(512);
// 中间省略窗口和应用状态初始化
thread::spawn(move || {
    let _guard = diagnostics::ThreadExit(hwnd);
    connection::supervise(hwnd, control, tx)
});
```

`tx` 用来发送，`rx` 用来接收。`move` 把闭包需要的值交给新线程。慢速蓝牙调用在后台等待，主窗口仍能响应操作。

```mermaid
flowchart LR
    UI["主线程 App / Win32"] -->|"Control：操作与批次号"| S["连接线程 supervise"]
    S -->|"按 ID 打开、发现、订阅"| W["Windows WinRT 蓝牙 API"]
    W <-->|"BLE"| I["iPhone / ANCS"]
    W -->|"ValueChanged 等回调"| Q["Raw 队列"]
    Q --> R["连接线程 run_link / Engine"]
    R -->|"Update"| S
    S -->|"Message 队列 + PostMessageW"| UI
    S -->|"按需启动"| P["设备列表刷新线程"]
    P -->|"仅更新候选列表"| UI
```

图中 `supervise` 和 `run_link` 运行在同一条连接线程上。`supervise` 调用 `listen` 后，会一直停留在这次调用中，直到出错、取消或结束。正常监听期间不会为每条消息重新找手机。

#### 2.1 源码地图

| 文件 | 先读哪些符号 | 负责的决定 |
|---|---|---|
| [`src/main.rs`](../../../../src/main.rs#L286-L411) | `App::restart`、`App::messages`、`Status` | 用户要做什么，界面显示什么 |
| [`src/view/dashboard.rs`](../../../../src/view/dashboard.rs#L733-L794) | `dashboard_action` | 手机行、配对与重连按钮怎样分发命令 |
| [`src/connection.rs`](../../../../src/connection.rs#L217-L510) | `supervise`、`Control`、`Recovery`、`Assist` | 连谁、什么时候重试、何时重建、何时记录成功 |
| [`src/ble.rs`](../../../../src/ble.rs#L547-L724) | `phones`、`Pairing`、`Attachment`、`Link`、`run_link` | 调用 Windows API、广播、发现、订阅和接收回调 |
| [`src/ancs.rs`](../../../../src/ancs.rs#L1-L161) | `request`、`Engine`、`Preview` | 按字节解释苹果协议，生成可显示的摘要 |
| [`src/probe.rs`](../../../../src/probe.rs#L17-L135) | `run` | 独立检查适配器、服务、订阅、计时或离线解析 |

依赖见 [`Cargo.toml`](../../../../Cargo.toml)：`windows` 访问 WinRT 蓝牙对象，`windows-future` 提供异步操作类型，`windows-sys` 用于原生窗口和消息。连接线程通过 [`ble::init`](../../../../src/ble.rs#L46-L51) 初始化 WinRT；新建的设备列表线程也要独立初始化。

#### 2.2 谁可以改变当前任务？

[`Control`](../../../../src/connection.rs#L37-L63) 保存最新请求和 `generation`（任务批次号）。

| 入口 | 请求 | 效果 |
|---|---|---|
| 正常启动、菜单“重新连接”、[休眠唤醒](../../../../src/main.rs#L816-L822) | `Auto` | 使用当前优先设备；初始值来自本地记录 |
| 手机行或托盘选择具体手机 | `Choose(id)` | 立即改用指定 ID，成功订阅后再持久化 |
| “配对新 iPhone” | `Pair` | 记录旧列表，打开配对向导，观察新增手机 |
| 托盘退出 | `Quit` | 请求后台结束并退出窗口消息循环。关闭主窗口通常只隐藏到托盘 |

`Control::change` 在互斥锁保护下替换请求，同时递增批次号。后台通过 `snapshot()` 取得一致的请求和批次号。之后反复检查：

```rust
let stopped = || control.current() != generation;
```

例如，正在连 A 时选择 B，旧任务检查到批次号变化就退出。旧回调即使晚到，界面也会在 [`App::messages`](../../../../src/main.rs#L314-L320) 中跳过旧批次。`PostMessageW(DATA)` 负责唤醒窗口，真正的数据在 Rust 通道里。

**边界**：普通自动重试沿用同一个批次号。它能隔离 A、B 两次用户选择，但不能区分同一批次内第 3 次和第 4 次重建。所以旧事件处理器仍要及时注销。

<a id="selection"></a>

### 3. 电脑怎样选中正确的手机

#### 3.1 先区分三个变量

[`supervise` 的启动部分](../../../../src/connection.rs#L229-L260)先读取 `%LOCALAPPDATA%\PulseBridge\last-device.txt`。里面只有最近订阅成功的 Windows 设备标识。手机显示名称可能变化，不能用作身份依据。

| 变量 | 作用范围 | 例子：上次成功连 A，这次手选 B |
|---|---|---|
| `remembered` | 进程内记录的上次成功设备 | B 就绪前仍为 A |
| `preferred` | 本次进程后续请求优先使用的 ID | 用户选 B 后立即变成 B |
| `target` | 当前批次正在尝试的 ID | 当前连 B，失败后仍重试 B |

保留这三个值能避免临时试连失败覆盖上一次成功记录。`Ready` 后才调用 [`store`](../../../../src/connection.rs#L17-L35)，先写临时文件，再改名。若写入失败，界面收到 `SaveFailed`，当前实现仍会更新进程中的 `remembered`。排查“这次能用、重启找错手机”时要检查保存是否成功。

#### 3.2 已知设备直接打开，未知设备才先枚举

[`needs_discovery`](../../../../src/connection.rs#L79-L87) 是本版减少重复枚举的关键：

```rust
fn needs_discovery(pairing: bool, target: Option<&str>) -> bool {
    pairing || target.is_none()
}
```

`Option` 表示“有值或没有值”。`Some(id)` 表示目标已知，`None` 表示还不知道连谁。这里的 `||` 表示两个条件满足任意一个即可。

```mermaid
flowchart TD
    A["新批次或上一轮重试结束"] --> B{"电脑蓝牙已开？"}
    B -->|否| C["释放会话和广播，等约 2 秒再检查"]
    C --> A
    B -->|是| D{"正在配对或目标未知？"}
    D -->|是| E["枚举已配对 BLE 手机和已登记 ANCS 服务"]
    E --> F{"能唯一确定目标？"}
    F -->|否| G["等待用户选择或配对进展"]
    G --> A
    F -->|是| H["确定目标 ID"]
    D -->|否| H
    H --> J["复用有效 Attachment 或直接按 ID 打开"]
    J -->|打开失败| K["按需后台刷新列表，继续重试原 ID"]
    K --> A
    J -->|成功| L["必要时辅助广播，发现并订阅 ANCS"]
    L -->|就绪| M["记住设备，持续监听"]
    L -->|失败| N["按策略等待"]
    M -->|断线或无法确认 ANCS 仍匹配| N
    M -->|服务变化且 ANCS 句柄匹配| P[刷新 AMS 媒体订阅]
    P --> M
    N --> A
```

[`ble::phones`](../../../../src/ble.rs#L80-L170) 做两次不同的查询：

1. 用 `GetDeviceSelectorFromPairingState(true)` 和 `FindAllAsyncAqsFilter` 获取 Windows 已配对的 BLE 设备。逐个打开对象，保留外观类别为手机或名称含 `iphone` 的候选。入选时若名称为空，填入 `iPhone`。
2. 按 ANCS 服务 UUID 查询 Windows 已登记的服务，补充类别和名称都不明显、但已配对的手机。按设备 ID 去重和排序。这里允许空名称进入列表；[绘制设备列表](../../../../src/view/dashboard.rs#L287-L293)和[打开连接](../../../../src/ble.rs#L558-L581)时各自把空名称显示或记作 `iPhone`。同名设备仍由 ID 区分。

这里查的是系统记录。列表里存在某台手机，无法说明它现在就在附近。`FromIdAsync` 取得的也只是设备对象，后续 GATT 访问和连接维护请求才可能促使系统接通链路。

[`choose` 和 `newly_paired`](../../../../src/connection.rs#L65-L78) 的安全规则：有目标时只匹配该 ID，比较时忽略 ASCII 大小写；没有目标且恰好一台候选时才自动选；多台时由用户选择。配对时按新增 ID 判断，不能只比较列表长度。重新配对导致 ID 变化时，应让用户重新选择，避免接收别人的通知。

#### 3.3 为什么日志里还有 `picker background`？

设备列表仍要显示其他手机。已知 ID 路径在首次就绪或打开、发现失败后可启动一次[后台刷新](../../../../src/connection.rs#L186-L215)。如果刚做过前台枚举，会沿用它的结果。后台只发 `Message::Devices`，无权替换目标或订阅通知。

同一批次中，若已刷新且仍持有设备对象，普通失败不会反复刷新。若对象打不开，距上次扫描至少 60 秒后可再刷新。刷新线程检查批次号，并设约 45 秒的取消条件。**即使直接打开失败，也不会自动换一台手机。**

<a id="attachment"></a>

### 4. `Attachment`：让 Windows 持续管理目标手机

跟读 [`Attachment::open_observed`](../../../../src/ble.rs#L547-L652)。先把它理解成一份由连接线程持有、可跨多次订阅尝试复用的设备引用。

| 顺序 | Windows API | 为什么这样做 |
|---|---|---|
| 1 | `BluetoothLEDevice::FromIdAsync` | 按目标 ID 取得对象，避免先遍历所有设备 |
| 2 | `DeviceId()`、`IsPaired()`、`Name()` | 核对返回的 ID 和配对关系，名称只用于显示，空值回退为 `iPhone` |
| 3 | `ConnectionStatusChanged`，随后读取 `ConnectionStatus()` | 先注册再查询，减少恰好在初始化期间漏掉状态变化的机会 |
| 4 | `GattSession::FromDeviceIdAsync` | 尝试获得可跨重试保留的 GATT 会话；获取失败时仍允许后续发现服务 |
| 5 | `CanMaintainConnection`、`SetMaintainConnection(true)` | 支持时，请 Windows 在设备可用时尝试保持或恢复连接 |
| 6 | `SessionStatusChanged` | 会话变为 `Active` 时也向界面报告连接信号 |

**监听和维护是两件事。** `ConnectionStatusChanged` 让程序知道连接有变化。`SetMaintainConnection(true)` 表达程序仍想使用设备的意愿，调用返回时未必已经连接。它不能保证恢复时间，也不会替程序重新订阅 DS 和 NS。

读代码时还要区分三个容易看错的判断：

| 函数 | 真实含义 | 用途 |
|---|---|---|
| `matches_id(id)` | ID 相符，而且设备和可选会话的状态属性仍能读取 | 判断引用能否复用。`Ok(Disconnected).is_ok()` 仍为真 |
| `ble_connected()` | 设备状态明确为 `Connected` | 是否需要辅助广播、退避时是否提前醒来、日志 `ble=` 的主要依据 |
| `connected()` | BLE 已连接 **或** 保留的会话为 `Active` | 给界面尽早提供“已连接”信号 |

每轮还会复核配对。若引用失效、配对检查失败或达到重建条件，就释放旧 `Attachment`，再按目标 ID 打开。应用释放引用不会重启 Windows 蓝牙适配器。

<a id="advertising"></a>

### 5. 首次配对和离线辅助广播

#### 5.1 用户主动配对

点击“配对新 iPhone”后，[连接线程](../../../../src/connection.rs#L278-L326)记录当前候选列表，发送 `Wizard` 消息，并尝试 `Pairing::begin_until(true, stopped)`。[主窗口](../../../../src/main.rs#L703-L727)确认批次仍有效后，打开 Windows 的 `DevicePairingWizard.exe`，启动失败时回退到系统蓝牙设置。

两端由用户核对并确认配对码，iPhone 还需允许“共享系统通知”。首次成功查询列表并尝试启动配对广播后开始计时。每次查询成功，先判断是否恰好新增一台候选；若有就连接它。否则，未满 120 秒时等待约 1 秒再查，达到时限后结束配对模式，按现有目标和普通选择规则继续。辅助广播失败不会阻止用户使用系统向导。

**为什么配对广播可能超过 120 秒？** [查询列表](../../../../src/connection.rs#L278-L306)时，`ble::phones(stopped)?` 一旦出错就提前返回，跳过本轮的超时判断和 `host = None`。若配对广播已经启动、蓝牙保持开启且后续查询持续失败，程序可能持有广播对象超过 120 秒。这个时间只在查询成功时检查。以上依据源码推断，未实测持续广播时长；与已配对手机的离线辅助广播分开看。

#### 5.2 为什么电脑既访问服务又发送广播？

[`Pairing::begin_until`](../../../../src/ble.rs#L214-L381) 同时管理两个 Windows 对象。虽然结构体名叫 `Pairing`，已配对手机的恢复也会复用它。

| 对象 | 发出的信息或提供的能力 | 日志字段 |
|---|---|---|
| `GattServiceProvider` | 本地辅助服务，设置为可连接；其特征要求加密读取，只返回版本字节 `[1]` | `GATT=` 是**电脑本地服务的广播状态** |
| `BluetoothLEAdvertisementPublisher` | 发送 Service Solicitation（服务请求广播），数据类型 `0x15`，内容为 ANCS 的 128 位 UUID 小端字节 | `solicitation=` 是**服务请求广播的发布状态** |

可以把第二项理解为电脑向附近声明“我希望使用 ANCS”。广播数据没有通知正文，也没有指定某个手机 ID。程序后续只按选定设备建立通知会话。广播启动成功不能证明手机收到了广播。

#### 5.3 已配对手机离线时的时序

`v0.4.0` 在打开 ANCS 服务后才尝试广播。若服务发现直接失败，执行不到那一步。`v0.5.0` 把它移到 [`active.listen` 之前](../../../../src/connection.rs#L372-L409)：

1. 已打开并验证目标设备，BLE 仍未接通，且当前批次满足冷却条件，尝试 `Pairing::begin_until(false, ...)`。`false` 传给本地服务的 `SetIsDiscoverable`，此时不打开配对向导。它不代表停止发送服务请求广播。
2. 本地服务请求可连接广播，约 300 ms 后启动服务请求广播。随后最多检查两轮，每轮先等约 500 ms；遇到特定中止、停止或未启动状态时尝试重启相应对象。整个辅助启动有约 4 秒的取消条件，连接已恢复时也会取消。
3. [`Assist`](../../../../src/connection.rs#L139-L156) 在多次快速失败之间保留广播对象。即使某次服务发现只持续几毫秒，广播仍有机会继续工作。自尝试开始约 20 秒后、检测到 BLE 已连接、任务取消或对象重建时释放。检查由代码执行点触发，时间不是硬实时保证。
4. 同一恢复周期内两次启动尝试至少相隔 25 秒，失败的启动也消耗冷却时间。`Ready` 或新批次重置恢复状态。广播不可用时照常尝试系统连接。

`Pairing::active()` 要求本地服务广播为 `Started` 或 `StartedWithoutAllAdvertisementData`，且服务请求广播为 `Started`。`begin_until` 返回对象只说明初始化流程走完，仍要看两个状态。`Drop` 会注销回调、停止两个广播。

<a id="subscription"></a>

### 6. 从 BLE 接通到“通知已就绪”

#### 6.1 四个 UUID 怎样分工

定义在 [`src/ancs.rs`](../../../../src/ancs.rs#L3-L6)，可直接对照苹果规范。**订阅**的含义是请 iPhone 在特征值变化时主动推送数据。

| 名称 | UUID | 数据方向与用途 |
|---|---|---|
| ANCS Service | `7905F431-B5CE-4E99-A40F-4B1E122D00D0` | 查找服务的入口 |
| NS · Notification Source | `9FBF120D-6301-42D9-8C58-25E699A21DBD` | iPhone → 电脑：新增、修改、移除事件及 UID |
| CP · Control Point | `69D1D8F3-45E1-49A8-9821-9BBDFDAAD9D9` | 电脑 → iPhone：按 UID 请求指定属性 |
| DS · Data Source | `22EAC6E9-24D6-4BB5-BE44-B36ACE7C7BFB` | iPhone → 电脑：返回应用标识、标题和正文分片 |

#### 6.2 服务发现、打开、特征查找、订阅

1. [`Attachment::listen`](../../../../src/ble.rs#L653-L709) 再次检查配对，按服务 UUID 调用 `GetGattServicesForUuidWithCacheModeAsync`。先检查通信状态，再检查服务数量。`AccessDenied`、`Unreachable` 和其他无结果情况分别处理。
2. 对第一个匹配服务调用 `OpenAsync(SharedReadAndWrite)`。`Success` 和 `AlreadyOpened` 可以继续。`SharingViolation` 表示共享冲突，`AccessDenied` 表示拒绝访问。`Link::from_service` 取得服务对应的会话，支持时请求维持连接。
3. [`run_link`](../../../../src/ble.rs#L725-L838) 在要求刷新且设备仍离线时可再查询一次服务。随后读取特征集合，逐个按 UUID 找到 NS、DS、CP，缺少任何一个都会失败。先安装断线和服务变化回调，再订阅数据。
4. [`Link::register`](../../../../src/ble.rs#L461-L520) 先注册本地 `ValueChanged` 处理器，再向远端写入 **CCCD**（客户端特征配置描述符）值 `Notify`。前者负责接收回调，后者请求手机开启推送。检查写入结果后该通道才算订阅成功。

关键代码如下，省略了中间的界面提示：

```rust
link.register(&ds, false, tx.clone(), overflow.clone(), &stop)?;
link.register(&ns, true, tx, overflow.clone(), &stop)?;
if link.session.SessionStatus()? != GattSessionStatus::Active
    && link.dev.ConnectionStatus()? != BluetoothConnectionStatus::Connected
{
    return Err("订阅返回时低功耗蓝牙已断开".into());
}
emit(Update::Ready(link.describe()));
```

这里的 `?` 表示遇错就把错误交还调用者；DS 失败时不会继续宣布成功。`false` / `true` 用来告诉同一个回调封装该数据属于 DS 还是 NS。**先订阅 DS，再订阅 NS**，这样第一条事件到达后，请求详情所需的返回通道已经可用。CP 只需主动写入。

注意最后判断里的 `&&`：只有会话不活跃**且**设备未连接时才在这里判为断开。两者短暂不一致时允许继续，随后监听循环再复核。`Ready` 触发设备 ID 保存、界面“通知已就绪”和重试计数归零。诊断窗口标题区分正在启用通知和通知已就绪。蓝牙页展示从接通到就绪的等待时间；底层 `CI` 是链路连接间隔，`MTU` 来自会话的 `MaxPduSize()`，均不作为通知延迟展示。

<a id="notification"></a>

### 7. 跟着一条通知，从字节走到弹窗

```mermaid
sequenceDiagram
    participant I as iPhone ANCS
    participant L as run_link
    participant E as Engine
    participant U as Windows 窗口
    L->>I: 先订阅 DS，再订阅 NS
    L->>U: Ready
    I-->>L: NS：有一条新通知，附 UID
    L->>E: event 入队，start 取出下一条
    L->>I: 写 CP：请求该 UID 的属性
    loop 直到完整响应
        I-->>L: DS 数据片
        L->>E: push 追加并检查
    end
    E-->>L: Preview
    L->>U: Update::Data，经连接线程转发
    U->>U: 计数，检查静默、权限和显示规则
```

要跟读具体字节，打开 [ANCS 协议示例](../ancs/design.md#wire)：从一条合成事件开始，逐步组装请求、解析分片，再回来看下面的显示条件。

#### 7.1 有接收计数却没弹窗，先查哪里

[`App::messages`](../../../../src/main.rs#L390-L405) 收到 `Update::Data` 后先判断静默。普通通知还要经过 [`App::try_display`](../../../../src/main.rs#L255-L285) 的应用规则、锁屏、弹窗开关和 Windows 通知状态检查。[运行监控](../diagnostics/design.md)按结果计数并汇总耗时。计数增加而没弹窗时先检查这些条件。测试弹窗和 `--ui-test` 使用模拟数据，无法证明蓝牙链路有效。单击[真实微信通知](../notifications/design.md)只操作本地客户端，不向 ANCS 写入通知操作。

<a id="recovery"></a>

### 8. 手机离开以后，程序怎样决定下一步

#### 8.1 先找到退出监听的原因

正常收消息时，执行位置在 [`run_link` 的循环](../../../../src/ble.rs#L804-L909)。它有两类退出路径：批次更换触发 `stop()`；或者本轮连接、订阅、数据流失效，返回 `Err` 交给 `supervise` 处理。

| 信号 | 代码动作 | 维护时要注意 |
|---|---|---|
| `ConnectionStatusChanged` 报告断开 | `Link` 尝试投递 `Raw::Lost`，`Attachment` 另行报告 UI 状态 | 两个监听器的生命周期和接收方不同 |
| `GattServicesChanged` | 投递 `Raw::ServicesChanged`，待在途属性响应结束再核对 ANCS | 服务变化可能只涉及 AMS；检查前不发下一条属性请求 |
| 约 200 ms 没收到 `Raw` | 采样会话和 BLE 状态 | 两者都正常则清除异常计时；都断开则退出；只有一个正常时容忍约 2 秒。明确的 `Lost` 无需等这 2 秒 |
| 通知回调积压、解析失去同步、属性响应超时 | 结束本轮监听，丢弃本轮解析状态 | 避免分片错配。暂时没有新消息本身不会触发 4 秒响应超时 |
| CP 写入返回协议错误 `0xA2` | `engine.abort()`，清除本次请求，继续下一条 | 该 UID 已无效时可跳过单条消息；其他写入错误通常结束本轮 |

`Raw::Lost` 表示连接丢失。服务变化则先合并待处理信号，当前 ANCS 属性请求超时仍按原路径退出。请求结束后，`Link::same_ancs` 查询 Windows 缓存：必须恰有一个 ANCS 服务，服务句柄一致，且 NS、DS、CP 的 UUID 和对应句柄都匹配。此时保留原通知订阅，主窗口仅刷新 AMS。若查询失败、超时或不匹配，则重建通知订阅。缓存匹配不能证明后续通知一定送达，仍需用真实新通知验收。仅凭 `stage=listen reason=other` 无法确定退出原因。

#### 8.2 三种恢复动作，代价不同

| 动作 | 保留什么 | 何时发生 |
|---|---|---|
| 重新发现并订阅 | 通常保留 `Attachment` 和系统连接维护请求 | 上次 `Link` 退出、无法确认 ANCS 仍匹配、订阅失败或数据流超时 |
| 重建设备引用 | 保留目标 ID 和 Windows 配对关系，释放当前 `Attachment` | 属性读取失败、配对检查失败、对象已关闭或连续失败达到阈值 |
| 重新开始任务批次 | 进程保留 `preferred`，本批次的恢复计数、临时广播和连接对象重新创建 | 用户点重连、改选手机、配对或系统唤醒 |

三者都在应用内部完成。用户手动切换 Windows 蓝牙总开关还会影响适配器、系统蓝牙状态和其他蓝牙设备。**本程序不会自动切换总开关，也不会自行解除配对。**

#### 8.3 读懂 `supervise` 的两层循环

下面是用于读源码的伪代码，省略错误提示、列表更新和配对细节。对照 [外层初始化](../../../../src/connection.rs#L217-L261)、[连接与订阅](../../../../src/connection.rs#L327-L437)、[失败处理](../../../../src/connection.rs#L438-L510)：

```text
外层：取最新的请求和批次号
    如果是退出请求，结束线程
    根据请求确定优先 ID，新建这批任务的 Recovery、Assist
    内层：只要批次号没变
        检查电脑蓝牙；必要时枚举、配对、确定目标
        复用或重建 Attachment
        离线且冷却结束时，尝试限时辅助广播
        选择服务缓存模式，调用 listen
            Ready 时：清空失败计数、记录成功 ID、通知 UI
            持续接收，直到连接变化、出错或取消
        批次号变了：回外层处理最新请求
        本轮出错：报告状态，决定等多久，等待时检查手机是否恢复
        符合计数条件时，更新失败记录
```

#### 8.4 普通退避、快速检查和提前唤醒

[`backoff`](../../../../src/connection.rs#L79-L81) 的参数是**已累计的普通失败次数**，下标从 0 开始：

```rust
fn backoff(n: usize) -> u64 {
    [1, 2, 4, 8, 15][n.min(4)]
}
```

- 普通失败依次等待 1、2、4、8、15 秒，之后维持 15 秒。等待以约 100 ms 为一步检查停止条件。系统调用耗时另计。
- 明确检测到电脑蓝牙关闭、前台枚举列表为空或暂时无法选出目标时，走约 2 秒的 `quick` 分支。主动配对观察列表时另有约 1 秒等待。
- 若开始等待时 BLE 未连接，等待中检查到 BLE 已接通，提前结束。若本轮开始发现时离线、发现失败时已经在线，`stage == "discover" && was_online && recovery.awaiting_ble` 可使下一轮等待为 0。
- 普通失败在**等待之后**调用 `failed()`。`quick` 和本轮曾经 `Ready` 的情况不累加。所以一条正常连接断开后，可能接连见到两次 `delay=1s`。日志中的 `delay` 是计划等待值。

**例子：** 手机刚回到桌旁时，上一轮仍在等 15 秒。若 Windows 在第 3 秒接通 BLE，下一次检查就可以提前结束等待。若系统一直报告离线，程序无法直接知道人已经回来了，只能继续尝试。当前没有专门的手机距离传感器、附近广播扫描器或 `Radio.StateChanged` 监听器。

#### 8.5 什么时候重新发现服务，什么时候重建对象

[`Recovery`](../../../../src/connection.rs#L97-L137) 有四个字段。修改策略前先看每个字段何时更新：

| 字段 | 写入时机 | 用途 |
|---|---|---|
| `failures` | 普通失败后饱和递增，`Ready` 重置 | 选择退避和缓存模式 |
| `failed_since` | 首次记入普通失败时设置；已有失败记录时，成功重新打开对象后更新起点 | 避免短时间频繁重建 |
| `last_broadcast` | 决定尝试广播时写入 | 限制广播尝试频率，和 20 秒存活窗口分别计时 |
| `awaiting_ble` | 每次选择发现模式时写入当时是否离线 | 判断本轮是否从上次离线转为在线 |

这段是真实的模式选择代码：

```rust
fn fresh_discovery(&mut self, reopened: bool, online: bool) -> bool {
    let returned = self.awaiting_ble && online;
    self.awaiting_ble = !online;
    reopened || returned || self.failures.is_multiple_of(2)
}
```

返回 `true` 时用 `BluetoothCacheMode::Uncached` 请求从设备重新获取；`false` 时用 `Cached`，允许 Windows 利用已缓存的信息。刚打开对象、观测到设备从离线转在线、失败次数为偶数时均要求刷新。缓存模式影响服务和特征查询，不能重置蓝牙适配器。

定期重建要求 `failures >= 3` **且**距离 `failed_since` 至少 60 秒，在下一轮复用检查时执行。成功重开后重新计时，仍保留失败次数和退避。它不是每分钟固定执行的定时器。`0x80000013` 等对象关闭情况还有独立的立即释放路径。

> **界面状态对照**：[`Status::Offline`](../../../../src/main.rs#L94-L108) 是“未连接”，`Connecting` 是“连接中”，`Linked` 和 `Connected` 都显示“已连接”。区分后二者要看副标题。`Message::Retry` 按 BLE 在线标志进入 `Linked` 或 `Offline`；`Update::Ready` 才切换到 `Connected`。复用检查决定重建时另用 `try_send` 通知监控，不等待回执。

<a id="lifetime"></a>

### 9. 时间、队列与 Rust 资源生命周期

#### 9.1 避免 Windows 请求无限等待

[`timed`](../../../../src/ble.rs#L21-L45) 把 WinRT 异步操作封装成可取消的等待：`op.when` 注册完成回调，结果通过容量为 1 的通道返回。后台用 `recv_timeout(100 ms)` 等待，操作完成可立即唤醒；每轮检查是否换了任务或超时。超时或取消时调用 `op.Cancel()`，这个请求只能尽力取消。上层还要检查批次号，防止迟到结果影响新任务。

| 步骤 | 当前单次等待限制 | 位置 |
|---|---:|---|
| 获取默认适配器、获取无线电对象 | 各 4 秒 | [`radio_on`](../../../../src/ble.rs#L172-L176) |
| 枚举 BLE 列表、枚举已登记服务 | 各 5 秒；枚举中打开单个候选对象各 3 秒 | [`phones`](../../../../src/ble.rs#L80-L170) |
| 按已知 ID 打开、创建保留会话 | 分别 5、4 秒 | [`open_observed`](../../../../src/ble.rs#L558-L633) |
| 首次查询 ANCS、打开服务 | 分别 12、6 秒 | [`Attachment::listen`](../../../../src/ble.rs#L653-L709) |
| 条件性再次查询服务、查询特征 | 各 10 秒 | [`run_link`](../../../../src/ble.rs#L725-L795) |
| 写 DS、NS 的 CCCD | 各 8 秒 | [`Link::register`](../../../../src/ble.rs#L461-L520) |
| CP 写请求、等待属性响应 | 写操作 4 秒；响应检查从提交请求时开始计约 4 秒 | [`run_link` 尾部](../../../../src/ble.rs#L888-L908) |

这些是不同操作的等待预算，有的分支互斥，有的计时重叠，不能简单相加得出一次重连的固定耗时。策略计时用单调时钟 `Instant`，日志时间用系统时钟 `SystemTime`。系统校时会影响跨日志时间差。

#### 9.2 通知队列与媒体状态

| 通道或缓冲区 | 容量与行为 | 设计考虑 |
|---|---|---|
| WinRT 回调 → `run_link` 的 `Raw` | 256 条。NS、DS、断线与服务变化均使用 `try_send`，失败设置 `overflow` | 回调中避免长时间阻塞；分片或连接信号可能丢失时重建数据流 |
| `Engine` 的待请求队列 | 最多 128 条，另有 1 个当前请求；历史抑制集合设 4096 项保护 | 限制突发通知的内存使用，保持请求串行 |
| 连接线程 → `App::messages` | 512 条。常规消息使用 `send`，连接状态回调用 `try_send` | 主线程通过 `DATA` 消息排空队列；普通发送在队列满时可能等待 |
| AMS 工作线程 → `App::messages` | 单独保存本批次最新媒体状态，合并重复唤醒，保留订阅清空标记 | 避免通知队列满时丢失最终状态；切换连接批次时清空 |

设备的连接状态回调和 `Raw::Lost` 都使用非阻塞发送，失败时可能没有单独的事件记录。空闲时的状态复核能补充部分漏报。维持连接也不等于定期验证 ANCS 一定能送达；若系统一直报告在线、没有服务变化也没有新事件，当前实现不会主动制造测试通知。

#### 9.3 谁拥有资源，什么时候释放

| 对象 | 存活范围 | 释放时的关键动作 |
|---|---|---|
| `Control` | UI 与后台共享，跨批次 | `Arc` 管理共享所有权；锁保护请求，原子计数器让后台快速检查取消 |
| [`Attachment`](../../../../src/ble.rs#L711-L723) | 一个目标，可跨多次订阅 | 移除设备、会话状态处理器，尝试 `SetMaintainConnection(false)`，释放持有的引用 |
| [`Link`](../../../../src/ble.rs#L402-L445) | 一次服务访问和监听 | 移除各特征 `ValueChanged`、断线和服务变化处理器；释放 COM 引用，避免主动 `Close()` 破坏仍被共用的对象 |
| `Engine` | 一次成功订阅后的消息流 | 离开循环时丢弃待处理 UID、历史抑制集合和未完成分片 |
| [`Pairing`](../../../../src/ble.rs#L372-L381) | 用户配对窗口或一次辅助广播窗口 | 停止本地服务广播和服务请求发布，注销处理器 |

例如 `attachment = None` 会丢弃原先的 `Some(Attachment)`，Rust 自动调用 `Drop` 做清理。`Assist` 使用 `Cell<Option<...>>`，使同一连接线程内的检查闭包能临时取出广播对象，决定继续保留还是释放。`Cell` 不承担线程间同步。

<a id="diagnosis"></a>

### 10. 用日志定位故障，避免把人工恢复算成自动恢复

#### 10.1 如何记录和读取

程序按启动参数启用 [`Trace`](../../../../src/connection.rs#L158-L184)。若已经带参数运行，只需读取现有文件。主程序使用[单实例互斥量](../../../../src/main.rs#L947-L955)，再次双击通常只唤起原窗口，无法给已有进程补加启动参数。**正在做长期测试时不要为查看日志重启程序。**

```powershell
# 仅在托盘中已退出旧实例、准备开始新一轮测试时运行
.\dist\PulseBridge.exe --trace-connection
```

在 PowerShell 只读查看最近 30 条记录，把 Unix 毫秒转换为本地时间：

```powershell
$log = Join-Path $env:LOCALAPPDATA 'PulseBridge\connection.log'
Get-Content -LiteralPath $log -Tail 30 | ForEach-Object {
    if ($_ -match '^(\d+) (.*)$') {
        $time = [DateTimeOffset]::FromUnixTimeMilliseconds([long]$Matches[1])
        '{0:yyyy-MM-dd HH:mm:ss.fff} {1}' -f $time.LocalDateTime, $Matches[2]
    }
}
```

当前文件达到约 256 KiB 后，下次写入前轮转为 `connection.previous.log`，只保留一份上一轮文件。长时间离线时日志增长较快，测试前后要及时复制两份文件。先看旧文件再看当前文件；用 `start` 划分进程运行记录，轮转位置未必是启动位置。没有日志不代表程序停止：正常监听时没有逐条通知日志，磁盘写入失败也可能没有提示。

日志只写固定事件、状态、时间、失败类别和部分错误码。维护时不要附加原始消息、应用标识、联系人、手机名、设备 ID、地址或未经筛选的错误字符串。`last-device.txt` 另含设备 ID，分享诊断材料时不要打包整个设置目录。

#### 10.2 看到一行日志，应该怎样解释

| 日志 | 可以确认 | 不能据此确认 |
|---|---|---|
| `open by-id` | 开始按目标 ID 打开 | 此次已经打开成功、手机就在附近 |
| `enumerate foreground` / `picker background` | 发起前台枚举 / 请求后台刷新 | 已完成扫描、所有设备都能被识别 |
| `rebuild attachment` | 进入释放旧对象的分支 | Windows 已重置适配器或旧驱动状态已清除 |
| `GATT=Created solicitation=Started error=0` | 采样时本地服务广告仍显示 Created；服务请求发布器报告 Started；未记录本地服务广播的非零错误 | 手机端 ANCS 的状态、无线数据实际发出或 iPhone 已接收 |
| `end GATT=...` | 释放辅助对象前采样的状态 | `Stop()` 执行完成后的最终状态 |
| `discover fresh=true ble=false retries=7` | 即将请求刷新，采样时 BLE 未连接，普通失败计数为 7 | 手机何时离开、用户是否手动操作过蓝牙 |
| `retry stage=... ble=... delay=... reason=...` | 失败后准备等待；`ble` 由当前持有对象采样，无对象时也为 `false` | 一定等满了 `delay`；每个错误都能唯一归因 |
| `ready DS+NS` | 两路订阅完成，末尾连接检查通过 | 此次为无人干预恢复、真实消息已送达 |

`stage` 只分 `radio`、`enumerate`、`open`、`discover`、`listen`。`discover` 一直覆盖到 `Ready` 之前，**也包括查特征和写订阅**。`reason` 优先记录可取得的 Windows 错误码，其他错误由部分中文文本匹配成 `unreachable`、`service-missing`、`timeout`、`denied`、`sharing` 或 `other`。`service-missing` 也可能是其他未单列的 GATT 查询异常。`other` 表示分类信息不足。

#### 10.3 真实案例

[BLE-001：长时间离线后需要人工恢复](#ble-001)保留两段实测日志、时间计算和证据边界。

#### 10.4 现场排查顺序

| 现象 | 优先检查 | 下一步取证 |
|---|---|---|
| 总停在 `radio` | 系统蓝牙是否开启，适配器查询是否超时 | 区分明确关闭和 API 调用失败，记录系统时间 |
| `open by-id` 后不断 `stage=open` | ID 是否失效、配对关系和权限 | 看设备列表，必要时手选正确手机；先保留原始记录 |
| 长时间 `ble=false`、`unreachable` | 手机是否已回到范围，系统是否接通，广播与会话状态 | 记录返回时间和任何手动操作。保留重建前后的日志，不先删除配对 |
| `ble=true`、`service-missing` | ANCS 发现状态、返回的服务数量、缓存模式 | 对照 `fresh=true/false`，检查手机“共享系统通知” |
| `denied` 或 `sharing` | Windows 访问权限、iPhone 授权、其他客户端占用 | 经用户确认后单独排除其他客户端，避免同时改变多个条件 |
| `ready` 后没有弹窗 | 是否为新通知、接收计数、静默与显示规则 | 发一条已知可共享的新消息，分别检查手机、计数和弹窗 |

<a id="testing"></a>

### 11. 修改后怎样验证

#### 11.1 第一层：离线测试，适合长期验证期间使用

以下命令在项目根目录运行。标准 Rust 环境用 `cargo`；使用本项目的便携工具链时可用 `./build.ps1 test`。`replay` 需要已有探针 EXE。

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\dist\ancs-probe.exe replay --count 100
```

[`connection.rs` 单元测试](../../../../src/connection.rs#L513-L599)覆盖设备选择、重建阈值、冷却、返回强制刷新与取消；[`ancs.rs` 测试](../../../../src/ancs.rs#L191)覆盖分片、UTF-8、错误 UID、移除与突发队列。`replay` 使用合成数据，只验证解析器。它们都没有模拟真实无线干扰、驱动故障或 iPhone 返回。

#### 11.2 第二层：独立探针与桌面端真机验证

**先结束长期验证并保存日志，从托盘退出主程序。** 以下命令按目的单独选择。不要同时运行主程序和主动蓝牙探针，以免改变服务占用和连接状态。运行旧 `dist` 文件前确认它来自要测试的源码；构建方法见[使用指南](../../../../user-guide/guide.zh-CN.md#从源码构建)。

| 命令 | 验证范围 |
|---|---|
| `.\dist\ancs-probe.exe doctor` | 查询适配器和已登记服务的配对、BLE、GATT 状态；空列表不等于未配对 |
| `.\dist\ancs-probe.exe connect --direct` | 先枚举候选手机，再 `Attachment::open`、`listen(true)`，就绪后退出。没有运行 GUI 的 `supervise`、已存 ID 快速路径和跨轮辅助广播 |
| `.\dist\ancs-probe.exe connect --refresh` | 从已登记的 ANCS 服务出发，走探针的 `ble::listen`，请求刷新。与桌面端入口不同 |
| `.\dist\ancs-probe.exe listen --seconds 60` | 在独立会话中等一条或多条真实新通知，输出计时 |
| `cargo test --locked --bin PulseBridge hardware_resubscribe -- --ignored --nocapture` | 需已保存且在附近的手机；复用同一个 `Attachment`，按刷新、缓存、刷新顺序订阅三次 |
| `python tools/reconnect_test.py` | [真机 UI 脚本](../../../../tools/reconnect_test.py)：两次启动、模拟唤醒消息、连续重连，检查主窗口连接指示和诊断窗口标题的就绪状态，并比对已存设备。已移除 CI、MTU 文案检查。模拟消息不能代替真实休眠 |

多台设备时注意 `--device N` 从 1 开始，`--direct` 用候选手机列表，其他连接命令用已登记服务列表，两个编号不保证对应。`devices` 会显示系统设备名称，公开输出前需脱敏。

`benchmark` 中 `queue_ms` 从 NS 回调量到请求提交，`first_ds_ms` 从提交量到首个 DS 回调，`ns_to_preview_ms` 从 NS 回调量到摘要生成。最后一项包含前面的处理时间，不能再相加。它们都不含 iOS 派发、首次无线传输和界面实际绘制时间。

#### 11.3 第三层：真实离开与返回

建议把一次试验分成两个阶段：先观察无人干预恢复，再决定是否手动处理。以下是可复现的测试约定，不是程序保证的时间。

1. 记录 Git 提交、Windows / iOS 版本、蓝牙适配器及驱动版本、电脑是否休眠。确认只运行一个带日志的开发版，先收到一条新测试通知。
2. 记录离开时间和首次断线时间，分别做短暂离开、30 分钟、数小时三组。真实离开与手动关蓝牙分开统计。
3. 回来时记录 `T_return`。先不打开手机蓝牙设置，不点重连，不切换总开关。固定观察例如 120 秒。若出现 `Ready`，立即发送新测试通知，记录是否正确显示。
4. 超过观察窗口仍失败，先保存日志并记为“窗口内自动恢复失败”。如需人工恢复，分别记录操作内容、时间和结果。不要为了试验自动切换 Windows 总开关，可能中断键盘、鼠标、耳机。
5. 汇总时分别统计无人干预成功率、人工恢复次数、失败次数。没有恢复的试验也进入成功率分母。相同条件下重复多次再比较两个版本。

可复制的记录模板：

```text
版本 / 系统 / 适配器 / 驱动：
开始时已就绪并收到新通知：是 / 否
离开时间 / 首次断线 / 是否休眠：
实际返回 T_return / 首次观察到 ble=true / 就绪 T_ready：
观察窗口 / 首次人工操作时间、方式与结果：
就绪后新测试通知：收到 / 仅计数 / 未收到
结论：无人干预成功 / 人工恢复 / 未恢复 / 证据不足
```

`T_ready − T_return` 才接近用户体验到的恢复耗时。若期间人工干预，应另列为人工恢复样本。没有真实返回时间，就只报告日志能支持的局部耗时。

<a id="maintenance"></a>

### 12. 后续修改指南

#### 12.1 按需求找到最小改动范围

| 想修改的行为 | 先看这里 | 必做回归 |
|---|---|---|
| 已知设备连接和列表刷新 | `needs_discovery`、`picker_due`、`refresh_picker` | 无记录、多台候选、目标缺失、旧 ID 失效；绝不自动换到其他手机 |
| 离线重试间隔 | `backoff`、`supervise` 的 `delay` 和 `wait` | 短断线、长断线、等待中恢复、用户切换目标或退出 |
| 什么时候重建会话 | `Recovery::failed/rebuild_due/reopened`、`Attachment::matches_id` | 连续失败阈值、重建后冷却、普通退避保留、就绪后归零 |
| 辅助广播窗口 | `Recovery::start_broadcast`、`Assist::update`、`Pairing::begin_until` | 快速失败时继续广播；恢复、取消或期限到时停止；不支持外设模式时仍能走正常连接 |
| 设备已连接但通知未就绪 | `fresh_discovery`、`Attachment::listen`、`Link::register` | 首次、缓存、服务变化、拒绝授权、只成功订阅 DS 的情况 |
| 请求更多属性或修改长度 | `ATTRIBUTES`、`request`、`Engine::push` | 请求字节与响应顺序一致，覆盖最大长度、分片和多字节字符 |
| 状态提示或隐私规则 | `App::messages`、`App::display`、`apps::Rules` | 区分 Linked 和 Ready；静默、锁屏、关闭弹窗和移除事件 |

#### 12.2 技术演进

`0.4.1-dev.1` 将已知设备的访问与列表刷新分开、提前辅助广播，并按失败次数与持续时间重建会话。待验证的优化见[提案 0001](#recovery-proposal)。

#### 12.3 提交修改前检查

- [ ] 配对、设备选择和通知授权仍由用户控制。没有自动切换系统蓝牙、解除配对或改连其他手机。
- [ ] 旧批次可取消，事件处理器能释放；同一目标没有两条并行订阅循环。
- [ ] 只有 DS、NS 都完成订阅且末尾检查通过，才显示就绪和保存目标。
- [ ] 每条 ANCS 数据流同时最多一个 CP 请求；超时和分片错误不会污染下一条消息。
- [ ] 日志有大小限制，无真实设备标识和通知内容；测试结果区分模拟、真实环境和人工干预。
- [ ] 修改策略时同步更新参数表、测试和本文源码基线。

<a id="references"></a>

### 13. 官方资料与项目入口

- [Apple ANCS 规范](https://developer.apple.com/library/archive/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html)：先读 Notification Source、Control Point、Data Source，再看会话和错误码。
- [Microsoft：GATT 客户端](https://learn.microsoft.com/windows/uwp/devices-sensors/gatt-client)：设备对象、服务发现、写入与值变化通知。
- [Microsoft：GattSession.MaintainConnection](https://learn.microsoft.com/uwp/api/windows.devices.bluetooth.genericattributeprofile.gattsession.maintainconnection)：系统保持连接请求的语义。
- [Microsoft：BluetoothLEDevice.ConnectionStatusChanged](https://learn.microsoft.com/uwp/api/windows.devices.bluetooth.bluetoothledevice.connectionstatuschanged) 与 [GattServicesChanged](https://learn.microsoft.com/uwp/api/windows.devices.bluetooth.bluetoothledevice.gattserviceschanged)：连接变化与服务变化的区别。
- [Microsoft：GATT 服务端](https://learn.microsoft.com/windows/uwp/devices-sensors/gatt-server) 和 [BLE 广播](https://learn.microsoft.com/windows/uwp/devices-sensors/ble-beacon)：本地服务和发布器使用的 Windows API。官方示例的语言与应用模型可能不同，Rust 调用以本项目绑定为准。
- [中文使用指南](../../../../user-guide/guide.zh-CN.md) · [中文 README](../../../../user-guide/README.zh-CN.md) · [真机重连脚本](../../../../tools/reconnect_test.py) · [构建脚本](../../../../build.ps1)

<a id="ble-001"></a>

## BLE-001 长时间离线后需要人工恢复

状态：未解决 · 2026-12-25 · `0.4.1-dev.1` · Windows 11 x64 / Realtek Bluetooth Adapter。[日志说明](#diagnosis) · [验证步骤](#testing) · [候选方案](#recovery-proposal)

### 实测：长时间不可达，手动开关 Windows 蓝牙后恢复

以下是开发版同一次运行的节选，时间已换算为本地时间。启动时手机已不可达，不能据此推断用户离开的确切时刻。手动重连和在手机上点电脑名称均未恢复。642 次辅助广播的起止采样均为 `GATT=Created solicitation=Started error=0`，不能据此认定空中广播失败或归因于驱动。

```text
13:12:31.393 start 0.4.1-dev.1
13:12:31.402 open by-id
13:12:33.181 GATT=Created solicitation=Started error=0
13:12:33.181 discover fresh=true ble=false retries=0
13:12:33.185 picker background
13:12:33.185 retry stage=discover ble=false delay=1s reason=unreachable
... 省略重复尝试 ...
18:54:16.812 rebuild attachment
18:54:16.815 open by-id
18:54:16.848 discover fresh=true ble=true retries=1287
18:54:17.093 retry stage=discover ble=false delay=15s reason=unreachable
18:54:23.126 discover fresh=true ble=true retries=1288
18:54:25.888 ready DS+NS
```

**可以得出三个结论：**

1. 已知设备直接打开路径确实生效。这次运行到第二次就绪的统计中，有 1,294 条 `discover`、0 次前台枚举、1 次后台刷新请求。`discover` 统计的是订阅尝试入口，单轮内部可能发出多个 Windows 请求。
2. `18:54:17.093` 计划等 15 秒，约 6.03 秒后就开始下一轮，符合提前结束等待的路径。从最后一次 `ble=true` 的发现记录到 `Ready` 用时 **2.762 秒**。这段时间不包括手机返回至系统接通所花的时间。
3. 实测人员确认仍需手动重启 Windows 蓝牙。因此本次记为**人工干预后恢复**。即使日志没有 `radio` 关闭记录，用户也可能在两次检查之间完成开关。仅凭这些日志无法判定是驱动、Windows 会话、广播调度还是手机侧行为所致。

同一次运行还有另一个故障，值得分开看：

```text
19:00:22.674 retry stage=listen ble=false delay=1s reason=other
19:00:25.156 discover fresh=true ble=true retries=0
19:00:26.774 retry stage=discover ble=true delay=1s reason=service-missing
19:00:27.781 retry stage=discover ble=true delay=2s reason=service-missing
19:00:29.860 retry stage=discover ble=true delay=4s reason=service-missing
19:00:33.876 retry stage=discover ble=true delay=8s reason=service-missing
19:00:42.656 ready DS+NS
```

这次从监听失败至再次就绪为 **19.982 秒**。后四次失败时 `ble=true`，排查重点应放在服务查询结果、授权和缓存。只有在补充实验后，才能判断缩短这类错误的退避是否有效。这个改动无法直接解决长时间 `ble=false` 的故障。

<a id="recovery-proposal"></a>

## 提案 0001：区分 BLE 离线与服务暂缺

状态：草案，尚未实施。实测依据：[BLE-001](#ble-001)。

### 只优化“已连接但服务暂缺”的重试

先用 BLE-001 第二段日志回答：为什么把全局 `backoff` 改成每秒一次，可能造成副作用？因为手机真正离线时也会频繁唤醒、访问 GATT，长时间离线的开销随之增加。

推荐的修改顺序：

1. 先让 `ble.rs` 区分“查询成功但服务数为零”和“查询返回通信错误”，保留原始状态码。当前 `service-missing` 覆盖范围太宽，直接拿它调度容易误判。
2. 在 `connection.rs` 中将重试决策抽成可单测的纯函数，输入包含失败类型、BLE 是否在线、连续失败次数和本轮是否已就绪。先用测试固定当前行为，再改一个分支。
3. 只对明确在线且查询成功但暂时无服务的情况，试验有限次数的短等待，达到上限后恢复普通退避。权限被拒、服务被占用、手机离线各自保留原有处理。优先采用结构化错误类型，避免根据中文文案控制调度。
4. 用相同硬件记录改动前后的成功率、等待时长、每小时发现和重建次数。把 `ble=false` 持续不可达的案例单独跟踪。

### 长时间离线问题下一步需要什么证据

现有日志缺少无线电状态变化时间、设备与会话状态变化的独立时间线，也无法区分 DS 和 NS 写入失败。后续可按优先级补充：

1. 记录 `Radio.StateChanged`、`ConnectionStatusChanged`、`SessionStatusChanged` 的状态与时间，区分手动重连、系统唤醒和自动重试。保留定期查询兜底。
2. 将 `discover` 拆分为服务查询、打开、特征查询、订阅 DS、订阅 NS。记录耗时、返回状态、服务数量、缓存模式；用进程内批次号和尝试序号串联，不写真实设备 ID。
3. 记录辅助服务与服务请求广播各自的状态变化，区分主动停止、系统中止和启动被取消。用相同环境比较开启和关闭辅助广播的结果，避免把时间上的先后当成因果关系。
