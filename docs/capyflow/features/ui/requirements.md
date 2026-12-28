---
id: ui
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# ui

## Confirmed requirements

Windows 原生界面提供设备、通知和偏好控制，并保留键盘操作和系统缩放支持。

## Observed behavior

主题及动画偏好由界面层读取；绘制路径不执行蓝牙调用。

Source: src/main.rs; src/view.rs; src/view/dashboard.rs
