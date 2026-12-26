// 網路核心：WMI 網卡列舉、IP Helper 參數與流量取樣、WLAN API 掃描／連線、netsh 方案套用與啟動環境檢查

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows::core::{BSTR, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, BOOL, ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HANDLE,
    HANDLE_FLAG_INHERIT, MAX_PATH, S_OK, WAIT_TIMEOUT,
};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MB_ERR_INVALID_CHARS};
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceGuidToLuid, GetAdaptersAddresses, GetIfEntry2,
    GAA_FLAG_INCLUDE_ALL_INTERFACES, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST,
    GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DHCP_ENABLED, MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::NetworkManagement::WiFi::{
    WlanCloseHandle, WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, WlanScan,
    WlanSetProfile, dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
    wlan_interface_state_connected, wlan_intf_opcode_current_connection, DOT11_AUTH_ALGO_RSNA,
    DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3_SAE,
    DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, ReadFile, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::Com::{
    CLSIDFromString, CoCreateInstance, CoSetProxyBlanket, StringFromGUID2, CLSCTX_INPROC_SERVER,
    EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, TerminateProcess,
    WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
};
use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_BSTR, VT_I4};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING};

use crate::common::{
    current_exe_path, from_pcwstr, from_wide_slice, to_wide, xml_escape, Info, Nic, Prof, Traf,
    WNet, Wlan, ZeroingString, ZeroingWide,
};
use crate::config::prof_ok;

/// 驗證 IPv4 字串格式
pub fn valid_ip(s: &str) -> bool {
    s.parse::<Ipv4Addr>().is_ok()
}

/// 驗證 IPv4 子網路遮罩（須為合法 IPv4 且為非零連續前導 1 位元，例如 255.255.255.0）
pub fn valid_mask(s: &str) -> bool {
    let Ok(ip) = s.parse::<Ipv4Addr>() else {
        return false;
    };
    let v = u32::from(ip);
    v != 0 && (!v).wrapping_add(1).is_power_of_two()
}

/// 驗證 WPA2-PSK 密碼並回傳對應的 WLAN Profile keyType（8–63 字元為 passPhrase；64 位十六進位為 networkKey）
pub fn validate_wpa2_key(pwd: &str) -> Result<&'static str, &'static str> {
    let char_len = pwd.chars().count();
    if (8..=63).contains(&char_len) {
        Ok("passPhrase")
    } else if pwd.len() == 64 && pwd.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok("networkKey")
    } else {
        Err("請輸入有效密碼（WPA2 密碼為 8–63 個字元，或 64 位十六進位金鑰）")
    }
}

/// 驗證網卡名稱不含不安全字元（雙引號、控制字元、結尾反斜線）
pub fn valid_nic_name(nic: &str) -> bool {
    !nic.is_empty()
        && !nic.contains('"')
        && !nic.ends_with('\\')
        && !nic.chars().any(|c| c.is_control())
}

/// 格式化網速（B/s、KB/s、MB/s）
pub fn fmt_rate(b: f64) -> String {
    if b < 1024.0 {
        format!("{:.0} B/s", b.max(0.0))
    } else if b < 1_048_576.0 {
        format!("{:.1} KB/s", b / 1024.0)
    } else {
        format!("{:.2} MB/s", b / 1_048_576.0)
    }
}

/// 取得系統目錄下執行檔路徑（如 C:\Windows\System32\netsh.exe）
pub fn sys_exe(name: &str) -> String {
    let mut buf = [0u16; MAX_PATH as usize];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    let dir = if len > 0 && len <= buf.len() {
        String::from_utf16_lossy(&buf[..len])
    } else {
        r"C:\Windows\System32".to_string()
    };
    format!("{dir}\\{name}")
}

/// 將系統工具輸出位元組解碼為字串（優先 UTF-8，回退 OEM 頁碼）
fn decode_console_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    unsafe {
        let len = MultiByteToWideChar(CP_OEMCP, MB_ERR_INVALID_CHARS, bytes, None);
        let len = if len > 0 {
            len
        } else {
            MultiByteToWideChar(CP_OEMCP, Default::default(), bytes, None)
        };
        if len <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut wide = vec![0u16; len as usize];
        MultiByteToWideChar(CP_OEMCP, Default::default(), bytes, Some(&mut wide));
        String::from_utf16_lossy(&wide)
    }
}

