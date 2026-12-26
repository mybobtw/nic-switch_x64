// 佈景主題（10 組配色）、WCAG 亮度對比、Per-Monitor DPI、GDI+ 雙緩衝自繪、控制項子類別與動態雙燈系統匣圖示

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ptr::null_mut;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FillRect, GdiFlush, GetDC, GetTextExtentPoint32W, InvalidateRect, MapWindowPoints, ReleaseDC,
    SelectObject, SetBkMode, SetTextColor, SetViewportOrgEx, BITMAPINFO, BITMAPINFOHEADER,
    CLEARTYPE_QUALITY, DEFAULT_CHARSET, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FW_BOLD,
    FW_NORMAL, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromStream,
    GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDisposeImage, GdipDrawImageRectI,
    GdipDrawPath, GdipFillPath, GdipFillPolygonI, GdipGetImageHeight, GdipGetImageWidth,
    GdipSetInterpolationMode, GdipSetSmoothingMode, GpBitmap, GpBrush, GpGraphics, GpImage,
    GpPath, GpPen, GpSolidFill, InterpolationModeHighQualityBicubic, Point,
    SmoothingModeAntiAlias, Status, UnitPixel,
};
use windows::Win32::System::LibraryLoader::{
    FindResourceW, GetModuleHandleW, LoadResource, LockResource, SizeofResource,
};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::System::WindowsProgramming::MulDiv;
use windows::Win32::UI::Controls::{
    ImageList_Destroy, SetWindowTheme, BST_CHECKED, CDDS_ITEMPREPAINT, CDDS_POSTPAINT,
    CDDS_PREPAINT, CDIS_SELECTED, CDRF_DODEFAULT, CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYPOSTPAINT,
    CDRF_SKIPDEFAULT, DRAWITEMSTRUCT, HDHITTESTINFO, HDI_FORMAT, HDI_TEXT, HDITEMW,
    HDM_GETITEMCOUNT, HDM_GETITEMRECT, HDM_GETITEMW, HDM_HITTEST, HDF_SORTDOWN, HDF_SORTUP,
    HHT_ONHEADER, HIMAGELIST, LIST_VIEW_ITEM_STATE_FLAGS, LVIF_STATE, LVIF_TEXT, LVIR_BOUNDS,
    LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_DELETEALLITEMS, LVM_GETHEADER, LVM_GETITEMCOUNT,
    LVM_GETITEMRECT, LVM_GETITEMSTATE, LVM_GETITEMTEXTW, LVM_GETNEXTITEM, LVM_GETTOPINDEX,
    LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SETBKCOLOR, LVM_SETCOLUMNWIDTH,
    LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETIMAGELIST, LVM_SETITEMSTATE, LVM_SETITEMTEXTW,
    LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR, LVNI_SELECTED, LVSIL_SMALL, LVS_EX_DOUBLEBUFFER,
    LVS_EX_FULLROWSELECT, LVCOLUMNW, NMCUSTOMDRAW, NMHDR, NMLVCUSTOMDRAW, NM_CUSTOMDRAW,
    ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, TCIF_TEXT, TCITEMW, TCM_GETCURSEL,
    TCM_GETITEMCOUNT, TCM_GETITEMRECT, TCM_GETITEMW, TCM_HITTEST, TCM_SETCURSEL, TCHITTESTINFO,
    WM_MOUSELEAVE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, IsWindowEnabled, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SHCreateMemStream, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, DrawIconEx, GetClientRect, GetCursorPos, GetDlgCtrlID,
    GetParent, GetPropW, GetSystemMetrics, GetWindowRect, GetWindowTextW, LoadImageW,
    RemovePropW, SendMessageW, SetPropW, BM_GETCHECK, BM_GETSTATE, BM_SETCHECK, BM_SETSTATE,
    CB_ADDSTRING, CB_GETCURSEL, CB_GETDROPPEDSTATE, CB_GETLBTEXT, CB_GETLBTEXTLEN,
    CB_RESETCONTENT, CB_SETCURSEL, CB_SHOWDROPDOWN, DI_NORMAL, HICON, ICONINFO, IMAGE_ICON,
    IMAGE_FLAGS, SM_CXSMICON, WM_CAPTURECHANGED, WM_ENABLE, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NOTIFY, WM_PAINT, WM_SETFOCUS,
    WM_SETTEXT, WM_UPDATEUISTATE,
};

const BST_PUSHED: u32 = 0x0004;
const RT_RCDATA: PCWSTR = PCWSTR(10 as *const u16);

use crate::common::{from_wide_slice, lock_app_data, to_wide, ID_THEME};

// 視窗屬性靜態 UTF-16 鍵值，避免高頻 WM_MOUSEMOVE 每次配置 Vec<u16>
const PROP_HOT: &[u16] = &[b'h' as u16, b'o' as u16, b't' as u16, 0];
const PROP_TAB_HOT: &[u16] = &[
    b't' as u16, b'a' as u16, b'b' as u16, b'_' as u16, b'h' as u16, b'o' as u16, b't' as u16, 0,
];
const PROP_TAB_DOWN: &[u16] = &[
    b't' as u16, b'a' as u16, b'b' as u16, b'_' as u16, b'd' as u16, b'o' as u16, b'w' as u16,
    b'n' as u16, 0,
];
const PROP_LIST_SUB: &[u16] = &[
    b'l' as u16, b'v' as u16, b'_' as u16, b's' as u16, b'u' as u16, b'b' as u16, 0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary = 1,
    Ok = 2,
    Warn = 3,
    Del = 4,
    Slate = 5,
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub dark: bool,
    pub bg: COLORREF,
    pub card: COLORREF,
    pub border: COLORREF,
    pub text: COLORREF,
    pub sub: COLORREF,
    pub accent: COLORREF,
    pub tab: [COLORREF; 6],
    pub primary: COLORREF,
    pub slate: COLORREF,
}

pub const fn hex(v: u32) -> COLORREF {
    COLORREF(((v >> 16) & 0xFF) | (v & 0xFF00) | ((v & 0xFF) << 16))
}

pub const CLR_NONE: COLORREF = COLORREF(0xFFFF_FFFF);
pub const LOGO_PLATE: COLORREF = hex(0xF0F0F0);

