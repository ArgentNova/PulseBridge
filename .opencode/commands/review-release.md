---
description: 独立复查上一个可达正式版至当前候选提交的变化
agent: reviewer
subagent: true
---

评审上一个可达稳定版（按版本号选择）至 HEAD 的发布差异，逐一复查全部模块和发布清单。如基线标签并非上个正式版、工作树不干净、命令失败或输出截断，报告 INCOMPLETE。附加要求：$ARGUMENTS

!`python tools/review.py --release-diff`