/// 執行外部命令並擷取 stdout/stderr，附逾時終止保護避免子行程卡死殘留
pub fn run_exe_capture(exe: &str, args: &str, timeout_ms: u32) -> (i32, String) {
    unsafe {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: BOOL(1),
        };
        let mut rd = HANDLE::default();
        let mut wr = HANDLE::default();
        if CreatePipe(&mut rd, &mut wr, Some(&sa), 0).is_err() {
            return (-1, String::new());
        }
        let _ = windows::Win32::Foundation::SetHandleInformation(rd, HANDLE_FLAG_INHERIT.0, Default::default());

        let mut cmd_w = to_wide(&format!("\"{exe}\" {args}"));
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdOutput: wr,
            hStdError: wr,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessW(
            PCWSTR::null(),
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            true,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(wr);
        if ok.is_err() {
            let _ = CloseHandle(rd);
            return (-1, String::new());
        }

        // 在背景執行緒讀取 pipe，主執行緒以 timeout 等待行程結束
        let rd_raw = rd.0;
        let reader = thread::spawn(move || {
            let h = HANDLE(rd_raw);
            let mut out = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let mut n = 0u32;
                let res = ReadFile(h, Some(&mut buf), Some(&mut n), None);
                if res.is_err() || n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n as usize]);
            }
            let _ = CloseHandle(h);
            out
        });

        let wait = WaitForSingleObject(pi.hProcess, timeout_ms);
        let ec = if wait == WAIT_TIMEOUT {
            let _ = TerminateProcess(pi.hProcess, 1);
            WaitForSingleObject(pi.hProcess, 2000);
            -2
        } else {
            let mut code = 1u32;
            let _ = GetExitCodeProcess(pi.hProcess, &mut code);
            code as i32
        };
        let _ = CloseHandle(pi.hProcess);
        let _ = CloseHandle(pi.hThread);

        let bytes = reader.join().unwrap_or_default();
        (ec, decode_console_bytes(&bytes))
    }
}

/// 執行外部程式（60 秒逾時自動終止）
pub fn run_exe(exe: &str, args: &str) -> i32 {
    run_exe_capture(exe, args, 60_000).0
}

pub fn run_cmd_capture(args: &str) -> (i32, String) {
    run_exe_capture(&sys_exe("netsh.exe"), args, 60_000)
}

/// 啟用或停用網卡（回傳 (exit_code, 訊息)）
pub fn set_nic_admin(nic: &str, enable: bool) -> (i32, String) {
    if !valid_nic_name(nic) {
        return (1, "網卡名稱含不支援字元".to_string());
    }
    let state = if enable { "enabled" } else { "disabled" };
    let (rc, _) = run_cmd_capture(&format!("interface set interface name=\"{nic}\" admin={state}"));
    if rc != 0 {
        (rc, "操作失敗（請確認以系統管理員身分執行）".to_string())
    } else if enable {
        (0, format!("已啟用 {nic}"))
    } else {
        (0, format!("已停用 {nic}"))
    }
}

