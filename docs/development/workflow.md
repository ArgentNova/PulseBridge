# 开发工作流

## 第一次使用

要求 Git 2.36+、Python 3.10+、Windows PowerShell、Rust（含 rustfmt、Clippy，支持本项目便携工具链）和已配置模型的 OpenCode V2 CLI。

Python 3.11 及以上内置 TOML 解析器。若用 Python 3.10，先在钩子使用的环境中运行 `python -m pip install tomli`。检查器不会自动安装依赖。

先审阅仓库里的脚本与 Agent 权限。在可信仓库根目录执行一次：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/setup-hooks.ps1 -EnableReview
```

这会为当前克隆设置 `core.hooksPath=.githooks` 和 `pulsebridge.autoReview=true`，遇到已有钩子先停止。写入、核对或自检失败时脚本会尝试恢复本次修改的本地配置，回滚失败时列出需手动检查的键。新克隆需单独启用。停用时确认配置仍属于本项目，再分别 `git config --local --unset core.hooksPath` 和 `git config --local --unset pulsebridge.autoReview`。Git for Windows 需要能在钩子环境中找到 Python 和 OpenCode。

本项目以 Windows 为验收平台。安装脚本不修改仓库文件权限；在要求可执行位的平台上，缺少权限时会停止。首次将两个钩子纳入 Git 时，维护者应在获得暂存授权后用 `git add --chmod=+x .githooks/pre-commit .githooks/pre-push`，再用 `git ls-files --stage .githooks` 确认模式均为 `100755`。文件模式也计入树 ID，暂存后重新运行 Full。

**数据边界**：Full 和提交兜底会把变更文件的文本差异、需求摘要、测试摘要和相关源码、文档发给本机 OpenCode CLI 配置的模型，产生额外调用费用。CLI 默认模型可能与桌面会话不同。先检查 `git status -uall`，隔离私密文件、无关变更、日志与密钥。文件名筛选无法识别允许文件内的敏感内容。只对可信分支执行脚本、Agent 和命令。Reviewer 禁用全部工具，包括工作区读取。脚本从候选 Git 快照取出符合路径和类型限制的上下文，按模块映射补充相关源码；未被忽略的新项目文件也属于工作区候选。评审报告保存在本地 Git 目录和 OpenCode 会话，公开前脱敏。

## 五层约束

| 层 | 入口 | 作用及局限 |
|---|---|---|
| 项目指令 | [AGENTS.md](../../AGENTS.md)，Claude、Gemini、Copilot、Cursor 轻量入口 | 规定上下文、边界和交付；取决于客户端支持 |
| 统一流程 | [verify.ps1](../../tools/verify.ps1)、[文档审核](documentation.md) | 完成开发后由主 Agent 自动调用 Full；不会监听每次保存或每次聊天结束 |
| 本地 Git | [pre-commit](../../.githooks/pre-commit)、[pre-push](../../.githooks/pre-push) | 复用范围一致的通过记录，拒绝被否决或未完成验收的候选。缺评审时自动补审；推送按实际引用核对文档，阻止直接更新或删除 main。本地可绕过 |
| GitHub | [CI](../../.github/workflows/ci.yml)、[规则集](../../.github/main-ruleset.json) | PR 与 main 推送验证 Rust 和文档。对 PR 同时核对目标分支与开发分支的树 ID；需在远端启用规则集才能强制合并检查 |
| 独立评审 | [reviewer](../../.opencode/agents/reviewer.md)、[标准](code-review.md) | 另起上下文，复核需求、行为、回归、测试和文档；维护者判断意见和真机结论 |

## 一次任务怎样走

1. 在最新 main 上开短分支，例如 `fix/reconnect`。按[索引](../INDEX.md)定位源码、测试和已知问题。修改后把实现、测试与模块文档放进同一变更。
2. 开发中可用 `powershell -File tools/verify.ps1 -Mode Docs` 或 `-Mode Quick`。前者只查文档，后者增加格式、Rust 单测和工作流测试。`-Mode CI` 供无人值守环境运行 Rust 与工作流测试，文档由独立任务检查。都不能宣称完成独立评审。
3. 开发完成后执行默认验收：

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1 -Goal "本次需求和关键约束"
   ```

   Full 默认比较 HEAD 与工作区。没有差异时以 `NOT REVIEWED` 失败退出。已提交的改动应明确指定比较起点，例如用 `-Base HEAD~1` 看最近一次普通提交，或用 `-Base origin/main` 覆盖整个 PR。只需要验证干净工作树时可用 Quick。

   Full 和 Release 每次新建空的 Cargo 构建目录，测试、Clippy、调试构建仅在本轮共用，结束时清理。即使文件修改时间没有变，也不会沿用上一轮的测试程序。代价是需要重新编译依赖；日常 Quick 可复用缓存。验收期间请避免其他进程修改源码。

   测试前记录 HEAD、基线、候选树和本轮编号，测试后和评审结束时复核。测试全部成功后由 [review.py](../../tools/review.py) 调用 `opencode run --agent reviewer --format json`，不继续或复制旧会话。优先发送完整材料，不设固定字节上限。每次 CLI 调用限时 600 秒。PNG、ICO、SVG 在补丁和附录中都只列出路径、类型和 Git 对象信息，图片内容需另行验证。脚本按文件精确选取两端的文本对象再生成差异，避免目录与文件互换时递归包含图片。无法解码或材料含空字节时阻止发送。

   Release 和改动 `docs/reviews/vX.Y.Z.json` 的 PR 均附全部模块和工作流上下文，便于核对未改动模块的审核结论。两者的差异基线仍分别为上一正式版与 PR 目标分支。

   自动评审仅在 CLI 明确返回 `ContextOverflowError` 且未输出评审内容时，按 Git 文件顺序对半拆分，每批新建只读会话，附完整路径清单、本批差异和相关上下文。需要审核全部模块时，将各模块与工作流上下文分配到各批。此过程可能增加调用费用。所有批次须连续覆盖完整范围且逐批通过，本地记录保留各批会话及原始结论，PR 引用最后一批会话的短编号。单文件仍超限、其他调用错误、结论不明确或快照变化时停止。主 Agent 判断意见，修复后重新执行 Full；最多两轮自动修复。`NOT REVIEWED`、`INCOMPLETE` 和未解决的 P0/P1 均不得交付为通过。

   复审时在 `-Goal` 保留原始需求，补充上轮问题和本轮修改的脱敏摘要。独立会话不读取上轮聊天或报告。它按[评审规范](code-review.md)检查完整差异，重点看修复和回归。通过后列出剩余风险并结束；维护者可记录接受低概率风险的理由和复查条件。仅有非阻塞项时无需再送审。后续若实际修改文件，仍需为新快照执行 Full。
