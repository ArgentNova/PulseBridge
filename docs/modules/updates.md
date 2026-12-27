---
module: updates
type: implementation
status: current
source_files: ["src/updates.rs", "src/updates/github.rs"]
related_files: ["src/main.rs", "src/view/dashboard.rs"]
reviewed_version: 0.5.0-dev.1
last_reviewed: 2026-12-27
source_digest: 928b78312f1ad92d8d51b00b896eba2bec35e1e741ebe500fd1bce88da67ae5a
review_note: 弹窗结果定时器和按下标识独立，主窗口更新定时器与托盘提醒不变
---

# 更新检查

## 职责与入口

正常启动发送检查消息并设置每日定时器。[Updates::start](../../src/updates.rs) 尊重自动开关，手动请求可合并到正在运行的任务。独立线程请求版本信息，经通道和 `READY` 唤醒 UI；蓝牙同步不经过此服务。

## 流程与限制

版本和[严重异常](diagnostics.md)共用托盘图标。发出更新提示前清除诊断点击标志；点击事件按最近的提示路由至关于页或诊断窗口。系统延迟投递时不能精确识别旧提醒。诊断不调用更新服务，也不附带诊断数据发出请求。

[github::latest](../../src/updates/github.rs) 通过 WinHTTP 请求固定 GitHub 最新发布端点，禁用重定向、自动认证和 Cookie。要求 HTTP 200、响应不超过 512 KiB、非草稿、非预发布、三段数字标签与已上传的非空 `PulseBridge-Windows-x64.zip`。最多选三条列表说明。打开页面用本地拼出的仓库链接，不自动运行下载文件。

`updates.txt` 六行记录自动开关、跳过版本、暂缓版本及期限、上次提醒版本及时间。自动提醒按版本抑制，稍后提醒为 24 小时。手动检查可查看已跳过的版本。网络失败不能报告为已是最新。

## 验证与演进

`0.4.1-dev.1`：同数字版本的正式版可替代本地开发版。运行 `cargo test --locked --bin PulseBridge updates::`；[界面测试](../../tools/updates_test.py) 使用模拟结果，真实网络测试默认忽略。更改发布资产名时同步解析器及发布工作流。
