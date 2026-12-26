// 主視窗 GUI 入口與訊息分發（6 頁籤、10 組主題、mpsc 非同步通道、系統匣與單一執行個體）

mod pages;
mod state;
mod worker;

use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    ERROR_SUCCESS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetTextColor, InvalidateRect, PtInRect, RedrawWindow, SetBkColor,
    SetTextColor, DT_END_ELLIPSIS, DT_LEFT, HDC, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE,
    RDW_INVALIDATE,
};
use windows::Win32::Graphics::GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, BST_CHECKED, CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDRF_DODEFAULT,
    CDRF_NEWFONT, CDRF_NOTIFYITEMDRAW, DRAWITEMSTRUCT, HDI_FORMAT, HDITEMW, HDM_GETITEMW,
    HDM_SETITEMW, HDF_SORTDOWN, HDF_SORTUP, ICC_LINK_CLASS, ICC_LISTVIEW_CLASSES, ICC_TAB_CLASSES,
    INITCOMMONCONTROLSEX, LVIF_STATE, LVIS_SELECTED, LVN_COLUMNCLICK, LVN_ITEMCHANGED,
    MEASUREITEMSTRUCT, NMCUSTOMDRAW, NMHDR, NMITEMACTIVATE, NMLINK, NMLISTVIEW, NM_CLICK,
    NM_CUSTOMDRAW, NM_DBLCLK, NM_RETURN, ODS_COMBOBOXEDIT, ODS_SELECTED, ODT_BUTTON, ODT_COMBOBOX,
    TCM_GETCURSEL, TCN_SELCHANGE,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect,
    GetCursorPos, GetMessageW, GetWindowLongW, GetWindowThreadProcessId, IsDialogMessageW,
    LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage, RegisterClassW, SendMessageTimeoutW,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TrackPopupMenu,
    TranslateMessage, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, CB_GETCURSEL, CB_GETLBTEXT,
    CB_GETLBTEXTLEN, CB_SETCURSEL, CBN_SELCHANGE, CW_USEDEFAULT, GWL_STYLE, HICON, IDC_ARROW,
    IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    MB_TOPMOST, MB_YESNO, MF_STRING, MSG, SIZE_MINIMIZED, SMTO_ABORTIFHUNG, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SW_SHOW, SW_SHOWNORMAL, TPM_RIGHTBUTTON,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MEASUREITEM, WM_NOTIFY, WM_PAINT,
    WM_RBUTTONUP, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CLIPCHILDREN, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU,
};

use crate::cli::{cli_finish, run_cli};
use crate::common::{
    current_exe_path, from_wide_slice, lock_app_data, to_wide, Prof, Sched, APP_VER, ID_APPLYSEL,
    ID_BTN_APPLY, ID_BTN_DISABLE, ID_BTN_ENABLE, ID_BTN_REFRESH, ID_DETAIL, ID_HELP, ID_LIST,
    ID_O_AUTO, ID_P_ADD, ID_P_DEL, ID_P_DHCP, ID_P_DNS1, ID_P_DNS2, ID_P_GW, ID_P_IP, ID_P_MASK,
    ID_P_NAME, ID_P_SAVE, ID_P_SEL, ID_S_ACT, ID_S_ADD, ID_S_DAY, ID_S_DEL, ID_S_LIST, ID_S_MODE,
    ID_S_UPD, ID_TAB, ID_THEME, ID_TM_BLINK, ID_TM_POLL, ID_TM_TRAF, ID_TRAY_EXIT, ID_TRAY_SHOW,
    MAX_PROF, WM_APP_DRAIN, WM_BRINGOUT, WM_TRAY,
};
use crate::config::{
    any_sched, cur_prof, load_cfg, new_prof, prof_ok, save_all, save_theme, set_cfg_path,
};
use crate::net::check_env;
use crate::sched::dup_sched;
use crate::theme::{
    buffered, cur_theme, draw_btn, draw_text, fill, free_theme_resources, get_dpi, ink,
    lv_get_header, lv_set_item_text, lv_set_selected, on_color, s, set_dpi, sr, THEMES, UI_RES,
};
use crate::wifi_dlg::show_wifi_dialog;

use pages::{
    apply_dpi, apply_nics, apply_theme, build_main_controls, list_draw, load_prof_ui,
    load_sched_ui, paint_main, read_sched_ui, refresh_prof_combos, refresh_sched_list, repopulate,
    show_detail, show_page, sort_nics_vec, traf_sample, tray_icon_update,
};
use state::{
    bring_out, ctl_hwnd, ctl_text, from_tray, sel_nic, sel_sch, set_autostart_busy,
    set_nic_op_busy, set_sched_op_busy, set_status, to_tray, CtlKind, Role, SchedOpKind, UiEvent,
    MS,
};
use worker::{
    query_autostart_async, refresh_nics_async, run_nic_op_async, run_sched_op_async,
    set_autostart_async, start_sched_worker, sync_prof_tasks_async,
};

