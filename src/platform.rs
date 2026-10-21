//! 平台能力（Windows：纯 Win32 FFI，零新依赖；其他平台：空实现桩）。
//!
//! 为什么需要这层——gpui 0.2.2 在 Windows 上的两个缺口（2026-10-19 源码级确认）：
//! 1. **窗口拖拽**：`PlatformWindow::start_window_move` 的 trait 默认体是空函数，
//!    Windows 平台未覆写——自定义标题栏的拖拽必须自己发
//!    `ReleaseCapture + PostMessageW(WM_NCLBUTTONDOWN, HTCAPTION)`（必须用 Post，
//!    Send 会把模态循环塞进 gpui 的 AppCell 借用期内，嵌套消息重入即 panic）。
//! 2. **全局热键**：gpui 无全局热键 API——捕捉层（⌥⇧C）用 `RegisterHotKey`
//!    （hWnd=NULL，走线程消息队列）+ 独立线程消息循环实现；命中后模拟 Ctrl+C
//!    复制前台选区、读剪贴板与前台窗口标题，交给 UI 层。
//!
//! 本模块只做「平台事实的搬运」，不含产品语义——语义（菩提 / 呼吸线）在 main.rs。

use std::sync::OnceLock;

/// 一次全局热键捕捉的成果：选中的文字 + 出处线索 + 可选原始素材。
#[derive(Debug, Clone)]
pub struct CapturedText {
    /// 选中的文字（剪贴板内容）。
    pub text: String,
    /// 前台 App 名（进程 exe 去扩展名，如 "chrome"）。
    pub app: Option<String>,
    /// 前台窗口标题。
    pub window_title: Option<String>,
    /// best-effort 出处坐标：前台窗口的 URL / 文件路径（提取深度有限，详见 `foreground_location`）。
    pub location: Option<String>,
    /// 截图等原始素材（剪贴板 DIB 字节）；文本捕获为 `None`。
    pub media: Option<Vec<u8>>,
    /// 是否捕到了新文字（与捕前剪贴板不同）。
    pub got_text: bool,
    /// 选区/光标的屏幕坐标（逻辑像素），用于把捕捉框锚定在「选中内容旁边」。
    /// `None` = 取不到（回退到屏幕右下角）。
    pub anchor: Option<(f32, f32)>,
}

// ──────────────────────────────────────────────────────────── Windows 实现

#[cfg(windows)]
mod imp {
    use super::{CapturedText, OnceLock};
    use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    // ---- 常量 ----
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const WM_HOTKEY: u32 = 0x0312;
    const HTCAPTION: usize = 2;
    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const MOD_ALT: u32 = 0x0001;
    const MOD_SHIFT: u32 = 0x0004;
    const VK_CONTROL: u8 = 0x11;
    const VK_C: u8 = 0x43;
    const VK_X: u8 = 0x58;
    const VK_SHIFT: u8 = 0x10;
    const VK_MENU: u8 = 0x12; // Alt
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    /// 修饰键未松开的最长等待：用户按下 ⌥⇧C 后手指还压着键，必须等松开再合成 Ctrl+C。
    const MOD_RELEASE_TIMEOUT: Duration = Duration::from_millis(1200);
    /// Ctrl+C 后等剪贴板更新的最长窗口（目标 App 异步响应）。
    const CLIPBOARD_WAIT: Duration = Duration::from_millis(600);

