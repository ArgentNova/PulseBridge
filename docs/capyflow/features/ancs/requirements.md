---
id: ancs
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# ancs

## Confirmed requirements

只读取 iPhone 已共享的通知数据，不执行手机端通知操作。解析状态限定在单次订阅内；移除事件不得显示已取消的预览。

## Observed behavior

当前实现串行读取通知属性，并限制历史 UID 集合、待请求队列和属性长度。

Source: src/ancs.rs; src/ble.rs
