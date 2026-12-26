// 設定檔讀寫（相容原版 XML 格式，純 Rust 實作＋暫存檔原子寫入）、開機自動啟動與排程執行記錄

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::common::{
    current_exe_path, lock_app_data, to_wide, xml_escape, xml_unescape, AppData, Prof, Sched,
    MAX_PROF,
};
use crate::net::{run_exe, sys_exe, valid_ip, valid_mask};
use crate::theme::{theme_index_by_name, theme_name_by_index};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_TASK: &str = r"\NicSwitch\AutoStart";

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static AUTOSTART_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static LOG_PATH_CACHE: OnceLock<Mutex<PathBuf>> = OnceLock::new();

/// 設定記錄檔路徑（獨立於 APP_DATA 鎖，確保 panic hook 記錄時絕不發生死結或毒化連鎖崩潰）
pub fn set_log_path_from_cfg(cfg_path: &str) {
    let lp = Path::new(cfg_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("nic-switch_x64.log");
    let cell = LOG_PATH_CACHE.get_or_init(|| Mutex::new(lp.clone()));
    if let Ok(mut guard) = cell.lock() {
        *guard = lp;
    }
}

/// 同時更新設定檔路徑與快取的記錄檔路徑
pub fn set_cfg_path(cfg_path: String) {
    set_log_path_from_cfg(&cfg_path);
    lock_app_data().cfg_path = cfg_path;
}

pub fn new_prof(n: usize) -> Prof {
    Prof {
        name: format!("方案{n}"),
        dhcp: true,
        ip: String::new(),
        mask: "255.255.255.0".to_string(),
        gw: String::new(),
        dns1: String::new(),
        dns2: String::new(),
    }
}

pub fn cur_prof(profs: &[Prof], idx: usize) -> Prof {
    if profs.is_empty() {
        return new_prof(1);
    }
    profs[idx.min(profs.len() - 1)].clone()
}

pub fn any_sched() -> bool {
    let data = lock_app_data();
    data.scheds.iter().any(|s| s.en)
}

/// 驗證方案內容是否合法：固定 IP 需有效 IP 與連續位元子網路遮罩；填寫其他 DNS 時須先填寫慣用 DNS
pub fn prof_ok(q: &Prof) -> bool {
    if q.dhcp {
        return true;
    }
    if !valid_ip(&q.ip) || !valid_mask(&q.mask) {
        return false;
    }
    if !q.gw.is_empty() && !valid_ip(&q.gw) {
        return false;
    }
    if !q.dns1.is_empty() && !valid_ip(&q.dns1) {
        return false;
    }
    if !q.dns2.is_empty() && (q.dns1.is_empty() || !valid_ip(&q.dns2)) {
        return false;
    }
    true
}

/// 依 1-based 編號或名稱（不分大小寫）尋找方案索引
pub fn resolve_prof(profs: &[Prof], s: &str) -> Option<usize> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(v) = s.parse::<usize>() {
            if v >= 1 && v <= profs.len() {
                return Some(v - 1);
            }
        }
    }
    profs
        .iter()
        .position(|p| p.name.eq_ignore_ascii_case(s))
}

