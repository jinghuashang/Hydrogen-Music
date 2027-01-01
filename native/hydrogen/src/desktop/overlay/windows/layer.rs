//! 透明子窗口不能依赖 OpenGL 的 SwapBuffers 保留 alpha。复用同一块 32 位 DIB，
//! 将 egui 的预乘 BGRA 像素直接交给 Windows 合成，不做颜色键抠图。
use super::*;
use eframe::{
    egui_glow::CallbackFn,
    glow::{self, HasContext},
};
use std::{
    ptr::{null, null_mut},
    sync::Mutex,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    },
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        FindWindowExW, GetCursorPos, GetWindowLongW, SetWindowLongW, ShowWindow,
        UpdateLayeredWindow, GWL_EXSTYLE, SW_SHOWNOACTIVATE, ULW_ALPHA, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    },
};

struct Bitmap {
    size: SIZE,
    handle: HBITMAP,
    pixels: *mut u8,
    len: usize,
}

// SAFETY: 位图拥有整块 DIB，未永久选入任何 DC。绘制回调与提交通过同一把锁独占访问。
unsafe impl Send for Bitmap {}

impl Bitmap {
    fn new(cx: i32, cy: i32) -> Option<Self> {
        let len = (cx as usize).checked_mul(cy as usize)?.checked_mul(4)?;
        if cx <= 0 || cy <= 0 || len > isize::MAX as usize {
            return None;
        }
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cx,
                // 正高度的 DIB 和 glReadPixels 都从底行开始，行宽天然对齐。
                biHeight: cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = null_mut();
        // SAFETY: 使用系统分配的、由返回的 HBITMAP 独占的存储。
        let handle = unsafe {
            CreateDIBSection(
                null_mut(),
                &header,
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            )
        };
        (!handle.is_null()).then(|| Self {
            size: SIZE { cx, cy },
            handle,
            pixels: pixels.cast(),
            len,
        })
    }

    fn read(&mut self, gl: &glow::Context) {
        // SAFETY: 只在当前视口绘制完成后读取，4 字节 BGRA 与 DIB 行跨度、总长度一致。
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.pixels, self.len);
            gl.read_pixels(
                0,
                0,
                self.size.cx,
                self.size.cy,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(dst)),
            );
        }
    }

    fn show(&self, hwnd: HWND) -> bool {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: 只操作 UI 线程自己的窗口；先恢复原对象，再释放临时内存 DC。
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return false;
            }
            let old = SelectObject(dc, self.handle);
            let ok = !old.is_null()
                && UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    null(),
                    &self.size,
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0;
            if !old.is_null() {
                SelectObject(dc, old);
            }
            DeleteDC(dc);
            ok
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: 提交完成后位图已从 DC 取下。
        unsafe {
            DeleteObject(self.handle);
        }
    }
}

pub(super) fn ours(hwnd: HWND) -> bool {
    // SAFETY: 仅查询窗口所属线程，不使用外部窗口传入的数据。
    unsafe { !hwnd.is_null() && GetWindowThreadProcessId(hwnd, null_mut()) == GetCurrentThreadId() }
}

#[derive(Default)]
pub(in crate::desktop::overlay) struct Layer {
    pub(super) hwnd: HWND,
    pixels: Option<Arc<Mutex<Option<Bitmap>>>>,
    last: Option<egui::Id>,
    pending: bool,
}

impl Layer {
    pub(in crate::desktop::overlay) fn close(&mut self) {
        if self.pixels.is_some() {
            *self = Self::default();
        }
    }

    pub(in crate::desktop::overlay) fn invalidate(&mut self) {
        self.last = None;
    }

    pub(in crate::desktop::overlay) fn pointer_inside(&self) -> bool {
        let mut p = POINT::default();
        let mut r = RECT::default();
        // 完全透明的像素不产生鼠标消息，仍需能从空白处唤起拖动与锁定工具。
        // SAFETY: 两个输出结构仅在查询成功后读取。
        unsafe {
            ours(self.hwnd)
                && GetWindowRect(self.hwnd, &mut r) != 0
                && GetCursorPos(&mut p) != 0
                && p.x >= r.left
                && p.x < r.right
                && p.y >= r.top
                && p.y < r.bottom
        }
    }

    pub(in crate::desktop::overlay) fn present_desktop(
        &mut self,
        ctx: &Context,
        caption: &Caption<'_>,
        opacity: f32,
        karaoke: bool,
        locked: bool,
        interacting: bool,
    ) {
        // SAFETY: 视口由 eframe 管理，只处理本线程刚创建的歌词窗口，不接管同名进程。
        unsafe {
            if !ours(self.hwnd) {
                let mut hwnd = null_mut();
                loop {
                    hwnd = FindWindowExW(
                        null_mut(),
                        hwnd,
                        null(),
                        windows_sys::w!("Hydrogen · 桌面歌词"),
                    );
                    if hwnd.is_null() {
                        return;
                    }
                    if ours(hwnd) {
                        break;
                    }
                }
                self.hwnd = hwnd;
                self.invalidate();
            }
            let old = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let style = (old | WS_EX_LAYERED) & !WS_EX_TRANSPARENT
                | if locked { WS_EX_TRANSPARENT } else { 0 };
            if style != old {
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, style as i32);
                self.invalidate();
            }
        }
        if !locked {
            ctx.request_repaint_after_for(Duration::from_millis(80), ViewportId::ROOT);
        }
        self.capture(ctx, caption, opacity, karaoke, interacting);
    }

    pub(in crate::desktop::overlay) fn capture(
        &mut self,
        ctx: &Context,
        caption: &Caption<'_>,
        opacity: f32,
        karaoke: bool,
        interacting: bool,
    ) {
        let rect = ctx.content_rect();
        let key = egui::Id::new((
            caption.text,
            caption.translation,
            caption.timed_words,
            if karaoke {
                caption.progress.to_bits()
            } else {
                0
            },
            opacity.to_bits(),
            rect.width().to_bits(),
            rect.height().to_bits(),
            ctx.pixels_per_point().to_bits(),
            ctx.system_theme() == Some(egui::Theme::Dark),
        ));
        // 暂停、纯文本歌词、无指针时复用系统已合成的内容。悬停结束需再提交一帧透明背景。
        if ctx.will_discard() || !interacting && self.last == Some(key) {
            return;
        }
        self.last = (!interacting).then_some(key);
        self.pending = true;
        let pixels = self.pixels.get_or_insert_default().clone();
        ctx.debug_painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                let [w, h] = info.screen_size_px.map(|n| n as i32);
                let mut bitmap = pixels.lock().unwrap();
                if bitmap
                    .as_ref()
                    .is_none_or(|b| (b.size.cx, b.size.cy) != (w, h))
                {
                    *bitmap = Bitmap::new(w, h);
                }
                if let Some(bitmap) = bitmap.as_mut() {
                    bitmap.read(painter.gl());
                }
            })),
        });
    }

    // 在视口交换缓冲后提交，避免 OpenGL 的不透明交换链覆盖分层结果。
    pub(in crate::desktop::overlay) fn flush(&mut self) -> bool {
        if !std::mem::take(&mut self.pending) {
            return true;
        }
        let ok = ours(self.hwnd)
            && self.pixels.as_ref().is_some_and(|p| {
                p.lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|b| b.show(self.hwnd))
            });
        if !ok {
            self.invalidate();
        } else {
            // SAFETY: 窗口已完成首次合成，显示时不抢占前台焦点。
            unsafe {
                if IsWindowVisible(self.hwnd) == 0 {
                    ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
        ok
    }
}
