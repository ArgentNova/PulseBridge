---
description: 另起只读子会话，手动复核当前工作区（不生成提交凭据）
agent: reviewer
subagent: true
---

复核下方工作区补丁。材料生成失败、差异为空或缺少末尾 END OF REVIEW MATERIAL 时报告 INCOMPLETE，不自行扩大范围。附加要求：$ARGUMENTS

!`python tools/review.py --manual-diff`