/// 全部 10 組淺色／深色配色集中於此
pub const THEMES: &[Theme] = &[
    Theme {
        name: "清爽辦公（淺）",
        dark: false,
        bg: hex(0xF4F6F9),
        card: hex(0xFFFFFF),
        border: hex(0xCBD5E1),
        text: hex(0x1E293B),
        sub: hex(0x475569),
        accent: hex(0x2563EB),
        tab: [
            hex(0x2563EB),
            hex(0x0D7A5F),
            hex(0xB45309),
            hex(0x7E3AA0),
            hex(0x0E7490),
            hex(0xB23A48),
        ],
        primary: hex(0x2563EB),
        slate: hex(0x64748B),
    },
    Theme {
        name: "護眼紙張（淺）",
        dark: false,
        bg: hex(0xF5F3EF),
        card: hex(0xFFFFFF),
        border: hex(0xCBD5E1),
        text: hex(0x292524),
        sub: hex(0x57534E),
        accent: hex(0x0F766E),
        tab: [
            hex(0x0F766E),
            hex(0x4D7C0F),
            hex(0xB45309),
            hex(0x86469C),
            hex(0x0369A1),
            hex(0xAA3E3E),
        ],
        primary: hex(0x0F766E),
        slate: hex(0x78716C),
    },
    Theme {
        name: "極簡冷灰（淺）",
        dark: false,
        bg: hex(0xEEF2F6),
        card: hex(0xFFFFFF),
        border: hex(0xCBD5E1),
        text: hex(0x0F172A),
        sub: hex(0x475569),
        accent: hex(0x0284C7),
        tab: [
            hex(0x0284C7),
            hex(0x337864),
            hex(0xA16207),
            hex(0x6366F1),
            hex(0x155E75),
            hex(0x9F465A),
        ],
        primary: hex(0x0284C7),
        slate: hex(0x64748B),
    },
    Theme {
        name: "晨霧鼠尾草（淺）",
        dark: false,
        bg: hex(0xF2F6F4),
        card: hex(0xFFFFFF),
        border: hex(0xCBD5E1),
        text: hex(0x1B2B25),
        sub: hex(0x4A6158),
        accent: hex(0x059669),
        tab: [
            hex(0x059669),
            hex(0x2F6690),
            hex(0xA16207),
            hex(0x7E3AA0),
            hex(0x0E7490),
            hex(0xA8475A),
        ],
        primary: hex(0x2F6690),
        slate: hex(0x64748B),
    },
    Theme {
        name: "溫潤砂岩（淺）",
        dark: false,
        bg: hex(0xF8F4F0),
        card: hex(0xFFFFFF),
        border: hex(0xD6D3D1),
        text: hex(0x2E231C),
        sub: hex(0x615247),
        accent: hex(0xC2410C),
        tab: [
            hex(0xC2410C),
            hex(0x4D7C0F),
            hex(0x0F766E),
            hex(0x7E3AA0),
            hex(0x0369A1),
            hex(0x9F1D5A),
        ],
        primary: hex(0x2F6690),
        slate: hex(0x78716C),
    },
    Theme {
        name: "霧面薰衣（淺）",
        dark: false,
        bg: hex(0xF5F3F8),
        card: hex(0xFFFFFF),
        border: hex(0xCBD5E1),
        text: hex(0x241E30),
        sub: hex(0x574D68),
        accent: hex(0x6D28D9),
        tab: [
            hex(0x6D28D9),
            hex(0x0D7A5F),
            hex(0xB45309),
            hex(0x2F6690),
            hex(0x0E7490),
            hex(0xB23A48),
        ],
        primary: hex(0x6D28D9),
        slate: hex(0x6B6480),
    },
    Theme {
        name: "沉穩石墨（深）",
        dark: true,
        bg: hex(0x1E222A),
        card: hex(0x282C34),
        border: hex(0x3E4148),
        text: hex(0xE2E8F0),
        sub: hex(0x94A3B8),
        accent: hex(0x38BDF8),
        tab: [
            hex(0x38BDF8),
            hex(0x5EC8A8),
            hex(0xE8A25C),
            hex(0xC4A1F0),
            hex(0x5FC4D8),
            hex(0xF092A0),
        ],
        primary: hex(0x38BDF8),
        slate: hex(0xA3B1C6),
    },
    Theme {
        name: "柔和深綠（深）",
        dark: true,
        bg: hex(0x1A201E),
        card: hex(0x232B28),
        border: hex(0x39403E),
        text: hex(0xE2ECE9),
        sub: hex(0x9BB0A8),
        accent: hex(0x34D399),
        tab: [
            hex(0x34D399),
            hex(0xB8CC6A),
            hex(0xE8A25C),
            hex(0xC4A1F0),
            hex(0x5FC4D8),
            hex(0xF092A0),
        ],
        primary: hex(0x7CB7F5),
        slate: hex(0xA3B1C6),
    },
    Theme {
        name: "午夜深藍（深）",
        dark: true,
        bg: hex(0x141B29),
        card: hex(0x1D273B),
        border: hex(0x343D4F),
        text: hex(0xE2E8F0),
        sub: hex(0x94A3B8),
        accent: hex(0x60A5FA),
        tab: [
            hex(0x60A5FA),
            hex(0x5EC8A8),
            hex(0xE8A25C),
            hex(0xC4A1F0),
            hex(0x5FC4D8),
            hex(0xF092A0),
        ],
        primary: hex(0x60A5FA),
        slate: hex(0xA3B1C6),
    },
    Theme {
        name: "暖炭琥珀（深）",
        dark: true,
        bg: hex(0x1F1D1B),
        card: hex(0x2A2724),
        border: hex(0x3F3D3A),
        text: hex(0xEFECE6),
        sub: hex(0xA8A29E),
        accent: hex(0xF59E0B),
        tab: [
            hex(0xF59E0B),
            hex(0x5EC8A8),
            hex(0xB8CC6A),
            hex(0xC4A1F0),
            hex(0x5FC4D8),
            hex(0xF092A0),
        ],
        primary: hex(0x7CB7F5),
        slate: hex(0xA3B1C6),
    },
];

pub fn theme_index_by_name(name: &str) -> Option<usize> {
    THEMES.iter().position(|t| t.name == name)
}

pub fn theme_name_by_index(idx: usize) -> &'static str {
    THEMES.get(idx).unwrap_or(&THEMES[0]).name
}

/// UI 執行緒專用的字型、畫刷、DPI 與按鈕配色狀態
pub struct ThemeUi {
    pub dpi: u32,
    pub font: HFONT,
    pub bold: HFONT,
    pub font_big: HFONT,
    pub head: HFONT,
    pub title: HFONT,
    pub mono: HFONT,
    pub mono_b: HFONT,
    pub br_bg: HBRUSH,
    pub br_card: HBRUSH,
    pub row_img: HIMAGELIST,
    pub btn_clr: BTreeMap<i32, BtnKind>,
    pub logo_bmp: *mut GpBitmap,
    pub logo_tried: bool,
}

impl Default for ThemeUi {
    fn default() -> Self {
        Self {
            dpi: 96,
            font: HFONT::default(),
            bold: HFONT::default(),
            font_big: HFONT::default(),
            head: HFONT::default(),
            title: HFONT::default(),
            mono: HFONT::default(),
            mono_b: HFONT::default(),
            br_bg: HBRUSH::default(),
            br_card: HBRUSH::default(),
            row_img: HIMAGELIST::default(),
            btn_clr: BTreeMap::new(),
            logo_bmp: null_mut(),
            logo_tried: false,
        }
    }
}

thread_local! {
    pub static UI_RES: RefCell<ThemeUi> = RefCell::new(ThemeUi::default());
}

pub fn cur_theme() -> &'static Theme {
    let idx = lock_app_data().theme_idx;
    THEMES.get(idx).unwrap_or(&THEMES[0])
}

pub fn set_dpi(dpi: u32) {
    UI_RES.with(|u| u.borrow_mut().dpi = dpi.max(96));
}

pub fn get_dpi() -> u32 {
    UI_RES.with(|u| u.borrow().dpi)
}

pub fn set_btn_kind(id: i32, kind: BtnKind) {
    UI_RES.with(|u| {
        u.borrow_mut().btn_clr.insert(id, kind);
    });
}

