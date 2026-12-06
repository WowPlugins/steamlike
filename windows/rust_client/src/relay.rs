// =====================================================================
// relay.rs —— 内嵌服务器中转（client 端）
//
// 作用：在 Winlator 容器内监听 127.0.0.1:3724/8085，把魔兽的 IPv4 连接
// 转发到公网 IPv6 服务器，解决服务端只有 IPv6 的问题。
//
// 实现要点：
//   - eframe 没有异步运行时，这里为每次启动创建独立的 std::thread +
//     tokio current_thread runtime，停止时 join，端口立即释放；
//   - 绑定结果通过 sync_channel 回传给调用方，启动失败能同步提示；
//   - 连接/断开/DNS 变化写入程序统一日志（runtime::log），不另建日志文件；
//   - 配置来自 ClientConfig.relay（rust_client_config.json）。
// =====================================================================

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use sha2::Sha256;
use socket2::{SockRef, TcpKeepalive};
use tokio::io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, RwLock};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use crate::config::RelayConfig;
use crate::runtime;

static RUNNING: AtomicBool = AtomicBool::new(false); // 中转是否运行中
static ACTIVE: AtomicU32 = AtomicU32::new(0); // 当前活动连接数
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None); // 最近一次启动/运行错误
static CONTROL: Mutex<Option<Controller>> = Mutex::new(None); // 当前运行句柄
static LIFECYCLE_LOCK: Mutex<()> = Mutex::new(()); // 串行化启动/停止
static TESTING: AtomicBool = AtomicBool::new(false); // 是否正在测试连接
static TEST_RESULT: Mutex<Option<(bool, String)>> = Mutex::new(None); // (成功?, 文本)

/// 一次启动的运行句柄
struct Controller {
    shutdown: broadcast::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

pub fn active_connections() -> u32 {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn last_error() -> Option<String> {
    LAST_ERROR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn testing() -> bool {
    TESTING.load(Ordering::Relaxed)
}

pub fn test_state() -> Option<(bool, String)> {
    TEST_RESULT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn set_error(msg: &str) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.to_string());
}

/// 按配置启动中转（同步返回绑定结果）
pub fn start(cfg: &RelayConfig) -> Result<(), String> {
    let _lifecycle = LIFECYCLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    if running() {
        return Err("中转已在运行".into());
    }

    let routes = match cfg.validate().and_then(|_| cfg.routes()) {
        Ok(routes) => routes,
        Err(e) => {
            set_error(&e);
            runtime::log(format!("[中转] 启动失败: {e}"));
            return Err(e);
        }
    };

    let (shutdown, _) = broadcast::channel::<()>(1);
    let thread_shutdown = shutdown.clone();
    let (result_tx, result_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_cfg = cfg.clone();

    let thread = std::thread::Builder::new()
        .name("relay".to_string())
        .spawn(move || run_thread(thread_cfg, routes, thread_shutdown, result_tx))
        .map_err(|e| {
            let msg = format!("启动中转线程失败: {e}");
            set_error(&msg);
            msg
        })?;

    match result_rx.recv() {
        Ok(Ok(())) => {
            *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
            RUNNING.store(true, Ordering::SeqCst);
            *CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Controller { shutdown, thread });
            runtime::log("[中转] 已启动");
            Ok(())
        }
        Ok(Err(e)) => {
            let _ = thread.join();
            set_error(&e);
            Err(e)
        }
        Err(_) => {
            let _ = thread.join();
            let msg = "中转线程异常退出".to_string();
            set_error(&msg);
            Err(msg)
        }
    }
}

/// 停止中转并等待线程退出（端口立即释放）
pub fn stop() {
    let _lifecycle = LIFECYCLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let controller = CONTROL.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(controller) = controller {
        let _ = controller.shutdown.send(());
        let _ = controller.thread.join();
        ACTIVE.store(0, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
        runtime::log("[中转] 已停止");
    }
}

/// 测试连接：后台线程解析并尝试建立 TCP，不启动监听
pub fn test_async(cfg: RelayConfig) -> Result<(), String> {
    if TESTING.swap(true, Ordering::SeqCst) {
        return Err("正在测试连接，请稍候".into());
    }
    *TEST_RESULT.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((true, "正在解析并连接…".to_string()));

    std::thread::Builder::new()
        .name("relay_test".to_string())
        .spawn(move || {
            let result = run_test(&cfg);
            *TEST_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(match result {
                Ok(text) => (true, text),
                Err(e) => (false, e),
            });
            TESTING.store(false, Ordering::SeqCst);
        })
        .map_err(|e| {
            TESTING.store(false, Ordering::SeqCst);
            format!("启动测试线程失败: {e}")
        })?;

    Ok(())
}

fn run_test(cfg: &RelayConfig) -> Result<String, String> {
    let routes = cfg.validate().and_then(|_| cfg.routes())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("创建测试运行时失败: {e}"))?;

    rt.block_on(async move {
        let mut lines = Vec::new();
        for (_, target) in routes {
            lines.push(test_target(&target, &cfg.pair_code, cfg.connect_timeout).await?);
        }
        Ok(lines.join("\n"))
    })
}

// ---------------------------------------------------------------------
// 中转线程
// ---------------------------------------------------------------------

fn run_thread(
    cfg: RelayConfig,
    routes: Vec<(String, String)>,
    shutdown: broadcast::Sender<()>,
    result_tx: SyncSender<Result<(), String>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = result_tx.send(Err(format!("创建中转运行时失败: {e}")));
            return;
        }
    };

