---
id: diagnostics
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# diagnostics

## Confirmed requirements

运行统计保存在本地，导出由用户主动触发；报告不包含通知原文、应用来源、设备标识或密钥。

## Observed behavior

导出采用 schema 2；本次统计和历史聚合的口径不同。

Source: src/diagnostics.rs; src/diagnostics/report.rs; src/diagnostics/tests/export.rs
