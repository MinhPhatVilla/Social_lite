use super::*;
use lite_core::updater::{ReleaseInfo, CURRENT_VERSION};
use std::cell::RefCell;
use windows_sys::Win32::Graphics::Gdi::DT_END_ELLIPSIS;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowTextW, BS_OWNERDRAW, WM_COMMAND, WM_DRAWITEM, WS_CLIPCHILDREN, WS_TABSTOP,
};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Hidden,
    Checking,
    Offer(ReleaseInfo),
    Downloading(ReleaseInfo),
    Current,
    Updated(Vec<String>),
    Failed(String),
}

impl Panel {
    fn content(&self) -> (String, Vec<String>) {
        match self {
            Self::Offer(info) => {
                let mut notes = info.notes.clone();
                if notes.is_empty() {
                    notes.push("Ứng dụng sẽ tự khởi động lại sau khi cập nhật.".into());
                }
                (
                    format!(
                        "Đã có Social Lite {}   ·   Hiện tại v{CURRENT_VERSION}",
                        info.tag
                    ),
                    notes,
                )
            }
            Self::Checking => ("Đang kiểm tra phiên bản mới…".into(), vec![]),
            Self::Downloading(info) => (
                format!("Đang tải và kiểm tra Social Lite {}…", info.tag),
                vec!["Ứng dụng sẽ tự khởi động lại khi hoàn tất.".into()],
            ),
            Self::Updated(notes) => (
                format!("Đã cập nhật Social Lite v{CURRENT_VERSION}"),
                notes.clone(),
            ),
            Self::Current => (
                format!("Social Lite v{CURRENT_VERSION} đã là bản mới nhất"),
                vec![],
            ),
            Self::Failed(error) => ("Chưa thể cập nhật Social Lite".into(), vec![error.clone()]),
            Self::Hidden => (String::new(), vec![]),
        }
    }

    fn buttons(&self) -> [&'static str; 2] {
        match self {
            Self::Offer(_) => ["Cập nhật ngay", "Để sau"],
            Self::Current | Self::Updated(_) => ["", "Đóng"],
            Self::Failed(_) => ["Thử lại", "Đóng"],
            _ => ["", ""],
        }
    }

    fn action(&self, id: usize) -> Option<UserEvent> {
        match (self, id) {
            (Self::Offer(info), 1) => Some(UserEvent::InstallUpdate(info.tag.clone())),
            (Self::Failed(_), 1) => Some(UserEvent::CheckForUpdates),
            (_, 2) if !self.buttons()[1].is_empty() => Some(UserEvent::DismissUpdate),
            _ => None,
        }
    }
}

// Match the lifetime of the single native hub window on its UI thread.
thread_local! {
    static DISPLAY: RefCell<(Panel, f32)> = RefCell::new((Panel::Hidden, 1.0));
}

struct Layout {
    height: i32,
    text_width: i32,
    buttons: [HitRect; 2],
}

fn layout(panel: &Panel, width: i32, scale: f32) -> Layout {
    let px = |n: f32| (n * scale).round() as i32;
    let labels = panel.buttons();
    let actions = !labels[0].is_empty();
    let narrow = actions && width < px(740.0);
    let count = panel.content().1.len() as i32;
    let head = (px(48.0) + count * px(19.0)).max(px(58.0));
    let height = if *panel == Panel::Hidden {
        0
    } else {
        head + if narrow { px(42.0) } else { 0 }
    };
    let base = if narrow { px(20.0) } else { width - px(238.0) };
    let y = if narrow {
        head - px(5.0)
    } else {
        (head - px(34.0)) / 2
    };
    let right = if narrow || labels[1].is_empty() {
        width
    } else if actions {
        base
    } else {
        width - px(102.0)
    };
    Layout {
        height,
        text_width: (right - px(36.0)).max(1),
        buttons: [
            HitRect {
                x: base,
                y,
                w: px(132.0),
                h: px(34.0),
            },
            HitRect {
                x: base + px(140.0),
                y,
                w: px(80.0),
                h: px(34.0),
            },
        ],
    }
}

pub struct UpdateBar {
    hwnd: HWND,
    buttons: [HWND; 2],
}

