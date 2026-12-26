// 主視窗 6 頁籤建置、DPI／主題配置、雙緩衝繪圖與清單／表單資料同步

use std::collections::BTreeMap;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, GetDC, GetTextExtentPoint32W, GetTextMetricsW, InvalidateRect,
    RedrawWindow, ReleaseDC, SelectObject, DT_LEFT, HBRUSH, HDC, HFONT, HGDIOBJ, RDW_ALLCHILDREN,
    RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, TEXTMETRICW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_LEFT};
use windows::Win32::UI::Controls::{
    GetComboBoxInfo, ImageList_Create, ImageList_Destroy, SetWindowTheme, BST_CHECKED,
    COMBOBOXINFO, ILC_COLOR, LVM_SETIMAGELIST, LVSIL_SMALL, LVS_REPORT, LVS_SHAREIMAGELISTS,
    LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMHDR, NMLVCUSTOMDRAW, TCIF_TEXT, TCITEMW, TCM_GETCURSEL,
    TCM_INSERTITEMW, TCM_SETITEMSIZE, TCS_FIXEDWIDTH, WC_LISTVIEWW, WC_TABCONTROLW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::{
    SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_TIP, NIM_MODIFY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyIcon, DrawIconEx, LoadImageW, MoveWindow, SendMessageW, SetWindowTextW,
    ShowWindow, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_OWNERDRAW, BS_TYPEMASK,
    CB_ADDSTRING, CB_FINDSTRINGEXACT, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL,
    CB_SETITEMHEIGHT, CBS_DROPDOWNLIST, CBS_HASSTRINGS, CBS_OWNERDRAWFIXED, DI_NORMAL,
    ES_AUTOHSCROLL, ES_NUMBER, HICON, HMENU, IMAGE_FLAGS, IMAGE_ICON, SW_HIDE, SW_SHOW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_SETFONT, WM_SETREDRAW, WS_BORDER, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};

use crate::common::{
    from_wide_slice, lock_app_data, parse_strict_uint, to_wide, Nic, Sched, Traf, APP_VER,
    ID_APPLYSEL, ID_BTN_APPLY, ID_BTN_DISABLE, ID_BTN_ENABLE, ID_BTN_REFRESH, ID_DETAIL, ID_HELP,
    ID_LIST, ID_O_AUTO, ID_P_ADD, ID_P_DEL, ID_P_DHCP, ID_P_DNS1, ID_P_DNS2, ID_P_GW, ID_P_IP,
    ID_P_MASK, ID_P_NAME, ID_P_SAVE, ID_P_SEL, ID_STATUS, ID_S_ACT, ID_S_ADD, ID_S_DAY, ID_S_DEL,
    ID_S_EN, ID_S_HH, ID_S_LIST, ID_S_MM, ID_S_MODE, ID_S_NIC, ID_S_PROF, ID_S_UPD, ID_TAB,
    ID_THEME,
};
use crate::config::cur_prof;
use crate::net::{fmt_rate, if_octets, ip_num, traf_of};
use crate::sched::act_name;
use crate::theme::{
    c_blue, c_del, c_ok, c_warn, ctl_proc, cur_theme, draw_list, draw_logo_at, draw_sig,
    draw_text, edit_frame, fill, ink, lv_delete_all, lv_get_item_count, lv_get_item_text,
    lv_insert_col, lv_insert_item, lv_set_col_width, lv_set_item_text, lv_set_selected, make_fonts,
    make_tray_icon, mix, mix_width, round_rect, s, set_btn_kind, sr, style_list, tab_proc,
    text_mix, theme_title, BtnKind, CLR_NONE, LOGO_PLATE, THEMES, UI_RES,
};

use super::state::{
    ctl_hwnd, ctl_text, sel_nic, sel_sch, set_status, Ctl, CtlKind, FontSlot, Role,
    SchedWorkerCmd, MS,
};

pub(crate) unsafe fn tray_icon_update() {
    let (ld, lu, changed) = MS.with(|m| {
        let mut st = m.borrow_mut();
        let ld = st.act_d && st.ph;
        let lu = st.act_u && st.ph;
        let key = (if ld { 2 } else { 0 }) + (if lu { 1 } else { 0 });
        if key == st.last_key {
            (ld, lu, false)
        } else {
            st.last_key = key;
            (ld, lu, true)
        }
    });
    if !changed {
        return;
    }
    let ic = make_tray_icon(ld, lu);
    if ic.0 == 0 {
        return;
    }
    let (nid_copy, old_icon) = MS.with(|m| {
        let mut st = m.borrow_mut();
        st.nid.hIcon = ic;
        st.nid.uFlags |= NIF_ICON;
        let old = st.dyn_icon;
        st.dyn_icon = ic;
        (st.nid, old)
    });
    Shell_NotifyIconW(NIM_MODIFY, &nid_copy);
    if old_icon.0 != 0 {
        let _ = DestroyIcon(old_icon);
    }
}

pub(crate) unsafe fn traf_sample() {
    let list = MS.with(|m| m.borrow().list);
    let mut sd = 0.0f64;
    let mut su = 0.0f64;
    let mut updates: Vec<(i32, String, String)> = Vec::new();
    {
        let mut data = lock_app_data();
        let nics_snap: Vec<(usize, String, String)> = data
            .nics
            .iter()
            .enumerate()
            .map(|(i, n)| (i, n.guid.clone(), n.status.clone()))
            .collect();
        for (i, guid, status) in nics_snap {
            if guid.is_empty() || status == "已停用" {
                if let Some(t) = data.traf.get_mut(&guid) {
                    t.has = false;
                }
            } else if let Some((rx, tx)) = if_octets(&guid) {
                let now = GetTickCount64();
                let t = data.traf.entry(guid.clone()).or_default();
                if t.has && now > t.tick && rx >= t.rx && tx >= t.tx {
                    let dt = (now - t.tick) as f64 / 1000.0;
                    t.down = (rx - t.rx) as f64 / dt;
                    t.up = (tx - t.tx) as f64 / dt;
                } else {
                    t.down = 0.0;
                    t.up = 0.0;
                }
                t.rx = rx;
                t.tx = tx;
                t.tick = now;
                t.has = true;
            } else if let Some(t) = data.traf.get_mut(&guid) {
                t.has = false;
            }

            if let Some(tp) = traf_of(&data.traf, &data.nics[i]) {
                sd += tp.down;
                su += tp.up;
                updates.push((i as i32, fmt_rate(tp.down), fmt_rate(tp.up)));
            } else {
                updates.push((i as i32, String::new(), String::new()));
            }
        }
    }

    for (row, d, u) in updates {
        lv_set_item_text(list, row, 5, &d);
        lv_set_item_text(list, row, 6, &u);
    }

    let tip = format!("Nic Switch  下載 {}  上傳 {}", fmt_rate(sd), fmt_rate(su));
    let nid_to_update = MS.with(|m| {
        let mut st = m.borrow_mut();
        st.act_d = sd > 100.0;
        st.act_u = su > 100.0;
        let cur_tip = from_wide_slice(&st.nid.szTip);
        if tip != cur_tip {
            let w = to_wide(&tip);
            let n = w.len().min(st.nid.szTip.len());
            st.nid.szTip.fill(0);
            st.nid.szTip[..n].copy_from_slice(&w[..n]);
            if n == st.nid.szTip.len() {
                st.nid.szTip[n - 1] = 0;
            }
            st.nid.uFlags |= NIF_TIP;
            Some(st.nid)
        } else {
            None
        }
    });
    if let Some(nid) = nid_to_update {
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub(crate) fn sort_nics_vec(v: &mut [Nic]) {
    let (col, asc) = MS.with(|m| {
        let st = m.borrow();
        (st.sort_col, st.sort_asc)
    });
    if col < 0 {
        return;
    }
    let traf_snap = { lock_app_data().traf.clone() };
    v.sort_by(|a, b| {
        let ord = match col {
            0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            1 => a.nic_type.cmp(&b.nic_type),
            2 => a.status.cmp(&b.status),
            3 => a.sig_pct.cmp(&b.sig_pct),
            4 => ip_num(&a.ip).cmp(&ip_num(&b.ip)),
            5 | 6 => {
                let u = traf_of(&traf_snap, a)
                    .map(|t| if col == 5 { t.down } else { t.up })
                    .unwrap_or(-1.0);
                let vv = traf_of(&traf_snap, b)
                    .map(|t| if col == 5 { t.down } else { t.up })
                    .unwrap_or(-1.0);
                u.total_cmp(&vv)
            }
            _ => a.desc.to_lowercase().cmp(&b.desc.to_lowercase()),
        };
        if asc { ord } else { ord.reverse() }
    });
}

/// 就地更新網卡參數表：鍵與列數一致時僅更新變動值，保留捲軸位置
pub(crate) unsafe fn show_detail() {
    let dl = ctl_hwnd(ID_DETAIL);
    let sel = sel_nic();
    let d = {
        let data = lock_app_data();
        sel.and_then(|i| data.nics.get(i))
            .map(|n| n.detail.clone())
            .unwrap_or_else(|| "（點選上方網卡以查看網路參數）".to_string())
    };

    let mut rows: Vec<(String, String)> = Vec::new();
    for ln in d.split("\r\n") {
        if ln.is_empty() {
            continue;
        }
        if let Some((k, v)) = ln.split_once('：') {
            rows.push((k.to_string(), v.to_string()));
        } else {
            rows.push((String::new(), ln.to_string()));
        }
    }

    let cur_count = lv_get_item_count(dl) as usize;
    let mut same_shape = cur_count == rows.len();
    if same_shape {
        for (i, (k, _)) in rows.iter().enumerate() {
            if lv_get_item_text(dl, i as i32, 0) != *k {
                same_shape = false;
                break;
            }
        }
    }

    if same_shape {
        let mut changed = false;
        for (i, (_, v)) in rows.iter().enumerate() {
            if lv_get_item_text(dl, i as i32, 1) != *v {
                lv_set_item_text(dl, i as i32, 1, v);
                changed = true;
            }
        }
        if changed {
            InvalidateRect(dl, None, false);
        }
        return;
    }

    SendMessageW(dl, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    lv_delete_all(dl);
    for (i, (k, v)) in rows.iter().enumerate() {
        lv_insert_item(dl, i as i32, k);
        lv_set_item_text(dl, i as i32, 1, v);
    }
    SendMessageW(dl, WM_SETREDRAW, WPARAM(1), LPARAM(0));
    InvalidateRect(dl, None, false);
}

pub(crate) unsafe fn auto_cols() {
    const HD: [&str; 8] = ["網路卡名稱", "類型", "狀態", "訊號", "IPv4", "下載", "上傳", "說明"];
    let list = MS.with(|m| m.borrow().list);
    let dc = GetDC(list);
    let (font, bold, mono) = UI_RES.with(|u| {
        let u = u.borrow();
        (u.font, u.bold, u.mono)
    });
    let of = SelectObject(dc, HGDIOBJ(bold.0));
    let width = |f: HFONT, text: &str| -> i32 {
        if text.is_empty() {
            return 0;
        }
        SelectObject(dc, HGDIOBJ(f.0));
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
        sz.cx
    };
    let mut cols = [0i32; 8];
    for i in 0..8 {
        cols[i] = width(bold, HD[i]) + s(24);
    }
    let rate = width(mono, "999.99 MB/s");
    cols[5] = cols[5].max(rate);
    cols[6] = cols[6].max(rate);

    let nics = { lock_app_data().nics.clone() };
    for n in &nics {
        let texts: [Option<&str>; 8] = [
            Some(&n.name),
            Some(&n.nic_type),
            Some(&n.status),
            Some(&n.signal),
            Some(&n.ip),
            None,
            None,
            Some(&n.desc),
        ];
        for i in 0..8 {
            if let Some(t) = texts[i] {
                let w = if i == 3 {
                    mix_width(dc, t)
                } else {
                    width(if (4..=6).contains(&i) { mono } else { font }, t)
                };
                cols[i] = cols[i].max(w);
            }
        }
    }
    SelectObject(dc, of);
    ReleaseDC(list, dc);
    for (i, &w) in cols.iter().enumerate() {
        lv_set_col_width(list, i as i32, w + s(18));
    }
    MS.with(|m| m.borrow_mut().cols_sized = true);
}

unsafe fn update_nic_row(list: HWND, i: i32, n: &Nic, traf: &BTreeMap<String, Traf>) {
    lv_set_item_text(list, i, 1, &n.nic_type);
    lv_set_item_text(list, i, 2, &n.status);
    lv_set_item_text(list, i, 3, &n.signal);
    lv_set_item_text(list, i, 4, &n.ip);
    let (d, u) = match traf_of(traf, n) {
        Some(tp) => (fmt_rate(tp.down), fmt_rate(tp.up)),
        None => (String::new(), String::new()),
    };
    lv_set_item_text(list, i, 5, &d);
    lv_set_item_text(list, i, 6, &u);
    lv_set_item_text(list, i, 7, &n.desc);
}

pub(crate) unsafe fn repopulate(keep: &str, reset_cols: bool) {
    let list = MS.with(|m| m.borrow().list);
    let cb = ctl_hwnd(ID_S_NIC);
    let cur_cb = ctl_text(ID_S_NIC);
    SendMessageW(list, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    lv_delete_all(list);
    SendMessageW(cb, CB_RESETCONTENT, WPARAM(0), LPARAM(0));

    let (nics, traf) = {
        let data = lock_app_data();
        (data.nics.clone(), data.traf.clone())
    };
    let mut sel_idx: Option<usize> = None;
    for (i, n) in nics.iter().enumerate() {
        lv_insert_item(list, i as i32, &n.name);
        update_nic_row(list, i as i32, n, &traf);
        let nw = to_wide(&n.name);
        SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(nw.as_ptr() as isize));
        if n.name == keep {
            sel_idx = Some(i);
        }
    }
    let cur_w = to_wide(&cur_cb);
    let idx = SendMessageW(
        cb,
        CB_FINDSTRINGEXACT,
        WPARAM(usize::MAX),
        LPARAM(cur_w.as_ptr() as isize),
    )
    .0;
    let target = if idx >= 0 {
        idx as usize
    } else if nics.is_empty() {
        usize::MAX
    } else {
        0
    };
    SendMessageW(cb, CB_SETCURSEL, WPARAM(target), LPARAM(0));
    if let Some(si) = sel_idx {
        lv_set_selected(list, si);
    }
    let cols_sized = MS.with(|m| m.borrow().cols_sized);
    if reset_cols || !cols_sized {
        auto_cols();
    }
    SendMessageW(list, WM_SETREDRAW, WPARAM(1), LPARAM(0));
    InvalidateRect(list, None, false);
    show_detail();
}

pub(crate) unsafe fn apply_nics(mut v: Vec<Nic>, force: bool, reset_cols: bool) {
    let mut sig = String::new();
    for n in &v {
        sig.push_str(&format!("{}|{}|{}|{};", n.name, n.status, n.signal, n.detail));
    }
    let unchanged = MS.with(|m| {
        let mut st = m.borrow_mut();
        if !force && sig == st.sig {
            true
        } else {
            st.sig = sig;
            false
        }
    });
    if unchanged {
        return;
    }
    sort_nics_vec(&mut v);

    let cols_sized = MS.with(|m| m.borrow().cols_sized);
    let same_order = {
        let data = lock_app_data();
        !reset_cols
            && cols_sized
            && v.len() == data.nics.len()
            && v.iter().zip(data.nics.iter()).all(|(a, b)| a.name == b.name)
    };

    if same_order {
        let (nics, traf) = {
            let mut data = lock_app_data();
            data.nics = v;
            (data.nics.clone(), data.traf.clone())
        };
        let list = MS.with(|m| m.borrow().list);
        for (i, n) in nics.iter().enumerate() {
            update_nic_row(list, i as i32, n, &traf);
        }
        InvalidateRect(list, None, false);
        show_detail();
        return;
    }

    let keep = sel_nic()
        .and_then(|i| lock_app_data().nics.get(i).map(|n| n.name.clone()))
        .unwrap_or_default();
    lock_app_data().nics = v;
    repopulate(&keep, reset_cols || !cols_sized);
}

pub(crate) unsafe fn refresh_sched_list() {
    const DN: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
    let l = ctl_hwnd(ID_S_LIST);
    lv_delete_all(l);

    let (profs, scheds) = {
        let data = lock_app_data();
        (data.profs.clone(), data.scheds.clone())
    };
    let mut query_ids = Vec::new();
    for (i, e) in scheds.iter().enumerate() {
        let tm = format!("{:02}:{:02}", e.hh, e.mm);
        let pr = if e.action == 0 {
            cur_prof(&profs, e.prof).name
        } else {
            "-".to_string()
        };
        let md = if e.mode == 0 {
            "每日".to_string()
        } else {
            format!("每週 週{}", DN[e.day.rem_euclid(7) as usize])
        };
        lv_insert_item(l, i as i32, if e.en { "是" } else { "否" });
        lv_set_item_text(l, i as i32, 1, act_name(e.action));
        lv_set_item_text(l, i as i32, 2, &e.nic);
        lv_set_item_text(l, i as i32, 3, &pr);
        lv_set_item_text(l, i as i32, 4, &md);
        lv_set_item_text(l, i as i32, 5, &tm);
        lv_set_item_text(l, i as i32, 6, if e.en { "查詢中…" } else { "（未啟用）" });
        if e.en {
            query_ids.push(e.id);
        }
    }

    let (wnd, seq, tx) = MS.with(|m| {
        let mut st = m.borrow_mut();
        st.sched_seq = st.sched_seq.wrapping_add(1);
        (st.wnd.0, st.sched_seq, st.sched_tx.clone())
    });
    if !query_ids.is_empty() {
        if let Some(tx) = tx {
            let _ = tx.send(SchedWorkerCmd::QueryNext {
                wnd,
                seq,
                ids: query_ids,
            });
        }
    }
}

pub(crate) unsafe fn show_page(pg: i32) {
    let (wnd, ctls) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd, st.ctls.clone())
    });
    for c in &ctls {
        if c.pg >= 0 {
            ShowWindow(c.h, if c.pg == pg { SW_SHOW } else { SW_HIDE });
        }
    }
    InvalidateRect(wnd, None, false);
}

unsafe fn add_combo_items(id: i32, items: &[&str]) {
    let cb = ctl_hwnd(id);
    for s_txt in items {
        let w = to_wide(s_txt);
        SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
    }
}

pub(crate) unsafe fn refresh_prof_combos() {
    let profs = { lock_app_data().profs.clone() };
    for id in [ID_APPLYSEL, ID_P_SEL, ID_S_PROF] {
        let cb = ctl_hwnd(id);
        let cur = SendMessageW(cb, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        let sel = if cur < 0 {
            0
        } else {
            (cur as usize).min(profs.len().saturating_sub(1))
        };
        SendMessageW(cb, CB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for p in &profs {
            let w = to_wide(&p.name);
            SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
        }
        SendMessageW(cb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    }
}

pub(crate) unsafe fn load_prof_ui() {
    let idx = SendMessageW(ctl_hwnd(ID_P_SEL), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
    if idx < 0 {
        return;
    }
    let p = {
        let data = lock_app_data();
        cur_prof(&data.profs, idx as usize)
    };
    let set_t = |id: i32, v: &str| {
        let w = to_wide(v);
        let _ = SetWindowTextW(ctl_hwnd(id), PCWSTR(w.as_ptr()));
    };
    set_t(ID_P_NAME, &p.name);
    SendMessageW(
        ctl_hwnd(ID_P_DHCP),
        BM_SETCHECK,
        WPARAM(if p.dhcp { BST_CHECKED.0 as usize } else { 0 }),
        LPARAM(0),
    );
    set_t(ID_P_IP, &p.ip);
    set_t(ID_P_MASK, &p.mask);
    set_t(ID_P_GW, &p.gw);
    set_t(ID_P_DNS1, &p.dns1);
    set_t(ID_P_DNS2, &p.dns2);
    for id in ID_P_IP..=ID_P_DNS2 {
        let _ = EnableWindow(ctl_hwnd(id), !p.dhcp);
    }
}

pub(crate) unsafe fn load_sched_ui() {
    let Some(i) = sel_sch() else { return };
    let e = {
        let data = lock_app_data();
        let Some(x) = data.scheds.get(i) else { return };
        x.clone()
    };
    SendMessageW(ctl_hwnd(ID_S_ACT), CB_SETCURSEL, WPARAM(e.action as usize), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_PROF), CB_SETCURSEL, WPARAM(e.prof), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_MODE), CB_SETCURSEL, WPARAM(e.mode as usize), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_DAY), CB_SETCURSEL, WPARAM(e.day as usize), LPARAM(0));
    SendMessageW(
        ctl_hwnd(ID_S_EN),
        BM_SETCHECK,
        WPARAM(if e.en { BST_CHECKED.0 as usize } else { 0 }),
        LPARAM(0),
    );
    let _ = EnableWindow(ctl_hwnd(ID_S_DAY), e.mode == 1);
    let _ = EnableWindow(ctl_hwnd(ID_S_PROF), e.action == 0);
    let hh_w = to_wide(&e.hh.to_string());
    let mm_w = to_wide(&e.mm.to_string());
    let _ = SetWindowTextW(ctl_hwnd(ID_S_HH), PCWSTR(hh_w.as_ptr()));
    let _ = SetWindowTextW(ctl_hwnd(ID_S_MM), PCWSTR(mm_w.as_ptr()));
    let nic_w = to_wide(&e.nic);
    let c = SendMessageW(
        ctl_hwnd(ID_S_NIC),
        CB_FINDSTRINGEXACT,
        WPARAM(usize::MAX),
        LPARAM(nic_w.as_ptr() as isize),
    )
    .0;
    if c >= 0 {
        SendMessageW(ctl_hwnd(ID_S_NIC), CB_SETCURSEL, WPARAM(c as usize), LPARAM(0));
    }
}

/// 嚴格讀取並驗證排程表單（拒絕空白或非數字時／分）
pub(crate) unsafe fn read_sched_ui(e: &mut Sched) -> bool {
    let Some(hh) = parse_strict_uint(&ctl_text(ID_S_HH)) else {
        set_status("時間格式錯誤（請輸入 0–23 的小時數字）");
        return false;
    };
    let Some(mm) = parse_strict_uint(&ctl_text(ID_S_MM)) else {
        set_status("時間格式錯誤（請輸入 0–59 的分鐘數字）");
        return false;
    };
    if !(0..=23).contains(&hh) || !(0..=59).contains(&mm) {
        set_status("時間格式錯誤（範圍 00:00–23:59）");
        return false;
    }
    let nic = ctl_text(ID_S_NIC);
    if nic.is_empty() {
        set_status("請選擇網卡");
        return false;
    }
    e.nic = nic;
    e.action = (SendMessageW(ctl_hwnd(ID_S_ACT), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32).max(0);
    e.prof = (SendMessageW(ctl_hwnd(ID_S_PROF), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0).max(0) as usize;
    e.mode = (SendMessageW(ctl_hwnd(ID_S_MODE), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32).max(0);
    e.day = (SendMessageW(ctl_hwnd(ID_S_DAY), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32).max(0);
    e.hh = hh;
    e.mm = mm;
    e.en = SendMessageW(ctl_hwnd(ID_S_EN), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as u32
        == BST_CHECKED.0;
    true
}

#[allow(clippy::too_many_arguments)]
unsafe fn mk_ctl(
    pg: i32,
    cls: &str,
    txt: &str,
    mut st: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    role: Role,
    font: FontSlot,
) -> HWND {
    let mut kind = CtlKind::Plain;
    let mut sub: usize = 0;
    let lv_cls = String::from_utf16_lossy(WC_LISTVIEWW.as_wide());
    if cls.eq_ignore_ascii_case("EDIT") {
        kind = CtlKind::Edit;
        sub = 4;
        st &= !WS_BORDER.0;
    } else if cls.eq_ignore_ascii_case(&lv_cls) {
        kind = CtlKind::List;
        st = (st & !WS_BORDER.0) | LVS_SHAREIMAGELISTS;
    } else if cls.eq_ignore_ascii_case("COMBOBOX") {
        kind = CtlKind::Combo;
        sub = 3;
        st |= CBS_OWNERDRAWFIXED as u32 | CBS_HASSTRINGS as u32;
    } else if cls.eq_ignore_ascii_case("BUTTON") {
        sub = if (st & BS_TYPEMASK as u32) == BS_OWNERDRAW as u32 { 1 } else { 2 };
    }
    let wnd = MS.with(|m| m.borrow().wnd);
    let cls_w = to_wide(cls);
    let txt_w = to_wide(txt);
    let c = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls_w.as_ptr()),
        PCWSTR(txt_w.as_ptr()),
        WINDOW_STYLE(WS_CHILD.0 | st),
        s(x),
        s(y),
        s(w),
        s(h),
        wnd,
        HMENU(id as isize),
        HINSTANCE::default(),
        None,
    );
    if sub != 0 {
        let _ = SetWindowSubclass(c, Some(ctl_proc), sub, 0);
    }
    MS.with(|m| {
        m.borrow_mut().ctls.push(Ctl {
            h: c,
            pg,
            r: RECT { left: x, top: y, right: x + w, bottom: y + h },
            kind,
            font,
            role,
        });
    });
    c
}

unsafe fn lbl(pg: i32, t: &str, x: i32, y: i32, w: i32) {
    mk_ctl(pg, "STATIC", t, SS_LEFT.0 | SS_CENTERIMAGE.0, x, y, w, 32, 0, Role::Label, FontSlot::Normal);
}

unsafe fn btn(pg: i32, t: &str, x: i32, y: i32, w: i32, id: i32, kind: BtnKind) -> HWND {
    set_btn_kind(id, kind);
    mk_ctl(pg, "BUTTON", t, BS_OWNERDRAW as u32 | WS_TABSTOP.0, x, y, w, 32, id, Role::Text, FontSlot::Normal)
}

unsafe fn edt(pg: i32, x: i32, y: i32, w: i32, id: i32, font: FontSlot, extra_st: u32) -> HWND {
    mk_ctl(pg, "EDIT", "", ES_AUTOHSCROLL as u32 | WS_TABSTOP.0 | extra_st, x, y, w, 32, id, Role::Text, font)
}

unsafe fn cmb(pg: i32, x: i32, y: i32, w: i32, id: i32) -> HWND {
    mk_ctl(pg, "COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0 | WS_TABSTOP.0, x, y, w, 260, id, Role::Text, FontSlot::Normal)
}

unsafe fn place_ctl(c: &Ctl) {
    let mut r = sr(c.r);
    match c.kind {
        CtlKind::Edit => {
            let dc = GetDC(c.h);
            let of = SelectObject(dc, HGDIOBJ(c.font.resolve().0));
            let mut tm = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, of);
            ReleaseDC(c.h, dc);
            r.left += s(10);
            r.right -= s(10);
            r.top += (r.bottom - r.top - tm.tmHeight) / 2;
            r.bottom = r.top + tm.tmHeight;
        }
        CtlKind::List => {
            let p = s(4);
            r.left += p;
            r.top += p;
            r.right -= p;
            r.bottom -= p;
        }
        _ => {}
    }
    let _ = MoveWindow(c.h, r.left, r.top, r.right - r.left, r.bottom - r.top, true);
}

unsafe fn col_widths(id: i32, widths: &[i32]) {
    let h = ctl_hwnd(id);
    for (i, w) in widths.iter().enumerate() {
        lv_set_col_width(h, i as i32, s(*w));
    }
}

pub(crate) unsafe fn apply_dpi() {
    let (old_fonts, old_img) = UI_RES.with(|u| {
        let u = u.borrow();
        (
            [u.font, u.bold, u.font_big, u.head, u.title, u.mono, u.mono_b],
            u.row_img,
        )
    });
    make_fonts();
    let new_img = ImageList_Create(1, s(24), ILC_COLOR, 1, 1);
    UI_RES.with(|u| u.borrow_mut().row_img = new_img);

    let (tab, ctls) = MS.with(|m| {
        let st = m.borrow();
        (st.tab, st.ctls.clone())
    });
    let ui_font = UI_RES.with(|u| u.borrow().font);
    for c in &ctls {
        SendMessageW(c.h, WM_SETFONT, WPARAM(c.font.resolve().0 as usize), LPARAM(1));
        if c.kind == CtlKind::Combo {
            SendMessageW(c.h, CB_SETITEMHEIGHT, WPARAM(usize::MAX), LPARAM((s(32) - 6) as isize));
            SendMessageW(c.h, CB_SETITEMHEIGHT, WPARAM(0), LPARAM(s(28) as isize));
        }
        if c.kind == CtlKind::List {
            SendMessageW(c.h, LVM_SETIMAGELIST, WPARAM(LVSIL_SMALL as usize), LPARAM(new_img.0));
        }
        place_ctl(c);
    }
    SendMessageW(tab, WM_SETFONT, WPARAM(ui_font.0 as usize), LPARAM(1));
    let _ = MoveWindow(tab, s(12), s(50), s(776), s(36), true);
    SendMessageW(
        tab,
        TCM_SETITEMSIZE,
        WPARAM(0),
        LPARAM(((s(32) as usize) << 16 | (s(96) as usize)) as isize),
    );

    col_widths(ID_DETAIL, &[140, 585]);
    col_widths(ID_S_LIST, &[46, 76, 132, 96, 84, 56, 235]);
    col_widths(ID_HELP, &[150, 575]);
    MS.with(|m| m.borrow_mut().cols_sized = false);
    if !lock_app_data().nics.is_empty() {
        auto_cols();
    }
    for f in old_fonts {
        if f.0 != 0 {
            let _ = DeleteObject(f);
        }
    }
    if old_img.0 != 0 {
        let _ = ImageList_Destroy(old_img);
    }
}

pub(crate) unsafe fn apply_theme() {
    let t = cur_theme();
    UI_RES.with(|cell| {
        let mut u = cell.borrow_mut();
        if u.br_bg.0 != 0 {
            let _ = DeleteObject(u.br_bg);
        }
        if u.br_card.0 != 0 {
            let _ = DeleteObject(u.br_card);
        }
        u.br_bg = CreateSolidBrush(t.bg);
        u.br_card = CreateSolidBrush(t.card);
    });
    let theme_name = to_wide(if t.dark { "DarkMode_Explorer" } else { "Explorer" });
    let (wnd, ctls) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd, st.ctls.clone())
    });
    for c in &ctls {
        if c.kind == CtlKind::List {
            style_list(c.h);
        }
        if c.kind == CtlKind::Combo {
            let mut ci = COMBOBOXINFO {
                cbSize: std::mem::size_of::<COMBOBOXINFO>() as u32,
                ..Default::default()
            };
            if GetComboBoxInfo(c.h, &mut ci).is_ok() {
                let _ = SetWindowTheme(ci.hwndList, PCWSTR(theme_name.as_ptr()), PCWSTR::null());
            }
        }
    }
    theme_title(wnd);
    RedrawWindow(
        wnd,
        None,
        None,
        RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
    );
}

pub(crate) unsafe fn paint_main(dc: HDC, rc: RECT) {
    let t = cur_theme();
    fill(dc, rc, t.bg);
    let title_font = UI_RES.with(|u| u.borrow().title);
    draw_text(
        dc,
        "網卡切換工具",
        RECT { left: s(16), top: s(8), right: s(360), bottom: s(44) },
        title_font,
        t.text,
        DT_LEFT,
    );
    round_rect(
        dc,
        sr(RECT { left: 12, top: 92, right: 788, bottom: 580 }),
        s(10),
        t.card,
        t.border,
    );
    let (tab, ctls) = MS.with(|m| {
        let st = m.borrow();
        (st.tab, st.ctls.clone())
    });
    let page = SendMessageW(tab, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0 as i32;
    for c in &ctls {
        if c.pg != page {
            continue;
        }
        if c.kind == CtlKind::Edit {
            edit_frame(dc, sr(c.r), c.h);
        }
        if c.kind == CtlKind::List {
            round_rect(dc, sr(c.r), s(8), t.card, t.border);
        }
    }

    if page == 3 {
        let r = sr(RECT { left: 40, top: 210, right: 168, bottom: 338 });
        if t.dark {
            round_rect(dc, r, s(12), LOGO_PLATE, CLR_NONE);
        }
        let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        if let Ok(h) = LoadImageW(
            HINSTANCE(hmod.0),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            s(128),
            s(128),
            IMAGE_FLAGS(0),
        ) {
            let ic = HICON(h.0);
            let _ = DrawIconEx(
                dc,
                r.left,
                r.top,
                ic,
                s(128),
                s(128),
                0,
                HBRUSH::default(),
                DI_NORMAL,
            );
            let _ = DestroyIcon(ic);
        }
    }
    if page == 5 {
        draw_logo_at(dc, s(760), s(556));
    }
}

pub(crate) unsafe fn list_draw(nh: &NMHDR) -> LRESULT {
    let cd = &*(nh as *const NMHDR as *const NMLVCUSTOMDRAW);
    let id = nh.idFrom as i32;
    if id == ID_LIST {
        let (nics, traf) = {
            let data = lock_app_data();
            (data.nics.clone(), data.traf.clone())
        };
        return draw_list(cd, |row, col, _, r, dc, bk, k| {
            let Some(n) = nics.get(row) else { return false };
            if col == 2 {
                k.fg = if n.status == "已連線" {
                    ink(c_ok())
                } else if n.status == "未連線" {
                    ink(c_warn())
                } else {
                    cur_theme().sub
                };
            }
            if col == 3 {
                k.fg = ink(match n.sig_level {
                    1 => c_ok(),
                    2 => c_warn(),
                    _ => c_del(),
                });
                k.mono = true;
            }
            if col == 4 {
                k.mono = true;
            }
            if col == 5 || col == 6 {
                let dn = col == 5;
                let c = if dn { c_ok() } else { c_blue() };
                if let Some(tp) = traf_of(&traf, n) {
                    let bps = if dn { tp.down } else { tp.up };
                    let fr = ((1.0 + bps).log10() / 8.1).min(1.0);
                    let br = RECT {
                        left: r.left,
                        top: r.top + s(3),
                        right: r.left + ((r.right - r.left) as f64 * fr) as i32,
                        bottom: r.bottom - s(3),
                    };
                    fill(dc, br, mix(c, bk, 30));
                    let mut tr = r;
                    tr.left += s(4);
                    text_mix(dc, &fmt_rate(bps), tr, ink(c));
                }
                return true;
            }
            false
        });
    }
    if id == ID_DETAIL {
        let sel_sig = sel_nic().and_then(|i| lock_app_data().nics.get(i).map(|n| n.sig_level));
        let dl = ctl_hwnd(ID_DETAIL);
        return draw_list(cd, |row, col, text, r, dc, _, k| {
            if col == 0 {
                k.fg = cur_theme().sub;
                return false;
            }
            let key = lv_get_item_text(dl, row as i32, 0);
            if key == "訊號強度" {
                if let Some(lv) = sel_sig.filter(|&v| v > 0) {
                    draw_sig(dc, r, lv, text);
                    return true;
                }
            }
            k.mono = key != "說明" && key != "DNS 尾碼" && !key.contains("SSID");
            false
        });
    }
    if id == ID_S_LIST {
        return draw_list(cd, |_, col, _, _, _, _, k| {
            k.mono = col == 5 || col == 6;
            false
        });
    }
    draw_list(cd, |_, _, _, _, _, _, _| false)
}

/// 建立主視窗所有頁籤、控制項並填入初始選項
pub(crate) unsafe fn build_main_controls(h: HWND) {
    let tab_cls = String::from_utf16_lossy(WC_TABCONTROLW.as_wide());
    let tab_cls_w = to_wide(&tab_cls);
    let empty_w = to_wide("");
    let tab = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(tab_cls_w.as_ptr()),
        PCWSTR(empty_w.as_ptr()),
        WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | TCS_FIXEDWIDTH),
        s(12),
        s(50),
        s(776),
        s(36),
        h,
        HMENU(ID_TAB as isize),
        HINSTANCE::default(),
        None,
    );
    let _ = SetWindowSubclass(tab, Some(tab_proc), 1, 0);
    MS.with(|m| m.borrow_mut().tab = tab);
    for (i, tn) in ["網卡管理", "網路方案", "排程", "選項", "說明", "版權"]
        .iter()
        .enumerate()
    {
        let mut w_t = to_wide(tn);
        let mut ti = TCITEMW {
            mask: TCIF_TEXT,
            pszText: PWSTR(w_t.as_mut_ptr()),
            ..Default::default()
        };
        SendMessageW(tab, TCM_INSERTITEMW, WPARAM(i), LPARAM(&mut ti as *mut _ as isize));
    }

    // 標題列右上角：佈景主題
    mk_ctl(-1, "STATIC", "佈景主題", SS_LEFT.0 | SS_CENTERIMAGE.0 | WS_VISIBLE.0, 542, 10, 64, 32, 0, Role::Label, FontSlot::Normal);
    mk_ctl(-1, "COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0 | WS_TABSTOP.0 | WS_VISIBLE.0, 614, 10, 170, 260, ID_THEME, Role::Text, FontSlot::Normal);

    // page 0：網卡管理
    let lv_cls = String::from_utf16_lossy(WC_LISTVIEWW.as_wide());
    let list = mk_ctl(0, &lv_cls, "", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP.0, 24, 104, 752, 261, ID_LIST, Role::Text, FontSlot::Normal);
    MS.with(|m| m.borrow_mut().list = list);
    for (i, (cn, cw)) in [
        ("網路卡名稱", 110),
        ("類型", 50),
        ("狀態", 70),
        ("訊號", 150),
        ("IPv4", 125),
        ("下載", 95),
        ("上傳", 95),
        ("說明", 170),
    ]
    .iter()
    .enumerate()
    {
        lv_insert_col(list, i as i32, cn, s(*cw));
    }
    lbl(0, "套用方案：", 24, 375, 76);
    cmb(0, 102, 375, 170, ID_APPLYSEL);
    btn(0, "套用方案", 284, 375, 110, ID_BTN_APPLY, BtnKind::Primary);
    btn(0, "啟用網卡", 404, 375, 110, ID_BTN_ENABLE, BtnKind::Ok);
    btn(0, "停用網卡", 524, 375, 110, ID_BTN_DISABLE, BtnKind::Del);
    btn(0, "重新整理", 666, 375, 110, ID_BTN_REFRESH, BtnKind::Slate);
    mk_ctl(0, "STATIC", "網卡參數", SS_LEFT.0 | SS_CENTERIMAGE.0, 24, 413, 200, 26, 0, Role::Text, FontSlot::Head);
    let dl = mk_ctl(0, &lv_cls, "", LVS_REPORT | LVS_SINGLESEL, 24, 441, 752, 127, ID_DETAIL, Role::Text, FontSlot::Normal);
    lv_insert_col(dl, 0, "項目", s(140));
    lv_insert_col(dl, 1, "內容", s(585));

    // page 1：網路方案
    lbl(1, "選擇方案：", 40, 116, 120);
    cmb(1, 170, 116, 240, ID_P_SEL);
    btn(1, "新增方案", 424, 116, 100, ID_P_ADD, BtnKind::Primary);
    btn(1, "刪除方案", 534, 116, 100, ID_P_DEL, BtnKind::Del);
    lbl(1, "方案名稱：", 40, 156, 120);
    edt(1, 170, 156, 240, ID_P_NAME, FontSlot::Normal, 0);
    mk_ctl(1, "BUTTON", "使用 DHCP（自動取得）", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 170, 196, 260, 32, ID_P_DHCP, Role::Text, FontSlot::Normal);
    lbl(1, "IP 位址：", 40, 236, 120);
    edt(1, 170, 236, 240, ID_P_IP, FontSlot::Mono, 0);
    lbl(1, "子網路遮罩：", 40, 276, 120);
    edt(1, 170, 276, 240, ID_P_MASK, FontSlot::Mono, 0);
    lbl(1, "預設閘道：", 40, 316, 120);
    edt(1, 170, 316, 240, ID_P_GW, FontSlot::Mono, 0);
    lbl(1, "慣用 DNS：", 40, 356, 120);
    edt(1, 170, 356, 240, ID_P_DNS1, FontSlot::Mono, 0);
    lbl(1, "其他 DNS：", 40, 396, 120);
    edt(1, 170, 396, 240, ID_P_DNS2, FontSlot::Mono, 0);
    btn(1, "儲存方案", 170, 440, 120, ID_P_SAVE, BtnKind::Ok);

    // page 2：排程
    let sl = mk_ctl(2, &lv_cls, "", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP.0, 24, 104, 752, 262, ID_S_LIST, Role::Text, FontSlot::Normal);
    for (i, sn) in [
        "啟用",
        "動作",
        "網卡",
        "方案",
        "週期",
        "時間",
        "下次執行（Windows 工作排程器）",
    ]
    .iter()
    .enumerate()
    {
        lv_insert_col(sl, i as i32, sn, s(80));
    }
    lbl(2, "動作：", 24, 378, 44);
    cmb(2, 68, 378, 130, ID_S_ACT);
    lbl(2, "網卡：", 212, 378, 44);
    cmb(2, 256, 378, 240, ID_S_NIC);
    lbl(2, "方案：", 510, 378, 44);
    cmb(2, 554, 378, 222, ID_S_PROF);
    lbl(2, "週期：", 24, 420, 44);
    cmb(2, 68, 420, 100, ID_S_MODE);
    lbl(2, "星期：", 182, 420, 44);
    cmb(2, 226, 420, 100, ID_S_DAY);
    lbl(2, "時間：", 340, 420, 44);
    edt(2, 384, 420, 50, ID_S_HH, FontSlot::Mono, ES_NUMBER as u32);
    lbl(2, ":", 438, 420, 10);
    edt(2, 450, 420, 50, ID_S_MM, FontSlot::Mono, ES_NUMBER as u32);
    mk_ctl(2, "BUTTON", "啟用此排程", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 524, 420, 160, 32, ID_S_EN, Role::Text, FontSlot::Normal);
    btn(2, "確定新增", 24, 464, 110, ID_S_ADD, BtnKind::Ok);
    btn(2, "確定修改", 144, 464, 110, ID_S_UPD, BtnKind::Warn);
    btn(2, "刪除", 264, 464, 110, ID_S_DEL, BtnKind::Del);
    mk_ctl(2, "STATIC", "排程交由 Windows 工作排程器執行（工作名稱 \\NicSwitch\\Sched_編號），程式不需常駐；電腦睡眠或關機而錯過時，會在開機或喚醒後補跑。", SS_LEFT.0, 24, 508, 752, 48, 0, Role::Label, FontSlot::Normal);

    // page 3：選項
    mk_ctl(3, "BUTTON", "隨 Windows 開機自動啟動（啟動後隱藏至系統匣）", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 40, 116, 500, 28, ID_O_AUTO, Role::Text, FontSlot::Normal);
    lbl(3, "版本：", 40, 160, 60);
    mk_ctl(3, "STATIC", APP_VER, SS_LEFT.0 | SS_CENTERIMAGE.0, 100, 160, 300, 32, 0, Role::Text, FontSlot::MonoB);

    // page 4：說明
    let hl = mk_ctl(4, &lv_cls, "", LVS_REPORT | LVS_SINGLESEL, 24, 104, 752, 464, ID_HELP, Role::Text, FontSlot::Normal);
    lv_insert_col(hl, 0, "項目", s(150));
    lv_insert_col(hl, 1, "說明", s(575));
    let help_rows = [
        ("已連線（綠）", "網卡已啟用，且已連上網路"),
        ("未連線（橘）", "網卡已啟用，但沒連上網路（網路線拔除、未連上 Wi-Fi）"),
        ("已停用（灰）", "網卡在 Windows 被停用，可按「啟用網卡」恢復"),
        ("訊號：優（綠）", "網卡參數表三角 3 格全亮，訊號品質 70% 以上"),
        ("訊號：良（橘）", "三角 2 格亮，訊號品質 40%–69%"),
        ("訊號：劣（紅）", "三角 1 格亮，訊號品質低於 40%"),
        ("訊號顯示條件", "僅無線網卡且已連線；其他情況留白"),
        ("訊號百分比", "Windows 回報的訊號品質（0–100）"),
        ("無線網卡參數", "選取無線網卡，網卡參數會顯示 SSID 與訊號強度（含三角形）"),
        ("雙擊網卡", "已停用的啟用；有線網卡停用；已啟用的無線網卡開啟 Wi-Fi 視窗"),
        ("連接 Wi-Fi", "雙擊無線網卡：掃描附近網路並連線；已儲存的免密碼，新網路輸入密碼"),
        ("Wi-Fi 狀態", "已連線（綠）、已儲存（藍）、未儲存（橘，第一次連線）"),
        ("流量欄", "下載（綠）、上傳（藍）每秒更新，長條為對數刻度"),
        ("系統匣燈號", "圖示底部左格＝下載、右格＝上傳；有流量時閃爍，滑鼠移上去看總速度"),
        ("排序", "點欄位標題排序，再點一次切換遞增／遞減"),
        ("自動更新", "清單每 3 秒於背景更新；插拔網卡會自動反映並保留欄寬與捲軸"),
        ("網卡清單", "與 Windows「網路連線」資料夾一致"),
        ("排程", "由 Windows 工作排程器執行（\\NicSwitch\\Sched_編號），程式不需常駐"),
        ("排程動作", "套用方案、啟用網卡、停用網卡；可建立多筆，每日或每週"),
        ("錯過排程", "睡眠或關機而錯過時，開機或喚醒後補跑；結果記於 nic-switch_x64.log"),
        ("開機啟動", "透過 Windows 工作排程器（\\NicSwitch\\AutoStart）登入時提權靜默啟動"),
        ("設定檔", "與 exe 同資料夾的 nic-switch_x64.xml"),
        ("佈景主題", "右上角下拉選單切換 10 組配色，立即生效並記錄於設定檔"),
    ];
    for (r, (k, v)) in help_rows.iter().enumerate() {
        lv_insert_item(hl, r as i32, k);
        lv_set_item_text(hl, r as i32, 1, v);
    }

    // page 5：版權
    mk_ctl(5, "STATIC", "使用說明：", SS_LEFT.0, 40, 116, 92, 26, 0, Role::Label, FontSlot::FontBig);
    mk_ctl(5, "STATIC", "所有檔案依 MIT License 自由使用、修改與散佈。", SS_LEFT.0, 134, 116, 600, 26, 0, Role::Text, FontSlot::FontBig);
    mk_ctl(5, "STATIC", "歡迎用於推廣下列網站，形式不限。", SS_LEFT.0, 134, 140, 600, 26, 0, Role::Text, FontSlot::FontBig);
    mk_ctl(5, "SysLink", "<a href=\"https://web.ija.one\">https://web.ija.one</a>", WS_TABSTOP.0, 134, 164, 600, 26, 993, Role::Text, FontSlot::FontBig);
    mk_ctl(5, "STATIC", "專案網址：", SS_LEFT.0, 40, 210, 92, 26, 0, Role::Label, FontSlot::FontBig);
    mk_ctl(5, "SysLink", "<a href=\"https://github.com/mybobtw\">https://github.com/mybobtw</a>", WS_TABSTOP.0, 134, 210, 600, 26, 991, Role::Text, FontSlot::FontBig);
    mk_ctl(5, "STATIC", "開源授權：", SS_LEFT.0, 40, 250, 92, 26, 0, Role::Label, FontSlot::FontBig);
    mk_ctl(5, "SysLink", "<a href=\"https://github.com/mybobtw/nic-switch_x64/blob/main/LICENSE\">MIT License</a>，Copyright (c) 2026 mybobtw", WS_TABSTOP.0, 134, 250, 600, 26, 992, Role::Text, FontSlot::FontBig);

    let status = mk_ctl(-1, "STATIC", "正在載入網卡清單…", SS_LEFT.0 | SS_CENTERIMAGE.0 | WS_VISIBLE.0, 16, 586, 768, 24, ID_STATUS, Role::Text, FontSlot::Normal);
    MS.with(|m| m.borrow_mut().status = status);

    for th in THEMES {
        let tw = to_wide(th.name);
        SendMessageW(ctl_hwnd(ID_THEME), CB_ADDSTRING, WPARAM(0), LPARAM(tw.as_ptr() as isize));
    }
    let theme_idx = lock_app_data().theme_idx;
    SendMessageW(ctl_hwnd(ID_THEME), CB_SETCURSEL, WPARAM(theme_idx), LPARAM(0));

    apply_dpi();
    add_combo_items(ID_S_ACT, &["套用方案", "啟用網卡", "停用網卡"]);
    add_combo_items(ID_S_MODE, &["每日", "每週"]);
    add_combo_items(ID_S_DAY, &["週日", "週一", "週二", "週三", "週四", "週五", "週六"]);
    refresh_prof_combos();
    SendMessageW(ctl_hwnd(ID_P_SEL), CB_SETCURSEL, WPARAM(0), LPARAM(0));
    load_prof_ui();
    SendMessageW(ctl_hwnd(ID_S_ACT), CB_SETCURSEL, WPARAM(0), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_MODE), CB_SETCURSEL, WPARAM(0), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_DAY), CB_SETCURSEL, WPARAM(1), LPARAM(0));
    SendMessageW(ctl_hwnd(ID_S_EN), BM_SETCHECK, WPARAM(BST_CHECKED.0 as usize), LPARAM(0));
    let _ = SetWindowTextW(ctl_hwnd(ID_S_HH), PCWSTR(to_wide("8").as_ptr()));
    let _ = SetWindowTextW(ctl_hwnd(ID_S_MM), PCWSTR(to_wide("0").as_ptr()));
    let _ = EnableWindow(ctl_hwnd(ID_S_DAY), false);
    show_detail();
    refresh_sched_list();
    show_page(0);
}