/// 啟動環境相依性檢查；缺少元件或權限不足時彈出提示視窗並附修復指令
pub fn check_env() {
    let mut msg = String::new();
    unsafe {
        if GetFileAttributesW(PCWSTR(to_wide(&sys_exe("netsh.exe")).as_ptr()))
            == INVALID_FILE_ATTRIBUTES
        {
            msg.push_str(
                "缺少 netsh.exe。請以系統管理員開啟「命令提示字元」執行：\r\nsfc /scannow\r\n\r\n",
            );
        }
        if GetFileAttributesW(PCWSTR(to_wide(&sys_exe("schtasks.exe")).as_ptr()))
            == INVALID_FILE_ATTRIBUTES
        {
            msg.push_str(
                "缺少 schtasks.exe（排程功能需要）。請以系統管理員開啟「命令提示字元」執行：\r\nsfc /scannow\r\n\r\n",
            );
        }

        let mut token = HANDLE::default();
        let mut te = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_ok() {
            let _ = GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut te as *mut _ as *mut _),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            );
            let _ = CloseHandle(token);
        }
        if te.TokenIsElevated == 0 {
            let exe = current_exe_path();
            msg.push_str(&format!(
                "未以系統管理員身分執行，無法變更網卡。請在程式上按右鍵選「以系統管理員身分執行」，\r\n\
                 或以系統管理員開啟「命令提示字元」執行：\r\nstart /wait \"\" \"{exe}\"\r\n\r\n"
            ));
        }

        for (dll, label) in [
            ("iphlpapi.dll", "缺少 iphlpapi.dll。請執行：\r\nsfc /scannow\r\n\r\n"),
            (
                "wlanapi.dll",
                "缺少 wlanapi.dll（Wi-Fi 功能需要）。請執行：\r\nsfc /scannow\r\n\r\n",
            ),
        ] {
            match LoadLibraryW(PCWSTR(to_wide(dll).as_ptr())) {
                Ok(h) => {
                    let _ = FreeLibrary(h);
                }
                Err(_) => msg.push_str(label),
            }
        }

        // 測試 WMI 連線（列出網卡需要）
        let mut wmi_ok = false;
        if let Ok(loc) =
            CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER)
        {
            let ns = BSTR::from(r"ROOT\CIMV2");
            if loc
                .ConnectServer(&ns, &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
                .is_ok()
            {
                wmi_ok = true;
            }
        }
        if !wmi_ok {
            msg.push_str(
                "無法連線至 WMI 服務（ROOT\\CIMV2），將無法列出網卡。請以系統管理員執行：\r\n\
                 net start winmgmt\r\nwinmgmt /verifyrepository\r\n",
            );
        }

        if !msg.is_empty() {
            let m_w = to_wide(&msg);
            let t_w = to_wide("環境檢查");
            MessageBoxW(None, PCWSTR(m_w.as_ptr()), PCWSTR(t_w.as_ptr()), MB_ICONWARNING);
        }
    }
}

unsafe fn sa_ipv4(a: &SOCKET_ADDRESS) -> String {
    if a.lpSockaddr.is_null() {
        return String::new();
    }
    if (*a.lpSockaddr).sa_family != AF_INET {
        return String::new();
    }
    let sin = &*(a.lpSockaddr as *const SOCKADDR_IN);
    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
    ip.to_string()
}

