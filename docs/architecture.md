# 系統架構與重構分析紀錄

本文件記錄 `nic-switch_x64` 的 Rust（MSVC x64）模組架構設計、背景非同步與循序排程執行模型、程式碼審查缺陷修補紀錄，以及建置與自動化驗證結果。

---

## 1. 模組架構與職責

專案已全面以 Rust 2021（目標平台 `x86_64-pc-windows-msvc`，搭配微軟官方 `windows 0.52` crate、`serde`、`serde_json`）就地改寫，保留與原 C++ Win32 版一致的介面外觀、10 組主題與 XML 設定檔相容性，並透過 `Cargo.toml` + `build.rs` + `build.bat` 編譯為單一執行檔 `build\nic-switch_x64.exe`（約 525 KB）。

```mermaid
flowchart TD
    main["src/main.rs\n薄入口（呼叫 gui::run_app）"]
    gui_mod["src/gui/mod.rs\n主視窗訊息分發／事件排空／單一執行個體"]
    gui_pages["src/gui/pages.rs\n6 頁籤建置／DPI 與主題／繪圖與清單同步"]
    gui_worker["src/gui/worker.rs\n背景輪詢與單一 mpsc 排程／開機自啟工作者"]
    gui_state["src/gui/state.rs\n執行緒區域狀態／UiEvent／控制項輔助"]
    cli["src/cli.rs\nCLI 解析／主控台轉向／serde_json 輸出"]
    wifi["src/wifi_dlg.rs\nWi-Fi 掃描與 mpsc 非同步連線對話框"]
    theme["src/theme.rs\n10 組主題／WCAG 對比／GDI+ 雙緩衝／控制項子類別"]
    sched["src/sched.rs\nWindows 工作排程器（schtasks）整合"]
    net["src/net.rs\nWMI／IPHelper／WLAN API／流量／netsh／環境檢查"]
    cfg["src/config.rs\n純 Rust XML 原子讀寫／UAC 相容開機自啟／無鎖記錄檔"]
    common["src/common.rs\n共用型別／毒化安全鎖／ZeroingString／WM_APP_DRAIN"]
    build["build.rs\n時間戳記版本號／rc.exe 資源編譯／UAC manifest"]

    main --> gui_mod
    gui_mod --> gui_pages
    gui_mod --> gui_worker
    gui_mod --> gui_state
    gui_mod --> cli
    gui_mod --> wifi
    gui_pages --> theme
    gui_pages --> net
    gui_pages --> sched
    gui_pages --> cfg
    gui_worker --> net
    gui_worker --> sched
    gui_worker --> cfg
    cli --> sched
    cli --> net
    cli --> cfg
    wifi --> theme
    wifi --> net
    sched --> net
    sched --> cfg
    cfg --> net
    cfg --> theme
    gui_mod --> common
    cli --> common
    wifi --> common
    theme --> common
    sched --> common
    net --> common
    cfg --> common
```

