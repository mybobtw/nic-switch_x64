# 系統架構與重構分析紀錄

本文件記錄 `nic-switch_x64` 的模組架構設計、背景非同步執行模型、程式碼分析所發現之缺陷與修補細節，以及建置與自動化驗證結果。

---

## 1. 模組架構與職責

原專案將全部功能集中於單檔 `src/main.cpp`（1,807 行），目前已拆分為 8 個低耦合模組，由 `build.bat` 統一以 MSVC x64 編譯連結為單一執行檔 `build\nic-switch_x64.exe`。

```mermaid
flowchart TD
    main["main.cpp\n主視窗 GUI／事件迴圈／非同步派發／單一執行個體"]
    cli["cli.h / cli.cpp\nCLI 解析／輸出轉向／指令實作"]
    wifi["wifi_dlg.h / wifi_dlg.cpp\nWi-Fi 掃描與背景連線對話框"]
    theme["theme.h / theme.cpp\n10 組主題／DPI／GDI+ 雙緩衝／控制項自繪"]
    sched["sched.h / sched.cpp\nWindows 工作排程器（schtasks）"]
    net["net.h / net.cpp\nWMI／IPHelper／WLAN API／流量／環境檢查"]
    cfg["config.h / config.cpp\nMSXML6 設定檔／原子寫入／開機自啟／記錄檔"]
    common["common.h\n共用型別／控制項 ID／WM_APP 訊息"]

    main --> cli
    main --> wifi
    main --> theme
    main --> sched
    main --> net
    main --> cfg
    cli --> sched
    cli --> net
    cli --> cfg
    wifi --> theme
    wifi --> net
    sched --> net
    sched --> cfg
    cfg --> net
    cfg --> theme
    cli --> common
    wifi --> common
    theme --> common
    sched --> common
    net --> common
    cfg --> common
    main --> common
```

| 模組檔案 | 職責說明 | 主要系統相依 |
|---|---|---|
| `src/common.h` | 共用資料結構（`Prof`、`Sched`、`Nic`、`Wlan`、`WNet`、`Traf`）、控制項 ID、自訂 `WM_APP` 訊息常數與全域狀態宣告 | Win32、`iphlpapi.h`、`wlanapi.h` |
| `src/config.h` / `src/config.cpp` | MSXML6（`#import <msxml6.dll>`）設定檔載入、`SaveAll()` 暫存檔原子寫入、`SaveTheme()` 就地修改 XML、開機自動啟動（HKCU Run）與排程執行記錄（`nic-switch_x64.log`） | `msxml6.dll`、`advapi32.lib`、`ole32.lib` |
| `src/net.h` / `src/net.cpp` | WMI `Win32_NetworkAdapter` 列舉、`GetAdaptersAddresses` 參數收集、`wlanapi` 掃描／連線／去重、`GetIfEntry2` 流量取樣、`netsh` 方案套用與啟用／停用、`CheckEnv()` 啟動環境檢查 | `wbemuuid.lib`、`iphlpapi.lib`、`wlanapi.lib`、`ws2_32.lib`、`netsh.exe` |
| `src/sched.h` / `src/sched.cpp` | Windows 工作排程器 XML 任務建立／刪除／下次執行時間查詢、排程防重複檢查、`--run-schedule` 執行入口、方案異動時批次同步工作描述 | `schtasks.exe` |
| `src/theme.h` / `src/theme.cpp` | 10 組淺色／深色佈景主題配色表（`THEMES[]`）、WCAG 亮度對比（`OnColor`）、Per-Monitor DPI 換算、GDI+ 雙緩衝繪圖、控制項子類別化（`CtlProc`、`ListProc`、`TabProc`）、系統匣雙燈動態圖示與資源釋放 | `gdiplus.lib`、`uxtheme.lib`、`dwmapi.lib`、`shlwapi.lib`、`comctl32.lib` |
| `src/cli.h` / `src/cli.cpp` | 命令列參數解析（`CliParse`）、主控台／檔案轉向輸出（`Out`、`CliFinish`）、`--help` 說明與完整 CLI 指令實作（含 `--json`） | `kernel32.lib` |
| `src/wifi_dlg.h` / `src/wifi_dlg.cpp` | 獨立視窗類別 `NicSwitchWifi`，提供附近 Wi-Fi 清單、WPA2-個人密碼輸入與顯示、背景非同步連線／斷線與 `WM_QUIT` 正確傳遞 | `wlanapi.lib` |
| `src/main.cpp` | 主視窗版面配置、6 頁籤切換、背景非同步工作派發、就地更新清單與網卡參數表、系統匣管理、`Global\NicSwitch_x64_Gui` 單一執行個體與 `wWinMain` 入口 | `user32.lib`、`shell32.lib` |

