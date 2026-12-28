---
id: updates
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# updates

## Confirmed requirements

用户可以手动检查更新，也可关闭自动检查；只提示可用正式版，不自动执行下载。更新检查不发送通知内容或设备标识。

## Observed behavior

本地偏好记录已跳过及暂缓的版本；网络失败与已是最新分别处理。

Source: src/updates.rs; src/updates/github.rs
