# 01Code 0.0.2 Beta

构建、账户绑定、内置 Agent 与验证方式见[项目说明](../../README.md)。

设置只保留账户；模型、思考强度、提示词风格和访问模式在输入框下方选择。Agent 工具桥、流式解析、审批与工作区沙箱都在客户端进程内完成，不再安装或管理 NullClaw，也不需要配置端口、通道令牌或本地转发。内置文件、命令、任务计划、网页抓取、浏览器操控和 Skill 插件系统；侧栏“插件市场”是独立页面，支持 `+` 文件夹/ZIP 安装、搜索/筛选、`X` 管理模式、普通插件卸载、内置插件锁定和插件配置 GUI，Agent 也可通过 `install_skill` 自动创建。插件格式与配置 schema 见 [`docs/PLUGIN_API.md`](../../docs/PLUGIN_API.md)。侧栏工作区右侧 `+` 可新建项目分类。浏览器 Skill 需要本机 Chrome 或 Edge。当网页端模型忽略原生 `tools` 字段时，客户端会从正文解析 DSML、等号内联 XML、JSON 工具协议和裸参数对象，清理正文后真实执行工具；两套提示词（标准工具 / 扮演工具）可在输入栏或模型弹层切换。

Agent 可以自己写项目记忆：`save_memory` / `read_memory` / `forget_memory` 三个工具，内容按工作区隔离存在应用数据目录（不写进代码仓库），每轮请求自动注入最近若干条。记录构建命令、项目约定和用户偏好这类跨会话有用的事实；密钥和临时输出不写入。

工具层针对真实工作做了加固：`read_file` 兼容 UTF-16/非 UTF-8 文本，`write_file` 原子替换，`replace_in_file` 兼容 CRLF 与忽略行尾空白、并能自动去掉误贴的行号前缀，`list_files` 支持 `depth`，`search_files` 支持 `pattern` 别名与文件名匹配，`run_command` 支持 `timeout_secs` 与 `env`。

本次修复说明和验证记录见 [`docs/RELEASE_NOTES.md`](../../docs/RELEASE_NOTES.md)（含 0.0.2 更新与历史记录）。
