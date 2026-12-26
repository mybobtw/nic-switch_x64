# 規格

## 1. 範圍
管理 PC／筆電的有線與無線網卡：列出、啟用／停用、套用事先設定的 IPv4 方案；可排程；GUI 與 CLI 皆提供全部功能。

## 2. 執行環境
| 項目 | 內容 |
|---|---|
| 作業系統 | Windows（已在 Windows 11 上開發） |
| 編譯器／架構 | Rust（`x86_64-pc-windows-msvc`）／MSVC 連結器，x64 |
| 權限 | `requireAdministrator`（單一執行檔，GUI 與 CLI 共用） |
| 相依 | `netsh.exe`、`schtasks.exe`、WMI、`iphlpapi.dll`、`wlanapi.dll`、GDI+（`gdiplus.dll`）、`uxtheme.dll`、`dwmapi.dll`（皆為 Windows 內建；XML 解析改為純 Rust 實作，不依賴 MSXML6） |

## 3. 資料來源與系統呼叫
| 用途 | 做法 |
|---|---|
| 網卡清單 | WMI `Win32_NetworkAdapter`（`NetConnectionID IS NOT NULL`），與「網路連線」資料夾一致 |
| 狀態 | `ConfigManagerErrorCode = 22` → 已停用；`NetConnectionStatus = 2` → 已連線；其餘 → 未連線 |
| IP、閘道、DNS、MAC、DHCP、MTU、速度 | `GetAdaptersAddresses`（含 `GAA_FLAG_INCLUDE_ALL_INTERFACES`、`INCLUDE_GATEWAYS`） |
| 無線判斷／訊號／SSID | WLAN API：`WlanEnumInterfaces`、`WlanQueryInterface(current_connection)`；網卡以 GUID 對應 |
| 網路流量 | `ConvertInterfaceGuidToLuid` + `GetIfEntry2`（`InOctets`／`OutOctets`）；GUI 每 1 秒取樣（計時器 `ID_TM_TRAF`），CLI `traffic` 取樣 1 秒；長條以 `log10(1+B/s)/8.1` 為比例（約 1 Gbps 滿格）；系統匣圖示以 GDI 動態產生（`CreateIconIndirect`），計時器 `ID_TM_BLINK` 300 ms 切換亮滅，總速度 > 100 B/s 視為有流量 |
| Wi-Fi 掃描 | `WlanScan` 後 `WlanGetAvailableNetworkList`（依 SSID 去重，已連線優先、訊號強者在前） |
| Wi-Fi 連線 | 已儲存：`WlanConnect`（`wlan_connection_mode_profile`）；新網路：`WlanSetProfile`（all-user）建立設定後再 `WlanConnect`；逾時或失敗時 `WlanDeleteProfile` 移除新建設定；輪詢 `current_connection` 最多 15 秒 |
| Wi-Fi 中斷 | `WlanDisconnect` |
| 啟用／停用 | `netsh interface set interface name="X" admin=enabled\|disabled` |
| 套用 DHCP | `netsh interface ip set address name="X" source=dhcp`、`... set dnsservers name="X" source=dhcp` |
| 套用固定 IP | `netsh interface ip set address name="X" static IP MASK [GW]`；`set dnsservers ... static DNS1 primary validate=no`；`add dnsservers ... DNS2 index=2 validate=no` |
| 排程 | `schtasks /Create /TN \NicSwitch\Sched_N /XML <檔> /F`、`/Delete ... /F`、`/Query /FO CSV /NH`（讀下次執行時間） |
| 單一執行個體（GUI） | 具名 mutex `Global\NicSwitch_x64_Gui`；重複開啟時以 `FindWindowW` 找到主視窗，傳 `WM_APP+2` 要求帶出（置中、短暫 `HWND_TOPMOST`、`FlashWindowEx` 閃 5 次），再顯示提醒；`--tray` 重複啟動靜默結束；CLI 與 `--run-schedule` 不檢查 |
| 開機啟動 | Windows 工作排程器 `\NicSwitch\AutoStart`（`LogonTrigger` + `HighestAvailable`，執行 `"<exe>" --tray`，相容 UAC；同步清理舊版 `HKCU\...\Run\NicSwitch`） |
| 設定檔 | 純 Rust UTF-8 XML 讀寫（`save_all` 與 `save_theme` 皆採含 PID／序號之唯一暫存檔 + `MoveFileExW` 原子取代，載入時對所有欄位進行範圍防護） |
| 背景非同步執行 | WMI 網卡輪詢、`netsh` 套用／啟用／停用、Wi-Fi 連線／中斷皆於背景執行緒執行；全部 `schtasks` 查詢／同步與開機自動啟動檢查／設定由單一 `mpsc` 工作者執行緒循序處理，統一透過 `mpsc` 通道與無 payload 喚醒訊息（`WM_APP_DRAIN` / `WM_APP_WIFI_DONE`）通知 UI 更新 |