4. 经授权后提交。若主 Agent 遗漏 Full，`pre-commit` 对暂存树检查文档并自动补审，未提供测试证据时会明示；不代替 Full。部分暂存导致工作树与暂存树不一致且无对应凭据时，先隔离修改，避免评错内容。禁止为了消除差异直接暂存所有文件。缓存仅供本地减少重复调用，可被本机用户改写。
5. PR 在与最新目标分支同步后，用 `-Base origin/main`（按实际目标调整）重跑 Full。在 PR 模板粘贴完整的 `Review: PASS <基线树 ID> <候选树 ID> <报告短编号>`，附脱敏结论和测试记录。树 ID 表示整份文件快照。CI 根据 PR 事件中的 base 和 head 提交计算两端的树 ID，用合并结果查文档及构建。任一端内容变化都要重新评审、更新声明。只审最后一次提交的记录无法覆盖不同起点的多提交 PR。声明可被手填，**不能证明模型实际执行**。维护者复核证据、工作流和检查脚本本身，解决讨论后合并。GitHub 不使用你的模型密钥。

## 合并到 main 前的用户验收

新功能必须先在独立分支完成开发和 Full 验收。向用户提供该分支的测试版、测试步骤和未验证项，保留分支等待用户亲自测试。有反馈时在同一分支调整，重新运行 Full，再交用户复测。若待合并的功能有变化，需对新版重新确认。

只有用户确认最终版本测试通过并明确同意合并，才可将该分支合并到 `main`。自动测试、独立评审和 CI 通过均不能代替用户验收或合并授权。未收到确认时保持分支独立，禁止自动合并。提交、推送、打标签和发布仍分别遵守授权要求。

## 查看评审记录和处理失败

`git rev-parse --path-format=absolute --git-common-dir` 指向当前克隆的公共 Git 目录。其中 `pulsebridge-reviews/` 保存所有关联工作树共用的候选锁、状态和报告。每轮报告单独保存，`verification` 表示统一入口提供了测试证据，`review-only` 表示只做了提交补审。启动 Full 会让旧通过记录失效，保留历史报告。Full 和钩子都会检查新旧格式的否决报告，包括仍在磁盘上的旧工作树私有目录，即使 `.state` 丢失或写入中断也会拦截。不同克隆不共享记录。若异常退出遗留 `.lock` 目录，先核实相关工作树均无评审进行，再由维护者清理该空锁目录，保留报告并重新验收。