unsafe fn drain_ui_events(h: HWND) {
    let events: Vec<UiEvent> = MS.with(|m| {
        let mut out = Vec::new();
        if let Some(rx) = m.borrow().ui_rx.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
        }
        out
    });

    for ev in events {
        match ev {
            UiEvent::NicsReady {
                nics,
                force,
                show_status,
                reset_cols,
            } => {
                let first_load = !MS.with(|m| m.borrow().cols_sized);
                apply_nics(nics, force, reset_cols);
                if show_status {
                    set_status("已重新整理");
                } else if first_load && !MS.with(|m| m.borrow().op_busy) {
                    set_status("就緒");
                }
                let next = MS.with(|m| {
                    let mut st = m.borrow_mut();
                    st.poll_busy = false;
                    if st.poll_pending {
                        let v = (
                            st.poll_pending_force,
                            st.poll_pending_status,
                            st.poll_pending_cols,
                        );
                        st.poll_pending = false;
                        st.poll_pending_force = false;
                        st.poll_pending_status = false;
                        st.poll_pending_cols = false;
                        Some(v)
                    } else {
                        None
                    }
                });
                if let Some((f, s_st, rc)) = next {
                    refresh_nics_async(f, s_st, rc);
                }
            }
            UiEvent::OpDone { msg, nics } => {
                set_nic_op_busy(false);
                if !nics.is_empty() {
                    apply_nics(nics, true, false);
                }
                set_status(&msg);
            }
            UiEvent::SchedNext { seq, next_runs } => {
                if seq != MS.with(|m| m.borrow().sched_seq) {
                    continue;
                }
                let sl = ctl_hwnd(ID_S_LIST);
                let ids: Vec<i32> = lock_app_data().scheds.iter().map(|e| e.id).collect();
                for (i, id) in ids.iter().enumerate() {
                    if let Some(nr) = next_runs.get(id) {
                        lv_set_item_text(sl, i as i32, 6, nr);
                    }
                }
                InvalidateRect(sl, None, false);
            }
            UiEvent::SchedOpDone {
                kind,
                en,
                ok,
                select_idx,
                next_run,
            } => {
                set_sched_op_busy(false);
                refresh_sched_list();
                let sch_len = lock_app_data().scheds.len();
                if let Some(idx) = select_idx.filter(|&i| i < sch_len) {
                    lv_set_selected(ctl_hwnd(ID_S_LIST), idx);
                }
                let title_w = to_wide("排程");
                match kind {
                    SchedOpKind::Del => set_status("已刪除排程"),
                    SchedOpKind::Add => {
                        let st_msg = if !ok {
                            "寫入工作排程器失敗"
                        } else if en {
                            "排程已建立並啟用"
                        } else {
                            "排程已建立（未啟用）"
                        };
                        set_status(st_msg);
                        let box_msg = if !ok {
                            "已儲存設定，但寫入 Windows 工作排程器失敗（請確認以系統管理員身分執行）。"
                                .to_string()
                        } else if en {
                            format!("排程已建立並啟用。\r\n下次執行：{next_run}")
                        } else {
                            "排程已建立（未啟用）。".to_string()
                        };
                        let bw = to_wide(&box_msg);
                        MessageBoxW(
                            h,
                            PCWSTR(bw.as_ptr()),
                            PCWSTR(title_w.as_ptr()),
                            if ok { MB_ICONINFORMATION } else { MB_ICONWARNING },
                        );
                    }
                    SchedOpKind::Upd => {
                        let st_msg = if !ok {
                            "寫入工作排程器失敗"
                        } else if en {
                            "排程已更新"
                        } else {
                            "排程已更新（未啟用）"
                        };
                        set_status(st_msg);
                        let box_msg = if !ok {
                            "已儲存設定，但寫入 Windows 工作排程器失敗。".to_string()
                        } else if en {
                            format!("排程已更新。\r\n下次執行：{next_run}")
                        } else {
                            "排程已更新（未啟用）。".to_string()
                        };
                        let bw = to_wide(&box_msg);
                        MessageBoxW(
                            h,
                            PCWSTR(bw.as_ptr()),
                            PCWSTR(title_w.as_ptr()),
                            if ok { MB_ICONINFORMATION } else { MB_ICONWARNING },
                        );
                    }
                }
            }
            UiEvent::ProfSyncDone {
                fail_count,
                base_msg,
            } => {
                set_sched_op_busy(false);
                if fail_count > 0 {
                    set_status(&format!("{base_msg}（部分工作排程器描述同步失敗）"));
                } else {
                    set_status(&base_msg);
                }
                refresh_sched_list();
            }
            UiEvent::AutoStartQueried { enabled } => {
                set_autostart_busy(false);
                SendMessageW(
                    ctl_hwnd(ID_O_AUTO),
                    BM_SETCHECK,
                    WPARAM(if enabled { BST_CHECKED.0 as usize } else { 0 }),
                    LPARAM(0),
                );
            }
            UiEvent::AutoStartSet { want, ok, actual } => {
                set_autostart_busy(false);
                SendMessageW(
                    ctl_hwnd(ID_O_AUTO),
                    BM_SETCHECK,
                    WPARAM(if actual { BST_CHECKED.0 as usize } else { 0 }),
                    LPARAM(0),
                );
                if ok {
                    set_status(if want {
                        "已啟用開機自動啟動（工作排程器 \\NicSwitch\\AutoStart）"
                    } else {
                        "已關閉開機自動啟動"
                    });
                } else {
                    set_status("設定開機自動啟動失敗（請確認以系統管理員身分執行）");
                }
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            let dpi = GetDpiForWindow(h);
            set_dpi(dpi);
            let closing = Arc::new(AtomicBool::new(false));
            let (ui_tx, ui_rx) = mpsc::channel::<UiEvent>();
            let sched_tx = start_sched_worker(closing.clone(), ui_tx.clone());
            MS.with(|m| {
                let mut st = m.borrow_mut();
                st.wnd = h;
                st.closing = closing;
                st.sched_tx = Some(sched_tx);
                st.ui_tx = Some(ui_tx);
                st.ui_rx = Some(ui_rx);
            });

            build_main_controls(h);

            let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: h,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: LoadIconW(HINSTANCE(hmod.0), PCWSTR(1 as *const u16)).unwrap_or_default(),
                ..Default::default()
            };
            let tip_w = to_wide("Nic Switch");
            nid.szTip[..tip_w.len()].copy_from_slice(&tip_w);
            Shell_NotifyIconW(NIM_ADD, &nid);
            MS.with(|m| m.borrow_mut().nid = nid);

            SetTimer(h, ID_TM_POLL, 3000, None);
            SetTimer(h, ID_TM_TRAF, 1000, None);
            SetTimer(h, ID_TM_BLINK, 300, None);
            apply_theme();
            refresh_nics_async(true, false, true);
            query_autostart_async();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let pdc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            buffered(pdc, rc, |dc| paint_main(dc, rc));
            EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = POINT {
                x: (l.0 & 0xFFFF) as i16 as i32,
                y: ((l.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let target = MS.with(|m| {
                let st = m.borrow();
                let page = SendMessageW(st.tab, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32;
                st.ctls.iter().find_map(|c| {
                    if c.pg == page
                        && c.kind == CtlKind::Edit
                        && IsWindowEnabled(c.h).as_bool()
                        && PtInRect(&sr(c.r), pt).as_bool()
                    {
                        Some(c.h)
                    } else {
                        None
                    }
                })
            });
            if let Some(eh) = target {
                SetFocus(eh);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((w.0 >> 16) & 0xFFFF) as u32;
            set_dpi(new_dpi);
            apply_dpi();
            let suggested = &*(l.0 as *const RECT);
            let mut r = RECT { left: 0, top: 0, right: s(800), bottom: s(620) };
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
        WM_MEASUREITEM => {
            let mi = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
            mi.itemHeight = s(28) as u32;
            LRESULT(1)
        }
        WM_DRAWITEM => {
            let d = &*(l.0 as *const DRAWITEMSTRUCT);
            if d.CtlType == ODT_COMBOBOX {
                if (d.itemState.0 & ODS_COMBOBOXEDIT.0) != 0 {
                    InvalidateRect(d.hwndItem, None, false);
                    return LRESULT(1);
                }
                let sel = (d.itemState.0 & ODS_SELECTED.0) != 0;
                let t = cur_theme();
                fill(d.hDC, d.rcItem, if sel { t.accent } else { t.card });
                let mut buf = [0u16; 256];
                let txt = if (d.itemID as i32) >= 0
                    && SendMessageW(
                        d.hwndItem,
                        CB_GETLBTEXTLEN,
                        WPARAM(d.itemID as usize),
                        LPARAM(0),
                    )
                    .0 < 256
                {
                    SendMessageW(
                        d.hwndItem,
                        CB_GETLBTEXT,
                        WPARAM(d.itemID as usize),
                        LPARAM(buf.as_mut_ptr() as isize),
                    );
                    from_wide_slice(&buf)
                } else {
                    String::new()
                };
                let mut tr = d.rcItem;
                tr.left += s(10);
                let font = UI_RES.with(|u| u.borrow().font);
                draw_text(
                    d.hDC,
                    &txt,
                    tr,
                    font,
                    if sel { on_color(t.accent) } else { t.text },
                    DT_LEFT | DT_END_ELLIPSIS,
                );
                return LRESULT(1);
            }
            if d.CtlType == ODT_BUTTON {
                draw_btn(d);
                return LRESULT(1);
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_CTLCOLORSTATIC => {
            let dc = HDC(w.0 as isize);
            let ch = HWND(l.0);
            let t = cur_theme();
            let (is_status, info) = MS.with(|m| {
                let st = m.borrow();
                let found = st.ctls.iter().find(|c| c.h == ch).map(|c| (c.kind, c.pg, c.role));
                (ch == st.status, found)
            });
            let edit = info.is_some_and(|(k, _, _)| k == CtlKind::Edit);
            let on_bg = edit || info.is_some_and(|(_, pg, _)| pg < 0);
            let fg = if is_status {
                ink(t.accent)
            } else if info.is_some_and(|(_, _, r)| r == Role::Label) {
                t.sub
            } else {
                t.text
            };
            SetTextColor(dc, fg);
            SetBkColor(dc, if on_bg { t.bg } else { t.card });
            let br = UI_RES.with(|u| if on_bg { u.borrow().br_bg } else { u.borrow().br_card });
            LRESULT(br.0)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let t = cur_theme();
            SetTextColor(HDC(w.0 as isize), t.text);
            SetBkColor(HDC(w.0 as isize), t.card);
            LRESULT(UI_RES.with(|u| u.borrow().br_card.0))
        }
        WM_CTLCOLORBTN => LRESULT(UI_RES.with(|u| u.borrow().br_card.0)),
        WM_APP_DRAIN => {
            drain_ui_events(h);
            LRESULT(0)
        }
        WM_NOTIFY => {
            let nh = &*(l.0 as *const NMHDR);
            if (991..=993).contains(&(nh.idFrom as i32)) {
                if nh.code == NM_CLICK || nh.code == NM_RETURN {
                    let link = &*(l.0 as *const NMLINK);
                    let url = from_wide_slice(&link.item.szUrl);
                    let open_w = to_wide("open");
                    let url_w = to_wide(&url);
                    ShellExecuteW(
                        h,
                        PCWSTR(open_w.as_ptr()),
                        PCWSTR(url_w.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                    return LRESULT(0);
                }
                if nh.code == NM_CUSTOMDRAW {
                    let cd = &*(l.0 as *const NMCUSTOMDRAW);
                    if cd.dwDrawStage == CDDS_PREPAINT {
                        return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
                    }
                    if cd.dwDrawStage == CDDS_ITEMPREPAINT {
                        let t = cur_theme();
                        if GetTextColor(cd.hdc) != t.text {
                            SetTextColor(cd.hdc, t.accent);
                        }
                        return LRESULT(CDRF_NEWFONT as isize);
                    }
                    return LRESULT(CDRF_DODEFAULT as isize);
                }
            }
            let id = nh.idFrom as i32;
            if nh.code == NM_CUSTOMDRAW
                && matches!(id, ID_LIST | ID_DETAIL | ID_S_LIST | ID_HELP)
            {
                return list_draw(nh);
            }
            if id == ID_TAB && nh.code == TCN_SELCHANGE {
                let pg = SendMessageW(MS.with(|m| m.borrow().tab), TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0
                    as i32;
                show_page(pg);
            } else if id == ID_LIST && nh.code == LVN_COLUMNCLICK {
                let c = (*(l.0 as *const NMLISTVIEW)).iSubItem;
                let (sort_col, sort_asc) = MS.with(|m| {
                    let mut st = m.borrow_mut();
                    if c == st.sort_col {
                        st.sort_asc = !st.sort_asc;
                    } else {
                        st.sort_col = c;
                        st.sort_asc = true;
                    }
                    (st.sort_col, st.sort_asc)
                });
                let keep = sel_nic()
                    .and_then(|i| lock_app_data().nics.get(i).map(|n| n.name.clone()))
                    .unwrap_or_default();
                {
                    let mut data = lock_app_data();
                    sort_nics_vec(&mut data.nics);
                }
                repopulate(&keep, false);
                let hd = lv_get_header(MS.with(|m| m.borrow().list));
                for i in 0..8 {
                    let mut hi = HDITEMW { mask: HDI_FORMAT, ..Default::default() };
                    SendMessageW(hd, HDM_GETITEMW, WPARAM(i), LPARAM(&mut hi as *mut _ as isize));
                    hi.fmt.0 &= !(HDF_SORTUP.0 | HDF_SORTDOWN.0);
                    if i as i32 == sort_col {
                        hi.fmt.0 |= if sort_asc { HDF_SORTUP.0 } else { HDF_SORTDOWN.0 };
                    }
                    SendMessageW(hd, HDM_SETITEMW, WPARAM(i), LPARAM(&mut hi as *mut _ as isize));
                }
            } else if id == ID_S_LIST && nh.code == LVN_ITEMCHANGED {
                let nmlv = &*(l.0 as *const NMLISTVIEW);
                if (nmlv.uChanged.0 & LVIF_STATE.0) != 0 && (nmlv.uNewState & LVIS_SELECTED.0) != 0
                {
                    load_sched_ui();
                }
            } else if id == ID_LIST && nh.code == NM_DBLCLK {
                let idx = (*(l.0 as *const NMITEMACTIVATE)).iItem;
                if idx >= 0 {
                    let nic_opt = lock_app_data().nics.get(idx as usize).cloned();
                    if let Some(n) = nic_opt {
                        if n.status == "已停用" {
                            SendMessageW(h, WM_COMMAND, WPARAM(ID_BTN_ENABLE as usize), LPARAM(0));
                        } else if n.nic_type == "無線" && !n.guid.is_empty() {
                            if !show_wifi_dialog(h, &n, || refresh_nics_async(true, false, false)) {
                                set_status("無法開啟 WLAN 服務");
                            }
                        } else {
                            SendMessageW(h, WM_COMMAND, WPARAM(ID_BTN_DISABLE as usize), LPARAM(0));
                        }
                    }
                }
            } else if id == ID_LIST && nh.code == LVN_ITEMCHANGED {
                let nmlv = &*(l.0 as *const NMLISTVIEW);
                if (nmlv.uChanged.0 & LVIF_STATE.0) != 0 {
                    show_detail();
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as i32;
            let ev = ((w.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_THEME if ev == CBN_SELCHANGE => {
                    let idx = SendMessageW(ctl_hwnd(ID_THEME), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if idx >= 0 && (idx as usize) < THEMES.len() {
                        let changed = {
                            let mut data = lock_app_data();
                            if data.theme_idx != idx as usize {
                                data.theme_idx = idx as usize;
                                true
                            } else {
                                false
                            }
                        };
                        if changed {
                            apply_theme();
                            let msg = if save_theme() {
                                format!("已套用佈景主題：{}", cur_theme().name)
                            } else {
                                "佈景主題已套用，但設定檔無法寫入".to_string()
                            };
                            set_status(&msg);
                        }
                    }
                }
                ID_BTN_REFRESH => {
                    set_status("正在重新整理…");
                    refresh_nics_async(true, true, true);
                }
                ID_BTN_APPLY | ID_BTN_ENABLE | ID_BTN_DISABLE => {
                    if !MS.with(|m| m.borrow().op_busy) {
                        let Some(s_idx) = sel_nic() else {
                            set_status("請先選取網卡");
                            return LRESULT(0);
                        };
                        let nic_opt = lock_app_data().nics.get(s_idx).map(|n| n.name.clone());
                        if let Some(nm) = nic_opt {
                            let p_idx = SendMessageW(
                                ctl_hwnd(ID_APPLYSEL),
                                CB_GETCURSEL,
                                WPARAM(0),
                                LPARAM(0),
                            )
                            .0
                            .max(0) as usize;
                            let prof = {
                                let data = lock_app_data();
                                cur_prof(&data.profs, p_idx)
                            };
                            run_nic_op_async(id, nm, prof);
                        }
                    }
                }
                ID_P_SEL if ev == CBN_SELCHANGE => load_prof_ui(),
                ID_P_DHCP if ev == BN_CLICKED => {
                    let d = SendMessageW(ctl_hwnd(ID_P_DHCP), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                        as u32
                        == BST_CHECKED.0;
                    for eid in ID_P_IP..=ID_P_DNS2 {
                        let _ = EnableWindow(ctl_hwnd(eid), !d);
                    }
                }
                ID_P_ADD => {
                    let old_profs = {
                        let mut data = lock_app_data();
                        if data.profs.len() >= MAX_PROF {
                            set_status("方案數已達上限 20 組");
                            return LRESULT(0);
                        }
                        let old = data.profs.clone();
                        let next_n = data.profs.len() + 1;
                        data.profs.push(new_prof(next_n));
                        old
                    };
                    if !save_all() {
                        lock_app_data().profs = old_profs;
                        set_status("設定檔寫入失敗，未新增方案");
                        return LRESULT(0);
                    }
                    let count = lock_app_data().profs.len();
                    refresh_prof_combos();
                    SendMessageW(ctl_hwnd(ID_P_SEL), CB_SETCURSEL, WPARAM(count - 1), LPARAM(0));
                    load_prof_ui();
                    set_status(&format!("已新增方案（目前 {count} 組）"));
                }
                ID_P_DEL => {
                    if MS.with(|m| m.borrow().sched_op_busy) {
                        return LRESULT(0);
                    }
                    let idx = SendMessageW(ctl_hwnd(ID_P_SEL), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if idx < 0 {
                        return LRESULT(0);
                    }
                    let i = idx as usize;
                    let (len, name) = {
                        let data = lock_app_data();
                        (
                            data.profs.len(),
                            data.profs.get(i).map(|p| p.name.clone()).unwrap_or_default(),
                        )
                    };
                    if len <= 1 {
                        set_status("至少保留一組方案");
                        return LRESULT(0);
                    }
                    let q_w = to_wide(&format!("刪除「{name}」？"));
                    let t_w = to_wide("刪除方案");
                    if MessageBoxW(
                        h,
                        PCWSTR(q_w.as_ptr()),
                        PCWSTR(t_w.as_ptr()),
                        MB_YESNO | MB_ICONQUESTION,
                    ) != IDYES
                    {
                        return LRESULT(0);
                    }
                    let (old_profs, old_scheds, reassigned, first_name) = {
                        let mut data = lock_app_data();
                        let op = data.profs.clone();
                        let os = data.scheds.clone();
                        data.profs.remove(i);
                        let mut r = 0usize;
                        for e in &mut data.scheds {
                            if e.action == 0 && e.prof == i {
                                e.prof = 0;
                                r += 1;
                            } else if e.prof > i {
                                e.prof -= 1;
                            }
                        }
                        let fnm = data.profs[0].name.clone();
                        (op, os, r, fnm)
                    };
                    if !save_all() {
                        let mut data = lock_app_data();
                        data.profs = old_profs;
                        data.scheds = old_scheds;
                        set_status("設定檔寫入失敗，未刪除方案");
                        return LRESULT(0);
                    }
                    refresh_prof_combos();
                    load_prof_ui();
                    refresh_sched_list();
                    let mut msg = "已刪除方案".to_string();
                    if reassigned > 0 {
                        msg.push_str(&format!("（{reassigned} 筆排程已改指「{first_name}」）"));
                    }
                    sync_prof_tasks_async(None, msg);
                }
                ID_P_SAVE => {
                    if MS.with(|m| m.borrow().sched_op_busy) {
                        return LRESULT(0);
                    }
                    let idx = SendMessageW(ctl_hwnd(ID_P_SEL), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if idx < 0 {
                        return LRESULT(0);
                    }
                    let i = idx as usize;
                    let mut q = Prof {
                        name: ctl_text(ID_P_NAME).trim().to_string(),
                        dhcp: SendMessageW(ctl_hwnd(ID_P_DHCP), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                            as u32
                            == BST_CHECKED.0,
                        ip: ctl_text(ID_P_IP).trim().to_string(),
                        mask: ctl_text(ID_P_MASK).trim().to_string(),
                        gw: ctl_text(ID_P_GW).trim().to_string(),
                        dns1: ctl_text(ID_P_DNS1).trim().to_string(),
                        dns2: ctl_text(ID_P_DNS2).trim().to_string(),
                    };
                    if !prof_ok(&q) {
                        set_status("IP 格式錯誤，未儲存（需有效 IP 與子網路遮罩；填寫其他 DNS 時須同時填寫慣用 DNS）");
                        return LRESULT(0);
                    }
                    let (old_p, renamed) = {
                        let mut data = lock_app_data();
                        if i >= data.profs.len() {
                            return LRESULT(0);
                        }
                        let old = data.profs[i].clone();
                        if q.name.is_empty() {
                            q.name = old.name.clone();
                        }
                        let ren = q.name != old.name;
                        data.profs[i] = q;
                        (old, ren)
                    };
                    if !save_all() {
                        lock_app_data().profs[i] = old_p;
                        set_status("設定檔寫入失敗，未儲存方案");
                        return LRESULT(0);
                    }
                    refresh_prof_combos();
                    if renamed {
                        refresh_sched_list();
                        sync_prof_tasks_async(Some(i), "方案已儲存".to_string());
                    } else {
                        set_status("方案已儲存");
                    }
                }
                ID_S_MODE if ev == CBN_SELCHANGE => {
                    let is_weekly =
                        SendMessageW(ctl_hwnd(ID_S_MODE), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 == 1;
                    let _ = EnableWindow(ctl_hwnd(ID_S_DAY), is_weekly);
                }
                ID_S_ACT if ev == CBN_SELCHANGE => {
                    let is_apply =
                        SendMessageW(ctl_hwnd(ID_S_ACT), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 == 0;
                    let _ = EnableWindow(ctl_hwnd(crate::common::ID_S_PROF), is_apply);
                }
                ID_S_ADD => {
                    if MS.with(|m| m.borrow().sched_op_busy) {
                        return LRESULT(0);
                    }
                    let mut e = Sched::default();
                    if !read_sched_ui(&mut e) {
                        return LRESULT(0);
                    }
                    let (old_scheds, old_next, pname, sel_idx) = {
                        let mut data = lock_app_data();
                        if dup_sched(&data.scheds, &e, None) {
                            let m_w =
                                to_wide("已有相同的排程（動作、網卡、週期、時間都相同），未新增。");
                            let t_w = to_wide("排程");
                            MessageBoxW(h, PCWSTR(m_w.as_ptr()), PCWSTR(t_w.as_ptr()), MB_ICONWARNING);
                            return LRESULT(0);
                        }
                        let os = data.scheds.clone();
                        let on = data.next_id;
                        e.id = data.next_id;
                        data.next_id += 1;
                        let pn = if e.action == 0 {
                            cur_prof(&data.profs, e.prof).name
                        } else {
                            String::new()
                        };
                        data.scheds.push(e.clone());
                        (os, on, pn, data.scheds.len() - 1)
                    };
                    if !save_all() {
                        let mut data = lock_app_data();
                        data.scheds = old_scheds;
                        data.next_id = old_next;
                        set_status("設定檔寫入失敗，未新增排程");
                        return LRESULT(0);
                    }
                    run_sched_op_async(SchedOpKind::Add, e, pname, Some(sel_idx));
                }
                ID_S_UPD => {
                    if MS.with(|m| m.borrow().sched_op_busy) {
                        return LRESULT(0);
                    }
                    let Some(i) = sel_sch() else {
                        set_status("請先選取排程");
                        return LRESULT(0);
                    };
                    let mut e = {
                        let data = lock_app_data();
                        let Some(x) = data.scheds.get(i) else { return LRESULT(0) };
                        x.clone()
                    };
                    if !read_sched_ui(&mut e) {
                        return LRESULT(0);
                    }
                    let (old_e, pname) = {
                        let mut data = lock_app_data();
                        if dup_sched(&data.scheds, &e, Some(i)) {
                            let m_w =
                                to_wide("已有相同的排程（動作、網卡、週期、時間都相同），未修改。");
                            let t_w = to_wide("排程");
                            MessageBoxW(h, PCWSTR(m_w.as_ptr()), PCWSTR(t_w.as_ptr()), MB_ICONWARNING);
                            return LRESULT(0);
                        }
                        let old = data.scheds[i].clone();
                        let pn = if e.action == 0 {
                            cur_prof(&data.profs, e.prof).name
                        } else {
                            String::new()
                        };
                        data.scheds[i] = e.clone();
                        (old, pn)
                    };
                    if !save_all() {
                        lock_app_data().scheds[i] = old_e;
                        set_status("設定檔寫入失敗，未修改排程");
                        return LRESULT(0);
                    }
                    run_sched_op_async(SchedOpKind::Upd, e, pname, Some(i));
                }
                ID_S_DEL => {
                    if MS.with(|m| m.borrow().sched_op_busy) {
                        return LRESULT(0);
                    }
                    let Some(i) = sel_sch() else {
                        set_status("請先選取排程");
                        return LRESULT(0);
                    };
                    let (old_scheds, removed) = {
                        let mut data = lock_app_data();
                        if i >= data.scheds.len() {
                            return LRESULT(0);
                        }
                        let os = data.scheds.clone();
                        let rem = data.scheds.remove(i);
                        (os, rem)
                    };
                    if !save_all() {
                        lock_app_data().scheds = old_scheds;
                        set_status("設定檔寫入失敗，未刪除排程");
                        return LRESULT(0);
                    }
                    run_sched_op_async(SchedOpKind::Del, removed, String::new(), None);
                }
                ID_O_AUTO if ev == BN_CLICKED => {
                    let want = SendMessageW(ctl_hwnd(ID_O_AUTO), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                        as u32
                        == BST_CHECKED.0;
                    set_autostart_async(want);
                }
                ID_TRAY_SHOW => from_tray(),
                ID_TRAY_EXIT => {
                    let _ = DestroyWindow(h);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == ID_TM_POLL {
                refresh_nics_async(false, false, false);
            }
            if w.0 == ID_TM_TRAF {
                traf_sample();
            }
            if w.0 == ID_TM_BLINK {
                MS.with(|m| {
                    let mut st = m.borrow_mut();
                    st.ph = !st.ph;
                });
                tray_icon_update();
            }
            LRESULT(0)
        }
        WM_BRINGOUT => {
            bring_out();
            LRESULT(0)
        }
        WM_TRAY => {
            if l.0 as u32 == WM_LBUTTONDBLCLK {
                from_tray();
            } else if l.0 as u32 == WM_RBUTTONUP {
                if let Ok(mn) = CreatePopupMenu() {
                    let _ = AppendMenuW(
                        mn,
                        MF_STRING,
                        ID_TRAY_SHOW as usize,
                        PCWSTR(to_wide("顯示").as_ptr()),
                    );
                    let _ = AppendMenuW(
                        mn,
                        MF_STRING,
                        ID_TRAY_EXIT as usize,
                        PCWSTR(to_wide("結束").as_ptr()),
                    );
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    SetForegroundWindow(h);
                    TrackPopupMenu(mn, TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None);
                    let _ = DestroyMenu(mn);
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if w.0 == SIZE_MINIMIZED as usize {
                to_tray();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if any_sched() {
                to_tray();
                return LRESULT(0);
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_DESTROY => {
            let (nid_copy, old_icon) = MS.with(|m| {
                let mut st = m.borrow_mut();
                st.closing.store(true, Ordering::Relaxed);
                // 釋放通道與背景工作者傳送端，自動安全丟棄所有未處理的 UiEvent
                st.sched_tx = None;
                st.ui_tx = None;
                st.ui_rx = None;
                let ic = st.dyn_icon;
                st.dyn_icon = HICON::default();
                (st.nid, ic)
            });
            Shell_NotifyIconW(NIM_DELETE, &nid_copy);
            if old_icon.0 != 0 {
                let _ = DestroyIcon(old_icon);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe fn ui_init() -> usize {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    set_dpi(GetDpiForSystem());
    let ic = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES | ICC_LINK_CLASS,
    };
    InitCommonControlsEx(&ic);
    let mut token = 0usize;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        ..Default::default()
    };
    let _ = GdiplusStartup(&mut token, &input, null_mut());
    token
}

unsafe fn create_main(hi: HINSTANCE) -> HWND {
    let cls_w = to_wide("NicSwitch");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hi,
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
        hIcon: LoadIconW(hi, PCWSTR(1 as *const u16)).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);

    let st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let mut r = RECT { left: 0, top: 0, right: s(800), bottom: s(620) };
    let _ = AdjustWindowRectExForDpi(&mut r, st, false, WINDOW_EX_STYLE(0), get_dpi());
    let title_w = to_wide(&format!("網卡切換工具 {APP_VER}"));
    let w = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_w.as_ptr()),
        PCWSTR(title_w.as_ptr()),
        st,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        r.right - r.left,
        r.bottom - r.top,
        HWND::default(),
        None,
        hi,
        None,
    );
    if w.0 != 0 {
        let mut n = RECT { left: 0, top: 0, right: s(800), bottom: s(620) };
        let _ = AdjustWindowRectExForDpi(&mut n, st, false, WINDOW_EX_STYLE(0), get_dpi());
        let _ = SetWindowPos(
            w,
            HWND::default(),
            0,
            0,
            n.right - n.left,
            n.bottom - n.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    w
}

/// 嘗試取得 GUI 單一執行個體具名 Mutex（成功回傳 Some(HANDLE)，若已有執行個體則回傳 None）
pub fn try_acquire_single_instance(name: &str) -> Option<HANDLE> {
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let mtx_w = to_wide(name);
        let res = CreateMutexW(None, false, PCWSTR(mtx_w.as_ptr()));
        let err = GetLastError();
        let already = matches!(&res, Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult())
            || err == Err(ERROR_ALREADY_EXISTS.into())
            || err == Err(ERROR_ACCESS_DENIED.into());
        if already {
            if let Ok(h) = res {
                let _ = CloseHandle(h);
            }
            None
        } else {
            res.ok()
        }
    }
}

pub fn run_app() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[CRASH] {info}");
        crate::config::append_log(&msg);
        unsafe {
            let mw = to_wide(&format!(
                "程式發生未預期錯誤並已記錄至 nic-switch_x64.log：\r\n{info}"
            ));
            let tw = to_wide("網卡切換工具");
            MessageBoxW(
                HWND::default(),
                PCWSTR(mw.as_ptr()),
                PCWSTR(tw.as_ptr()),
                MB_OK | MB_ICONWARNING,
            );
        }
    }));

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let exe = current_exe_path();
    let cfg_path = Path::new(&exe)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("nic-switch_x64.xml")
        .to_string_lossy()
        .into_owned();
    set_cfg_path(cfg_path);
    load_cfg();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(rc) = run_cli(&args) {
        cli_finish();
        unsafe { CoUninitialize() };
        std::process::exit(rc);
    }

    let start_tray = args.iter().any(|a| a.eq_ignore_ascii_case("--tray"));

    unsafe {
        // GUI 單一執行個體防呆（CLI 與排程執行不受限）
        let Some(h_mutex) = try_acquire_single_instance(r"Global\NicSwitch_x64_Gui") else {
            if !start_tray {
                let cls_w = to_wide("NicSwitch");
                let existing = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null());
                if existing.0 != 0 {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(existing, Some(&mut pid));
                    let _ = AllowSetForegroundWindow(pid);
                    let mut _res = 0usize;
                    SendMessageTimeoutW(
                        existing,
                        WM_BRINGOUT,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        2000,
                        Some(&mut _res),
                    );
                }
                let msg_w = to_wide(
                    "網卡切換工具已在執行中，不可重複開啟。\r\n（若看不到視窗，請點系統匣圖示）",
                );
                let title_w = to_wide("網卡切換工具");
                MessageBoxW(
                    HWND::default(),
                    PCWSTR(msg_w.as_ptr()),
                    PCWSTR(title_w.as_ptr()),
                    MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
                );
            }
            CoUninitialize();
            return;
        };

        let gdip_token = ui_init();
        check_env();
        let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let w = create_main(HINSTANCE(hmod.0));
        if w.0 == 0 {
            free_theme_resources();
            if gdip_token != 0 {
                GdiplusShutdown(gdip_token);
            }
            let _ = CloseHandle(h_mutex);
            CoUninitialize();
            std::process::exit(1);
        }
        if !start_tray {
            ShowWindow(w, SW_SHOW);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            if !IsDialogMessageW(w, &msg).as_bool() {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        free_theme_resources();
        if gdip_token != 0 {
            GdiplusShutdown(gdip_token);
        }
        let _ = CloseHandle(h_mutex);
        CoUninitialize();
    }
}

/// 冒煙測試：建立真實主視窗並跑指定毫秒數的訊息迴圈（包含全部計時器與非同步網卡輪詢）
pub fn run_gui_smoke_test(duration_ms: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let cfg = std::env::temp_dir()
            .join(format!("nicswitch_smoke_{}.xml", std::process::id()))
            .to_string_lossy()
            .into_owned();
        set_cfg_path(cfg.clone());
        load_cfg();

        let gdip_token = ui_init();
        let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let w = create_main(HINSTANCE(hmod.0));
        assert_ne!(w.0, 0, "create_main 失敗");
        ShowWindow(w, SW_SHOW);

        let start = std::time::Instant::now();
        let mut switched_pages = false;
        let mut msg = MSG::default();
        SetTimer(w, 9999, duration_ms, None);
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            if msg.message == WM_TIMER && msg.wParam.0 == 9999 {
                let _ = DestroyWindow(w);
                continue;
            }
            if !switched_pages && start.elapsed() >= Duration::from_millis(1500) {
                switched_pages = true;
                for pg in [1, 2, 3, 4, 5, 0] {
                    show_page(pg);
                }
            }
            if !IsDialogMessageW(w, &msg).as_bool() {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        free_theme_resources();
        if gdip_token != 0 {
            GdiplusShutdown(gdip_token);
        }
        let _ = std::fs::remove_file(&cfg);
        CoUninitialize();
    }
}