/// 透過 GetAdaptersAddresses 收集各介面 IPv4、遮罩、閘道、DNS、MAC、DHCP、MTU、速度
pub fn ip_map() -> BTreeMap<String, Info> {
    let mut map = BTreeMap::new();
    unsafe {
        let mut len: u32 = 32768;
        let flags = GAA_FLAG_INCLUDE_ALL_INTERFACES
            | GAA_FLAG_SKIP_ANYCAST
            | GAA_FLAG_SKIP_MULTICAST
            | GAA_FLAG_INCLUDE_GATEWAYS;
        let mut buf: Vec<u8>;
        loop {
            buf = vec![0u8; len as usize];
            let r = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut len,
            );
            if r == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if r != ERROR_SUCCESS.0 {
                return map;
            }
            break;
        }

        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            let mut info = Info::default();
            let desc = from_pcwstr(PCWSTR(a.Description.0));
            let mut d = format!("說明：{desc}\r\n");

            let mac_len = (a.PhysicalAddressLength as usize).min(a.PhysicalAddress.len()).min(20);
            let mac = a.PhysicalAddress[..mac_len]
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join("-");
            d.push_str(&format!("MAC：{mac}\r\n"));

            let dh = (a.Anonymous2.Flags & IP_ADAPTER_DHCP_ENABLED) != 0;
            info.dhcp_enabled = dh;
            d.push_str(&format!("DHCP：{}", if dh { "已啟用" } else { "未啟用" }));
            if dh && !a.Dhcpv4Server.lpSockaddr.is_null() {
                let srv = sa_ipv4(&a.Dhcpv4Server);
                if !srv.is_empty() {
                    d.push_str(&format!("（伺服器 {srv}）"));
                }
            }
            d.push_str("\r\n");

            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                let ua = &*u;
                let ip = sa_ipv4(&ua.Address);
                if !ip.is_empty() {
                    if !info.ip.is_empty() {
                        info.ip.push_str(", ");
                    }
                    info.ip.push_str(&ip);
                    let mask_u32 = if ua.OnLinkPrefixLength == 0 {
                        0u32
                    } else if ua.OnLinkPrefixLength >= 32 {
                        u32::MAX
                    } else {
                        u32::MAX << (32 - ua.OnLinkPrefixLength)
                    };
                    let mask = Ipv4Addr::from(mask_u32);
                    d.push_str(&format!("IPv4 位址：{ip}\r\n子網路遮罩：{mask}\r\n"));
                }
                u = ua.Next;
            }

            d.push_str("預設閘道：");
            let mut g = a.FirstGatewayAddress;
            while !g.is_null() {
                let ga = sa_ipv4(&(*g).Address);
                if !ga.is_empty() {
                    d.push_str(&ga);
                    d.push(' ');
                }
                g = (*g).Next;
            }

            d.push_str("\r\nDNS 伺服器：");
            let mut s2 = a.FirstDnsServerAddress;
            while !s2.is_null() {
                let da = sa_ipv4(&(*s2).Address);
                if !da.is_empty() {
                    d.push_str(&da);
                    d.push(' ');
                }
                s2 = (*s2).Next;
            }

            let suffix = from_pcwstr(PCWSTR(a.DnsSuffix.0));
            d.push_str(&format!("\r\nDNS 尾碼：{suffix}\r\n"));

            if a.TransmitLinkSpeed != 0 && a.TransmitLinkSpeed != u64::MAX {
                d.push_str(&format!(
                    "連線速度：{} Mbps\r\n",
                    a.TransmitLinkSpeed / 1_000_000
                ));
            }
            d.push_str(&format!(
                "MTU：{}\r\n介面索引：{}",
                a.Mtu, a.Anonymous1.Anonymous.IfIndex
            ));
            info.detail = d;

            let fname = from_pcwstr(PCWSTR(a.FriendlyName.0));
            if !fname.is_empty() {
                map.insert(fname, info);
            }
            cur = a.Next;
        }
    }
    map
}

fn guid_to_upper_string(g: &GUID) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { StringFromGUID2(g, &mut buf) } as usize;
    if n > 1 {
        String::from_utf16_lossy(&buf[..n - 1]).to_uppercase()
    } else {
        String::new()
    }
}

/// 無線網卡：GUID（大寫） -> 訊號品質與 SSID
pub fn wlan_info() -> BTreeMap<String, Wlan> {
    let mut map = BTreeMap::new();
    unsafe {
        let mut ver = 0u32;
        let mut h = HANDLE::default();
        if WlanOpenHandle(2, None, &mut ver, &mut h) != ERROR_SUCCESS.0 {
            return map;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        if WlanEnumInterfaces(h, None, &mut list) == ERROR_SUCCESS.0 && !list.is_null() {
            let count = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), count);
            for f in items {
                let guid_str = guid_to_upper_string(&f.InterfaceGuid);
                let mut w = Wlan::default();
                if f.isState == wlan_interface_state_connected {
                    let mut sz = 0u32;
                    let mut data: *mut std::ffi::c_void = null_mut();
                    if WlanQueryInterface(
                        h,
                        &f.InterfaceGuid,
                        wlan_intf_opcode_current_connection,
                        None,
                        &mut sz,
                        &mut data,
                        None,
                    ) == ERROR_SUCCESS.0
                        && !data.is_null()
                    {
                        let attr = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                        w.pct = attr.wlanAssociationAttributes.wlanSignalQuality as i32;
                        let ss = &attr.wlanAssociationAttributes.dot11Ssid;
                        let slen = (ss.uSSIDLength as usize).min(ss.ucSSID.len());
                        w.ssid = String::from_utf8_lossy(&ss.ucSSID[..slen]).into_owned();
                        WlanFreeMemory(data);
                    }
                }
                if !guid_str.is_empty() {
                    map.insert(guid_str, w);
                }
            }
            WlanFreeMemory(list as *const _);
        }
        WlanCloseHandle(h, None);
    }
    map
}

