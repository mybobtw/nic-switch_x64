// 核心模組自動化測試（非系統管理員環境即可執行）

use std::fs;
use std::sync::Mutex;

use nic_switch::cli::{parse_day, parse_time, run_cli, set_test_output_capture};
use nic_switch::common::{lock_app_data, parse_strict_uint, AppData, Prof, Sched};
use nic_switch::config::{
    append_log, load_cfg, load_cfg_from_str, prof_ok, resolve_prof, save_all, save_theme,
    set_cfg_path,
};
use nic_switch::gui::try_acquire_single_instance;
use nic_switch::net::{
    apply_profile, enum_nics, is_already_dhcp_msg, set_nic_admin, valid_ip, valid_mask,
    valid_nic_name, validate_wpa2_key,
};
use nic_switch::sched::{dup_sched, exec_schedule};
use nic_switch::theme::make_tray_icon;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

// 避免多測試同時修改全域 APP_DATA
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_xml(tag: &str) -> String {
    std::env::temp_dir()
        .join(format!("nicswitch_rs_test_{tag}_{}.xml", std::process::id()))
        .to_string_lossy()
        .into_owned()
}

#[test]
fn test_xml_roundtrip_atomic_and_bounds() {
    let _g = TEST_LOCK.lock().unwrap();
    let path = temp_xml("roundtrip");
    let _ = fs::remove_file(&path);

    {
        set_cfg_path(path.clone());
        lock_app_data().theme_idx = 0;
    }
    load_cfg();
    assert_eq!(lock_app_data().profs.len(), 5);

    // 寫入含 XML 特殊字元的方案與排程
    {
        let mut d = lock_app_data();
        d.profs[0].name = "辦公 <A&B> \"主\"".to_string();
        d.profs[0].dhcp = false;
        d.profs[0].ip = "192.168.10.20".to_string();
        d.profs[0].mask = "255.255.255.0".to_string();
        d.profs[0].gw = "192.168.10.1".to_string();
        d.profs[0].dns1 = "1.1.1.1".to_string();
        d.profs[0].dns2 = "8.8.8.8".to_string();
        d.scheds.push(Sched {
            id: 1,
            en: true,
            action: 0,
            nic: "乙太網路".to_string(),
            prof: 0,
            mode: 1,
            day: 5,
            hh: 22,
            mm: 30,
        });
        d.next_id = 2;
    }
    assert!(save_all());

    // 僅更新主題，不應覆蓋磁碟上既有方案與排程
    lock_app_data().theme_idx = 6; // 沉穩石墨（深）
    assert!(save_theme());

    load_cfg();
    {
        let d = lock_app_data();
        assert_eq!(d.theme_idx, 6);
        assert_eq!(d.profs[0].name, "辦公 <A&B> \"主\"");
        assert!(!d.profs[0].dhcp);
        assert_eq!(d.profs[0].ip, "192.168.10.20");
        assert_eq!(d.scheds.len(), 1);
        assert_eq!(d.scheds[0].day, 5);
    }

    // 驗證負數 day 與越界欄位在載入時會被安全夾限，不會造成陣列越界
    let bad_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Config>
  <Theme name="未知主題"/>
  <Profiles><Profile id="1" name="P1" dhcp="1"/></Profiles>
  <Schedules nextId="1">
    <Schedule id="3" enabled="1" action="99" nic="Eth" profile="-5" mode="-2" day="-3" hour="45" minute="-10"/>
  </Schedules>
</Config>"#;
    let mut parsed = AppData::default();
    load_cfg_from_str(bad_xml, &mut parsed);
    assert_eq!(parsed.scheds.len(), 1);
    assert_eq!(parsed.scheds[0].action, 2);
    assert_eq!(parsed.scheds[0].mode, 0);
    assert_eq!(parsed.scheds[0].day, 0);
    assert_eq!(parsed.scheds[0].hh, 23);
    assert_eq!(parsed.scheds[0].mm, 0);
    assert_eq!(parsed.scheds[0].prof, 0);
    assert_eq!(parsed.next_id, 4);

    let _ = fs::remove_file(&path);
}

