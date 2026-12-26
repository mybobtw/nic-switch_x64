// 命令列（CLI）介面：GUI 子系統主控台／輸出轉向、參數解析、標準 JSON 輸出與全部指令實作

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    AttachConsole, GetConsoleMode, GetStdHandle, WriteConsoleInputW,
    ATTACH_PARENT_PROCESS, CONSOLE_MODE, INPUT_RECORD, KEY_EVENT, KEY_EVENT_RECORD,
    KEY_EVENT_RECORD_0, STD_OUTPUT_HANDLE,
};

#[link(name = "kernel32")]
extern "system" {
    fn WriteConsoleW(
        hconsoleoutput: HANDLE,
        lpbuffer: *const u16,
        nnumberofcharstowrite: u32,
        lpnumberofcharswritten: *mut u32,
        lpreserved: *const std::ffi::c_void,
    ) -> i32;
}
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;

use crate::common::{lock_app_data, parse_strict_uint, to_wide, Nic, Prof, Sched, APP_VER, MAX_PROF};
use crate::config::{auto_get, auto_set, cur_prof, new_prof, prof_ok, resolve_prof, save_all};
use crate::net::{
    apply_profile, enum_nics, fmt_rate, if_octets, sec_text_of, set_nic_admin, sig_text_of,
    wlan_close, wlan_connect_net, wlan_disconnect, wlan_networks, wlan_open_for, wlan_rescan,
};
use crate::sched::{
    dup_sched, exec_schedule, sync_tasks_for_profile, task_delete, task_next_run, task_sync,
};

struct OutState {
    handle: isize,
    is_console: bool,
}

static OUT_STATE: OnceLock<Mutex<OutState>> = OnceLock::new();
static CLI_CON: AtomicBool = AtomicBool::new(false);

// 測試用輸出攔截緩衝區（正式執行時為 None）
static TEST_OUT: Mutex<Option<String>> = Mutex::new(None);

pub fn set_test_output_capture(enable: bool) -> String {
    let mut guard = TEST_OUT.lock().unwrap();
    if enable {
        *guard = Some(String::new());
        String::new()
    } else {
        guard.take().unwrap_or_default()
    }
}

pub fn out(t: &str) {
    if t.is_empty() {
        return;
    }
    if let Ok(mut guard) = TEST_OUT.lock() {
        if let Some(buf) = guard.as_mut() {
            buf.push_str(t);
            return;
        }
    }

    let lock = OUT_STATE.get_or_init(|| {
        unsafe {
            let h = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or(INVALID_HANDLE_VALUE);
            let mut mode = CONSOLE_MODE(0);
            // 先取得標準輸出代碼再 AttachConsole，確保輸出轉向檔案／管線正常
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            if h != INVALID_HANDLE_VALUE && h.0 != 0 && GetConsoleMode(h, &mut mode).is_err() {
                Mutex::new(OutState {
                    handle: h.0,
                    is_console: false,
                })
            } else {
                let con_w = to_wide("CONOUT$");
                let con_h = CreateFileW(
                    PCWSTR(con_w.as_ptr()),
                    0x4000_0000, // GENERIC_WRITE
                    FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                )
                .unwrap_or(INVALID_HANDLE_VALUE);
                let ok = con_h != INVALID_HANDLE_VALUE;
                CLI_CON.store(ok, Ordering::Relaxed);
                if ok {
                    let nl = [b'\r' as u16, b'\n' as u16];
                    let mut written = 0u32;
                    let _ = WriteConsoleW(con_h, nl.as_ptr(), nl.len() as u32, &mut written, std::ptr::null());
                }
                Mutex::new(OutState {
                    handle: con_h.0,
                    is_console: true,
                })
            }
        }
    });

    let st = lock.lock().unwrap();
    let h = HANDLE(st.handle);
    if h == INVALID_HANDLE_VALUE || h.0 == 0 {
        return;
    }
    unsafe {
        let mut written = 0u32;
        if st.is_console {
            let wide: Vec<u16> = t.encode_utf16().collect();
            let _ = WriteConsoleW(h, wide.as_ptr(), wide.len() as u32, &mut written, std::ptr::null());
        } else {
            let _ = WriteFile(h, Some(t.as_bytes()), Some(&mut written), None);
        }
    }
}