## 4. 訊號強度規則
- 僅無線網卡且已連線。
- 來源：`wlanSignalQuality`（0–100）。
- 優 ≥ 70%（綠、3 格）；良 40%–69%（橘、2 格）；劣 < 40%（紅、1 格）。門檻為本專案自訂，可調整。
- 三角形圖示由程式自行繪製（字型缺少 △ 字元），只畫在「網卡參數」表的「訊號強度」列。

## 4.1 Wi-Fi 連線規格
- 入口：GUI 雙擊已啟用的無線網卡（`NM_DBLCLK`；已停用的網卡雙擊為啟用，有線網卡雙擊為停用）；CLI `wifi-list`、`wifi-connect`、`wifi-disconnect`。
- 新增設定的範圍：開放網路（`open`/`none`）與 WPA2-個人（`WPA2PSK`，加密依網路預設為 AES 或 TKIP，8–63 字元採用 `passPhrase`、64 位十六進位採用 `networkKey`，`protected=false` 由 Windows 加密保存）。
- 不支援新增：企業（802.1X）、WPA3、隱藏網路、WEP；這些已儲存者仍可由 Windows 設定直接連線。
- 安全性顯示：開放、WPA2-個人、WPA3-個人、WPA2-企業、WPA-企業、WPA-個人、加密。
- 密碼處理：GUI 輸入與組裝之 WLAN Profile XML／UTF-16 緩衝區皆以 RAII `write_volatile` 清零；CLI `--password` 會留在命令列歷史。

## 5. 方案
- 欄位：名稱、DHCP 或固定（IP、遮罩、閘道、DNS1、DNS2）。
- 數量：預設 5 組，1–20 組。
- 檢查：固定 IP 時 IP 須為有效 IPv4，遮罩須為連續前導 1 位元的有效 IPv4 子網路遮罩；閘道、DNS 可空，有填則須有效（填寫其他 DNS 時須同時填寫慣用 DNS）。
- 排程以方案「編號」參照；刪除方案時，參照到的排程自動調整（指向被刪者改為方案 1）。

## 6. 排程
- 每筆：啟用、動作（0 套用方案／1 啟用網卡／2 停用網卡）、網卡、方案、週期（0 每日／1 每週）、星期（0 = 週日）、時、分。
- Windows 工作設定：
  - 觸發：`CalendarTrigger`，每日 `ScheduleByDay`，每週 `ScheduleByWeek`。
  - 主體：目前使用者，`InteractiveToken`，`HighestAvailable`（使用者登入時才執行）。
  - 設定：`StartWhenAvailable`（錯過補跑）、`MultipleInstancesPolicy=IgnoreNew`、不因電池停止、執行上限 `PT5M`。
  - 動作：`<GUI 版 exe> --run-schedule <編號>`（無視窗，執行完即結束）。
  - 說明欄：`nic-switch_x64 排程 #N：動作／網卡／方案／週期時間`。
- 執行結果追加到 `nic-switch_x64.log`。
- 重複判斷：動作、網卡、（套用方案時的）方案、週期、（每週時的）星期、時間皆相同即視為重複，拒絕新增或修改。

## 7. 設定檔結構
見 `features.md` 第 5 節。

## 7.1 佈景主題
配色集中在 `src/theme.rs` 的 `THEMES` 表。

| 主題 | 主背景 | 卡片 | 邊框 | 主要文字 | 輔助文字 | 強調色 |
|---|---|---|---|---|---|---|
| 清爽辦公（淺，預設） | `#F4F6F9` | `#FFFFFF` | `#CBD5E1` | `#1E293B` | `#475569` | `#2563EB` |
| 護眼紙張（淺） | `#F5F3EF` | `#FFFFFF` | `#CBD5E1` | `#292524` | `#57534E` | `#0F766E` |
| 極簡冷灰（淺） | `#EEF2F6` | `#FFFFFF` | `#CBD5E1` | `#0F172A` | `#475569` | `#0284C7` |
| 晨霧鼠尾草（淺） | `#F2F6F4` | `#FFFFFF` | `#CBD5E1` | `#1B2B25` | `#4A6158` | `#059669` |
| 溫潤砂岩（淺） | `#F8F4F0` | `#FFFFFF` | `#D6D3D1` | `#2E231C` | `#615247` | `#C2410C` |
| 霧面薰衣（淺） | `#F5F3F8` | `#FFFFFF` | `#CBD5E1` | `#241E30` | `#574D68` | `#6D28D9` |
| 沉穩石墨（深） | `#1E222A` | `#282C34` | `#3E4148` | `#E2E8F0` | `#94A3B8` | `#38BDF8` |
| 柔和深綠（深） | `#1A201E` | `#232B28` | `#39403E` | `#E2ECE9` | `#9BB0A8` | `#34D399` |
| 午夜深藍（深） | `#141B29` | `#1D273B` | `#343D4F` | `#E2E8F0` | `#94A3B8` | `#60A5FA` |
| 暖炭琥珀（深） | `#1F1D1B` | `#2A2724` | `#3F3D3A` | `#EFECE6` | `#A8A29E` | `#F59E0B` |