---

## 2. 背景非同步執行模型

為避免耗時的系統呼叫（WMI 查詢、`netsh`、`schtasks`、Wi-Fi 15 秒連線輪詢）阻塞視窗訊息迴圈，所有高延遲作業均移至獨立背景執行緒執行，完成後透過 `PostMessageW` 將堆積配置的結果物件送回 UI 執行緒釋放並更新畫面。

```mermaid
sequenceDiagram
    participant UI as UI 主執行緒 (HWND)
    participant Worker as 背景執行緒 (std::thread)
    participant Sys as Windows 系統 (WMI / netsh / schtasks / WLAN)

    UI->>UI: 停用相關操作按鈕、更新狀態列
    UI->>Worker: 啟動背景工作（複製參數快照 + closing 取消旗標）
    Worker->>Sys: 獨立初始化 COM / WLAN 控制代碼並執行作業
    Sys-->>Worker: 回傳結果
    Worker->>Worker: 清除敏感緩衝（如 Wi-Fi 密碼）並釋放 COM / WLAN
    alt 視窗尚未關閉 (!closing)
        Worker->>UI: PostMessageW(WM_APP_*, result*)
        UI->>UI: 接管 unique_ptr、就地更新畫面、恢復按鈕
    else 視窗已關閉或投遞失敗
        Worker->>Worker: 立即 delete result 避免記憶體洩漏
    end
```

### 2.1 自訂非同步訊息一覽

| 訊息常數 | 數值 | 用途 | 防重入／安全機制 |
|---|---|---|---|
| `WM_APP_NICS_READY` | `WM_APP + 3` | 每 3 秒或手動「重新整理」的背景 WMI 網卡列舉完成 | `g_pollBusy` + `g_pollPending` 合併佇列，避免重複並發查詢 |
| `WM_APP_OP_DONE` | `WM_APP + 4` | 背景執行 `ApplyProfile`／`SetNicAdmin` + 等待 800 ms + 重查網卡完成 | `g_opBusy` 並鎖定套用／啟用／停用按鈕 |
| `WM_APP_SCHED_NEXT` | `WM_APP + 5` | 背景查詢每筆啟用排程的 Windows 工作排程器「下次執行」時間完成 | 遞增序號 `g_schedSeq`，過期回傳自動捨棄 |
| `WM_APP_SCHED_OP_DONE` | `WM_APP + 6` | 背景執行排程新增／修改／刪除對應的 `schtasks` 同步完成 | `g_schedOpBusy` 並鎖定排程操作按鈕 |
| `WM_APP_PROF_SYNC` | `WM_APP + 7` | 方案刪除／改名後，背景更新受影響排程的工作排程器描述完成 | 複製排程與方案名稱快照至背景執行緒 |
| `WM_APP_WIFI_DONE` | `WM_APP + 20` | Wi-Fi 對話框背景連線（最多 15 秒）或中斷連線完成 | 背景執行緒獨立開啟 `WlanOpenFor`，透過 `cancel` 旗標支援關窗立即取消 |

### 2.2 執行緒安全原則
- 背景執行緒**不存取任何 GUI 全域容器**（如 `g_nics`、`g_prof`、`g_sch`、`g_ctl`），所有輸入皆以值複製快照傳入。
- 每個呼叫 WMI 的背景執行緒皆獨立呼叫 `CoInitializeEx(nullptr, COINIT_MULTITHREADED)` 與 `CoUninitialize()`。
- Wi-Fi 密碼於主執行緒立即以 `SecureZeroMemory` 清空，背景執行緒亦透過 RAII `Scrub` 確保結束時清除密碼複本。
- 主視窗 `WM_DESTROY` 與 Wi-Fi 對話框 `WM_CLOSE` 會設定原子取消旗標（`std::atomic<bool>`），防止背景執行緒向已銷毀視窗投遞訊息。