pub fn sig_level_of(pct: i32) -> i32 {
    if pct >= 70 {
        1
    } else if pct >= 40 {
        2
    } else {
        3
    }
}

pub fn sig_text_of(pct: i32) -> String {
    let lv = match sig_level_of(pct) {
        1 => "優",
        2 => "良",
        _ => "劣",
    };
    format!("{lv} ({pct}%)")
}

pub fn sec_text_of(w: &WNet) -> &'static str {
    if !w.secured {
        return "開放";
    }
    match w.auth {
        DOT11_AUTH_ALGO_RSNA_PSK => "WPA2-個人",
        DOT11_AUTH_ALGO_WPA3_SAE => "WPA3-個人",
        DOT11_AUTH_ALGO_RSNA => "WPA2-企業",
        DOT11_AUTH_ALGO_WPA => "WPA-企業",
        DOT11_AUTH_ALGO_WPA_PSK => "WPA-個人",
        _ => "加密",
    }
}

pub fn wlan_open_for(guid_str: &str) -> Option<(HANDLE, GUID)> {
    let w = to_wide(guid_str);
    unsafe {
        let g = CLSIDFromString(PCWSTR(w.as_ptr())).ok()?;
        let mut ver = 0u32;
        let mut h = HANDLE::default();
        if WlanOpenHandle(2, None, &mut ver, &mut h) == ERROR_SUCCESS.0 {
            Some((h, g))
        } else {
            None
        }
    }
}

pub fn wlan_rescan(h: HANDLE, g: &GUID) {
    unsafe {
        WlanScan(h, g, None, None, None);
    }
}

/// 取得附近無線網路（依 SSID 去重，正確保留已連線／已儲存狀態與設定檔名稱）
pub fn wlan_networks(h: HANDLE, g: &GUID) -> Vec<WNet> {
    let mut out: Vec<WNet> = Vec::new();
    unsafe {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        if WlanGetAvailableNetworkList(h, g, 0, None, &mut list) != ERROR_SUCCESS.0 || list.is_null()
        {
            return out;
        }
        let count = (*list).dwNumberOfItems as usize;
        let items = std::slice::from_raw_parts((*list).Network.as_ptr(), count);
        for a in items {
            let slen = (a.dot11Ssid.uSSIDLength as usize).min(a.dot11Ssid.ucSSID.len());
            if slen == 0 {
                continue;
            }
            let w = WNet {
                ssid: String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..slen]).into_owned(),
                pct: a.wlanSignalQuality as i32,
                secured: a.bSecurityEnabled.as_bool(),
                connectable: a.bNetworkConnectable.as_bool(),
                connected: (a.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0,
                saved: (a.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0,
                profile: from_wide_slice(&a.strProfileName),
                auth: a.dot11DefaultAuthAlgorithm,
                cipher: a.dot11DefaultCipherAlgorithm,
            };
            if let Some(o) = out.iter_mut().find(|o| o.ssid == w.ssid) {
                let cn = o.connected || w.connected;
                let sv = o.saved || w.saved;
                let pf = if w.connected && !w.profile.is_empty() {
                    w.profile.clone()
                } else if !o.profile.is_empty() {
                    o.profile.clone()
                } else {
                    w.profile.clone()
                };
                if (w.connected && !o.connected) || (w.connected == o.connected && w.pct > o.pct) {
                    *o = w;
                }
                o.connected = cn;
                o.saved = sv;
                o.profile = pf;
            } else {
                out.push(w);
            }
        }
        WlanFreeMemory(list as *const _);
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| b.pct.cmp(&a.pct)));
    out
}

pub fn wlan_current(h: HANDLE, g: &GUID) -> Option<String> {
    unsafe {
        let mut sz = 0u32;
        let mut data: *mut std::ffi::c_void = null_mut();
        if WlanQueryInterface(
            h,
            g,
            wlan_intf_opcode_current_connection,
            None,
            &mut sz,
            &mut data,
            None,
        ) != ERROR_SUCCESS.0
            || data.is_null()
        {
            return None;
        }
        let attr = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
        let res = if attr.isState == wlan_interface_state_connected {
            let ss = &attr.wlanAssociationAttributes.dot11Ssid;
            let slen = (ss.uSSIDLength as usize).min(ss.ucSSID.len());
            Some(String::from_utf8_lossy(&ss.ucSSID[..slen]).into_owned())
        } else {
            None
        };
        WlanFreeMemory(data);
        res
    }
}

