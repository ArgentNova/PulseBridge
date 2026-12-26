---
module: ui
type: implementation
status: current
source_files: ["src/view.rs", "src/view/dashboard.rs", "src/view/icons.rs", "src/view/logo.rs"]
related_files: ["src/view/glass.rs", "src/main.rs"]
reviewed_version: 0.5.0-dev.1
last_reviewed: 2026-12-26
source_digest: 2be41e0f19511631e2ceb20330e8b320285de7ba06fe339bbc1e1835e1528143
review_note: 核对诊断窗口入口、键盘和系统缩放、主题选择及离屏绘制
---

# 原生窗口与渲染

## 职责与入口

[main](../../src/main.rs) 创建主窗口、弹窗、遮罩和教程窗口，消息循环处理鼠标、键盘、定时器、托盘与后台消息。[Visuals](../../src/view.rs) 保存主题、焦点和动画状态。界面告知连接线程用户的选择，避免在绘制中执行蓝牙调用。

## 流程与限制

「连接详情」保留蓝牙重连和带动态摘要的诊断入口。卡片操作 27 和托盘命令 8 复用[独立窗口](diagnostics.md)，标题显示通知就绪状态。左栏六项，概览评估行可进详情，开启监控时右上角可直接导出 JSON。沿用系统 DPI 与主窗口强调色，诊断窗口独立选择跟随系统、浅色或深色。窗口按客户区缩放，Tab 选择、回车或空格激活，Esc 关闭；异常时间线支持滚轮。关闭时释放窗口状态，保留采集器。

[dashboard](../../src/view/dashboard.rs) 负责设备、来源、设置和关于页。修改布局时同时检查命中区域、焦点顺序、命令 ID 和 DPI 缩放。`animation_policy` 读取系统动画偏好和 `--reduce-motion`，`frame` 推进动画并在空闲时停表。[弹窗](notifications.md) 使用独立分层窗口。

[Logo](../../src/view/logo.rs) 保持 GDI+ 所需的流引用，换主题先安装新窗口图标，再释放旧句柄。发布版另通过构建脚本嵌入 EXE 图标，运行时主题和文件图标分别验证。

## 验证与演进

`0.4.1-dev.1` 基线：在独立桌面用 `--ui-test` 验证主题、键盘、缩放和减少动画，见 [UI 脚本](../../tools/ui_test.py)。[图标测试](../../tools/icon_test.py) 需要已构建的发布产物。
