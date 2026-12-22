### 01Code

Lite AI Agent For 言灵中转.

连接言灵中转的桌面编码客户端，使用 Rust、egui 原生绘制，内置 Agent 工具桥，无需额外运行时。

当前版本：**1.0.0**。

## 开始使用

1. 启动客户端，点击“在浏览器中登录”，核对浏览器中的验证码并确认。客户端**仅支持网页登录**，不提供 API Key 手动填写入口。
2. 登录成功后，设备凭据保存到系统凭据管理器，并自动同步账户、授权设备和模型列表。账户每 60 秒刷新，模型列表启动/登录时同步并每 5 分钟刷新。
3. 在输入框右下角选择模型与思考强度，在左下角选择访问模式，然后直接描述任务。
4. 内置 Agent 会调用言灵中转的 OpenAI 兼容接口（`/v1/chat/completions`），流式显示回复；需要读写文件或执行命令时调用本地工具，工具结果写回对话后继续，直到任务完成。

需要配套网关 1.7.61 或更新版本。设备登录必须由网关运营方先配置 HTTPS 和可信代理，见网关 README 的“01Code 客户端登录”。浏览器未能自动打开时，验证码与授权页仍保留在客户端，可复制后手动确认。

## 内置 Agent

客户端不再安装、启动或管理 NullClaw，也不再启动本地 WebSocket 转发。Agent 回合、流式解析、工具执行、审批和工作区沙箱都在客户端进程内完成：

- **回合循环**：用户输入 → 模型流式回复 → 工具批次 → 工具结果回填 → 再次请求，最多 12 个工具步。参考 DSH agent-loop 的 turn/step 模型。
- **提示词风格**：模型弹层底部可切换「标准工具」与「扮演工具」。标准版走原生 function calling；扮演版用沙盒游戏规则包装同一套工具，模型不支持原生 tools 时按约定 JSON 协议解析工具调用，减少部分网页端模型拒答。切换即时生效并写入配置。
- **文件与命令**：`read_file`、`write_file`、`replace_in_file`、`list_files`、`search_files`、`run_command`。精确替换必须只匹配一次；读写文件默认限制在 `%APPDATA%/01Code/workspace`。
- **计划**：`set_plan` 创建 3–8 步任务计划，客户端顶部显示进度并在多轮中保留；已完成步骤划线，执行中步骤显示动画。
- **工作区**：侧栏“工作区”右侧的 `+` 新建项目/工作区时**必须选择一个文件夹**作为工作目录，工具读写、命令 `cwd` 与外部执行器挂载都以它为准；会话按工作区分组展示，切换会话时工作目录随之切换（`Workspace` 会写进系统提示，模型对目录知情）。设置里不再提供全局工作目录——那是默认值，不允许改。
- **插件与技能**：侧栏「插件与技能」是独立页面，顶部两个页签把两类扩展分开管理。
  - **技能 Skill**：带 `SKILL.md`（可选 `skill.json`）的本地提示词插件，注入系统提示词；支持 `+` 文件夹/ZIP 安装、新建、搜索筛选、`X` 管理模式、卸载确认与按 `config_schema` 渲染的配置 GUI。官方技能（代码审查、Git 工作流）托管在仓库 `skills/`，从「官方市场」下载启用，不再内置到发布包。
  - **插件 Plugin**：`plugin.json` 声明的**模型通道**（`kind: provider`），真正发请求。与可执行文件同级的 `plugins/`、`skills/` 是唯一来源；官方插件（Z-AI、智谱 BigModel、Capy、**Ptero Guest**、**FreeAIControl**、**ClashCore**）托管在仓库 `plugins/`，在「官方市场」按需下载启用，发布包不再内置。模型以 `定义域/模型名` 命名并按前缀路由（Z-AI 的定义域是 `z-ai`）；API Key 存系统凭据管理器。
  - **官方市场**：插件中心第三个页签，国内版从 Gitee、国际版从 GitHub 拉取 `plugins/` 与 `skills/` 官方目录，一键下载启用/更新；本地 `data/` 中的配置、凭据与启停状态不会被覆盖。
  - **FreeAIControl（独立卡片）**：`kind: fai`，Capy 通道的前置网关。01Code 维护并随包发布自己的版本（`fai/` 与可执行文件同级），面板负责起停、端口、本机密钥与工作目录挂载，不引导用户单独安装或升级；配置文件由面板渲染成 `fai/plugins/capy.yml`。
  - **Capy 通道**：账户就是登录态——打开 Capy 登录页，粘贴浏览器里的 `__client` Cookie 即授权设备，支持多账户。详情页只列账户，前置与出口分别归 FreeAIControl、ClashCore 管。模型上下文实时从上游 `app/models` 的 `limits.context` 拉取（清单 1M 作兜底）；带 `-ads` 的广告模型使用时展示广告换免费额度，在模型选择器与详情页带 `AD` 徽章，与「原本收费、01Code 专享免费」的限免模型区分。
  - **Ptero Guest 通道**：ptero.pro 游客免费模型通道，强制依赖 FreeAIControl（与其共用本机 `fai/` 宿主与 `fai/plugins/ptero.dll`），ClashCore 仅作可选出口。可用模型清单自动从站点 `wp-json/mlp/v1/api-models` 拉取并只保留免费模型；游客 Key 由 `/usage` 领取，累计 0.75M token 后先复用已满 1 小时的 Key，否则领取新的。插件同时在本机 `127.0.0.1:8789/mcp` 提供 MCP 服务（工具 `ptero_guest_models` / `ptero_guest_chat`），请求同样经本机 FreeAIControl 转发。
  - **ClashCore（独立卡片）**：`kind: clash`，只管插件出口：可选**所有插件**或**指定插件**走本机混合端口（默认 `127.0.0.1:7890`），官方网关、订阅刷新与网页抓取等非插件出口始终直连；订阅支持 Clash/Mihomo YAML 与 Base64 分享链接（VMess / VLESS / SS / Trojan），面板可拉取解析并显示节点。它只做配置与分流，协议由本机内核或用户自备的代理端口实现。名字带 `-ads` 的广告模型需要美国出口，因此**启用广告模型时 ClashCore 是必需依赖**，只用普通模型可以保持关闭。配置已简化：面板顶部「一键检测并启用」会自动认出本机已装的 Clash / Clash Verge / Mihomo 内核和正在监听的代理端口（7890 / 7897 / 10809 / 2080 等），自动填好端点并开启「所有插件」代理；端口等高级项收进「手动设置端口」折叠区，普通模型无需碰这些。
  - 接口与字段说明见 [`docs/PLUGIN_API.md`](docs/PLUGIN_API.md)。
