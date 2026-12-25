# PulseBridge 开发约定

作用于整个仓库。Reviewer 只读，遵守[评审规范](docs/development/code-review.md)，跳过以下开发者操作，禁止递归评审。只读咨询不触发验收。

1. **开始前**：看 `git status -sb`，保留用户改动。读[索引](docs/INDEX.md)、涉及模块和已知问题，对照当前源码。冲突时说明差异，别把草案、旧版本或未经真机验证的猜想写成现状。
2. **开发**：小范围修改并补测试。按[文档流程](docs/development/documentation.md)核对所有受影响模块，包括关联文件；更新正文或逐模块说明无需修改的理由。禁止只刷新日期或摘要。
3. **交付前自动评审**：任何文件改动完成后，主 Agent 无需用户再次提醒，必须执行 `powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Goal "原始需求及约束的脱敏摘要"`。默认 Full 自动运行独立只读 OpenCode 会话。不要同时再派一个 Reviewer。按[风险分级](docs/development/code-review.md)处理 P0/P1，修复后重跑 Full，在 `-Goal` 补充上轮问题和本轮修改。最多两轮自动修复；有争议或仍失败则停下报告。通过后记录非阻塞项并结束，不为清空 P2/P3 或建议继续自动修复。禁止自己批准、跳过钩子或伪造结果。无法运行时标明 `NOT REVIEWED` 和阻塞原因。
4. **交付**：列明改动、文档影响、测试与未验证项、独立评审会话 ID、结论和遗留风险。提交前检查完整差异，未经授权不提交、推送、合并、创建标签或发布。遵循[工作流](docs/development/workflow.md)与[发布清单](docs/development/release.md)。
5. **运行边界**：保持通知本地直连，不自动切换系统蓝牙、删除配对、换连其他手机；不记录或发送用户通知、设备 ID、密钥。主程序运行时不执行主动蓝牙探针或会重启应用的 UI 脚本。长期验证期间不覆盖 `dist`。评审材料只用项目文件和脱敏测试结果。