#[inline]
pub fn r_ch(c: COLORREF) -> u8 {
    (c.0 & 0xFF) as u8
}
#[inline]
pub fn g_ch(c: COLORREF) -> u8 {
    ((c.0 >> 8) & 0xFF) as u8
}
#[inline]
pub fn b_ch(c: COLORREF) -> u8 {
    ((c.0 >> 16) & 0xFF) as u8
}
#[inline]
pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

pub fn c_ok() -> COLORREF {
    if cur_theme().dark { hex(0x4ADE80) } else { hex(0x16A34A) }
}
pub fn c_warn() -> COLORREF {
    if cur_theme().dark { hex(0xFBBF24) } else { hex(0xD97706) }
}
pub fn c_del() -> COLORREF {
    if cur_theme().dark { hex(0xF87171) } else { hex(0xDC2626) }
}
pub fn c_blue() -> COLORREF {
    if cur_theme().dark { hex(0x60A5FA) } else { hex(0x2563EB) }
}

/// 實色底上的文字：依 WCAG 相對亮度選黑或白
pub fn on_color(c: COLORREF) -> COLORREF {
    let lin = |v: u8| -> f64 {
        let x = v as f64 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let y = 0.2126 * lin(r_ch(c)) + 0.7152 * lin(g_ch(c)) + 0.0722 * lin(b_ch(c));
    if y > 0.30 { hex(0x111111) } else { hex(0xFFFFFF) }
}

/// 混色：pct% 的 a 加上 (100 - pct)% 的 b
pub fn mix(a: COLORREF, b: COLORREF, pct: i32) -> COLORREF {
    let p = pct.clamp(0, 100);
    let q = 100 - p;
    rgb(
        ((r_ch(a) as i32 * p + r_ch(b) as i32 * q) / 100) as u8,
        ((g_ch(a) as i32 * p + g_ch(b) as i32 * q) / 100) as u8,
        ((b_ch(a) as i32 * p + b_ch(b) as i32 * q) / 100) as u8,
    )
}

pub fn state_color(c: COLORREF, hot: bool, down: bool, disabled: bool) -> COLORREF {
    let t = cur_theme();
    if disabled {
        mix(c, t.card, 30)
    } else if down {
        mix(c, hex(0x000000), 72)
    } else if hot {
        mix(c, if t.dark { hex(0xFFFFFF) } else { hex(0x000000) }, 87)
    } else {
        c
    }
}

pub fn ink(c: COLORREF) -> COLORREF {
    let t = cur_theme();
    if t.dark { c } else { mix(c, t.text, 75) }
}

/// 依目前 DPI 縮放邏輯像素
pub fn s(v: i32) -> i32 {
    unsafe { MulDiv(v, get_dpi() as i32, 96) }
}

pub fn sr(r: RECT) -> RECT {
    RECT {
        left: s(r.left),
        top: s(r.top),
        right: s(r.right),
        bottom: s(r.bottom),
    }
}

pub fn argb(c: COLORREF) -> u32 {
    0xFF00_0000 | ((r_ch(c) as u32) << 16) | ((g_ch(c) as u32) << 8) | (b_ch(c) as u32)
}

pub unsafe fn fill(dc: HDC, r: RECT, c: COLORREF) {
    let br = CreateSolidBrush(c);
    FillRect(dc, &r, br);
    let _ = DeleteObject(br);
}

/// 反鋸齒圓角矩形（GDI+ Flat API，所有物件配對釋放）
pub unsafe fn round_rect(dc: HDC, r: RECT, rad: i32, fill_c: COLORREF, edge: COLORREF) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != Status(0) || g.is_null() {
        return;
    }
    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let x = r.left as f32 + 0.5;
    let y = r.top as f32 + 0.5;
    let w = ((r.right - r.left - 1).max(1)) as f32;
    let h = ((r.bottom - r.top - 1).max(1)) as f32;
    let d = ((rad * 2) as f32).min(w).min(h).max(1.0);

    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) == Status(0) && !path.is_null() {
        let _ = GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        let _ = GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        let _ = GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        let _ = GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        let _ = GdipClosePathFigure(path);

        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(fill_c), &mut br) == Status(0) && !br.is_null() {
            let _ = GdipFillPath(g, br as *mut GpBrush, path);
            let _ = GdipDeleteBrush(br as *mut GpBrush);
        }
        if edge != CLR_NONE {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(edge), 1.0, UnitPixel, &mut pen) == Status(0) && !pen.is_null() {
                let _ = GdipDrawPath(g, pen, path);
                let _ = GdipDeletePen(pen);
            }
        }
        let _ = GdipDeletePath(path);
    }
    let _ = GdipDeleteGraphics(g);
}

pub unsafe fn draw_text(dc: HDC, text: &str, mut r: RECT, font: HFONT, c: COLORREF, fmt: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    let of = SelectObject(dc, HGDIOBJ(font.0));
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, c);
    let mut w: Vec<u16> = text.encode_utf16().collect();
    if w.is_empty() {
        SelectObject(dc, of);
        return;
    }
    DrawTextW(
        dc,
        &mut w,
        &mut r,
        fmt | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
    SelectObject(dc, of);
}

/// ASCII 段落用等寬字型，非 ASCII 用介面字型（Consolas 缺中文字形）
pub unsafe fn text_mix(dc: HDC, text: &str, mut r: RECT, c: COLORREF) {
    if text.is_empty() {
        return;
    }
    let (mono, ui) = UI_RES.with(|u| {
        let u = u.borrow();
        (u.mono, u.font)
    });
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() && r.left < r.right {
        let is_ascii = chars[i].is_ascii();
        let mut j = i + 1;
        while j < chars.len() && chars[j].is_ascii() == is_ascii {
            j += 1;
        }
        let run: String = chars[i..j].iter().collect();
        let f = if is_ascii { mono } else { ui };
        let of = SelectObject(dc, HGDIOBJ(f.0));
        let w_run: Vec<u16> = run.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w_run, &mut sz);
        SelectObject(dc, of);
        draw_text(dc, &run, r, f, c, DT_LEFT);
        r.left += sz.cx;
        i = j;
    }
}

pub unsafe fn mix_width(dc: HDC, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let (mono, ui) = UI_RES.with(|u| {
        let u = u.borrow();
        (u.mono, u.font)
    });
    let chars: Vec<char> = text.chars().collect();
    let mut total = 0;
    let mut i = 0;
    while i < chars.len() {
        let is_ascii = chars[i].is_ascii();
        let mut j = i + 1;
        while j < chars.len() && chars[j].is_ascii() == is_ascii {
            j += 1;
        }
        let run: String = chars[i..j].iter().collect();
        let f = if is_ascii { mono } else { ui };
        SelectObject(dc, HGDIOBJ(f.0));
        let w_run: Vec<u16> = run.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w_run, &mut sz);
        total += sz.cx;
        i = j;
    }
    total
}