/// GUI 子系統程式結束互動式 CLI 後補送 Enter，讓殼層立即重繪提示字元
pub fn cli_finish() {
    if !CLI_CON.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        let con_w = to_wide("CONIN$");
        let Ok(h_in) = CreateFileW(
            PCWSTR(con_w.as_ptr()),
            0x8000_0000 | 0x4000_0000, // GENERIC_READ | GENERIC_WRITE
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) else {
            return;
        };
        if h_in == INVALID_HANDLE_VALUE {
            return;
        }
        let mk = |down: bool| INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            Event: windows::Win32::System::Console::INPUT_RECORD_0 {
                KeyEvent: KEY_EVENT_RECORD {
                    bKeyDown: down.into(),
                    wRepeatCount: 1,
                    wVirtualKeyCode: VK_RETURN.0,
                    wVirtualScanCode: 0x1C,
                    uChar: KEY_EVENT_RECORD_0 {
                        UnicodeChar: b'\r' as u16,
                    },
                    dwControlKeyState: 0,
                },
            },
        };
        let recs = [mk(true), mk(false)];
        let mut written = 0u32;
        let _ = WriteConsoleInputW(h_in, &recs, &mut written);
        let _ = CloseHandle(h_in);
    }
}

const HELP_LINES: &[&str] = &[
    "nic-switch_x64 - Windows network adapter manager",
    "",
    "USAGE",
    "  nic-switch_x64                       Open the GUI",
    "  nic-switch_x64 <command> [options]   Run a command (needs an Administrator console)",
    "",
    "ADAPTERS",
    "  list [--json]",
    "      List adapters (same list as Windows Network Connections).",
    "  show --nic <name>",
    "      Show IP address, mask, gateway, DNS and other parameters.",
    "  enable --nic <name>",
    "      Enable an adapter.",
    "  disable --nic <name>",
    "      Disable an adapter.",
    "  apply --nic <name> --profile <id|name>",
    "      Apply a network profile to an adapter.",
    "",
    "TRAFFIC",
    "  traffic [--nic <name>] [--json]",
    "      Sample 1 second; print download/upload speed and total bytes per adapter.",
    "",
    "WI-FI (wireless adapters only)",
    "  wifi-list --nic <name> [--no-scan] [--json]",
    "      Scan and list nearby networks (SSID, signal, security, state).",
    "  wifi-connect --nic <name> --ssid <ssid> [--password <text>]",
    "      Connect. Saved networks need no password; new WPA2-Personal networks need one.",
    "      Note: a password typed on the command line stays in the shell history.",
    "  wifi-disconnect --nic <name>",
    "      Disconnect the adapter.",
    "",
    "PROFILES (1-20, default 5)",
    "  profiles [--json]",
    "      List profiles.",
    "  profile-add [--name <text>] [--dhcp | --ip <addr> --mask <mask>",
    "              [--gw <addr>] [--dns1 <addr>] [--dns2 <addr>]]",
    "      Add a profile.",
    "  profile-set --profile <id|name> [--name <text>] [--dhcp | --static]",
    "              [--ip <addr>] [--mask <mask>] [--gw <addr>] [--dns1 <addr>] [--dns2 <addr>]",
    "      Change a profile. Any IP option implies a static profile.",
    "  profile-delete --profile <id|name>",
    "      Delete a profile (at least one must remain).",
    "",
    "SCHEDULES (run by Windows Task Scheduler)",
    "  schedules [--json]",
    "      List schedules with the next run time.",
    "  schedule-add --action <apply|enable|disable> --nic <name> [--profile <id|name>]",
    "               --mode <daily|weekly> [--day <0-6|sun..sat>] --time <HH:MM> [--disabled]",
    "      Add a schedule. apply needs --profile; weekly needs --day.",
    "  schedule-set --id <n> [--action <..>] [--nic <name>] [--profile <id|name>]",
    "               [--mode <..>] [--day <..>] [--time <HH:MM>] [--enabled | --disabled]",
    "      Change a schedule.",
    "  schedule-delete --id <n>",
    "      Delete a schedule and its Windows task.",
    "  schedule-run --id <n>",
    "      Run a schedule now (same as --run-schedule <n>).",
    "",
    "OTHER",
    "  autostart [on|off]",
    "      Show or set start with Windows (starts hidden in the system tray).",
    "  version",
    "      Show the build version.",
    "  --tray",
    "      Start the GUI hidden in the system tray.",
    "  --help",
    "      Show this help.",
    "",
    "NOTES",
    "  <id|name>   Profile number (1-based) or profile name.",
    "  --day       0-6 (0 = Sunday) or sun, mon, tue, wed, thu, fri, sat.",
    "  --time      24-hour HH:MM, e.g. 08:30.",
    "  --json      Machine-readable output (list, profiles, schedules, traffic, wifi-list).",
    "",
    "EXIT CODES",
    "  0  success",
    "  1  command failed",
    "  2  invalid arguments",
    "",
    "TIP",
    "  nic-switch_x64 is a GUI program, so a console does not wait for it. To wait for it:",
    "  start /wait \"\" nic-switch_x64.exe list --json   (Command Prompt)",
];

