//! 网关广告弹窗 — 拉取 `/v1/client/ads`，按曝光次数/冷却时间/版本/时间窗口筛选。

use eframe::egui::TextureHandle;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize)]
pub struct Ad {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default = "default_badge")]
    pub badge: String,
    #[serde(default = "default_cta")]
    pub cta: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default = "default_weight")]
    pub weight: u32,
    #[serde(default = "default_displays")]
    pub max_displays: u32,
    #[serde(default = "default_cooldown")]
    pub cooldown_secs: u64,
    #[serde(default)]
    pub starts_at: i64,
    #[serde(default)]
    pub ends_at: i64,
    #[serde(default)]
    pub min_version: String,
    /// modal / corner / inline / tool；未知值按 modal 处理
    #[serde(default = "default_placement")]
    pub placement: String,
    /// 右下角卡片自动收起秒数；0 = 手动关闭
    #[serde(default)]
    pub dismiss_secs: u64,
    /// 仅在当前模型免费时展示
    #[serde(default)]
    pub free_only: bool,
    /// 指定投放模型；空 = 全部
    #[serde(default)]
    pub models: Vec<String>,
    /// 广告图片（https）；空 = 纯文本卡片
    #[serde(default)]
    pub image: String,
    /// card / compact / text
    #[serde(default = "default_layout")]
    pub layout: String,
    /// wide / square / banner
    #[serde(default = "default_ratio")]
    pub image_ratio: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_badge() -> String {
    "推荐".into()
}
fn default_cta() -> String {
    "了解详情".into()
}
fn default_weight() -> u32 {
    1
}
fn default_displays() -> u32 {
    1
}
fn default_cooldown() -> u64 {
    86_400
}
fn default_placement() -> String {
    "modal".into()
}
fn default_enabled() -> bool {
    true
}
fn default_layout() -> String {
    "card".into()
}
fn default_ratio() -> String {
    "wide".into()
}

