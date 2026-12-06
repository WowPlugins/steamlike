//! SteamLike InputBridge（Rust 版 Windows 客户端）
//!
//! 运行在 Winlator 的 Windows 容器内，功能：
//! 1. 连接 Android 端 InputBridgeServer，接收手柄映射事件并注入魔兽；
//! 2. 可选拦截本地键鼠事件（总开关默认关闭），实现 WASD 自动锁定右键、
//!    交互键点击序列、长按交换左右键锁定、鼠标相对移动转发等。

mod bridge;
mod clipboard;
mod config;
mod hooks;
mod relay;
mod runtime;
mod ui;
mod win;
mod wowmem;

use std::sync::atomic::Ordering;

use eframe::egui;
use windows::core::{w, HRESULT};
use windows::Win32::Foundation::{BOOL, GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};

use runtime::{BRIDGE_TARGET, RT, WANT_CONNECT};

const MUTEX_NAME_W: windows::core::PCWSTR = w!("Global\\SteamLikeInputBridgeClient");

fn main() -> eframe::Result<()> {
    if !acquire_single_instance() {
        runtime::log("已有实例在运行，本次启动退出");
        unsafe {
            let _ = MessageBoxW(
                HWND(0),
                w!("InputBridge 已在运行，本次启动退出。"),
                w!("SteamLike InputBridge"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        return Ok(());
    }

    // 单实例确认后清空旧日志并初始化文件日志
    runtime::init_file_log();

    runtime::log(format!(
        "==== SteamLike InputBridge v{} 启动 ====",
        runtime::version()
    ));
    // version.txt 第二行标注的 Rust 版本与当前 exe 不一致时告警（离线也能发现 exe 过期）
    runtime::check_version_file();

    let cfg = config::load();
    apply_runtime(&cfg);

    hooks::start();
    if cfg.intercept_enabled {
        hooks::set_enabled(true);
    }
    bridge::start();
    clipboard::start();

    // 服务器中转：配置了域名且开启自动启动时，随程序一起启动
    if cfg.relay.auto_start && !cfg.relay.server.trim().is_empty() {
        if let Err(e) = relay::start(&cfg.relay) {
            runtime::log(format!("[中转] 自动启动失败: {e}"));
        }
    }

    // 角色状态：总开关决定是否扫描游戏进程内存
    wowmem::apply(cfg.enable_state_scan, &cfg.wow_path);

    if cfg.auto_launch {
        // 自动启动延时：等待期间如果有键鼠输入，可取消本次自动启动（避免打断用户操作）
        let launch_cfg = cfg.clone();
        let _ = std::thread::Builder::new()
            .name("auto_launch".to_string())
            .spawn(move || {
                // 输入检测用两种来源：
                // 1) 钩子计数（键鼠按键，自注入事件不计入）；
                // 2) 光标位置轮询 —— Winlator/Wine 不会把鼠标移动派发给低级钩子，
                //    只能靠定时读取光标坐标变化来识别移动。
                let baseline_seq = hooks::input_seq();
                let baseline_pos = win::current_cursor();
                let total_ms = launch_cfg.auto_launch_delay_ms as u64;
                let mut elapsed = 0u64;
                while elapsed < total_ms {
                    let sleep_ms = 100u64.min(total_ms - elapsed);
                    std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
                    elapsed += sleep_ms;
                    if !launch_cfg.skip_launch_on_input {
                        break;
                    }
                    let (x, y) = win::current_cursor();
                    // 2 像素容差：忽略坐标抖动，真正的移动才会取消本次启动
                    let moved = (x - baseline_pos.0).abs() + (y - baseline_pos.1).abs() >= 2;
                    if hooks::input_seq() != baseline_seq || moved {
                        runtime::log("自动启动等待期间检测到键鼠输入，本次不启动魔兽");
                        return;
                    }
                }
                if launch_game(&launch_cfg) {
                    // 与「立即启动魔兽」按钮一致：开关开启时启动成功后收成小圆点。
                    // 这里直接写运行期状态，界面每帧会据此调整窗口尺寸。
                    if launch_cfg.minimize_on_launch {
                        RT.overlay_expanded.store(false, Ordering::Relaxed);
                    }
                }
            });
    }

    // 初始尺寸按当前形态给出：若自动启动线程已经收起成圆点，就直接用圆点尺寸，
    // 避免先开大窗口再缩小（Winlator 下尤其明显）
    let (sw, sh) = win::screen_size();
    let initial = if RT.overlay_expanded.load(Ordering::Relaxed) {
        egui::vec2(
            (sw as f32 - 8.0).clamp(420.0, 620.0),
            (sh as f32 - 8.0).clamp(420.0, 660.0),
        )
    } else {
        egui::vec2(64.0, 64.0)
    };
    let title = format!("SteamLike InputBridge v{}", runtime::version());

    let options = eframe::NativeOptions {
        // 浮动控制面板形态：无边框、置顶（圆点状态下靠 SetWindowRgn 裁成圆形）
        decorated: false,
        always_on_top: true,
        // 不能用 transparent：Windows 的 layered window 会忽略 SetWindowRgn，
        // PC 上靠 DWM 的 alpha 合成掩盖了这一点，而 Winlator/Wine 没有合成器，
        // 圆点四角就会露出 clear_color 的底色。改用普通窗口 + 窗口区域裁剪，
        // 真实 Windows 与 Wine 都能把圆点四角裁掉。
        transparent: false,
        // 启动尺寸直接按当前形态给出：圆点/小面板/完整面板，
        // 避免先显示大窗口、首帧再缩小的闪烁
        initial_window_size: Some(initial),
        ..Default::default()
    };

    let result = eframe::run_native(
        &title,
        options,
        Box::new(|cc| {
            ui::setup_fonts(&cc.egui_ctx);
            Box::new(ui::App::new(cfg))
        }),
    );

    hooks::shutdown();
    win::release_all();
    relay::stop(); // 释放 3724/8085 监听，避免残留端口
    result
}

/// 把配置写入运行期原子量
fn apply_runtime(cfg: &config::ClientConfig) {
    RT.intercept_enabled
        .store(cfg.intercept_enabled, Ordering::SeqCst);
    RT.interaction_vk
        .store(cfg.interaction_vk, Ordering::SeqCst);
    RT.swap_vk.store(cfg.swap_vk, Ordering::SeqCst);
    RT.right_lock_vk
        .store(cfg.right_lock_vk, Ordering::SeqCst);
    RT.long_press_ms
        .store(cfg.long_press_ms.max(50), Ordering::SeqCst);
    RT.cursor_park_offscreen
        .store(cfg.cursor_park_offscreen, Ordering::SeqCst);
    RT.clipboard_sync
        .store(cfg.clipboard_sync, Ordering::SeqCst);
    *BRIDGE_TARGET.lock().unwrap() = (cfg.server_ip.clone(), cfg.server_port);
    WANT_CONNECT.store(cfg.auto_connect, Ordering::SeqCst);
}

/// 按界面开关决定游戏路径并启动（不等待退出）
///
/// 供启动流程与界面「立即启动魔兽」按钮共用。
pub(crate) fn launch_game(cfg: &config::ClientConfig) -> bool {
    let path = match config::check_wow_path(cfg) {
        Ok(p) => p,
        Err(e) => {
            runtime::log(format!("启动游戏失败：{}", e));
            return false;
        }
    };
    let exe = std::path::PathBuf::from(&path);
    let mut cmd = std::process::Command::new(&exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    match cmd.spawn() {
        Ok(_) => {
            runtime::log(format!("已启动游戏：{}", path));
            true
        }
        Err(e) => {
            runtime::log(format!("启动游戏失败 {}：{}", path, e));
            false
        }
    }
}

/// 单实例限制：命名互斥锁，已有实例时返回 false
fn acquire_single_instance() -> bool {
    unsafe {
        let handle = CreateMutexW(None, BOOL(1), MUTEX_NAME_W);
        if handle.is_err() {
            return false;
        }
        // 句柄交由进程持有，直到进程结束（HANDLE 无 Drop，无需显式关闭）
        let already_exists = match GetLastError() {
            Ok(()) => false,
            Err(e) => e.code() == HRESULT::from_win32(ERROR_ALREADY_EXISTS.0),
        };
        !already_exists
    }
}