| 状态 | 提交时的处理 |
|---|---|
| `pending` / `incomplete` | 测试中、测试失败或评审材料不足。阻止提交；无未决调用时，查明原因后重跑 Full |
| 存在 `.inflight` | 模型调用或报告写入结果未确认。跨工作树阻止重试和提交，须由维护者核实 |
| `rejected` | 同一候选树禁止补审、重试或更换基线申请通过。先解决问题；有争议先由维护者裁定并记录依据，再对更新后的内容执行 Full |
| `passed` | 仅复用本轮通过、基线和暂存树均匹配的报告。提交补审不生成 PR 声明 |

脚本在调用前创建 `.inflight`，将完整报告写入并同步到磁盘，再将文件改名为 `.json`、更新状态、输出报告。若 CLI 出错、超时或中途退出，维护者先确认进程已结束，再用文件名中的候选树 ID 对照 OpenCode 中的 `PulseBridge Review <前 12 位>` 会话和本地报告。若存在否决或无法确认结果，保留记录，解决问题后对更新的候选重新验收。只有维护者明确核实没有产生评审结论后，才可将对应的未决文件移入记录目录下的 `archive/`，记下依据后重跑 Full。禁止主 Agent 自行移走记录或沿用旧通过结论。

自动评审在仓库外的新临时目录启动，仅复制候选快照中的 Reviewer 定义，拒绝含有上级项目配置或指令的路径。脚本核对定义摘要、CLI 返回的系统提示和权限，结束时释放该临时目录的文件监视。修改 Reviewer 定义需人工检查后同步 `tools/review.py` 的 `AGENT_SHA256`（UTF-8、换行统一为 LF、去除首尾空白）。前提是信任本机 OpenCode 服务、全局指令、插件和模型配置；CLI 仍会提供自身的系统信息。工作区指令文件若在差异中，仅作为待审补丁发送。

OpenCode 手动子会话：`/review`、`/review-module bluetooth`、`/review-docs`、`/review-release`。这些命令在当前项目启动，会继承项目指令，不生成提交凭据。模块和文档命令均附上全部模块源码与文档，由 Reviewer 根据参数聚焦检查。若客户端截断材料，按 INCOMPLETE 处理。发布范围见[发布清单](release.md)。另有只分析主动提供的脱敏报告的 [`/diagnose`](diagnostics.md)，不参与评审。

运行 `python -m unittest discover -s tools -p test_workflow.py` 可离线回归。Windows 端到端用例在临时仓库调用真实 PowerShell Full、Release 入口和 Git 钩子，以替身模拟 Cargo、模型和内层测试，覆盖特殊索引、同一时间戳下的等长修改、空差异、失败、否决、缓存、PR 范围、发布基线和模块审核记录。测试在临时仓库内构造并移除模拟版本记录，不依赖真实版本是否已发布。真实 Rust 测试和独立评审由外层 Full 执行。Windows CI 分别用 Python 3.10 加 `tomli` 和 Python 3.13 的标准库跑工作流测试；CI 安装工具链和依赖需要联网。

`pre-push` 测试把本地临时裸仓库当作远端，使用 `git push --dry-run` 检查多个引用。首次推送分支时，钩子从待推送提交与本地 `origin/main` 的共同祖先开始检查；已有分支从远端报告的旧提交开始。推送前先更新 `origin/main`，确保本地有相关历史。`v` 开头的标签按发布规则审核目标提交。删除普通分支不检查文档，更新或删除 `main` 一律拦截；同批任一引用失败会阻止整次推送。

## 启用 GitHub 保护

先将本工作流合到默认分支，确认两个 job 成功出现在 Actions。由管理员检查现有规则后，通过 Settings → Rules → Rulesets 导入 `.github/main-ruleset.json`，或在具备管理权限的 GitHub CLI 中首次执行：

```powershell
gh api --method POST repos/ArgentNova/PulseBridge/rulesets --input .github/main-ruleset.json
gh api repos/ArgentNova/PulseBridge/rules/branches/main
```

不要重复创建规则。核对 main 强制 PR、检查来源 GitHub Actions、分支最新、讨论已解决、禁止删除和强推。单人模式不强制第二名真人批准。规则集文件入库不会自动修改 GitHub 设置；仅在检查已成功注册后启用，以免锁住维护者。