---

## 3. UI 就地更新與資料一致性機制

- **網卡清單就地更新（`ApplyNics`）**：若排序後網卡清單的數量與名稱順序未變，僅透過 `ListView_SetItemText` 更新有變動的儲存格，不清空 ListView、不重呼叫 `AutoCols()`，保留使用者手動調整的欄寬。僅於首次載入、網卡增減／重排、DPI 變更或使用者手動點擊「重新整理」時重新計算欄寬。
- **網卡參數表就地更新（`ShowDetail`）**：比對新舊參數列的項目鍵（第 0 欄）；鍵與列數一致時僅更新第 1 欄變動值，避免因 Wi-Fi 訊號百分比每秒跳動導致參數表捲動位置不斷歸零。
- **設定檔原子寫入（`SaveAll`）**：先寫入 `nic-switch_x64.xml.tmp` 並呼叫 `FlushFileBuffers`，再以 `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` 原子取代原設定檔，防止寫入中斷造成檔案截斷損毀。
- **佈景主題就地更新（`SaveTheme`）**：切換主題時僅以 MSXML6 更新 `/Config/Theme/@name`，避免覆寫 CLI 於執行期間新增的方案或排程。

---

## 4. 程式碼審查發現與修補對照表

以下彙整程式碼分析階段識別出的全部問題與實際修補狀態：

| 嚴重度 | 問題項目 | 原始成因 | 修補方式與位置 | 狀態 |
|---|---|---|---|---|
| 高 | Wi-Fi 對話框開啟時從系統匣結束導致殭屍程序 | 內層 `GetMessageW` 迴圈收到 `WM_QUIT`（回傳 0）後直接退出，未補發 `PostQuitMessage` | 偵測 `gm == 0` 時呼叫 `PostQuitMessage((int)m.wParam)`（`src/wifi_dlg.cpp`） | ✅ 已修補 |
| 高 | 雙頻（2.4G/5G）同 SSID 去重覆寫狀態 | `w.pct > o.pct` 時 `o = w` 覆寫原有 `connected = true`，且未在低訊號分支合併 `saved` | 合併 `cn = o.connected \|\| w.connected`、`sv = o.saved \|\| w.saved` 並優先保留已連線設定檔名稱（`src/net.cpp`） | ✅ 已修補 |
| 高 | GUI 新增未啟用排程時誤報「已啟用」 | `ID_S_ADD` 訊息框固定輸出「排程已建立並啟用」 | 依 `res->en` 區分已啟用（附下次執行時間）與「（未啟用）」（`src/main.cpp`） | ✅ 已修補 |
| 高 | 刪除／改名方案未同步工作排程器描述 | 僅修改 XML 未重新呼叫 `TaskSync`，且刪除方案靜默改指方案 1 未提示 | 透過 `SyncProfTasksAsync`／`SyncTasksForProfile` 同步任務描述，並在狀態列／CLI 告知受影響排程筆數（`src/main.cpp`、`src/cli.cpp`、`src/sched.cpp`） | ✅ 已修補 |
| 中 | 耗時網路／排程／Wi-Fi 作業阻塞 GUI 主執行緒 | WMI、`netsh`、`schtasks`、`WlanConnectNet` 皆於 UI 執行緒同步執行 | 全面改為背景執行緒 + `WM_APP` 回報機制（`src/main.cpp`、`src/wifi_dlg.cpp`） | ✅ 已修補 |
| 中 | 訊號微幅波動造成欄寬與參數表捲軸每 3 秒重設 | `RefreshNics` 每次變動皆重建 ListView 並呼叫 `AutoCols()` 與重建 `ID_DETAIL` | `ApplyNics` 與 `ShowDetail` 改為就地更新（`src/main.cpp`） | ✅ 已修補 |
| 中 | `netsh` 網卡名稱雙引號檢查不一致 | 僅 `ApplyProfile` 檢查 `"`，啟用／停用與排程執行未檢查 | 抽出 `SetNicAdmin()` 統一檢查並套用於 GUI、CLI、`ExecSchedule`（`src/net.cpp`、`src/cli.cpp`、`src/sched.cpp`） | ✅ 已修補 |
| 中 | 系統匣動態圖示遮罩未初始化 | `CreateBitmap(sz, sz, 1, 1, nullptr)` 使用未定義記憶體 | 以 16-bit 列對齊之零初始化緩衝區建立遮罩（`src/theme.cpp`） | ✅ 已修補 |
| 中 | 啟動環境檢查不完整與 `LoadLibraryW` 未釋放 | 未檢查 `schtasks.exe`、`wlanapi.dll`、WMI，且未呼叫 `FreeLibrary` | `CheckEnv()` 補齊上述檢查並配對 `FreeLibrary`（`src/net.cpp`） | ✅ 已修補 |
| 中 | 設定檔覆寫非原子操作 | `SaveAll()` 直接 `CREATE_ALWAYS` 覆寫原檔 | 改寫暫存檔 + `FlushFileBuffers` + `MoveFileExW` 原子取代（`src/config.cpp`） | ✅ 已修補 |
| 中 | 32-bit `GetTickCount()` 溢位與資源微漏 | `TrafSample`／CLI `traffic` 用 `GetTickCount()`；`CommandLineToArgvW` 未 `LocalFree`；結束未釋放 GDI/GDI+ | 全面改用 `GetTickCount64()`、補上 `LocalFree(av)`、`FreeThemeResources()` 與 `GdiplusShutdown()`、移除 CLI `traffic` 無用迴圈 | ✅ 已修補 |
| 低 | 版權頁無連結文字仍使用 `SysLink` | 改版後 `ID 990` 無 `<a>` 標籤卻保留 `SysLink` 與 `WS_TABSTOP` | 改為一般 `STATIC` 控制項（`src/main.cpp`） | ✅ 已修補 |
| 低 | 單檔巨石結構不利維護與測試 | 1,807 行全集中於 `src/main.cpp` | 拆分為 8 個職責獨立模組（`src/`） | ✅ 已修補 |