/// 雙緩衝繪圖：先畫至記憶體點陣圖，再一次 BitBlt 貼上，避免閃爍
pub unsafe fn buffered<F: FnOnce(HDC)>(dc: HDC, r: RECT, draw: F) {
    let w = (r.right - r.left).max(1);
    let h = (r.bottom - r.top).max(1);
    let m = CreateCompatibleDC(dc);
    let b = CreateCompatibleBitmap(dc, w, h);
    let ob = SelectObject(m, HGDIOBJ(b.0));
    let _ = SetViewportOrgEx(m, -r.left, -r.top, None);
    draw(m);
    let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, m, r.left, r.top, SRCCOPY);
    SelectObject(m, ob);
    let _ = DeleteObject(b);
    let _ = DeleteDC(m);
}

pub unsafe fn is_hot(h: HWND) -> bool {
    GetPropW(h, PCWSTR(PROP_HOT.as_ptr())).0 != 0
}

// ---- ListView / Header / TabCtrl 輔助封裝 ----

pub unsafe fn lv_get_header(h: HWND) -> HWND {
    HWND(SendMessageW(h, LVM_GETHEADER, WPARAM(0), LPARAM(0)).0)
}

pub unsafe fn lv_get_item_count(h: HWND) -> i32 {
    SendMessageW(h, LVM_GETITEMCOUNT, WPARAM(0), LPARAM(0)).0 as i32
}

pub unsafe fn lv_get_top_index(h: HWND) -> i32 {
    SendMessageW(h, LVM_GETTOPINDEX, WPARAM(0), LPARAM(0)).0 as i32
}

pub unsafe fn lv_get_item_rect(h: HWND, row: i32) -> Option<RECT> {
    let mut rc = RECT {
        left: LVIR_BOUNDS as i32,
        ..Default::default()
    };
    if SendMessageW(h, LVM_GETITEMRECT, WPARAM(row as usize), LPARAM(&mut rc as *mut _ as isize)).0
        != 0
    {
        Some(rc)
    } else {
        None
    }
}

