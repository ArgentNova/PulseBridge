---
module: notifications
type: implementation
status: current
source_files: ["src/main.rs", "src/view/glass.rs"]
related_files: ["src/apps.rs", "src/view.rs", "src/ancs.rs"]
reviewed_version: 0.4.1-dev.1
last_reviewed: 2026-12-25
source_digest: 88ce9e0088d0b0d3c7e333661edd7a780bec0c6da21be172732278292d5f72f8
review_note: 核对接收计数、显示条件、消失与展开。
---

# 通知生命周期

## 职责与入口

[App::messages](../../src/main.rs) 在主线程排空消息。忽略旧批次；`Data` 先加接收计数和更新解析耗时。静默通知仅观察应用来源。其他通知交给 `display`。计数不能证明弹窗已显示。

## 流程与限制

先应用[来源规则](app-rules.md)，再检查锁屏、暂停、系统通知状态与工作区。测试弹窗跳过系统通知状态检查。`content` 保存单个当前预览，新预览覆盖旧预览。`Remove` 只隐藏匹配 UID 的内容。锁屏或重连会隐藏预览。暂停偏好保存在 `popups.txt`，不停止蓝牙接收。

[enter_preview](../../src/view/glass.rs) 更新位置、尺寸和计时器。折叠态约 6.5 秒后关闭，展开时停表，可滚动，折叠后重新计时。`dismiss` 可播放退出动效，`hide_preview` 用于直接清理。

## 验证与演进

`0.4.1-dev.1` 基线：单预览。交互回归见 [UI 测试](../../tools/ui_test.py)。在独立桌面测试锁屏、暂停、快速覆盖、旧 UID 移除、长消息滚动。另用真机验证静默和实际送达。
