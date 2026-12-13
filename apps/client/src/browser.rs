//! 浏览器操控 Skill — 通过 Chrome DevTools Protocol 驱动本机 Chrome / Edge。
//!
//! 默认无头运行；模型可传 `headless: false` 打开可见窗口。浏览器进程随 Agent 退出而关闭。

use base64::Engine;
use serde_json::{json, Value};
use std::{
    fs,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tungstenite::{connect, stream::MaybeTlsStream, Message, WebSocket};

pub struct BrowserOutcome {
    pub summary: String,
    pub detail: String,
}

pub struct BrowserManager {
    current: Option<Browser>,
    headless: bool,
}

struct Browser {
    child: Child,
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    profile: PathBuf,
    headless: bool,
    port: u16,
    closed: bool,
}

impl BrowserManager {
    pub fn new() -> Self {
        Self {
            current: None,
            headless: true,
        }
    }

    pub fn run(&mut self, args: &Value) -> Result<BrowserOutcome, String> {
        let action = args["action"].as_str().unwrap_or("").trim();
        if action.is_empty() {
            return Err("browser 缺少 action 参数".into());
        }
        if action == "close" {
            self.close();
            return Ok(BrowserOutcome {
                summary: "浏览器已关闭".into(),
                detail: "浏览器进程已结束".into(),
            });
        }
        if action == "status" {
            let detail = match self.current.as_mut() {
                Some(b) => {
                    if b.alive() {
                        format!(
                            "运行中 · 端口 {} · {}",
                            b.port,
                            if b.headless {
                                "无头模式"
                            } else {
                                "可见窗口"
                            }
                        )
                    } else {
                        "未启动".to_string()
                    }
                }
                None => "未启动".to_string(),
            };
            return Ok(BrowserOutcome {
                summary: detail.clone(),
                detail,
            });
        }
        if !matches!(
            action,
            "open"
                | "navigate"
                | "text"
                | "snapshot"
                | "click"
                | "type"
                | "press"
                | "screenshot"
                | "eval"
        ) {
            return Err(format!("未知 browser action：{action}"));
        }
        match action {
            "open" | "navigate" if args["url"].as_str().unwrap_or("").trim().is_empty() => {
                return Err("browser open 需要 url".into());
            }
            "click" | "type" if args["selector"].as_str().unwrap_or("").trim().is_empty() => {
                return Err(format!("browser {action} 需要 selector"));
            }
            "eval" if args["expression"].as_str().unwrap_or("").trim().is_empty() => {
                return Err("browser eval 需要 expression".into());
            }
            _ => {}
        }
        let headless = args["headless"].as_bool().unwrap_or(self.headless);
        self.headless = headless;
        self.ensure(headless)?;
        let b = self.current.as_mut().ok_or("浏览器未启动")?;
        match action {
            "open" | "navigate" => {
                let url = args["url"].as_str().unwrap_or("").trim();
                if url.is_empty() {
                    return Err("browser open 需要 url".into());
                }
                b.navigate(url)
            }
            "text" | "snapshot" => b.page_info(),
            "click" => {
                let selector = args["selector"].as_str().unwrap_or("").trim();
                if selector.is_empty() {
                    return Err("browser click 需要 selector".into());
                }
                b.click(selector)
            }
            "type" => {
                let selector = args["selector"].as_str().unwrap_or("").trim();
                let text = args["text"].as_str().unwrap_or("");
                if selector.is_empty() {
                    return Err("browser type 需要 selector".into());
                }
                b.type_text(selector, text)
            }
            "press" => {
                let key = args["key"].as_str().unwrap_or("Enter");
                b.press(key)
            }
            "screenshot" => b.screenshot(),
            "eval" => {
                let expression = args["expression"].as_str().unwrap_or("").trim();
                if expression.is_empty() {
                    return Err("browser eval 需要 expression".into());
                }
                let v = b.eval(expression)?;
                let detail = match v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                Ok(BrowserOutcome {
                    summary: format!("网页脚本返回 {} 字符", detail.chars().count()),
                    detail: truncate(&detail, 24_000),
                })
            }
            other => Err(format!("未知 browser action：{other}")),
        }
    }

    pub fn close(&mut self) {
        if let Some(mut b) = self.current.take() {
            b.close();
        }
    }

    fn ensure(&mut self, headless: bool) -> Result<(), String> {
        if let Some(b) = &mut self.current {
            if b.alive() && b.headless == headless {
                return Ok(());
            }
            b.close();
            self.current = None;
        }
        self.current = Some(Browser::launch(headless)?);
        Ok(())
    }
}

impl Drop for BrowserManager {
    fn drop(&mut self) {
        self.close();
    }
}

impl Browser {
    fn launch(headless: bool) -> Result<Self, String> {
        let exe = find_browser()?;
        let profile = crate::config::data_dir().join("browser-profile");
        fs::create_dir_all(&profile).map_err(|e| format!("创建浏览器配置目录失败：{e}"))?;
        kill_stale(&profile);
        let port = {
            let listener =
                TcpListener::bind("127.0.0.1:0").map_err(|e| format!("分配调试端口失败：{e}"))?;
            listener.local_addr().map_err(|e| e.to_string())?.port()
        };
        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg("--remote-debugging-address=127.0.0.1")
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-default-apps",
                "--disable-extensions",
                "--disable-sync",
                "--metrics-recording-only",
                "--mute-audio",
                "--window-size=1280,900",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if headless {
            cmd.arg("--headless=new");
        }
        cmd.arg("about:blank");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("启动浏览器失败（{}）：{e}", exe.display()))?;
        let pid_path = profile.join("browser.pid");
        let _ = fs::write(&pid_path, child.id().to_string());
        let client = match reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(3))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(&pid_path);
                return Err(e.to_string());
            }
        };
        let mut ws_url: Option<String> = None;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            if let Ok(resp) = client
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .send()
            {
                if let Ok(v) = resp.json::<Value>() {
                    if let Some(arr) = v.as_array() {
                        for target in arr {
                            if target["type"].as_str() == Some("page") {
                                if let Some(ws) = target["webSocketDebuggerUrl"].as_str() {
                                    ws_url = Some(ws.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if ws_url.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if ws_url.is_none() {
            // 某些版本启动后没有默认页面，显式创建一个
            if let Ok(resp) = client
                .put(format!("http://127.0.0.1:{port}/json/new?about:blank"))
                .send()
            {
                if let Ok(v) = resp.json::<Value>() {
                    ws_url = v["webSocketDebuggerUrl"].as_str().map(String::from);
                }
            }
        }
        let Some(ws_url) = ws_url else {
            let _ = child.kill();
            let _ = fs::remove_file(&pid_path);
            return Err("浏览器启动超时（未找到调试页面）".into());
        };
        let (mut ws, _) = match connect(ws_url.as_str()) {
            Ok(v) => v,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&pid_path);
                return Err(format!("连接浏览器调试端口失败：{e}"));
            }
        };
        if let MaybeTlsStream::Plain(stream) = ws.get_mut() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(25)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        }
        let mut b = Self {
            child,
            ws,
            next_id: 1,
            profile,
            headless,
            port,
            closed: false,
        };
        b.cmd("Page.enable", json!({}))?;
        b.cmd("Runtime.enable", json!({}))?;
        Ok(b)
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let pid = self.child.id();
        // 只在进程仍存活时按 pid 结束进程树，避免 pid 被系统复用后误杀其他进程
        let alive = matches!(self.child.try_wait(), Ok(None));
        let _ = self.ws.close(None);
        if alive {
            #[cfg(windows)]
            {
                taskkill_tree(pid);
            }
            #[cfg(not(windows))]
            {
                let _ = Command::new("kill")
                    .args(["-9", &format!("-{pid}")])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(5) {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if matches!(self.child.try_wait(), Ok(None)) {
                let _ = self.child.kill();
            }
        }
        let _ = self.child.wait();
        let _ = fs::remove_file(self.profile.join("browser.pid"));
    }

    fn cmd(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"id": id, "method": method, "params": params});
        self.ws
            .send(Message::Text(msg.to_string()))
            .map_err(|e| format!("发送浏览器命令失败：{e}"))?;
        loop {
            let message = self
                .ws
                .read()
                .map_err(|e| format!("读取浏览器响应失败：{e}"))?;
            match message {
                Message::Text(text) => {
                    let Ok(v) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    if v["id"].as_u64() != Some(id) {
                        continue;
                    }
                    if !v["error"].is_null() {
                        let err = v["error"]["message"].as_str().unwrap_or("浏览器命令失败");
                        return Err(err.to_string());
                    }
                    return Ok(v["result"].clone());
                }
                Message::Ping(payload) => {
                    let _ = self.ws.send(Message::Pong(payload));
                }
                Message::Close(_) => return Err("浏览器调试连接已关闭".into()),
                _ => {}
            }
        }
    }

    fn eval(&mut self, expression: &str) -> Result<Value, String> {
        let result = self.cmd(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
                "userGesture": true
            }),
        )?;
        if !result["exceptionDetails"].is_null() {
            let text = result["exceptionDetails"]["text"]
                .as_str()
                .unwrap_or("网页脚本异常");
            return Err(text.to_string());
        }
        Ok(result["result"]["value"].clone())
    }

    fn page_info(&mut self) -> Result<BrowserOutcome, String> {
        let v = self.eval(
            "({title:document.title,url:location.href,text:(document.body?document.body.innerText:'')})",
        )?;
        let title = v["title"].as_str().unwrap_or("");
        let url = v["url"].as_str().unwrap_or("");
        let text = v["text"].as_str().unwrap_or("");
        let summary = format!(
            "{} · {}",
            if title.trim().is_empty() {
                "网页"
            } else {
                title.trim()
            },
            url
        );
        Ok(BrowserOutcome {
            summary: truncate(&summary, 120),
            detail: truncate(text, 24_000),
        })
    }

    fn navigate(&mut self, url: &str) -> Result<BrowserOutcome, String> {
        let parsed = reqwest::Url::parse(url).map_err(|_| "无效的网页地址")?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err("只允许 http/https 地址".into());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("网页地址不能包含用户名或密码".into());
        }
        self.cmd("Page.navigate", json!({"url": url}))?;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(12) {
            std::thread::sleep(Duration::from_millis(200));
            if let Ok(v) = self.eval("document.readyState") {
                if v.as_str() == Some("complete") {
                    break;
                }
            }
        }
        self.page_info()
    }

    fn click(&mut self, selector: &str) -> Result<BrowserOutcome, String> {
        let sel = serde_json::to_string(selector).map_err(|e| e.to_string())?;
        let expr = format!(
            "(()=>{{const el=document.querySelector({sel});if(!el)return {{ok:false,error:'selector not found'}};el.scrollIntoView({{block:'center'}});el.click();return {{ok:true,text:(el.innerText||el.value||'').slice(0,300)}};}})()"
        );
        let v = self.eval(&expr)?;
        if !v["ok"].as_bool().unwrap_or(false) {
            return Err(v["error"].as_str().unwrap_or("未找到元素").to_string());
        }
        std::thread::sleep(Duration::from_millis(500));
        self.page_info()
    }

    fn type_text(&mut self, selector: &str, text: &str) -> Result<BrowserOutcome, String> {
        let sel = serde_json::to_string(selector).map_err(|e| e.to_string())?;
        let txt = serde_json::to_string(text).map_err(|e| e.to_string())?;
        let expr = format!(
            "(()=>{{const el=document.querySelector({sel});if(!el)return {{ok:false,error:'selector not found'}};el.focus();const t={txt};if('value' in el){{const proto=el.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;const setter=Object.getOwnPropertyDescriptor(proto,'value')?.set;if(setter)setter.call(el,t);else el.value=t;el.dispatchEvent(new Event('input',{{bubbles:true}}));el.dispatchEvent(new Event('change',{{bubbles:true}}));}}else{{el.textContent=t;el.dispatchEvent(new InputEvent('input',{{bubbles:true,inputType:'insertText',data:t}}));}}return {{ok:true}};}})()"
        );
        let v = self.eval(&expr)?;
        if !v["ok"].as_bool().unwrap_or(false) {
            return Err(v["error"].as_str().unwrap_or("未找到元素").to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
        self.page_info()
    }

    fn press(&mut self, key: &str) -> Result<BrowserOutcome, String> {
        let (code, vk, text) = match key {
            "Enter" => ("Enter", 13, "\r"),
            "Tab" => ("Tab", 9, ""),
            "Escape" => ("Escape", 27, ""),
            other => return Err(format!("暂不支持按键 {other}")),
        };
        self.cmd(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyDown",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": vk,
                "nativeVirtualKeyCode": vk,
                "text": text
            }),
        )?;
        self.cmd(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyUp",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": vk,
                "nativeVirtualKeyCode": vk
            }),
        )?;
        std::thread::sleep(Duration::from_millis(400));
        self.page_info()
    }

    fn screenshot(&mut self) -> Result<BrowserOutcome, String> {
        let v = self.cmd(
            "Page.captureScreenshot",
            json!({"format": "png", "captureBeyondViewport": false}),
        )?;
        let data = v["data"].as_str().ok_or("浏览器未返回截图数据")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| format!("截图解码失败：{e}"))?;
        let dir = crate::agent::workspace().join("browser-shots");
        fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败：{e}"))?;
        let name = format!(
            "shot-{}.png",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let path = dir.join(&name);
        fs::write(&path, bytes).map_err(|e| format!("保存截图失败：{e}"))?;
        let rel = format!("browser-shots/{name}");
        Ok(BrowserOutcome {
            summary: format!("截图 · {rel}"),
            detail: format!(
                "已保存到工作区 {rel}（{} 字节）",
                fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            ),
        })
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.close();
    }
}

