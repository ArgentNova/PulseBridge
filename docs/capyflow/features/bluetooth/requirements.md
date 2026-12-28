---
id: bluetooth
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# bluetooth

## Confirmed requirements

通过 Windows BLE 与已配对 iPhone 本地直连；不自动切换系统蓝牙、删除配对或换连其他手机。通知通道订阅成功后才标记通知就绪并记住目标。

## Observed behavior

已知目标会走按 ID 打开的路径，后台设备列表刷新不替换当前目标。

Source: src/connection.rs; src/ble.rs

## Open questions

BLE-001 的长时间离线自动恢复仍缺少真机验证，原因未确定。
