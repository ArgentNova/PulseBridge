---
id: app-rules
baseline:
  source: existing-project
  commit: 78a55c4b266d0e860b45649c1b96b766a123e039
---
# app-rules

## Confirmed requirements

用户可以按应用屏蔽弹窗或限制展示内容。应用来源和图标不随诊断报告导出。

## Observed behavior

apps.tsv 保存非默认规则与自定义图标。

Source: src/apps.rs; src/main.rs