    rt.block_on(async move {
        // 先绑定全部端口，全部成功才进入运行态
        let mut listeners = Vec::new();
        for (listen, target) in &routes {
            match TcpListener::bind(listen).await {
                Ok(listener) => listeners.push((listener, listen.clone(), target.clone())),
                Err(e) => {
                    let msg = format!("监听 {listen} 失败: {e}（端口可能被占用）");
                    let _ = result_tx.send(Err(msg.clone()));
                    runtime::log(format!("[中转] {msg}"));
                    return;
                }
            }
        }

        let conns: Arc<Mutex<JoinSet<()>>> = Arc::new(Mutex::new(JoinSet::new()));
        let mut tasks: Vec<JoinHandle<()>> = Vec::new();

        for (listener, listen, target) in listeners {
            runtime::log(format!("[中转] 监听 {listen} -> {target}"));
            let rx = shutdown.subscribe();
            let conns = Arc::clone(&conns);
            let cfg = cfg.clone();
            tasks.push(tokio::spawn(async move {
                accept_loop(listener, target, cfg, rx, conns).await;
            }));
        }

        // 先订阅停止信号，再通知调用方启动成功，避免启动后立刻停止时丢信号
        let mut stop_rx = shutdown.subscribe();
        let _ = result_tx.send(Ok(()));
        let _ = stop_rx.recv().await;

        for task in &tasks {
            task.abort();
        }
        let mut set = {
            let mut guard = conns.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *guard, JoinSet::new())
        };
        set.abort_all();
        while set.join_next().await.is_some() {}
        for task in tasks {
            let _ = task.await;
        }

        ACTIVE.store(0, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
        runtime::log("[中转] 监听已停止");
    });
}

// ---------------------------------------------------------------------
// 监听 / 转发
// ---------------------------------------------------------------------