/// 輕量 XML 標籤屬性解析器（僅針對本專案設定檔結構，無 COM 依賴）
fn parse_xml_tags(xml: &str) -> Vec<(String, BTreeMap<String, String>)> {
    let mut tags = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            if let Some(end) = xml[i + 4..].find("-->") {
                i += 4 + end + 3;
                continue;
            } else {
                break;
            }
        }
        if i + 1 >= bytes.len() || bytes[i + 1] == b'/' || bytes[i + 1] == b'?' || bytes[i + 1] == b'!' {
            if let Some(end) = xml[i + 1..].find('>') {
                i += 1 + end + 1;
                continue;
            } else {
                break;
            }
        }
        // 找到標籤結尾（跳過屬性引號內的 '>'）
        let start = i + 1;
        let mut j = start;
        let mut quote: Option<u8> = None;
        while j < bytes.len() {
            let b = bytes[j];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            break;
        }
        let inner = xml[start..j].trim().trim_end_matches('/').trim();
        i = j + 1;

        if inner.is_empty() {
            continue;
        }
        let name_end = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let name = inner[..name_end].to_string();
        let mut attrs = BTreeMap::new();
        let mut rest = inner[name_end..].trim_start();
        while !rest.is_empty() {
            let Some(eq) = rest.find('=') else {
                break;
            };
            let key = rest[..eq].trim().to_string();
            rest = rest[eq + 1..].trim_start();
            let Some(q) = rest.chars().next() else {
                break;
            };
            if q != '"' && q != '\'' {
                break;
            }
            rest = &rest[1..];
            let Some(end_q) = rest.find(q) else {
                break;
            };
            let val = xml_unescape(&rest[..end_q]);
            attrs.insert(key, val);
            rest = rest[end_q + 1..].trim_start();
        }
        tags.push((name, attrs));
    }
    tags
}

fn attr_str<'a>(attrs: &'a BTreeMap<String, String>, k: &str, def: &'a str) -> &'a str {
    attrs.get(k).map(|s| s.as_str()).unwrap_or(def)
}

fn attr_i32(attrs: &BTreeMap<String, String>, k: &str, def: i32) -> i32 {
    attrs
        .get(k)
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(def)
}

/// 從 XML 字串載入至 AppData（具完整範圍防護，防止負數或越界索引）
pub fn load_cfg_from_str(xml: &str, data: &mut AppData) {
    data.profs.clear();
    data.scheds.clear();
    data.next_id = 1;
    for i in 1..=5 {
        data.profs.push(new_prof(i));
    }

    let tags = parse_xml_tags(xml);
    let mut parsed_profs = Vec::new();
    let mut parsed_scheds = Vec::new();

    for (name, attrs) in tags {
        match name.as_str() {
            "Theme" => {
                if let Some(tname) = attrs.get("name") {
                    if let Some(idx) = theme_index_by_name(tname) {
                        data.theme_idx = idx;
                    }
                }
            }
            "Profile" => {
                if parsed_profs.len() < MAX_PROF {
                    let idx = parsed_profs.len() + 1;
                    let mut p = new_prof(idx);
                    let nm = attr_str(&attrs, "name", "");
                    if !nm.is_empty() {
                        p.name = nm.to_string();
                    }
                    p.dhcp = attr_i32(&attrs, "dhcp", 1) != 0;
                    p.ip = attr_str(&attrs, "ip", "").to_string();
                    let mk = attr_str(&attrs, "mask", "255.255.255.0");
                    p.mask = mk.to_string();
                    p.gw = attr_str(&attrs, "gateway", "").to_string();
                    p.dns1 = attr_str(&attrs, "dns1", "").to_string();
                    p.dns2 = attr_str(&attrs, "dns2", "").to_string();
                    parsed_profs.push(p);
                }
            }
            "Schedules" => {
                data.next_id = attr_i32(&attrs, "nextId", 1).max(1);
            }
            "Schedule" => {
                let id = attr_i32(&attrs, "id", 0);
                if id <= 0 {
                    continue;
                }
                let action = attr_i32(&attrs, "action", 0).clamp(0, 2);
                let mode = attr_i32(&attrs, "mode", 0).clamp(0, 1);
                let day = attr_i32(&attrs, "day", 1).clamp(0, 6);
                let hh = attr_i32(&attrs, "hour", 8).clamp(0, 23);
                let mm = attr_i32(&attrs, "minute", 0).clamp(0, 59);
                let prof_raw = attr_i32(&attrs, "profile", 0);
                let x = Sched {
                    id,
                    en: attr_i32(&attrs, "enabled", 1) != 0,
                    action,
                    nic: attr_str(&attrs, "nic", "").to_string(),
                    prof: if prof_raw < 0 { 0 } else { prof_raw as usize },
                    mode,
                    day,
                    hh,
                    mm,
                };
                if x.id >= data.next_id {
                    data.next_id = x.id + 1;
                }
                parsed_scheds.push(x);
            }
            _ => {}
        }
    }

    if !parsed_profs.is_empty() {
        data.profs = parsed_profs;
    }
    let plen = data.profs.len();
    for s in &mut parsed_scheds {
        if s.prof >= plen {
            s.prof = 0;
        }
    }
    data.scheds = parsed_scheds;
}

