use crate::{config, gateway};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
pub const DEFAULT_BASE_URL: &str = "https://ai.gzmath.cn/v1";
pub const DEFAULT_MODEL: &str = "auto/deepseek-flash";
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelMeta {
    pub ctx: u64,
    pub out: u64,
    pub tps: u64,
    pub free: bool,
    pub paid: bool,
    /// 01Code 官方客户端限免（金色「限免」）
    pub limited_free: bool,
    /// 01Code 官方客户端折扣百分比（绿色「50%」）
    pub discount: f64,
    /// 广告模型（AD 标识：使用时由上游展示广告换免费额度，不等于限免）
    pub ads: bool,
}
pub enum ResultMsg {
    LoggedOut,
    Notice(String),
    Code {
        code: String,
        url: String,
        expires_in: u64,
    },
    Bound,
    LoginFailed(String),
    SyncError(String),
    Account(Value, Vec<Value>),
    Models(Vec<String>, HashMap<String, ModelMeta>),
    ModelsError(String),
    UpdateChecked(Option<crate::updater::Release>),
    UpdateFailed(String),
    UpdateReady,
}
pub struct SettingsState {
    pub base_url: String,
    pub model: String,
    pub key_configured: bool,
    pub status: String,
    pub models: Vec<String>,
    pub model_meta: HashMap<String, ModelMeta>,
    pub devices: Vec<Value>,
    pub account: Value,
    pub device_code: String,
    pub verification_uri: String,
    pub device_expires: Option<std::time::Instant>,
    pub busy: bool,
    pub syncing: bool,
    pub syncing_models: bool,
    /// 设备登录流程进行中（防止重复点击生成多个验证码/浏览器页）
    pub logging_in: bool,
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
    cancel: Arc<AtomicBool>,
    last_sync: std::time::Instant,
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
        let ads = m["ads"]
            .as_bool()
            .unwrap_or_else(|| crate::plugins::is_ad_model(&id));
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
                limited_free: m["limited_free"].as_bool().unwrap_or(false),
                discount: m["discount"].as_f64().unwrap_or(0.0),
                ads,
            },
        );
    }
    (models, meta)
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
        let base = DEFAULT_BASE_URL.to_string();
        // 仅网页登录:配置标记已绑定但系统凭据缺失时,回到未登录状态
        let mut key_configured = v["bound"].as_bool().unwrap_or(false);
        if key_configured {
            key_configured = gateway::base(&base).is_ok_and(|b| gateway::key(&b).is_ok());
        }
        let mut s = Self {
            base_url: base,
            model: v["model"].as_str().unwrap_or(DEFAULT_MODEL).into(),
            key_configured,
            status: String::new(),
            models: Vec::new(),
            model_meta: HashMap::new(),
            devices: Vec::new(),
            account: Value::Null,
            device_code: String::new(),
            verification_uri: String::new(),
            device_expires: None,
            busy: false,
            syncing: false,
            syncing_models: false,
            logging_in: false,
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
            cancel: Arc::new(AtomicBool::new(false)),
            last_sync: std::time::Instant::now(),
            last_models_sync: std::time::Instant::now(),
        };
        // 未登录但已装插件模型通道：默认选中第一个插件模型，
        // 否则首轮请求必然打到没有凭据的官方网关。
        if !s.key_configured && crate::plugins::model_meta(&s.model).is_none() {
            if let Some(id) = crate::plugins::model_ids().first() {
                s.model = id.clone();
            }
        }
        s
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
        self.thinking_level = level.min(4);
        let mut c = config::read();
        c["thinking_level"] = json!(self.thinking_level);
        let _ = config::write(&c);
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

    /// 提示模式的说明文案（保留给设置页说明用；悬浮提示已简化为只显示名称，
    /// 因为两者都以「标准协议」开头会拼出重复）。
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
    /// 网关 `/models` 上报 > 插件清单声明 > 上游实测 > bug 名里的量级。
    pub fn context_limit(&self, model: &str) -> f32 {
        if let Some(ctx) = self.model_meta.get(model).map(|m| m.ctx).filter(|v| *v > 0) {
            return ctx as f32;
        }
        crate::plugins::live_ctx(model) as f32
    }
    /// 设备码剩余有效秒数（未开始登录时为 None）。
    pub fn device_remaining(&self) -> Option<u64> {
        self.device_expires.map(|t| {
            t.saturating_duration_since(std::time::Instant::now())
                .as_secs()
        })
    }
    /// 账户显示名：优先用户名，其次邮箱；未登录返回空。
    pub fn account_name(&self) -> String {
        for k in ["username", "email", "name"] {
            if let Some(v) = self.account[k].as_str() {
                if !v.trim().is_empty() {
                    return v.trim().to_string();
                }
            }
        }
        String::new()
    }
    /// 凭据被网关判定失效：清除本地状态，下次启动回到未登录
    pub(crate) fn clear_auth(&mut self) {
        self.key_configured = false;
        self.account = Value::Null;
        self.models.clear();
        self.devices.clear();
        self.device_code.clear();
        self.verification_uri.clear();
        self.device_expires = None;
        self.logging_in = false;
        let base = self.base_url.clone();
        std::thread::spawn(move || {
            if let Ok(b) = gateway::base(&base) {
                let _ = gateway::forget(&b);
            }
            let mut c = config::read();
            c["bound"] = json!(false);
            let _ = config::write(&c);
        });
    }
    pub fn tick(&mut self) {
        while let Ok(r) = self.rx.try_recv() {
            match r {
                ResultMsg::LoggedOut => {
                    self.busy = false;
                    self.syncing = false;
                    self.syncing_models = false;
                    self.logging_in = false;
                    self.key_configured = false;
                    self.account = Value::Null;
                    self.models.clear();
                    self.devices.clear();
                    self.device_code.clear();
                    self.verification_uri.clear();
                    self.device_expires = None;
                    self.status = "已退出登录".into();
                }
                ResultMsg::Notice(n) => self.status = n,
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
                ResultMsg::Code {
                    code,
                    url,
                    expires_in,
                } => {
                    self.device_code = code;
                    self.verification_uri = url;
                    self.device_expires = Some(
                        std::time::Instant::now()
                            + std::time::Duration::from_secs(expires_in.max(30)),
                    );
                    self.status = "等待浏览器确认".into();
                }
                ResultMsg::Bound => {
                    self.busy = false;
                    self.syncing = false;
                    self.syncing_models = false;
                    self.logging_in = false;
                    self.key_configured = true;
                    self.device_code.clear();
                    self.verification_uri.clear();
                    self.device_expires = None;
                    self.status = "已登录言灵中转".into();
                    self.last_sync = std::time::Instant::now();
                    self.last_models_sync = std::time::Instant::now();
                    self.sync();
                }
                ResultMsg::LoginFailed(e) => {
                    self.busy = false;
                    self.logging_in = false;
                    self.device_code.clear();
                    self.verification_uri.clear();
                    self.device_expires = None;
                    self.status = e;
                }
                ResultMsg::SyncError(e) => {
                    self.syncing = false;
                    if e.contains("登录已失效") {
                        self.clear_auth();
                    }
                    self.status = format!("同步失败：{e}");
                }
                ResultMsg::Account(me, devices) => {
                    self.syncing = false;
                    if !self.key_configured {
                        continue;
                    }
                    self.account = me;
                    self.devices = devices;
                    self.status = "已同步".into();
                }
                ResultMsg::Models(models, meta) => {
                    self.syncing_models = false;
                    if !self.key_configured {
                        continue;
                    }
                    self.models = models;
                    self.model_meta = meta;
                    // 老版本存的是不带定义域的裸名，这里补上再比对，
                    // 否则会被当成「模型已下线」而切走。
                    if crate::plugins::is_gateway_model(&self.model) && !self.model.contains('/') {
                        self.model = crate::plugins::gateway_model_id(&self.model);
                    }
                    if self.models.is_empty() {
                        self.status = "网关暂无可用模型，请联系管理员接入".into();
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
                ResultMsg::ModelsError(e) => {
                    self.syncing_models = false;
                    if e.contains("登录已失效") {
                        self.clear_auth();
                    }
                    self.status = format!("模型同步失败：{e}");
                }
            }
        }
        if self.key_configured
            && !self.busy
            && !self.syncing
            && self.last_sync.elapsed().as_secs() >= 60
        {
            self.sync();
        }
    }
    pub fn login(&mut self) {
        if self.logging_in {
            self.status = "登录进行中，请在浏览器中确认".into();
            return;
        }
        if self.busy {
            return;
        }
        let b = match gateway::base(&self.base_url) {
            Ok(b) => b,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        self.busy = true;
        self.logging_in = true;
        self.syncing = false;
        self.cancel.store(false, Ordering::Relaxed);
        self.device_code.clear();
        self.verification_uri.clear();
        self.device_expires = None;
        self.status = "正在获取验证码".into();
        let cancel = self.cancel.clone();
        let tx = self.tx.clone();
        let model = self.model.clone();
        std::thread::spawn(move || {
            let r: Result<(), String> = (|| {
                let v = gateway::begin(&b)?;
                let dc = v["device_code"].as_str().ok_or("授权响应无效")?;
                let code = v["user_code"].as_str().ok_or("授权响应无效")?.to_string();
                let url = v["verification_uri"]
                    .as_str()
                    .ok_or("授权响应无效")?
                    .to_string();
                let parsed = reqwest::Url::parse(&url).map_err(|_| "授权地址无效")?;
                let expected = reqwest::Url::parse(&b).map_err(|_| "地址无效")?;
                // 授权页必须与网关同源同协议（生产 https；本地回环允许 http）
                if parsed.origin() != expected.origin() || parsed.scheme() != expected.scheme() {
                    return Err("授权地址与网关不一致".into());
                }
                let ttl = v["expires_in"].as_u64().unwrap_or(600).clamp(60, 600);
                let _ = tx.send(ResultMsg::Code {
                    code,
                    url: url.clone(),
                    expires_in: ttl,
                });
                // 打不开浏览器不影响登录：验证码仍显示在客户端，可手动复制链接
                if open::that(&url).is_err() {
                    let _ = tx.send(ResultMsg::Notice(
                        "无法自动打开浏览器，请手动打开授权页".into(),
                    ));
                }
                let started = std::time::Instant::now();
                let mut interval = v["interval"].as_u64().unwrap_or(5).clamp(5, 60);
                let mut transient = 0u32;
                loop {
                    let remaining = ttl.saturating_sub(started.elapsed().as_secs());
                    if remaining == 0 {
                        return Err("验证码已过期，请重新登录".into());
                    }
                    for _ in 0..interval.min(remaining) * 5 {
                        if cancel.load(Ordering::Relaxed) {
                            return Err("已取消登录".into());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    if started.elapsed().as_secs() >= ttl {
                        return Err("验证码已过期，请重新登录".into());
                    }
                    let result = match gateway::poll(&b, dc) {
                        Ok(v) => {
                            transient = 0;
                            v
                        }
                        Err(e) => {
                            // 慢网络/抖动：最多重试 6 次并逐步退避，避免一次超时中断登录
                            transient += 1;
                            if transient >= 6 {
                                return Err(format!("网络不稳定，登录未完成：{e}"));
                            }
                            std::thread::sleep(std::time::Duration::from_millis(
                                (500 * transient as u64).min(3_000),
                            ));
                            continue;
                        }
                    };
                    if let Some(k) = result["access_token"].as_str() {
                        if cancel.load(Ordering::Relaxed) {
                            let _ = gateway::revoke(&b, k);
                            return Err("已取消登录".into());
                        }
                        if let Err(e) = gateway::save_key(&b, k) {
                            let _ = gateway::revoke(&b, k);
                            return Err(e);
                        }
                        // 凭据已落地但配置写入失败：回滚，避免留下不可用的登录状态
                        if let Err(e) = persist(&b, &model) {
                            let _ = gateway::revoke(&b, k);
                            return Err(e);
                        }
                        let mut cfg = config::read();
                        cfg["auth_mode"] = json!("device");
                        let _ = config::write(&cfg);
                        return Ok(());
                    }
                    let desc = result["error_description"].as_str().unwrap_or("");
                    match result["error"].as_str() {
                        Some("authorization_pending") => {}
                        Some("slow_down") => interval = (interval + 5).min(120),
                        Some("access_denied") => return Err("登录请求已被拒绝".into()),
                        Some("expired_token") => return Err("验证码已过期".into()),
                        Some(_) if !desc.is_empty() => return Err(format!("设备授权失败：{desc}")),
                        Some(other) => return Err(format!("设备授权失败：{other}")),
                        None => return Err("设备授权失败".into()),
                    }
                }
            })();
            let _ = tx.send(match r {
                Ok(()) => ResultMsg::Bound,
                Err(e) => ResultMsg::LoginFailed(e),
            });
        });
    }
    pub fn cancel_login(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.device_code.clear();
        self.verification_uri.clear();
        self.device_expires = None;
        self.status = "正在取消登录…".into();
    }
    /// 账户每 60 秒同步；模型列表较慢（网关侧可能 10s+），5 分钟或按需刷新
    pub fn sync(&mut self) {
        self.sync_account();
        if self.models.is_empty() || self.last_models_sync.elapsed().as_secs() >= 300 {
            self.sync_models();
        }
    }
    pub fn sync_account(&mut self) {
        if self.busy || self.syncing {
            return;
        }
        self.last_sync = std::time::Instant::now();
        self.syncing = true;
        let base = self.base_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let b = gateway::base(&base)?;
                let k = gateway::key(&b)?;
                // 账户是主数据：失败要明确显示；设备列表是可选数据
                let me = gateway::get(&b, &k, "/v1/me")?;
                let devices = optional_get(&b, &k, "/v1/devices")
                    .ok()
                    .and_then(|v| v["rows"].as_array().cloned())
                    .unwrap_or_default();
                // 后台登记设备公钥/刷新 attest token；网关未启用时静默失败
                crate::attest::refresh_async(&b, &k);
                Ok((me, devices))
            })();
            let _ = tx.send(match r {
                Ok((me, devices)) => ResultMsg::Account(me, devices),
                Err(e) => ResultMsg::SyncError(e),
            });
        });
    }
    pub fn sync_models(&mut self) {
        if self.busy || self.syncing_models {
            return;
        }
        self.last_models_sync = std::time::Instant::now();
        self.syncing_models = true;
        let base = self.base_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let b = gateway::base(&base)?;
                let k = gateway::key(&b)?;
                let data = gateway::get(&b, &k, "/v1/models")?["data"]
                    .as_array()
                    .ok_or("模型列表格式无效")?
                    .clone();
                Ok(parse_models(&data))
            })();
            let _ = tx.send(match r {
                Ok((models, meta)) => ResultMsg::Models(models, meta),
                Err(e) => ResultMsg::ModelsError(e),
            });
        });
    }
    /// 同步保存模型/访问模式/思考强度；内置 Agent 下一轮直接使用新配置。
    pub fn save(&mut self) -> bool {
        if self.busy {
            return false;
        }
        let b = match gateway::base(&self.base_url) {
            Ok(b) => b,
            Err(e) => {
                self.status = e;
                return false;
            }
        };
        if self.model.trim().is_empty() {
            self.status = "请选择模型".into();
            return false;
        }
        // 插件通道的模型不需要言灵账号，也不该把 `bound` 置真
        let is_plugin = crate::plugins::model_meta(&self.model).is_some();
        if !is_plugin && gateway::key(&b).is_err() {
            self.status = "请先登录言灵中转".into();
            return false;
        }
        let saved = if is_plugin {
            persist_plugin(&self.model)
        } else {
            persist(&b, &self.model)
        };
        if let Err(e) = saved {
            self.status = e;
            return false;
        }
        let mut cfg = config::read();
        cfg["access_mode"] = json!(self.access_mode);
        cfg["thinking_level"] = json!(self.thinking_level);
        cfg["prompt_mode"] = json!(self.prompt_mode);
        let _ = config::write(&cfg);
        self.status = "已应用设置".into();
        true
    }
    pub fn logout(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let base = self.base_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let b = gateway::base(&base)?;
                // 先撤销远端令牌；离线时仍允许本地退出
                if let Ok(k) = gateway::key(&b) {
                    let _ = gateway::revoke(&b, &k);
                }
                let _ = gateway::forget(&b);
                let mut v = config::read();
                v["bound"] = json!(false);
                v["auth_mode"] = json!("device");
                config::write(&v)?;
                Ok::<(), String>(())
            })();
            let _ = tx.send(match r {
                Ok(()) => ResultMsg::LoggedOut,
                Err(e) => ResultMsg::LoginFailed(e),
            });
        });
    }
}
fn optional_get(b: &str, k: &str, path: &str) -> Result<Value, String> {
    match gateway::get(b, k, path) {
        Ok(v) => Ok(v),
        // 凭据失效必须上抛；其他可选接口失败按空值处理，不阻塞登录状态展示
        Err(e) if e.contains("登录已失效") => Err(e),
        Err(_) => Ok(Value::Null),
    }
}
/// 插件模型只改选中项：不触碰 `bound`（那是言灵账号的登录标记）。
fn persist_plugin(model: &str) -> Result<(), String> {
    let mut v = config::read();
    v["model"] = json!(model);
    config::write(&v)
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
    fn parses_model_metadata_and_tolerates_missing_fields() {
        let data = vec![
            json!({"id":"a","context_length":128000,"max_output_tokens":4096,"tps":55,"free":true}),
            json!({"id":"b","context_window":64000,"paid":true,"limited_free":true}),
            json!({"id":"c","paid":true,"discount":50}),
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
                limited_free: false,
                discount: 0.0,
                ads: false,
            }
        );
        assert_eq!(meta["aicue/b"].ctx, 64000, "兼容 context_window");
        assert!(meta["aicue/b"].paid);
        assert!(meta["aicue/b"].limited_free);
        assert_eq!(meta["aicue/c"].discount, 50.0);
        // 已经带前缀的名字不重复加
        let (again, _) = parse_models(&[json!({"id":"aicue/EAC/xxx"})]);
        assert_eq!(again, vec!["aicue/EAC/xxx".to_string()]);
        assert_eq!(crate::plugins::gateway_display_name(&again[0]), "EAC/xxx");
    }
}
