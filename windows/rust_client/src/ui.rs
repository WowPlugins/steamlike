//! eframe 界面

use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui;

use crate::config::{self, ClientConfig};
use crate::hooks;
use crate::runtime::{self, CONNECTED, RT, WANT_CONNECT};

/// 可选按键（完整键位表：字母、数字、符号、控制键、编辑键、修饰键、功能键）
const KEY_CHOICES: &[(u32, &str)] = &[
    /* 字母 */
    (0x41, "A"),
    (0x42, "B"),
    (0x43, "C"),
    (0x44, "D"),
    (0x45, "E"),
    (0x46, "F"),
    (0x47, "G"),
    (0x48, "H"),
    (0x49, "I"),
    (0x4A, "J"),
    (0x4B, "K"),
    (0x4C, "L"),
    (0x4D, "M"),
    (0x4E, "N"),
    (0x4F, "O"),
    (0x50, "P"),
    (0x51, "Q"),
    (0x52, "R"),
    (0x53, "S"),
    (0x54, "T"),
    (0x55, "U"),
    (0x56, "V"),
    (0x57, "W"),
    (0x58, "X"),
    (0x59, "Y"),
    (0x5A, "Z"),
    /* 数字与符号（不按 Shift 的字符） */
    (0x30, "0"),
    (0x31, "1"),
    (0x32, "2"),
    (0x33, "3"),
    (0x34, "4"),
    (0x35, "5"),
    (0x36, "6"),
    (0x37, "7"),
    (0x38, "8"),
    (0x39, "9"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
    /* 控制键 */
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x1B, "Esc"),
    (0x20, "空格"),
    /* 编辑与导航 */
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "左方向"),
    (0x26, "上方向"),
    (0x27, "右方向"),
    (0x28, "下方向"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    /* 修饰与锁定 */
    (0x10, "Shift"),
    (0x11, "Ctrl"),
    (0x12, "Alt"),
    (0x5B, "Win"),
    (0x14, "CapsLock"),
    (0x90, "NumLock"),
    (0x91, "ScrollLock"),
    /* 功能键 */
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
];

/// 映射编辑界面的强调色：蓝色＝点击（短按），橙色＝长按，用边框颜色区分两组动作
const TAP_ACCENT: egui::Color32 = egui::Color32::from_rgb(0x4C, 0x9A, 0xFF);
const HOLD_ACCENT: egui::Color32 = egui::Color32::from_rgb(0xFF, 0xA7, 0x26);
/// 源按键（触发键）分组用青色，与点击/长按的蓝、橙区分
const SOURCE_ACCENT: egui::Color32 = egui::Color32::from_rgb(0x2E, 0xC4, 0xB6);

/// Shift 组合下的符号（同一物理键按下 Shift 后产生的字符）
///
/// 选中这些符号时界面会自动把 Shift 加进子命令，注入时即 shift+VK。
const SHIFT_SYMBOLS: &[(u32, &str)] = &[
    (0x30, ")"),
    (0x31, "!"),
    (0x32, "@"),
    (0x33, "#"),
    (0x34, "$"),
    (0x35, "%"),
    (0x36, "^"),
    (0x37, "&"),
    (0x38, "*"),
    (0x39, "("),
    (0xBA, ":"),
    (0xBB, "+"),
    (0xBC, "<"),
    (0xBD, "_"),
    (0xBE, ">"),
    (0xBF, "?"),
    (0xC0, "~"),
    (0xDB, "{"),
    (0xDC, "|"),
    (0xDD, "}"),
    (0xDE, "\""),
];

/// 数字小键盘按键
const NUMPAD_CHOICES: &[(u32, &str)] = &[
    (0x60, "Num 0"),
    (0x61, "Num 1"),
    (0x62, "Num 2"),
    (0x63, "Num 3"),
    (0x64, "Num 4"),
    (0x65, "Num 5"),
    (0x66, "Num 6"),
    (0x67, "Num 7"),
    (0x68, "Num 8"),
    (0x69, "Num 9"),
    (0x6A, "Num *"),
    (0x6B, "Num +"),
    (0x6D, "Num -"),
    (0x6E, "Num ."),
    (0x6F, "Num /"),
    (0x0D, "Num Enter"),
];

/// 快速转身可选档位（显示名 → 水平位移像素，正=向右，负=向左）
const TURN_CHOICES: &[(i32, &str)] = &[
    (400, "向右 400px（约90°）"),
    (800, "向右 800px（约180°）"),
    (1200, "向右 1200px（约270°）"),
    (1600, "向右 1600px（约360°）"),
    (-400, "向左 400px（约90°）"),
    (-800, "向左 800px（约180°）"),
    (-1200, "向左 1200px（约270°）"),
    (-1600, "向左 1600px（约360°）"),
];

/// 是否为修饰键（Ctrl/Shift/Alt/Win）
fn is_mod_vk(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C)
}

/// 组合键显示名：修饰键一律排在前面（如 Ctrl+7），与习惯写法一致
pub fn combo_name(main: u32, mods: &[u32]) -> String {
    let mut mods_first: Vec<u32> = Vec::new();
    let mut keys_last: Vec<u32> = Vec::new();
    for &m in mods {
        if is_mod_vk(m) {
            mods_first.push(m);
        } else {
            keys_last.push(m);
        }
    }
    if is_mod_vk(main) {
        mods_first.push(main);
    } else {
        keys_last.insert(0, main);
    }
    mods_first
        .iter()
        .chain(keys_last.iter())
        .map(|&v| key_name(v))
        .collect::<Vec<_>>()
        .join("+")
}

/// Shift 符号名（用于映射描述：Shift+1 直接显示为 !）
pub fn shift_symbol_name(vk: u32) -> Option<&'static str> {
    SHIFT_SYMBOLS
        .iter()
        .find(|(code, _)| *code == vk)
        .map(|(_, name)| *name)
}

pub fn key_name(vk: u32) -> String {
    KEY_CHOICES
        .iter()
        .find(|(code, _)| *code == vk)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| format!("VK 0x{:02X}", vk))
}

/// 数字小键盘按键名（供映射描述使用）
pub fn numpad_key_name(vk: u32) -> String {
    match vk {
        0x60 => "Num 0".to_string(),
        0x61 => "Num 1".to_string(),
        0x62 => "Num 2".to_string(),
        0x63 => "Num 3".to_string(),
        0x64 => "Num 4".to_string(),
        0x65 => "Num 5".to_string(),
        0x66 => "Num 6".to_string(),
        0x67 => "Num 7".to_string(),
        0x68 => "Num 8".to_string(),
        0x69 => "Num 9".to_string(),
        0x6A => "Num *".to_string(),
        0x6B => "Num +".to_string(),
        0x6D => "Num -".to_string(),
        0x6E => "Num .".to_string(),
        0x6F => "Num /".to_string(),
        _ => format!("Num VK 0x{:02X}", vk),
    }
}

/// 鼠标按键名（供映射描述使用）
pub fn mouse_button_name(button: u8) -> &'static str {
    match button {
        0 => "左键",
        1 => "右键",
        2 => "中键",
        3 => "前进键",
        4 => "后退键",
        _ => "未知",
    }
}