/// 連線到指定無線網路（支援已儲存網路、開放網路與 WPA2-個人），回傳 (是否成功, 訊息)
pub fn wlan_connect_net(
    h: HANDLE,
    g: &GUID,
    n: &WNet,
    pwd: &str,
    cancel: Option<&AtomicBool>,
) -> (bool, String) {
    let mut created = false;
    let mut prof = if n.profile.is_empty() {
        n.ssid.clone()
    } else {
        n.profile.clone()
    };

    if !n.saved {
        if !n.connectable {
            return (false, "此網路目前無法連線".to_string());
        }
        if n.secured && n.auth != DOT11_AUTH_ALGO_RSNA_PSK {
            return (
                false,
                "此網路的驗證方式（企業、WPA3 等）尚不支援由本程式新增，請先用 Windows 連線一次"
                    .to_string(),
            );
        }
        let sec = if n.secured {
            let key_type = match validate_wpa2_key(pwd) {
                Ok(kt) => kt,
                Err(msg) => return (false, msg.to_string()),
            };
            let enc = if n.cipher == DOT11_CIPHER_ALGO_TKIP {
                "TKIP"
            } else {
                "AES"
            };
            let pwd_esc = ZeroingString(xml_escape(pwd));
            ZeroingString(format!(
                "<authEncryption><authentication>WPA2PSK</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption>\
                 <sharedKey><keyType>{key_type}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
                pwd_esc.0
            ))
        } else {
            ZeroingString(
                "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>"
                    .to_string(),
            )
        };
        let ssid_esc = xml_escape(&n.ssid);
        let xml = ZeroingString(format!(
            "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
             <name>{ssid_esc}</name><SSIDConfig><SSID><name>{ssid_esc}</name></SSID></SSIDConfig>\
             <connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>{}</security></MSM></WLANProfile>",
            sec.0
        ));
        let xml_w = ZeroingWide(to_wide(&xml.0));
        let mut reason = 0u32;
        let rc = unsafe {
            WlanSetProfile(
                h,
                g,
                0,
                PCWSTR(xml_w.0.as_ptr()),
                PCWSTR::null(),
                true,
                None,
                &mut reason,
            )
        };
        if rc != ERROR_SUCCESS.0 {
            return (false, "建立無線設定失敗（密碼或名稱格式不符）".to_string());
        }
        created = true;
        prof = n.ssid.clone();
    }

    let prof_w = to_wide(&prof);
    let cp = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(prof_w.as_ptr()),
        pDot11Ssid: null_mut(),
        pDesiredBssidList: null_mut(),
        dot11BssType: dot11_BSS_type_infrastructure,
        dwFlags: 0,
    };
    let rc = unsafe { WlanConnect(h, g, &cp, None) };
    if rc != ERROR_SUCCESS.0 {
        if created {
            unsafe {
                WlanDeleteProfile(h, g, PCWSTR(prof_w.as_ptr()), None);
            }
        }
        return (false, "連線要求失敗".to_string());
    }

    for _ in 0..30 {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return (false, "已取消等待連線".to_string());
        }
        if wlan_current(h, g).as_deref() == Some(n.ssid.as_str()) {
            return (true, format!("已連線到 {}", n.ssid));
        }
        thread::sleep(Duration::from_millis(500));
    }

    if created {
        unsafe {
            WlanDeleteProfile(h, g, PCWSTR(prof_w.as_ptr()), None);
        }
    }
    let hint = if n.saved {
        "（請確認已儲存的設定／密碼是否正確）"
    } else {
        "（密碼可能錯誤，已移除新建的設定）"
    };
    (false, format!("連線逾時或失敗{hint}"))
}

pub fn wlan_disconnect(h: HANDLE, g: &GUID) -> bool {
    unsafe { WlanDisconnect(h, g, None) == ERROR_SUCCESS.0 }
}

