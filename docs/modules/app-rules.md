---
module: app-rules
type: implementation
status: current
source_files: ["src/apps.rs"]
related_files: ["src/main.rs", "src/view/dashboard.rs"]
reviewed_version: 0.4.1-dev.1
last_reviewed: 2026-12-25
source_digest: 50b34a0be0943f3b125ac2b570d3d3aedebeaf7850c1d1f2f3e533266a29acaf
review_note: 核对来源匹配、脱敏顺序和 TSV 持久化。
---

# 按来源控制弹窗

## 职责与入口

[Rules](../../src/apps.rs) 以应用标识匹配规则，忽略 ASCII 大小写。`CATALOG` 给已知标识提供显示名。`observe` 忽略空值、超过 512 字节、控制字符及保留的 `PulseBridge`，`apply` 对无法登记的来源放行。

## 流程与限制

`blocked` 优先阻止桌面显示。模式 0 保留原文，1 替换正文，2 同时替换标题和正文。处理发生在桌面显示前，手机仍照常产生通知。`apps.tsv` 逐行存 ID、on/off、模式和可选图标。默认开启且无定制的来源省略；非法模式回到 0。图标保存为缩放后 48×48 像素的十六进制数据，不保留文件路径。修改列顺序时兼容旧文件。

## 验证与演进

`0.4.1-dev.1` 基线：`cargo test --locked --bin PulseBridge apps::tests` 检查精确匹配、脱敏和图标往返。另在空闲桌面运行[设置测试](../../tools/app_settings_test.py)，核对屏蔽、恢复与自定义图标。