- **网页**：`web_fetch` 抓取 http/https 页面并提取可读文本；`browser` 通过 Chrome DevTools Protocol 操控本机 Chrome/Edge，支持打开、读取、点击、输入、按键、截图和脚本执行。浏览器默认无头，传 `headless: false` 可显示窗口；截图保存在 `workspace/browser-shots`。
- **并行**：同一批只读工具（读取/列目录/搜索/网页抓取）会并行执行，结果仍按调用顺序回填。
- **审批**：普通模式在修改文件、执行命令或网页交互前询问；自主模式在执行命令或网页脚本前询问；完全访问不再询问，并允许访问工作区外的路径。
- **停止**：执行中的方形按钮会中断流式读取、审批等待或后续工具批次；已经完成的文件修改不会回滚。
- **工具卡片**：按工具类型显示图标、路径/命令摘要、状态和可展开的完整参数/输出；文件修改额外显示全宽增删预览。
- **会话历史**：UI 记录和 Agent 上下文分别持久化，重启后可继续同一会话；工具结果与审批状态都会保留。

## 内存优化

- 中文字体改为只读内存映射，不再把 16–19 MB 字体文件复制进私有堆；UI 字体和粗体效果保持不变。
- 图片纹理只保留当前会话；切换会话时释放其他会话的 GPU 纹理，切回时按路径懒加载。
- UI 历史与 Agent 上下文改为借用式、紧凑字节序列化，避免保存时把整份历史克隆成 `serde_json::Value`；读取改为流式解析。
- 侧栏不再每帧克隆会话列表。
- 本机 Windows release 实测：启动后私有内存约 **69 MB**；Working Set 会随字体页/会话在约 **60–115 MB** 波动；优化前约 **158 MB / 183 MB**。数值会随会话、图片、浏览器和模型列表变化。