| 模組檔案 | 職責說明 | 主要系統相依 |
|---|---|---|
| `build.rs` | 產生 `YYYYMMDD_HHMMSS` 版本號、呼叫 `rc.exe` 編譯 `res/app.rc`（含 `app.ico`、`logo.png`、`VERSIONINFO`），並僅對執行檔連結 UAC `requireAdministrator` 與 Common Controls v6 manifest | Windows SDK `rc.exe`、MSVC `link.exe` |
| `src/lib.rs` | 匯出核心模組供 `main.rs` 與 `tests/core_tests.rs` 共用 | — |
| `src/common.rs` | 共用資料結構（`Prof`、`Sched`、`Nic`、`Wlan`、`WNet`、`Traf`、`AppData`）、毒化恢復鎖 `lock_app_data()`、RAII 敏感資料清零容器（`ZeroingString`、`ZeroingWide`）、控制項 ID、`WM_APP_DRAIN`、UTF-16 與 XML 跳脫、嚴格整數解析 | `windows` crate |
| `src/config.rs` | 純 Rust UTF-8 XML 解析與序列化（免 MSXML6 COM 依賴）、PID＋序號唯一暫存檔原子寫入（`save_all` 與 `save_theme`）、子網路遮罩連續位元驗證、XML 欄位範圍夾限防護、工作排程器 UAC 相容開機自啟（`\NicSwitch\AutoStart`）與獨立路徑快取之無鎖 `append_log()` | `MoveFileExW`、`schtasks.exe`、`advapi32`（舊版 Run 機碼相容清理） |
| `src/net.rs` | WMI `Win32_NetworkAdapter` 列舉、`GetAdaptersAddresses` 參數收集、`wlanapi` 掃描／連線（支援 8–63 字元 `passPhrase` 與 64 位 hex `networkKey`，並清零 XML／UTF-16 緩衝區）、`GetIfEntry2` 流量取樣、`run_exe_capture` 逾時強制終止、`valid_mask()`、`netsh` 套用與 `check_env()` | `wbemuuid`、`iphlpapi`、`wlanapi`、`ws2_32`、`netsh.exe` |
| `src/sched.rs` | Windows 工作排程器 XML 任務建立／刪除／下次執行時間查詢（10 秒逾時保護）、`AtomicU64` 唯一暫存檔名、防重複檢查、`exec_schedule()` 真實結束碼回報 | `schtasks.exe` |
| `src/theme.rs` | 10 組淺／深主題配色（`THEMES`）、WCAG 亮度對比（`on_color`）、Per-Monitor DPI 換算、GDI+ Flat API 反鋸齒雙緩衝繪圖、靜態零配置屬性鍵與防重複子類別化、保留 32bpp Alpha 之系統匣雙燈動態圖示與資源釋放 | `gdiplus`、`uxtheme`、`dwmapi`、`shlwapi`、`comctl32` |
| `src/cli.rs` | GUI 子系統主控台／轉向輸出（直接呼叫 `kernel32::WriteConsoleW` 避免 `windows 0.52` metadata 長度錯誤）、`serde_json` 標準 JSON 輸出、嚴格參數驗證與完整 CLI 指令 | `kernel32`、`serde_json` |
| `src/wifi_dlg.rs` | 模態視窗 `NicSwitchWifi`，提供掃描、WPA2-個人密碼輸入（`ZeroingString` 清零）、背景連線／中斷（改用 `mpsc::channel` 無裸指標回傳）、`WM_DPICHANGED` 重排與 `WM_QUIT` 轉發 | `wlanapi`、`user32` |
| `src/gui/{mod,state,worker,pages}.rs` / `src/main.rs` | 模組化主視窗架構：入口與單一執行個體 `Global\NicSwitch_x64_Gui`、6 頁籤與自繪、背景輪詢合併、單一 `mpsc` 排程／開機自啟工作者、`UiEvent` 安全通道排空與不死結 panic 記錄勾點 | `user32`、`shell32` |

---

## 2. 背景非同步與循序排程執行模型

```mermaid
sequenceDiagram
    participant UI as UI 主執行緒 (HWND)
    participant Poll as 網卡輪詢／操作執行緒
    participant SchedW as 單一排程／自啟工作者 (mpsc)
    participant Sys as Windows 系統 (WMI / netsh / schtasks)

    UI->>Poll: 背景網卡列舉（poll_busy 合併）或套用／啟停
    Poll->>Sys: 獨立 CoInitializeEx(COINIT_MULTITHREADED) 執行
    Poll-->>UI: ui_tx.send(UiEvent) + PostMessageW(WM_APP_DRAIN)

    UI->>SchedW: 循序送入 QueryNext / Op / ProfSync / AutoStart
    SchedW->>Sys: 依序呼叫 schtasks（唯一暫存 XML 檔名＋逾時終止）
    SchedW-->>UI: ui_tx.send(UiEvent) + PostMessageW(WM_APP_DRAIN)
```

### 2.1 執行緒安全與零洩漏原則
- 全域資料（`profs`、`scheds`、`nics`、`traf`、`theme_idx`）統一封裝於 `Mutex<AppData>` 並透過 `lock_app_data()` 進行毒化恢復存取；記錄檔路徑獨立快取於 `OnceLock`，確保 `panic::set_hook` 寫入 crash log 時絕不會與 `APP_DATA` 鎖互鎖。
- 所有 `schtasks` 背景作業（新增／修改／刪除排程、查詢下次執行、方案改名／刪除後同步描述、開機自動啟動查詢與設定）由單一 `mpsc` 工作者執行緒循序處理，不阻塞主執行緒，並於異動期間鎖定對應操作按鈕。
- 主視窗與 Wi-Fi 對話框均全面採用強型別 `mpsc::channel` 傳遞背景結果，搭配無 payload 之 `PostMessageW(WM_APP_DRAIN / WM_APP_WIFI_DONE)` 喚醒 UI 執行緒批次排空；關閉視窗時僅需設定取消旗標並釋放 `Receiver`，徹底消除裸指標（`Box::into_raw`）與關窗回收 TOCTOU 競態。

