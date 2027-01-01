use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::{
        HiDpi::{
            GetDpiForSystem, GetDpiForWindow, GetWindowDpiAwarenessContext,
            SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, FindWindowExW, FindWindowW, GetClassNameW,
            GetClientRect, GetForegroundWindow, GetParent, GetShellWindow, GetSystemMetrics,
            GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, SetWindowPos,
            SystemParametersInfoW, GW_HWNDPREV, HWND_TOP, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN,
            SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOOWNERZORDER, WS_CHILD, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_NOPARENTNOTIFY, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

mod layer;
pub(super) use layer::Layer;

fn scale(zoom: f32) -> f32 {
    // SAFETY: 只查询主屏 DPI，不持有或修改系统资源。
    let dpi = unsafe { GetDpiForSystem() };
    zoom * (if dpi == 0 { 96 } else { dpi }) as f32 / 96.
}
fn logical(r: RECT, scale: f32) -> Rect {
    Rect::from_min_max(
        pos2(r.left as f32 / scale, r.top as f32 / scale),
        pos2(r.right as f32 / scale, r.bottom as f32 / scale),
    )
}

pub(super) fn work_area(zoom: f32) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: SPI_GETWORKAREA 写入调用期间有效的 RECT。
    let ok =
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, std::ptr::from_mut(&mut r).cast(), 0) };
    (ok != 0).then(|| logical(r, scale(zoom)))
}

#[derive(Default)]
pub(super) struct Taskbar {
    pub(super) layer: Layer,
    tray: HWND,
    updated: Option<Instant>,
    area: Option<Rect>,
    offset: [i32; 2],
    embedded: bool,
    use_popup: bool,
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        self.detach();
    }
}

impl Taskbar {
    fn detach(&mut self) {
        if layer::ours(self.layer.hwnd) {
            // SAFETY: 只销毁本实例创建的歌词子窗口，绝不改变任务栏本身的属性。
            unsafe {
                DestroyWindow(self.layer.hwnd);
            }
        }
        self.layer = Layer::default();
        self.area = None;
        self.embedded = false;
    }

    fn attach(&mut self, tray: HWND, embedded: bool) -> bool {
        // 直接按 WS_CHILD 创建，不在已建好的 OpenGL 主窗口上调用跨进程 SetParent。
        // SAFETY: 仅在创建子窗口期间匹配父窗口 DPI 感知，返回前恢复原线程的上下文。
        unsafe {
            let previous = if embedded {
                SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(tray))
            } else {
                null_mut()
            };
            let hwnd = CreateWindowExW(
                WS_EX_TRANSPARENT
                    | WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOPARENTNOTIFY
                    | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Hydrogen · 任务栏歌词"),
                if embedded { WS_CHILD } else { WS_POPUP },
                0,
                0,
                1,
                1,
                if embedded { tray } else { null_mut() },
                null_mut(),
                null_mut(),
                null(),
            );
            if !previous.is_null() {
                SetThreadDpiAwarenessContext(previous);
            }
            self.layer.hwnd = hwnd;
            self.embedded = embedded && !hwnd.is_null() && GetParent(hwnd) == tray;
            if embedded && !self.embedded {
                self.detach();
            }
            !self.layer.hwnd.is_null()
        }
    }

    pub(super) fn bounds(&mut self, ctx: &Context, dx: i32, dy: i32) -> Option<Rect> {
        if self.offset == [dx, dy]
            && self
                .updated
                .is_some_and(|last| last.elapsed() < Duration::from_millis(450))
        {
            return self.area;
        }
        self.offset = [dx, dy];
        self.updated = Some(Instant::now());
        // SAFETY: 读取 Shell 的窗口位置和层级，只调整本线程创建的歌词窗口。
        unsafe {
            let tray = FindWindowW(windows_sys::w!("Shell_TrayWnd"), null());
            let mut r = RECT::default();
            if tray != self.tray {
                self.detach();
                self.tray = tray;
                self.use_popup = false;
            }
            if tray.is_null()
                || IsWindowVisible(tray) == 0
                || GetWindowRect(tray, &mut r) == 0
                || !visible_bar(
                    r,
                    GetSystemMetrics(SM_CXSCREEN),
                    GetSystemMetrics(SM_CYSCREEN),
                )
            {
                self.detach();
                return None;
            }
            if !layer::ours(self.layer.hwnd) || self.embedded && GetParent(self.layer.hwnd) != tray
            {
                self.detach();
                if !self.use_popup && !self.attach(tray, true) {
                    self.use_popup = true;
                }
                if self.use_popup && !self.attach(tray, false) {
                    return None;
                }
            }
            // 真正嵌入后显隐随任务栏，不拿开始菜单的全屏容器判断游戏全屏。
            if !self.embedded && other_fullscreen(tray) {
                self.detach();
                return None;
            }
            let dpi = GetDpiForWindow(tray);
            let pixels = if dpi == 0 {
                scale(ctx.zoom_factor())
            } else {
                dpi as f32 / 96. * ctx.zoom_factor()
            };
            let mut client = RECT::default();
            if GetClientRect(tray, &mut client) == 0 {
                self.detach();
                return None;
            }
            let mut area = logical(client, pixels);
            if dx == 0 && area.width() > area.height() {
                let bounds = |class| {
                    let hwnd = FindWindowExW(tray, null_mut(), class, null());
                    let mut child = RECT::default();
                    if hwnd.is_null()
                        || IsWindowVisible(hwnd) == 0
                        || GetWindowRect(hwnd, &mut child) == 0
                    {
                        return None;
                    }
                    Some(logical(child, pixels).translate(-logical(r, pixels).min.to_vec2()))
                };
                if let Some(apps) = bounds(windows_sys::w!("ReBarWindow32")) {
                    let notify =
                        bounds(windows_sys::w!("TrayNotifyWnd")).map_or(area.right(), |n| n.left());
                    let widgets = bounds(windows_sys::w!("#32770")).map_or(0., |w| w.right());
                    area = free_strip(area, apps, widgets, notify);
                }
            }
            area = area.translate(vec2(dx as f32, dy as f32));
            let screen = area.translate(logical(r, pixels).min.to_vec2());
            let target = if self.embedded { area } else { screen };
            let hwnd = self.layer.hwnd;
            let changed = self.area != Some(screen);
            let reposition = changed || !self.embedded || !GetWindow(hwnd, GW_HWNDPREV).is_null();
            if reposition
                && SetWindowPos(
                    hwnd,
                    if self.embedded {
                        HWND_TOP
                    } else {
                        HWND_TOPMOST
                    },
                    (target.left() * pixels).round() as i32,
                    (target.top() * pixels).round() as i32,
                    (target.width() * pixels).round() as i32,
                    (target.height() * pixels).round() as i32,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ) == 0
            {
                self.use_popup = self.embedded;
                self.detach();
                return None;
            }
            if changed || IsWindowVisible(hwnd) == 0 {
                self.layer.invalidate();
            }
            self.area = Some(screen);
            self.area
        }
    }

    pub(super) fn flush(&mut self) {
        if !self.layer.flush() && self.embedded {
            self.detach();
            self.use_popup = true;
            self.updated = None;
        }
    }
}