## 系统兼容与渲染

- **Win11 / Win10**：启动时设置 Per-Monitor v2 DPI 感知，混合缩放的多显示器下窗口按各自缩放渲染，文字清晰不模糊；单显示器 150% 缩放下与旧版表现一致。
- **无显卡云电脑 / 远程桌面**：默认渲染后端为 wgpu（Windows 走 DX12）。有显卡时自动用硬件适配器，无显卡时落到 Windows 自带的 WARP 软件光栅器，无需显卡驱动也能启动；旧版的 glow(OpenGL) 后端在只有 Microsoft Basic Render Driver 的机器上需要 GL 3.3、会启动失败。
- 需要临时切回旧后端时设环境变量 `C01_RENDERER=glow`；也可在 `config.json` 写 `render.backend`（`glow` / `wgpu`，默认 `wgpu`）。一般无需配置。

## 网关广告与防伪

- **广告弹窗**：客户端登录后请求 `GET /v1/client/ads`，在空闲时展示网关配置的广告；支持标题、正文、标签、CTA、主题色、权重、时间窗、最低版本、最大曝光次数和冷却时间。接口与生成提示词见 [`docs/ADS_API.md`](docs/ADS_API.md)。
- **防伪调用**：客户端为模型/账户/模型列表/广告请求附加 Ed25519 设备签名、时间戳、nonce 和 body hash；配置 `CODING01_ATTEST_SECRET` 后会向网关 `/api/client/attest` 换取短期 attest token。网关可据此识别官方 01Code 调用并应用折扣/减免。完整协议、校验顺序和密钥配置见 [`docs/ATTESTATION.md`](docs/ATTESTATION.md)。
- 未配置 attest 密钥时，客户端仍可正常使用，只是不会获得网关侧的“官方客户端”优惠标记。

## 安全

- 远程凭据只保存到系统凭据管理器，由网页登录颁发，仅本机可用。旧版配置中的明文 `token` / `ws_url` 会在启动时清理。
- 网关地址固定为 `https://ai.gzmath.cn`，只允许 HTTPS；本地回环联调允许 HTTP。
- 普通/自主模式的文件工具限制在工作区内，路径会先规范化并校验；`..`、符号链接和绝对路径都不能绕过。
- 完全访问会跳过路径与审批限制，仅在可信本地环境使用。Shell 命令以当前用户权限执行，不是系统沙箱。
- 浏览器 `eval` 可执行任意网页脚本，普通/自主模式会要求审批；浏览器使用独立 profile，退出客户端时结束由本客户端启动的浏览器进程。
- 技能指令和技能配置会进入系统提示词并发送到网关/模型；只安装可信来源的技能，不要在技能配置中保存 API Key、密码或其他长期密钥。普通模式安装技能前会审批，安装后可在「插件与技能」页停用或卸载普通技能。插件凭据只存系统凭据管理器，并且只发送给 `provider.base_url` 指向的主机；对话内容会直接到达该主机，请只安装可信来源的插件。
- 模型返回 401 时客户端提示重新登录；不会把凭据写入日志或对话历史。

## 数据与调试

配置、UI 历史、Agent 上下文与默认工作区都在**软件目录**下（整个文件夹拷走即迁移）：

- `data/`：配置、历史、记忆、广告曝光、浏览器 profile
- `workspace/`：默认工作区（新建工作区仍以用户选的文件夹为准）
- `plugins/`、`skills/`、`fai/`、`clash/`：插件、技能、前置网关与可选内核

软件目录不可写（例如装在 `Program Files`）时自动回退 Windows 系统数据目录 `%APPDATA%/01Code`。旧版本数据在系统目录时，首次启动会一次性搬到 `data/`，登录态与历史不丢。

主要文件：