struct ImageSlot {
    url: String,
    texture: Option<TextureHandle>,
    loading: bool,
    failed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Seen {
    #[serde(default)]
    count: u32,
    #[serde(default)]
    last: i64,
}

#[derive(Default, Serialize, Deserialize)]
struct SeenFile {
    #[serde(default)]
    seen: HashMap<String, Seen>,
}

pub struct AdsState {
    pub current: Option<Ad>,
    pub status: String,
    seen: HashMap<String, Seen>,
    last_fetch: Option<Instant>,
    last_free: Option<bool>,
    last_model: String,
    fetching: bool,
    /// 当前广告是否已经真正渲染过；曝光只在可见时计数
    current_shown: bool,
    /// 当前广告首次可见时间（右下角自动收起）
    shown_at: Option<Instant>,
    base: String,
    images: HashMap<String, ImageSlot>,
    tx: Sender<Result<Vec<Ad>, String>>,
    rx: Receiver<Result<Vec<Ad>, String>>,
    img_tx: Sender<(String, String, Result<Vec<u8>, String>)>,
    img_rx: Receiver<(String, String, Result<Vec<u8>, String>)>,
}

impl AdsState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (img_tx, img_rx) = mpsc::channel();
        let seen = load_seen();
        Self {
            current: None,
            status: String::new(),
            seen,
            last_fetch: None,
            last_free: None,
            last_model: String::new(),
            fetching: false,
            current_shown: false,
            shown_at: None,
            base: String::new(),
            images: HashMap::new(),
            tx,
            rx,
            img_tx,
            img_rx,
        }
    }

    /// 每帧调用；登录后最多每 30 分钟拉取一次。当前模型变化时重新判断定向。
    pub fn tick(
        &mut self,
        ctx: &eframe::egui::Context,
        base_url: &str,
        enabled: bool,
        model: &str,
        free: bool,
    ) {
        self.base = base_url.to_string();
        while let Ok(result) = self.rx.try_recv() {
            self.fetching = false;
            match result {
                Ok(ads) => self.pick(ads, model, free),
                Err(e) => {
                    self.status = format!("广告拉取失败：{e}");
                    // 失败 5 分钟后重试，而不是整整 30 分钟不恢复
                    self.last_fetch = Some(Instant::now() - Duration::from_secs(1_500));
                }
            }
        }
        // 模型或免费状态变化时立刻重新拉取（例如从付费模型切到免费模型）
        if self.last_free != Some(free) || self.last_model != model {
            self.last_free = Some(free);
            self.last_model = model.to_string();
            self.last_fetch = Some(Instant::now() - Duration::from_secs(1_800));
        }
        while let Ok((key, url, result)) = self.img_rx.try_recv() {
            let slot = self.images.entry(key.clone()).or_insert_with(|| ImageSlot {
                url: url.clone(),
                texture: None,
                loading: false,
                failed: false,
            });
            if slot.url != url {
                continue;
            }
            slot.loading = false;
            match result {
                Ok(bytes) => {
                    slot.texture = make_texture(ctx, &key, &bytes);
                    slot.failed = slot.texture.is_none();
                }
                Err(_) => slot.failed = true,
            }
        }
        if self
            .current
            .as_ref()
            .is_some_and(|ad| !ad_matches(ad, model, free))
        {
            self.close();
        }
        self.ensure_image();
        let due = self
            .last_fetch
            .map(|t| t.elapsed() >= Duration::from_secs(1_800))
            .unwrap_or(true);
        if enabled && !self.fetching && due {
            self.fetch(base_url, free);
        }
    }

    pub fn close(&mut self) {
        self.current = None;
        self.current_shown = false;
        self.shown_at = None;
    }

    fn ensure_image(&mut self) {
        let Some(ad) = self.current.as_ref() else {
            return;
        };
        let url = ad.image.trim().to_string();
        if url.is_empty() {
            return;
        }
        let key = ad.id.clone();
        let some = self.images.get(&key);
        if some.is_none() || some.map(|s| s.url != url).unwrap_or(true) {
            self.images.insert(
                key.clone(),
                ImageSlot {
                    url: url.clone(),
                    texture: None,
                    loading: false,
                    failed: false,
                },
            );
        }
        let Some(slot) = self.images.get(&key) else {
            return;
        };
        if slot.texture.is_some() || slot.loading || slot.failed {
            return;
        }
        if !image_url_ok(&url) {
            if let Some(s) = self.images.get_mut(&key) {
                s.failed = true;
            }
            return;
        }
        if let Some(s) = self.images.get_mut(&key) {
            s.loading = true;
        }
        let tx = self.img_tx.clone();
        std::thread::spawn(move || {
            let result = fetch_image(&url);
            let _ = tx.send((key, url, result));
        });
    }

    pub fn image_texture(&self, ad: &Ad) -> Option<TextureHandle> {
        let slot = self.images.get(&ad.id)?;
        if slot.url != ad.image.trim() {
            return None;
        }
        slot.texture.clone()
    }

    /// 广告真正出现在屏幕上时调用；同一轮只计一次曝光。
    pub fn mark_shown(&mut self) {
        if self.current_shown {
            return;
        }
        let Some(ad) = self.current.as_ref() else {
            return;
        };
        let id = ad.id.clone();
        self.current_shown = true;
        self.shown_at = Some(Instant::now());
        self.mark_seen(&id);
        self.report("impression");
    }

    pub fn report_click(&self) {
        if self.current_shown {
            self.report("click");
        }
    }

    /// 用户主动关闭（或点击 CTA）时上报关闭；定向失效等内部关闭不计。
    pub fn dismiss(&mut self) {
        if self.current_shown {
            self.report("close");
        }
        self.close();
    }

    fn report(&self, event: &str) {
        let Some(ad) = self.current.as_ref() else {
            return;
        };
        let ad_id = ad.id.clone();
        if ad_id.is_empty() || self.base.is_empty() {
            return;
        }
        let base = self.base.clone();
        let event = event.to_string();
        std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let b = crate::gateway::base(&base)?;
                let k = crate::gateway::key(&b)?;
                crate::gateway::http()?
                    .post(format!("{b}/v1/client/ads/event"))
                    .bearer_auth(k)
                    .header("X-01Code-Client", crate::gateway::CLIENT)
                    .json(&serde_json::json!({"ad_id": ad_id, "event": event}))
                    .send()
                    .map_err(|e| e.to_string())?;
                Ok(())
            })();
            let _ = result;
        });
    }

    /// 右下角自动收起；未设置或尚未展示时返回 false。
    pub fn should_auto_close(&self) -> bool {
        let Some(ad) = self.current.as_ref() else {
            return false;
        };
        if ad.dismiss_secs == 0 {
            return false;
        }
        self.shown_at
            .map(|t| t.elapsed() >= Duration::from_secs(ad.dismiss_secs))
            .unwrap_or(false)
    }

    fn fetch(&mut self, base_url: &str, free: bool) {
        self.fetching = true;
        self.last_fetch = Some(Instant::now());
        let base = base_url.to_string();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let b = crate::gateway::base(&base)?;
                let k = crate::gateway::key(&b)?;
                let path = if free {
                    "/v1/client/ads?free=1"
                } else {
                    "/v1/client/ads?free=0"
                };
                let v = crate::gateway::get(&b, &k, path)?;
                let arr = v
                    .get("ads")
                    .and_then(Value::as_array)
                    .or_else(|| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let ads = arr
                    .into_iter()
                    .filter_map(|x| serde_json::from_value::<Ad>(x).ok())
                    .map(|mut ad| {
                        if !matches!(
                            ad.placement.as_str(),
                            "modal" | "corner" | "inline" | "tool"
                        ) {
                            ad.placement = "modal".into();
                        }
                        ad
                    })
                    .collect::<Vec<_>>();
                Ok(ads)
            })();
            let _ = tx.send(result);
        });
    }

    fn pick(&mut self, ads: Vec<Ad>, model: &str, free: bool) {
        let now = unix_now();
        let mut eligible: Vec<Ad> = ads
            .into_iter()
            .filter(|ad| {
                if !ad_matches(ad, model, free) {
                    return false;
                }
                let seen = self.seen.get(&ad.id);
                let max = ad.max_displays.max(1);
                if seen.map(|s| s.count >= max).unwrap_or(false) {
                    return false;
                }
                if let Some(seen) = seen {
                    let cooldown = ad.cooldown_secs.max(60) as i64;
                    if seen.last > 0 && now - seen.last < cooldown {
                        return false;
                    }
                }
                true
            })
            .collect();
        if eligible.is_empty() {
            self.status = "暂无可用广告".into();
            return;
        }
        let total: u32 = eligible.iter().map(|a| a.weight.max(1)).sum();
        let mut roll = rand::random::<u32>() % total.max(1);
        let mut chosen = eligible.pop().unwrap();
        for ad in eligible {
            let w = ad.weight.max(1);
            if roll < w {
                chosen = ad;
                break;
            }
            roll = roll.saturating_sub(w);
        }
        self.status = format!("广告：{}", chosen.title);
        self.current = Some(chosen);
        self.current_shown = false;
        self.shown_at = None;
    }

    fn mark_seen(&mut self, id: &str) {
        let entry = self.seen.entry(id.to_string()).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last = unix_now();
        if self.seen.len() > 200 {
            let mut keys: Vec<String> = self.seen.keys().cloned().collect();
            keys.sort_by_key(|k| self.seen.get(k).map(|s| s.last).unwrap_or(0));
            for k in keys.into_iter().take(self.seen.len() - 200) {
                self.seen.remove(&k);
            }
        }
        let file = SeenFile {
            seen: self.seen.clone(),
        };
        if let Ok(v) = serde_json::to_value(file) {
            let _ = crate::config::private_write(&ads_path(), &v);
        }
    }
}

