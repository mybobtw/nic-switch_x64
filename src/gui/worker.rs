// 背景工作執行緒與非同步任務派發（統一透過 mpsc::Sender<UiEvent> + WM_APP_DRAIN 通知 UI）

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::common::{
    lock_app_data, Prof, Sched, ID_BTN_APPLY, ID_BTN_ENABLE, WM_APP_DRAIN,
};
use crate::config::{auto_get, auto_set, cur_prof};
use crate::net::{apply_profile, enum_nics, set_nic_admin};
use crate::sched::{task_delete, task_next_run, task_sync_with_name};

use super::state::{
    set_autostart_busy, set_nic_op_busy, set_sched_op_busy, set_status, SchedOpKind,
    SchedWorkerCmd, UiEvent, MS,
};

fn emit_ui_event(wnd: isize, closing: &AtomicBool, tx: &mpsc::Sender<UiEvent>, ev: UiEvent) {
    if !closing.load(Ordering::Relaxed) && tx.send(ev).is_ok() {
        unsafe {
            let _ = PostMessageW(HWND(wnd), WM_APP_DRAIN, WPARAM(0), LPARAM(0));
        }
    }
}

pub(crate) fn start_sched_worker(
    closing: Arc<AtomicBool>,
    ui_tx: mpsc::Sender<UiEvent>,
) -> mpsc::Sender<SchedWorkerCmd> {
    let (tx, rx) = mpsc::channel::<SchedWorkerCmd>();
    thread::spawn(move || {
        while let Ok(cmd) = rx.recv() {
            if closing.load(Ordering::Relaxed) {
                break;
            }
            match cmd {
                SchedWorkerCmd::QueryNext { wnd, seq, ids } => {
                    let mut next_runs = BTreeMap::new();
                    for id in ids {
                        if closing.load(Ordering::Relaxed) {
                            break;
                        }
                        next_runs.insert(id, task_next_run(id));
                    }
                    emit_ui_event(
                        wnd,
                        &closing,
                        &ui_tx,
                        UiEvent::SchedNext { seq, next_runs },
                    );
                }
                SchedWorkerCmd::Op {
                    wnd,
                    kind,
                    e,
                    prof_name,
                    select_idx,
                } => {
                    let (ok, next_run) = match kind {
                        SchedOpKind::Del => {
                            task_delete(e.id);
                            (true, String::new())
                        }
                        SchedOpKind::Add | SchedOpKind::Upd => {
                            let ok = task_sync_with_name(&e, &prof_name);
                            let nr = if ok && e.en && !closing.load(Ordering::Relaxed) {
                                task_next_run(e.id)
                            } else {
                                String::new()
                            };
                            (ok, nr)
                        }
                    };
                    emit_ui_event(
                        wnd,
                        &closing,
                        &ui_tx,
                        UiEvent::SchedOpDone {
                            kind,
                            en: e.en,
                            ok,
                            select_idx,
                            next_run,
                        },
                    );
                }
                SchedWorkerCmd::ProfSync {
                    wnd,
                    items,
                    base_msg,
                } => {
                    let mut fail_count = 0usize;
                    for (e, pname) in items {
                        if closing.load(Ordering::Relaxed) {
                            break;
                        }
                        if !task_sync_with_name(&e, &pname) {
                            fail_count += 1;
                        }
                    }
                    emit_ui_event(
                        wnd,
                        &closing,
                        &ui_tx,
                        UiEvent::ProfSyncDone {
                            fail_count,
                            base_msg,
                        },
                    );
                }
                SchedWorkerCmd::QueryAutoStart { wnd } => {
                    let enabled = auto_get();
                    emit_ui_event(wnd, &closing, &ui_tx, UiEvent::AutoStartQueried { enabled });
                }
                SchedWorkerCmd::SetAutoStart { wnd, want } => {
                    let ok = auto_set(want);
                    let actual = if ok { want } else { auto_get() };
                    emit_ui_event(
                        wnd,
                        &closing,
                        &ui_tx,
                        UiEvent::AutoStartSet { want, ok, actual },
                    );
                }
            }
        }
    });
    tx
}