pub fn wlan_close(h: HANDLE) {
    unsafe {
        WlanCloseHandle(h, None);
    }
}

unsafe fn wmi_get_str(obj: &IWbemClassObject, name: &str) -> String {
    let w = to_wide(name);
    let mut v = VARIANT::default();
    let mut out = String::new();
    if obj.Get(PCWSTR(w.as_ptr()), 0, &mut v, None, None).is_ok() {
        let vt = v.Anonymous.Anonymous.vt;
        if vt == VT_BSTR {
            let bstr = &*v.Anonymous.Anonymous.Anonymous.bstrVal;
            out = bstr.to_string();
        }
        let _ = VariantClear(&mut v);
    }
    out
}

unsafe fn wmi_get_i32(obj: &IWbemClassObject, name: &str) -> Option<i32> {
    let w = to_wide(name);
    let mut v = VARIANT::default();
    let mut out = None;
    if obj.Get(PCWSTR(w.as_ptr()), 0, &mut v, None, None).is_ok() {
        let vt = v.Anonymous.Anonymous.vt;
        if vt == VT_I4 {
            out = Some(v.Anonymous.Anonymous.Anonymous.lVal);
        }
        let _ = VariantClear(&mut v);
    }
    out
}

/// 透過 WMI Win32_NetworkAdapter 列出與 Windows「網路連線」一致的網卡清單
pub fn enum_nics() -> Vec<Nic> {
    let mut out = Vec::new();
    let ips = ip_map();
    let wl_map = wlan_info();

    unsafe {
        let Ok(loc) =
            CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        let ns = BSTR::from(r"ROOT\CIMV2");
        let Ok(svc) = loc.ConnectServer(
            &ns,
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        ) else {
            return out;
        };
        let _ = CoSetProxyBlanket(
            &svc,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        let lang = BSTR::from("WQL");
        let query = BSTR::from(
            "SELECT NetConnectionID,Name,ConfigManagerErrorCode,NetConnectionStatus,AdapterTypeId,GUID \
             FROM Win32_NetworkAdapter WHERE NetConnectionID IS NOT NULL",
        );
        let Ok(enm) = svc.ExecQuery(
            &lang,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        ) else {
            return out;
        };

        loop {
            let mut objs = [None];
            let mut ret = 0u32;
            let hr = enm.Next(WBEM_INFINITE, &mut objs, &mut ret);
            if hr != S_OK || ret == 0 {
                break;
            }
            let Some(o) = &objs[0] else { break };
            let name = wmi_get_str(o, "NetConnectionID");
            if name.is_empty() {
                continue;
            }
            let desc = wmi_get_str(o, "Name");
            let err_code = wmi_get_i32(o, "ConfigManagerErrorCode");
            let net_status = wmi_get_i32(o, "NetConnectionStatus").unwrap_or(-1);
            let adapter_type = wmi_get_i32(o, "AdapterTypeId");
            let guid = wmi_get_str(o, "GUID").to_uppercase();

            let wi = wl_map.get(&guid);
            let is_wl = wi.is_some()
                || adapter_type == Some(9)
                || desc.contains("Wireless")
                || desc.contains("Wi-Fi")
                || desc.contains("802.11");

            let status = if err_code == Some(22) {
                "已停用"
            } else if net_status == 2 {
                "已連線"
            } else {
                "未連線"
            }
            .to_string();

            let mut nic = Nic {
                name,
                desc,
                nic_type: if is_wl { "無線" } else { "有線" }.to_string(),
                ip: String::new(),
                status,
                detail: String::new(),
                signal: String::new(),
                guid,
                sig_level: 0,
                sig_pct: -1,
            };

            if let Some(info) = ips.get(&nic.name) {
                nic.detail = info.detail.clone();
                if nic.status != "已停用" {
                    nic.ip = info.ip.clone();
                }
            } else {
                nic.detail = format!("說明：{}\r\n（無網路參數資料）", nic.desc);
            }
            if nic.status == "已停用" {
                nic.detail.push_str("\r\n（此網卡已停用）");
            }
            if let Some(w) = wi {
                if nic.status == "已連線" && w.pct >= 0 {
                    nic.sig_pct = w.pct;
                    nic.sig_level = sig_level_of(w.pct);
                    nic.signal = sig_text_of(w.pct);
                    nic.detail.push_str(&format!(
                        "\r\nWi-Fi 網路 (SSID)：{}\r\n訊號強度：{}",
                        w.ssid, nic.signal
                    ));
                }
            }
            out.push(nic);
        }
    }
    out
}

/// 讀取指定 GUID 介面的累計進出位元組數
pub fn if_octets(guid: &str) -> Option<(u64, u64)> {
    let w = to_wide(guid);
    unsafe {
        let g = CLSIDFromString(PCWSTR(w.as_ptr())).ok()?;
        let mut luid = NET_LUID_LH::default();
        ConvertInterfaceGuidToLuid(&g, &mut luid).ok()?;
        let mut row = MIB_IF_ROW2 {
            InterfaceLuid: luid,
            ..Default::default()
        };
        GetIfEntry2(&mut row).ok()?;
        Some((row.InOctets, row.OutOctets))
    }
}

pub fn traf_of<'a>(traf_map: &'a BTreeMap<String, Traf>, n: &Nic) -> Option<&'a Traf> {
    if n.status != "已連線" {
        return None;
    }
    traf_map.get(&n.guid).filter(|t| t.has)
}

