---
id: notifications
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# notifications

## Confirmed requirements

本地接收和显示通知，暂停弹窗不停止接收。点击符合条件的真实微信通知只打开本地客户端，不传递消息或联系人信息，也不改变手机通知。

## Observed behavior

锁屏与重连会隐藏预览，单次微信唤醒请求在后台执行。

Source: src/main.rs; src/view/glass.rs; src/wechat.rs