    // ---- 屏幕边缘呼吸线（独立分层窗口，抢眼不抢焦点）----
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SW_RESTORE: i32 = 9;
    const LWA_ALPHA: u32 = 0x0000_0002;
    const WM_PAINT: u32 = 0x000F;
    const WM_TIMER: u32 = 0x0113;
    const WM_DESTROY: u32 = 0x0002;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    /// 细线粗细（物理像素，贴屏幕右缘）——那道「缝」的宽度。
    const EDGE_WIDTH: i32 = 3;
    /// 细线的呼吸周期（ms）。
    const EDGE_CYCLE_MS: u64 = 1400;
    /// 细线定时器步长。
    const EDGE_TICK_MS: u32 = 60;
    /// 写入时一道流光顺线扫过的时长（ms）。
    const EDGE_SWEEP_MS: u64 = 900;

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        _pad1: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        _pad2: u32,
        pt: [i32; 2],
    }

    unsafe extern "system" {
        fn EnumWindows(
            callback: Option<unsafe extern "system" fn(isize, isize) -> i32>,
            lparam: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn GetCurrentProcessId() -> u32;
        fn ReleaseCapture() -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
        // 边缘呼吸线（分层窗口 + GDI 实色填充，零新依赖）
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: isize,
            menu: isize,
            instance: isize,
            param: isize,
        ) -> isize;
        fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn SetTimer(hwnd: isize, id: usize, elapse: u32, proc: usize) -> usize;
        fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
        fn FillRect(dc: isize, rect: *const Rect, brush: isize) -> i32;
        fn CreateSolidBrush(color: u32) -> isize;
        fn InvalidateRect(hwnd: isize, rect: usize, erase: i32) -> i32;
        fn PostQuitMessage(code: i32);
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn GetForegroundWindow() -> isize;
        fn IsIconic(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn AttachThreadInput(attach_to: u32, attach_from: u32, do_attach: i32) -> i32;
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn QueryFullProcessImageNameW(
            process: isize,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> i32;
        fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> isize;
        fn GlobalLock(handle: isize) -> *const u16;
        fn GlobalUnlock(handle: isize) -> i32;
        fn GlobalSize(handle: isize) -> usize;
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra_info: usize);
        // 选区/光标坐标：把捕捉框锚定在选中内容旁边（文本插入符矩形为主，鼠标位置回退）。
        fn GetGUIThreadInfo(id_thread: u32, pgui: *mut GuiThreadInfo) -> i32;
        fn GetCursorPos(pt: *mut POINT) -> i32;
        fn WindowFromPoint(pt: POINT) -> isize;
        fn GetDpiForSystem() -> u32;
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        wnd_proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
        cls_extra: i32,
        wnd_extra: i32,
        instance: isize,
        icon: isize,
        cursor: isize,
        background: isize,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }

    /// `GUITHREADINFO`：取前台线程的插入符矩形（文本选择结束处）。
    #[repr(C)]
    struct GuiThreadInfo {
        cb_size: u32,
        flags: u32,
        hwnd_active: isize,
        hwnd_focus: isize,
        hwnd_capture: isize,
        hwnd_menu_owner: isize,
        hwnd_move_size: isize,
        hwnd_caret: isize,
        rc_caret: Rect,
    }

    static OUR_HWND: OnceLock<Option<isize>> = OnceLock::new();

    /// 找到本进程的主窗口 HWND（按进程 ID + 窗口标题含「无相笔记」匹配，命中即缓存）。
    /// 把我们自己的窗口带到前台（点屏幕右缘那道缝时用）。
    ///
    /// Windows 的前台锁：非前台进程直接 `SetForegroundWindow` 只会让任务栏闪一下。
    /// 经典绕法——先 `AttachThreadInput` 借前台线程的输入队列，再设前台，最后解绑。
    /// 只从主线程调（gpui 的 `update_window` 闭包里）。
    pub fn activate_our_window() {
        let Some(hwnd) = our_hwnd() else {
            return;
        };
        unsafe {
            let fg = GetForegroundWindow();
            if fg == hwnd {
                return;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            let mut pid = 0u32;
            let our_thread = GetWindowThreadProcessId(hwnd, &mut pid);
            let fg_thread = if fg != 0 {
                GetWindowThreadProcessId(fg, &mut pid)
            } else {
                0
            };
            if fg_thread != our_thread {
                AttachThreadInput(fg_thread, our_thread, 1);
            }
            SetForegroundWindow(hwnd);
            if fg_thread != our_thread {
                AttachThreadInput(fg_thread, our_thread, 0);
            }
        }
    }

    pub fn our_hwnd() -> Option<isize> {
        *OUR_HWND.get_or_init(|| {
            let mut found: Option<isize> = None;
            unsafe extern "system" fn probe(hwnd: isize, ctx: isize) -> i32 {
                unsafe {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid == GetCurrentProcessId() && IsWindowVisible(hwnd) != 0 {
                        let mut buf = [0u16; 256];
                        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256);
                        if n > 0 {
                            let title = String::from_utf16_lossy(&buf[..n as usize]);
                            // 精确匹配：写作窗标题是「无相笔记 · 写作」，不能被误认成主窗。
                            if title == "无相笔记" {
                                *(ctx as *mut Option<isize>) = Some(hwnd);
                                return 0; // 停止枚举
                            }
                        }
                    }
                }
                1 // 继续枚举
            }
            unsafe { EnumWindows(Some(probe), &mut found as *mut Option<isize> as isize) };
            found
        })
    }

    /// 发起窗口拖拽：释放鼠标捕获后**投递** WM_NCLBUTTONDOWN(HTCAPTION)，
    /// 让 DefWindowProc 进入系统模态移动循环（最大化窗口拖动=还原，原生行为）。
    /// 必须用 PostMessage 而非 SendMessage：本函数在点击回调里被调，此刻 gpui 的
    /// AppCell 正被借用；SendMessage 会让模态循环**嵌套在借用内**运转，任何嵌套
    /// 消息（WM_PAINT 等）重入 gpui 即触发 `RefCell already borrowed` panic 闪退。
    /// PostMessage 把模态循环推迟到回调结束、借用释放之后，安全。
    pub fn begin_window_drag() {
        if let Some(hwnd) = our_hwnd() {
            begin_window_drag_hwnd(hwnd);
        }
    }

    /// 对任意本进程窗口发起系统拖拽（悬浮卡窗的把手用）。
    /// 同 `begin_window_drag`：必须 PostMessage，理由同上（借用期内不得进模态循环）。
    pub fn begin_window_drag_hwnd(hwnd: isize) {
        unsafe {
            ReleaseCapture();
            PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
        }
    }

    /// 对光标正压着的那个本进程窗口发起拖拽（无边框自绘 chrome 的通用把手）。
    ///
    /// 为什么按光标取窗：捕捉卡 / 写作窗都没有系统标题栏，把手散落在不同窗里；
    /// 而把手被按下的瞬间，光标必然压在自己窗上——不是我们的窗，这次鼠标按下
    /// 根本不会派发到我们的视图。`WindowFromPoint` 即拿到它（gpui 一窗一个
    /// HWND，无子窗口，取到即准；屏幕右缘那道缝是 WS_EX_TRANSPARENT，会被跳过）。
    /// 仍校验进程 ID：绝不给别人的窗发移动消息。
    pub fn begin_window_drag_at_cursor() {
        unsafe {
            let mut pt: POINT = std::mem::zeroed();
            if GetCursorPos(&mut pt) == 0 {
                return;
            }
            let hwnd = WindowFromPoint(pt);
            if hwnd == 0 {
                return;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != GetCurrentProcessId() {
                return;
            }
            begin_window_drag_hwnd(hwnd);
        }
    }

    /// 读系统剪贴板文本（CF_UNICODETEXT）。
    pub fn read_clipboard_text() -> Option<String> {
        unsafe {
            if OpenClipboard(0) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let text = if handle == 0 {
                None
            } else {
                let ptr = GlobalLock(handle);
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    GlobalUnlock(handle);
                    Some(s)
                }
            };
            CloseClipboard();
            text
        }
    }

    /// 前台窗口信息：(App 名, 窗口标题)。
    pub fn foreground_window() -> (Option<String>, Option<String>) {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd == 0 {
                return (None, None);
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 512);
            let title = if n > 0 {
                Some(String::from_utf16_lossy(&buf[..n as usize]))
            } else {
                None
            };
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            (process_name(pid), title)
        }
    }

    fn process_name(pid: u32) -> Option<String> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle == 0 {
                return None;
            }
            let mut buf = [0u16; 512];
            let mut size = 512u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            let name = path
                .rsplit('\\')
                .next()
                .unwrap_or(&path)
                .trim_end_matches(".exe");
            Some(name.to_string())
        }
    }

    /// 等用户把 Alt/Shift 松开（⌥⇧C 命中时手指还压着键）。
    /// 若超时仍未松开，强制合成 Alt/Shift key-up，避免 Ctrl+C 被污染成
    /// Ctrl+Alt+Shift+C（目标 App 不认，剪贴板不会更新——真机踩过的坑）。
    /// 返回是否自然松开。
    fn wait_modifiers_released(timeout: Duration) -> bool {
        let start = std::time::Instant::now();
        loop {
            let held = unsafe {
                (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0
            };
            if !held {
                return true;
            }
            if start.elapsed() >= timeout {
                unsafe {
                    keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, 0);
                    keybd_event(VK_SHIFT, 0, KEYEVENTF_KEYUP, 0);
                }
                std::thread::sleep(Duration::from_millis(30));
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 模拟一次 Ctrl+C（keybd_event，旧 API 但零结构体风险）。
    fn send_copy() {
        unsafe {
            keybd_event(VK_CONTROL, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(15));
            keybd_event(VK_C, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(15));
            keybd_event(VK_C, 0, KEYEVENTF_KEYUP, 0);
            std::thread::sleep(Duration::from_millis(15));
            keybd_event(VK_CONTROL, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    /// 剪贴板是否已换成新内容（与捕前不同且非空）。
    fn clipboard_is_new(after: &Option<String>, before: &Option<String>) -> bool {
        after.is_some() && after != before
    }

    /// 轮询等剪贴板变化：目标 App 响应 Ctrl+C 是异步的，固定睡一觉在慢宿主上会读空。
    fn wait_clipboard_change(before: &Option<String>, window: Duration) -> Option<String> {
        let deadline = std::time::Instant::now() + window;
        let mut after = read_clipboard_text();
        loop {
            if clipboard_is_new(&after, before) {
                break;
            }
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
            after = read_clipboard_text();
        }
        after
    }

    /// 完整捕捉流程：先记前台窗口 → 等 Alt/Shift 松开 → Ctrl+C → 轮询等剪贴板
    /// 更新 → 与捕前内容对比。与捕前相同（没选中新东西）则 `got_text = false`。
    pub fn capture_selection() -> CapturedText {
        let (app, window_title) = foreground_window();
        let before = read_clipboard_text();
        wait_modifiers_released(MOD_RELEASE_TIMEOUT);
        send_copy();
        let mut after = wait_clipboard_change(&before, CLIPBOARD_WAIT);
        // 一次重试：浏览器渲染进程忙时，首次 Ctrl+C 偶尔没落到剪贴板。
        if !clipboard_is_new(&after, &before) {
            send_copy();
            after = wait_clipboard_change(&before, Duration::from_millis(300));
        }
        let after = after.unwrap_or_default();
        let changed = Some(&after) != before.as_ref();
        let got_text = changed && !after.trim().is_empty();
        CapturedText {
            text: after,
            app,
            window_title,
            location: foreground_location(),
            media: None,
            got_text,
            anchor: selection_anchor(),
        }
    }

    /// 读剪贴板中的位图（CF_DIB），原样返回 DIB 字节（含 BITMAPINFOHEADER）。
    /// 无图像时返回 `None`。调用方负责把它写成 BMP 文件。
    pub fn read_clipboard_dib() -> Option<Vec<u8>> {
        unsafe {
            if OpenClipboard(0) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_DIB);
            let bytes = if handle == 0 {
                None
            } else {
                let size = GlobalSize(handle);
                let ptr = GlobalLock(handle) as *const u8;
                if ptr.is_null() || size == 0 {
                    None
                } else {
                    Some(std::slice::from_raw_parts(ptr, size).to_vec())
                }
            };
            if handle != 0 {
                GlobalUnlock(handle);
            }
            CloseClipboard();
            bytes
        }
    }

    /// best-effort 出处坐标：前台窗口的 URL / 文件路径。
    ///
    /// 深度提取（浏览器地址栏、编辑器当前文件）需要 UI Automation / COM，**暂未接入**；
    /// 此处只做轻量启发：文件管理器类 App 直接把窗口标题当作文件夹线索，其余返回 `None`
    /// （窗口标题已由 `window_title` 携带，不必重复）。这是捕捉层「自动带」的占位骨架，
    /// 后续接 UIA 时能直接填进同一个字段。
    fn foreground_location() -> Option<String> {
        let (_app, title) = foreground_window();
        match title {
            Some(t) if is_explorer_like(&t) => Some(t),
            _ => None,
        }
    }

    /// 极简启发：标题以「桌面 / 此电脑 / 盘符」开头或含「 - 资源管理器」视为文件管理器。
    fn is_explorer_like(title: &str) -> bool {
        let t = title.trim();
        t.starts_with("桌面")
            || t.starts_with("此电脑")
            || t.starts_with("文档")
            || t.starts_with("::")
            || t.ends_with("资源管理器")
    }

    /// 截图热键流程：剪贴板里有图像就返回 DIB；否则回退为选中文字捕获。
    pub fn capture_screenshot() -> CapturedText {
        if let Some(dib) = read_clipboard_dib() {
            let (app, window_title) = foreground_window();
            return CapturedText {
                text: String::new(),
                app,
                window_title,
                location: foreground_location(),
                media: Some(dib),
                got_text: false,
                anchor: selection_anchor(),
            };
        }
        capture_selection()
    }

    /// 选区/光标的屏幕坐标（逻辑像素），用于把捕捉框锚定在「选中内容旁边」。
    ///
    /// 优先取前台线程的插入符矩形（`GUITHREADINFO.rcCaret`，文本选择结束处）；
    /// 取不到（如浏览器选区无插入符）则回退到鼠标位置（`GetCursorPos`，拖选结束处）。
    /// 物理像素按系统 DPI 折算成逻辑像素，保证高 DPI 屏上锚点不偏。
    /// 都取不到则返回 `None`（调用方回退到屏幕右下角）。
    fn selection_anchor() -> Option<(f32, f32)> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd != 0 {
                let mut pid = 0u32;
                let tid = GetWindowThreadProcessId(hwnd, &mut pid);
                if tid != 0 {
                    let mut info: GuiThreadInfo = std::mem::zeroed();
                    info.cb_size = std::mem::size_of::<GuiThreadInfo>() as u32;
                    if GetGUIThreadInfo(tid, &mut info) != 0 {
                        let r = info.rc_caret;
                        if r.right > r.left || r.bottom > r.top {
                            return Some(to_logical(r.left, r.bottom));
                        }
                    }
                }
            }
            let mut pt: POINT = std::mem::zeroed();
            if GetCursorPos(&mut pt) != 0 {
                return Some(to_logical(pt.x, pt.y));
            }
            None
        }
    }

    /// 物理像素 → 逻辑像素（按系统 DPI 折算）。
    fn to_logical(x: i32, y: i32) -> (f32, f32) {
        let dpi = unsafe { GetDpiForSystem() };
        let dpi = if dpi == 0 { 96 } else { dpi };
        (
            (x as f32) * 96.0 / dpi as f32,
            (y as f32) * 96.0 / dpi as f32,
        )
    }

    // ─────────────────── 屏幕右缘的细线（另一个空间的缝） ───────────────────

    /// 待处理强度（0 = 静默的缝，255 = 满满一腔待落位的卡）。
    /// AppState 在有 / 无待落位卡时写入，细线据此决定要不要呼吸。
    static EDGE_INTENSITY: AtomicU8 = AtomicU8::new(0);
    /// 流光起始时刻（UNIX 毫秒）：写入一张卡时置 now，细线扫一道光回应。
    static EDGE_SWEEP_AT: AtomicU64 = AtomicU64::new(0);
    /// 点细线的回调（拉开「另一个空间」）。窗过程不能捕获环境，故存静态。
    static EDGE_TAP: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

    fn now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    /// 细线的窗口过程：绘制（常态淡痕 / 呼吸 / 流光扫过）+ 点击转发。
    unsafe extern "system" fn edge_wnd_proc(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        match msg {
            WM_PAINT => unsafe {
                // 朱砂 #B5443A（COLORREF 是 0x00BBGGRR）
                let brush = CreateSolidBrush(0x003A_44B5);
                let dc = GetDC(hwnd);
                let now = now_ms();
                let intensity = EDGE_INTENSITY.load(Ordering::SeqCst) as f64 / 255.0;
                // 呼吸相位：有卡在等时才喘气。
                let phase =
                    ((now % EDGE_CYCLE_MS) as f64 / EDGE_CYCLE_MS as f64) * std::f64::consts::TAU;
                let breath = 0.5 + 0.5 * phase.sin();
                // 常态：一道几乎看不见的缝；有卡：泛起来喘气。
                let mut alpha = 26.0 + intensity * (46.0 + 170.0 * breath);
                // 一道光灌进线里、顺着线走下去、余韵渐消（写入的瞬间）。
                // 分层窗只有整窗一个 alpha，所以用「先灌满、再衰减」近似那道流光的走势。
                let sweep_at = EDGE_SWEEP_AT.load(Ordering::SeqCst);
                if sweep_at > 0 {
                    let t = (now - sweep_at) as f64 / EDGE_SWEEP_MS as f64;
                    if (0.0..1.0).contains(&t) {
                        // 前 1/4 灌进去，后 3/4 顺着线流走。
                        let glow = if t < 0.25 {
                            t / 0.25
                        } else {
                            1.0 - (t - 0.25) / 0.75
                        };
                        alpha = (alpha + 200.0 * glow).min(255.0);
                    }
                }
                let rect = Rect {
                    left: 0,
                    top: 0,
                    right: EDGE_WIDTH,
                    bottom: GetSystemMetrics(SM_CYSCREEN),
                };
                FillRect(dc, &rect, brush);
                ReleaseDC(hwnd, dc);
                let _ = (wparam, lparam);
                SetLayeredWindowAttributes(hwnd, 0, alpha.clamp(0.0, 255.0) as u8, LWA_ALPHA);
                0
            },
            WM_TIMER => {
                // 心跳：细线常驻（不隐藏），每帧重算 alpha / 流光位置。
                unsafe {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    InvalidateRect(hwnd, 0, 0);
                }
                0
            }
            WM_LBUTTONDOWN => {
                // 点那道缝 → 拉开线的另一侧（另一个空间）。
                if let Ok(guard) = EDGE_TAP.lock() {
                    if let Some(cb) = guard.as_ref() {
                        cb();
                    }
                }
                0
            }
            WM_DESTROY => unsafe {
                PostQuitMessage(0);
                0
            },
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    /// 启动屏幕右缘的细线：一条 3px、置顶、永不被激活的朱砂缝。
    ///
    /// - 常态几乎不可见——它只是「那里有另一个空间」的痕迹；
    /// - 有待落位的卡时按呼吸相位泛光（`set_edge_intensity`）；
    /// - 写入一张卡时一道流光顺线扫过（`pulse_edge_breath`）；
    /// - 点它 → `on_tap` 回调（拉开线的另一侧）。
    ///
    /// 为什么独立线程：它要有自己的 GetMessage 循环承载 WM_TIMER / 点击；
    /// 也绝不触碰 gpui 主线程，避免在 AppCell 借用期内重入。
    pub fn spawn_edge_thread(on_tap: impl Fn() + Send + 'static) {
        *EDGE_TAP.lock().unwrap() = Some(Box::new(on_tap));
        std::thread::spawn(|| {
            let class_name: Vec<u16> = "EmptyNotesEdge\0".encode_utf16().collect();
            let class = WndClassW {
                style: 0,
                wnd_proc: edge_wnd_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance: 0,
                icon: 0,
                cursor: 0,
                background: 0,
                menu_name: std::ptr::null(),
                class_name: class_name.as_ptr(),
            };
            if unsafe { RegisterClassW(&class) } == 0 {
                eprintln!("[EmptyNotes] 屏幕右缘细线注册失败，退化为无线索");
                return;
            }
            let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
            let hwnd = unsafe {
                CreateWindowExW(
                    // 刻意不加 WS_EX_TRANSPARENT：那道缝要能被点开。
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    WS_POPUP,
                    width - EDGE_WIDTH,
                    0,
                    EDGE_WIDTH,
                    height,
                    0,
                    0,
                    0,
                    0,
                )
            };
            if hwnd == 0 {
                eprintln!("[EmptyNotes] 屏幕右缘细线创建失败，退化为无线索");
                return;
            }
            unsafe {
                SetTimer(hwnd, 1, EDGE_TICK_MS, 0);
            }
            let mut msg: Msg = unsafe { std::mem::zeroed() };
            loop {
                if unsafe { GetMessageW(&mut msg, 0, 0, 0) } <= 0 {
                    break;
                }
            }
        });
    }

    /// 待落位的强度：0 = 静默的缝，255 = 满满一腔。卡片集合变化时写入。
    pub fn set_edge_intensity(v: u8) {
        EDGE_INTENSITY.store(v, Ordering::SeqCst);
    }

    /// 写入的瞬间：一道流光顺线扫过——卡片进了线的另一侧。
    pub fn pulse_edge_breath(_ms: u64) {
        EDGE_SWEEP_AT.store(now_ms(), Ordering::SeqCst);
    }
    /// 启动全局热键 ⌥⇧C 监听线程：命中即回调 `on_capture`。
    ///
    /// hWnd=NULL 的 RegisterHotKey 把 WM_HOTKEY 送进本线程消息队列；
    /// 独立线程常驻 GetMessage 循环，不占用 gpui 主线程。
    pub fn spawn_capture_hotkey<F>(mut on_capture: F)
    where
        F: FnMut(CapturedText) + Send + 'static,
    {
        std::thread::spawn(move || {
            let ok = unsafe {
                RegisterHotKey(0, 0, MOD_ALT | MOD_SHIFT, VK_C as u32)
            };
            if ok == 0 {
                eprintln!("[EmptyNotes] 全局热键 ⌥⇧C 注册失败（可能被占用）");
                return;
            }
            eprintln!("[EmptyNotes] 全局热键 ⌥⇧C 已就绪：任意界面选中文字后按下即可捕捉");
            let mut msg: Msg = unsafe { std::mem::zeroed() };
            loop {
                let ret = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
                if ret <= 0 {
                    break; // 0 = WM_QUIT，-1 = 错误
                }
                if msg.message == WM_HOTKEY {
                    // 注意：这里**不**把主窗口拉到前台。阅读场景下弹窗会打断阅读；
                    // 反馈交给屏幕边缘呼吸线（`pulse_edge_breath`），焦点留在原处。
                    on_capture(capture_selection());
                }
            }
        });
    }

    /// 截图热键（⌥⇧X，best-effort）：命中即尝试读剪贴板图像，有则回传 DIB，
    /// 无则回退为选中文字捕获。注册失败（被占用）只告警、不阻断。
    pub fn spawn_screenshot_hotkey<F>(mut on_capture: F)
    where
        F: FnMut(CapturedText) + Send + 'static,
    {
        std::thread::spawn(move || {
            let ok = unsafe { RegisterHotKey(0, 1, MOD_ALT | MOD_SHIFT, VK_X as u32) };
            if ok == 0 {
                eprintln!("[EmptyNotes] 截图热键 ⌥⇧X 注册失败（可能被占用），截图捕获不可用");
                return;
            }
            eprintln!("[EmptyNotes] 截图热键 ⌥⇧X 已就绪：剪贴板有图即存为截图卡");
            let mut msg: Msg = unsafe { std::mem::zeroed() };
            loop {
                let ret = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
                if ret <= 0 {
                    break;
                }
                if msg.message == WM_HOTKEY {
                    on_capture(capture_screenshot());
                }
            }
        });
    }
}

// ──────────────────────────────────────────────────────────── 非 Windows 桩

#[cfg(not(windows))]
mod imp {
    use super::CapturedText;

    pub fn our_hwnd() -> Option<isize> {
        None
    }
    pub fn activate_our_window() {}
    pub fn begin_window_drag() {}

    pub fn begin_window_drag_hwnd(_hwnd: isize) {}
    pub fn begin_window_drag_at_cursor() {}

    pub fn hwnd_by_title_contains(_fragment: &str) -> Option<isize> {
        None
    }
    pub fn is_our_window_foreground() -> bool {
        false
    }
    pub fn spawn_edge_thread(_on_tap: impl Fn() + Send + 'static) {}
    pub fn set_edge_intensity(_v: u8) {}
    pub fn pulse_edge_breath(_ms: u64) {}
    pub fn read_clipboard_text() -> Option<String> {
        None
    }
    pub fn capture_selection() -> CapturedText {
        CapturedText {
            text: String::new(),
            app: None,
            window_title: None,
            location: None,
            media: None,
            got_text: false,
            anchor: None,
        }
    }
    pub fn read_clipboard_dib() -> Option<Vec<u8>> {
        None
    }
    pub fn capture_screenshot() -> CapturedText {
        capture_selection()
    }
    pub fn spawn_capture_hotkey<F>(_on_capture: F)
    where
        F: FnMut(CapturedText) + Send + 'static,
    {
    }
    pub fn spawn_screenshot_hotkey<F>(_on_capture: F)
    where
        F: FnMut(CapturedText) + Send + 'static,
    {
    }
}

// ──────────────────────────────────────────────────────────── 统一出口

pub use imp::*;