pub unsafe fn lv_get_item_text(h: HWND, row: i32, col: i32) -> String {
    let mut buf = [0u16; 512];
    let mut it = LVITEMW {
        iSubItem: col,
        pszText: PWSTR(buf.as_mut_ptr()),
        cchTextMax: buf.len() as i32,
        ..Default::default()
    };
    let n = SendMessageW(
        h,
        LVM_GETITEMTEXTW,
        WPARAM(row as usize),
        LPARAM(&mut it as *mut _ as isize),
    )
    .0 as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

pub unsafe fn lv_set_item_text(h: HWND, row: i32, col: i32, text: &str) {
    let mut w = to_wide(text);
    let mut it = LVITEMW {
        iSubItem: col,
        pszText: PWSTR(w.as_mut_ptr()),
        ..Default::default()
    };
    SendMessageW(
        h,
        LVM_SETITEMTEXTW,
        WPARAM(row as usize),
        LPARAM(&mut it as *mut _ as isize),
    );
}

pub unsafe fn lv_insert_item(h: HWND, row: i32, text: &str) {
    let mut w = to_wide(text);
    let mut it = LVITEMW {
        mask: LVIF_TEXT,
        iItem: row,
        pszText: PWSTR(w.as_mut_ptr()),
        ..Default::default()
    };
    SendMessageW(h, LVM_INSERTITEMW, WPARAM(0), LPARAM(&mut it as *mut _ as isize));
}

pub unsafe fn lv_delete_all(h: HWND) {
    SendMessageW(h, LVM_DELETEALLITEMS, WPARAM(0), LPARAM(0));
}

pub unsafe fn lv_get_selected(h: HWND) -> Option<usize> {
    let idx = SendMessageW(h, LVM_GETNEXTITEM, WPARAM(usize::MAX), LPARAM(LVNI_SELECTED as isize)).0
        as isize;
    if idx >= 0 { Some(idx as usize) } else { None }
}

pub unsafe fn lv_set_selected(h: HWND, row: usize) {
    let mut it = LVITEMW {
        mask: LVIF_STATE,
        state: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
        stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
        ..Default::default()
    };
    SendMessageW(h, LVM_SETITEMSTATE, WPARAM(row), LPARAM(&mut it as *mut _ as isize));
}

pub unsafe fn lv_set_col_width(h: HWND, col: i32, cx: i32) {
    SendMessageW(h, LVM_SETCOLUMNWIDTH, WPARAM(col as usize), LPARAM(cx as isize));
}

pub unsafe fn lv_insert_col(h: HWND, col: i32, title: &str, cx: i32) {
    let mut w = to_wide(title);
    let mut c = LVCOLUMNW {
        mask: windows::Win32::UI::Controls::LVCF_TEXT | windows::Win32::UI::Controls::LVCF_WIDTH,
        cx,
        pszText: PWSTR(w.as_mut_ptr()),
        ..Default::default()
    };
    SendMessageW(h, LVM_INSERTCOLUMNW, WPARAM(col as usize), LPARAM(&mut c as *mut _ as isize));
}

pub unsafe fn hd_get_item_count(hd: HWND) -> i32 {
    SendMessageW(hd, HDM_GETITEMCOUNT, WPARAM(0), LPARAM(0)).0 as i32
}

pub unsafe fn hd_get_item_rect(hd: HWND, col: i32) -> RECT {
    let mut rc = RECT::default();
    SendMessageW(hd, HDM_GETITEMRECT, WPARAM(col as usize), LPARAM(&mut rc as *mut _ as isize));
    rc
}

/// 清單格線依主題自繪
pub unsafe fn draw_grid(h: HWND, dc: HDC) {
    let hd = lv_get_header(h);
    let mut cr = RECT::default();
    let mut hr = RECT::default();
    let _ = GetClientRect(h, &mut cr);
    let _ = GetWindowRect(hd, &mut hr);
    MapWindowPoints(HWND::default(), h, std::slice::from_raw_parts_mut(&mut hr as *mut RECT as *mut POINT, 2));

    let top = hr.bottom;
    let mut row_h = s(24);
    let mut y = top;
    if lv_get_item_count(h) > 0 {
        if let Some(ir) = lv_get_item_rect(h, lv_get_top_index(h)) {
            y = ir.top;
            row_h = (ir.bottom - ir.top).max(1);
        }
    }
    let t = cur_theme();
    let c = mix(t.border, t.card, 70);
    y += row_h;
    while y < cr.bottom {
        if y > top {
            fill(dc, RECT { left: 0, top: y - 1, right: cr.right, bottom: y }, c);
        }
        y += row_h;
    }
    for i in 0..hd_get_item_count(hd) {
        let mut r = hd_get_item_rect(hd, i);
        MapWindowPoints(hd, h, std::slice::from_raw_parts_mut(&mut r as *mut RECT as *mut POINT, 2));
        fill(dc, RECT { left: r.right - 1, top, right: r.right, bottom: cr.bottom }, c);
    }
}

pub struct Cell {
    pub fg: COLORREF,
    pub font: HFONT,
    pub mono: bool,
}

/// 清單共用自繪：整列由程式繪製，選取色不受系統佈景影響。cell 回傳 true 表示該欄已自行畫完
pub unsafe fn draw_list<F>(cd: &NMLVCUSTOMDRAW, mut cell: F) -> LRESULT
where
    F: FnMut(usize, i32, &str, RECT, HDC, COLORREF, &mut Cell) -> bool,
{
    let h = cd.nmcd.hdr.hwndFrom;
    let dc = cd.nmcd.hdc;
    if cd.nmcd.dwDrawStage == CDDS_PREPAINT {
        return LRESULT((CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize);
    }
    if cd.nmcd.dwDrawStage == CDDS_POSTPAINT {
        draw_grid(h, dc);
        return LRESULT(CDRF_DODEFAULT as isize);
    }
    if cd.nmcd.dwDrawStage != CDDS_ITEMPREPAINT {
        return LRESULT(CDRF_DODEFAULT as isize);
    }
    let row = cd.nmcd.dwItemSpec;
    let Some(rr) = lv_get_item_rect(h, row as i32) else {
        return LRESULT(CDRF_DODEFAULT as isize);
    };
    let sel = (SendMessageW(h, LVM_GETITEMSTATE, WPARAM(row), LPARAM(LVIS_SELECTED.0 as isize)).0
        as u32
        & LVIS_SELECTED.0)
        != 0;
    let t = cur_theme();
    let bk = if sel {
        mix(t.accent, t.card, if t.dark { 28 } else { 16 })
    } else {
        t.card
    };
    fill(dc, rr, bk);

    let hd = lv_get_header(h);
    let ui_font = UI_RES.with(|u| u.borrow().font);
    for col in 0..hd_get_item_count(hd) {
        let mut r = hd_get_item_rect(hd, col);
        MapWindowPoints(hd, h, std::slice::from_raw_parts_mut(&mut r as *mut RECT as *mut POINT, 2));
        r.top = rr.top;
        r.bottom = rr.bottom;
        let text = lv_get_item_text(h, row as i32, col);
        let mut k = Cell {
            fg: t.text,
            font: ui_font,
            mono: false,
        };
        if cell(row, col, &text, r, dc, bk, &mut k) {
            continue;
        }
        r.left += s(8);
        r.right -= s(6);
        if r.left >= r.right {
            continue;
        }
        if k.mono {
            text_mix(dc, &text, r, k.fg);
        } else {
            draw_text(dc, &text, r, k.font, k.fg, DT_LEFT | DT_END_ELLIPSIS);
        }
    }
    if sel {
        fill(dc, RECT { left: rr.left, top: rr.top, right: rr.left + s(3), bottom: rr.bottom }, t.accent);
    }
    LRESULT(CDRF_SKIPDEFAULT as isize)
}

/// 繪製訊號三角形（3 格）與文字
pub unsafe fn draw_sig(dc: HDC, rc: RECT, lv: i32, txt: &str) {
    let w = s(12);
    let sp = s(15);
    let clr = ink(match lv {
        1 => c_ok(),
        2 => c_warn(),
        _ => c_del(),
    });
    let on = 4 - lv;
    let mut x = rc.left + s(8);
    let yb = rc.top + (rc.bottom - rc.top + w) / 2;

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == Status(0) && !g.is_null() {
        let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        for i in 0..3 {
            let mut br: *mut GpSolidFill = null_mut();
            let c = if i < on { clr } else { cur_theme().border };
            if GdipCreateSolidFill(argb(c), &mut br) == Status(0) && !br.is_null() {
                let pts = [
                    Point { X: x, Y: yb },
                    Point { X: x + w, Y: yb },
                    Point { X: x + w / 2, Y: yb - w },
                ];
                let _ = GdipFillPolygonI(g, br as *mut GpBrush, pts.as_ptr(), 3, FillModeAlternate);
                let _ = GdipDeleteBrush(br as *mut GpBrush);
            }
            x += sp;
        }
        let _ = GdipDeleteGraphics(g);
    } else {
        x += sp * 3;
    }

    let mut tr = rc;
    tr.left = x + s(4);
    text_mix(dc, txt, tr, clr);
}

/// 自繪圓角按鈕
pub unsafe fn draw_btn(d: &DRAWITEMSTRUCT) {
    let r = d.rcItem;
    buffered(d.hDC, r, |dc| {
        let mut buf = [0u16; 64];
        let len = GetWindowTextW(d.hwndItem, &mut buf) as usize;
        let txt = String::from_utf16_lossy(&buf[..len]);
        let off = (d.itemState.0 & ODS_DISABLED.0) != 0;
        let down = (d.itemState.0 & ODS_SELECTED.0) != 0;
        let kind = UI_RES.with(|u| {
            u.borrow()
                .btn_clr
                .get(&(d.CtlID as i32))
                .copied()
                .unwrap_or(BtnKind::Primary)
        });
        let t = cur_theme();
        let base = match kind {
            BtnKind::Ok => c_ok(),
            BtnKind::Warn => c_warn(),
            BtnKind::Del => c_del(),
            BtnKind::Slate => t.slate,
            BtnKind::Primary => t.primary,
        };
        let bg = state_color(base, is_hot(d.hwndItem), down, off);
        fill(dc, r, t.card);
        round_rect(dc, r, s(8), bg, CLR_NONE);
        if (d.itemState.0 & ODS_FOCUS.0) != 0 && (d.itemState.0 & ODS_NOFOCUSRECT.0) == 0 {
            let inset = s(3);
            let inner = RECT {
                left: r.left + inset,
                top: r.top + inset,
                right: r.right - inset,
                bottom: r.bottom - inset,
            };
            round_rect(dc, inner, s(6), bg, on_color(base));
        }
        let bold = UI_RES.with(|u| u.borrow().bold);
        let fg = if off { mix(t.sub, bg, 70) } else { on_color(base) };
        draw_text(dc, &txt, r, bold, fg, DT_CENTER);
    });
}

pub unsafe fn edit_frame(dc: HDC, r: RECT, e: HWND) {
    let t = cur_theme();
    let off = !IsWindowEnabled(e).as_bool();
    let edge = if !off && (GetFocus() == e || is_hot(e)) {
        t.accent
    } else {
        t.border
    };
    round_rect(dc, r, s(8), if off { t.bg } else { t.card }, edge);
}

unsafe fn mk_font(px: i32, weight: u32, face: &str) -> HFONT {
    let f = to_wide(face);
    CreateFontW(
        -s(px),
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        0,
        0,
        CLEARTYPE_QUALITY.0 as u32,
        0,
        PCWSTR(f.as_ptr()),
    )
}

/// 依目前 DPI 建立全部介面字型（基準 14px，符合規範）
pub unsafe fn make_fonts() {
    let ui = "Microsoft JhengHei UI";
    let font = mk_font(14, FW_NORMAL.0, ui);
    let bold = mk_font(14, FW_BOLD.0, ui);
    let font_big = mk_font(16, FW_NORMAL.0, ui);
    let head = mk_font(16, FW_BOLD.0, ui);
    let title = mk_font(20, FW_BOLD.0, ui);
    let mono = mk_font(14, FW_NORMAL.0, "Consolas");
    let mono_b = mk_font(16, FW_BOLD.0, "Consolas");
    UI_RES.with(|u| {
        let mut u = u.borrow_mut();
        u.font = font;
        u.bold = bold;
        u.font_big = font_big;
        u.head = head;
        u.title = title;
        u.mono = mono;
        u.mono_b = mono_b;
    });
}

pub unsafe fn theme_title(h: HWND) {
    let t = cur_theme();
    let dark = BOOL(if t.dark { 1 } else { 0 });
    let bg = t.bg;
    let fg = t.text;
    let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &dark as *const _ as *const _, 4);
    let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(35), &bg as *const _ as *const _, 4);
    let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(36), &fg as *const _ as *const _, 4);
}