fn visible_bar(r: RECT, width: i32, height: i32) -> bool {
    r.right.min(width) - r.left.max(0) > 8 && r.bottom.min(height) - r.top.max(0) > 8
}

// 居中任务栏的 XAML 图标区可能超出 ReBar 右边缘，按左侧留白镜像保留按钮区域。
fn free_strip(area: Rect, apps: Rect, widgets: f32, notify: f32) -> Rect {
    let left = widgets.max(area.left());
    let right = notify.min(area.right());
    let after = if apps.left() > area.width() * 0.1 {
        apps.right().max(area.right() - apps.left())
    } else {
        apps.right()
    };
    let gap = if right - after >= apps.left() - left {
        after..right
    } else {
        left..apps.left()
    };
    if gap.end - gap.start < 160. {
        return area;
    }
    Rect::from_min_max(pos2(gap.start, area.top()), pos2(gap.end, area.bottom()))
}

// 只有独立置顶后备窗口需要主动避让；Shell 的开始、搜索等无边框宿主不属于独占全屏。
fn other_fullscreen(tray: HWND) -> bool {
    let mut pid = 0;
    let mut rect = RECT::default();
    let mut class = [0u16; 128];
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: 所有输出参数指向调用期间有效的栈对象。
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null()
            || hwnd == tray
            || hwnd == GetShellWindow()
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid == std::process::id()
            || GetWindowRect(hwnd, &mut rect) == 0
        {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null()
            || monitor != MonitorFromWindow(tray, MONITOR_DEFAULTTONEAREST)
            || GetMonitorInfoW(monitor, &mut info) == 0
        {
            return false;
        }
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if [
            "Windows.UI.Core.CoreWindow",
            "XamlExplorerHostIslandWindow",
            "WorkerW",
            "Progman",
        ]
        .iter()
        .any(|name| name.encode_utf16().eq(class[..n as usize].iter().copied()))
        {
            return false;
        }
    }
    let screen = info.rcMonitor;
    rect.left <= screen.left
        && rect.top <= screen.top
        && rect.right >= screen.right - 2
        && rect.bottom >= screen.bottom - 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_taskbar_leaves_shell_buttons_and_existing_widgets_uncovered() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(2560., 48.));
        let apps = Rect::from_min_max(pos2(838., 0.), pos2(1415., 48.));
        let strip = free_strip(area, apps, 491., 2059.);
        assert!(strip.left() >= 491. && strip.right() <= 2059.);
        assert!(!strip.shrink(1.).intersects(apps));
        assert!(strip.right() <= 838. || strip.left() >= 1722.);
        assert_eq!(strip.height(), 48.);
        let strip = free_strip(area, apps, 800., 2059.);
        assert!(strip.left() >= 1722. && strip.right() <= 2059.);
    }

    #[test]
    fn taskbar_auto_hide_and_vertical_edges_use_visible_pixels() {
        let bar = |left, top, right, bottom| {
            visible_bar(
                RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
                1920,
                1080,
            )
        };
        assert!(bar(0, 1032, 1920, 1080));
        assert!(bar(0, 0, 48, 1080));
        assert!(!bar(0, 1078, 1920, 1126));
        assert!(!bar(-46, 0, 2, 1080));
    }
}