/// 加载中文字体（微软雅黑），避免中文显示为方块
pub fn setup_fonts(ctx: &egui::Context) {
    const CANDIDATES: [&str; 4] = [
        "C:/Windows/Fonts/msyh.ttc", // 微软雅黑
        "C:/Windows/Fonts/msyh.ttf",
        "C:/Windows/Fonts/simhei.ttf", // 黑体
        "C:/Windows/Fonts/simsun.ttc", // 宋体
    ];

    let Some(path) = CANDIDATES.iter().find(|p| std::path::Path::new(*p).exists()) else {
        return;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };

    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".to_owned(), egui::FontData::from_owned(bytes));

    // 追加到字体族末尾：西文仍走默认字体，仅缺失字形回退到中文字体
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .get_mut(&family)
            .unwrap()
            .push("cjk".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub struct App {
    cfg: ClientConfig,
    last_intercept: bool,
    last_connect: bool,
    title_version: String,
    /// 版本不一致弹窗是否已被用户确认关闭（关闭后一旦操作界面会再次弹出）
    mismatch_dismissed: bool,
    /// 版本不一致是否已写入日志（避免每帧重复记录）
    mismatch_logged: bool,
    /// 游戏 exe 路径错误提示（路径不存在/未设置时显示红字）
    launch_error: Option<String>,
    /// 当前选中的 Tab 页索引
    selected_tab: usize,
    /// 映射编辑对话框：当前正在编辑的映射索引（None 表示未打开）
    editing_mapping: Option<usize>,
    /// 映射编辑对话框：短按动作类型选择
    edit_tap_type: usize,
    /// 映射编辑对话框：长按动作类型选择
    edit_long_press_type: usize,
    /// 映射编辑对话框：短按动作值（键盘按键/鼠标按键等）
    edit_tap_value: u32,
    /// 映射编辑对话框：长按动作值
    edit_long_press_value: u32,
    /// 映射编辑对话框：短按子命令列表
    edit_tap_subs: Vec<u32>,
    /// 映射编辑对话框：长按子命令列表
    edit_long_press_subs: Vec<u32>,
    /// 映射编辑对话框：短按「快速转身」的每步间隔（毫秒）
    edit_tap_turn_step_ms: u32,
    /// 映射编辑对话框：长按「快速转身」的每步间隔（毫秒）
    edit_long_press_turn_step_ms: u32,
    /// 映射编辑对话框：短按「解锁+居中+按键」是否临时禁用 WASD 自动锁定（指向型技能）
    edit_tap_suspend_wasd: bool,
    /// 映射编辑对话框：长按「解锁+居中+按键」是否临时禁用 WASD 自动锁定
    edit_long_press_suspend_wasd: bool,
    /// 映射编辑对话框：源按键
    edit_source_vk: u32,
    /// 映射编辑对话框：源按键的修饰键（组合键，如 Ctrl+7 里的 Ctrl）
    edit_source_mods: Vec<u32>,
    /// 映射编辑对话框：是否启用
    edit_enabled: bool,
    /// 映射编辑对话框：生效条件列表（空 = 始终生效）
    edit_conditions: Vec<crate::config::StateCondition>,
    /// 映射编辑对话框：多条条件的组合方式（与 / 或）
    edit_cond_mode: crate::config::ConditionMode,
    /// 映射编辑对话框：长按是否使用独立生效条件（false = 沿用短按条件）
    edit_long_use_own_conditions: bool,
    /// 映射编辑对话框：长按生效条件列表
    edit_long_conditions: Vec<crate::config::StateCondition>,
    /// 映射编辑对话框：长按条件的组合方式（与 / 或）
    edit_long_cond_mode: crate::config::ConditionMode,
    /// 是否处于完整编辑面板状态（false = 小面板/圆点）
    full_editor: bool,
    /// 上次应用的窗口尺寸（用于检测面板状态切换时调整窗口大小）
    last_window_size: (f32, f32),
    /// 上次核对实际窗口尺寸的时间（Winlator 下首次调整可能被忽略，需周期性纠正）
    last_size_check: std::time::Instant,
    /// 上次裁剪圆角时的（窗口宽, 窗口高, 圆角半径），任一变化都要重新设置窗口区域
    last_region: (i32, i32, i32),
    /// 上次强制置顶的时间（魔兽窗口化全屏会盖住悬浮窗，需周期性重新置顶）
    last_topmost_at: std::time::Instant,
    /// 是否已恢复上次退出时的窗口位置（只在首个界面帧做一次）
    pos_restored: bool,
    /// 日志页缓存的快照（只在日志版本变化时重新克隆）
    logs_cache: Vec<String>,
    /// 缓存对应的日志版本号
    logs_cache_version: u64,
}

impl App {
    pub fn new(cfg: ClientConfig) -> Self {
        // 启动时就检查一次路径，路径无效则直接显示提示
        let launch_error = if cfg.auto_launch || !cfg.wow_path.trim().is_empty() {
            config::check_wow_path(&cfg).err()
        } else {
            None
        };

        // 把配置中的映射同步到运行时
        *RT.key_mappings.lock().unwrap() = cfg.key_mappings.clone();
        RT.key_mapping_enabled.store(cfg.key_mapping_enabled, Ordering::SeqCst);

        // 默认显示完整主界面，但要尊重运行期已发生的收起：
        // 自动启动线程可能在窗口创建前就启动了游戏并把状态设成圆点，
        // 这里若强行写 true 会把那次收起覆盖掉（表现为「有时不会自动缩小」）
        let mut cfg = cfg;
        cfg.overlay_expanded = RT.overlay_expanded.load(Ordering::SeqCst);

        // 启动诊断：把实际加载的映射与两个总开关写进日志，便于确认「按键没命中」是配置没加载还是钩子没拦
        runtime::log(format!(
            "[映射] 已加载 {} 条按键映射（映射开关={}，拦截开关={}）",
            cfg.key_mappings.len(),
            if cfg.key_mapping_enabled { "开" } else { "关" },
            if cfg.intercept_enabled { "开" } else { "关" }
        ));
        for (i, m) in cfg.key_mappings.iter().enumerate() {
            runtime::log(format!(
                "[映射] #{} {}{} → 短按 {} / 长按 {}（启用={}）",
                i + 1,
                combo_name(m.source_vk, &m.source_mods),
                if m.condition_summary().is_empty() {
                    String::new()
                } else {
                    format!("（{}）", m.condition_summary())
                },
                m.tap_action.describe(),
                m.long_press_action.describe(),
                if m.enabled { "是" } else { "否" }
            ));
        }
        // 带生效条件的映射依赖内存扫描，关闭时提前提示，避免排查时误以为是映射没命中
        if !cfg.enable_state_scan
            && cfg
                .key_mappings
                .iter()
                .any(|m| m.has_condition() || m.long_has_condition())
        {
            runtime::log("[状态] 存在带生效条件的映射，但「角色状态读取」已关闭，这些映射不会命中");
        }

        Self {
            last_intercept: cfg.intercept_enabled,
            last_connect: cfg.auto_connect,
            title_version: crate::runtime::display_version(),
            mismatch_dismissed: false,
            mismatch_logged: false,
            launch_error,
            cfg,
            selected_tab: 0,
            editing_mapping: None,
            edit_tap_type: 0,
            edit_long_press_type: 0,
            edit_tap_value: 0,
            edit_long_press_value: 0,
            edit_tap_subs: Vec::new(),
            edit_long_press_subs: Vec::new(),
            edit_tap_turn_step_ms: 8,
            edit_long_press_turn_step_ms: 8,
            edit_tap_suspend_wasd: true,
            edit_long_press_suspend_wasd: true,
            edit_source_vk: 0,
            edit_source_mods: Vec::new(),
            edit_enabled: true,
            edit_conditions: Vec::new(),
            edit_cond_mode: crate::config::ConditionMode::And,
            edit_long_use_own_conditions: false,
            edit_long_conditions: Vec::new(),
            edit_long_cond_mode: crate::config::ConditionMode::And,
            // 启动即显示完整主界面
            full_editor: true,
            last_window_size: (0.0, 0.0),
            last_size_check: std::time::Instant::now(),
            last_region: (0, 0, 0),
            last_topmost_at: std::time::Instant::now(),
            pos_restored: false,
            logs_cache: Vec::new(),
            logs_cache_version: u64::MAX,
        }
    }

    fn section(ui: &mut egui::Ui, title: &str) {
        ui.add_space(4.0);
        // 左侧彩色竖条 + 加粗标题，页面分块更清晰
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(3.0, 16.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 1.5_f32, TAP_ACCENT);
            ui.label(egui::RichText::new(title).strong());
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let mut dirty = false;

        // 连接后 APK 会下发版本号：与标题栏不一致时同步更新窗口标题
        let version = crate::runtime::display_version();
        if version != self.title_version {
            let old_title = format!("SteamLike InputBridge v{}", self.title_version);
            let new_title = format!("SteamLike InputBridge v{}", version);
            if crate::win::rename_own_window(&old_title, &new_title) {
                self.title_version = version.clone();
            }
        }

        // 版本不一致：APK 期望的客户端版本 ≠ 本 exe 编译版本 → 停用全部逻辑并弹模态提示
        let mismatch = runtime::apk_version_mismatch();
        if mismatch && !self.mismatch_logged {
            self.mismatch_logged = true;
            runtime::log(format!(
                "[版本] APK 期望 v{} 与本客户端 v{} 不一致，所有功能已停用",
                runtime::expected_rust_version().unwrap_or_default(),
                runtime::build_version()
            ));
        }

        if mismatch && self.mismatch_dismissed && ctx.input(|i| i.pointer.any_click()) {
            // 用户确认后仍去操作界面：不执行任何功能，重新弹出模态提示
            self.mismatch_dismissed = false;
        }

        // 映射配置变更时同步到运行时
        if self.cfg.key_mappings != *RT.key_mappings.lock().unwrap() {
            *RT.key_mappings.lock().unwrap() = self.cfg.key_mappings.clone();
        }
        RT.key_mapping_enabled.store(self.cfg.key_mapping_enabled, Ordering::SeqCst);

        // 悬浮窗展开状态以运行期为准：映射动作在动作线程里翻转它，
        // 这里回写到配置（若反过来每帧用配置覆盖运行期，映射触发就永远看不到效果）
        let rt_expanded = RT.overlay_expanded.load(Ordering::Relaxed);
        if rt_expanded != self.cfg.overlay_expanded {
            self.cfg.overlay_expanded = rt_expanded;
            dirty = true;
        }

        // 面板状态 → 目标窗口尺寸（状态切换时调整窗口大小）
        // 必须用「显示器尺寸」而不是 ctx.input().screen_rect()：
        // 后者返回的是窗口自身矩形，拿它做收敛会形成自反馈，每帧缩 8px 一直缩到下限。
        let scale = ctx.pixels_per_point();
        let (phys_w, phys_h) = crate::win::screen_size();
        let screen_w = phys_w as f32 / scale;
        let screen_h = phys_h as f32 / scale;
        let full_w = (screen_w - 8.0).clamp(420.0, 620.0);
        let full_h = (screen_h - 8.0).clamp(420.0, 660.0);
        let target = if !self.cfg.overlay_expanded {
            egui::vec2(64.0, 64.0) // 圆点
        } else if self.full_editor || !self.cfg.overlay_compact_enabled {
            egui::vec2(full_w, full_h) // 完整编辑面板（小面板不参与形态时直接展开为主界面）
        } else {
            egui::vec2(280.0, 250.0) // 小面板
        };
        let title = format!("SteamLike InputBridge v{}", self.title_version);
        let target_phys = ((target.x * scale) as i32, (target.y * scale) as i32);
        // 形态变化时立即调整；此外周期性核对实际窗口尺寸并纠正：
        // Winlator/Wine 下首次 SetWindowPos 可能被忽略（窗口尚未完成映射，或游戏启动瞬间
        // 窗口被重置），只在目标变化时设置一次会永久停在错误尺寸，
        // 表现为「自动启动魔兽后收起圆点却不缩小，圆点铺满整个程序界面」。
        let size_changed = self.last_window_size != (target.x, target.y);
        let size_drift = if self.last_size_check.elapsed() >= Duration::from_millis(500) {
            self.last_size_check = std::time::Instant::now();
            let actual = crate::win::own_window_size(&title);
            // 读不到窗口尺寸（0,0）时也重试一次，确保窗口就绪后能补上
            actual.0 == 0
                || (actual.0 - target_phys.0).abs() > 2
                || (actual.1 - target_phys.1).abs() > 2
        } else {
            false
        };
        if size_changed || size_drift {
            self.last_window_size = (target.x, target.y);
            // 用 Win32 直接调整窗口尺寸：eframe 的请求在 Winlator/Wine 下不一定生效
            crate::win::resize_own_window(&title, target_phys.0, target_phys.1);
        }

        // 圆角裁剪：把窗口区域设成圆角矩形，圆角外完全不绘制（Wine 下不依赖桌面透明合成）
        let size = crate::win::own_window_size(&title);
        // 圆点态直接把窗口裁成圆形；展开态圆角半径按 DPI 换算成物理像素，与界面绘制的圆角一致
        let radius = if !self.cfg.overlay_expanded {
            (size.0 / 2).max(1)
        } else {
            (12.0 * ctx.pixels_per_point()) as i32
        };
        if (size.0, size.1, radius) != self.last_region {
            self.last_region = (size.0, size.1, radius);
            crate::win::round_own_window(&title, radius);
        }

        // 恢复上次退出时的窗口位置（只做一次；受开关控制，默认不恢复）
        if !self.pos_restored {
            self.pos_restored = true;
            if self.cfg.restore_window_pos {
                if let (Some(x), Some(y)) = (self.cfg.window_x, self.cfg.window_y) {
                    crate::win::move_own_window(&title, x, y);
                }
            }
        }

        // 魔兽以窗口化全屏启动后会盖住悬浮窗：每秒用 Win32 强制置顶一次，
        // 保证小圆点始终显示在游戏画面之上（eframe 的 always_on_top 在 Wine 下不可靠）
        if self.last_topmost_at.elapsed() >= Duration::from_secs(1) {
            self.last_topmost_at = std::time::Instant::now();
            crate::win::set_topmost(&title);
            // Wine/Winlator 在置顶或窗口重排时会丢失窗口区域（shape），
            // 表现为收起圆点四角重新露出底色（绿/橙色方块）。这里跟随置顶周期性重建区域，
            // PC 上重复设置同一区域开销可忽略，Winlator 下也能在一秒内恢复圆形裁剪。
            crate::win::round_own_window(&title, radius);
            // 同步窗口位置到配置：拖动后退出，下次仍按同样位置启动
            if let Some((x, y)) = crate::win::own_window_pos(&title) {
                if self.cfg.window_x != Some(x) || self.cfg.window_y != Some(y) {
                    self.cfg.window_x = Some(x);
                    self.cfg.window_y = Some(y);
                    dirty = true;
                }
            }
        }

        if !self.cfg.overlay_expanded {
            self.render_collapsed(ctx, frame, &mut dirty);
        } else if self.full_editor || !self.cfg.overlay_compact_enabled {
            self.render_full(ctx, frame, &mut dirty, &version);
        } else {
            self.render_compact(ctx, frame, &mut dirty);
        }

        // 版本不一致：整窗透明遮罩拦住所有点击，主界面上的功能都点不动
        if mismatch {
            egui::Area::new(egui::Id::new("mismatch_blocker"))
                .order(egui::Order::Middle)
                .fixed_pos(egui::Pos2::ZERO)
                .show(ctx, |ui| {
                    ui.allocate_response(ctx.screen_rect().size(), egui::Sense::click());
                });
        }

        // 模态提示：版本不一致时展示；用户点「我知道了」暂时关闭，再次操作界面会重新弹出
        if mismatch && !self.mismatch_dismissed {
            egui::Window::new("⚠ 版本不一致")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(format!(
                        "Windows 客户端版本：v{}\nAPK 期望的客户端版本：v{}\n",
                        runtime::build_version(),
                        runtime::expected_rust_version().unwrap_or_default()
                    ));
                    ui.label(
                        "版本不一致，客户端全部功能已停用（键鼠拦截、注入、连接均不工作）。\n\
                         请从 APK「导出」重新获取 inputbridge_client.exe，替换到 Winlator 后重启本程序。",
                    );
                    ui.add_space(6.0);
                    if ui.button("我知道了").clicked() {
                        self.mismatch_dismissed = true;
                    }
                });
        }

        // 界面参数即时同步到运行期状态
        RT.intercept_enabled
            .store(self.cfg.intercept_enabled && !mismatch, Ordering::SeqCst);
        RT.interaction_vk
            .store(self.cfg.interaction_vk, Ordering::SeqCst);
        RT.swap_vk.store(self.cfg.swap_vk, Ordering::SeqCst);
        RT.right_lock_vk
            .store(self.cfg.right_lock_vk, Ordering::SeqCst);
        RT.long_press_ms
            .store(self.cfg.long_press_ms.max(50), Ordering::SeqCst);
        RT.cursor_park_offscreen
            .store(self.cfg.cursor_park_offscreen, Ordering::SeqCst);
        RT.clipboard_sync
            .store(self.cfg.clipboard_sync, Ordering::SeqCst);
        // 内容未变时内部直接返回，不会每帧克隆字符串
        runtime::set_bridge_target(&self.cfg.server_ip, self.cfg.server_port);
        WANT_CONNECT.store(self.cfg.auto_connect && !mismatch, Ordering::SeqCst);

        // 版本不一致时强制关闭键鼠拦截（配置本身不改，版本恢复一致后自动生效）
        let intercept_now = self.cfg.intercept_enabled && !mismatch;
        if intercept_now != self.last_intercept {
            self.last_intercept = intercept_now;
            hooks::set_enabled(intercept_now);
            runtime::log(if intercept_now {
                "[拦截] 已启用键鼠拦截"
            } else {
                "[拦截] 已关闭键鼠拦截"
            });
        }

        if self.cfg.auto_connect != self.last_connect {
            self.last_connect = self.cfg.auto_connect;
            runtime::log(if self.last_connect {
                "[网络] 连接开关已打开"
            } else {
                "[网络] 连接开关已关闭"
            });
        }

        // 映射编辑对话框（模态）
        self.render_mapping_editor(ctx, &mut dirty);

        // 所有界面交互（含映射编辑对话框的保存）都完成后再落盘
        if dirty {
            config::save(&self.cfg);
        }

        // 状态与日志需要持续刷新
        ctx.request_repaint_after(Duration::from_millis(300));
    }

    /// 窗口底色
    ///
    /// Winlator/Wine 不做透明合成，透明像素会被画成黑色，窗口圆角外就成了黑角。
    /// 这里把底色画成与面板一致的深色，窗口再配合圆角/圆形区域裁剪：
    /// 区域生效时圆角透出游戏画面；不生效时也只有一个低调的深色底，不会出现刺眼纯色方块。
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if !self.cfg.overlay_expanded {
            // 圆点态用与面板一致的深色底：Winlator/Wine 若不支持窗口区域裁剪，
            // 四角只是深灰方块，连接状态改由圆点本体颜色（绿/橙）表达
            egui::Color32::from_rgb(0x1C, 0x1C, 0x20).to_normalized_gamma_f32()
        } else {
            visuals.window_fill.to_normalized_gamma_f32()
        }
    }

    /// 退出前把窗口位置写进配置，保证下次启动位置一致
    fn on_close_event(&mut self) -> bool {
        let title = format!("SteamLike InputBridge v{}", self.title_version);
        if let Some((x, y)) = crate::win::own_window_pos(&title) {
            self.cfg.window_x = Some(x);
            self.cfg.window_y = Some(y);
        }
        config::save(&self.cfg);
        true
    }
}