async fn accept_loop(
    listener: TcpListener,
    target: String,
    cfg: RelayConfig,
    mut shutdown: broadcast::Receiver<()>,
    conns: Arc<Mutex<JoinSet<()>>>,
) {
    let cache = Arc::new(DnsCache::new(&target, Duration::from_secs(cfg.dns_ttl)));

    loop {
        tokio::select! {
            _ = shutdown.recv() => break, // 收到停止信号
            accepted = listener.accept() => {
                match accepted {
                    Ok((inbound, peer)) => {
                        let cache = Arc::clone(&cache);
                        let cfg = cfg.clone();
                        let target = target.clone();
                        let peer_text = peer.to_string();
                        {
                            // 锁只覆盖 JoinSet 的同步操作，不跨越 await
                            let mut set = conns.lock().unwrap_or_else(|e| e.into_inner());
                            while set.try_join_next().is_some() {} // 回收已结束任务
                            set.spawn(async move {
                                if let Err(e) =
                                    handle_conn(inbound, peer, target, cfg, cache).await
                                {
                                    runtime::log(format!("[中转] {peer_text}: {e}"));
                                }
                            });
                        }
                    }
                    Err(e) => {
                        runtime::log(format!("[中转] accept 失败: {e}，100ms 后重试"));
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
    }
}

async fn handle_conn(
    mut inbound: TcpStream,
    peer: SocketAddr,
    target: String,
    cfg: RelayConfig,
    cache: Arc<DnsCache>,
) -> std::io::Result<()> {
    ACTIVE.fetch_add(1, Ordering::Relaxed);
    let _guard = ConnGuard; // 任务结束（含 abort）时自减

    set_keepalive(&inbound, cfg.keepalive);
    let _ = inbound.set_nodelay(true);

    let literal = is_literal_ip(&target);
    let mut addr = if literal {
        target.parse::<SocketAddr>().map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("目标地址非法: {e}"))
        })?
    } else {
        cache.pick(false).await?
    };

    let mut outbound = match connect_with_timeout(addr, cfg.connect_timeout).await {
        Ok(stream) => stream,
        Err(first) => {
            if literal {
                return Err(first);
            }
            // DNS 缓存可能指向旧地址：强制重解析后重试一次
            runtime::log(format!("[中转] 连接 {addr} 失败（{first}），强制重解析后重试"));
            addr = cache.pick(true).await?;
            connect_with_timeout(addr, cfg.connect_timeout).await?
        }
    };

    set_keepalive(&outbound, cfg.keepalive);
    let _ = outbound.set_nodelay(true);

    // 服务端启用配对码时必须先完成握手，通过后才允许转发游戏流量
    if let Err(e) = pair_handshake(&mut outbound, &cfg.pair_code).await {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, e));
    }

    runtime::log(format!("[中转] {peer} 已连接 -> {addr}"));
    let (up, down) = copy_bidirectional(&mut inbound, &mut outbound).await?;
    runtime::log(format!(
        "[中转] {peer} 断开（上行 {up} B，下行 {down} B）"
    ));
    Ok(())
}

struct ConnGuard;

impl Drop for ConnGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn connect_with_timeout(addr: SocketAddr, secs: u64) -> std::io::Result<TcpStream> {
    match timeout(Duration::from_secs(secs.max(1)), TcpStream::connect(addr)).await {
        Ok(result) => result,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("连接 {addr} 超时"),
        )),
    }
}

fn set_keepalive(stream: &TcpStream, secs: u64) {
    if secs == 0 {
        return;
    }
    let sock = SockRef::from(stream);
    let _ = sock.set_keepalive(true);
    let _ = sock.set_tcp_keepalive(&TcpKeepalive::new().with_time(Duration::from_secs(secs)));
}

fn is_literal_ip(target: &str) -> bool {
    target.parse::<SocketAddr>().is_ok()
}

// ---------------------------------------------------------------------
// DNS
// ---------------------------------------------------------------------

/// 单条路由的 DNS 缓存（优先 IPv6）
struct DnsCache {
    target: String,
    ttl: Duration,
    cached: RwLock<Option<(SocketAddr, Instant)>>,
}

impl DnsCache {
    fn new(target: &str, ttl: Duration) -> Self {
        Self {
            target: target.to_string(),
            ttl,
            cached: RwLock::new(None),
        }
    }

    async fn pick(&self, force: bool) -> std::io::Result<SocketAddr> {
        if !force && !self.ttl.is_zero() {
            if let Some((addr, at)) = *self.cached.read().await {
                if at.elapsed() < self.ttl {
                    return Ok(addr);
                }
            }
        }
        let addr = resolve_one(&self.target).await?;
        *self.cached.write().await = Some((addr, Instant::now()));
        runtime::log(format!("[中转] DNS {} -> {}", self.target, addr));
        Ok(addr)
    }
}

async fn resolve_one(target: &str) -> std::io::Result<SocketAddr> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host(target).await?.collect();
    addrs
        .iter()
        .copied()
        .find(|a| a.is_ipv6())
        .or_else(|| addrs.first().copied())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{target} 没有解析到任何地址"),
            )
        })
}

