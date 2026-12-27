use crate::{config, gateway};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};

/// 默认网关为空：不绑定任何网关，由用户在设置里或通过
/// `CODING01_BASE_URL` 自行指定。
pub const DEFAULT_BASE_URL: &str = "";
pub const DEFAULT_MODEL: &str = "auto/deepseek-flash";

/// API 地址：`CODING01_BASE_URL` 优先，其次读取设置里保存的 `base_url`。
pub fn base_url() -> String {
    if let Some(s) = base_url_override() {
        return s;
    }
    if let Some(s) = config::read()["base_url"]
        .as_str()
        .filter(|s| gateway::base(s).is_ok())
    {
        return s.to_string();
    }
    DEFAULT_BASE_URL.to_string()
}

fn base_url_override() -> Option<String> {
    std::env::var("CODING01_BASE_URL")
        .ok()
        .filter(|s| gateway::base(s).is_ok())
}

/// 对话请求使用的 API 地址：环境变量或设置中配置的地址。
pub fn chat_base_url() -> String {
    base_url()
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelMeta {
    pub ctx: u64,
    pub out: u64,
    pub tps: u64,
    pub free: bool,
    pub paid: bool,
}
pub enum ResultMsg {
    LoggedOut,
    SyncError(String),
    Models(u64, Vec<String>, HashMap<String, ModelMeta>),
    ModelsError(u64, String),
    UpdateChecked(Option<crate::updater::Release>),
    UpdateFailed(String),
    UpdateReady,
}
pub struct SettingsState {
    pub base_url: String,
    /// 设置页里编辑的 API 地址草稿
    pub base_url_draft: String,
    /// 设置页里编辑的 API Key 草稿
    pub key_draft: String,
    pub model: String,
    pub key_configured: bool,
    pub status: String,
    pub models: Vec<String>,
    pub model_meta: HashMap<String, ModelMeta>,
    pub busy: bool,
    pub syncing_models: bool,
    /// 访问模式：0=普通（有变更询问）1=自主（有风险询问）2=完全访问
    pub access_mode: usize,
    /// 思考强度 0=最低 … 4=最高，对应 reasoning_effort
    pub thinking_level: usize,
    /// 提示词风格：0=标准协议版（原生 tool 字段），1=模拟协议版
    pub prompt_mode: u8,
    /// 自动重试次数（0~5）：模型请求遇 429/5xx/断线/超时自动退避重试
    pub retry_max: u64,
    /// 自动重试退避基数（毫秒）
    pub retry_base_ms: u64,
    /// 检查到的最新版本（None = 尚未检查 / 检查失败）
    pub update_release: Option<crate::updater::Release>,
    /// 软件版本更新渠道：国内版走 Gitee，国际版走 GitHub
    pub update_channel: crate::updater::Channel,
    /// 更新检查/下载中（UI 防重复点击）
    pub update_busy: bool,
    tx: Sender<ResultMsg>,
    rx: Receiver<ResultMsg>,
    model_generation: u64,
    last_models_sync: std::time::Instant,
}
/// 解析 /v1/models：只依赖 id；上下文/输出/速度缺失时按 0 处理。
fn parse_models(data: &[Value]) -> (Vec<String>, HashMap<String, ModelMeta>) {
    let mut models = Vec::with_capacity(data.len());
    let mut meta = HashMap::new();
    for m in data {
        let Some(raw) = m["id"].as_str() else {
            continue;
        };
        // 中转渠道的模型名带 `EAC/` 层级，定义域只加在最前面：
        // `EAC/xxx` → `aicue/EAC/xxx`，展示与计算都保留 EAC。
        let id = crate::plugins::gateway_model_id(raw);
        if id.is_empty()
            || crate::plugins::gateway_display_name(&id).is_empty()
            || id.len() > 512
            || id.chars().any(char::is_control)
            || meta.contains_key(&id)
        {
            continue;
        }
        models.push(id.clone());
        meta.insert(
            id,
            ModelMeta {
                ctx: m["context_length"]
                    .as_u64()
                    .or_else(|| m["context_window"].as_u64())
                    .unwrap_or(0),
                out: m["max_output_tokens"].as_u64().unwrap_or(0),
                tps: m["tps"].as_u64().unwrap_or(0),
                free: m["free"].as_bool().unwrap_or(false),
                paid: m["paid"].as_bool().unwrap_or(false),
            },
        );
    }
    (models, meta)
}

fn fetch_models(
    base: &str,
    key: &str,
) -> Result<(Vec<String>, HashMap<String, ModelMeta>), String> {
    let response = gateway::get(base, key, "/v1/models")?;
    Ok(parse_models(
        response["data"].as_array().ok_or("模型列表格式无效")?,
    ))
}

impl SettingsState {
    pub fn load() -> Self {
        let mut v = config::read();
        // 清理旧版本遗留的明文令牌 / WS 地址；凭据只保存在系统钥匙串
        let mut dirty = false;
        if let Some(obj) = v.as_object_mut() {
            for k in ["token", "ws_url"] {
                if obj.remove(k).is_some() {
                    dirty = true;
                }
            }
        }
        if dirty {
            let _ = config::write(&v);
        }
        let (tx, rx) = mpsc::channel();
        let base = base_url();
        let address = gateway::base(&base).unwrap_or_default();
        // 配置标记已绑定但系统凭据缺失时，回到未连接状态
        let key_configured = v["bound"].as_bool().unwrap_or(false)
            && !address.is_empty()
            && gateway::key(&address).is_ok();
        let base_url_draft = base.clone();
        let mut s = Self {
            base_url: base,
            base_url_draft,
            key_draft: String::new(),
            model: v["model"].as_str().unwrap_or(DEFAULT_MODEL).into(),
            key_configured,
            status: String::new(),
            models: Vec::new(),
            model_meta: HashMap::new(),
            busy: false,
            syncing_models: false,
            access_mode: v["access_mode"]
                .as_u64()
                .map(|m| m.min(2) as usize)
                .unwrap_or_else(|| {
                    if v["workspace_only"].as_bool().unwrap_or(true) {
                        0
                    } else {
                        1
                    }
                }),
            thinking_level: v["thinking_level"].as_u64().unwrap_or(4).min(4) as usize,
            prompt_mode: config::prompt_mode(),
            retry_max: config::retry_max_of(&v),
            retry_base_ms: config::retry_base_ms_of(&v),
            update_release: None,
            update_channel: crate::updater::Channel::from_config(v["update_channel"].as_str()),
            update_busy: false,
            tx,
            rx,
            model_generation: 0,
            last_models_sync: std::time::Instant::now(),
        };
        // 未连接但已装插件模型通道：默认选中第一个插件模型，
        // 否则首轮请求必然打到没有凭据的网关。
        if !s.key_configured && crate::plugins::model_meta(&s.model).is_none() {
            if let Some(id) = crate::plugins::model_ids().first() {
                s.model = id.clone();
            }
        }
        s
    }
    pub fn gateway_edited(&self) -> bool {
        self.base_url_draft.trim() != self.base_url.trim()
    }

    pub fn address_edited(&mut self) {
        self.key_draft.clear();
        self.status.clear();
    }

    pub fn apply_base_url(&mut self) {
        if self.busy {
            return;
        }
        let raw = self.base_url_draft.trim().to_string();
        let b = match gateway::base(&raw) {
            Ok(b) => b,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        if base_url_override().is_some_and(|s| gateway::base(&s).ok().as_ref() != Some(&b)) {
            self.status = "API 地址由 CODING01_BASE_URL 指定，请先修改该环境变量".into();
            return;
        }
        let mut c = match config::try_read() {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let connected = gateway::key(&b).is_ok();
        c["bound"] = json!(connected);
        c["base_url"] = json!(format!("{b}/v1"));
        if let Err(e) = config::write(&c) {
            self.status = e;
            return;
        }
        self.invalidate_models();
        if gateway::base(&self.base_url).ok().as_ref() != Some(&b) {
            self.key_draft.clear();
        }
        self.base_url = format!("{b}/v1");
        self.base_url_draft.clone_from(&self.base_url);
        self.key_configured = connected;
        self.status.clear();
        self.models.clear();
        self.model_meta.clear();
        if connected {
            self.sync_models();
        }
        crate::ui::toast::info("已保存API 设置");
    }

    /// 保存并验证 API Key：校验通过后写入系统凭据管理器并同步模型列表。
    pub fn apply_key(&mut self) {
        if self.busy {
            return;
        }
        if self.gateway_edited() {
            self.status = "API 地址有改动，请先保存 API 设置".into();
            return;
        }
        let b = match gateway::base(&self.base_url) {
            Ok(b) => b,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let key = self.key_draft.trim().to_string();
        if key.is_empty() {
            self.status = "请输入 API Key".into();
            return;
        }
        self.busy = true;
        self.invalidate_models();
        let generation = self.model_generation;
        self.status = "正在验证 API Key…".into();
        let tx = self.tx.clone();
        let model = self.model.clone();
        std::thread::spawn(move || {
            let r: Result<(), String> = (|| {
                let (models, meta) = fetch_models(&b, &key)?;
                gateway::save_key(&b, &key)?;
                persist(&b, &model)?;
                let _ = tx.send(ResultMsg::Models(generation, models, meta));
                Ok(())
            })();
            if let Err(e) = r {
                let _ = tx.send(ResultMsg::SyncError(e));
            }
        });
    }
    /// 清空设置页底部的临时状态文字（新会话、切换页面时调用）。
    pub fn clear_status(&mut self) {
        self.status.clear();
    }

    fn note_ok(&self, msg: impl Into<String>) {
        crate::ui::toast::info(msg);
    }
    pub fn thinking_label(&self) -> &'static str {
        config::thinking_label(self.thinking_level as u64)
    }
    /// 思考强度直接写入配置，下一轮请求即时生效。
    pub fn set_thinking_level(&mut self, level: usize) {
        let mut c = config::read();
        let previous = c["thinking_level"].as_u64().unwrap_or(4).min(4) as usize;
        self.thinking_level = level.min(4);
        c["thinking_level"] = json!(self.thinking_level);
        if let Err(e) = config::write(&c) {
            self.thinking_level = previous;
            self.status = format!("无法保存思考强度：{e}");
            crate::ui::toast::error(self.status.clone());
            return;
        }
        self.status = "已更新思考强度".into();
    }
    pub fn access_label(&self) -> &'static str {
        match self.access_mode {
            0 => "普通模式",
            1 => "自主模式",
            _ => "完全访问",
        }
    }
    /// 访问模式由内置 Agent 桥在执行工具前读取，无需重启运行时。
    pub fn set_access_mode(&mut self, mode: usize) {
        self.access_mode = mode.min(2);
        let mut c = config::read();
        c["access_mode"] = json!(self.access_mode);
        let _ = config::write(&c);
        self.status = "已更新访问模式".into();
    }
    /// 保存自动重试设置；默认值不写进配置（保持 config.json 干净）。
    pub fn set_retry(&mut self, max: u64, base_ms: u64) {
        self.retry_max = max.min(config::RETRY_MAX_CAP);
        self.retry_base_ms = base_ms.clamp(100, config::RETRY_BASE_MS_CAP);
        let mut c = config::read();
        config::apply_retry(&mut c, self.retry_max, self.retry_base_ms);
        let _ = config::write(&c);
        self.status = "已更新自动重试设置".into();
    }
    pub fn set_update_channel(&mut self, channel: crate::updater::Channel) {
        if self.update_channel == channel {
            return;
        }
        self.update_channel = channel;
        let mut c = config::read();
        c["update_channel"] = json!(channel.as_str());
        let _ = config::write(&c);
        self.note_ok(format!("已切换为{}", channel.label()));
    }

    /// 后台检查更新；结果通过 `tick()` 回到 UI 线程。
    pub fn check_update(&mut self) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.note_ok("正在检查更新…");
        let tx = self.tx.clone();
        let channel = self.update_channel;
        std::thread::spawn(move || match crate::updater::check_for(channel) {
            Ok(rel) => {
                let newer =
                    crate::updater::version_gt(&rel.version, crate::updater::CURRENT_VERSION);
                let _ = tx.send(ResultMsg::UpdateChecked(newer.then_some(rel)));
            }
            Err(e) => {
                let _ = tx.send(ResultMsg::UpdateFailed(e));
            }
        });
    }

    /// 下载并安装更新（只替换 exe，data/ 与插件/技能目录保持原样）。
    pub fn install_update(&mut self, rel: crate::updater::Release) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.note_ok("正在下载更新…");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = crate::updater::download_and_install(&rel);
            let _ = tx.send(match result {
                Ok(()) => ResultMsg::UpdateReady,
                Err(e) => ResultMsg::UpdateFailed(e),
            });
        });
    }

    pub fn prompt_label(&self) -> &'static str {
        match self.prompt_mode {
            1 => "模拟协议",
            _ => "标准协议",
        }
    }

    /// 提示模式的说明文案（保留给设置页说明用）。
    #[allow(dead_code)]
    pub fn prompt_desc(&self) -> &'static str {
        match self.prompt_mode {
            1 => "模拟协议，兼容纯网页端模型、无系统提示词模型",
            _ => "标准协议，兼容正常模型接口",
        }
    }
    /// 提示词风格直接写配置，下一轮请求立即生效，无需重启。
    pub fn set_prompt_mode(&mut self, mode: u8) {
        self.prompt_mode = mode.min(1);
        let mut c = config::read();
        c["prompt_mode"] = json!(self.prompt_mode);
        let _ = config::write(&c);
        self.status = match self.prompt_mode {
            1 => "已切换到模拟协议（兼容纯网页端、无系统提示词的模型）".into(),
            _ => "已切换到标准协议（兼容正常模型接口）".into(),
        };
    }
    /// 当前模型的上下文上限（0=未标注）。优先级：
    /// 网关 `/models` 上报 > 插件清单声明 > 上游实测。
    pub fn context_limit(&self, model: &str) -> f32 {
        if let Some(ctx) = self.model_meta.get(model).map(|m| m.ctx).filter(|v| *v > 0) {
            return ctx as f32;
        }
        crate::plugins::live_ctx(model) as f32
    }
    /// 网关显示名：取地址的主机部分，未配置时返回空。
    pub fn gateway_host(&self) -> String {
        reqwest::Url::parse(&self.base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default()
    }
    /// 凭据被网关判定失效：清除本地状态，下次启动回到未连接状态
    fn clear_auth(&mut self) {
        self.invalidate_models();
        self.key_configured = false;
        self.models.clear();
        self.model_meta.clear();
        if let Ok(b) = gateway::base(&self.base_url) {
            let _ = gateway::forget(&b);
        }
        let mut c = config::read();
        c["bound"] = json!(false);
        let _ = config::write(&c);
    }
    /// 切换网关、换 Key 或退出时，丢弃旧请求的结果（包括旧的 401）。
    fn invalidate_models(&mut self) {
        self.model_generation = self.model_generation.wrapping_add(1);
        self.syncing_models = false;
    }
    pub fn tick(&mut self) {
        while let Ok(r) = self.rx.try_recv() {
            match r {
                ResultMsg::LoggedOut => {
                    self.busy = false;
                    self.syncing_models = false;
                    self.key_configured = false;
                    self.models.clear();
                    self.model_meta.clear();
                    self.status = "已断开连接".into();
                }
                ResultMsg::UpdateChecked(rel) => {
                    self.update_busy = false;
                    match rel {
                        Some(r) => {
                            crate::ui::toast::success(format!("发现新版本 v{}", r.version));
                            self.update_release = Some(r);
                        }
                        None => {
                            self.update_release = None;
                            crate::ui::toast::success(format!(
                                "已是最新版本 v{}",
                                crate::updater::CURRENT_VERSION
                            ));
                        }
                    }
                }
                ResultMsg::UpdateFailed(e) => {
                    self.update_busy = false;
                    crate::ui::toast::error(e);
                }
                ResultMsg::UpdateReady => {
                    self.update_busy = false;
                    crate::ui::toast::success("更新已安装，正在启动新版本…");
                }
                ResultMsg::SyncError(e) => {
                    self.busy = false;
                    self.status = format!("连接失败：{e}");
                }
                ResultMsg::Models(generation, models, meta) => {
                    if generation != self.model_generation {
                        continue;
                    }
                    self.busy = false;
                    self.syncing_models = false;
                    self.key_configured = true;
                    self.key_draft.clear();
                    self.status = "已连接模型服务".into();
                    self.models = models;
                    self.model_meta = meta;
                    // 老版本存的是不带定义域的裸名，这里补上再比对，
                    // 否则会被当成「模型已下线」而切走。
                    if crate::plugins::is_gateway_model(&self.model) && !self.model.contains('/') {
                        self.model = crate::plugins::gateway_model_id(&self.model);
                    }
                    if self.models.is_empty() {
                        self.status = "服务未返回可用模型".into();
                    }
                    // 模型被管理员下线/改名：自动切到第一个可用模型并应用
                    // 插件通道的选中项不在网关列表里，不能被误判成"已下线"
                    if !self.models.is_empty()
                        && !self.models.iter().any(|m| m == &self.model)
                        && crate::plugins::model_meta(&self.model).is_none()
                    {
                        let old = self.model.clone();
                        self.model = self.models[0].clone();
                        let notice = format!("模型 {old} 已不可用，已切换到 {}", self.model);
                        if self.save() {
                            self.status = notice;
                        }
                    }
                }
                ResultMsg::ModelsError(generation, e) => {
                    if generation != self.model_generation {
                        continue;
                    }
                    self.syncing_models = false;
                    if e == gateway::AUTH_EXPIRED {
                        self.clear_auth();
                    }
                    self.status = format!("模型同步失败：{e}");
                }
            }
        }
        if self.key_configured && !self.syncing_models {
            let stale = self.models.is_empty() && self.last_models_sync.elapsed().as_secs() >= 10;
            if stale || self.last_models_sync.elapsed().as_secs() >= 300 {
                self.sync_models();
            }
        }
    }
    /// 模型列表按需刷新（5 分钟自动刷新；未连接时由设置页手动触发）。
    pub fn sync_models(&mut self) {
        if !self.key_configured || self.busy || self.syncing_models || self.gateway_edited() {
            return;
        }
        self.last_models_sync = std::time::Instant::now();
        self.syncing_models = true;
        let generation = self.model_generation;
        let base = self.base_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let b = gateway::base(&base)?;
                let k = gateway::key(&b)?;
                fetch_models(&b, &k)
            })();
            let _ = tx.send(match r {
                Ok((models, meta)) => ResultMsg::Models(generation, models, meta),
                Err(e) => ResultMsg::ModelsError(generation, e),
            });
        });
    }
    /// 同步保存模型/访问模式/思考强度；内置 Agent 下一轮直接使用新配置。
    pub fn save(&mut self) -> bool {
        if self.busy {
            return false;
        }
        if self.model.trim().is_empty() {
            self.status = "请选择模型".into();
            return false;
        }
        // 插件通道的模型不需要网关凭据，也不该把 `bound` 置真
        let mut cfg = config::read();
        if crate::plugins::model_meta(&self.model).is_none() {
            let b = match gateway::base(&self.base_url) {
                Ok(b) => b,
                Err(e) => {
                    self.status = e;
                    return false;
                }
            };
            if !self.key_configured || gateway::key(&b).is_err() {
                self.status = "请先配置 API Key".into();
                return false;
            }
            cfg["base_url"] = json!(format!("{b}/v1"));
            cfg["bound"] = json!(true);
        }
        cfg["model"] = json!(self.model);
        cfg["access_mode"] = json!(self.access_mode);
        cfg["thinking_level"] = json!(self.thinking_level);
        cfg["prompt_mode"] = json!(self.prompt_mode);
        if let Err(e) = config::write(&cfg) {
            self.status = e;
            return false;
        }
        self.status = "已应用设置".into();
        true
    }
    pub fn logout(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.invalidate_models();
        let base = self.base_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let b = gateway::base(&base)?;
                gateway::forget(&b)?;
                let mut v = config::read();
                v["bound"] = json!(false);
                config::write(&v)?;
                Ok::<(), String>(())
            })();
            let _ = tx.send(match r {
                Ok(()) => ResultMsg::LoggedOut,
                Err(e) => ResultMsg::SyncError(e),
            });
        });
    }
}
fn persist(b: &str, model: &str) -> Result<(), String> {
    let mut v = config::read();
    if let Some(obj) = v.as_object_mut() {
        obj.remove("token");
        obj.remove("ws_url");
    }
    v["base_url"] = json!(format!("{b}/v1"));
    v["model"] = json!(model);
    v["bound"] = json!(true);
    config::write(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_gateway_results_cannot_replace_current_models() {
        crate::agent::with_home("model-sync", |_| {
            let mut s = SettingsState::load();
            s.key_configured = true;
            s.models = vec!["aicue/new".into()];
            let old = s.model_generation;
            s.invalidate_models();
            s.tx.send(ResultMsg::Models(
                old,
                vec!["aicue/old".into()],
                HashMap::new(),
            ))
            .unwrap();
            s.tx.send(ResultMsg::ModelsError(old, gateway::AUTH_EXPIRED.into()))
                .unwrap();
            s.tick();
            assert_eq!(s.models, ["aicue/new"]);
            assert!(s.key_configured);
        });
    }
    #[test]
    fn invalid_and_duplicate_models_are_skipped() {
        let (models, meta) = parse_models(&[
            json!({"id":" "}),
            json!({"id":"EAC/a","free":true}),
            json!({"id":"aicue/EAC/a"}),
            json!({"id":"a\nb"}),
        ]);
        assert_eq!(models, ["aicue/EAC/a"]);
        assert!(meta["aicue/EAC/a"].free);
    }
    #[test]
    fn parses_model_metadata_and_tolerates_missing_fields() {
        let data = vec![
            json!({"id":"a","context_length":128000,"max_output_tokens":4096,"tps":55,"free":true}),
            json!({"id":"b","context_window":64000,"paid":true}),
            json!({"id":"c","paid":true}),
        ];
        let (models, meta) = parse_models(&data);
        // 网关模型统一带定义域前缀，展示与计算都用 `aicue/xxx`
        assert_eq!(
            models,
            vec![
                "aicue/a".to_string(),
                "aicue/b".to_string(),
                "aicue/c".to_string()
            ]
        );
        assert_eq!(
            meta["aicue/a"],
            ModelMeta {
                ctx: 128000,
                out: 4096,
                tps: 55,
                free: true,
                paid: false,
            }
        );
        assert_eq!(meta["aicue/b"].ctx, 64000, "兼容 context_window");
        assert!(meta["aicue/b"].paid);
        // 已经带前缀的名字不重复加
        let (again, _) = parse_models(&[json!({"id":"aicue/EAC/xxx"})]);
        assert_eq!(again, vec!["aicue/EAC/xxx".to_string()]);
        assert_eq!(crate::plugins::gateway_display_name(&again[0]), "EAC/xxx");
    }
}