pub unsafe fn style_list(h: HWND) {
    let t = cur_theme();
    SendMessageW(
        h,
        LVM_SETEXTENDEDLISTVIEWSTYLE,
        WPARAM(0),
        LPARAM((LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize),
    );
    SendMessageW(h, LVM_SETBKCOLOR, WPARAM(0), LPARAM(t.card.0 as isize));
    SendMessageW(h, LVM_SETTEXTBKCOLOR, WPARAM(0), LPARAM(t.card.0 as isize));
    SendMessageW(h, LVM_SETTEXTCOLOR, WPARAM(0), LPARAM(t.text.0 as isize));
    let theme_name = to_wide(if t.dark { "DarkMode_Explorer" } else { "Explorer" });
    let _ = SetWindowTheme(h, PCWSTR(theme_name.as_ptr()), PCWSTR::null());
    let row_img = UI_RES.with(|u| u.borrow().row_img);
    SendMessageW(h, LVM_SETIMAGELIST, WPARAM(LVSIL_SMALL as usize), LPARAM(row_img.0));
    if GetPropW(h, PCWSTR(PROP_LIST_SUB.as_ptr())).0 == 0 {
        let _ = SetPropW(h, PCWSTR(PROP_LIST_SUB.as_ptr()), HANDLE(1));
        let _ = SetWindowSubclass(h, Some(list_proc), 1, 0);
    }
}

/// 載入內嵌於 RCDATA 2 的 logo.png（僅載入一次）
pub unsafe fn load_logo() -> *mut GpBitmap {
    UI_RES.with(|cell| {
        let mut u = cell.borrow_mut();
        if !u.logo_tried {
            u.logo_tried = true;
            let hmod = HINSTANCE::default();
            let hr = FindResourceW(hmod, PCWSTR(2 as *const u16), RT_RCDATA);
            if !hr.is_invalid() {
                if let Ok(hg) = LoadResource(hmod, hr) {
                    let ptr = LockResource(hg);
                    let sz = SizeofResource(hmod, hr);
                    if !ptr.is_null() && sz > 0 {
                        let slice = std::slice::from_raw_parts(ptr as *const u8, sz as usize);
                        if let Some(stream) = SHCreateMemStream(Some(slice)) {
                            let mut bmp: *mut GpBitmap = null_mut();
                            if GdipCreateBitmapFromStream(&stream, &mut bmp) == Status(0)
                                && !bmp.is_null()
                            {
                                u.logo_bmp = bmp;
                            }
                        }
                    }
                }
            }
        }
        u.logo_bmp
    })
}

pub unsafe fn draw_logo_at(dc: HDC, right: i32, bottom: i32) {
    let bmp = load_logo();
    if bmp.is_null() {
        return;
    }
    let mut bw = 0u32;
    let mut bh = 0u32;
    let _ = GdipGetImageWidth(bmp as *mut GpImage, &mut bw);
    let _ = GdipGetImageHeight(bmp as *mut GpImage, &mut bh);
    if bw == 0 || bh == 0 {
        return;
    }
    let w = s(bw as i32);
    let h = s(bh as i32);
    let r = RECT {
        left: right - w,
        top: bottom - h,
        right,
        bottom,
    };
    if cur_theme().dark {
        let pad = s(6);
        let plate = RECT {
            left: r.left - pad,
            top: r.top - pad,
            right: r.right + pad,
            bottom: r.bottom + pad,
        };
        round_rect(dc, plate, s(12), LOGO_PLATE, CLR_NONE);
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == Status(0) && !g.is_null() {
        let _ = GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        let _ = GdipDrawImageRectI(g, bmp as *mut GpImage, r.left, r.top, w, h);
        let _ = GdipDeleteGraphics(g);
    }
}

/// 動態產生系統匣雙燈圖示（底部左格下載綠、右格上傳藍；遮罩點陣圖完整零初始化）
pub unsafe fn make_tray_icon(ld: bool, lu: bool) -> HICON {
    let sz = GetSystemMetrics(SM_CXSMICON).max(16);
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sz,
            biHeight: -sz,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = null_mut();
    let sdc = GetDC(HWND::default());
    let dc = CreateCompatibleDC(sdc);
    let Ok(bm) = CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0) else {
        let _ = DeleteDC(dc);
        ReleaseDC(HWND::default(), sdc);
        return HICON::default();
    };
    let ob = SelectObject(dc, HGDIOBJ(bm.0));
    let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
    let base = LoadImageW(
        HINSTANCE(hmod.0),
        PCWSTR(1 as *const u16),
        IMAGE_ICON,
        sz,
        sz,
        IMAGE_FLAGS(0),
    )
    .ok()
    .map(|h| HICON(h.0));
    if let Some(ic) = base {
        let _ = DrawIconEx(dc, 0, 0, ic, sz, sz, 0, HBRUSH::default(), DI_NORMAL);
    }
    let _ = GdiFlush();

    if !bits.is_null() {
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (sz * sz) as usize);
        // 僅在來源圖示未帶 alpha 通道時才補齊不透明 alpha，避免破壞 32bpp 半透明邊緣與純黑像素
        let has_alpha = px.iter().any(|&p| (p >> 24) != 0);
        if !has_alpha {
            for p in px.iter_mut() {
                if (*p & 0x00FF_FFFF) != 0 {
                    *p |= 0xFF00_0000;
                }
            }
        }
        let h = sz / 3;
        for y in (sz - h)..sz {
            for x in 0..sz {
                px[(y * sz + x) as usize] = 0xFF20_2020;
            }
        }
        for y in (sz - h + 1)..(sz - 1) {
            for x in 1..(sz - 1) {
                if x == sz / 2 - 1 || x == sz / 2 {
                    continue;
                }
                let left = x < sz / 2;
                px[(y * sz + x) as usize] = if left {
                    if ld { 0xFF00_DC3C } else { 0xFF60_6060 }
                } else if lu {
                    0xFF3C_8CFF
                } else {
                    0xFF60_6060
                };
            }
        }
    }

    let stride = ((sz + 15) / 16) * 2;
    let mask_bits = vec![0u8; (stride * sz) as usize];
    let mk: HBITMAP = CreateBitmap(sz, sz, 1, 1, Some(mask_bits.as_ptr() as *const _));
    let ii = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mk,
        hbmColor: bm,
    };
    let ic = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(mk);
    SelectObject(dc, ob);
    let _ = DeleteObject(bm);
    let _ = DeleteDC(dc);
    ReleaseDC(HWND::default(), sdc);
    if let Some(b_ic) = base {
        let _ = DestroyIcon(b_ic);
    }
    ic
}

