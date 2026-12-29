---
id: CF-20261229-B7AZ2T
title: 移除通知弹窗的屏幕遮罩
features:
  - ui
related_changes: []
reverts: []
---
# 移除通知弹窗的屏幕遮罩

原先的黑色分层窗口覆盖主屏幕工作区，通知停留期间持续压暗桌面。移除该窗口及其独立动画后，真实通知和测试预览都只绘制卡片。保留卡片的 350 ms 入场、180 ms 退出、连续替换、减少动画偏好和焦点处理。

`build.ps1 test`：69 项通过，4 项依赖外部环境的测试按原配置忽略。UI 脚本改为检查遮罩窗口不存在，动画采样 CSV 移除 `mask_alpha` 列。使用模拟坐标验证采样逻辑，并只读确认新断言能检测旧版的隐藏遮罩。主程序运行期间未执行会重启实例的完整 UI 脚本，修复版的桌面视觉效果仍待实测。

## Verification
Removed work-area overlay and independent animation; card behavior covered by offline animation, reversal and hit tests. Original hidden backdrop detected, absent in isolated build. No live desktop test or full UI script: existing instance left running.
- test: build.ps1 test (cargo test --locked): 69 passed, 4 ignored, 0 failed.
- build: cargo build --locked --offline --bin PulseBridge --target-dir target/no-backdrop. Compared both EXEs: new retains Preview and UpdateLayeredWindow, drops Backdrop and SetLayeredWindowAttributes.
- regression: Python compile of tools/ui_test.py; read-only check detected existing hidden old backdrop. Synthetic preview_path checked burst, exit, reduced motion and four-column frames.
- quality: rustfmt --check for changed Rust files, git diff --check, capyflow docs check.
