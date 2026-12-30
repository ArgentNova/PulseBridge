---
id: CF-20261230-4WTCX3
title: 主窗口改版为卡片式仪表盘
features:
  - ui
related_changes: []
reverts: []
---
# 主窗口改版为卡片式仪表盘

按参考图统一主窗口视觉风格：浅色背景、无边框圆角卡片、柔和阴影和图标导航，只展示真实数据。根据试用截图反馈移除设备页右侧概览栏，当前设备改用浅主题色，摘要下方留白。

## 结果

- 主窗口默认尺寸调整为 880×680 逻辑像素（125% 缩放时为 1100×850 像素），并限制在主屏幕工作区内。
- 导航默认收起；矮窗口压缩导航间距，窄媒体卡片把曲目信息移到标题位置，避免重叠。
- 配对入口移到左侧圆形「+」，首次使用提示、教程和多语言指南同步更新。
- UI 脚本和离屏媒体测试改用新布局坐标，保留原有断言目的。

## 验证范围

在独立桌面上使用带图标的本地 Release 构建和模拟数据，验证三套主题的浅色设备卡、宽窗通知开关、设备翻页、底部留白、应用设置和更新操作。`ui_test.py`、`app_settings_test.py`、`updates_test.py` 和 `icon_test.py` 均通过。桌面为 125% 缩放，小窗口通过调整客户区尺寸验证。未运行真机 `reconnect_test.py`，未覆盖仓库的 `dist`。四种语言的 README 共用本次模拟测试生成的主窗口、配对教程、应用管理和主题截图。

## Revision

根据用户试用截图移除设备页右侧概览、保留宽窗弹窗快捷开关，调整设备卡底色和底部间距

## Verification
Default size 880x680, single-column dashboard, theme tint, switch, paging, three themes, high-DPI constrained layouts via resizing at 125%. No hardware reconnect test or physical 400% DPI test. README refreshed with simulated data only.
- test: build.ps1 test after README refresh: 69 passed, 4 ignored, 0 failed. Includes default and constrained dashboard bounds, media dispatch and update actions.
- clippy: build.ps1 clippy and git diff --check passed
- native: Code unchanged since 2c78eb62. Verified matching script hashes and prior 120 DPI isolated desktop results under target/dashboard-880: ui_test, app_settings_test, updates_test, compact exit 0; 1100x850 default client on screen and after restore. Tiny dashboard captures under target/dashboard-880/target.
- build: Previously tested Release and embedded icon_test passed. Rechecked SHA256 B0E817DACF53B4AE5A126605013B0BA462FF6D067A63DE659249C1F36786621D
- docs: Four localized READMEs plus Chinese guide: 64 local references resolved; Pillow verified all 6 PNG files. Visually inspected dashboard, app rules, pairing tutorial and themes from the synthetic UI run.
- Human-authorized review round 4 (5abd0983a67f305b71cae26c4d6642f1c08ed02ee03afece8f28b054002267da): User approved one additional independent review of this exact snapshot
- Human-authorized review round 5 (d7983025b7b21b2245b57e889569083085c7888cba6bf55b5e5d7aac26eea024): 用户明确批准含四语 README 和模拟截图的此快照进入额外一轮独立复审
- spec (5): 第5轮只读复审，未发现阻塞项。已核对修订需求、设计、变更单、设备身份 ADR、21 个基线补丁、相关调用方、四语 README、指南及模拟截图。880×680 默认尺寸、单列布局、三主题浅色设备卡、底部留白、导航、筛选分页、弹窗开关及设置页符合修订要求。上轮极矮窗口媒体、规则入口、更新按钮和窄窗摘要阻塞均已修正。隔离桌面四项验证退出码均为 0，截图与日志支持 125% 缩放下的验收；本快照通过 context.json 记录的代码未变及构建哈希复用桌面证据。未自行运行应用、脚本、测试或蓝牙探针，未验证真机重连及物理 400% DPI。仍有窄窗反馈、媒体命中和重连测试适配问题。
  - warning: src/view/dashboard.rs:221–229,248–263,844–869；src/apps.rs:358–361；src/main.rs:193–203: 保存失败、全局弹窗关闭或更新失败的关键反馈可能完全被省略，用户无法判断操作是否成功。
  - warning: src/view/dashboard.rs:271–275,361–366,398–416；src/diagnostics/tests.rs:525–542: 音量读数与减音量操作区重叠，点击读数可能意外降低手机音量。
  - warning: tools/reconnect_test.py:46–59,67–74；src/view.rs:473–480: 已成功连接的设备可能被重连脚本误判为超时；本轮没有真机验证覆盖此路径。