fn image_url_ok(raw: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    let loopback = u
        .host_str()
        .map(|h| {
            h == "localhost"
                || h == "::1"
                || h.parse::<std::net::IpAddr>()
                    .map(|ip| ip.is_loopback())
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    matches!(u.scheme(), "https") || (u.scheme() == "http" && loopback)
}

fn fetch_image(url: &str) -> Result<Vec<u8>, String> {
    if !image_url_ok(url) {
        return Err("图片地址必须使用 https".into());
    }
    let r = crate::gateway::http()?
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("图片 HTTP {}", r.status().as_u16()));
    }
    if let Some(len) = r.content_length() {
        if len > 4 * 1024 * 1024 {
            return Err("图片超过 4MB".into());
        }
    }
    let bytes = r.bytes().map_err(|e| e.to_string())?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("图片超过 4MB".into());
    }
    Ok(bytes.to_vec())
}

fn make_texture(ctx: &eframe::egui::Context, key: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 8000 || h > 8000 || w as u64 * h as u64 > 40_000_000 {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.thumbnail(1400, 1400).to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let color =
        eframe::egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    Some(ctx.load_texture(
        format!("ad_img_{key}_{w}x{h}"),
        color,
        eframe::egui::TextureOptions::LINEAR,
    ))
}

/// 当前模型/免费状态是否满足广告定向；时间窗与最低版本也在这里统一判断。
fn ad_matches(ad: &Ad, model: &str, free: bool) -> bool {
    if !ad.enabled || ad.id.trim().is_empty() || ad.title.trim().is_empty() {
        return false;
    }
    if ad.free_only && !free {
        return false;
    }
    if !ad.models.is_empty() && !ad.models.iter().any(|m| m == model) {
        return false;
    }
    let now = unix_now();
    if ad.starts_at > 0 && now < ad.starts_at {
        return false;
    }
    if ad.ends_at > 0 && now > ad.ends_at {
        return false;
    }
    version_at_least(env!("CARGO_PKG_VERSION"), &ad.min_version)
}

fn ads_path() -> std::path::PathBuf {
    crate::config::data_dir().join("ads.json")
}

fn load_seen() -> HashMap<String, Seen> {
    std::fs::read(ads_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<SeenFile>(&b).ok())
        .map(|f| f.seen)
        .unwrap_or_default()
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn version_at_least(current: &str, minimum: &str) -> bool {
    let min = minimum.trim();
    if min.is_empty() {
        return true;
    }
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let a = parse(current);
    let b = parse(min);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(version_at_least("0.0.1", "0.0.1"));
        assert!(version_at_least("1.2.0", "1.1.9"));
        assert!(!version_at_least("0.0.1", "0.0.2"));
        assert!(version_at_least("0.0.1", ""));
    }

    fn ad() -> Ad {
        Ad {
            id: "demo".into(),
            title: "demo".into(),
            body: String::new(),
            badge: "推荐".into(),
            cta: "了解详情".into(),
            url: String::new(),
            accent: String::new(),
            weight: 1,
            max_displays: 1,
            cooldown_secs: 86_400,
            starts_at: 0,
            ends_at: 0,
            min_version: String::new(),
            placement: "modal".into(),
            dismiss_secs: 0,
            free_only: false,
            models: Vec::new(),
            image: String::new(),
            layout: "card".into(),
            image_ratio: "wide".into(),
            enabled: true,
        }
    }

    #[test]
    fn targeting_and_placement_fields() {
        let mut a = ad();
        assert!(ad_matches(&a, "auto", false));
        a.free_only = true;
        assert!(!ad_matches(&a, "auto", false));
        assert!(ad_matches(&a, "auto", true));
        a.models = vec!["auto".into()];
        assert!(!ad_matches(&a, "other", true));
        assert!(ad_matches(&a, "auto", true));
        a.enabled = false;
        assert!(!ad_matches(&a, "auto", true));
        a.enabled = true;
        a.min_version = "9.9.9".into();
        assert!(!ad_matches(&a, "auto", true));
        let raw = serde_json::json!({"id":"x","title":"t","placement":"corner","free_only":true,"models":["a"]});
        let parsed: Ad = serde_json::from_value(raw).unwrap();
        assert_eq!(parsed.placement, "corner");
        assert!(parsed.free_only);
        assert!(parsed.enabled);
    }
}