/// 載入磁碟上的設定檔（不存在或損毀時使用預設 5 組方案）
pub fn load_cfg() {
    let mut data = lock_app_data();
    data.profs.clear();
    data.scheds.clear();
    data.next_id = 1;
    for i in 1..=5 {
        data.profs.push(new_prof(i));
    }
    let path = data.cfg_path.clone();
    if path.is_empty() {
        return;
    }
    set_log_path_from_cfg(&path);
    if let Ok(content) = fs::read_to_string(&path) {
        let stripped = content.strip_prefix('\u{FEFF}').unwrap_or(&content);
        load_cfg_from_str(stripped, &mut data);
    }
}

/// 序列化設定為與原版完全相容的 UTF-8 XML
pub fn render_xml(data: &AppData) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Config>\r\n");
    x.push_str(&format!(
        "  <Theme name=\"{}\"/>\r\n  <Profiles>\r\n",
        xml_escape(theme_name_by_index(data.theme_idx))
    ));
    for (i, p) in data.profs.iter().enumerate() {
        x.push_str(&format!(
            "    <Profile id=\"{}\" name=\"{}\" dhcp=\"{}\" ip=\"{}\" mask=\"{}\" gateway=\"{}\" dns1=\"{}\" dns2=\"{}\"/>\r\n",
            i + 1,
            xml_escape(&p.name),
            if p.dhcp { 1 } else { 0 },
            xml_escape(&p.ip),
            xml_escape(&p.mask),
            xml_escape(&p.gw),
            xml_escape(&p.dns1),
            xml_escape(&p.dns2),
        ));
    }
    x.push_str(&format!(
        "  </Profiles>\r\n  <Schedules nextId=\"{}\">\r\n",
        data.next_id
    ));
    for e in &data.scheds {
        x.push_str(&format!(
            "    <Schedule id=\"{}\" enabled=\"{}\" action=\"{}\" nic=\"{}\" profile=\"{}\" mode=\"{}\" day=\"{}\" hour=\"{}\" minute=\"{}\"/>\r\n",
            e.id,
            if e.en { 1 } else { 0 },
            e.action,
            xml_escape(&e.nic),
            e.prof,
            e.mode,
            e.day,
            e.hh,
            e.mm,
        ));
    }
    x.push_str("  </Schedules>\r\n</Config>\r\n");
    x
}