- code (5): 第5轮只读复审。核对修订后的变更单、需求、设计、21个基线补丁、源码及调用方、四语 README、中文指南、模拟截图和桌面验证日志。默认 880×680、单列浅色设备卡、三套主题、分页及宽窗弹窗开关与修订要求一致。上轮极矮窗口媒体和更新操作越界、窄窗规则摘要及桌面证据缺失已有对应修复或验证。仍发现窄窗保存失败提示被截断、真机重连测试未使用实际仪表盘缩放、模拟实例与正式实例窗口识别未完全隔离。桌面记录来自 120 DPI 隔离环境，按统一材料复用代码未变的先前构建；未独立运行应用、脚本、测试或蓝牙探针，未验证真机重连及物理 400% DPI。
  - warning: src/view/dashboard.rs:221–229,248–263,812–819；src/apps.rs:346–362: 用户能看到规则已切换，却看不到保存失败，重启后可能恢复允许弹窗或完整内容的旧规则。全局弹窗已关闭的提示也会被相同布局隐藏。
  - warning: tools/reconnect_test.py:46–59,67–74；src/view.rs:473–480；src/view/dashboard.rs:255–256: 即使手机已连接，测试也可能持续读取错误位置，最终在 50 秒后误报未观察到连接状态。
  - warning: src/main.rs:964–981；tools/ui_test.py:17–18,105–116,385–387；tools/updates_test.py:17–26: 重复启动可能恢复并激活错误实例；若正式实例在脚本启动检查之后出现，模拟测试也可能将点击、设置切换或退出命令发给正式窗口。

## Revision

用户确认按试用版发布 v0.6.0，仅同步版本号、离线指南与中英文发布说明，保留已验收的界面与功能。

## Verification
v0.6.0 preserves the accepted UI and functionality. User accepted existing warnings (very narrow status and volume layout, reduced-scale reconnect test, same-desktop test instance identification). No hardware reconnect or physical 400% DPI test.
- test: v0.6.0 build.ps1 test: 69 passed, 4 ignored, 0 failed
- clippy: build.ps1 clippy and git diff --check passed
- native: No src, tools or build script changes since 211bbad. Reused previous 120 DPI isolated desktop evidence for ui_test, app_settings_test, updates_test and compact, without running probes or restarting the application.
- build: Isolated v0.6.0 build.ps1 release and icon_test passed. ZIP CRC, 2 AMD64 PE files, version string, guide and license matched, SHA256SUMS created in target/publish-060-rc1/build.
- docs: Three release bullets within updater length limit; bilingual notes and v0.6.0 offline guide. Four READMEs and screenshots unchanged from reviewed commit.
- Human-authorized review round 4 (5abd0983a67f305b71cae26c4d6642f1c08ed02ee03afece8f28b054002267da): User approved one additional independent review of this exact snapshot
- Human-authorized review round 5 (d7983025b7b21b2245b57e889569083085c7888cba6bf55b5e5d7aac26eea024): 用户明确批准含四语 README 和模拟截图的此快照进入额外一轮独立复审
- Human-authorized review round 6 (d7be7ac89b3b849861fe4d9b4f8c7548b43801c9efc37c66cbd155d02725de86): User approved one independent review of the verified v0.6.0 snapshot before publication.
- spec (6): 第6轮只读增量复审，未发现新增阻塞项。版本清单、锁文件及离线指南统一为 0.6.0，候选包名称、校验文件和三条更新摘要符合更新器契约。第5轮界面验收及用户接受的已知警告仍适用。验证记录为69项通过、4项忽略；未自行运行测试、重算哈希或验证线上发布。
  - warning: user-guide/releases/v0.6.0.md:9,19；src/main.rs:689–703,1002: 中英文发布说明建议的手动拉宽操作不可用。
  - suggestion: user-guide/releases/v0.6.0.md:5,19；docs/capyflow/changes/2026/12/CF-20261229-B7AZ2T-remove-notification-backdrop.md:9–11: 容易被理解为仅移除了卡片投影，未准确说明桌面不再变暗。
- code (6): 第6轮只读复审，未发现新增阻塞项。版本、锁文件、离线指南、候选包文件名和校验清单一致，发布说明符合更新器解析契约，升级不改变偏好存储。第5轮修复及用户接受的四类警告仍适用。依据提供的验证记录，未独立运行测试、重算 ZIP 哈希或验证线上发布。
  - suggestion: user-guide/releases/v0.6.0.md:5；src/view/dashboard.rs:529–558,1068–1075: 窄窗用户可能找不到暂停弹窗的入口。
