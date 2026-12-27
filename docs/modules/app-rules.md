---
module: app-rules
type: implementation
status: current
source_files: ["src/apps.rs"]
related_files: ["src/main.rs", "src/view/dashboard.rs"]
reviewed_version: 0.5.0-dev.1
last_reviewed: 2026-12-27
source_digest: 4dc0db429828efc6d40a10b37c754ce9fd078f2504cdd2d551c909a4b9899992
review_note: 规则过滤后才判断微信来源，按下状态调整不影响屏蔽、脱敏及图标存储
---

# 按来源控制弹窗

## 职责与入口

[Rules](../../src/apps.rs) 以应用标识匹配规则，忽略 ASCII 大小写。`CATALOG` 给已知标识提供显示名。`observe` 忽略空值、超过 512 字节、控制字符及保留的 `PulseBridge`，`apply` 对无法登记的来源放行。

## 流程与限制

规则优先于锁屏和暂停检查。`try_display` 向[运行监控](diagnostics.md)返回规则拦截类别；`apps.tsv` 写入失败只计一次设置错误。规则、来源标识和图标均不随报告导出。

`blocked` 优先阻止桌面显示。模式 0 保留原文，1 替换正文，2 同时替换标题和正文。处理发生在桌面显示前，手机仍照常产生通知。`apps.tsv` 逐行存 ID、on/off、模式和可选图标。默认开启且无定制的来源省略；非法模式回到 0。图标保存为缩放后 48×48 像素的十六进制数据，不保留文件路径。修改列顺序时兼容旧文件。

## 验证与演进

`0.4.1-dev.1` 基线：`cargo test --locked --bin PulseBridge apps::tests` 检查精确匹配、脱敏和图标往返。另在空闲桌面运行[设置测试](../../tools/app_settings_test.py)，核对屏蔽、恢复与自定义图标。