/// 釋放所有 GDI／GDI+ 資源（須在 GdiplusShutdown 前呼叫）
pub unsafe fn free_theme_resources() {
    UI_RES.with(|cell| {
        let u = &mut *cell.borrow_mut();
        if !u.logo_bmp.is_null() {
            let _ = GdipDisposeImage(u.logo_bmp as *mut GpImage);
            u.logo_bmp = null_mut();
        }
        if u.br_bg.0 != 0 {
            let _ = DeleteObject(u.br_bg);
            u.br_bg = HBRUSH::default();
        }
        if u.br_card.0 != 0 {
            let _ = DeleteObject(u.br_card);
            u.br_card = HBRUSH::default();
        }
        if u.row_img.0 != 0 {
            let _ = ImageList_Destroy(u.row_img);
            u.row_img = HIMAGELIST::default();
        }
        for fp in [
            &mut u.font,
            &mut u.bold,
            &mut u.font_big,
            &mut u.head,
            &mut u.title,
            &mut u.mono,
            &mut u.mono_b,
        ] {
            if fp.0 != 0 {
                let _ = DeleteObject(*fp);
                *fp = HFONT::default();
            }
        }
    });
}

unsafe fn invalidate_around(h: HWND) {
    let p = GetParent(h);
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    MapWindowPoints(HWND::default(), p, std::slice::from_raw_parts_mut(&mut r as *mut RECT as *mut POINT, 2));
    let pad = s(12);
    r.left -= pad;
    r.top -= pad;
    r.right += pad;
    r.bottom += pad;
    InvalidateRect(p, Some(&r), false);
}

