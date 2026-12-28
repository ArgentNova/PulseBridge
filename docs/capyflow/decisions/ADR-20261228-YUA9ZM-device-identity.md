---
id: ADR-20261228-YUA9ZM
title: 按 Windows 设备 ID 选择 iPhone
supersedes: []
---
# 按 Windows 设备 ID 选择 iPhone

原 ADR 0001（基线 829919a，事后补录）：手机可同名、改名，枚举顺序会变化，因此使用 Windows 设备 ID 而非名称或顺序。已有目标时仅尝试该 ID；无目标且只有一台候选时允许自动选择；订阅成功后才保存。重新配对导致 ID 变化时由用户重选。该方案降低误连风险，代价是目标失效时不能自动换机。
