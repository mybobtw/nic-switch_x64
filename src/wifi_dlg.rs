// Wi-Fi 掃描與背景非同步連線對話框（支援 WM_DPICHANGED、WM_QUIT 轉發、密碼清零與 mpsc 安全通道）

use std::cell::RefCell;
use std::ptr::write_volatile;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Once};
use std::thread;
use std::time::Duration;

use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PtInRect, RedrawWindow, SetBkColor, SetTextColor,
    UpdateWindow, HDC, HFONT, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_LEFT};
use windows::Win32::UI::Controls::{
    BST_CHECKED, EM_SETPASSWORDCHAR, LVS_REPORT, LVS_SHAREIMAGELISTS, LVS_SHOWSELALWAYS,
    LVS_SINGLESEL, NMHDR, NMLVCUSTOMDRAW, NM_CUSTOMDRAW, NM_DBLCLK, ODT_BUTTON, WC_LISTVIEWW,
};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
use windows::Win32::UI::Shell::SetWindowSubclass;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetDlgCtrlID,
    GetDlgItem, GetMessageW, GetWindowLongW, GetWindowRect, GetWindowTextW, IsDialogMessageW,
    IsWindow, KillTimer, LoadCursorW, LoadIconW, MoveWindow, PostMessageW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BS_AUTOCHECKBOX, BS_OWNERDRAW,
    ES_AUTOHSCROLL, ES_PASSWORD, GWL_STYLE, IDC_ARROW, MSG, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_NOTIFY, WM_PAINT, WM_SETFONT, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::common::{to_wide, Nic, WNet, ZeroingString};
use crate::net::{
    sec_text_of, sig_level_of, sig_text_of, wlan_close, wlan_connect_net, wlan_disconnect,
    wlan_networks, wlan_open_for, wlan_rescan,
};
use crate::theme::{
    buffered, c_blue, c_del, c_ok, c_warn, ctl_proc, cur_theme, draw_btn, draw_list, edit_frame,
    fill, get_dpi, ink, lv_delete_all, lv_get_selected, lv_insert_col, lv_insert_item,
    lv_set_col_width, lv_set_item_text, lv_set_selected, round_rect, s, set_btn_kind, set_dpi, sr,
    style_list, theme_title, BtnKind, UI_RES,
};

const WD_LIST: i32 = 2001;
const WD_PWD: i32 = 2002;
const WD_SHOW: i32 = 2003;
const WD_CONNECT: i32 = 2004;
const WD_DISC: i32 = 2005;
const WD_SCAN: i32 = 2006;
const WD_CLOSE: i32 = 2007;
const WD_STATUS: i32 = 2008;
const WD_CUR: i32 = 2009;
const WD_LBL_PWD: i32 = 2010;
const WD_TM: usize = 77;
const WM_APP_WIFI_DONE: u32 = WM_APP + 20;

const WD_LISTR: RECT = RECT { left: 24, top: 52, right: 636, bottom: 282 };
const WD_PWDR: RECT = RECT { left: 196, top: 294, right: 426, bottom: 326 };

struct WifiOpResult {
    clear_pwd: bool,
    msg: String,
}

struct WifiDlg {
    hw: HWND,
    list: HWND,
    guid: String,
    g: GUID,
    h: HANDLE,
    nets: Vec<WNet>,
    done: bool,
    busy: bool,
    cancel: Arc<AtomicBool>,
    res_tx: mpsc::Sender<WifiOpResult>,
    res_rx: mpsc::Receiver<WifiOpResult>,
    on_changed: Option<Box<dyn FnMut()>>,
}

thread_local! {
    static WD_STATE: RefCell<Option<WifiDlg>> = const { RefCell::new(None) };
}

unsafe fn wd_ctl(hw: HWND, id: i32) -> HWND {
    GetDlgItem(hw, id)
}

unsafe fn wd_status(hw: HWND, t: &str) {
    let w = to_wide(t);
    let ctrl = wd_ctl(hw, WD_STATUS);
    let _ = SetWindowTextW(ctrl, PCWSTR(w.as_ptr()));
    UpdateWindow(ctrl);
}