#[test]
fn test_validation_and_security_guards() {
    assert!(valid_ip("192.168.1.1"));
    assert!(!valid_ip("999.1.1.1"));
    assert!(!valid_ip("192.168.1"));

    // 子網路遮罩連續位元驗證
    assert!(valid_mask("255.255.255.0"));
    assert!(valid_mask("255.255.0.0"));
    assert!(valid_mask("255.255.255.252"));
    assert!(valid_mask("128.0.0.0"));
    assert!(valid_mask("255.255.255.255"));
    assert!(!valid_mask("0.0.0.0"));
    assert!(!valid_mask("255.0.255.0"));
    assert!(!valid_mask("192.168.1.1"));
    assert!(!valid_mask("not-a-mask"));

    // WPA2-PSK 密碼規則驗證（8–63 字元 passPhrase 或 64 位十六進位 networkKey）
    assert_eq!(validate_wpa2_key("12345678"), Ok("passPhrase"));
    assert_eq!(validate_wpa2_key(&"a".repeat(63)), Ok("passPhrase"));
    assert_eq!(validate_wpa2_key(&"aF09".repeat(16)), Ok("networkKey"));
    assert!(validate_wpa2_key("1234567").is_err());
    assert!(validate_wpa2_key(&"z".repeat(64)).is_err());
    assert!(validate_wpa2_key(&"a".repeat(65)).is_err());

    // DHCP 重複啟用訊息辨識
    assert!(is_already_dhcp_msg("此介面上已啟用 DHCP。"));
    assert!(is_already_dhcp_msg("DHCP is already enabled on this interface."));
    assert!(!is_already_dhcp_msg("存取被拒。"));

    // 網卡名稱拒絕雙引號、結尾反斜線與控制字元
    assert!(valid_nic_name("乙太網路 2"));
    assert!(!valid_nic_name("Eth\"0"));
    assert!(!valid_nic_name("Eth\\"));
    assert!(!valid_nic_name("Eth\n0"));
    assert!(!valid_nic_name(""));

    let (ec, msg) = set_nic_admin("Eth\"0", true);
    assert_ne!(ec, 0);
    assert!(msg.contains("不支援"));

    let (ok, msg) = apply_profile("Eth\\", &Prof::default());
    assert!(!ok);
    assert!(msg.contains("不支援"));

    // 非法子網路遮罩應被 prof_ok 拒絕
    let bad_mask_prof = Prof {
        name: "BadMask".to_string(),
        dhcp: false,
        ip: "10.0.0.2".to_string(),
        mask: "255.0.255.0".to_string(),
        gw: String::new(),
        dns1: String::new(),
        dns2: String::new(),
    };
    assert!(!prof_ok(&bad_mask_prof));

    // 僅填 DNS2 留空 DNS1 應被拒絕
    let mut p = Prof {
        name: "Static".to_string(),
        dhcp: false,
        ip: "10.0.0.2".to_string(),
        mask: "255.255.255.0".to_string(),
        gw: String::new(),
        dns1: String::new(),
        dns2: "8.8.8.8".to_string(),
    };
    assert!(!prof_ok(&p));
    p.dns1 = "1.1.1.1".to_string();
    assert!(prof_ok(&p));

    // 嚴格時間與整數驗證
    assert_eq!(parse_time("08:30"), Some((8, 30)));
    assert_eq!(parse_time("23:59"), Some((23, 59)));
    assert_eq!(parse_time("08:30abc"), None);
    assert_eq!(parse_time("24:00"), None);
    assert_eq!(parse_time(""), None);
    assert_eq!(parse_strict_uint("12"), Some(12));
    assert_eq!(parse_strict_uint("12a"), None);
    assert_eq!(parse_strict_uint(""), None);
    assert_eq!(parse_day("fri"), Some(5));
    assert_eq!(parse_day("五"), Some(5));
    assert_eq!(parse_day("7"), None);
}

#[test]
fn test_cli_profile_crud_and_schedule_reassignment() {
    let _g = TEST_LOCK.lock().unwrap();
    let path = temp_xml("cli_crud");
    let _ = fs::remove_file(&path);

    set_cfg_path(path.clone());
    load_cfg();
    // 建立一筆參照方案 6 的未啟用排程（不碰工作排程器）
    let run = |args: &[&str]| -> (Option<i32>, String) {
        set_test_output_capture(true);
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let rc = run_cli(&v);
        let out = set_test_output_capture(false);
        (rc, out)
    };

    let (rc, out) = run(&["version"]);
    assert_eq!(rc, Some(0));
    assert!(!out.trim().is_empty());

    let (rc, out) = run(&["profile-add", "--name", "測試方案", "--ip", "10.0.1.5", "--mask", "255.255.255.0"]);
    assert_eq!(rc, Some(0));
    assert!(out.contains("測試方案"));

    // 解析名稱與編號
    {
        let d = lock_app_data();
        assert_eq!(resolve_prof(&d.profs, "6"), Some(5));
        assert_eq!(resolve_prof(&d.profs, "測試方案"), Some(5));
    }

    // 放入一筆未啟用排程指向方案索引 5（第 6 組）
    {
        let mut d = lock_app_data();
        d.scheds.push(Sched {
            id: 99,
            en: false,
            action: 0,
            nic: "Eth".to_string(),
            prof: 5,
            mode: 0,
            day: 0,
            hh: 9,
            mm: 0,
        });
        assert!(dup_sched(&d.scheds, &d.scheds[0], None));
        assert!(!dup_sched(&d.scheds, &d.scheds[0], Some(0)));
    }
    assert!(save_all());

    let (rc, out) = run(&["profile-set", "--profile", "6", "--name", "改名方案"]);
    assert_eq!(rc, Some(0));
    assert!(out.contains("改名方案"));

    let (rc, out) = run(&["profiles", "--json"]);
    assert_eq!(rc, Some(0));
    let parsed: serde_json::Value = serde_json::from_str(&out).expect("profiles --json 應為合法 JSON");
    assert_eq!(parsed.as_array().unwrap().len(), 6);

    let (rc, out) = run(&["profile-delete", "--profile", "改名方案"]);
    assert_eq!(rc, Some(0));
    assert!(out.contains("改指"));
    assert_eq!(lock_app_data().scheds[0].prof, 0);

    // 找不到排程應回傳 2
    let (rc, _) = exec_schedule(99999);
    assert_eq!(rc, 2);

    let _ = fs::remove_file(&path);
}