impl UpdateBar {
    pub(super) unsafe fn create(parent: HWND) -> Self {
        let instance = GetModuleHandleW(null());
        let name = to_wide("SocialLiteUpdateBar");
        let mut class: WNDCLASSEXW = zeroed();
        class.cbSize = size_of::<WNDCLASSEXW>() as u32;
        class.hInstance = instance;
        class.lpfnWndProc = Some(bar_proc);
        class.lpszClassName = name.as_ptr();
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance,
            null(),
        );
        let buttons = [1usize, 2].map(|id| {
            CreateWindowExW(
                0,
                to_wide("BUTTON").as_ptr(),
                null(),
                WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
                0,
                0,
                0,
                0,
                hwnd,
                id as _,
                instance,
                null(),
            )
        });
        Self { hwnd, buttons }
    }

    pub fn place(&self, panel: &Panel, left: i32, width: i32, scale: f32, fullscreen: bool) -> i32 {
        let dims = layout(panel, width, scale);
        unsafe {
            if fullscreen || dims.height == 0 || self.hwnd.is_null() {
                ShowWindow(self.hwnd, SW_HIDE);
                return 0;
            }
            DISPLAY.with(|d| *d.borrow_mut() = (panel.clone(), scale));
            MoveWindow(self.hwnd, left, 0, width, dims.height, 1);
            for (i, label) in panel.buttons().into_iter().enumerate() {
                let button = self.buttons[i];
                let r = dims.buttons[i];
                if label.is_empty() {
                    ShowWindow(button, SW_HIDE);
                } else {
                    SetWindowTextW(button, to_wide(label).as_ptr());
                    MoveWindow(button, r.x, r.y, r.w, r.h, 1);
                    ShowWindow(button, SW_SHOW);
                    InvalidateRect(button, null(), 0);
                }
            }
            ShowWindow(self.hwnd, SW_SHOW);
            InvalidateRect(self.hwnd, null(), 0);
        }
        dims.height
    }
}