/// 子控制項自繪子類別：kind 1=按鈕、2=核取方塊、3=下拉選單、4=輸入框
pub unsafe extern "system" fn ctl_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    kind: usize,
    _ref_data: usize,
) -> LRESULT {
    if m == WM_MOUSEMOVE && !is_hot(h) {
        let _ = SetPropW(h, PCWSTR(PROP_HOT.as_ptr()), HANDLE(1));
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: h,
            dwHoverTime: 0,
        };
        let _ = TrackMouseEvent(&mut tme);
        if kind == 4 {
            invalidate_around(h);
        } else {
            InvalidateRect(h, None, false);
        }
    }
    if m == WM_MOUSELEAVE {
        let _ = RemovePropW(h, PCWSTR(PROP_HOT.as_ptr()));
        if kind == 4 {
            invalidate_around(h);
        } else {
            InvalidateRect(h, None, false);
        }
    }
    if m == WM_NCDESTROY {
        let _ = RemovePropW(h, PCWSTR(PROP_HOT.as_ptr()));
        let _ = RemoveWindowSubclass(h, Some(ctl_proc), kind);
    }
    if kind == 1 {
        return DefSubclassProc(h, m, w, l);
    }
    if kind == 4 {
        let r = DefSubclassProc(h, m, w, l);
        if matches!(m, WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE) {
            invalidate_around(h);
        }
        return r;
    }
    if m == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if m == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let pdc = BeginPaint(h, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        buffered(pdc, r, |dc| {
            let t = cur_theme();
            let off = !IsWindowEnabled(h).as_bool();
            let hot = is_hot(h);
            let focus = GetFocus() == h;
            fill(dc, r, if GetDlgCtrlID(h) == ID_THEME { t.bg } else { t.card });
            let fg = if off { mix(t.sub, t.card, 50) } else { t.text };
            let (font, bold) = UI_RES.with(|u| {
                let u = u.borrow();
                (u.font, u.bold)
            });
            if kind == 2 {
                let on = SendMessageW(h, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as u32 == BST_CHECKED.0;
                let down = (SendMessageW(h, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32 & BST_PUSHED) != 0;
                let k = s(18);
                let top = (r.bottom - k) / 2;
                let bx = RECT { left: 0, top, right: k, bottom: top + k };
                let face = if on {
                    state_color(t.accent, hot, down, off)
                } else if off {
                    t.bg
                } else if down {
                    mix(t.accent, t.card, 28)
                } else if hot {
                    mix(t.accent, t.card, 12)
                } else {
                    t.card
                };
                let edge = if on {
                    face
                } else if (hot || focus) && !off {
                    t.accent
                } else {
                    mix(t.sub, t.card, 55)
                };
                round_rect(dc, bx, s(4), face, edge);
                if on {
                    draw_text(dc, "✓", bx, bold, on_color(t.accent), DT_CENTER);
                }
                let mut buf = [0u16; 128];
                let len = GetWindowTextW(h, &mut buf) as usize;
                let txt = String::from_utf16_lossy(&buf[..len]);
                let mut tr = r;
                tr.left = k + s(8);
                draw_text(dc, &txt, tr, font, fg, DT_LEFT);
            } else {
                let open = SendMessageW(h, CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 != 0;
                let face = if off {
                    t.bg
                } else if open {
                    mix(t.accent, t.card, 20)
                } else if hot {
                    mix(t.accent, t.card, 8)
                } else {
                    t.card
                };
                let edge = if (hot || open || focus) && !off {
                    t.accent
                } else {
                    t.border
                };
                round_rect(dc, r, s(8), face, edge);
                let mut buf = [0u16; 256];
                let idx = SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as isize;
                let txt = if idx >= 0
                    && SendMessageW(h, CB_GETLBTEXTLEN, WPARAM(idx as usize), LPARAM(0)).0 < 256
                {
                    SendMessageW(h, CB_GETLBTEXT, WPARAM(idx as usize), LPARAM(buf.as_mut_ptr() as isize));
                    from_wide_slice(&buf)
                } else {
                    String::new()
                };
                let mut tr = r;
                tr.left += s(10);
                tr.right -= s(24);
                draw_text(dc, &txt, tr, font, fg, DT_LEFT | DT_END_ELLIPSIS);
                let mut ar = r;
                ar.left = r.right - s(26);
                draw_text(dc, "▾", ar, bold, if off { fg } else { t.sub }, DT_CENTER);
            }
        });
        EndPaint(h, &ps);
        return LRESULT(0);
    }
    let res = DefSubclassProc(h, m, w, l);
    if matches!(
        m,
        BM_SETCHECK
            | BM_SETSTATE
            | CB_SETCURSEL
            | CB_RESETCONTENT
            | CB_ADDSTRING
            | CB_SHOWDROPDOWN
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENABLE
            | WM_CAPTURECHANGED
            | WM_UPDATEUISTATE
            | WM_SETTEXT
            | WM_MOUSEWHEEL
    ) {
        InvalidateRect(h, None, false);
    }
    res
}

/// 清單標題列自繪子類別（含懸停、按下與排序箭頭）
pub unsafe extern "system" fn list_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _ref_data: usize,
) -> LRESULT {
    if m == WM_NCDESTROY {
        let _ = RemovePropW(h, PCWSTR(PROP_LIST_SUB.as_ptr()));
        let _ = RemoveWindowSubclass(h, Some(list_proc), id);
    }
    if m == WM_NOTIFY {
        let nh = &*(l.0 as *const NMHDR);
        if nh.code == NM_CUSTOMDRAW && nh.hwndFrom == lv_get_header(h) {
            let cd = &*(l.0 as *const NMCUSTOMDRAW);
            let hd = cd.hdr.hwndFrom;
            let t = cur_theme();
            let face = mix(t.border, t.card, 30);
            if cd.dwDrawStage == CDDS_PREPAINT {
                fill(cd.hdc, cd.rc, face);
                return LRESULT((CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize);
            }
            if cd.dwDrawStage == CDDS_ITEMPREPAINT {
                let i = cd.dwItemSpec as i32;
                let r = cd.rc;
                let mut ht = HDHITTESTINFO::default();
                let _ = GetCursorPos(&mut ht.pt);
                MapWindowPoints(HWND::default(), hd, std::slice::from_mut(&mut ht.pt));
                let hit = SendMessageW(hd, HDM_HITTEST, WPARAM(0), LPARAM(&mut ht as *mut _ as isize)).0 as i32;
                let hot = hit == i && (ht.flags.0 & HHT_ONHEADER.0) != 0;
                let down = (cd.uItemState.0 & CDIS_SELECTED.0) != 0;
                let bg = if down {
                    mix(t.accent, face, 30)
                } else if hot {
                    mix(t.accent, face, 14)
                } else {
                    face
                };
                fill(cd.hdc, r, bg);
                fill(
                    cd.hdc,
                    RECT { left: r.right - 1, top: r.top + s(5), right: r.right, bottom: r.bottom - s(5) },
                    t.border,
                );
                let mut buf = [0u16; 96];
                let mut hi = HDITEMW {
                    mask: HDI_TEXT | HDI_FORMAT,
                    pszText: PWSTR(buf.as_mut_ptr()),
                    cchTextMax: buf.len() as i32,
                    ..Default::default()
                };
                SendMessageW(hd, HDM_GETITEMW, WPARAM(i as usize), LPARAM(&mut hi as *mut _ as isize));
                let title = from_wide_slice(&buf);
                let mut tr = r;
                tr.left += s(8);
                tr.right -= s(6);
                let (font, bold) = UI_RES.with(|u| {
                    let u = u.borrow();
                    (u.font, u.bold)
                });
                if (hi.fmt.0 & (HDF_SORTUP.0 | HDF_SORTDOWN.0)) != 0 {
                    let arrow = if (hi.fmt.0 & HDF_SORTUP.0) != 0 { "▲" } else { "▼" };
                    draw_text(cd.hdc, arrow, tr, font, t.accent, DT_RIGHT);
                    tr.right -= s(18);
                }
                draw_text(cd.hdc, &title, tr, bold, t.sub, DT_LEFT | DT_END_ELLIPSIS);
                return LRESULT(CDRF_SKIPDEFAULT as isize);
            }
            if cd.dwDrawStage == CDDS_POSTPAINT {
                let n = hd_get_item_count(hd);
                let last_right = if n > 0 { hd_get_item_rect(hd, n - 1).right } else { 0 };
                let mut cr = RECT::default();
                let _ = GetClientRect(hd, &mut cr);
                cr.left = last_right;
                if cr.left < cr.right {
                    fill(cd.hdc, cr, face);
                }
            }
            return LRESULT(CDRF_DODEFAULT as isize);
        }
    }
    DefSubclassProc(h, m, w, l)
}

/// 頁籤列自繪子類別（以個別視窗屬性儲存 hot/down，無共享 static 狀態）
pub unsafe extern "system" fn tab_proc(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _ref_data: usize,
) -> LRESULT {
    let cur_hot = GetPropW(h, PCWSTR(PROP_TAB_HOT.as_ptr())).0 as isize - 1;
    let cur_down = GetPropW(h, PCWSTR(PROP_TAB_DOWN.as_ptr())).0 != 0;

    if m == WM_NCDESTROY {
        let _ = RemovePropW(h, PCWSTR(PROP_TAB_HOT.as_ptr()));
        let _ = RemovePropW(h, PCWSTR(PROP_TAB_DOWN.as_ptr()));
        let _ = RemoveWindowSubclass(h, Some(tab_proc), id);
    }
    if matches!(m, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE) {
        let mut i: isize = -1;
        if m != WM_MOUSELEAVE {
            let mut ht = TCHITTESTINFO {
                pt: POINT {
                    x: (l.0 & 0xFFFF) as i16 as i32,
                    y: ((l.0 >> 16) & 0xFFFF) as i16 as i32,
                },
                flags: Default::default(),
            };
            i = SendMessageW(h, TCM_HITTEST, WPARAM(0), LPARAM(&mut ht as *mut _ as isize)).0;
        }
        if m == WM_MOUSEMOVE {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
        }
        let d = m == WM_LBUTTONDOWN
            || (cur_down && m == WM_MOUSEMOVE && (w.0 as u32 & MK_LBUTTON.0) != 0);
        if i != cur_hot || d != cur_down {
            let _ = SetPropW(h, PCWSTR(PROP_TAB_HOT.as_ptr()), HANDLE(i + 1));
            let _ = SetPropW(h, PCWSTR(PROP_TAB_DOWN.as_ptr()), HANDLE(if d { 1 } else { 0 }));
            InvalidateRect(h, None, false);
        }
    }
    if m == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if m == WM_PAINT {
        let mut ps = PAINTSTRUCT::default();
        let pdc = BeginPaint(h, &mut ps);
        let mut cr = RECT::default();
        let _ = GetClientRect(h, &mut cr);
        let hot_i = GetPropW(h, PCWSTR(PROP_TAB_HOT.as_ptr())).0 as isize - 1;
        let down_b = GetPropW(h, PCWSTR(PROP_TAB_DOWN.as_ptr())).0 != 0;
        buffered(pdc, cr, |dc| {
            let t = cur_theme();
            fill(dc, cr, t.bg);
            let sel = SendMessageW(h, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            let n = SendMessageW(h, TCM_GETITEMCOUNT, WPARAM(0), LPARAM(0)).0;
            let bold = UI_RES.with(|u| u.borrow().bold);
            for i in 0..n {
                let mut r = RECT::default();
                SendMessageW(h, TCM_GETITEMRECT, WPARAM(i as usize), LPARAM(&mut r as *mut _ as isize));
                let is_sel = i == sel;
                let is_ho = i == hot_i;
                let c = t.tab[(i as usize) % 6];
                let bg = if is_sel {
                    state_color(c, is_ho, is_ho && down_b, false)
                } else {
                    let p = if is_ho {
                        if down_b { 36 } else { 24 }
                    } else {
                        11
                    } + if t.dark { 7 } else { 0 };
                    mix(c, t.card, p)
                };
                let tr = RECT {
                    left: r.left,
                    top: 0,
                    right: r.right - s(2),
                    bottom: s(32),
                };
                round_rect(dc, tr, s(8), bg, CLR_NONE);
                let mut buf = [0u16; 64];
                let mut ti = TCITEMW {
                    mask: TCIF_TEXT,
                    pszText: PWSTR(buf.as_mut_ptr()),
                    cchTextMax: buf.len() as i32,
                    ..Default::default()
                };
                SendMessageW(h, TCM_GETITEMW, WPARAM(i as usize), LPARAM(&mut ti as *mut _ as isize));
                let txt = from_wide_slice(&buf);
                let fg = if is_sel { on_color(c) } else { mix(c, t.text, 70) };
                draw_text(dc, &txt, tr, bold, fg, DT_CENTER);
            }
        });
        EndPaint(h, &ps);
        return LRESULT(0);
    }
    let res = DefSubclassProc(h, m, w, l);
    if matches!(m, TCM_SETCURSEL | WM_KEYDOWN) {
        InvalidateRect(h, None, false);
    }
    res
}
