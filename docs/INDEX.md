# PulseBridge 技术文档索引

从[架构总览](architecture/overview.md)开始。`modules/` 每个模块只有一份现状文档，适用于当前检出的源码。先运行 `python tools/check_docs.py` 查看核对状态。若有差异，以源码判断执行逻辑，以测试记录判断实际表现。

| 入口 | 重点 | 从哪里跟代码 |
|---|---|---|
| [蓝牙连接](modules/bluetooth.md) | 配对、设备选择、维护会话、订阅与重试 | `connection::supervise`、`ble::Attachment` |
| [ANCS 协议](modules/ancs.md) | NS、CP、DS 与分片 | `ancs::Engine` |
| [通知](modules/notifications.md) | 静默、锁屏、弹窗生命周期 | `App::messages`、`display` |
| [应用规则](modules/app-rules.md) | 来源、脱敏、自定义图标 | `apps::Rules` |
| [更新检查](modules/updates.md) | 正式版筛选、抑制提醒 | `Updates::start`、`github::latest` |
| [原生界面](modules/ui.md) | 窗口、绘制、主题和焦点 | `Visuals`、`dashboard_action` |
| [运行监控与诊断](modules/diagnostics.md) | 短期聚合、评估、脱敏导出及[分析方法](development/diagnostics.md) | `Monitor`、`Worker`、`report` |

**证据与意图分开看**：[已知故障 BLE-001](troubleshooting/bluetooth.md) · [恢复优化草案](proposals/0001-bluetooth-recovery.md) · [设备身份决策](adr/0001-device-identity.md) · [历史发布说明](releases/v0.4.0.md)。

**开发入口**：[工作流与安装](development/workflow.md) · [文档更迭](development/documentation.md) · [独立评审](development/code-review.md) · [发布前后](development/release.md) · [用户指南](guide.zh-CN.md)。
