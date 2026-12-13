# 01Code 技能（Skill）与插件（Plugin）

01Code 把「告诉模型怎么做」和「真的替客户端做事」分成两种扩展，两者在「插件与技能」页的两个页签里管理。

| | 技能 Skill | 插件 Plugin |
| --- | --- | --- |
| 形态 | `SKILL.md`（可选 `skill.json`）纯文本目录 | `plugin.json` 清单 + 客户端内置执行逻辑 |
| 作用 | 注入 Agent 系统提示词，让模型按固定流程干活 | 真正发出网络请求、提供模型通道 |
| 生效时机 | 下一次对话 | 立即（模型列表刷新后即可选用） |
| 凭据 | `config` 会随提示词发给网关与模型 | 存系统凭据管理器，只在发往插件自己的主机时使用 |
| 安装 | 文件夹 / ZIP / 新建 / Agent `install_skill` | 放进 `<数据目录>/plugins/`，内置插件随客户端发布 |

> 一句话：**技能是提示词，插件是能力。**技能不会被执行；插件会。

---

## 一、技能 Skill

### 目录结构

```text
my-skill/
├── SKILL.md          # 必需：给 Agent 的说明/工作流
├── skill.json        # 可选：名称、描述、版本、配置 schema
└── ...               # 可选：模板、示例、资源文件
```

安装位置：`<01Code 数据目录>/skills/<目录名>/`。Windows 默认在 `%APPDATA%/01Code/skills`。

### SKILL.md

纯 Markdown，建议写成可执行的检查清单，而不是泛泛的角色描述：

```markdown
# 代码审查

- 先运行项目测试或构建
- 检查错误处理、边界条件和所有权/借用
- 只修改必要文件，修改后再次验证
- 报告真实结果，不伪造通过
```

单个技能注入时最多读取 8,000 字符；所有启用技能合计最多 24,000 字符。

### skill.json

```json
{
  "name": "rust-review",
  "description": "审查 Rust 代码时先检查错误处理与所有权。",
  "enabled": true,
  "version": "0.1.0",
  "author": "01Code",
  "config": { "strict": true, "max_findings": 20, "style": "简洁" },
  "config_schema": [
    { "key": "strict", "label": "严格模式", "type": "bool", "default": false },
    { "key": "max_findings", "label": "最大问题数", "type": "number", "default": 20 },
    { "key": "style", "label": "审查风格", "type": "select", "options": ["简洁", "详细"], "default": "简洁" }
  ]
}
```

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `name` | string | 显示名称；安装时目录名会被规范化为安全名称 |
| `description` | string | 一句话说明 |
| `enabled` | bool | 是否注入 Agent，默认 `true` |
| `version` | string | 版本号，默认 `0.1.0` |
| `author` | string | 作者，可空 |
| `config` | object | 当前配置值，任意 JSON 对象 |
| `config_schema` | array | 配置项声明；为空时详情页显示原始 JSON 编辑器 |

`config_schema` 字段：`key`（必填）、`label`、`type`（`bool` / `number` / `select` / `text` / `multiline`，默认 `text`）、`description`、`default`、`options`。

保存配置后，客户端把 `config` 以单行 JSON 追加到该技能的提示词中：

```text
### Skill: rust-review
审查 Rust 代码时先检查错误处理与所有权。
...SKILL.md...
Config: {"max_findings":20,"strict":true,"style":"简洁"}
```

配置会随系统提示词发送到网关和模型。**不要在其中保存 API Key、密码或其他长期密钥。**

### 安装方式

- 「+」→「安装文件夹」：选择包含 `SKILL.md` / `skill.json` / `README.md` 的目录，或只包含一个技能子目录的父目录。
- 「+」→「安装 ZIP」：选择 ZIP 包，解压后按文件夹安装。
- 「+」→「新建技能」：填写名称、描述和说明，直接创建。
- 默认内置「代码审查」和「Git 工作流」两个技能；内置技能由客户端维护，GUI 不允许编辑或卸载。
- 可选模板包括测试与回归、文档维护，可一键安装，普通技能支持配置、编辑和卸载。
- 搜索、全部/已启用/已停用筛选、`X` 管理模式、启用开关和卸载确认。

---

## 二、插件 Plugin

插件分三类，用 `kind` 区分：

| `kind` | 形态 | 作用 |
| --- | --- | --- |
| `provider` | 模型通道 | 声明 OpenAI 兼容端点、模型与鉴权，请求直接发往该端点 |
| `fai` | 宿主插件 | FreeAIControl 前置网关，为 Capy 通道做本机转发（随包发布，详情页只做起停与状态） |
| `clash` | 宿主插件 | ClashCore 出口代理，决定哪些请求走本机代理端口 |

模型通道是最常用的一类，下面先讲它。

### 目录结构

```text
<软件目录>/plugins/
└── my-plugin/
    └── plugin.json
```

也可以直接放单个 `my-plugin.json` 文件。默认清单（Z-AI、智谱 BigModel、Capy、FreeAIControl、ClashCore）由客户端首次启动写成普通文件，之后可改可删；`plugins/.seeded` 标记保证不会把删掉的插件写回来。

### plugin.json