#[test]
fn test_live_wmi_list_traffic_and_tray_icon() {
    let _g = TEST_LOCK.lock().unwrap();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let nics = enum_nics();
        // 驗證 list --json 產生合法 JSON
        set_test_output_capture(true);
        let rc = run_cli(&["list".to_string(), "--json".to_string()]);
        let out = set_test_output_capture(false);
        assert_eq!(rc, Some(0));
        let val: serde_json::Value = serde_json::from_str(&out).expect("list --json 應為合法 JSON");
        assert_eq!(val.as_array().unwrap().len(), nics.len());

        // 若系統有啟用中的網卡，測試 traffic --json（1 秒取樣）
        if nics.iter().any(|n| n.status != "已停用" && !n.guid.is_empty()) {
            set_test_output_capture(true);
            let trc = run_cli(&["traffic".to_string(), "--json".to_string()]);
            let tout = set_test_output_capture(false);
            assert_eq!(trc, Some(0));
            let tval: serde_json::Value =
                serde_json::from_str(&tout).expect("traffic --json 應為合法 JSON");
            assert!(!tval.as_array().unwrap().is_empty());
        }

        // 驗證系統匣雙燈動態圖示建立與釋放
        let ic = make_tray_icon(true, false);
        assert_ne!(ic.0, 0);
        let _ = DestroyIcon(ic);

        if hr.is_ok() {
            CoUninitialize();
        }
    }
}

#[test]
fn test_single_instance_mutex_detection() {
    let name = format!(r"Local\NicSwitch_x64_Test_{}", std::process::id());
    let first = try_acquire_single_instance(&name);
    assert!(first.is_some(), "首次取得單一執行個體 Mutex 應成功");
    let second = try_acquire_single_instance(&name);
    assert!(second.is_none(), "重複開啟時應偵測到已存在並回傳 None");
    unsafe {
        let _ = CloseHandle(first.unwrap());
    }
    let third = try_acquire_single_instance(&name);
    assert!(third.is_some(), "釋放後再次啟動應可重新取得 Mutex");
    unsafe {
        let _ = CloseHandle(third.unwrap());
    }
}

#[test]
fn test_xml_malformed_and_cli_error_exit_codes() {
    let _g = TEST_LOCK.lock().unwrap();
    let path = temp_xml("cli_err");
    let _ = fs::remove_file(&path);
    set_cfg_path(path.clone());
    load_cfg();

    // 異常／截斷／含註解的 XML 不得崩潰，應回退或保留合法節點
    let malformed = "\u{FEFF}<!-- 註解 <Profile id=\"99\"/> -->\n<Config>\n  <Profile id=\"1\" name=\"OK\" dhcp=\"1\"/>\n  <Profile id=\"2\" name=\"未閉合";
    let mut parsed = AppData::default();
    load_cfg_from_str(malformed.strip_prefix('\u{FEFF}').unwrap(), &mut parsed);
    assert_eq!(parsed.profs.len(), 1);
    assert_eq!(parsed.profs[0].name, "OK");

    let run = |args: &[&str]| -> (Option<i32>, String) {
        set_test_output_capture(true);
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let rc = run_cli(&v);
        let out = set_test_output_capture(false);
        (rc, out)
    };

    // 各種無效參數皆應回傳 exit code 2
    assert_eq!(run(&["unknown-cmd"]).0, Some(2));
    assert_eq!(run(&["profile-add", "--unknown"]).0, Some(2));
    assert_eq!(run(&["profile-add", "--name"]).0, Some(2));
    assert_eq!(
        run(&["profile-add", "--ip", "10.0.0.2", "--mask", "255.0.255.0"]).0,
        Some(2)
    );
    assert_eq!(run(&["schedule-add", "--action", "apply"]).0, Some(2));
    assert_eq!(run(&["schedule-delete", "--id", "abc"]).0, Some(2));
    assert_eq!(run(&["autostart", "maybe"]).0, Some(2));
    assert_eq!(run(&["--run-schedule", "not-a-num"]).0, Some(2));

    let _ = fs::remove_file(&path);
}

#[test]
fn test_append_log_does_not_deadlock_while_holding_app_data_lock() {
    let _g = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("nicswitch_logtest_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let cfg = dir.join("nic-switch_x64.xml");
    let log = dir.join("nic-switch_x64.log");
    let _ = fs::remove_file(&log);

    set_cfg_path(cfg.to_string_lossy().into_owned());
    {
        // 模擬 panic hook 在持有 APP_DATA 鎖的狀況下寫入記錄檔，絕不可死結
        let _held = lock_app_data();
        append_log("[TEST] deadlock-free log write");
    }

    let content = fs::read_to_string(&log).expect("應成功寫入記錄檔");
    assert!(content.contains("deadlock-free log write"));

    let _ = fs::remove_file(&log);
    let _ = fs::remove_dir(&dir);
}