---

## 3. 審查缺陷與 Rust 改寫強化對照表

| 嚴重度 | 問題項目 | 修補／強化實作 | 位置 | 狀態 |
|---|---|---|---|---|
| 高 | 開機自動啟動（`HKCU\Run`）與 UAC `requireAdministrator` 衝突被靜默阻擋，且查詢／設定同步阻塞 UI | 改用工作排程器 `LogonTrigger` + `HighestAvailable` 建立 `\NicSwitch\AutoStart`（相容清理舊版 `Run` 機碼），並移入單一背景工作者非同步執行 | `src/config.rs`、`src/gui/worker.rs`、`src/gui/mod.rs`、`src/cli.rs` | ✅ 已修補 |
| 高 | 方案同步與排程編輯並發競態及暫存檔名碰撞 | 改由單一 `mpsc` 背景工作者循序執行全部工作排程器作業；`task_create_with_name()`、`auto_set()` 與 `atomic_write()` 暫存檔名均加入 PID 與 `AtomicU64` 遞增序號 | `src/gui/worker.rs`、`src/sched.rs`、`src/config.rs` | ✅ 已修補 |
| 高 | Panic Hook 呼叫 `append_log()` 再次鎖定 `APP_DATA` 可能造成死結／Double Panic | 將記錄檔路徑獨立快取於 `LOG_PATH_CACHE`（`OnceLock`），使 `append_log()` 完全不依賴 `APP_DATA` 鎖，並加上毒化安全鎖 `lock_app_data()` | `src/common.rs`、`src/config.rs`、`src/gui/mod.rs` | ✅ 已修補 |
| 高 | `Box::into_raw` + `PostMessageW` 在視窗關閉邊界存在 TOCTOU 洩漏風險 | 主視窗與 Wi-Fi 對話框全面改用 `mpsc::channel` 傳遞強型別事件與無 payload 喚醒訊息，關窗釋放通道即自動回收 | `src/gui/state.rs`、`src/gui/worker.rs`、`src/gui/mod.rs`、`src/wifi_dlg.rs` | ✅ 已修補 |
| 高 | `save_all()` 回傳值未檢查導致磁碟與排程器脫節 | GUI 與 CLI 所有方案／排程異動皆檢查 `save_all()`，失敗即還原記憶體快照並中止排程器寫入 | `src/gui/mod.rs`、`src/cli.rs` | ✅ 已修補 |
| 高 | `exec_schedule()` 失敗仍回傳 `0` 且 CLI `schedule-run` 無輸出 | 依實際結果回傳 `0`（成功）／`1`（失敗）／`2`（找不到排程），CLI `schedule-run` 輸出執行訊息與正確結束碼 | `src/sched.rs`、`src/cli.rs` | ✅ 已修補 |
| 中 | 子網路遮罩未驗證位元連續性、WPA2 64 字元密碼與明文 XML 緩衝區未清零 | 新增 `valid_mask()` 檢查連續前導 1 位元；`validate_wpa2_key()` 區分 8–63 字元 `passPhrase` 與 64 位 hex `networkKey`，並以 `ZeroingString`／`ZeroingWide` 清零全部含密碼緩衝區 | `src/net.rs`、`src/config.rs`、`src/common.rs` | ✅ 已修補 |
| 中 | `apply_profile()` 對已是 DHCP 誤報失敗及僅填 DNS2 靜默忽略 | 擷取 `netsh` 輸出辨識「已啟用 DHCP」／`already enabled` 避免誤報；`prof_ok()` 明確拒絕留空 `dns1` 卻填 `dns2` | `src/net.rs`、`src/config.rs` | ✅ 已修補 |
| 中 | 時間與整數輸入驗證過寬（`_wtoi` 空字串變 0、`swscanf` 接受尾隨雜字） | 統一改用 `parse_strict_uint()` 與嚴格 `parse_time()`，GUI 時／分編輯框加上 `ES_NUMBER` | `src/common.rs`、`src/gui/pages.rs`、`src/cli.rs` | ✅ 已修補 |
| 中 | XML 載入負數 `day` 造成陣列負索引越界、`save_theme()` 非原子寫入 | `load_cfg_from_str()` 對所有數值欄位做 `clamp` 與 `rem_euclid(7)`；`save_theme()` 改以 PID／序號唯一暫存檔原子取代 | `src/config.rs`、`src/sched.rs` | ✅ 已修補 |
| 低 | 高頻訊息重複堆積配置、系統匣圖示 Alpha 覆寫、外部命令逾時與單檔過大 | `ctl_proc`／`tab_proc` 屬性鍵改為靜態零配置 UTF-16 常數；`style_list` 防重複子類別化；`make_tray_icon` 保留 32bpp Alpha 通道；`run_exe_capture` 逾時終止子行程；`src/gui.rs` 拆分為四個子模組 | `src/theme.rs`、`src/net.rs`、`src/gui/` | ✅ 已修補 |