```json
{
  "id": "zai",
  "name": "Z-AI",
  "domain": "z-ai",
  "description": "Z.ai 国际站，含 glm-4.7-flash / glm-4.5-flash / glm-4.6v-flash 三个免费模型。",
  "version": "1.0.0",
  "author": "01Code",
  "kind": "provider",
  "provider": {
    "base_url": "https://api.z.ai/api/paas/v4",
    "chat_path": "/chat/completions",
    "models_path": "/models",
    "auth": "bearer",
    "tools": true,
    "console_url": "https://z.ai/manage-apikey/apikey-list",
    "auth_hint": "注册/登录时可能需要验证码，在浏览器里完成后再粘贴 Key。",
    "models": [
      { "id": "glm-4.7-flash", "label": "GLM-4.7-Flash", "free": true, "ctx": 200000 },
      { "id": "glm-4.6v-flash", "label": "GLM-4.6V-Flash", "free": true, "ctx": 131072, "vision": true }
    ]
  }
}
```

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 插件 ID，只允许字母数字与 `-_.`，最长 48；缺省取目录名 |
| `name` | string | 显示名称，必填 |
| `domain` | string | 定义域（调用名前缀），缺省等于 `id` |
| `kind` | string | `provider`（默认）/ `fai` / `clash` |
| `description` | string | 一句话说明 |
| `version` / `author` | string | 展示用 |
| `provider.driver` | string | 空 = 普通端点；`capy` = 经本机 FreeAIControl 转发（允许回环 http） |
| `provider.base_url` | string | **必须 HTTPS**，明文端点会被拒绝（凭据会被中间人拿走） |
| `provider.chat_path` | string | 默认 `/chat/completions` |
| `provider.models_path` | string | 默认 `/models`，用于「测试连接」 |
| `provider.auth` | string | `bearer`（需要 Key）或 `none`（免鉴权） |
| `provider.tools` | bool | 端点是否接受 OpenAI 原生 `tools`，默认 `true` |
| `provider.console_url` | string | 「打开申请页」跳转地址 |
| `provider.auth_hint` | string | 需要人工介入时的提示（验证码、手机号登录等） |
| `provider.models[]` | array | `{ id, label, free, ctx, vision }` |

### 路由与凭据

- 模型在设置中以 `定义域/模型ID` 保存（例如 `z-ai/glm-4.7-flash`）；定义域没写时就是插件 ID，旧的 `插件ID/模型ID` 仍能命中。
- 发请求时按前缀命中插件：直接 POST `base_url + chat_path`，**不经过言灵中转，也不做设备签名**。
- 没有前缀的模型（如 `auto/deepseek-flash`）仍走官方网关。
- API Key 只存系统凭据管理器（Windows 凭据管理器 / macOS 钥匙串 / Secret Service），不进 `config.json`。
- 未配置 Key、Key 失效（401/403）或命中额度限制时，对话里会弹出**凭据窗口**：可直接粘贴 Key、测试连接、跳转申请页，处理完不必重开客户端。
- 只允许 HTTPS；`route()` 会拒绝对已停用插件、未知模型、缺失 Key 的请求，并给出可操作的中文提示。
- 出口由 ClashCore 决定：策略为「全部出口」或该插件在「指定插件」里被勾选时，请求挂上本机代理（默认 `127.0.0.1:7890`），否则直连。官方网关与网页抓取同样遵循「全部出口」。

### 宿主插件：FreeAIControl 与 ClashCore

这两个插件没有 `provider`，只提供本机能力，详情页是专用面板：

```json
{ "id": "fai", "name": "FreeAIControl", "kind": "fai", "version": "1.0.0" }
{ "id": "clashcore", "name": "ClashCore", "kind": "clash", "version": "1.0.0" }
```

- **FreeAIControl**：`fai/` 与可执行文件同级即视为已安装；面板里的「启动网关 / 停止网关 / 重启网关」控制前置进程，配置渲染到 `fai/plugins/capy.yml`（账户 Cookie、`workspace_root`、订阅与出口地区）。启动时自动生成本机密钥并写入系统凭据，供 `driver: capy` 的通道使用。
- **ClashCore**：状态存在 `config.json` 的 `clash` 节点（`subscription` / `route` / `mode` / `endpoint` / `plugins[]` / `nodes[]`）。订阅兼容 Clash/Mihomo YAML 与 Base64 分享链接（`vmess://`、`vless://`、`ss://`、`trojan://`、`hysteria2://`），解析结果只用于展示与自检；协议实现由 `clash/` 目录下的内核或用户自备的本地代理端口负责。Capy 名字带 `-ads` 的广告模型需要美国出口，因此它是「启用广告模型」的依赖，不用广告模型时可以保持关闭。

### 与言灵账号的关系

登录言灵中转不是使用插件模型的前提：装了带 Key 的插件后，未登录也能选中插件模型对话，输入框占位文案与侧栏状态会显示「可用插件模型」。

---

## 三、限制与安全

- 技能不会被执行；需要运行命令时仍走 Agent 的 `run_command` 和审批策略。
- 文件夹安装最多 100 个文件、5 MB、4 层目录；符号链接会跳过。
- ZIP 安装使用 `enclosed_name` 防止路径穿越，拒绝符号链接条目。
- 名称只允许字母、数字、中文、点、横线、下划线，最长 48 字符。
- `SKILL.md` 最大 16,000 字符，安装时校验；注入时再截断。
- 普通技能的卸载会删除整个本地目录，操作前需要确认；内置技能不能卸载。
- 只注入已启用的技能；停用后下一轮对话立即不再包含。
- 插件凭据只会发往 `provider.base_url` 指向的主机；对话内容会直接到达该主机，请只安装可信来源的插件。

## 四、兼容约定

- 没有 `skill.json` 时，目录名作为名称，`SKILL.md` 或 `README.md` 作为说明。
- 只有 `README.md` 的技能也能安装，安装时复制为 `SKILL.md`。
- 未知的 `skill.json` / `plugin.json` 字段会被忽略，便于后续扩展。
- 技能目录名与 `name` 不一致时，以目录名为准进行启用/移除/配置，显示名称仍使用 `name`。
