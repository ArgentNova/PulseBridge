# 系统架构

Windows 桌面程序与 `ancs-probe` 共用 [Rust 库](../../src/lib.rs)。前者持续接收并展示通知；后者用于诊断或离线回放。更新线程只查询 GitHub 发布信息。通知内容不经过更新服务。

```mermaid
flowchart LR
  I[iPhone] <--> W[WinRT / BLE]
  W --> Q[Raw 回调队列]
  Q --> B[连接线程 run_link + Engine]
  B -->|CP| W
  B -->|Message + DATA| U[Win32 主线程]
  U -->|Control 请求及批次号| B
  U --> A[应用规则与弹窗]
  G[GitHub Releases] --> R[更新检查线程]
  R -->|READY| U
```

跨模块排查先找最后一个可靠信号：蓝牙已接通 → DS 和 NS 就绪 → 收到新事件 → 成功解析 → 规则放行 → 显示。排查每一步分别用[蓝牙日志](../modules/bluetooth.md#diagnosis)、[协议测试](../modules/ancs.md)、[通知流程](../modules/notifications.md)。设备选择列表可独立刷新，不负责切换连接。配置文件由 `connection::load/store` 读写；修改公共设置路径还需检查应用规则、主题和更新偏好。