async fn test_target(
    target: &str,
    pair_code: &str,
    connect_timeout: u64,
) -> Result<String, String> {
    let addr = resolve_one(target)
        .await
        .map_err(|e| format!("解析 {target} 失败: {e}"))?;
    let start = Instant::now();
    match timeout(
        Duration::from_secs(connect_timeout.max(1)),
        TcpStream::connect(addr),
    )
    .await
    {
        Ok(Ok(mut stream)) => {
            let pair_note = match pair_handshake(&mut stream, pair_code).await {
                Ok(()) if pair_code.trim().is_empty() => "",
                Ok(()) => "，配对成功",
                Err(e) => return Err(format!("{target} -> {addr} {e}")),
            };
            Ok(format!(
                "{target} -> {addr} 连接成功{pair_note}（{} ms）",
                start.elapsed().as_millis()
            ))
        }
        Ok(Err(e)) => Err(format!("{target} -> {addr} 连接失败: {e}")),
        Err(_) => Err(format!("{target} -> {addr} 连接超时")),
    }
}

/// 服务端等待配对码的最长时间（秒），与 rRelay 保持一致
const PAIR_TIMEOUT: Duration = Duration::from_secs(5);

/// 与服务端完成配对码握手（HMAC 挑战响应）。
///
/// 协议（见 rRelay README）：
/// 1. 服务端 → `CHALLENGE <16 字节随机数 hex>\n`
/// 2. 客户端 → `HMAC-SHA256(配对码的 UTF-8 字节, 随机数) 的 hex\n`
/// 3. 服务端 → `OK\n`（通过，开始转发）或 `ERR\n`（拒绝，断开）
///
/// 配对码为空时跳过握手（服务端未启用校验）。
async fn pair_handshake(stream: &mut TcpStream, code: &str) -> Result<(), String> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(());
    }

    let exchange = async {
        // 1. 读取服务端挑战：CHALLENGE <随机数 hex>
        let line = read_line(stream, 128).await?;
        let challenge = String::from_utf8_lossy(&line);
        let challenge = challenge.trim();
        let nonce_hex = challenge.strip_prefix("CHALLENGE ").ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("未收到 CHALLENGE，实际收到: {challenge}"),
            )
        })?;
        let nonce = hex::decode(nonce_hex.trim()).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("CHALLENGE 随机数非法: {e}"),
            )
        })?;

        // 2. 以配对码 UTF-8 字节为 key 计算 HMAC-SHA256，发送 hex
        let mut mac = Hmac::<Sha256>::new_from_slice(code.as_bytes()).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("配对码非法: {e}"),
            )
        })?;
        mac.update(&nonce);
        let signature = hex::encode(mac.finalize().into_bytes());
        stream.write_all(signature.as_bytes()).await?;
        stream.write_all(b"\n").await?;
        stream.flush().await?;

        // 3. 读取校验结果
        let reply = read_line(stream, 16).await?;
        Ok::<String, std::io::Error>(String::from_utf8_lossy(&reply).trim().to_string())
    };

    let reply = timeout(PAIR_TIMEOUT, exchange)
        .await
        .map_err(|_| "等待配对响应超时（5 秒）".to_string())?
        .map_err(|e| format!("配对握手失败: {e}"))?;

    match reply.as_str() {
        "OK" => Ok(()),
        "ERR" => Err("配对码错误，服务器拒绝连接".to_string()),
        other => Err(format!("配对响应异常: {other}")),
    }
}

/// 从流中读取一行（以 `\n` 结尾，兼容 `\r\n`），超过 `max` 字节视为异常
async fn read_line(stream: &mut TcpStream, max: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(16);
    let mut byte = [0u8; 1];
    loop {
        if stream.read(&mut byte).await? == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "服务端在配对阶段断开连接",
            ));
        }
        if byte[0] == b'\n' {
            return Ok(buf);
        }
        buf.push(byte[0]);
        if buf.len() > max {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "配对响应异常（过长）",
            ));
        }
    }
}