- `config.json`：模型、访问模式、思考强度；不含明文凭据。
- `history.json`：UI 对话记录，保留最近 100 个会话，写入前保留上一份有效快照。
- `agent-history.json`：Agent 对话上下文，上限约 8 MiB，按会话保留最近 200 条消息。
- `workspace/`：Agent 工作区与附件；附件上限 10 MiB，图片预览缩至 1024 像素。
- `workspace/browser-shots/`：浏览器截图。
- `browser-profile/`：浏览器 Skill 的独立 profile；退出客户端时关闭对应浏览器进程。
- `ads.json`：广告曝光次数和最后展示时间。
- `skills/`：已安装的技能，每个目录包含 `SKILL.md`，可选 `skill.json`（名称、描述、启用状态、版本、`config`、`config_schema`）。
- `plugins/`：插件清单，每个子目录（或单个 JSON 文件）声明一个模型通道或一个宿主插件（`kind: fai` / `clash`）。格式见 [`docs/PLUGIN_API.md`](docs/PLUGIN_API.md)。

设置 `CODING01_HOME` 可以指定独立数据目录。调试模拟模式仅在显式设置 `CODING01_SIM=1` 时启用。

## 构建与验证

```bash
cd apps/client
cargo build --release --locked
cargo test --locked

# 真机联调（需要系统凭据中已保存言灵中转令牌，默认忽略）
cargo test live_agent_turn -- --ignored --nocapture
cargo test live_agent_tool -- --ignored --nocapture
cargo test live_agent_approval -- --ignored --nocapture
cargo test live_agent_cancel -- --ignored --nocapture
cargo test live_agent_skill -- --ignored --nocapture --test-threads=1
cargo test live_models -- --ignored --nocapture

# ZIP Skill 安装回归
cargo test zip_install_roundtrip -- --ignored --nocapture --test-threads=1

# 真实 Rust 项目修复 + 浏览器操控（需要本机 Chrome 或 Edge）
cargo test live_project_repair -- --ignored --nocapture --test-threads=1
cargo test live_agent_browser -- --ignored --nocapture --test-threads=1
cargo test live_browser_controls_page -- --ignored --nocapture
```

浏览器 Skill 需要本机安装 Chrome 或 Edge；未安装时工具会返回明确错误。`live_project_repair` 会在独立临时目录创建一个小型 Rust 项目，让 Agent 跑测试、修复实现并回归，不修改当前仓库。真机测试请逐个运行，避免共享数据目录或浏览器 profile 冲突。

Windows 发布产物为 `target/release/coding01.exe`。

完整发布包（含 `fai/`，不含 `plugins/`、`skills/`）由 `apps/client/scripts/package.ps1` 生成：

```powershell
cd apps/client
./scripts/package.ps1            # 构建 + 打包，产物在 dist/01Code-<版本>-windows-x86_64.zip
./scripts/package.ps1 -SkipBuild # 复用已有 release 构建
./scripts/package.ps1 -SkipBuild -Win7 # 打包 Win7 遗留版，产物在 dist/01Code-<版本>-windows7-x86_64.zip
```

打包时只带程序本体与 `fai/` 运行时，运行期生成的 `data/`、`plugins/`、`skills/` 不会进入发布包；官方插件与技能由「官方市场」按需下载。Release 工作流会在 tag 上自动产出同一个 zip。

### GitHub Actions 构建 Windows 11 版本

不需要本机装 Rust 和 Visual Studio，让 Actions 出包后下载即可：

| 工作流 | 触发 | Windows 产物 |
| --- | --- | --- |
| `.github/workflows/build.yml` | Actions 页手动 Run workflow | `01Code-windows-x86_64-package`（解压即用的完整 zip）+ `coding01-windows-x86_64`（单文件 exe）；勾上 `win7` 再加 `01Code-windows7-x86_64-package` + `coding01-windows7-x86_64` |
| `.github/workflows/release.yml` | 推送 `v*` tag | Release 附件：`01Code-<版本>-windows-x86_64.zip`、`coding01-windows-x86_64.exe`、`coding01-windows-arm64.exe` |
| `.github/workflows/check.yml` | push / PR | 不产出，只跑 fmt + test + clippy |