fn find_browser() -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        for key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(key) {
                let base = PathBuf::from(base);
                candidates.push(base.join("Google/Chrome/Application/chrome.exe"));
                candidates.push(base.join("Microsoft/Edge/Application/msedge.exe"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for name in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
        ] {
            if let Some(path) = find_in_path(name) {
                candidates.push(path);
            }
        }
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| "未找到 Chrome 或 Edge，请先安装浏览器".into())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(windows)]
fn taskkill_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("taskkill");
    cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.creation_flags(0x0800_0000);
    let _ = cmd.status();
}

fn pid_matches_profile(pid: u32, profile: &Path) -> bool {
    let profile = profile.to_string_lossy().to_lowercase();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script =
            format!("(Get-CimInstance Win32_Process -Filter \"ProcessId={pid}\").CommandLine");
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            return String::from_utf8_lossy(&out.stdout)
                .to_lowercase()
                .contains(&profile);
        }
        false
    }
    #[cfg(target_os = "linux")]
    {
        return fs::read(format!("/proc/{pid}/cmdline"))
            .map(|b| {
                String::from_utf8_lossy(&b)
                    .to_lowercase()
                    .contains(&profile)
            })
            .unwrap_or(false);
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "command="])
            .output();
        return out
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_lowercase()
                    .contains(&profile)
            })
            .unwrap_or(false);
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (pid, profile);
        false
    }
}