impl App {
    /// 基本设置 Tab 页（魔兽启动、APK 服务器、键鼠拦截、剪贴板同步）
    fn tab_basic_settings(&mut self, ui: &mut egui::Ui, dirty: &mut bool) {

            /* ===== 魔兽启动 ===== */
            Self::section(ui, "魔兽启动");
            let wow_path_before = self.cfg.wow_path.clone();
            ui.horizontal(|ui| {
                ui.label("EXE 路径：");
                if ui.button("浏览…").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("可执行文件", &["exe"])
                        .pick_file()
                    {
                        let picked = p.display().to_string();
                        self.cfg.wow_path = picked.clone();
                        config::remember_path(&mut self.cfg, &picked);
                        self.launch_error = None;
                        *dirty = true;
                    }
                }
                // 历史路径下拉：快速切回以前用过的 exe，选中即校验路径是否有效
                ui.label("历史：");
                let selected_text = if self.cfg.wow_path.trim().is_empty() {
                    "（无）".to_string()
                } else {
                    std::path::Path::new(&self.cfg.wow_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| self.cfg.wow_path.clone())
                };
                let history = self.cfg.wow_path_history.clone();
                egui::ComboBox::from_id_source("wow_path_history")
                    .selected_text(selected_text)
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        if history.is_empty() {
                            ui.label("暂无历史路径");
                        }
                        for path in history {
                            if ui.selectable_label(self.cfg.wow_path == path, &path).clicked() {
                                self.cfg.wow_path = path.clone();
                                if std::path::Path::new(&path).is_file() {
                                    self.launch_error = None;
                                } else {
                                    self.launch_error =
                                        Some(format!("exe 路径不存在：{}", path));
                                    runtime::log(format!("[启动] 历史路径不可用：{}", path));
                                }
                                *dirty = true;
                            }
                        }
                    });
            });
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.cfg.wow_path)
                    .desired_width(f32::INFINITY)
                    .hint_text("例如 D:\\Games\\WoW\\Wow.exe"),
            );
            if resp.changed() {
                *dirty = true;
                // 手动输入成有效路径后清掉旧提示
                if std::path::Path::new(self.cfg.wow_path.trim()).is_file() {
                    self.launch_error = None;
                }
            }
            if self.cfg.wow_path != wow_path_before {
                // 路径变了：更新扫描目标进程
                crate::wowmem::apply(self.cfg.enable_state_scan, &self.cfg.wow_path);
            }
            if ui
                .checkbox(&mut self.cfg.auto_launch, "启动本程序时自动启动魔兽")
                .changed()
            {
                *dirty = true;
            }
            ui.horizontal(|ui| {
                ui.label("自动启动延时：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.cfg.auto_launch_delay_ms)
                            .clamp_range(0..=30000)
                            .speed(50.0)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    *dirty = true;
                }
                ui.add_space(12.0);
                if ui
                    .checkbox(
                        &mut self.cfg.skip_launch_on_input,
                        "延时内有键鼠输入则本次不自动启动",
                    )
                    .changed()
                {
                    *dirty = true;
                }
            });
            if ui
                .checkbox(
                    &mut self.cfg.minimize_on_launch,
                    "启动魔兽后自动收起为小圆点（悬浮窗）",
                )
                .changed()
            {
                *dirty = true;
            }
            if ui.button("立即启动魔兽").clicked() {
                match config::check_wow_path(&self.cfg) {
                    Ok(path) => {
                        self.launch_error = None;
                        config::remember_path(&mut self.cfg, &path);
                        // 开关开启时才收起到小圆点；默认保持当前界面
                        if self.cfg.minimize_on_launch {
                            self.cfg.overlay_expanded = false;
                            self.full_editor = false;
                            RT.overlay_expanded.store(false, Ordering::Relaxed);
                            *dirty = true;
                        }
                        let _ = crate::launch_game(&self.cfg);
                    }
                    Err(e) => {
                        self.launch_error = Some(e.clone());
                        runtime::log(format!("[启动] {}", e));
                    }
                }
            }
            if let Some(err) = &self.launch_error {
                // 路径无效时红色提示，避免用户点了没反应
                ui.label(
                    egui::RichText::new(err)
                        .color(egui::Color32::from_rgb(0xD3, 0x2F, 0x2F)),
                );
            }

            /* ===== APK 服务器 ===== */
            ui.separator();
            Self::section(ui, "APK 服务器");
            ui.horizontal(|ui| {
                ui.label("IP：");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.cfg.server_ip).desired_width(140.0),
                    )
                    .changed()
                {
                    *dirty = true;
                }
                ui.label("端口：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.cfg.server_port)
                            .clamp_range(1..=65535)
                            .speed(1.0),
                    )
                    .changed()
                {
                    *dirty = true;
                }
            });
            if ui
                .checkbox(&mut self.cfg.auto_connect, "连接 APK 服务器")
                .changed()
            {
                *dirty = true;
            }
            let status = runtime::status_snapshot();
            let color = if CONNECTED.load(Ordering::Relaxed) {
                egui::Color32::from_rgb(0x1B, 0x8A, 0x2E)
            } else {
                egui::Color32::from_rgb(0x9E, 0x5B, 0x00)
            };
            ui.label(egui::RichText::new(format!("状态：{}", status)).color(color));

            /* ===== 服务器中转（IPv6） ===== */
            ui.separator();
            Self::section(ui, "服务器中转（IPv6）");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.cfg.relay.server)
                        .desired_width(f32::INFINITY)
                        .hint_text("服务器域名或 IP，例如 www.linux34.top"),
                )
                .changed()
            {
                *dirty = true;
            }
            ui.label(
                egui::RichText::new("只填域名或 IP，不要带端口和方括号")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.cfg.relay.pair_code)
                        .desired_width(f32::INFINITY)
                        .hint_text("配对码（留空 = 服务器未启用）"),
                )
                .changed()
            {
                *dirty = true;
            }
            ui.label(
                egui::RichText::new("配对码需与服务器 rust-relay.toml 的 pair_code 一致")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
            ui.horizontal(|ui| {
                ui.label("认证端口：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.cfg.relay.auth_port)
                            .clamp_range(1..=65535)
                            .speed(1.0),
                    )
                    .changed()
                {
                    *dirty = true;
                }
                ui.add_space(10.0);
                ui.label("世界端口：");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.cfg.relay.world_port)
                            .clamp_range(1..=65535)
                            .speed(1.0),
                    )
                    .changed()
                {
                    *dirty = true;
                }
            });
            if ui
                .checkbox(&mut self.cfg.relay.auto_start, "程序启动时自动开启中转")
                .changed()
            {
                *dirty = true;
            }

            let relay_running = crate::relay::running();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!relay_running, egui::Button::new("启动中转"))
                    .clicked()
                {
                    if let Err(e) = crate::relay::start(&self.cfg.relay) {
                        crate::runtime::log(format!("[中转] 启动失败: {e}"));
                    }
                }
                if ui
                    .add_enabled(relay_running, egui::Button::new("停止中转"))
                    .clicked()
                {
                    crate::relay::stop();
                }
                if ui
                    .add_enabled(!crate::relay::testing(), egui::Button::new("测试连接"))
                    .clicked()
                {
                    if let Err(e) = crate::relay::test_async(self.cfg.relay.clone()) {
                        crate::runtime::log(format!("[中转] 测试失败: {e}"));
                    }
                }
            });

            let relay_status = if relay_running {
                format!("运行中（{} 连接）", crate::relay::active_connections())
            } else {
                "已停止".to_string()
            };
            let relay_color = if relay_running {
                egui::Color32::from_rgb(0x1B, 0x8A, 0x2E)
            } else if crate::relay::last_error().is_some() {
                egui::Color32::from_rgb(0xD3, 0x2F, 0x2F)
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(egui::RichText::new(format!("状态：{relay_status}")).color(relay_color));
            if let Some(err) = crate::relay::last_error() {
                // 错误单独一行显示，避免长文本被窗口右侧裁掉
                ui.label(egui::RichText::new(err).color(egui::Color32::from_rgb(0xD3, 0x2F, 0x2F)));
            }
            if relay_running {
                ui.label(
                    egui::RichText::new("修改服务器或端口后需先停止中转再重新启动")
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            }
            if let Some((ok, text)) = crate::relay::test_state() {
                let test_color = if ok {
                    egui::Color32::from_rgb(0x1B, 0x8A, 0x2E)
                } else {
                    egui::Color32::from_rgb(0xD3, 0x2F, 0x2F)
                };
                ui.label(egui::RichText::new(text).color(test_color));
            }
            egui::CollapsingHeader::new("高级").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("DNS 缓存：");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.cfg.relay.dns_ttl)
                                .clamp_range(0..=3600)
                                .speed(10.0)
                                .suffix(" 秒"),
                        )
                        .changed()
                    {
                        *dirty = true;
                    }
                    ui.add_space(10.0);
                    ui.label("连接超时：");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.cfg.relay.connect_timeout)
                                .clamp_range(1..=60)
                                .speed(1.0)
                                .suffix(" 秒"),
                        )
                        .changed()
                    {
                        *dirty = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Keepalive：");
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.cfg.relay.keepalive)
                                .clamp_range(0..=3600)
                                .speed(10.0)
                                .suffix(" 秒"),
                        )
                        .changed()
                    {
                        *dirty = true;
                    }
                });
            });

            /* ===== 键鼠拦截 ===== */
            ui.separator();
            Self::section(ui, "键鼠拦截（全局钩子）");
            if ui
                .checkbox(&mut self.cfg.intercept_enabled, "启用键鼠拦截")
                .changed()
            {
                *dirty = true;
            }
            ui.horizontal(|ui| {
                ui.label("交互键：");
                let before = self.cfg.interaction_vk;
                let text = key_name(self.cfg.interaction_vk);
                Self::choice_dropdown(ui, "interaction_key", &text, |ui| {
                    let mut chosen = false;
                    for (vk, name) in KEY_CHOICES {
                        if ui.selectable_label(self.cfg.interaction_vk == *vk, *name).clicked() {
                            self.cfg.interaction_vk = *vk;
                            chosen = true;
                        }
                    }
                    chosen
                });
                if self.cfg.interaction_vk != before {
                    *dirty = true;
                }

                ui.add_space(12.0);
                ui.label("长按交换键：");
                let before = self.cfg.swap_vk;
                let text = key_name(self.cfg.swap_vk);
                Self::choice_dropdown(ui, "swap_key", &text, |ui| {
                    let mut chosen = false;
                    for (vk, name) in KEY_CHOICES {
                        if ui.selectable_label(self.cfg.swap_vk == *vk, *name).clicked() {
                            self.cfg.swap_vk = *vk;
                            chosen = true;
                        }
                    }
                    chosen
                });
                if self.cfg.swap_vk != before {
                    *dirty = true;
                }

                ui.add_space(12.0);
                ui.label("长按阈值：");
                // 旧配置可能不在档位上（如 250）：对齐到最近的 50ms 档位，保证下拉能选中
                self.cfg.long_press_ms =
                    (self.cfg.long_press_ms.clamp(100, 800) + 25) / 50 * 50;
                let before_long_press = self.cfg.long_press_ms;
                egui::ComboBox::from_id_source("rust_long_press_ms")
                    .selected_text(format!("{} ms", self.cfg.long_press_ms))
                    .width(72.0)
                    .show_ui(ui, |ui| {
                        // 100~800 ms，50 ms 一档
                        for ms in (100..=800).step_by(50) {
                            ui.selectable_value(
                                &mut self.cfg.long_press_ms,
                                ms,
                                format!("{} ms", ms),
                            );
                        }
                    });
                if self.cfg.long_press_ms != before_long_press {
                    *dirty = true;
                }
            });
            // 右键锁定切换键单独一行：与上面三个控件同排会超出小窗口宽度
            ui.horizontal(|ui| {
                ui.label("右键锁定键：");
                let before = self.cfg.right_lock_vk;
                let text = if self.cfg.right_lock_vk == 0 {
                    "未设置".to_string()
                } else {
                    key_name(self.cfg.right_lock_vk)
                };
                Self::choice_dropdown(ui, "right_lock_key", &text, |ui| {
                    let mut chosen = false;
                    if ui
                        .selectable_label(self.cfg.right_lock_vk == 0, "未设置")
                        .clicked()
                    {
                        self.cfg.right_lock_vk = 0;
                        chosen = true;
                    }
                    for (vk, name) in KEY_CHOICES {
                        if ui
                            .selectable_label(self.cfg.right_lock_vk == *vk, *name)
                            .clicked()
                        {
                            self.cfg.right_lock_vk = *vk;
                            chosen = true;
                        }
                    }
                    chosen
                });
                if self.cfg.right_lock_vk != before {
                    *dirty = true;
                }
            });
            // 说明放在单独一行：与下拉框同排会在窄窗口里被挤出窗口
            ui.label(
                egui::RichText::new("右键锁定键：按下切换右键视角锁定（左键锁存中时不生效）")
                    .weak(),
            );
            if ui
                .checkbox(
                    &mut self.cfg.cursor_park_offscreen,
                    "WASD 归中时停放到屏幕左下角之外 2/3 处（关闭则为屏幕正中央）",
                )
                .changed()
            {
                *dirty = true;
            }
            ui.label(
                egui::RichText::new(
                    "拦截开启后：WASD 自动锁定右键；交互键执行左右键点击且不透传；\
                     长按交换键切换左右键长按；右键锁定键切换视角锁定；已锁定一侧的点击用于解锁；鼠标移动改发相对移动。",
                )
                .weak(),
            );

            /* ===== 剪贴板同步 ===== */
            ui.separator();
            Self::section(ui, "剪贴板同步");
            if ui
                .checkbox(
                    &mut self.cfg.clipboard_sync,
                    "启用剪贴板同步（始终记录到本地文件，连接 APK 时同时发送到手机）",
                )
                .changed()
            {
                *dirty = true;
            }
            ui.label(
                egui::RichText::new(format!(
                    "剪贴板内容变化时追加写入 exe 目录的 clipboard_log.txt（每条带时间戳）；\
                     已连接 APK 时另把文本发送到手机剪贴板。记录文件：{}",
                    config::exe_dir().join("clipboard_log.txt").display()
                ))
                .weak(),
            );

            /* ===== 悬浮窗形态 ===== */
            ui.separator();
            Self::section(ui, "悬浮窗形态");
            if ui
                .checkbox(
                    &mut self.cfg.overlay_compact_enabled,
                    "小面板参与形态（关闭时只在「完整主界面」和「小圆点」之间切换）",
                )
                .changed()
            {
                // 关闭小面板后当前若停留在小面板，直接落回完整主界面，避免出现不存在的形态
                if !self.cfg.overlay_compact_enabled {
                    self.full_editor = true;
                }
                *dirty = true;
            }
            ui.label(
                egui::RichText::new(
                    "关闭（默认）：小圆点 ⇄ 完整主界面；打开：小圆点 ⇄ 小面板 ⇄ 完整主界面。",
                )
                .weak(),
            );

            /* ===== 窗口位置 ===== */
            ui.separator();
            Self::section(ui, "窗口位置");
            if ui
                .checkbox(
                    &mut self.cfg.restore_window_pos,
                    "启动时恢复上次退出时的窗口位置",
                )
                .changed()
            {
                *dirty = true;
            }
            ui.label(
                egui::RichText::new("关闭（默认）：每次启动都使用系统默认位置，不恢复上次的坐标。")
                    .weak(),
            );
    }

    /// 按键映射 Tab 页
    fn tab_key_mappings(&mut self, ui: &mut egui::Ui, dirty: &mut bool) {
        Self::section(ui, "按键映射");
        ui.label("把某个按键映射为另一个按键/组合键或功能。拦截开启时生效。");
        ui.add_space(4.0);

        // 总开关
        if ui
            .checkbox(&mut self.cfg.key_mapping_enabled, "启用按键映射（总开关）")
            .changed()
        {
            *dirty = true;
        }

        // 角色状态读取总开关（默认关闭）：仅潜行/仅非潜行的映射依赖它
        let scan_before = self.cfg.enable_state_scan;
        if ui
            .checkbox(
                &mut self.cfg.enable_state_scan,
                "启用角色状态读取（扫描游戏进程内存，默认关闭）",
            )
            .changed()
        {
            *dirty = true;
        }
        if self.cfg.enable_state_scan != scan_before {
            crate::wowmem::apply(self.cfg.enable_state_scan, &self.cfg.wow_path);
        }
        ui.label(
            egui::RichText::new(if self.cfg.enable_state_scan {
                format!(
                    "当前角色状态：{}（插件里需开启总开关、方式选「Lua 内存」并勾选对应状态）",
                    crate::wowmem::states_text()
                )
            } else {
                "已关闭：带生效条件的映射不会命中，按键原样透传给游戏。".to_string()
            })
            .weak(),
        );
        ui.add_space(8.0);

        // 映射列表
        let mappings = &mut self.cfg.key_mappings;
        let mut to_remove: Option<usize> = None;
        let mut to_edit: Option<usize> = None;
        for (i, mapping) in mappings.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    // 启用开关
                    if ui.checkbox(&mut mapping.enabled, "").changed() {
                        *dirty = true;
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "按键 {}{}",
                            combo_name(mapping.source_vk, &mapping.source_mods),
                            if mapping.condition_summary().is_empty() {
                                String::new()
                            } else {
                                format!("（{}）", mapping.condition_summary())
                            }
                        ))
                        .strong(),
                    );
                    // 编辑/删除放在右侧
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui.button("删除").clicked() {
                                to_remove = Some(i);
                            }
                            if ui.button("编辑").clicked() {
                                to_edit = Some(i);
                            }
                        },
                    );
                });
                // 点击与长按分别一行，用与编辑对话框相同的颜色区分
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("点击 →").color(TAP_ACCENT));
                    Self::render_action_summary(ui, &mapping.tap_action);
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("长按 →").color(HOLD_ACCENT));
                    Self::render_action_summary(ui, &mapping.long_press_action);
                });
            });
            ui.add_space(4.0);
        }
        if let Some(i) = to_remove {
            mappings.remove(i);
            *dirty = true;
        }
        if let Some(i) = to_edit {
            self.open_mapping_editor(i);
        }

        // 添加按钮
        if ui.button("+ 添加映射").clicked() {
            self.cfg.key_mappings.push(crate::config::KeyMapping::default());
            *dirty = true;
            self.open_mapping_editor(self.cfg.key_mappings.len() - 1);
        }
    }

    /// 映射列表里动作的简短展示（未设置时弱化显示）
    fn render_action_summary(ui: &mut egui::Ui, action: &crate::config::MappedAction) {
        if matches!(action, crate::config::MappedAction::None) {
            ui.weak("未设置");
        } else {
            ui.label(action.describe());
        }
    }

    /// 用带颜色的边框包住一组动作编辑控件
    ///
    /// 点击（短按）用蓝色、长按用橙色，两组动作在对话框里一眼可分。
    fn action_group(
        ui: &mut egui::Ui,
        title: &str,
        accent: egui::Color32,
        add_contents: impl FnOnce(&mut egui::Ui),
    ) {
        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(1.5_f32, accent))
            .fill(accent.gamma_multiply(0.12))
            .rounding(egui::Rounding::same(6.0_f32))
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(title).strong().color(accent));
                add_contents(ui);
            });
    }

    /// 首页状态条：连接 / 拦截 / 映射 三个关键状态用彩色胶囊展示
    fn render_status_strip(&self, ui: &mut egui::Ui) {
        let green = egui::Color32::from_rgb(0x1B, 0x8A, 0x2E);
        let orange = egui::Color32::from_rgb(0x9E, 0x5B, 0x00);
        let muted = ui.visuals().weak_text_color();
        ui.horizontal_wrapped(|ui| {
            let connected = CONNECTED.load(Ordering::Relaxed);
            Self::status_pill(
                ui,
                if connected { "APK 已连接" } else { "APK 未连接" },
                if connected { green } else { orange },
            );
            let relay_running = crate::relay::running();
            Self::status_pill(
                ui,
                if relay_running { "中转 开" } else { "中转 关" },
                if relay_running { green } else { muted },
            );
            Self::status_pill(
                ui,
                if self.cfg.intercept_enabled { "拦截 开" } else { "拦截 关" },
                if self.cfg.intercept_enabled { green } else { muted },
            );
            Self::status_pill(
                ui,
                if self.cfg.key_mapping_enabled { "映射 开" } else { "映射 关" },
                if self.cfg.key_mapping_enabled { green } else { muted },
            );
            Self::status_pill(ui, &format!("{} 条映射", self.cfg.key_mappings.len()), muted);
        });
    }

    /// 状态胶囊：淡色底 + 同色细边框
    fn status_pill(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
        egui::Frame::none()
            .fill(color.gamma_multiply(0.18))
            .stroke(egui::Stroke::new(1.0_f32, color))
            .rounding(egui::Rounding::same(9.0_f32))
            .inner_margin(egui::Margin::symmetric(8.0, 2.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(text).size(12.0).color(color));
            });
    }

    /// 日志 Tab 页
    fn tab_logs(&mut self, ui: &mut egui::Ui) {
        Self::section(ui, "运行日志");
        // 只有日志版本变化时才重新克隆：日志页静止时不再每 300ms 复制 200 条字符串
        let version = runtime::logs_version();
        if version != self.logs_cache_version {
            self.logs_cache_version = version;
            self.logs_cache = runtime::logs_snapshot();
        }
        egui::ScrollArea::vertical()
            .max_height(300.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in &self.logs_cache {
                    ui.label(line);
                }
            });
    }

    /// 打开映射编辑对话框
    fn open_mapping_editor(&mut self, index: usize) {
        let mapping = &self.cfg.key_mappings[index];
        self.editing_mapping = Some(index);
        self.edit_source_vk = mapping.source_vk;
        self.edit_source_mods = mapping.source_mods.clone();
        self.edit_enabled = mapping.enabled;
        self.edit_conditions = mapping
            .conditions()
            .iter()
            .map(|(id, want)| crate::config::StateCondition {
                state: id.to_string(),
                value: *want,
            })
            .collect();
        self.edit_cond_mode = mapping.require_mode;

        // 长按条件：None = 沿用短按条件
        self.edit_long_use_own_conditions = mapping.long_require_all.is_some();
        self.edit_long_conditions = mapping
            .long_require_all
            .clone()
            .unwrap_or_default();
        self.edit_long_cond_mode = mapping.long_require_mode.unwrap_or(mapping.require_mode);

        // 解析短按动作
        self.edit_tap_turn_step_ms = 8;
        match &mapping.tap_action {
            crate::config::MappedAction::KeyboardKey { key_code, sub_commands } => {
                self.edit_tap_type = 1;
                self.edit_tap_value = *key_code;
                self.edit_tap_subs = sub_commands.clone();
            }
            crate::config::MappedAction::NumpadKey { key_code, sub_commands } => {
                self.edit_tap_type = 2;
                self.edit_tap_value = *key_code;
                self.edit_tap_subs = sub_commands.clone();
            }
            crate::config::MappedAction::MouseClick { button, sub_commands } => {
                self.edit_tap_type = 3;
                self.edit_tap_value = *button as u32;
                self.edit_tap_subs = sub_commands.clone();
            }
            crate::config::MappedAction::MouseToggle { button, sub_commands } => {
                self.edit_tap_type = 4;
                self.edit_tap_value = *button as u32;
                self.edit_tap_subs = sub_commands.clone();
            }
            crate::config::MappedAction::ScrollUp => {
                self.edit_tap_type = 5;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::ScrollDown => {
                self.edit_tap_type = 6;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::MouseSwapToggle => {
                self.edit_tap_type = 7;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::MouseReleaseAll => {
                self.edit_tap_type = 8;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::RightLockToggle => {
                self.edit_tap_type = 15;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::Interact => {
                self.edit_tap_type = 9;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::OverlayToggle => {
                self.edit_tap_type = 10;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::ShowKeyboard => {
                self.edit_tap_type = 12;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::ToggleKeyboardEnter => {
                self.edit_tap_type = 11;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
            crate::config::MappedAction::UnlockKey {
                key_code,
                sub_commands,
                suspend_wasd,
            } => {
                self.edit_tap_type = 13;
                self.edit_tap_value = *key_code;
                self.edit_tap_subs = sub_commands.clone();
                self.edit_tap_suspend_wasd = *suspend_wasd;
            }
            crate::config::MappedAction::Turn180 { pixels, step_ms } => {
                self.edit_tap_type = 14;
                self.edit_tap_value = *pixels as u32;
                self.edit_tap_subs.clear();
                self.edit_tap_turn_step_ms = *step_ms;
            }
            _ => {
                self.edit_tap_type = 0;
                self.edit_tap_value = 0;
                self.edit_tap_subs.clear();
            }
        }

        // 解析长按动作
        self.edit_long_press_turn_step_ms = 8;
        match &mapping.long_press_action {
            crate::config::MappedAction::KeyboardKey { key_code, sub_commands } => {
                self.edit_long_press_type = 1;
                self.edit_long_press_value = *key_code;
                self.edit_long_press_subs = sub_commands.clone();
            }
            crate::config::MappedAction::NumpadKey { key_code, sub_commands } => {
                self.edit_long_press_type = 2;
                self.edit_long_press_value = *key_code;
                self.edit_long_press_subs = sub_commands.clone();
            }
            crate::config::MappedAction::MouseClick { button, sub_commands } => {
                self.edit_long_press_type = 3;
                self.edit_long_press_value = *button as u32;
                self.edit_long_press_subs = sub_commands.clone();
            }
            crate::config::MappedAction::MouseToggle { button, sub_commands } => {
                self.edit_long_press_type = 4;
                self.edit_long_press_value = *button as u32;
                self.edit_long_press_subs = sub_commands.clone();
            }
            crate::config::MappedAction::ScrollUp => {
                self.edit_long_press_type = 5;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::ScrollDown => {
                self.edit_long_press_type = 6;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::MouseSwapToggle => {
                self.edit_long_press_type = 7;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::MouseReleaseAll => {
                self.edit_long_press_type = 8;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::RightLockToggle => {
                self.edit_long_press_type = 15;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::Interact => {
                self.edit_long_press_type = 9;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::OverlayToggle => {
                self.edit_long_press_type = 10;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::ShowKeyboard => {
                self.edit_long_press_type = 12;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::UnlockKey {
                key_code,
                sub_commands,
                suspend_wasd,
            } => {
                self.edit_long_press_type = 13;
                self.edit_long_press_value = *key_code;
                self.edit_long_press_subs = sub_commands.clone();
                self.edit_long_press_suspend_wasd = *suspend_wasd;
            }
            crate::config::MappedAction::ToggleKeyboardEnter => {
                self.edit_long_press_type = 11;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
            crate::config::MappedAction::Turn180 { pixels, step_ms } => {
                self.edit_long_press_type = 14;
                self.edit_long_press_value = *pixels as u32;
                self.edit_long_press_subs.clear();
                self.edit_long_press_turn_step_ms = *step_ms;
            }
            _ => {
                self.edit_long_press_type = 0;
                self.edit_long_press_value = 0;
                self.edit_long_press_subs.clear();
            }
        }
    }

    /// 保存映射编辑对话框
    fn save_mapping_editor(&mut self) {
        if let Some(index) = self.editing_mapping {
            // 先构建动作（只读借用编辑字段），再拿映射的可变借用写入，避免与 &self 冲突
            let tap = self.build_action(self.edit_tap_type, self.edit_tap_value, &self.edit_tap_subs, self.edit_tap_turn_step_ms, self.edit_tap_suspend_wasd);
            let lp = self.build_action(self.edit_long_press_type, self.edit_long_press_value, &self.edit_long_press_subs, self.edit_long_press_turn_step_ms, self.edit_long_press_suspend_wasd);
            let mapping = &mut self.cfg.key_mappings[index];
            mapping.source_vk = self.edit_source_vk;
            mapping.source_mods = self.edit_source_mods.clone();
            mapping.enabled = self.edit_enabled;
            // 条件统一写新字段，旧格式清空避免两套条件同时存在
            mapping.require_all = self.edit_conditions.clone();
            mapping.require_mode = self.edit_cond_mode;
            mapping.require_state = None;
            mapping.require_stealth = None;
            // 长按独立条件：未勾选时写 None（沿用短按条件）
            if self.edit_long_use_own_conditions {
                mapping.long_require_all = Some(self.edit_long_conditions.clone());
                mapping.long_require_mode = Some(self.edit_long_cond_mode);
            } else {
                mapping.long_require_all = None;
                mapping.long_require_mode = None;
            }
            mapping.tap_action = tap;
            mapping.long_press_action = lp;

            self.editing_mapping = None;
        }
    }

    /// 根据类型和值构建 MappedAction
    fn build_action(
        &self,
        action_type: usize,
        value: u32,
        subs: &[u32],
        turn_step_ms: u32,
        suspend_wasd: bool,
    ) -> crate::config::MappedAction {
        match action_type {
            1 => crate::config::MappedAction::KeyboardKey {
                key_code: value,
                sub_commands: subs.to_vec(),
            },
            2 => crate::config::MappedAction::NumpadKey {
                key_code: value,
                sub_commands: subs.to_vec(),
            },
            3 => crate::config::MappedAction::MouseClick {
                button: value as u8,
                sub_commands: subs.to_vec(),
            },
            4 => crate::config::MappedAction::MouseToggle {
                button: value as u8,
                sub_commands: subs.to_vec(),
            },
            5 => crate::config::MappedAction::ScrollUp,
            6 => crate::config::MappedAction::ScrollDown,
            7 => crate::config::MappedAction::MouseSwapToggle,
            8 => crate::config::MappedAction::MouseReleaseAll,
            9 => crate::config::MappedAction::Interact,
            10 => crate::config::MappedAction::OverlayToggle,
            11 => crate::config::MappedAction::ToggleKeyboardEnter,
            12 => crate::config::MappedAction::ShowKeyboard,
            13 => crate::config::MappedAction::UnlockKey {
                key_code: value,
                sub_commands: subs.to_vec(),
                suspend_wasd,
            },
            14 => crate::config::MappedAction::Turn180 {
                pixels: value as i32,
                step_ms: turn_step_ms.clamp(1, 50),
            },
            15 => crate::config::MappedAction::RightLockToggle,
            _ => crate::config::MappedAction::None,
        }
    }

    /// 渲染映射编辑对话框（egui Window 实现模态）
    fn render_mapping_editor(&mut self, ctx: &egui::Context, dirty: &mut bool) {
        let Some(_index) = self.editing_mapping else { return };

        let action_types = [
            "未设置", "键盘按键", "数字小键盘", "鼠标点击", "鼠标长按",
            "滚轮上滚", "滚轮下滚", "鼠标长按交换", "释放鼠标长按",
            "交互键", "悬浮窗展开/收起", "回车+切换键盘", "显示安卓键盘",
            "解锁+居中+按键", "快速转身", "右键锁定切换",
        ];
        // 长按与短按支持完全相同的动作类型
        let long_press_types = action_types;

        let mut open = true;
        egui::Window::new(format!("编辑映射: {}", key_name(self.edit_source_vk)))
            .collapsible(false)
            .resizable(false)
            .default_width(400.0)
            .vscroll(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                /* ===== 源按键：触发该映射的按键，青色边框 ===== */
                Self::action_group(ui, "源按键", SOURCE_ACCENT, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("按键:");
                        let text = key_name(self.edit_source_vk);
                        Self::choice_dropdown(ui, "map_source_vk", &text, |ui| {
                            let mut chosen = false;
                            for (vk, name) in KEY_CHOICES {
                                if ui.selectable_label(self.edit_source_vk == *vk, *name).clicked() {
                                    self.edit_source_vk = *vk;
                                    chosen = true;
                                }
                            }
                            chosen
                        });
                    });

                    // 源按键的修饰键：如「Ctrl+7」需 Ctrl 按住时才触发该映射
                    Self::render_sub_commands_editor(ui, &mut self.edit_source_mods, "map_src");
                });

                ui.add_space(6.0);

                ui.checkbox(&mut self.edit_enabled, "启用此映射");

                ui.label(
                    egui::RichText::new(format!(
                        "当前角色状态：{}（需在游戏插件列表启用 SLState）",
                        crate::wowmem::states_text()
                    ))
                    .weak(),
                );

                ui.separator();

                /* ===== 点击（短按）：生效条件 + 动作，蓝色边框 ===== */
                Self::action_group(ui, "点击（短按）", TAP_ACCENT, |ui| {
                    // 生效条件：可添加多条，按「且 / 或」组合后决定该映射是否参与匹配。
                    // 同一手柄键可以按不同状态拆成多条映射。
                    ui.label("生效条件（留空=始终生效）:");
                    Self::render_conditions_editor(
                        ui,
                        &mut self.edit_conditions,
                        &mut self.edit_cond_mode,
                        "map_cond",
                    );

                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.label("动作类型:");
                        let text = action_types[self.edit_tap_type];
                        Self::choice_dropdown(ui, "map_tap_type", text, |ui| {
                            let mut chosen = false;
                            for (i, name) in action_types.iter().enumerate() {
                                if ui.selectable_label(self.edit_tap_type == i, *name).clicked() {
                                    self.edit_tap_type = i;
                                    chosen = true;
                                }
                            }
                            chosen
                        });
                    });

                    // 短按动作值
                    Self::render_action_value_editor(
                        ui,
                        self.edit_tap_type,
                        &mut self.edit_tap_value,
                        &mut self.edit_tap_subs,
                        &mut self.edit_tap_turn_step_ms,
                        &mut self.edit_tap_suspend_wasd,
                        "tap",
                    );
                });

                ui.add_space(6.0);

                /* ===== 长按：生效条件 + 动作，橙色边框 ===== */
                Self::action_group(ui, "长按（可选）", HOLD_ACCENT, |ui| {
                    // 长按条件：默认沿用短按条件，也可单独设置（如短按需潜行、长按始终生效）
                    ui.checkbox(
                        &mut self.edit_long_use_own_conditions,
                        "使用独立条件（默认沿用短按条件）",
                    );
                    if self.edit_long_use_own_conditions {
                        ui.label("长按生效条件（留空=始终生效）:");
                        Self::render_conditions_editor(
                            ui,
                            &mut self.edit_long_conditions,
                            &mut self.edit_long_cond_mode,
                            "map_long_cond",
                        );
                    }

                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.label("动作类型:");
                        let text = long_press_types[self.edit_long_press_type];
                        Self::choice_dropdown(ui, "map_lp_type", text, |ui| {
                            let mut chosen = false;
                            for (i, name) in long_press_types.iter().enumerate() {
                                if ui
                                    .selectable_label(self.edit_long_press_type == i, *name)
                                    .clicked()
                                {
                                    self.edit_long_press_type = i;
                                    chosen = true;
                                }
                            }
                            chosen
                        });
                    });

                    // 长按动作值
                    Self::render_action_value_editor(
                        ui,
                        self.edit_long_press_type,
                        &mut self.edit_long_press_value,
                        &mut self.edit_long_press_subs,
                        &mut self.edit_long_press_turn_step_ms,
                        &mut self.edit_long_press_suspend_wasd,
                        "lp",
                    );
                });

                ui.separator();

                // 按钮
                ui.horizontal(|ui| {
                    if ui.button("保存").clicked() {
                        self.save_mapping_editor();
                        *dirty = true;
                    }
                    if ui.button("取消").clicked() {
                        self.editing_mapping = None;
                    }
                });
            });

        if !open {
            self.editing_mapping = None;
        }
    }

    /// 渲染一组生效条件编辑（状态 + 期望值 + 增删 + 与/或切换）
    ///
    /// 短按与长按各用一组，靠 `id_prefix` 区分下拉弹层的 id。
    fn render_conditions_editor(
        ui: &mut egui::Ui,
        conditions: &mut Vec<crate::config::StateCondition>,
        mode: &mut crate::config::ConditionMode,
        id_prefix: &str,
    ) {
        let mut remove_at: Option<usize> = None;
        for i in 0..conditions.len() {
            let mut cond = conditions[i].clone();
            ui.horizontal(|ui| {
                let state_text = crate::wowmem::state_name(&cond.state).to_string();
                Self::choice_dropdown(
                    ui,
                    &format!("{}_state_{}", id_prefix, i),
                    &state_text,
                    |ui| {
                        let mut chosen = false;
                        for (key, label) in crate::wowmem::STATE_DEFS {
                            if ui.selectable_label(cond.state == key, label).clicked() {
                                cond.state = key.to_string();
                                chosen = true;
                            }
                        }
                        chosen
                    },
                );
                let value_text = if cond.value { "= 是" } else { "= 否" };
                Self::choice_dropdown(
                    ui,
                    &format!("{}_value_{}", id_prefix, i),
                    value_text,
                    |ui| {
                        let mut chosen = false;
                        for (value, label) in [(true, "= 是"), (false, "= 否")] {
                            if ui.selectable_label(cond.value == value, label).clicked() {
                                cond.value = value;
                                chosen = true;
                            }
                        }
                        chosen
                    },
                );
                if ui.small_button("移除").clicked() {
                    remove_at = Some(i);
                }
            });
            conditions[i] = cond;
        }
        if let Some(i) = remove_at {
            conditions.remove(i);
        }
        if ui.button("+ 添加条件").clicked() {
            conditions.push(crate::config::StateCondition {
                state: "stealthed".to_string(),
                value: true,
            });
        }
        if conditions.len() > 1 {
            ui.horizontal(|ui| {
                ui.label("组合方式:");
                for (m, label) in [
                    (crate::config::ConditionMode::And, "满足全部（且）"),
                    (crate::config::ConditionMode::Or, "满足任一（或）"),
                ] {
                    if ui.selectable_label(*mode == m, label).clicked() {
                        *mode = m;
                    }
                }
            });
        }
    }

    /// 长列表下拉选择（替代 egui 自带 ComboBox）
    ///
    /// egui 0.22 的 ComboBox 用 `clicked_elsewhere()` 判断是否关闭，拖动弹层里的滚动条
    /// 也会被当成「点在别处」→ 长列表滚一下就消失、必须重新点开。
    /// 这里自绘弹层：只有「在弹层外按下鼠标」「选中条目」「按 Esc」才关闭，
    /// 拖动/滚动弹层内部的滚动条不受影响。
    fn choice_dropdown(
        ui: &mut egui::Ui,
        id_salt: &str,
        selected_text: &str,
        draw_items: impl FnOnce(&mut egui::Ui) -> bool,
    ) {
        let id = ui.make_persistent_id(id_salt);
        let response = ui.add(egui::Button::new(format!("{} ▾", selected_text)));
        if response.clicked() {
            ui.memory_mut(|mem| mem.toggle_popup(id));
        }
        if !ui.memory(|mem| mem.is_popup_open(id)) {
            return;
        }

        let mut chosen = false;
        let area = egui::Area::new(id.with("menu"))
            .order(egui::Order::Foreground)
            .constrain(true)
            .fixed_pos(response.rect.left_bottom())
            .interactable(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(response.rect.width().max(180.0));
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            chosen = draw_items(ui);
                        });
                });
            });

        let inside = |p: egui::Pos2| area.response.rect.contains(p) || response.rect.contains(p);
        let pressed_outside = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.press_origin().map_or(false, |p| !inside(p))
        });
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if chosen || pressed_outside || escape {
            ui.memory_mut(|mem| mem.close_popup());
        }
    }

    /// 键盘按键选择器：普通键列表 + Shift 符号列表
    ///
    /// 符号以「主键 Shift + 子命令 该物理键」的形式保存，这样注入顺序恰好是
    /// Shift 先按、符号键后按（与「主键先按」的注入顺序一致）。
    fn render_key_picker(ui: &mut egui::Ui, value: &mut u32, subs: &mut Vec<u32>, id_prefix: &str) {
        // 主键 Shift + 唯一子命令 → 视为 Shift 符号组合
        let symbol_vk = if *value == 0x10 && subs.len() == 1 {
            Some(subs[0])
        } else {
            None
        };
        let selected_text = match symbol_vk.and_then(shift_symbol_name) {
            Some(sym) => format!("Shift+{}", sym),
            None => key_name(*value),
        };
        Self::choice_dropdown(ui, &format!("{}_value", id_prefix), &selected_text, |ui| {
            let mut chosen = false;
            for (vk, name) in KEY_CHOICES {
                let selected = symbol_vk.is_none() && *value == *vk;
                if ui.selectable_label(selected, *name).clicked() {
                    *value = *vk;
                    subs.clear();
                    chosen = true;
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("Shift 符号").weak());
            for (vk, name) in SHIFT_SYMBOLS {
                let selected = symbol_vk == Some(*vk);
                if ui
                    .selectable_label(selected, format!("Shift+{}", name))
                    .clicked()
                {
                    *value = 0x10;
                    subs.clear();
                    subs.push(*vk);
                    chosen = true;
                }
            }
            chosen
        });
    }

    /// 渲染动作值编辑器（根据动作类型显示不同的选择器）
    fn render_action_value_editor(
        ui: &mut egui::Ui,
        action_type: usize,
        value: &mut u32,
        subs: &mut Vec<u32>,
        turn_step_ms: &mut u32,
        suspend_wasd: &mut bool,
        id_prefix: &str,
    ) {
        match action_type {
            1 => {
                // 键盘按键：普通键 + Shift 符号（选符号自动附加 Shift 子命令）
                ui.horizontal(|ui| {
                    ui.label("按键:");
                    Self::render_key_picker(ui, value, subs, id_prefix);
                });
                Self::render_sub_commands_editor(ui, subs, id_prefix);
            }
            2 => {
                // 数字小键盘
                ui.horizontal(|ui| {
                    ui.label("按键:");
                    let text = numpad_key_name(*value);
                    Self::choice_dropdown(ui, &format!("{}_value", id_prefix), &text, |ui| {
                        let mut chosen = false;
                        for (vk, name) in NUMPAD_CHOICES {
                            if ui.selectable_label(*value == *vk, *name).clicked() {
                                *value = *vk;
                                chosen = true;
                            }
                        }
                        chosen
                    });
                });
                Self::render_sub_commands_editor(ui, subs, id_prefix);
            }
            13 => {
                // 解锁+居中+按键：按键本身 + 子命令组合键（与键盘按键使用同一个编辑器）
                ui.horizontal(|ui| {
                    ui.label("按键:");
                    Self::render_key_picker(ui, value, subs, id_prefix);
                });
                Self::render_sub_commands_editor(ui, subs, id_prefix);
                ui.checkbox(
                    suspend_wasd,
                    "本次按键后临时禁用 WASD 自动锁定（指向型技能）",
                );
                ui.label(
                    egui::RichText::new(
                        "临时禁用后 WASD 不再锁定右键，直到左/右键点击、ESC、普通键盘按键\
                         或 APK 释放鼠标长按：此时光标归位到屏幕外并重新锁定右键。",
                    )
                    .weak(),
                );
            }
            3 | 4 => {
                // 鼠标点击 / 鼠标长按
                ui.horizontal(|ui| {
                    ui.label("鼠标按键:");
                    let text = mouse_button_name(*value as u8);
                    Self::choice_dropdown(ui, &format!("{}_value", id_prefix), text, |ui| {
                        let mut chosen = false;
                        for (vk, name) in [
                            (0u32, "左键"),
                            (1, "右键"),
                            (2, "中键"),
                            (3, "前进键"),
                            (4, "后退键"),
                        ] {
                            if ui.selectable_label(*value == vk, name).clicked() {
                                *value = vk;
                                chosen = true;
                            }
                        }
                        chosen
                    });
                });
                Self::render_sub_commands_editor(ui, subs, id_prefix);
            }
            14 => {
                // 快速转身：位移档位（正=向右，负=向左）+ 自定义像素 + 每步间隔
                ui.horizontal(|ui| {
                    ui.label("转身角度:");
                    let pixels = *value as i32;
                    let text = TURN_CHOICES
                        .iter()
                        .find(|(px, _)| *px == pixels)
                        .map(|(_, name)| (*name).to_string())
                        .unwrap_or_else(|| format!("自定义 {}px", pixels));
                    Self::choice_dropdown(ui, &format!("{}_value", id_prefix), &text, |ui| {
                        let mut chosen = false;
                        for (px, name) in TURN_CHOICES {
                            if ui.selectable_label(pixels == *px, *name).clicked() {
                                *value = *px as u32;
                                chosen = true;
                            }
                        }
                        chosen
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("自定义像素:");
                    let mut px = *value as i32;
                    let resp = ui.add(
                        egui::DragValue::new(&mut px)
                            .clamp_range(-5000..=5000)
                            .suffix(" px"),
                    );
                    if resp.changed() {
                        *value = px as u32;
                    }
                    ui.label(egui::RichText::new("正=向右，负=向左").weak());
                });
                ui.horizontal(|ui| {
                    ui.label("每步间隔:");
                    ui.add(
                        egui::DragValue::new(turn_step_ms)
                            .clamp_range(1..=50)
                            .suffix(" ms"),
                    )
                    .on_hover_text("越小转得越快；范围 1~50ms（默认 8ms）");
                });
            }
            _ => {
                // 无参数动作
                ui.label(egui::RichText::new("（此动作无参数）").weak());
            }
        }
    }

    /// 渲染子命令编辑器
    fn render_sub_commands_editor(ui: &mut egui::Ui, subs: &mut Vec<u32>, id_prefix: &str) {
        ui.label("子命令（组合键）:");
        let mut to_remove: Option<usize> = None;
        for (i, sub) in subs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("子 {}:", i + 1));
                let text = key_name(*sub);
                Self::choice_dropdown(ui, &format!("{}_sub_{}", id_prefix, i), &text, |ui| {
                    let mut chosen = false;
                    for (vk, name) in KEY_CHOICES {
                        if ui.selectable_label(*sub == *vk, *name).clicked() {
                            *sub = *vk;
                            chosen = true;
                        }
                    }
                    chosen
                });
                if ui.button("删除").on_hover_text("删除这条子命令").clicked() {
                    to_remove = Some(i);
                }
            });
        }
        if let Some(i) = to_remove {
            subs.remove(i);
        }
        if subs.len() < 3 {
            if ui.button("+ 添加子命令").clicked() {
                subs.push(0x43); // 默认 C
            }
        }
    }

    /// 圆点状态：连接状态颜色 + 映射数量，点击展开为小面板，可拖动
    fn render_collapsed(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame, dirty: &mut bool) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let size = ui.available_size();
                let (rect, response) =
                    ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                let center = rect.center();
                let radius = size.min_elem() / 2.0 - 1.5;
                let color = if CONNECTED.load(Ordering::Relaxed) {
                    egui::Color32::from_rgb(0x1B, 0x8A, 0x2E) // 绿色：已连接
                } else {
                    egui::Color32::from_rgb(0x9E, 0x5B, 0x00) // 橙色：未连接
                };
                ui.painter().circle_filled(center, radius, color);
                ui.painter().circle_stroke(
                    center,
                    radius,
                    egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
                );
                let count = RT.key_mappings.lock().unwrap().len();
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    format!("{}", count),
                    egui::FontId::proportional(16.0),
                    egui::Color32::WHITE,
                );
                if response.clicked() {
                    self.cfg.overlay_expanded = true;
                    RT.overlay_expanded.store(true, Ordering::Relaxed);
                    *dirty = true;
                }
                if response.drag_started() {
                    frame.drag_window();
                }
                if response.hovered() {
                    ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::PointingHand);
                }
            });
    }

    /// 小面板：常用开关 + 操作按钮
    fn render_compact(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame, dirty: &mut bool) {
        let mut panel = egui::Frame::window(&ctx.style());
        panel.rounding = egui::Rounding::same(12.0_f32);
        // 透明窗口下阴影会画成圆角外的黑色晕圈，必须去掉
        panel.shadow = egui::epaint::Shadow::NONE;
        egui::CentralPanel::default().frame(panel).show(ctx, |ui| {
            // 标题栏：可拖动，右侧「收起为圆点」「退出」
            ui.horizontal(|ui| {
                let title = ui.add(
                    egui::Label::new(egui::RichText::new("InputBridge").strong())
                        .sense(egui::Sense::drag()),
                );
                if title.drag_started() {
                    frame.drag_window();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("×").on_hover_text("退出").clicked() {
                        frame.close();
                    }
                    if ui.button("─").on_hover_text("收起为圆点").clicked() {
                        self.cfg.overlay_expanded = false;
                        RT.overlay_expanded.store(false, Ordering::Relaxed);
                        *dirty = true;
                    }
                });
            });
            ui.separator();

            // 常用开关
            if ui
                .checkbox(&mut self.cfg.intercept_enabled, "键鼠拦截")
                .changed()
            {
                *dirty = true;
            }
            if ui
                .checkbox(&mut self.cfg.key_mapping_enabled, "按键映射")
                .changed()
            {
                *dirty = true;
            }

            ui.separator();

            // 操作按钮
            ui.horizontal(|ui| {
                if ui.button("编辑映射").clicked() {
                    self.selected_tab = 1;
                    self.full_editor = true;
                }
                if ui.button("设置").clicked() {
                    self.selected_tab = 0;
                    self.full_editor = true;
                }
            });
            let count = RT.key_mappings.lock().unwrap().len();
            ui.label(
                egui::RichText::new(format!("映射: {} 条", count)).weak(),
            );
        });
    }

    /// 完整编辑面板：Tab 页（基本设置 / 按键映射 / 日志）
    fn render_full(
        &mut self,
        ctx: &egui::Context,
        frame: &mut eframe::Frame,
        dirty: &mut bool,
        version: &str,
    ) {
        let mut panel = egui::Frame::window(&ctx.style());
        panel.rounding = egui::Rounding::same(12.0_f32);
        panel.shadow = egui::epaint::Shadow::NONE;
        egui::CentralPanel::default()
            .frame(panel)
            .show(ctx, |ui| {
                // 标题栏：返回小面板 + 可拖动标题 + 收起为圆点
                ui.horizontal(|ui| {
                    // 小面板不参与形态时没有「上一级」，直接由右侧「─」收起到圆点
                    if self.cfg.overlay_compact_enabled && ui.button("◀ 小面板").clicked() {
                        self.full_editor = false;
                    }
                    let title = ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("InputBridge v{}", version)).strong(),
                        )
                        .sense(egui::Sense::drag()),
                    );
                    if title.drag_started() {
                        frame.drag_window();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("×").on_hover_text("退出").clicked() {
                            frame.close();
                        }
                        if ui.button("─").on_hover_text("收起为圆点").clicked() {
                            self.cfg.overlay_expanded = false;
                            RT.overlay_expanded.store(false, Ordering::Relaxed);
                            *dirty = true;
                        }
                    });
                });
                ui.separator();

                // 状态总览：打开主界面就能看到连接 / 拦截 / 映射状态
                self.render_status_strip(ui);
                ui.add_space(4.0);

                // Tab 栏
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.selected_tab, 0, "基本设置");
                    ui.selectable_value(&mut self.selected_tab, 1, "按键映射");
                    ui.selectable_value(&mut self.selected_tab, 2, "日志");
                });
                ui.separator();

                // Tab 内容：设置/映射页可纵向滚动，窗口较矮时也能看全所有控件
                let tab = self.selected_tab;
                match tab {
                    0 => {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| self.tab_basic_settings(ui, dirty));
                    }
                    1 => {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| self.tab_key_mappings(ui, dirty));
                    }
                    2 => {
                        self.tab_logs(ui);
                    }
                    _ => {}
                }
            });
    }
}