/// 原子寫入檔案：使用含 PID 與遞增序號的唯一暫存檔，sync_all 後以 MoveFileExW 取代原檔
fn atomic_write(path: &str, bytes: &[u8]) -> bool {
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = format!("{path}.{}.{seq}.tmp", std::process::id());
    let wrote = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })()
    .is_ok();

    if wrote {
        let src_w = to_wide(&tmp);
        let dst_w = to_wide(path);
        let moved = unsafe {
            MoveFileExW(
                PCWSTR(src_w.as_ptr()),
                PCWSTR(dst_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
            .is_ok()
        };
        if moved {
            return true;
        }
        let _ = fs::remove_file(&tmp);
    }

    // 備援：直接覆寫
    if let Ok(mut f) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
    {
        if f.write_all(bytes).is_ok() && f.sync_all().is_ok() {
            return true;
        }
    }
    false
}

/// 儲存完整設定至磁碟（回傳是否成功）
pub fn save_all() -> bool {
    let (path, xml) = {
        let data = lock_app_data();
        (data.cfg_path.clone(), render_xml(&data))
    };
    if path.is_empty() {
        return false;
    }
    atomic_write(&path, xml.as_bytes())
}

/// 只更新佈景主題：先從磁碟讀取最新 XML 僅更新 Theme 節點再原子寫回，避免覆蓋 CLI 期間新增的方案／排程
pub fn save_theme() -> bool {
    let (path, theme_idx) = {
        let data = lock_app_data();
        (data.cfg_path.clone(), data.theme_idx)
    };
    if path.is_empty() {
        return false;
    }
    if !Path::new(&path).exists() {
        return save_all();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return false;
    };
    let stripped = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    let mut disk_data = AppData::default();
    load_cfg_from_str(stripped, &mut disk_data);
    disk_data.theme_idx = theme_idx;
    let xml = render_xml(&disk_data);
    atomic_write(&path, xml.as_bytes())
}

fn legacy_run_key_exists() -> bool {
    let key_w = to_wide(RUN_KEY);
    let val_w = to_wide("NicSwitch");
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok()
    }
}

fn delete_legacy_run_key() {
    let key_w = to_wide(RUN_KEY);
    let val_w = to_wide("NicSwitch");
    unsafe {
        let _ = RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
        );
    }
}

fn autostart_task_exists() -> bool {
    run_exe(
        &sys_exe("schtasks.exe"),
        &format!("/Query /TN \"{AUTOSTART_TASK}\""),
    ) == 0
}

/// 查詢開機自動啟動狀態（優先檢查 UAC 相容工作排程器工作，亦相容舊版 Run 機碼）
pub fn auto_get() -> bool {
    autostart_task_exists() || legacy_run_key_exists()
}

/// 設定隨 Windows 開機自動啟動（改用工作排程器 LogonTrigger + HighestAvailable 以相容 UAC）
pub fn auto_set(on: bool) -> bool {
    if !on {
        delete_legacy_run_key();
        let rc = run_exe(
            &sys_exe("schtasks.exe"),
            &format!("/Delete /TN \"{AUTOSTART_TASK}\" /F"),
        );
        // 刪除成功或原本不存在均視為關閉成功
        return rc == 0 || !autostart_task_exists();
    }

    let exe = current_exe_path();
    let user = std::env::var("USERNAME").unwrap_or_default();
    let dom = std::env::var("USERDOMAIN").unwrap_or_default();
    let user_id = if dom.is_empty() {
        user
    } else {
        format!("{dom}\\{user}")
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
         <RegistrationInfo><Description>nic-switch_x64 開機自動啟動（隱藏至系統匣）</Description></RegistrationInfo>\
         <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{}</UserId></LogonTrigger></Triggers>\
         <Principals><Principal id=\"Author\"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>\
         <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\
         <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Enabled>true</Enabled></Settings>\
         <Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>--tray</Arguments></Exec></Actions></Task>",
        xml_escape(&user_id),
        xml_escape(&user_id),
        xml_escape(&exe),
    );

    let seq = AUTOSTART_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "nicswitch_autostart_{}_{seq}.xml",
        std::process::id()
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
            "/Create /TN \"{AUTOSTART_TASK}\" /XML \"{}\" /F",
            tmp.display()
        ),
    );
    let _ = fs::remove_file(&tmp);
    if rc == 0 {
        delete_legacy_run_key();
        true
    } else {
        false
    }
}

/// 追加排程／錯誤記錄至 nic-switch_x64.log（不取得 APP_DATA 鎖，確保 panic hook 安全）
pub fn append_log(msg: &str) {
    let log_path = if let Some(cell) = LOG_PATH_CACHE.get() {
        cell.lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    } else {
        let exe = current_exe_path();
        Path::new(&exe)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("nic-switch_x64.log")
    };
    let st = unsafe { GetLocalTime() };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}\r\n",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, msg
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = f.write_all(line.as_bytes());
    }
}
