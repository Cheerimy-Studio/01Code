# FreeAIControl 2.1.1 — Windows x64 包

## 文件

| 文件 | 说明 |
| --- | --- |
| `FreeAIControl.exe` | 插件宿主（主程序） |
| `nim-gateway.exe` | 独立网关（含内置 Clash 路由） |
| `capy2api.exe` | Capy 独立服务端（01Code 包内不附带，仅单独运行时需要） |
| `plugins\capy2api.dll` | Capy 插件（宿主自动加载） |
| `capy.yml.example` | 插件配置模板 |
| `capy.env.example` | 独立服务端配置模板 |

## 快速开始（插件模式，免费 ads 模型）

```powershell
Copy-Item capy.yml.example plugins\capy.yml
notepad plugins\capy.yml      # 填 __client Cookie，并配置美国出口
.\FreeAIControl.exe 8787 sk-your-api-key 127.0.0.1
curl.exe -H "Authorization: Bearer sk-your-api-key" http://127.0.0.1:8787/v1/models
```

`__client` 必须是浏览器里的 Cookie（capy.ai → 开发者工具 → Storage →
Cookies），不是短期 JWT。

### 关键配置

```yaml
mode: device                 # 伪装本机设备执行：ads 模型不消耗云额度
device_policy: text          # 只回文本；拒绝宿主机文件/命令
# 美国出口三选一：
subscription_url: "https://你的订阅"
# clash_file: "profile.yaml"
# http_proxy: "http://127.0.0.1:7890"
route: us
```

DeepSeek / GLM 的 `*-ads` 模型带 `unavailable: "region"`，**必须走美国出口**
才会出现在 `/v1/models`。实测：直连 1 个免费模型；美国出口 3 个
（deepseek-v4.1-flash-ads、glm-5.3-flash-ads、particle-1）。

## 独立服务端

```powershell
Copy-Item capy.env.example .env
# 填 CAPY_COOKIES / CAPY_PROXY_KEY / CAPY_MODE=device / 美国出口
.\capy2api.exe
```

缓存文件：`capy-sessions.json`（会话 ID）、`capy-devices.json`（设备令牌），
只含 `sess_`/`capyd_` 标识；`state_path: ""` 可关闭。

## 安全边界

- `device_policy: text` 下，云端 agent 的读文件/写文件/执行命令请求全部拒绝。
- 订阅地址、节点密码、设备令牌不会出现在日志或状态接口中。
- 仅支持 Shadowsocks 内置出站；VMess/Hysteria2 等会明确报“不支持”，
  不回退直连。

## 排错

插件初始化失败不会被缓存：每次调用都会重新读取配置并重试，不需要重启宿主。
日志会给出原因链，例如 `Clerk 请求失败 ... <- tcp connect error <- 拒绝连接`
表示代理或节点不可达；`Clerk 会话失效` 表示 __client Cookie 过期。
