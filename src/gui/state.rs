// GUI 執行緒區域狀態、共用型別、非同步事件定義與控制項輔助函式

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::NOTIFYICONDATAW;
use windows::Win32::UI::WindowsAndMessaging::{
    FlashWindowEx, GetDlgItem, GetWindowRect, GetWindowTextW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, FLASHWINFO, FLASHW_ALL, HICON, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_RESTORE, SW_SHOW,
};

use crate::common::{
    to_wide, Nic, Sched, ID_BTN_APPLY, ID_BTN_DISABLE, ID_BTN_ENABLE, ID_O_AUTO, ID_P_DEL,
    ID_P_SAVE, ID_S_ADD, ID_S_DEL, ID_S_LIST, ID_S_UPD,
};
use crate::theme::{lv_get_selected, UI_RES};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CtlKind {
    Plain,
    Edit,
    List,
    Combo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Label,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FontSlot {
    Normal,
    FontBig,
    Head,
    Mono,
    MonoB,
}

impl FontSlot {
    pub(crate) fn resolve(self) -> HFONT {
        UI_RES.with(|u| {
            let u = u.borrow();
            match self {
                FontSlot::Normal => u.font,
                FontSlot::FontBig => u.font_big,
                FontSlot::Head => u.head,
                FontSlot::Mono => u.mono,
                FontSlot::MonoB => u.mono_b,
            }
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ctl {
    pub(crate) h: HWND,
    pub(crate) pg: i32, // -1 表示所有頁籤皆顯示
    pub(crate) r: RECT, // 96 DPI 邏輯座標
    pub(crate) kind: CtlKind,
    pub(crate) font: FontSlot,
    pub(crate) role: Role,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SchedOpKind {
    Add,
    Upd,
    Del,
}

/// 全部背景執行緒傳回 UI 主執行緒的強型別事件（經由 mpsc 傳遞，無裸指標生命週期風險）
pub(crate) enum UiEvent {
    NicsReady {
        nics: Vec<Nic>,
        force: bool,
        show_status: bool,
        reset_cols: bool,
    },
    OpDone {
        msg: String,
        nics: Vec<Nic>,
    },
    SchedNext {
        seq: u32,
        next_runs: BTreeMap<i32, String>,
    },
    SchedOpDone {
        kind: SchedOpKind,
        en: bool,
        ok: bool,
        select_idx: Option<usize>,
        next_run: String,
    },
    ProfSyncDone {
        fail_count: usize,
        base_msg: String,
    },
    AutoStartQueried {
        enabled: bool,
    },
    AutoStartSet {
        want: bool,
        ok: bool,
        actual: bool,
    },
}

/// 單一循序工作排程器背景指令（涵蓋排程 CRUD、方案同步與開機自動啟動）
pub(crate) enum SchedWorkerCmd {
    QueryNext {
        wnd: isize,
        seq: u32,
        ids: Vec<i32>,
    },
    Op {
        wnd: isize,
        kind: SchedOpKind,
        e: Sched,
        prof_name: String,
        select_idx: Option<usize>,
    },
    ProfSync {
        wnd: isize,
        items: Vec<(Sched, String)>,
        base_msg: String,
    },
    QueryAutoStart {
        wnd: isize,
    },
    SetAutoStart {
        wnd: isize,
        want: bool,
    },
}

pub(crate) struct MainState {
    pub(crate) wnd: HWND,
    pub(crate) tab: HWND,
    pub(crate) list: HWND,
    pub(crate) status: HWND,
    pub(crate) nid: NOTIFYICONDATAW,
    pub(crate) ctls: Vec<Ctl>,
    pub(crate) sort_col: i32,
    pub(crate) sort_asc: bool,
    pub(crate) cols_sized: bool,
    pub(crate) sig: String,
    pub(crate) act_d: bool,
    pub(crate) act_u: bool,
    pub(crate) ph: bool,
    pub(crate) dyn_icon: HICON,
    pub(crate) last_key: i32,
    pub(crate) closing: Arc<AtomicBool>,
    pub(crate) poll_busy: bool,
    pub(crate) poll_pending: bool,
    pub(crate) poll_pending_force: bool,
    pub(crate) poll_pending_status: bool,
    pub(crate) poll_pending_cols: bool,
    pub(crate) op_busy: bool,
    pub(crate) sched_op_busy: bool,
    pub(crate) autostart_busy: bool,
    pub(crate) sched_seq: u32,
    pub(crate) sched_tx: Option<mpsc::Sender<SchedWorkerCmd>>,
    pub(crate) ui_tx: Option<mpsc::Sender<UiEvent>>,
    pub(crate) ui_rx: Option<mpsc::Receiver<UiEvent>>,
}

impl Default for MainState {
    fn default() -> Self {
        Self {
            wnd: HWND::default(),
            tab: HWND::default(),
            list: HWND::default(),
            status: HWND::default(),
            nid: NOTIFYICONDATAW::default(),
            ctls: Vec::new(),
            sort_col: -1,
            sort_asc: true,
            cols_sized: false,
            sig: String::new(),
            act_d: false,
            act_u: false,
            ph: false,
            dyn_icon: HICON::default(),
            last_key: -1,
            closing: Arc::new(AtomicBool::new(false)),
            poll_busy: false,
            poll_pending: false,
            poll_pending_force: false,
            poll_pending_status: false,
            poll_pending_cols: false,
            op_busy: false,
            sched_op_busy: false,
            autostart_busy: false,
            sched_seq: 0,
            sched_tx: None,
            ui_tx: None,
            ui_rx: None,
        }
    }
}

thread_local! {
    pub(crate) static MS: RefCell<MainState> = RefCell::new(MainState::default());
}

pub(crate) unsafe fn ctl_hwnd(id: i32) -> HWND {
    let wnd = MS.with(|m| m.borrow().wnd);
    GetDlgItem(wnd, id)
}

pub(crate) unsafe fn ctl_text(id: i32) -> String {
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(ctl_hwnd(id), &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

pub(crate) unsafe fn set_status(s_txt: &str) {
    let st = MS.with(|m| m.borrow().status);
    if st.0 != 0 {
        let w = to_wide(s_txt);
        let _ = SetWindowTextW(st, PCWSTR(w.as_ptr()));
    }
}

pub(crate) unsafe fn sel_nic() -> Option<usize> {
    let list = MS.with(|m| m.borrow().list);
    lv_get_selected(list)
}

pub(crate) unsafe fn sel_sch() -> Option<usize> {
    lv_get_selected(ctl_hwnd(ID_S_LIST))
}

pub(crate) unsafe fn set_nic_op_busy(busy: bool) {
    MS.with(|m| m.borrow_mut().op_busy = busy);
    for id in [ID_BTN_APPLY, ID_BTN_ENABLE, ID_BTN_DISABLE] {
        let _ = EnableWindow(ctl_hwnd(id), !busy);
    }
}

pub(crate) unsafe fn set_sched_op_busy(busy: bool) {
    MS.with(|m| m.borrow_mut().sched_op_busy = busy);
    for id in [ID_S_ADD, ID_S_UPD, ID_S_DEL, ID_P_SAVE, ID_P_DEL] {
        let _ = EnableWindow(ctl_hwnd(id), !busy);
    }
}

pub(crate) unsafe fn set_autostart_busy(busy: bool) {
    MS.with(|m| m.borrow_mut().autostart_busy = busy);
    let _ = EnableWindow(ctl_hwnd(ID_O_AUTO), !busy);
}

pub(crate) unsafe fn to_tray() {
    let wnd = MS.with(|m| m.borrow().wnd);
    ShowWindow(wnd, SW_HIDE);
}

pub(crate) unsafe fn from_tray() {
    let wnd = MS.with(|m| m.borrow().wnd);
    ShowWindow(wnd, SW_RESTORE);
    ShowWindow(wnd, SW_SHOW);
    SetForegroundWindow(wnd);
}

pub(crate) unsafe fn bring_out() {
    from_tray();
    let wnd = MS.with(|m| m.borrow().wnd);
    let mut r = RECT::default();
    let _ = GetWindowRect(wnd, &mut r);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(MonitorFromWindow(wnd, MONITOR_DEFAULTTONEAREST), &mut mi);
    let x = (mi.rcWork.left + mi.rcWork.right - (r.right - r.left)) / 2;
    let y = (mi.rcWork.top + mi.rcWork.bottom - (r.bottom - r.top)) / 2;
    let _ = SetWindowPos(wnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE);
    let _ = SetWindowPos(wnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    let fi = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd: wnd,
        dwFlags: FLASHW_ALL,
        uCount: 5,
        dwTimeout: 0,
    };
    let _ = FlashWindowEx(&fi);
}
