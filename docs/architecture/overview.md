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
  A -->|单击真实微信通知| C[本地工作线程打开电脑版微信]
  C -->|成功或错误类别| A
  U -->|固定类别与测量值| M[Monitor 本地聚合]
  M -->|批量快照| D[进程采样与短期存储线程]
  D -->|样本与保存结果| U
  M -->|用户选择新文件名| P[后台导出脱敏 JSON 报告]
  G[GitHub Releases] --> R[更新检查线程]
  R -->|READY| U
```

跨模块排查先找最后一个可靠信号：蓝牙已接通 → DS 和 NS 就绪 → 收到新事件 → 成功解析 → 规则放行 → 显示。排查每一步分别用[蓝牙日志](../modules/bluetooth.md#diagnosis)、[协议测试](../modules/ancs.md)、[通知流程](../modules/notifications.md)。设备选择列表可独立刷新，不负责切换连接。配置文件由 `connection::load/store` 读写；修改公共设置路径还需检查应用规则、主题和更新偏好。
