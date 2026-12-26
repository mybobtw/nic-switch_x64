// 共用資料結構、控制項 ID、自訂視窗訊息與字串工具

use std::collections::BTreeMap;
use std::ptr::write_volatile;
use std::sync::{Mutex, MutexGuard, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGORITHM, DOT11_CIPHER_ALGO_NONE,
    DOT11_CIPHER_ALGORITHM,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

pub const APP_VER: &str = env!("APP_VER");
pub const MAX_PROF: usize = 20;

// 控制項與計時器 ID（維持與原版相同配置）
pub const ID_TAB: i32 = 100;
pub const ID_LIST: i32 = 101;
pub const ID_DETAIL: i32 = 102;
pub const ID_HELP: i32 = 103;
pub const ID_APPLYSEL: i32 = 104;
pub const ID_BTN_APPLY: i32 = 105;
pub const ID_BTN_ENABLE: i32 = 106;
pub const ID_BTN_DISABLE: i32 = 107;
pub const ID_BTN_REFRESH: i32 = 108;

pub const ID_P_SEL: i32 = 109;
pub const ID_P_NAME: i32 = 110;
pub const ID_P_DHCP: i32 = 111;
pub const ID_P_IP: i32 = 112;
pub const ID_P_MASK: i32 = 113;
pub const ID_P_GW: i32 = 114;
pub const ID_P_DNS1: i32 = 115;
pub const ID_P_DNS2: i32 = 116;
pub const ID_P_SAVE: i32 = 117;
pub const ID_P_ADD: i32 = 118;
pub const ID_P_DEL: i32 = 119;

pub const ID_S_LIST: i32 = 120;
pub const ID_S_ACT: i32 = 121;
pub const ID_S_EN: i32 = 122;
pub const ID_S_NIC: i32 = 123;
pub const ID_S_PROF: i32 = 124;
pub const ID_S_MODE: i32 = 125;
pub const ID_S_DAY: i32 = 126;
pub const ID_S_HH: i32 = 127;
pub const ID_S_MM: i32 = 128;
pub const ID_S_ADD: i32 = 129;
pub const ID_S_UPD: i32 = 130;
pub const ID_S_DEL: i32 = 131;

pub const ID_O_AUTO: i32 = 132;
pub const ID_STATUS: i32 = 133;
pub const ID_THEME: i32 = 134;

pub const ID_TM_POLL: usize = 900;
pub const ID_TM_TRAF: usize = 902;
pub const ID_TM_BLINK: usize = 903;

pub const ID_TRAY_SHOW: i32 = 950;
pub const ID_TRAY_EXIT: i32 = 951;

// 自訂視窗訊息
pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_BRINGOUT: u32 = WM_APP + 2; // 重複開啟時，第二個執行個體要求帶出主視窗
pub const WM_APP_DRAIN: u32 = WM_APP + 3; // 喚醒主執行緒自 mpsc 通道排空所有背景非同步事件

/// IPv4 網路方案
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prof {
    pub name: String,
    pub dhcp: bool,
    pub ip: String,
    pub mask: String,
    pub gw: String,
    pub dns1: String,
    pub dns2: String,
}

impl Default for Prof {
    fn default() -> Self {
        Self {
            name: String::new(),
            dhcp: true,
            ip: String::new(),
            mask: "255.255.255.0".to_string(),
            gw: String::new(),
            dns1: String::new(),
            dns2: String::new(),
        }
    }
}

/// 排程定義（action: 0 套用方案、1 啟用網卡、2 停用網卡；mode: 0 每日、1 每週）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sched {
    pub id: i32,
    pub en: bool,
    pub action: i32,
    pub nic: String,
    pub prof: usize,
    pub mode: i32,
    pub day: i32,
    pub hh: i32,
    pub mm: i32,
}

impl Default for Sched {
    fn default() -> Self {
        Self {
            id: 0,
            en: true,
            action: 0,
            nic: String::new(),
            prof: 0,
            mode: 0,
            day: 1,
            hh: 8,
            mm: 0,
        }
    }
}

/// 網卡項目
#[derive(Debug, Clone, Default)]
pub struct Nic {
    pub name: String,
    pub desc: String,
    pub nic_type: String,
    pub ip: String,
    pub status: String,
    pub detail: String,
    pub signal: String,
    pub guid: String,
    pub sig_level: i32,
    pub sig_pct: i32,
}

/// 無線網卡目前連線狀態
#[derive(Debug, Clone)]
pub struct Wlan {
    pub pct: i32,
    pub ssid: String,
}

impl Default for Wlan {
    fn default() -> Self {
        Self {
            pct: -1,
            ssid: String::new(),
        }
    }
}

