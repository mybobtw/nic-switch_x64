// Windows 工作排程器（schtasks.exe）整合、排程防重複檢查與 --run-schedule 執行入口

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::common::{current_exe_path, lock_app_data, xml_escape, Sched};
use crate::config::{append_log, cur_prof};
use crate::net::{apply_profile, run_exe, run_exe_capture, set_nic_admin, sys_exe};

static TASK_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn act_name(a: i32) -> &'static str {
    match a {
        1 => "啟用網卡",
        2 => "停用網卡",
        _ => "套用方案",
    }
}

pub fn task_name(id: i32) -> String {
    format!(r"\NicSwitch\Sched_{id}")
}

pub fn task_delete(id: i32) {
    let _ = run_exe(
        &sys_exe("schtasks.exe"),
        &format!("/Delete /TN \"{}\" /F", task_name(id)),
    );
}

/// 查詢 Windows 工作排程器中該工作的「下次執行」時間；未建立回傳「未建立」（10 秒逾時保護）
pub fn task_next_run(id: i32) -> String {
    let (ec, out) = run_exe_capture(
        &sys_exe("schtasks.exe"),
        &format!("/Query /FO CSV /NH /TN \"{}\"", task_name(id)),
        10_000,
    );
    if ec != 0 {
        return "未建立".to_string();
    }
    let Some(a) = out.find("\",\"") else {
        return "?".to_string();
    };
    let rest = &out[a + 3..];
    let Some(e) = rest.find("\",\"") else {
        return "?".to_string();
    };
    let t = &rest[..e];
    if t == "N/A" || t == "不適用" {
        "-".to_string()
    } else {
        t.to_string()
    }
}

/// 建立或覆寫 Windows 工作排程器任務（使用唯一暫存檔名避免多執行緒碰撞）
pub fn task_create_with_name(e: &Sched, prof_name: &str) -> bool {
    const DN: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let exe = current_exe_path();
    let user = std::env::var("USERNAME").unwrap_or_default();
    let dom = std::env::var("USERDOMAIN").unwrap_or_default();
    let user_id = if dom.is_empty() {
        user
    } else {
        format!("{dom}\\{user}")
    };
    let hh = e.hh.clamp(0, 23);
    let mm = e.mm.clamp(0, 59);
    let day = e.day.rem_euclid(7) as usize;
    let tm = format!("2026-01-01T{hh:02}:{mm:02}:00");
    let sch_xml = if e.mode == 0 {
        "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_string()
    } else {
        format!(
            "<ScheduleByWeek><DaysOfWeek><{}/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>",
            DN[day]
        )
    };
    let prof_part = if e.action == 0 {
        format!("／{prof_name}")
    } else {
        String::new()
    };
    let mode_text = if e.mode == 0 { "每日" } else { "每週" };
    let desc = format!(
        "nic-switch_x64 排程 #{}：{}／{}{prof_part}／{mode_text}{hh:02}:{mm:02}:00",
        e.id,
        act_name(e.action),
        e.nic,
    );
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
         <RegistrationInfo><Description>{}</Description></RegistrationInfo>\
         <Triggers><CalendarTrigger><StartBoundary>{tm}</StartBoundary><Enabled>true</Enabled>{sch_xml}</CalendarTrigger></Triggers>\
         <Principals><Principal id=\"Author\"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>\
         <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\
         <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT5M</ExecutionTimeLimit><Enabled>true</Enabled></Settings>\
         <Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>--run-schedule {}</Arguments></Exec></Actions></Task>",
        xml_escape(&desc),
        xml_escape(&user_id),
        xml_escape(&exe),
        e.id,
    );

    let seq = TASK_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "nicswitch_task_{}_{}_{}.xml",
        e.id,
        std::process::id(),
        seq
    ));
    let mut utf16 = Vec::with_capacity(xml.len() * 2 + 2);
    utf16.extend_from_slice(&0xFEFFu16.to_le_bytes());
    for u in xml.encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    if fs::write(&tmp, &utf16).is_err() {
        return false;
    }
    let rc = run_exe(
        &sys_exe("schtasks.exe"),
        &format!(
            "/Create /TN \"{}\" /XML \"{}\" /F",
            task_name(e.id),
            tmp.display()
        ),
    );
    let _ = fs::remove_file(&tmp);
    rc == 0
}

pub fn task_sync_with_name(e: &Sched, prof_name: &str) -> bool {
    if !e.en {
        task_delete(e.id);
        return true;
    }
    task_create_with_name(e, prof_name)
}

pub fn task_sync(e: &Sched) -> bool {
    let prof_name = if e.action == 0 {
        let data = lock_app_data();
        cur_prof(&data.profs, e.prof).name
    } else {
        String::new()
    };
    task_sync_with_name(e, &prof_name)
}

/// 檢查是否存在重複排程（skip 為要跳過的索引）
pub fn dup_sched(scheds: &[Sched], e: &Sched, skip: Option<usize>) -> bool {
    for (i, o) in scheds.iter().enumerate() {
        if skip == Some(i) {
            continue;
        }
        if o.action == e.action
            && o.nic == e.nic
            && (e.action != 0 || o.prof == e.prof)
            && o.mode == e.mode
            && (e.mode == 0 || o.day == e.day)
            && o.hh == e.hh
            && o.mm == e.mm
        {
            return true;
        }
    }
    false
}

/// 由工作排程器（--run-schedule）或 CLI（schedule-run）執行指定排程，回傳 (exit_code, 訊息)
pub fn exec_schedule(id: i32) -> (i32, String) {
    let target = {
        let data = lock_app_data();
        data.scheds
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .map(|e| {
                let prof = cur_prof(&data.profs, e.prof);
                (e, prof)
            })
    };

    let Some((e, prof)) = target else {
        let msg = format!("[排程 {id}] 找不到排程設定");
        append_log(&msg);
        return (2, msg);
    };

    let (ok, res) = if e.action == 0 {
        apply_profile(&e.nic, &prof)
    } else {
        let (ec, msg) = set_nic_admin(&e.nic, e.action == 1);
        (ec == 0, msg)
    };
    let line = format!("[排程 {id}] {}：{res}", act_name(e.action));
    append_log(&line);
    (if ok { 0 } else { 1 }, line)
}

/// 同步受方案變更影響的已啟用排程工作（prof_idx == None 表示全部套用方案排程）
pub fn sync_tasks_for_profile(prof_idx: Option<usize>) -> usize {
    let items: Vec<(Sched, String)> = {
        let data = lock_app_data();
        data.scheds
            .iter()
            .filter(|e| e.en && e.action == 0 && prof_idx.is_none_or(|idx| e.prof == idx))
            .map(|e| (e.clone(), cur_prof(&data.profs, e.prof).name))
            .collect()
    };
    let mut fail = 0usize;
    for (e, pname) in items {
        if !task_sync_with_name(&e, &pname) {
            fail += 1;
        }
    }
    fail
}
