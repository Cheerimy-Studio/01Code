# 01Code

轻量的桌面 AI 编码客户端，Rust + egui 原生绘制，内置 Agent 工具桥，不依赖额外运行时。

当前版本为 **1.0.1-Opensource**，仅支持 Windows x86_64。

## 使用

1. 打开「设置」，填写服务商提供的 OpenAI 兼容 API 地址（例如 https://example.com/v1）并保存。
2. 输入 API Key，点击「连接」。模型列表和聊天分别使用 /v1/models 与 /v1/chat/completions。也可以直接使用已安装的模型插件。
3. 在输入框右下角选择模型与思考强度，左下角选择访问模式，然后描述任务。

开源版不包含专用协议、设备登录和云盘。凭据按 API 地址单独存入系统凭据管理器。首次使用此版需要重新输入 API Key，已有会话和工作区可继续使用。

## 更新

**-Official** 为官方版，**-Opensource** 为开源版。设置里的国内与国际来源分别对应 Gitee 和 GitHub，两者均只查找当前发行版的正式版本。旧版不区分发行版，首次使用开源版请直接下载带 -Opensource 后缀的 ZIP。公开仓库和各标签的源码均为开源版。

## 内置 Agent

- **回合循环**：用户输入 → 模型流式回复 → 工具批次 → 工具结果回填 → 再次请求，最多 12 个工具步。
- **提示词风格**：模型弹层底部可切换「标准工具」与「扮演工具」。标准版走原生 function calling；扮演版用沙盒游戏规则包装同一套工具，兼容不支持原生 tools 的模型。
- **文件与命令**：`read_file`、`write_file`、`replace_in_file`、`list_files`、`search_files`、`run_command`。精确替换必须只匹配一次；读写文件默认限制在工作区内。
- **计划**：`set_plan` 创建 3–8 步任务计划，顶部显示进度，多轮之间保留。
- **工作区**：侧栏「工作区」右侧 `+` 新建项目时必须选择一个文件夹作为工作目录，会话按工作区分组，切换会话时工作目录随之切换。
- **插件与技能**：侧栏「能力」页管理扩展。
  - **技能**：带 `SKILL.md`（可选 `skill.json`）的本地提示词插件，支持文件夹/ZIP 安装、新建、搜索、启用、卸载与配置界面。官方技能托管在仓库 `skills/`，从「官方市场」下载。
  - **插件**：`plugin.json` 声明的模型通道（`kind: provider`），模型以 `定义域/模型名` 命名并按前缀路由，API Key 存系统凭据管理器。官方插件托管在仓库 `plugins/`，在「官方市场」按需下载启用。
  - **官方市场**：国内版从 Gitee、国际版从 GitHub 拉取官方目录；本地 `data/` 中的配置、凭据与启停状态不会被覆盖。
  - **FreeAIControl**：`kind: fai`，Capy / Ptero 通道的本机前置网关，随包发布，面板负责起停、端口、本机密钥与工作目录挂载。
  - **Capy 通道**：打开 Capy 登录页，粘贴浏览器里的 `__client` Cookie 即完成授权，支持多账户。模型上下文从上游实时拉取；带 `-ads` 的模型在模型选择器与详情页带 `AD` 徽章。
  - **Ptero Guest 通道**：ptero.pro 游客免费模型通道，依赖 FreeAIControl；模型清单自动同步，游客 Key 自动领取与复用；在本机 `127.0.0.1:8789/mcp` 提供 MCP 服务。
  - **ClashCore**：`kind: clash`，只管插件出口：可选所有插件或指定插件走本机混合端口，自定义 API 请求始终直连；支持 Clash/Mihomo YAML 与 Base64 分享链接，面板可一键检测本机内核与代理端口。启用 `-ads` 模型时需要 ClashCore。
  - 接口与字段说明见 [`docs/PLUGIN_API.md`](docs/PLUGIN_API.md)。
