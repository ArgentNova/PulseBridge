---
module: ui
type: implementation
status: current
source_files: ["src/view.rs", "src/view/dashboard.rs", "src/view/icons.rs", "src/view/logo.rs"]
related_files: ["src/view/glass.rs", "src/main.rs"]
reviewed_version: 0.5.0-dev.1
last_reviewed: 2026-12-27
source_digest: f7cea98a62cc8b704d9ac54217b6eaffb03c9a7194f73c3d964ca78cfe644d4d
review_note: 微信点击编号与长消息按钮分离，核对滚动取消点击、错误文字和焦点
---

# 原生窗口与渲染

## 职责与入口

[main](../../src/main.rs) 创建主窗口、弹窗、遮罩和教程窗口，消息循环处理鼠标、键盘、定时器、托盘与后台消息。[Visuals](../../src/view.rs) 保存主题、焦点和动画状态。界面告知连接线程用户的选择，避免在绘制中执行蓝牙调用。

## 流程与限制

「连接详情」保留蓝牙重连和带动态摘要的诊断入口。卡片操作 27 和托盘命令 8 复用[独立窗口](diagnostics.md)，标题显示通知就绪状态。左栏六项，概览评估行可进详情，开启监控时右上角可直接导出 JSON。沿用系统 DPI 与主窗口强调色，诊断窗口独立选择跟随系统、浅色或深色。窗口按客户区缩放，Tab 选择、回车或空格激活，Esc 关闭；异常时间线支持滚轮。关闭时释放窗口状态，保留采集器。

[dashboard](../../src/view/dashboard.rs) 负责设备、来源、设置和关于页。修改布局时同时检查命中区域、焦点顺序、命令 ID 和 DPI 缩放。`animation_policy` 读取系统动画偏好和 `--reduce-motion`，`frame` 推进动画并在空闲时停表。[弹窗](notifications.md) 使用独立分层窗口。

弹窗按当前入场缩放和 DPI 做命中测试，关闭与展开或收起按钮优先。真实微信弹窗其余区域显示手形光标，左键按下和释放均落在该区域才打开微信。滚轮和键盘滚动会取消未完成的微信点击。错误显示在应用名旁，保留标题、正文和功能按钮。其他来源和模拟预览在折叠态点击正文关闭，展开态点击正文保持展开。右键和 Esc 仍可关闭。

[Logo](../../src/view/logo.rs) 保持 GDI+ 所需的流引用，换主题先安装新窗口图标，再释放旧句柄。发布版另通过构建脚本嵌入 EXE 图标，运行时主题和文件图标分别验证。

## 验证与演进

`0.4.1-dev.1` 基线：在独立桌面用 `--ui-test` 验证主题、键盘、缩放和减少动画，见 [UI 脚本](../../tools/ui_test.py)。[图标测试](../../tools/icon_test.py) 需要已构建的发布产物。