pub(crate) fn refresh_nics_async(force: bool, show_status: bool, reset_cols: bool) {
    let launch = MS.with(|m| {
        let mut st = m.borrow_mut();
        if st.poll_busy {
            st.poll_pending = true;
            st.poll_pending_force |= force;
            st.poll_pending_status |= show_status;
            st.poll_pending_cols |= reset_cols;
            None
        } else {
            let ui_tx = st.ui_tx.clone()?;
            st.poll_busy = true;
            Some((st.wnd.0, st.closing.clone(), ui_tx))
        }
    });
    let Some((wnd, closing, ui_tx)) = launch else {
        return;
    };
    thread::spawn(move || unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let nics = enum_nics();
        if hr.is_ok() {
            CoUninitialize();
        }
        emit_ui_event(
            wnd,
            &closing,
            &ui_tx,
            UiEvent::NicsReady {
                nics,
                force,
                show_status,
                reset_cols,
            },
        );
    });
}

pub(crate) unsafe fn run_nic_op_async(btn_id: i32, nic_name: String, prof: Prof) {
    if MS.with(|m| m.borrow().op_busy) {
        return;
    }
    let Some((wnd, closing, ui_tx)) = MS.with(|m| {
        let st = m.borrow();
        st.ui_tx
            .clone()
            .map(|tx| (st.wnd.0, st.closing.clone(), tx))
    }) else {
        return;
    };
    set_nic_op_busy(true);
    let label = match btn_id {
        ID_BTN_APPLY => format!("正在套用方案至 {nic_name}…"),
        ID_BTN_ENABLE => format!("正在啟用 {nic_name}…"),
        _ => format!("正在停用 {nic_name}…"),
    };
    set_status(&label);

    thread::spawn(move || {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let msg = if btn_id == ID_BTN_APPLY {
            apply_profile(&nic_name, &prof).1
        } else {
            set_nic_admin(&nic_name, btn_id == ID_BTN_ENABLE).1
        };
        for _ in 0..8 {
            if closing.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let nics = if closing.load(Ordering::Relaxed) {
            Vec::new()
        } else {
            enum_nics()
        };
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        emit_ui_event(wnd, &closing, &ui_tx, UiEvent::OpDone { msg, nics });
    });
}

pub(crate) unsafe fn run_sched_op_async(
    kind: SchedOpKind,
    e: Sched,
    prof_name: String,
    select_idx: Option<usize>,
) {
    set_sched_op_busy(true);
    set_status("正在更新工作排程器…");
    let (wnd, tx) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd.0, st.sched_tx.clone())
    });
    if let Some(tx) = tx {
        let _ = tx.send(SchedWorkerCmd::Op {
            wnd,
            kind,
            e,
            prof_name,
            select_idx,
        });
    }
}

pub(crate) unsafe fn sync_prof_tasks_async(prof_idx: Option<usize>, base_msg: String) {
    let items: Vec<(Sched, String)> = {
        let data = lock_app_data();
        data.scheds
            .iter()
            .filter(|e| e.en && e.action == 0 && prof_idx.is_none_or(|idx| e.prof == idx))
            .map(|e| (e.clone(), cur_prof(&data.profs, e.prof).name))
            .collect()
    };
    if items.is_empty() {
        set_status(&base_msg);
        return;
    }
    set_sched_op_busy(true);
    set_status(&format!("{base_msg}（正在同步工作排程器…）"));
    let (wnd, tx) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd.0, st.sched_tx.clone())
    });
    if let Some(tx) = tx {
        let _ = tx.send(SchedWorkerCmd::ProfSync {
            wnd,
            items,
            base_msg,
        });
    }
}

pub(crate) unsafe fn query_autostart_async() {
    set_autostart_busy(true);
    let (wnd, tx) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd.0, st.sched_tx.clone())
    });
    if let Some(tx) = tx {
        let _ = tx.send(SchedWorkerCmd::QueryAutoStart { wnd });
    }
}

pub(crate) unsafe fn set_autostart_async(want: bool) {
    if MS.with(|m| m.borrow().autostart_busy) {
        return;
    }
    set_autostart_busy(true);
    set_status(if want {
        "正在設定開機自動啟動…"
    } else {
        "正在關閉開機自動啟動…"
    });
    let (wnd, tx) = MS.with(|m| {
        let st = m.borrow();
        (st.wnd.0, st.sched_tx.clone())
    });
    if let Some(tx) = tx {
        let _ = tx.send(SchedWorkerCmd::SetAutoStart { wnd, want });
    }
}