- **Windows 11 x64**：跑在 `windows-2025` 运行器上（Windows Server 2025，内核 `10.0.26100`，与 Windows 11 24H2 同内核、同 Windows SDK）。GitHub 不提供 Windows 11 x64 桌面运行器，这个镜像产出的 `coding01.exe` 在 Windows 11 x64 上可直接运行。注意别用 `windows-2019`/`windows-2022`，那是 Windows 10 时代的工具链。
- **Windows 11 ARM64**（骁龙 X 等）：`windows-11-arm` 是原生 Windows 11 桌面 Arm64 镜像，公有仓库免费，但属公开预览、排队较久。`build.yml` 手动运行时把 `arm64` 勾上才会构建；Release 里作为尽力而为的附加产物，失败不会挡住 x64 发布。Arm64 只发单文件 exe——`fai/FreeAIControl.exe` 是 x64，塞进 arm64 的完整包也跑不起来。
- Runner 标签显式写成 `windows-2025` 而不是 `windows-latest`，避免镜像标签迁移时构建悄悄换到别的 Windows 版本。

### Windows 7 遗留版

`build.yml` 手动运行时把 `win7` 勾上，会额外跑 `build-windows7` job，产出 `01Code-<版本>-windows7-x86_64.zip`。

- 目标三元组是 `x86_64-win7-windows-gnu`（tier 3，没有预编译 std），配 nightly 的 `-Z build-std=std,panic_abort` 现场编 std。
- 必须用 GNU 工具链而不是 MSVC：`windows` crate 的合并 import lib 会让 MSVC 的 `link.exe` 保留 `bcryptprimitives.dll`（Win8+）这类条目；GNU ld 只拉实际用到的符号，导入表是干净的。
- 必须用 MINGW64（msvcrt）而不是 UCRT64：`msvcrt.dll` 从 XP 就有，UCRT 才是 Win7 要额外打补丁的那个。
- 仓库根的 `rust-toolchain.toml` 钉的是 stable，会盖掉 action 装的 nightly，所以构建命令里显式写 `cargo +nightly`。
- 包里不带 Mesa3D，需要软件 OpenGL 的机器另外下载 `01Code-<版本>-mesa3d-patch.zip` 解压进去。
- `fai/FreeAIControl.exe` 依赖 UCRT 与 `bcryptprimitives.dll`，在 Win7 上跑不起来，所以 Win7 版用不了 Capy / Ptero 这两个走本机网关的渠道；直连 API 的渠道（智谱、Z.ai、ClashCore 等）不受影响。
- Windows XP 不在支持范围：Rust 没有 XP 目标（最低 Win7 tier 3），egui 要 OpenGL 2.0+/DX12 而 XP 封顶 1.5，也没有凭据管理器和 TLS 1.1+。

### 无显卡 / 远程桌面环境

客户端用 egui 的 glow 渲染器，要求 OpenGL 2.0+。RDP 虚拟机、只有 Microsoft Basic Display Adapter 的机器上 OpenGL 往往只有 1.1，启动会报 `egui_glow requires opengl 2.0+`。把 Mesa3D 的软件 OpenGL 放到 `coding01.exe` 同级即可正常渲染：

- 直接下载 Release 里的 `01Code-<版本>-mesa3d-patch.zip`，解压到 `coding01.exe` 所在目录即可，里面就是那三个 DLL 和一份说明。
- 想自己下：从 [mesa-dist-win](https://github.com/pal1000/mesa-dist-win/releases) 下载 `mesa3d-<版本>-release-msvc.7z`，解压出 `x64/opengl32.dll`、`x64/libgallium_wgl.dll`、`x64/dxil.dll` 三个文件，与 `coding01.exe` 放在一起。
- 走 CPU 渲染，聊天与工具调用不受影响，只是界面滚动比真机略钝；有正常显卡驱动的机器不要放这三个 DLL。
- 补丁包不随主包分发：绝大多数机器用不上，塞进主包会让每个包都多 24 MB。

模型能力、计费与上游可用性由言灵中转及其上游决定；上游返回 `渠道暂不可用` 时客户端会原样显示错误。