unsafe fn draw_bar(dc: HDC, width: i32, panel: &Panel, scale: f32) {
    let px = |v: f32| (v * scale).round() as i32;
    let dims = layout(panel, width, scale);
    let (heading, notes) = panel.content();
    let failed = matches!(panel, Panel::Failed(_));
    let accent = if failed {
        (255, 185, 109)
    } else {
        (94, 234, 169)
    };
    let mut gfx = null_mut();
    GdipCreateFromHDC(dc, &mut gfx);
    if !gfx.is_null() {
        fill_round_rect(
            gfx,
            0.0,
            0.0,
            width as f32,
            dims.height as f32,
            0.5,
            argb(255, 18, 32, 43),
        );
        fill_round_rect(
            gfx,
            0.0,
            0.0,
            3.0 * scale,
            dims.height as f32,
            0.5,
            argb(255, accent.0, accent.1, accent.2),
        );
        GdipDeleteGraphics(gfx);
    }
    let title = create_ui_font(px(16.0), FW_BOLD);
    let small = create_ui_font(px(13.0), FW_NORMAL);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    let text = HitRect {
        x: px(20.0),
        y: if notes.is_empty() { px(17.0) } else { px(10.0) },
        w: dims.text_width,
        h: px(24.0),
    };
    draw_gdi_text(
        dc,
        &heading,
        text,
        title,
        gdi_rgb(accent.0, accent.1, accent.2),
        flags,
    );
    for (i, line) in notes.iter().enumerate() {
        let line = if notes.len() > 1 {
            format!("•  {line}")
        } else {
            line.clone()
        };
        draw_gdi_text(
            dc,
            &line,
            HitRect {
                y: px(35.0) + i as i32 * px(19.0),
                h: px(19.0),
                ..text
            },
            small,
            gdi_rgb(223, 233, 241),
            flags,
        );
    }
    DeleteObject(title);
    DeleteObject(small);
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT, panel: &Panel, scale: f32) {
    let primary = item.CtlID == 1;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let r = item.rcItem;
    let rect = HitRect {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    };
    let mut gfx = null_mut();
    GdipCreateFromHDC(item.hDC, &mut gfx);
    if !gfx.is_null() {
        GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);
        let color = match (primary, pressed) {
            (true, false) => argb(255, 94, 234, 169),
            (true, true) => argb(255, 49, 198, 138),
            (false, false) => argb(255, 44, 62, 78),
            (false, true) => argb(255, 62, 84, 104),
        };
        let (w, h) = (rect.w as f32, rect.h as f32);
        fill_round_rect(gfx, 0.0, 0.0, w, h, 0.5, argb(255, 18, 32, 43));
        fill_round_rect(gfx, 0.0, 0.0, w, h, 7.0 * scale, color);
        if item.itemState & ODS_FOCUS != 0 {
            stroke_round_rect(
                gfx,
                RectF {
                    X: 1.0,
                    Y: 1.0,
                    Width: w - 2.0,
                    Height: h - 2.0,
                },
                6.0 * scale,
                argb(255, 255, 255, 255),
                1.5 * scale,
            );
        }
        GdipDeleteGraphics(gfx);
    }
    let font = create_ui_font((13.0 * scale).round() as i32, FW_SEMIBOLD);
    let color = if primary {
        gdi_rgb(7, 42, 34)
    } else {
        gdi_rgb(239, 244, 251)
    };
    draw_gdi_text(
        item.hDC,
        panel.buttons()[if primary { 0 } else { 1 }],
        rect,
        font,
        color,
        DT_SINGLELINE | DT_CENTER | DT_VCENTER,
    );
    DeleteObject(font);
}

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_COMMAND if wp == 1 || wp == 2 => {
            let action = DISPLAY.with(|d| d.borrow().0.action(wp));
            if let (Some(event), Some(proxy)) = (action, UI_PROXY.get()) {
                let _ = proxy.send_event(event);
            }
            0
        }
        WM_DRAWITEM if lp != 0 => {
            DISPLAY.with(|d| {
                let state = d.borrow();
                draw_button(&*(lp as *const DRAWITEMSTRUCT), &state.0, state.1);
            });
            1
        }
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = zeroed();
            GetClientRect(hwnd, &mut rc);
            DISPLAY.with(|d| {
                let state = d.borrow();
                draw_bar(dc, rc.right, &state.0, state.1);
            });
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetWindowTextW};

    #[test]
    fn buttons_and_notes_fit_small_and_large_windows() {
        let offer = Panel::Offer(crate::sample_update());
        assert!(matches!(offer.action(1),Some(UserEvent::InstallUpdate(tag)) if tag=="v2.1.0"));
        assert!(matches!(offer.action(2), Some(UserEvent::DismissUpdate)));
        assert!(Panel::Downloading(crate::sample_update())
            .action(1)
            .is_none());
        assert!(matches!(
            Panel::Failed("x".into()).action(1),
            Some(UserEvent::CheckForUpdates)
        ));
        for s in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for w in [500.0, 739.0, 740.0, 1222.0] {
                let width = (w * s) as i32;
                let dims = layout(&offer, width, s);
                let [a, b] = dims.buttons;
                assert!(a.x + a.w < b.x && b.x + b.w <= width);
                assert!(a.y + a.h <= dims.height);
                assert!(a.y >= (73.0 * s) as i32 || a.x >= dims.text_width + (20.0 * s) as i32);
                assert_eq!(layout(&Panel::Hidden, width, s).height, 0);
            }
        }
    }

    #[test]
    fn real_windows_controls_have_correct_actions_and_hide_in_fullscreen() {
        unsafe {
            let parent = CreateWindowExW(
                0,
                to_wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1000,
                720,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!parent.is_null());
            let bar = UpdateBar::create(parent);
            let offer = Panel::Offer(crate::sample_update());
            assert!(bar.place(&offer, 58, 942, 1.0, false) > 0);
            for (i, label) in ["Cập nhật ngay", "Để sau"].iter().enumerate() {
                let mut buf = [0u16; 64];
                let n = GetWindowTextW(bar.buttons[i], buf.as_mut_ptr(), 64);
                assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), *label);
            }
            assert_eq!(bar.place(&offer, 0, 1000, 1.0, true), 0);
            assert_eq!(bar.place(&Panel::Hidden, 58, 942, 1.0, false), 0);
            DestroyWindow(parent);
        }
    }
}