- **网页**：`web_fetch` 抓取页面并提取正文；`browser` 通过 Chrome DevTools Protocol 操控本机 Chrome/Edge，支持打开、读取、点击、输入、按键、截图与脚本执行，默认无头。
- **并行**：同一批只读工具会并行执行，结果按调用顺序回填。
- **审批**：普通模式在修改文件、执行命令或网页交互前询问；自主模式在执行命令或网页脚本前询问；完全访问不再询问，并允许访问工作区外的路径。
- **停止**：执行中的方形按钮会中断流式读取、审批等待或后续工具批次；已完成的文件修改不会回滚。
- **会话历史**：UI 记录与 Agent 上下文分别持久化，重启后可继续同一会话。

## 渲染

- 启动时启用 Per-Monitor v2 DPI 感知，多显示器混合缩放下按各自缩放渲染。
- 默认渲染后端为 wgpu（Windows 走 DX12），无显卡时使用系统自带的 WARP 软件光栅器。
- 需要切回旧后端时设环境变量 `C01_RENDERER=glow`，或在 `config.json` 写 `render.backend`。

## 安全

- 远程凭据只保存到系统凭据管理器；旧版配置中的明文 `token` / `ws_url` 会在启动时清理。
- API 地址只允许 HTTPS；本地回环地址允许 HTTP，便于联调。
- 普通/自主模式的文件工具限制在工作区内，路径会先规范化并校验；`..`、符号链接和绝对路径都不能绕过。
- 完全访问会跳过路径与审批限制，仅在可信本地环境使用。Shell 命令以当前用户权限执行，不是系统沙箱。
- 浏览器 `eval` 可执行任意网页脚本，普通/自主模式会要求审批；浏览器使用独立 profile，退出客户端时结束由本客户端启动的浏览器进程。
- 技能指令会进入系统提示词并发送到模型服务；只安装可信来源的技能。插件凭据只存系统凭据管理器，并且只发送给 `provider.base_url` 指向的主机。
- 模型返回 401 时客户端提示重新配置 API Key；不会把凭据写入日志或对话历史。

## 数据目录

配置、UI 历史、Agent 上下文与默认工作区都在**软件目录**下，整个文件夹拷走即迁移：

- `data/`：配置、历史、记忆、浏览器 profile
- `workspace/`：默认工作区
- `plugins/`、`skills/`、`fai/`、`clash/`：插件、技能、前置网关与可选内核

软件目录不可写（例如装在 `Program Files`）时自动回退 `%APPDATA%/01Code`。

主要文件：

- `config.json`：模型、访问模式、思考强度、API 地址；不含明文凭据
- `history.json`：UI 对话记录，保留最近 100 个会话
- `agent-history.json`：Agent 对话上下文，上限约 8 MiB，按会话保留最近 200 条消息
- `workspace/browser-shots/`：浏览器截图
- `browser-profile/`：浏览器 Skill 的独立 profile

设置 `CODING01_HOME` 可以指定独立数据目录。

## 构建

```bash
cd apps/client
cargo build --release --locked
cargo test --locked

# 真机联调（需要系统凭据中已保存 API Key，默认忽略）
cargo test live_agent_turn -- --ignored --nocapture
cargo test live_models -- --ignored --nocapture
```

浏览器 Skill 需要本机安装 Chrome 或 Edge。Windows 发布产物为 `target/release/coding01.exe`。

完整发布包（含 `fai/`，不含 `plugins/`、`skills/`）由 `apps/client/scripts/package.ps1` 生成：

```
cd apps/client
./scripts/package.ps1             # 构建 + 打包，产物在 dist/01Code-<版本>-Opensource-windows-x86_64.zip
./scripts/package.ps1 -SkipBuild  # 复用已有 release 构建
```

打包只带程序本体与 `fai/` 运行时；`data/`、`plugins/`、`skills/` 不进入发布包，官方插件与技能由「官方市场」按需下载。

模型能力、计费与上游可用性由所连接的服务商决定。

开源标签需匹配 Cargo 版本号，例如 v1.0.1-Opensource。推送标签仅构建和验证。需要从 CI 发布时，在对应开源标签上手动运行 Release 工作流。流程仅创建新发行页，不覆盖已有附件。
