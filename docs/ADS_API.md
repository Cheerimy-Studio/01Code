# 01Code 广告弹窗接口

客户端登录后请求：

```http
GET {gateway}/v1/client/ads
Authorization: Bearer <设备令牌>
X-01Code-Client: 01Code/<version>
```

请求同时会带 `docs/ATTESTATION.md` 中的签名头。网关未实现该接口时返回 404/空列表即可，客户端静默跳过。

## 响应

```json
{
  "ads": [
    {
      "id": "01code-discount-2026-11",
      "title": "言灵中转 · 01Code 专属优惠",
      "body": "通过 01Code 调用模型可享专属折扣。活动期间使用官方客户端发起请求，费用自动按优惠价结算。",
      "badge": "01Code 专属",
      "cta": "查看活动",
      "url": "https://ai.gzmath.cn",
      "accent": "#315FE9",
      "weight": 1,
      "max_displays": 1,
      "cooldown_secs": 86400,
      "starts_at": 0,
      "ends_at": 0,
      "min_version": "0.0.2",
      "placement": "modal",
      "dismiss_secs": 0,
      "free_only": false,
      "models": [],
      "image": "https://ai.gzmath.cn/ad/01code.png",
      "layout": "card",
      "image_ratio": "wide"
    }
  ]
}
```

也接受直接返回数组 `[ ... ]`。未知字段会被忽略。

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 唯一 ID，客户端用于曝光计数 |
| `title` | string | 弹窗标题 |
| `body` | string | 纯文本正文，支持换行，不支持 HTML |
| `badge` | string | 小标签，默认“推荐” |
| `cta` | string | 按钮文案，默认“了解详情” |
| `url` | string | http/https 链接；空字符串时按钮为“知道了” |
| `accent` | string | 6 位十六进制颜色，如 `#315FE9` |
| `weight` | number | 多条广告的权重，默认 1 |
| `max_displays` | number | 每设备最多展示次数，默认 1 |
| `cooldown_secs` | number | 两次展示最小间隔秒数，默认 86400 |
| `starts_at` / `ends_at` | number | Unix 秒时间窗，0 表示不限制 |
| `min_version` | string | 最低客户端版本，空表示不限制 |
| `placement` | string | `modal` 居中弹窗 / `corner` 右下角 / `inline` 对话内 / `tool` 工具调用下方，默认 `modal` |
| `dismiss_secs` | number | 右下角卡片自动收起秒数，0 = 手动关闭，最大 300 |
| `free_only` | bool | 仅当前模型免费时展示，默认 `false` |
| `models` | string[] | 指定投放模型；空数组 = 全部模型 |
| `image` | string | 广告图片 https 直链；空 = 纯文本卡片 |
| `layout` | string | `card` 图片在上 / `compact` 紧凑小图 / `text` 纯文本，默认 `card` |
| `image_ratio` | string | `wide` 宽图 / `square` 方图 / `banner` 横幅，默认 `wide` |

客户端每 30 分钟最多拉取一次；只在空闲且没有其他弹窗时展示。曝光次数和最后展示时间保存在 `ads.json`，只有广告真正渲染时才计数，不会无限重复。

`placement` / `free_only` / `models` / `dismiss_secs` / `image` / `layout` / `image_ratio` 是向后兼容的扩展字段：旧网关不返回时客户端按 `modal`、全部模型、手动关闭、纯文本处理。网关侧对应后台「01Code」页面，可配置广告、免费模型定向与官方客户端优惠。

## 投放统计

客户端在广告真正渲染、点击按钮或关闭时上报：

```http
POST {gateway}/v1/client/ads/event
Authorization: Bearer <设备令牌>
X-01Code-Client: 01Code/<version>
Content-Type: application/json

{"ad_id": "01code-discount-2026-11", "event": "impression"}
```

`event` 可取 `impression` / `click` / `close`。网关按广告累计曝光、点击、关闭，并用 `(广告, 用户)` 去重统计独立设备；后台「01Code → 广告投放数据」展示总曝光、独立设备、点击、CTR 和每个广告的曝光占比饼图。旧网关返回 404 时客户端静默忽略，不影响展示。

## 网关广告生成提示词

把下面整段交给网关侧 AI 或运营配置助手，让它按你的活动信息生成 JSON：

```text
你是言灵中转的运营配置助手。请为 01Code 桌面客户端生成一条广告弹窗 JSON。

必须严格遵守：
1. 只输出 JSON 对象，不要 markdown、不要解释。
2. 顶层结构为 {"ads": [ ... ]}，只生成 1 条广告。
3. 字段：id, title, body, badge, cta, url, accent, weight, max_displays, cooldown_secs, starts_at, ends_at, min_version。
4. title 不超过 28 个汉字；body 不超过 120 个汉字，纯文本，不用 HTML；badge 不超过 8 个汉字；cta 不超过 8 个汉字。
5. url 必须是 https:// 开头的言灵中转站内地址；accent 必须是 6 位十六进制颜色。
6. max_displays 默认 1，cooldown_secs 默认 86400；活动时间用 Unix 秒，0 表示不限。
7. 文案必须真实、克制，不能承诺未配置的折扣，不能使用“点击领取”“限时秒杀”等诱导性表述。

活动信息：
- 活动名称：01Code 官方客户端专属优惠
- 优惠内容：使用 01Code 官方客户端调用模型，按网关实际配置享受折扣/减免
- 活动地址：https://ai.gzmath.cn
- 主色：#315FE9

请生成 JSON。
```