---

## 4. 建置與自動化驗證紀錄

### 4.1 建置產出
- **工具鏈**：Rust `1.100.1`（`x86_64-pc-windows-msvc`）+ Visual Studio 18 Community（MSVC x64）+ Windows SDK `rc.exe`，透過 `build.bat`（`NOSIGN=1`）離線建置
- **建置結果**：全部模組與測試目標 **0 錯誤、0 警告** 通過
- **版本號**：`20261226_235745`（已驗證內嵌於 `VERSIONINFO`：`FileVersion`、`ProductVersion`、`OriginalFilename=nic-switch_x64.exe`）
- **產出檔**：`build\nic-switch_x64.exe`（538,112 bytes）
- **SHA-256**：`9e3ad639e7289cc2c1b9de1ee8b7d8b3fba0d65ecfd344a1a93ac7a86ecf98ad`

### 4.2 自動化整合測試（`cargo test --offline`）
`tests/core_tests.rs`（7 組）與 `tests/gui_smoke.rs`（1 組）全部 8 組測試通過（8 passed, 0 failed）：
1. `test_xml_roundtrip_atomic_and_bounds`：預設 5 組載入、XML 特殊字元跳脫往返、`save_all()` / `save_theme()` 原子寫入，以及負數 `day`／越界欄位安全夾限。
2. `test_validation_and_security_guards`：IPv4 與連續位元子網路遮罩驗證（`valid_mask`）、WPA2 63/64 密碼規則（`validate_wpa2_key`）、DHCP 訊息辨識（`is_already_dhcp_msg`）、`valid_nic_name()`、`prof_ok()` 與嚴格時間／整數解析。
3. `test_cli_profile_crud_and_schedule_reassignment`：CLI `version`、`profile-add`、`profile-set`、`profiles --json`、`profile-delete`（驗證排程自動改指方案 1）、`dup_sched()` 與 `exec_schedule()` 找不到排程回傳 `2`。
4. `test_live_wmi_list_traffic_and_tray_icon`：實機 WMI `enum_nics()`、`list --json`、`traffic --json`（1 秒取樣合法 JSON）與 `make_tray_icon(true, false)` 動態圖示建立與釋放。
5. `test_single_instance_mutex_detection`：驗證具名 Mutex 重複開啟偵測與釋放後重新取得。
6. `test_xml_malformed_and_cli_error_exit_codes`：異常截斷／含註解 XML 防護，以及無效指令、缺值、非法遮罩與無效排程／自啟參數之 CLI exit code `2` 驗證。
7. `test_append_log_does_not_deadlock_while_holding_app_data_lock`：模擬 panic hook 在持有 `APP_DATA` 互斥鎖期間呼叫 `append_log()` 驗證不發生死結且正常寫入記錄。
8. `test_gui_window_lifecycle_4s`：建立真實主視窗、跑滿 4 秒訊息迴圈（經歷背景 WMI 網卡載入、非同步開機自啟查詢、1 秒流量、300ms 系統匣雙燈、3 秒輪詢、6 個頁籤切換與正常銷毀）零例外通過。

### 4.3 待系統管理員環境人工驗證項目
- 以系統管理員啟動 GUI 後之 6 頁籤視覺呈現、10 組佈景主題即時切換、跨螢幕 DPI 拖曳（含 Wi-Fi 對話框）與系統匣雙燈閃爍。
- 實機網路操作（套用 DHCP／固定 IP、啟用／停用網卡、Wi-Fi 連線與取消）。
- 開機自動啟動（`\NicSwitch\AutoStart`）與定時排程（`\NicSwitch\Sched_*`）於 Windows 工作排程器的建立、同步與觸發。
