---
description: 独立核对当前实现文档与源码
agent: reviewer
subagent: true
---

这是文档现状审核，无需补丁。用附带的索引、模块文档和源码逐一核对参数、状态、流程顺序。区分假设、历史和实测，列出未覆盖项。范围（默认全部）：$ARGUMENTS

!`python tools/review.py --module-context`