fn cli_help() {
    for line in HELP_LINES {
        out(line);
        out("\r\n");
    }
}

#[derive(Default)]
struct CliArgs {
    pos: Vec<String>,
    kv: BTreeMap<String, String>,
}

fn cli_parse(args: &[String]) -> Option<CliArgs> {
    const BOOLS: &[&str] = &[
        "--no-scan",
        "--json",
        "--dhcp",
        "--static",
        "--disabled",
        "--enabled",
    ];
    const VALS: &[&str] = &[
        "--ssid",
        "--password",
        "--nic",
        "--profile",
        "--name",
        "--ip",
        "--mask",
        "--gw",
        "--dns1",
        "--dns2",
        "--action",
        "--mode",
        "--day",
        "--time",
        "--id",
    ];
    let mut r = CliArgs::default();
    let mut i = 1usize;
    while i < args.len() {
        let a = &args[i];
        if !a.starts_with("--") {
            r.pos.push(a.clone());
            i += 1;
            continue;
        }
        if BOOLS.contains(&a.as_str()) {
            r.kv.insert(a.clone(), "1".to_string());
            i += 1;
        } else if VALS.contains(&a.as_str()) {
            if i + 1 >= args.len() {
                out(&format!("參數 {a} 缺少值\r\n"));
                return None;
            }
            r.kv.insert(a.clone(), args[i + 1].clone());
            i += 2;
        } else {
            out(&format!("未知參數：{a}\r\n"));
            return None;
        }
    }
    Some(r)
}

fn has(c: &CliArgs, k: &str) -> bool {
    c.kv.contains_key(k)
}

fn val<'a>(c: &'a CliArgs, k: &str) -> &'a str {
    c.kv.get(k).map(|s| s.as_str()).unwrap_or("")
}

fn prof_desc(p: &Prof) -> String {
    if p.dhcp {
        "DHCP".to_string()
    } else {
        format!("{}/{} gw {} dns {} {}", p.ip, p.mask, p.gw, p.dns1, p.dns2)
    }
}

fn prof_from_args(c: &CliArgs, p: &mut Prof) {
    if has(c, "--name") {
        p.name = val(c, "--name").to_string();
    }
    if has(c, "--ip") {
        p.ip = val(c, "--ip").to_string();
        p.dhcp = false;
    }
    if has(c, "--mask") {
        p.mask = val(c, "--mask").to_string();
        p.dhcp = false;
    }
    if has(c, "--gw") {
        p.gw = val(c, "--gw").to_string();
        p.dhcp = false;
    }
    if has(c, "--dns1") {
        p.dns1 = val(c, "--dns1").to_string();
        p.dhcp = false;
    }
    if has(c, "--dns2") {
        p.dns2 = val(c, "--dns2").to_string();
        p.dhcp = false;
    }
    if has(c, "--static") {
        p.dhcp = false;
    }
    if has(c, "--dhcp") {
        p.dhcp = true;
    }
}

fn parse_action(s: &str) -> Option<i32> {
    match s.to_lowercase().as_str() {
        "apply" | "套用方案" | "套用" => Some(0),
        "enable" | "啟用網卡" | "啟用" => Some(1),
        "disable" | "停用網卡" | "停用" => Some(2),
        _ => None,
    }
}

pub fn parse_day(s: &str) -> Option<i32> {
    const EN: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    const ZH: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
    let low = s.to_lowercase();
    for i in 0..7 {
        if low == EN[i] || s == ZH[i] {
            return Some(i as i32);
        }
    }
    if s.len() == 1 {
        let b = s.as_bytes()[0];
        if (b'0'..=b'6').contains(&b) {
            return Some((b - b'0') as i32);
        }
    }
    None
}

/// 嚴格解析 HH:MM（拒絕尾隨雜字與越界數值）
pub fn parse_time(s: &str) -> Option<(i32, i32)> {
    let mut parts = s.trim().split(':');
    let h_s = parts.next()?;
    let m_s = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let h = parse_strict_uint(h_s)?;
    let m = parse_strict_uint(m_s)?;
    if (0..=23).contains(&h) && (0..=59).contains(&m) {
        Some((h, m))
    } else {
        None
    }
}