unsafe fn wd_set_busy(hw: HWND, busy: bool) {
    WD_STATE.with(|s| {
        if let Some(d) = s.borrow_mut().as_mut() {
            d.busy = busy;
        }
    });
    for id in [WD_CONNECT, WD_DISC, WD_SCAN, WD_PWD, WD_SHOW] {
        let _ = EnableWindow(wd_ctl(hw, id), !busy);
    }
}

unsafe fn wd_fill(keep: &str) {
    WD_STATE.with(|cell| {
        let Some(d) = cell.borrow().as_ref().map(|d| (d.hw, d.list, d.nets.clone())) else {
            return;
        };
        let (hw, list, nets) = d;
        lv_delete_all(list);
        let mut cur = "目前未連線".to_string();
        for (i, w) in nets.iter().enumerate() {
            lv_insert_item(list, i as i32, &w.ssid);
            let sg = sig_text_of(w.pct);
            let sc = sec_text_of(w);
            let st = if w.connected {
                "已連線"
            } else if w.saved {
                "已儲存"
            } else {
                "未儲存"
            };
            lv_set_item_text(list, i as i32, 1, &sg);
            lv_set_item_text(list, i as i32, 2, sc);
            lv_set_item_text(list, i as i32, 3, st);
            if w.connected {
                cur = format!("目前連線：{}（{sg}）", w.ssid);
            }
            if w.ssid == keep {
                lv_set_selected(list, i);
            }
        }
        let cur_w = to_wide(&cur);
        let _ = SetWindowTextW(wd_ctl(hw, WD_CUR), PCWSTR(cur_w.as_ptr()));
    });
}

unsafe fn wd_refresh() {
    let info = WD_STATE.with(|cell| {
        let mut b = cell.borrow_mut();
        let d = b.as_mut()?;
        let keep = lv_get_selected(d.list)
            .and_then(|i| d.nets.get(i))
            .map(|n| n.ssid.clone())
            .unwrap_or_default();
        d.nets = wlan_networks(d.h, &d.g);
        Some(keep)
    });
    if let Some(keep) = info {
        wd_fill(&keep);
    }
}

