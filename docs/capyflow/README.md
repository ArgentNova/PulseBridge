# PulseBridge 技术文档

| 功能 | 需求 | 设计 |
|---|---|---|
| 蓝牙连接 | [需求](features/bluetooth/requirements.md) | [设计与排查](features/bluetooth/design.md) |
| ANCS 协议 | [需求](features/ancs/requirements.md) | [协议和分片](features/ancs/design.md) |
| 通知 | [需求](features/notifications/requirements.md) | [展示与微信唤醒](features/notifications/design.md) |
| 应用规则 | [需求](features/app-rules/requirements.md) | [规则匹配与脱敏](features/app-rules/design.md) |
| 更新检查 | [需求](features/updates/requirements.md) | [版本筛选与提醒](features/updates/design.md) |
| 原生界面 | [需求](features/ui/requirements.md) | [窗口与交互](features/ui/design.md) |
| 运行监控与诊断 | [需求](features/diagnostics/requirements.md) | [指标与脱敏导出](features/diagnostics/design.md) |

[设备身份决策](decisions/ADR-20261228-YUA9ZM-device-identity.md) · [BLE-001 实测记录](features/bluetooth/design.md#ble-001) · [恢复优化草案](features/bluetooth/design.md#recovery-proposal) · [用户指南](../../user-guide/guide.zh-CN.md)

## 系统架构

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

跨模块排查先找最后一个可靠信号：蓝牙已接通 → DS 和 NS 就绪 → 收到新事件 → 成功解析 → 规则放行 → 显示。排查每一步分别用[蓝牙日志](features/bluetooth/design.md#diagnosis)、[协议测试](features/ancs/design.md)、[通知流程](features/notifications/design.md)。设备选择列表可独立刷新，不负责切换连接。配置文件由 `connection::load/store` 读写；修改公共设置路径还需检查应用规则、主题和更新偏好。