fn kill_stale(profile: &Path) {
    let pid_path = profile.join("browser.pid");
    let Ok(text) = fs::read_to_string(&pid_path) else {
        return;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        let _ = fs::remove_file(&pid_path);
        return;
    };
    if pid_matches_profile(pid, profile) {
        #[cfg(windows)]
        {
            taskkill_tree(pid);
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill")
                .args(["-9", &format!("-{pid}")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = Command::new("kill")
                .args(["-9", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    let _ = fs::remove_file(pid_path);
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max).collect();
        format!("{t}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_http::{Response, Server};

    #[test]
    #[ignore]
    fn live_browser_controls_page() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let old_home = std::env::var_os("CODING01_HOME");
        let home = std::env::temp_dir().join(format!("01code-browser-{}", std::process::id()));
        std::env::set_var("CODING01_HOME", &home);
        let server = Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = stop.clone();
        let handle = std::thread::spawn(move || {
            while !stop_server.load(Ordering::Relaxed) {
                match server.recv_timeout(Duration::from_millis(200)) {
                    Ok(Some(req)) => {
                        let html = "<html><head><title>01Code Browser</title></head><body><div id='out'>hello</div><button id='btn' onclick=\"document.getElementById('out').textContent='clicked'\">Go</button></body></html>";
                        let _ = req.respond(
                            Response::from_string(html).with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Content-Type"[..],
                                    &b"text/html"[..],
                                )
                                .unwrap(),
                            ),
                        );
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
        let mut mgr = BrowserManager::new();
        let base = format!("http://127.0.0.1:{port}/");
        eprintln!("[browser] opening {base}");
        let open = mgr
            .run(&json!({"action":"open","url":base,"headless":true}))
            .expect("open");
        eprintln!("[browser] open: {} / {}", open.summary, open.detail);
        assert!(open.detail.contains("hello"), "{}", open.detail);
        eprintln!("[browser] clicking");
        let clicked = mgr
            .run(&json!({"action":"click","selector":"#btn"}))
            .expect("click");
        eprintln!("[browser] click: {}", clicked.detail);
        assert!(clicked.detail.contains("clicked"), "{}", clicked.detail);
        eprintln!("[browser] screenshot");
        let shot = mgr
            .run(&json!({"action":"screenshot"}))
            .expect("screenshot");
        eprintln!("[browser] shot: {}", shot.summary);
        assert!(shot.summary.contains("shot-"));
        mgr.close();
        stop.store(true, Ordering::Relaxed);
        handle.join().ok();
        let _ = std::fs::remove_dir_all(&home);
        match old_home {
            Some(v) => std::env::set_var("CODING01_HOME", v),
            None => std::env::remove_var("CODING01_HOME"),
        }
    }
}