fn sched_desc(e: &Sched, profs: &[Prof]) -> String {
    const DN: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    let act = match e.action {
        1 => "enable",
        2 => "disable",
        _ => "apply",
    };
    let pname = if e.action == 0 {
        cur_prof(profs, e.prof).name
    } else {
        "-".to_string()
    };
    let md = if e.mode == 0 {
        "daily".to_string()
    } else {
        format!("weekly {}", DN[e.day.rem_euclid(7) as usize])
    };
    format!("{act}\t{}\t{pname}\t{md}\t{:02}:{:02}", e.nic, e.hh, e.mm)
}

fn sched_from_args(c: &CliArgs, e: &mut Sched, nics: &[Nic], profs: &[Prof]) -> bool {
    if has(c, "--action") {
        let Some(a) = parse_action(val(c, "--action")) else {
            out("--action 須為 apply、enable 或 disable\r\n");
            return false;
        };
        e.action = a;
    }
    if has(c, "--nic") {
        let q = val(c, "--nic");
        let Some(found) = nics.iter().find(|n| n.name.eq_ignore_ascii_case(q)) else {
            out(&format!("找不到網卡：{q}\r\n"));
            return false;
        };
        e.nic = found.name.clone();
    }
    if has(c, "--profile") {
        let pv = val(c, "--profile");
        let Some(idx) = resolve_prof(profs, pv) else {
            out(&format!("找不到方案：{pv}\r\n"));
            return false;
        };
        e.prof = idx;
    }
    if has(c, "--mode") {
        match val(c, "--mode").to_lowercase().as_str() {
            "daily" | "每日" => e.mode = 0,
            "weekly" | "每週" => e.mode = 1,
            _ => {
                out("--mode 須為 daily 或 weekly\r\n");
                return false;
            }
        }
    }
    if has(c, "--day") {
        let Some(d) = parse_day(val(c, "--day")) else {
            out("--day 須為 0-6 或 sun..sat（0 = 週日）\r\n");
            return false;
        };
        e.day = d;
    }
    if has(c, "--time") {
        let Some((h, m)) = parse_time(val(c, "--time")) else {
            out("--time 須為 HH:MM（00:00–23:59）\r\n");
            return false;
        };
        e.hh = h;
        e.mm = m;
    }
    if has(c, "--enabled") {
        e.en = true;
    }
    if has(c, "--disabled") {
        e.en = false;
    }
    true
}

#[derive(Serialize)]
struct ProfileJson {
    id: usize,
    name: String,
    dhcp: bool,
    ip: String,
    mask: String,
    gateway: String,
    dns1: String,
    dns2: String,
}

#[derive(Serialize)]
struct ScheduleJson {
    id: i32,
    enabled: bool,
    action: &'static str,
    nic: String,
    profile: String,
    mode: &'static str,
    day: i32,
    time: String,
    #[serde(rename = "nextRun")]
    next_run: String,
}

#[derive(Serialize)]
struct NicJson {
    name: String,
    #[serde(rename = "type")]
    nic_type: String,
    status: String,
    signal: String,
    ipv4: String,
    description: String,
}

#[derive(Serialize)]
struct TrafficJson {
    name: String,
    down_bps: u64,
    up_bps: u64,
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Serialize)]
struct WifiJson {
    ssid: String,
    signal: i32,
    level: String,
    security: &'static str,
    connected: bool,
    saved: bool,
}

fn out_json<T: Serialize>(v: &T) {
    let s = serde_json::to_string_pretty(v).unwrap_or_else(|_| "[]".to_string());
    out(&s.replace('\n', "\r\n"));
    out("\r\n");
}

