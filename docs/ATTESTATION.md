# 01Code 防伪调用与优惠识别方案

目标：让言灵中转识别“请求来自官方 01Code 客户端”，从而只对真实客户端调用应用折扣/减免。桌面客户端无法做到绝对防破解，本方案采用**设备密钥签名 + 构建密钥 attest** 的分层方式提高伪造成本。

## 1. 客户端身份

- 首次需要签名时，客户端生成 Ed25519 密钥对。
- 私钥 seed 只保存在系统凭据管理器：service `01Code`，account `attest:<gateway>`。
- 公钥和 `key_id`（公钥 SHA-256 前 16 字节，base64url）可公开。
- 设备私钥不写入 `config.json`、日志或对话历史。

## 2. 换取 attest token

客户端在登录后调用：

```http
POST {gateway}/api/client/attest
Authorization: Bearer <设备令牌>
X-01Code-Client: 01Code/<version>
Content-Type: application/json

{
  "client_id": "01code",
  "version": "0.0.2",
  "public_key": "<base64(ed25519 public key)>",
  "key_id": "<base64url(sha256(public)[0..16])>",
  "timestamp": 1760000000,
  "nonce": "<base64url(16 random bytes)>",
  "proof": "<base64(HMAC-SHA256(secret, proof_text))>"
}
```

`proof_text` 必须逐字节为：

```text
01code\n
{version}\n
{public_key}\n
{key_id}\n
{timestamp}\n
{nonce}
```

其中 `\n` 是单个换行。`secret` 是网关与官方构建共享的 `CODING01_ATTEST_SECRET`。

网关校验 proof、时间戳（建议 ±300 秒）、nonce 重放后，把 `key_id -> public_key, account_id, version, expires_at` 绑定保存，返回：

```json
{"attest_token": "<opaque-token>", "expires_in": 3600}
```

`attest_token` 建议为随机不透明值，服务端保存其与 `key_id/account_id` 的绑定和过期时间，不要用可伪造的 JWT 无签名形式。

## 3. 模型请求签名

客户端对每次请求增加：

```http
X-01Code-Sig-Version: 1
X-01Code-Key-Id: <key_id>
X-01Code-Public-Key: <base64(public key)>
X-01Code-Timestamp: <unix seconds>
X-01Code-Nonce: <base64url(16 random bytes)>
X-01Code-Signature: <base64url(ed25519 signature)>
X-01Code-Attest: <attest_token>   # 已取得时
```

签名原文：

```text
{METHOD}\n
{PATH}\n
{TIMESTAMP}\n
{NONCE}\n
{base64url(sha256(request_body))}
```

示例：

```text
POST
/v1/chat/completions
1760000000
q3V0...nonce...
9mX...body-hash...
```

签名使用设备私钥；网关用 `key_id` 找到公钥验证。GET 请求 body 为空字节。

## 4. 网关校验顺序

1. `X-01Code-Client` 以 `01Code/` 开头，版本在允许范围。
2. `X-01Code-Sig-Version == 1`。
3. `key_id` 存在且公钥与登记值一致。
4. `timestamp` 在 ±300 秒内；`nonce` 未在重放缓存中出现（建议缓存 10 分钟）。
5. 重新拼接签名原文，验证 Ed25519 签名。
6. `attest_token` 有效、未过期，且绑定到该 `key_id` 和当前账户。
7. 通过后标记 `client_verified=true`，在计费/折扣逻辑中应用优惠；失败则按普通调用处理，不要拒绝正常请求（除非策略要求）。

建议折扣规则：

```text
if client_verified && client_version >= min_discount_version:
    price = price * discount_ratio
```

具体折扣比例、活动时间和模型范围由网关配置，客户端不硬编码优惠。

## 5. 密钥配置

官方构建或启动时设置同一个密钥：

```bash
# 编译进二进制（推荐正式发布）
CODING01_ATTEST_SECRET="<32+字节随机值>" cargo build --release

# 开发联调：运行时环境变量也可
CODING01_ATTEST_SECRET="<32+字节随机值>" ./coding01.exe
```

网关侧使用同名环境变量/配置项。密钥不要提交到仓库、日志或前端。建议定期轮换；轮换后旧客户端需重新构建或通过运行时配置更新。

## 6. 客户端本地实现

- `apps/client/src/attest.rs`：设备密钥、attest token、请求签名。
- `apps/client/src/agent.rs`：`/v1/chat/completions` 使用签名头和精确 body hash。
- `apps/client/src/gateway.rs`：账户/模型/广告等 GET 请求附带签名头。
- `apps/client/src/settings.rs`：账户同步后后台刷新 attest token。
- 未配置 `CODING01_ATTEST_SECRET` 时，客户端仍发送设备签名头，但不会申请 attest token；网关可将此视为未验证。

## 7. 客户端权益标记

网关在 `GET /v1/models`（以及单模型接口）额外返回两个字段：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `limited_free` | bool | 该模型在网关「限免模型」列表中，验证通过的 01Code 调用按 0 计费 |
| `discount` | number | 该付费模型的折扣百分比，例如 `50` 表示 5 折；`0` 表示无折扣 |

客户端模型选择器据此显示：限免模型为金色「限免」，付费优惠模型为绿色「50%」，普通免费模型为绿色「免费」。只有网关启用 attest 且客户端版本满足最低优惠版本时才返回有效标记，避免展示未生效的优惠。

## 8. 安全边界

- 桌面客户端中的共享密钥最终可被逆向提取；本方案用于识别官方客户端和降低滥用，不是 DRM。
- 必须配合时间戳、nonce 重放缓存、频率限制、账户/设备风控和版本白名单。
- 不要把 `CODING01_ATTEST_SECRET` 下发给网页或第三方脚本。
- 生产环境建议同时使用代码签名、发布哈希白名单和异常调用监控。
- 若需要更强保证，应使用服务端挑战 + 平台 attestation（Windows TPM/Apple App Attest 等），成本更高。