- 深色邊框為白色 10% 與卡片色混合後的值。
- 狀態色（淺／深）：成功 `#16A34A`／`#4ADE80`、警告 `#D97706`／`#FBBF24`、停止 `#DC2626`／`#F87171`、上傳與已儲存 `#2563EB`／`#60A5FA`。
- 淺色主題的彩色文字會混入主要文字色加深，以保對比。

## 7.2 高 DPI
- 啟動 GUI 時設定 `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`；版面以 96 DPI 邏輯座標定義，實際像素用 `MulDiv` 換算。
- `WM_DPICHANGED` 時重建字型、列高並重新擺放控制項。

## 8. 命令列
- 指令與參數：見 `features.md` 第 4 節；`--help` 為英文。
- 結束代碼：0 成功、1 執行失敗、2 參數錯誤。
- 輸出：標準輸出；導向檔案／管線時為 UTF-8（無 BOM）。
- 單一執行檔（GUI 子系統）：先讀取標準輸出代碼再 `AttachConsole`，以支援轉向；終端機不等待它結束，互動時結束後補送 Enter 重繪提示字元。

## 9. 版本與建置
- 版本：`YYYYMMDD_HHMMSS`（建置時間）寫入 `VERSIONINFO` 的 `FileVersion`、`ProductVersion`；數字欄位拆為 `YYYY,MMDD,HHMM,SS`。
- 輸出檔名固定為 `nic-switch_x64.exe`，不含版本號。
- 建置腳本：`build.bat`（載入 MSVC x64 環境 → `cargo build --release --target x86_64-pc-windows-msvc --offline`，由 `build.rs` 呼叫 `rc.exe` 編譯 `res/app.rc` 並嵌入 UAC 與 Common Controls v6 manifest → 複製至 `build\nic-switch_x64.exe` → `signtool` 簽章 → `certutil` 產生 SHA-256）。資源 `res/app.rc` 內含圖示（`app.ico`）與版權頁標誌（`logo.png`，RCDATA 內嵌，單一 exe）。

## 10. 與開發規範對照
| 條 | 要求 | 實作 | 備註 |
|---|---|---|---|
| 1 | 說明、註解、回覆用正體中文 | UI、文件為正體中文 | CLI `--help` 依使用者要求為英文 |
| 2 | 程式碼、指令、識別碼、錯誤訊息保持原樣 | 是 | |
| 3 | `.md` 放 `\docs`（根目錄僅 `README.md`） | 是 | |
| 4 | Rust 開發、x64 架構 | 是（`x86_64-pc-windows-msvc`） | |
| 5 | 啟動環境檢查並彈窗附安裝指令 | 檢查 `netsh.exe`、`schtasks.exe`、`iphlpapi.dll`、`wlanapi.dll`、WMI（`ROOT\CIMV2`）、管理員權限 | CLI 模式不彈窗 |
| 6 | 完整 GUI | 是 | |
| 7 | 標籤、頁籤、按鈕色彩區分 | 頁籤各色、按鈕依功能分色、標籤為主題輔助文字色 | 配色隨佈景主題 |
| 8 | 全域字型 14px | 96 DPI 下字型高度 -14（像素），依 DPI 縮放 | 系統訊息方塊沿用系統字型 |
| 9 | 每日／每週排程 | 是 | 由 Windows 工作排程器執行 |
| 10 | 排程啟用時關閉視窗縮到系統匣 | 是 | 最小化一律縮到系統匣 |
| 11 | 開機啟動並隱藏到系統匣 | 是 | 透過 `\NicSwitch\AutoStart` 非同步管理 |
| 12 | 單一執行個體防呆（不可重複執行） | 具名 Mutex `Global\NicSwitch_x64_Gui` | 重複啟動彈窗提醒並帶出原視窗 |
| 13 | 檔案版本／產品版本用時間戳記、檔名固定 | 是（`YYYYMMDD_HHMMSS`、`nic-switch_x64.exe`） | |
| 14 | Git 版本控制並推送 GitHub | 是 | 公開儲存庫 `nic-switch_x64`；執行檔於 Releases 發佈 |
| 15 | 統一採用 `MIT License` | 根目錄提供 `LICENSE`，文件與版權頁標示授權 | |