/// 執行 CLI 指令；回傳 None 表示非 CLI 模式，應啟動 GUI 視窗
pub fn run_cli(args: &[String]) -> Option<i32> {
    if args.is_empty() {
        return None;
    }
    let cmd = args[0].to_lowercase();
    if cmd == "--tray" {
        return None;
    }
    if cmd == "--run-schedule" {
        let Some(id_s) = args.get(1) else {
            return Some(2);
        };
        let Some(id) = parse_strict_uint(id_s) else {
            return Some(2);
        };
        return Some(exec_schedule(id).0);
    }
    if matches!(cmd.as_str(), "--help" | "-h" | "/?" | "help") {
        cli_help();
        return Some(0);
    }
    if matches!(cmd.as_str(), "version" | "--version") {
        out(&format!("{APP_VER}\r\n"));
        return Some(0);
    }

    let Some(c) = cli_parse(args) else {
        return Some(2);
    };
    let json = has(&c, "--json");

    // ---- 方案 ----
    if cmd == "profiles" {
        let profs = { lock_app_data().profs.clone() };
        if json {
            let items: Vec<ProfileJson> = profs
                .iter()
                .enumerate()
                .map(|(i, p)| ProfileJson {
                    id: i + 1,
                    name: p.name.clone(),
                    dhcp: p.dhcp,
                    ip: p.ip.clone(),
                    mask: p.mask.clone(),
                    gateway: p.gw.clone(),
                    dns1: p.dns1.clone(),
                    dns2: p.dns2.clone(),
                })
                .collect();
            out_json(&items);
        } else {
            for (i, p) in profs.iter().enumerate() {
                out(&format!("{}\t{}\t{}\r\n", i + 1, p.name, prof_desc(p)));
            }
        }
        return Some(0);
    }

    if cmd == "profile-add" {
        let snapshot;
        let p_name;
        let new_len;
        {
            let mut data = lock_app_data();
            if data.profs.len() >= MAX_PROF {
                out("方案數已達上限 20 組\r\n");
                return Some(1);
            }
            let mut p = new_prof(data.profs.len() + 1);
            prof_from_args(&c, &mut p);
            if !prof_ok(&p) {
                out("IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask，填寫 --dns2 時須填 --dns1）\r\n");
                return Some(2);
            }
            snapshot = data.profs.clone();
            p_name = p.name.clone();
            data.profs.push(p);
            new_len = data.profs.len();
        }
        if !save_all() {
            lock_app_data().profs = snapshot;
            out("設定檔寫入失敗，未新增方案\r\n");
            return Some(1);
        }
        out(&format!("已新增方案 {new_len}：{p_name}\r\n"));
        return Some(0);
    }

    if cmd == "profile-set" || cmd == "profile-delete" {
        if !has(&c, "--profile") {
            out("缺少 --profile <編號|名稱>\r\n");
            return Some(2);
        }
        let target_arg = val(&c, "--profile");
        if cmd == "profile-delete" {
            let (old_profs, old_scheds, nm, reassigned, first_name) = {
                let mut data = lock_app_data();
                let Some(i) = resolve_prof(&data.profs, target_arg) else {
                    out(&format!("找不到方案：{target_arg}\r\n"));
                    return Some(1);
                };
                if data.profs.len() <= 1 {
                    out("至少保留一組方案\r\n");
                    return Some(1);
                }
                let old_profs = data.profs.clone();
                let old_scheds = data.scheds.clone();
                let nm = data.profs[i].name.clone();
                data.profs.remove(i);
                let mut reassigned = 0usize;
                for e in &mut data.scheds {
                    if e.action == 0 && e.prof == i {
                        e.prof = 0;
                        reassigned += 1;
                    } else if e.prof > i {
                        e.prof -= 1;
                    }
                }
                let first_name = data.profs[0].name.clone();
                (old_profs, old_scheds, nm, reassigned, first_name)
            };
            if !save_all() {
                let mut data = lock_app_data();
                data.profs = old_profs;
                data.scheds = old_scheds;
                out("設定檔寫入失敗，未刪除方案\r\n");
                return Some(1);
            }
            let sync_fail = sync_tasks_for_profile(None);
            let mut msg = format!("已刪除方案：{nm}");
            if reassigned > 0 {
                msg.push_str(&format!("（{reassigned} 筆排程已改指「{first_name}」）"));
            }
            if sync_fail > 0 {
                msg.push_str("；部分工作排程器描述同步失敗");
            }
            out(&format!("{msg}\r\n"));
            return Some(0);
        }

        let (idx, old_prof, new_prof_v, renamed) = {
            let mut data = lock_app_data();
            let Some(i) = resolve_prof(&data.profs, target_arg) else {
                out(&format!("找不到方案：{target_arg}\r\n"));
                return Some(1);
            };
            let old = data.profs[i].clone();
            let mut p = old.clone();
            prof_from_args(&c, &mut p);
            if p.name.is_empty() {
                p.name = old.name.clone();
            }
            if !prof_ok(&p) {
                out("IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask，填寫 --dns2 時須填 --dns1）\r\n");
                return Some(2);
            }
            let renamed = p.name != old.name;
            data.profs[i] = p.clone();
            (i, old, p, renamed)
        };
        if !save_all() {
            lock_app_data().profs[idx] = old_prof;
            out("設定檔寫入失敗，未更新方案\r\n");
            return Some(1);
        }
        let sync_fail = if renamed {
            sync_tasks_for_profile(Some(idx))
        } else {
            0
        };
        let mut msg = format!(
            "已更新方案 {}：{}（{}）",
            idx + 1,
            new_prof_v.name,
            prof_desc(&new_prof_v)
        );
        if sync_fail > 0 {
            msg.push_str("；部分工作排程器描述同步失敗");
        }
        out(&format!("{msg}\r\n"));
        return Some(0);
    }

    // ---- 排程 ----
    if cmd == "schedules" {
        let (profs, scheds) = {
            let data = lock_app_data();
            (data.profs.clone(), data.scheds.clone())
        };
        if json {
            let items: Vec<ScheduleJson> = scheds
                .iter()
                .map(|e| ScheduleJson {
                    id: e.id,
                    enabled: e.en,
                    action: match e.action {
                        1 => "enable",
                        2 => "disable",
                        _ => "apply",
                    },
                    nic: e.nic.clone(),
                    profile: if e.action == 0 {
                        cur_prof(&profs, e.prof).name
                    } else {
                        String::new()
                    },
                    mode: if e.mode == 0 { "daily" } else { "weekly" },
                    day: e.day,
                    time: format!("{:02}:{:02}", e.hh, e.mm),
                    next_run: if e.en {
                        task_next_run(e.id)
                    } else {
                        String::new()
                    },
                })
                .collect();
            out_json(&items);
        } else {
            for e in &scheds {
                let nr = if e.en {
                    task_next_run(e.id)
                } else {
                    "-".to_string()
                };
                out(&format!(
                    "{}\t{}\t{}\t{nr}\r\n",
                    e.id,
                    if e.en { "on" } else { "off" },
                    sched_desc(e, &profs)
                ));
            }
        }
        return Some(0);
    }

    if matches!(
        cmd.as_str(),
        "schedule-add" | "schedule-set" | "schedule-delete" | "schedule-run"
    ) {
        if cmd == "schedule-add" {
            if !has(&c, "--action") || !has(&c, "--nic") || !has(&c, "--mode") || !has(&c, "--time")
            {
                out("schedule-add 需要 --action、--nic、--mode、--time\r\n");
                return Some(2);
            }
            let nics = enum_nics();
            let profs = { lock_app_data().profs.clone() };
            let mut e = Sched::default();
            if !sched_from_args(&c, &mut e, &nics, &profs) {
                return Some(2);
            }
            if e.action == 0 && !has(&c, "--profile") {
                out("action 為 apply 時需要 --profile\r\n");
                return Some(2);
            }
            if e.mode == 1 && !has(&c, "--day") {
                out("weekly 需要 --day\r\n");
                return Some(2);
            }
            let (old_scheds, old_next) = {
                let mut data = lock_app_data();
                if dup_sched(&data.scheds, &e, None) {
                    out("已有相同的排程，未新增\r\n");
                    return Some(1);
                }
                let old_s = data.scheds.clone();
                let old_n = data.next_id;
                e.id = data.next_id;
                data.next_id += 1;
                data.scheds.push(e.clone());
                (old_s, old_n)
            };
            if !save_all() {
                let mut data = lock_app_data();
                data.scheds = old_scheds;
                data.next_id = old_next;
                out("設定檔寫入失敗，未新增排程\r\n");
                return Some(1);
            }
            let ok = task_sync(&e);
            if ok {
                let tail = if e.en {
                    format!("，下次執行：{}", task_next_run(e.id))
                } else {
                    "（未啟用）".to_string()
                };
                out(&format!("排程 #{} 已建立{tail}\r\n", e.id));
                return Some(0);
            } else {
                out(&format!(
                    "排程 #{} 已儲存，但寫入工作排程器失敗（請確認以系統管理員身分執行）\r\n",
                    e.id
                ));
                return Some(1);
            }
        }

        if !has(&c, "--id") {
            out("缺少 --id N\r\n");
            return Some(2);
        }
        let id_str = val(&c, "--id");
        let Some(id) = parse_strict_uint(id_str) else {
            out(&format!("--id 格式錯誤：{id_str}\r\n"));
            return Some(2);
        };
        let pos = {
            let data = lock_app_data();
            data.scheds.iter().position(|s| s.id == id)
        };
        let Some(i) = pos else {
            out(&format!("找不到排程 #{id}\r\n"));
            return Some(1);
        };

        if cmd == "schedule-run" {
            let (rc, msg) = exec_schedule(id);
            out(&format!("{msg}\r\n"));
            return Some(rc);
        }

        if cmd == "schedule-delete" {
            let old_scheds = {
                let mut data = lock_app_data();
                let old = data.scheds.clone();
                data.scheds.remove(i);
                old
            };
            if !save_all() {
                lock_app_data().scheds = old_scheds;
                out("設定檔寫入失敗，未刪除排程\r\n");
                return Some(1);
            }
            task_delete(id);
            out(&format!("已刪除排程 #{id}\r\n"));
            return Some(0);
        }

        // schedule-set
        let nics = enum_nics();
        let (profs, mut e) = {
            let data = lock_app_data();
            (data.profs.clone(), data.scheds[i].clone())
        };
        if !sched_from_args(&c, &mut e, &nics, &profs) {
            return Some(2);
        }
        let old_e = {
            let mut data = lock_app_data();
            if dup_sched(&data.scheds, &e, Some(i)) {
                out("已有相同的排程，未修改\r\n");
                return Some(1);
            }
            let old = data.scheds[i].clone();
            data.scheds[i] = e.clone();
            old
        };
        if !save_all() {
            lock_app_data().scheds[i] = old_e;
            out("設定檔寫入失敗，未修改排程\r\n");
            return Some(1);
        }
        let ok = task_sync(&e);
        if ok {
            let tail = if e.en {
                format!("，下次執行：{}", task_next_run(id))
            } else {
                "（未啟用）".to_string()
            };
            out(&format!("排程 #{id} 已更新{tail}\r\n"));
            return Some(0);
        } else {
            out("已儲存，但寫入工作排程器失敗\r\n");
            return Some(1);
        }
    }

    // ---- 選項 ----
    if cmd == "autostart" {
        if let Some(arg) = c.pos.first() {
            let ok = match arg.to_lowercase().as_str() {
                "on" => auto_set(true),
                "off" => auto_set(false),
                _ => {
                    out("autostart 參數須為 on 或 off\r\n");
                    return Some(2);
                }
            };
            if !ok {
                out("設定開機自動啟動失敗（請確認以系統管理員身分執行）\r\n");
                return Some(1);
            }
        }
        out(&format!(
            "autostart: {}\r\n",
            if auto_get() { "on" } else { "off" }
        ));
        return Some(0);
    }

    // ---- 網卡 ----
    let nics = enum_nics();
    if cmd == "list" {
        if json {
            let items: Vec<NicJson> = nics
                .iter()
                .map(|n| NicJson {
                    name: n.name.clone(),
                    nic_type: n.nic_type.clone(),
                    status: n.status.clone(),
                    signal: n.signal.clone(),
                    ipv4: n.ip.clone(),
                    description: n.desc.clone(),
                })
                .collect();
            out_json(&items);
        } else {
            out("名稱\t類型\t狀態\t訊號\tIPv4\t說明\r\n");
            for n in &nics {
                out(&format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\r\n",
                    n.name, n.nic_type, n.status, n.signal, n.ip, n.desc
                ));
            }
        }
        return Some(0);
    }

    if cmd == "traffic" {
        let filter_nic = if has(&c, "--nic") {
            Some(val(&c, "--nic"))
        } else {
            None
        };
        let sl: Vec<&Nic> = nics
            .iter()
            .filter(|n| {
                n.status != "已停用"
                    && !n.guid.is_empty()
                    && filter_nic.is_none_or(|f| n.name.eq_ignore_ascii_case(f))
            })
            .collect();
        if sl.is_empty() {
            out("找不到可取樣的網卡\r\n");
            return Some(1);
        }
        let t0 = Instant::now();
        let before: Vec<Option<(u64, u64)>> = sl.iter().map(|n| if_octets(&n.guid)).collect();
        thread::sleep(Duration::from_secs(1));
        let dt = t0.elapsed().as_secs_f64().max(0.001);

        let mut j_items = Vec::new();
        if !json {
            out("名稱\t下載\t上傳\t累計接收(Bytes)\t累計傳送(Bytes)\r\n");
        }
        for (i, n) in sl.iter().enumerate() {
            let Some((r0, tx0)) = before[i] else { continue };
            let Some((r1, tx1)) = if_octets(&n.guid) else {
                continue;
            };
            let d = if r1 >= r0 { (r1 - r0) as f64 / dt } else { 0.0 };
            let u = if tx1 >= tx0 {
                (tx1 - tx0) as f64 / dt
            } else {
                0.0
            };
            if json {
                j_items.push(TrafficJson {
                    name: n.name.clone(),
                    down_bps: d.round() as u64,
                    up_bps: u.round() as u64,
                    rx_bytes: r1,
                    tx_bytes: tx1,
                });
            } else {
                out(&format!(
                    "{}\t{}\t{}\t{r1}\t{tx1}\r\n",
                    n.name,
                    fmt_rate(d),
                    fmt_rate(u)
                ));
            }
        }
        if json {
            out_json(&j_items);
        }
        return Some(0);
    }

    if !matches!(
        cmd.as_str(),
        "wifi-list" | "wifi-connect" | "wifi-disconnect" | "show" | "enable" | "disable" | "apply"
    ) {
        out(&format!("未知指令：{}\r\n", args[0]));
        cli_help();
        return Some(2);
    }

    if !has(&c, "--nic") {
        out("缺少 --nic <名稱>\r\n");
        return Some(2);
    }
    let nic_arg = val(&c, "--nic");
    let Some(sel) = nics.iter().find(|n| n.name.eq_ignore_ascii_case(nic_arg)) else {
        out(&format!("找不到網卡：{nic_arg}\r\n可用網卡：\r\n"));
        for n in &nics {
            out(&format!("  {}\r\n", n.name));
        }
        return Some(1);
    };

    if matches!(
        cmd.as_str(),
        "wifi-list" | "wifi-connect" | "wifi-disconnect"
    ) {
        if sel.nic_type != "無線" || sel.guid.is_empty() {
            out(&format!("這不是無線網卡：{}\r\n", sel.name));
            return Some(1);
        }
        if sel.status == "已停用" {
            out("無線網卡已停用，請先 enable\r\n");
            return Some(1);
        }
        let Some((wh, wg)) = wlan_open_for(&sel.guid) else {
            out("無法開啟 WLAN 服務\r\n");
            return Some(1);
        };
        let rc = if cmd == "wifi-disconnect" {
            let _ = wlan_disconnect(wh, &wg);
            out(&format!("已要求中斷 {}\r\n", sel.name));
            0
        } else {
            if !has(&c, "--no-scan") {
                wlan_rescan(wh, &wg);
                thread::sleep(Duration::from_secs(3));
            }
            let nets = wlan_networks(wh, &wg);
            if cmd == "wifi-list" {
                if json {
                    let items: Vec<WifiJson> = nets
                        .iter()
                        .map(|w| WifiJson {
                            ssid: w.ssid.clone(),
                            signal: w.pct,
                            level: sig_text_of(w.pct).chars().next().unwrap_or('劣').to_string(),
                            security: sec_text_of(w),
                            connected: w.connected,
                            saved: w.saved,
                        })
                        .collect();
                    out_json(&items);
                } else {
                    out("SSID\t訊號\t安全性\t狀態\r\n");
                    for w in &nets {
                        let st = if w.connected {
                            "已連線"
                        } else if w.saved {
                            "已儲存"
                        } else {
                            "未儲存"
                        };
                        out(&format!(
                            "{}\t{}\t{}\t{st}\r\n",
                            w.ssid,
                            sig_text_of(w.pct),
                            sec_text_of(w)
                        ));
                    }
                }
                0
            } else if !has(&c, "--ssid") {
                out("缺少 --ssid <名稱>\r\n");
                2
            } else {
                let target_ssid = val(&c, "--ssid");
                if let Some(t) = nets.iter().find(|w| w.ssid == target_ssid) {
                    let (ok, msg) = wlan_connect_net(wh, &wg, t, val(&c, "--password"), None);
                    out(&format!("{msg}\r\n"));
                    if ok { 0 } else { 1 }
                } else {
                    out(&format!(
                        "找不到網路：{target_ssid}（可先用 wifi-list 查看）\r\n"
                    ));
                    1
                }
            }
        };
        wlan_close(wh);
        return Some(rc);
    }

    if cmd == "show" {
        out(&format!(
            "名稱：{}\r\n類型：{}\r\n狀態：{}\r\n{}\r\n",
            sel.name, sel.nic_type, sel.status, sel.detail
        ));
        return Some(0);
    }

    if cmd == "apply" {
        if !has(&c, "--profile") {
            out("缺少 --profile <編號|名稱>\r\n");
            return Some(2);
        }
        let p_arg = val(&c, "--profile");
        let prof = {
            let data = lock_app_data();
            resolve_prof(&data.profs, p_arg).map(|idx| data.profs[idx].clone())
        };
        let Some(p) = prof else {
            out(&format!("找不到方案：{p_arg}（用 profiles 查看）\r\n"));
            return Some(1);
        };
        let (ok, msg) = apply_profile(&sel.name, &p);
        out(&format!("{msg}\r\n"));
        return Some(if ok { 0 } else { 1 });
    }

    let (ec, msg) = set_nic_admin(&sel.name, cmd == "enable");
    out(&format!("{msg}\r\n"));
    Some(if ec == 0 { 0 } else { 1 })
}