unsafe fn wd_connect(hw: HWND) {
    let prep = WD_STATE.with(|cell| {
        let b = cell.borrow();
        let d = b.as_ref()?;
        if d.busy {
            return None;
        }
        let sel = lv_get_selected(d.list);
        let net = sel.and_then(|i| d.nets.get(i).cloned());
        Some((net, d.guid.clone(), d.cancel.clone(), d.res_tx.clone()))
    });
    let Some((net_opt, guid, cancel, tx)) = prep else {
        return;
    };
    let Some(n) = net_opt else {
        wd_status(hw, "請先選取一個網路");
        return;
    };
    if n.connected {
        wd_status(hw, &format!("已連線到 {}", n.ssid));
        return;
    }

    let mut pw_buf = [0u16; 130];
    let len = GetWindowTextW(wd_ctl(hw, WD_PWD), &mut pw_buf) as usize;
    let pwd = ZeroingString(String::from_utf16_lossy(&pw_buf[..len]));
    for u in pw_buf.iter_mut() {
        write_volatile(u, 0);
    }

    wd_set_busy(hw, true);
    wd_status(hw, "連線中…（最多 15 秒）");
    let hw_raw = hw.0;

    thread::spawn(move || {
        let pwd = pwd; // Drop 時自動清零
        let res = if let Some((wh, wg)) = wlan_open_for(&guid) {
            let (ok, msg) = wlan_connect_net(wh, &wg, &n, &pwd.0, Some(&cancel));
            wlan_close(wh);
            WifiOpResult { clear_pwd: ok, msg }
        } else {
            WifiOpResult {
                clear_pwd: false,
                msg: "無法開啟 WLAN 服務".to_string(),
            }
        };
        if !cancel.load(Ordering::Relaxed) && tx.send(res).is_ok() {
            let _ = PostMessageW(HWND(hw_raw), WM_APP_WIFI_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

unsafe fn wd_disconnect(hw: HWND) {
    let prep = WD_STATE.with(|cell| {
        let b = cell.borrow();
        let d = b.as_ref()?;
        if d.busy {
            return None;
        }
        Some((d.guid.clone(), d.cancel.clone(), d.res_tx.clone()))
    });
    let Some((guid, cancel, tx)) = prep else {
        return;
    };

    wd_set_busy(hw, true);
    wd_status(hw, "中斷連線中…");
    let hw_raw = hw.0;

    thread::spawn(move || {
        let res = if let Some((wh, wg)) = wlan_open_for(&guid) {
            let _ = wlan_disconnect(wh, &wg);
            for _ in 0..8 {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            wlan_close(wh);
            WifiOpResult {
                clear_pwd: false,
                msg: "已要求中斷連線".to_string(),
            }
        } else {
            WifiOpResult {
                clear_pwd: false,
                msg: "無法開啟 WLAN 服務".to_string(),
            }
        };
        if !cancel.load(Ordering::Relaxed) && tx.send(res).is_ok() {
            let _ = PostMessageW(HWND(hw_raw), WM_APP_WIFI_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

unsafe fn wd_layout(hw: HWND) {
    let (font, bold) = UI_RES.with(|u| {
        let u = u.borrow();
        (u.font, u.bold)
    });
    let place = |id: i32, x: i32, y: i32, w: i32, h: i32, f: HFONT| {
        let c = wd_ctl(hw, id);
        if c.0 != 0 {
            SendMessageW(c, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
            let _ = MoveWindow(c, s(x), s(y), s(w), s(h), true);
        }
    };
    place(WD_CUR, 24, 20, 612, 26, bold);
    place(
        WD_LIST,
        WD_LISTR.left + 4,
        WD_LISTR.top + 4,
        WD_LISTR.right - WD_LISTR.left - 8,
        WD_LISTR.bottom - WD_LISTR.top - 8,
        font,
    );
    let list = wd_ctl(hw, WD_LIST);
    let cw = [250, 110, 130, 100];
    for (i, w) in cw.iter().enumerate() {
        lv_set_col_width(list, i as i32, s(*w));
    }
    place(WD_LBL_PWD, 24, 298, 170, 24, font);
    place(
        WD_PWD,
        WD_PWDR.left + 10,
        WD_PWDR.top + 7,
        WD_PWDR.right - WD_PWDR.left - 20,
        19,
        font,
    );
    place(WD_SHOW, 440, 297, 150, 26, font);
    place(WD_CONNECT, 24, 340, 110, 34, font);
    place(WD_DISC, 144, 340, 110, 34, font);
    place(WD_SCAN, 264, 340, 110, 34, font);
    place(WD_CLOSE, 526, 340, 110, 34, font);
    place(WD_STATUS, 16, 400, 628, 24, font);
}

unsafe fn wd_paint(hw: HWND, dc: HDC, rc: RECT) {
    let t = cur_theme();
    fill(dc, rc, t.bg);
    round_rect(
        dc,
        sr(RECT { left: 12, top: 12, right: 648, bottom: 392 }),
        s(10),
        t.card,
        t.border,
    );
    round_rect(dc, sr(WD_LISTR), s(8), t.card, t.border);
    edit_frame(dc, sr(WD_PWDR), wd_ctl(hw, WD_PWD));
}

unsafe extern "system" fn wifi_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            let (font, bold) = UI_RES.with(|u| {
                let u = u.borrow();
                (u.font, u.bold)
            });
            let mk = |cls: &str, txt: &str, st: u32, x: i32, y: i32, cw: i32, ch: i32, id: i32, f: HFONT| -> HWND {
                let cls_w = to_wide(cls);
                let txt_w = to_wide(txt);
                let k = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(cls_w.as_ptr()),
                    PCWSTR(txt_w.as_ptr()),
                    WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | st),
                    s(x),
                    s(y),
                    s(cw),
                    s(ch),
                    h,
                    windows::Win32::UI::WindowsAndMessaging::HMENU(id as isize),
                    HINSTANCE::default(),
                    None,
                );
                SendMessageW(k, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
                k
            };
            let btn = |txt: &str, x: i32, id: i32, kind: BtnKind| {
                set_btn_kind(id, kind);
                let b = mk("BUTTON", txt, BS_OWNERDRAW as u32 | WS_TABSTOP.0, x, 340, 110, 34, id, font);
                let _ = SetWindowSubclass(b, Some(ctl_proc), 1, 0);
            };

            mk("STATIC", "", SS_LEFT.0 | SS_CENTERIMAGE.0, 24, 20, 612, 26, WD_CUR, bold);
            let lv_cls = String::from_utf16_lossy(WC_LISTVIEWW.as_wide());
            let list = mk(
                &lv_cls,
                "",
                LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | WS_TABSTOP.0,
                WD_LISTR.left + 4,
                WD_LISTR.top + 4,
                WD_LISTR.right - WD_LISTR.left - 8,
                WD_LISTR.bottom - WD_LISTR.top - 8,
                WD_LIST,
                font,
            );
            style_list(list);
            let cols = [
                ("網路名稱 (SSID)", 250),
                ("訊號", 110),
                ("安全性", 130),
                ("狀態", 100),
            ];
            for (i, (title, cw)) in cols.iter().enumerate() {
                lv_insert_col(list, i as i32, title, s(*cw));
            }
            mk("STATIC", "密碼（新網路才需要）：", SS_LEFT.0 | SS_CENTERIMAGE.0, 24, 298, 170, 24, WD_LBL_PWD, font);
            let pw = mk(
                "EDIT",
                "",
                ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32 | WS_TABSTOP.0,
                WD_PWDR.left + 10,
                WD_PWDR.top + 7,
                WD_PWDR.right - WD_PWDR.left - 20,
                19,
                WD_PWD,
                font,
            );
            let _ = SetWindowSubclass(pw, Some(ctl_proc), 4, 0);
            let chk = mk("BUTTON", "顯示密碼", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 440, 297, 150, 26, WD_SHOW, font);
            let _ = SetWindowSubclass(chk, Some(ctl_proc), 2, 0);
            btn("連線", 24, WD_CONNECT, BtnKind::Ok);
            btn("中斷連線", 144, WD_DISC, BtnKind::Del);
            btn("重新掃描", 264, WD_SCAN, BtnKind::Primary);
            btn("關閉", 526, WD_CLOSE, BtnKind::Slate);
            mk("STATIC", "雙擊網路或按「連線」。", SS_LEFT.0 | SS_CENTERIMAGE.0, 16, 400, 628, 24, WD_STATUS, font);

            WD_STATE.with(|cell| {
                if let Some(d) = cell.borrow_mut().as_mut() {
                    d.hw = h;
                    d.list = list;
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let pdc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            buffered(pdc, rc, |dc| wd_paint(h, dc, rc));
            EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((w.0 >> 16) & 0xFFFF) as u32;
            set_dpi(new_dpi);
            wd_layout(h);
            let suggested = &*(l.0 as *const RECT);
            let mut r = RECT { left: 0, top: 0, right: s(660), bottom: s(432) };
            let st = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
            let _ = AdjustWindowRectExForDpi(&mut r, st, false, WINDOW_EX_STYLE(0), new_dpi);
            let _ = SetWindowPos(
                h,
                HWND::default(),
                suggested.left,
                suggested.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            RedrawWindow(h, None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let r = sr(WD_PWDR);
            let pt = POINT {
                x: (l.0 & 0xFFFF) as i16 as i32,
                y: ((l.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let pw = wd_ctl(h, WD_PWD);
            if PtInRect(&r, pt).as_bool() && IsWindowEnabled(pw).as_bool() {
                SetFocus(pw);
            }
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let d = &*(l.0 as *const windows::Win32::UI::Controls::DRAWITEMSTRUCT);
            if d.CtlType == ODT_BUTTON {
                draw_btn(d);
                return LRESULT(1);
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_CTLCOLORSTATIC => {
            let dc = HDC(w.0 as isize);
            let id = GetDlgCtrlID(HWND(l.0));
            let t = cur_theme();
            let is_status = id == WD_STATUS;
            SetTextColor(dc, if is_status { ink(t.accent) } else if id == WD_CUR { t.text } else { t.sub });
            SetBkColor(dc, if is_status { t.bg } else { t.card });
            let br = UI_RES.with(|u| if is_status { u.borrow().br_bg } else { u.borrow().br_card });
            LRESULT(br.0)
        }
        WM_CTLCOLOREDIT => {
            let t = cur_theme();
            SetTextColor(HDC(w.0 as isize), t.text);
            SetBkColor(HDC(w.0 as isize), t.card);
            LRESULT(UI_RES.with(|u| u.borrow().br_card.0))
        }
        WM_CTLCOLORBTN => LRESULT(UI_RES.with(|u| u.borrow().br_card.0)),
        WM_APP_WIFI_DONE => {
            let results: Vec<WifiOpResult> = WD_STATE.with(|cell| {
                let mut out = Vec::new();
                if let Some(d) = cell.borrow().as_ref() {
                    while let Ok(r) = d.res_rx.try_recv() {
                        out.push(r);
                    }
                }
                out
            });
            for res in results {
                wd_set_busy(h, false);
                if res.clear_pwd {
                    let empty = to_wide("");
                    let _ = SetWindowTextW(wd_ctl(h, WD_PWD), PCWSTR(empty.as_ptr()));
                }
                wd_refresh();
                wd_status(h, &res.msg);
                let mut cb = WD_STATE.with(|cell| {
                    cell.borrow_mut().as_mut().and_then(|d| d.on_changed.take())
                });
                if let Some(f) = cb.as_mut() {
                    f();
                }
                if let Some(f) = cb {
                    WD_STATE.with(|cell| {
                        if let Some(d) = cell.borrow_mut().as_mut() {
                            d.on_changed = Some(f);
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_NOTIFY => {
            let nh = &*(l.0 as *const NMHDR);
            if nh.idFrom == WD_LIST as usize && nh.code == NM_DBLCLK {
                wd_connect(h);
                return LRESULT(0);
            }
            if nh.idFrom == WD_LIST as usize && nh.code == NM_CUSTOMDRAW {
                let cd = &*(l.0 as *const NMLVCUSTOMDRAW);
                return draw_list(cd, |row, col, _, _, _, _, k| {
                    WD_STATE.with(|cell| {
                        let b = cell.borrow();
                        let Some(d) = b.as_ref() else { return };
                        let Some(n) = d.nets.get(row) else { return };
                        if col == 1 {
                            let lv = sig_level_of(n.pct);
                            k.fg = ink(match lv {
                                1 => c_ok(),
                                2 => c_warn(),
                                _ => c_del(),
                            });
                            k.mono = true;
                        }
                        if col == 3 {
                            k.fg = ink(if n.connected {
                                c_ok()
                            } else if n.saved {
                                c_blue()
                            } else {
                                c_warn()
                            });
                        }
                    });
                    false
                });
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match (w.0 & 0xFFFF) as i32 {
                WD_CONNECT => wd_connect(h),
                WD_DISC => wd_disconnect(h),
                WD_SCAN => {
                    let info = WD_STATE.with(|cell| {
                        let b = cell.borrow();
                        let d = b.as_ref()?;
                        if d.busy { return None; }
                        Some((d.h, d.g))
                    });
                    if let Some((wh, wg)) = info {
                        wlan_rescan(wh, &wg);
                        wd_status(h, "掃描中…（約 3 秒）");
                        SetTimer(h, WD_TM, 3000, None);
                    }
                }
                WD_SHOW => {
                    let checked = SendMessageW(wd_ctl(h, WD_SHOW), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                        as u32
                        == BST_CHECKED.0;
                    let ch = if checked { 0 } else { 0x25CFusize };
                    SendMessageW(wd_ctl(h, WD_PWD), EM_SETPASSWORDCHAR, WPARAM(ch), LPARAM(0));
                    InvalidateRect(wd_ctl(h, WD_PWD), None, true);
                }
                WD_CLOSE => {
                    WD_STATE.with(|cell| {
                        if let Some(d) = cell.borrow_mut().as_mut() {
                            d.cancel.store(true, Ordering::Relaxed);
                            d.done = true;
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == WD_TM {
                let _ = KillTimer(h, WD_TM);
                wd_refresh();
                let busy = WD_STATE.with(|c| c.borrow().as_ref().is_some_and(|d| d.busy));
                if !busy {
                    wd_status(h, "掃描完成");
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            WD_STATE.with(|cell| {
                if let Some(d) = cell.borrow_mut().as_mut() {
                    d.cancel.store(true, Ordering::Relaxed);
                    d.done = true;
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe fn wifi_create(parent: HWND, nic: &str) -> HWND {
    static REG: Once = Once::new();
    let cls_w = to_wide("NicSwitchWifi");
    let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
    REG.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wifi_proc),
            hInstance: HINSTANCE(hmod.0),
            lpszClassName: PCWSTR(cls_w.as_ptr()),
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(HINSTANCE(hmod.0), PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });

    let mut r = RECT { left: 0, top: 0, right: s(660), bottom: s(432) };
    let st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let _ = AdjustWindowRectExForDpi(&mut r, st, false, WINDOW_EX_STYLE(0), get_dpi());
    let mut pr = RECT::default();
    let _ = GetWindowRect(parent, &mut pr);
    let title_w = to_wide(&format!("連接無線網路 - {nic}"));
    let hw = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_w.as_ptr()),
        PCWSTR(title_w.as_ptr()),
        st,
        pr.left + s(40),
        pr.top + s(40),
        r.right - r.left,
        r.bottom - r.top,
        parent,
        None,
        HINSTANCE(hmod.0),
        None,
    );
    if hw.0 != 0 {
        theme_title(hw);
    }
    hw
}

/// 顯示「連接無線網路」模態對話框；WLAN 服務無法開啟時回傳 false
pub fn show_wifi_dialog<F: FnMut() + 'static>(parent: HWND, n: &Nic, on_changed: F) -> bool {
    let Some((wh, wg)) = wlan_open_for(&n.guid) else {
        return false;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let (res_tx, res_rx) = mpsc::channel();
    WD_STATE.with(|cell| {
        *cell.borrow_mut() = Some(WifiDlg {
            hw: HWND::default(),
            list: HWND::default(),
            guid: n.guid.clone(),
            g: wg,
            h: wh,
            nets: Vec::new(),
            done: false,
            busy: false,
            cancel: cancel.clone(),
            res_tx,
            res_rx,
            on_changed: Some(Box::new(on_changed)),
        });
    });

    unsafe {
        let hw = wifi_create(parent, &n.name);
        if hw.0 == 0 {
            wlan_close(wh);
            WD_STATE.with(|c| *c.borrow_mut() = None);
            return false;
        }
        let _ = EnableWindow(parent, false);
        ShowWindow(hw, SW_SHOW);
        wlan_rescan(wh, &wg);
        wd_refresh();
        wd_status(hw, "掃描中…（約 3 秒）");
        SetTimer(hw, WD_TM, 3000, None);

        let mut msg = MSG::default();
        loop {
            let done = WD_STATE.with(|c| c.borrow().as_ref().is_none_or(|d| d.done));
            if done {
                break;
            }
            let gm = GetMessageW(&mut msg, HWND::default(), 0, 0).0;
            if gm == 0 {
                // 避免吞掉 WM_QUIT（例如對話框開啟期間從系統匣點「結束」）
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if gm < 0 {
                break;
            }
            if !IsDialogMessageW(hw, &msg).as_bool() {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        cancel.store(true, Ordering::Relaxed);
        if IsWindow(parent).as_bool() {
            let _ = EnableWindow(parent, true);
        }
        if IsWindow(hw).as_bool() {
            let _ = DestroyWindow(hw);
        }
        wlan_close(wh);
        // 丟棄 WifiDlg 與 mpsc::Receiver，自動安全釋放所有尚未處理的結果
        WD_STATE.with(|c| *c.borrow_mut() = None);
        if IsWindow(parent).as_bool() {
            SetForegroundWindow(parent);
        }
    }
    true
}