/// 取第一個 IPv4 轉為 u32（供排序用）
pub fn ip_num(s: &str) -> u32 {
    let first = s.split(',').next().unwrap_or("").trim();
    first.parse::<Ipv4Addr>().map(u32::from).unwrap_or(0)
}

pub fn is_already_dhcp_msg(output: &str) -> bool {
    let lower = output.to_ascii_lowercase();
    output.contains("已啟用 DHCP")
        || output.contains("已經啟用 DHCP")
        || lower.contains("dhcp is already enabled")
        || lower.contains("already enabled on this interface")
}

/// 套用網路方案至指定網卡，回傳 (是否成功, 訊息)
pub fn apply_profile(nic: &str, p: &Prof) -> (bool, String) {
    if !valid_nic_name(nic) {
        return (false, "網卡名稱含不支援字元".to_string());
    }
    let q = format!("name=\"{nic}\"");
    let mut failed = false;

    if p.dhcp {
        let (rc1, out1) = run_cmd_capture(&format!("interface ip set address {q} source=dhcp"));
        if rc1 != 0 && !is_already_dhcp_msg(&out1) {
            failed = true;
        }
        let (rc2, out2) = run_cmd_capture(&format!("interface ip set dnsservers {q} source=dhcp"));
        if rc2 != 0 && !is_already_dhcp_msg(&out2) {
            failed = true;
        }
    } else {
        if !prof_ok(p) {
            return (
                false,
                "IP 格式錯誤（固定 IP 需有效 IP／遮罩，填寫其他 DNS 時須同時填寫慣用 DNS）"
                    .to_string(),
            );
        }
        let gw_part = if p.gw.is_empty() {
            String::new()
        } else {
            format!(" {}", p.gw)
        };
        let (rc1, _) = run_cmd_capture(&format!(
            "interface ip set address {q} static {} {}{gw_part}",
            p.ip, p.mask
        ));
        if rc1 != 0 {
            failed = true;
        }
        if p.dns1.is_empty() {
            let (rc2, out2) =
                run_cmd_capture(&format!("interface ip set dnsservers {q} source=dhcp"));
            if rc2 != 0 && !is_already_dhcp_msg(&out2) {
                failed = true;
            }
        } else {
            let (rc2, _) = run_cmd_capture(&format!(
                "interface ip set dnsservers {q} static {} primary validate=no",
                p.dns1
            ));
            if rc2 != 0 {
                failed = true;
            }
            if !p.dns2.is_empty() {
                let (rc3, _) = run_cmd_capture(&format!(
                    "interface ip add dnsservers {q} {} index=2 validate=no",
                    p.dns2
                ));
                if rc3 != 0 {
                    failed = true;
                }
            }
        }
    }

    if failed {
        (false, "套用失敗（netsh 回傳錯誤）".to_string())
    } else {
        (true, format!("已套用「{}」至 {nic}", p.name))
    }
}