/// IP Helper 查詢結果
#[derive(Debug, Clone, Default)]
pub struct Info {
    pub ip: String,
    pub detail: String,
    pub dhcp_enabled: bool,
}

/// 掃描到的可用無線網路
#[derive(Debug, Clone)]
pub struct WNet {
    pub ssid: String,
    pub profile: String,
    pub pct: i32,
    pub secured: bool,
    pub connectable: bool,
    pub connected: bool,
    pub saved: bool,
    pub auth: DOT11_AUTH_ALGORITHM,
    pub cipher: DOT11_CIPHER_ALGORITHM,
}

impl Default for WNet {
    fn default() -> Self {
        Self {
            ssid: String::new(),
            profile: String::new(),
            pct: 0,
            secured: false,
            connectable: true,
            connected: false,
            saved: false,
            auth: DOT11_AUTH_ALGO_80211_OPEN,
            cipher: DOT11_CIPHER_ALGO_NONE,
        }
    }
}

/// 網卡即時流量取樣
#[derive(Debug, Clone, Default)]
pub struct Traf {
    pub rx: u64,
    pub tx: u64,
    pub tick: u64,
    pub down: f64,
    pub up: f64,
    pub has: bool,
}

/// 全域設定與狀態（受 Mutex 保護，確保執行緒安全）
#[derive(Debug)]
pub struct AppData {
    pub profs: Vec<Prof>,
    pub scheds: Vec<Sched>,
    pub next_id: i32,
    pub cfg_path: String,
    pub theme_idx: usize,
    pub nics: Vec<Nic>,
    pub traf: BTreeMap<String, Traf>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            profs: Vec::new(),
            scheds: Vec::new(),
            next_id: 1,
            cfg_path: String::new(),
            theme_idx: 0,
            nics: Vec::new(),
            traf: BTreeMap::new(),
        }
    }
}

static APP_DATA: OnceLock<Mutex<AppData>> = OnceLock::new();

pub fn app_data() -> &'static Mutex<AppData> {
    APP_DATA.get_or_init(|| Mutex::new(AppData::default()))
}

/// 取得 AppData 互斥鎖（即使先前發生 panic 毒化亦可安全恢復，避免連鎖崩潰）
pub fn lock_app_data() -> MutexGuard<'static, AppData> {
    app_data().lock().unwrap_or_else(|e| e.into_inner())
}

/// RAII 敏感字串清零容器（離開作用域即以 volatile 覆寫清除）
pub struct ZeroingString(pub String);

impl Drop for ZeroingString {
    fn drop(&mut self) {
        let bytes = unsafe { self.0.as_bytes_mut() };
        for b in bytes.iter_mut() {
            unsafe { write_volatile(b, 0) };
        }
    }
}

/// RAII 敏感 UTF-16 緩衝區清零容器
pub struct ZeroingWide(pub Vec<u16>);

impl Drop for ZeroingWide {
    fn drop(&mut self) {
        for u in self.0.iter_mut() {
            unsafe { write_volatile(u, 0) };
        }
    }
}

/// 將 Rust `&str` 轉為以 NUL 結尾的 UTF-16 緩衝區
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 將以 NUL 結尾的 UTF-16 切片轉為 `String`
pub fn from_wide_slice(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// 將 `PCWSTR` 指標轉為 `String`
pub unsafe fn from_pcwstr(p: PCWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.0.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len))
}

/// XML 屬性／內容跳脫
pub fn xml_escape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// XML 實體還原
pub fn xml_unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            let mut ent = String::new();
            let mut closed = false;
            for ec in chars.by_ref() {
                if ec == ';' {
                    closed = true;
                    break;
                }
                ent.push(ec);
                if ent.len() > 10 {
                    break;
                }
            }
            if closed {
                match ent.as_str() {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        if let Ok(cp) = u32::from_str_radix(&ent[2..], 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                continue;
                            }
                        }
                        out.push('&');
                        out.push_str(&ent);
                        out.push(';');
                    }
                    _ if ent.starts_with('#') => {
                        if let Ok(cp) = ent[1..].parse::<u32>() {
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                continue;
                            }
                        }
                        out.push('&');
                        out.push_str(&ent);
                        out.push(';');
                    }
                    _ => {
                        out.push('&');
                        out.push_str(&ent);
                        out.push(';');
                    }
                }
            } else {
                out.push('&');
                out.push_str(&ent);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 嚴格解析非負整數（拒絕空字串與任何非 ASCII 數字字元）
pub fn parse_strict_uint(s: &str) -> Option<i32> {
    let t = s.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<i32>().ok()
}

/// 取得目前執行檔完整路徑
pub fn current_exe_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.to_string()))
        .unwrap_or_default()
}
