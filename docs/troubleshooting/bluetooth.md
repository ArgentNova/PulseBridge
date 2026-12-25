# BLE-001 长时间离线后需要人工恢复

状态：未解决 · 2026-12-25 · `0.4.1-dev.1` · Windows 11 x64 / Realtek Bluetooth Adapter。[日志说明](../modules/bluetooth.md#diagnosis) · [验证步骤](../modules/bluetooth.md#testing) · [候选方案](../proposals/0001-bluetooth-recovery.md)

## 实测：长时间不可达，手动开关 Windows 蓝牙后恢复

以下是开发版同一次运行的节选，时间已换算为本地时间。启动时手机已不可达，不能据此推断用户离开的确切时刻。手动重连和在手机上点电脑名称均未恢复。642 次辅助广播的起止采样均为 `GATT=Created solicitation=Started error=0`，不能据此认定空中广播失败或归因于驱动。

```text
13:12:31.393 start 0.4.1-dev.1
13:12:31.402 open by-id
13:12:33.181 GATT=Created solicitation=Started error=0
13:12:33.181 discover fresh=true ble=false retries=0
13:12:33.185 picker background
13:12:33.185 retry stage=discover ble=false delay=1s reason=unreachable
... 省略重复尝试 ...
18:54:16.812 rebuild attachment
18:54:16.815 open by-id
18:54:16.848 discover fresh=true ble=true retries=1287
18:54:17.093 retry stage=discover ble=false delay=15s reason=unreachable
18:54:23.126 discover fresh=true ble=true retries=1288
18:54:25.888 ready DS+NS
```

**可以得出三个结论：**

1. 已知设备直接打开路径确实生效。这次运行到第二次就绪的统计中，有 1,294 条 `discover`、0 次前台枚举、1 次后台刷新请求。`discover` 统计的是订阅尝试入口，单轮内部可能发出多个 Windows 请求。
2. `18:54:17.093` 计划等 15 秒，约 6.03 秒后就开始下一轮，符合提前结束等待的路径。从最后一次 `ble=true` 的发现记录到 `Ready` 用时 **2.762 秒**。这段时间不包括手机返回至系统接通所花的时间。
3. 实测人员确认仍需手动重启 Windows 蓝牙。因此本次记为**人工干预后恢复**。即使日志没有 `radio` 关闭记录，用户也可能在两次检查之间完成开关。仅凭这些日志无法判定是驱动、Windows 会话、广播调度还是手机侧行为所致。

同一次运行还有另一个故障，值得分开看：

```text
19:00:22.674 retry stage=listen ble=false delay=1s reason=other
19:00:25.156 discover fresh=true ble=true retries=0
19:00:26.774 retry stage=discover ble=true delay=1s reason=service-missing
19:00:27.781 retry stage=discover ble=true delay=2s reason=service-missing
19:00:29.860 retry stage=discover ble=true delay=4s reason=service-missing
19:00:33.876 retry stage=discover ble=true delay=8s reason=service-missing
19:00:42.656 ready DS+NS
```

这次从监听失败至再次就绪为 **19.982 秒**。后四次失败时 `ble=true`，排查重点应放在服务查询结果、授权和缓存。只有在补充实验后，才能判断缩短这类错误的退避是否有效。这个改动无法直接解决长时间 `ble=false` 的故障。
