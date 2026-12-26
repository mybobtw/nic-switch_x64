// 建置腳本：產生時間戳記版本號 YYYYMMDD_HHMMSS、編譯 res/app.rc 並為正式執行檔嵌入 UAC 與 Common Controls v6 manifest

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(st: *mut SystemTime);
}

fn current_timestamp() -> (String, String) {
    if let Ok(v) = env::var("APP_VER") {
        if v.len() == 15 && v.as_bytes()[8] == b'_' {
            if let (Ok(y), Ok(md), Ok(hm), Ok(s)) = (
                v[0..4].parse::<u32>(),
                v[4..8].parse::<u32>(),
                v[9..13].parse::<u32>(),
                v[13..15].parse::<u32>(),
            ) {
                return (v, format!("{y},{md},{hm},{s}"));
            }
        }
    }
    let mut st = SystemTime::default();
    unsafe { GetLocalTime(&mut st) };
    let ver_str = format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        st.year, st.month, st.day, st.hour, st.minute, st.second
    );
    let md = (st.month as u32) * 100 + (st.day as u32);
    let hm = (st.hour as u32) * 100 + (st.minute as u32);
    let ver_num = format!("{},{},{},{}", st.year, md, hm, st.second);
    (ver_str, ver_num)
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(p) = env::var("RC") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.ico");
    println!("cargo:rerun-if-changed=res/logo.png");
    println!("cargo:rerun-if-env-changed=APP_VER");

    let (ver_str, ver_num) = current_timestamp();
    println!("cargo:rustc-env=APP_VER={ver_str}");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_file = out_dir.join("app.res");

    let rc = find_rc_exe().expect("找不到 rc.exe，請確認已安裝 Windows SDK");
    let status = Command::new(&rc)
        .args([
            "/nologo",
            "/c65001",
            &format!("/dVER_NUM={ver_num}"),
            &format!("/dVER_STR=\"{ver_str}\""),
            "/fo",
            res_file.to_str().unwrap(),
            "res/app.rc",
        ])
        .status()
        .expect("無法執行 rc.exe");
    assert!(status.success(), "rc.exe 編譯 res/app.rc 失敗");

    // 僅對最終執行檔連結資源與 UAC/Common-Controls manifest，避免影響 cargo test（非管理員測試）
    println!(
        "cargo:rustc-link-arg-bin=nic-switch_x64={}",
        res_file.display()
    );
    println!("cargo:rustc-link-arg-bin=nic-switch_x64=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=nic-switch_x64=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'"
    );
    println!(
        "cargo:rustc-link-arg-bin=nic-switch_x64=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