---

## 5. 建置與自動化驗證紀錄

### 5.1 建置產出
- **工具鏈**：Visual Studio 18 Community（MSVC x64）、`build.bat`（`NOSIGN=1`）
- **建置結果**：7 個 `.cpp` 翻譯單元編譯與連結皆零錯誤通過（`/W3` 檢查除 MSXML6 型別程式庫匯入標準訊息 `C4192` 外無程式碼警告）
- **版本號**：`20261225_234652`（已驗證內嵌於 `VERSIONINFO` 之 `FileVersion`、`ProductVersion`、`OriginalFilename`）
- **產出檔**：`build\nic-switch_x64.exe`
- **SHA-256**：`c6a649afa58bf4ace6adccb17511c9a831f73e3a9d914e36b10d5d8a433de3d2`

### 5.2 核心模組自動化驗證項目
在非系統管理員測試程式（連結 `config.cpp`、`net.cpp`、`sched.cpp`、`theme.cpp`、`cli.cpp`）中已實際執行並通過：
1. `LoadCfg()` 預設 5 組方案載入、`SaveAll()` 原子寫入與 `SaveTheme()` 就地修改主題之完整讀寫往返。
2. `SetNicAdmin()` 與 `ApplyProfile()` 對含雙引號網卡名稱（`Eth"0`）的拒絕防護。
3. CLI 指令 `version`、`profiles --json`、`profile-add`、`profile-set`、`profile-delete`（驗證刪除方案後排程自動改指方案 1 並輸出提示）。
4. 實機 WMI `EnumNics()`（偵測到 5 張網卡）、CLI `list --json` 與 1 秒取樣 `traffic --json`。
5. `MakeTrayIcon(true, false)` 零初始化遮罩動態圖示建立與釋放。

### 5.3 待系統管理員環境人工驗證項目
- 以系統管理員啟動 GUI 後之非同步套用／啟用／停用按鈕鎖定與狀態列回饋。
- 網卡清單手動調整欄寬與捲動參數表後，歷經多次 3 秒背景輪詢仍維持不跳動。
- 有 Wi-Fi 網卡環境下雙擊開啟「連接無線網路」視窗之背景連線、取消關閉與系統匣結束程式流程。
- 排程新增／修改（含未啟用狀態）／刪除與方案改名／刪除時，Windows 工作排程器（`taskschd.msc`）任務描述同步與實際觸發。
