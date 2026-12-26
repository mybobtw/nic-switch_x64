# nic-switch_x64

Windows 網卡管理小工具：查看與管理有線／無線網卡，一鍵套用事先設定的 IPv4 方案，並可排程自動切換。

> Rust (MSVC x64)｜原生 Win32 GUI + 命令列（CLI）｜需系統管理員權限

## 功能

- **流量指示器**：清單即時顯示每張網卡的下載／上傳速度與長條；系統匣圖示底部兩格燈（下載綠、上傳藍）隨流量閃爍，滑鼠移上去顯示總速度。
- **單一執行個體**：視窗程式重複開啟時顯示提醒並帶出原視窗（置中、浮到最上層、閃爍；命令列不受限）。
- **雙擊啟用／停用**：雙擊清單中已停用的網卡會啟用；雙擊有線網卡直接停用。
- **連接 Wi-Fi**：雙擊無線網卡，掃描附近網路並連線（已儲存的網路直接連線；新的開放／WPA2-個人網路輸入密碼）。
- **網卡管理**：清單與 Windows「網路連線」一致；狀態以顏色區分（已連線綠／未連線橘／已停用灰）；欄寬依內容自動調整；無線網卡顯示訊號強度（優／良／劣）；可啟用、停用；插拔網卡自動更新。
- **網路方案**：可自訂組數（預設 5 組，最多 20 組），每組可設 DHCP 或固定 IP、遮罩、閘道、DNS，並套用到任一網卡。
- **排程**：每日或每週定時，執行「套用方案／啟用網卡／停用網卡」；由 Windows 工作排程器執行，可建立多筆。
- **佈景主題**：右上角可切換 10 組淺色／深色配色，立即生效並記住選擇；支援高 DPI。
- **系統匣與開機啟動**：最小化縮到系統匣；可隨 Windows 開機自動啟動並隱藏。
- **命令列**：所有功能皆可用 CLI 操作，支援 `--json` 輸出與輸出轉向。

## 下載

到 [Releases](../../releases) 下載 `nic-switch_x64.exe`（單一檔案，不需安裝）：

| 檔案 | 用途 |
|---|---|
| `nic-switch_x64.exe` | 單一執行檔：視窗（GUI）與命令列（CLI）共用（自簽章；目前 Release `v20261225_214142` 未簽章） |
| `nic-switch_x64.exe.sha256` | SHA-256 雜湊值 |

## 快速使用

**視窗**：以系統管理員身分執行 `nic-switch_x64.exe`。

**命令列**（系統管理員終端機）：

```bat
.\nic-switch_x64.exe /?                                     # 說明
.\nic-switch_x64.exe list                                   # 列出網卡
.\nic-switch_x64.exe apply --nic "乙太網路" --profile 2     # 套用方案
.\nic-switch_x64.exe wifi-list --nic Wi-Fi                 # 掃描 Wi-Fi
.\nic-switch_x64.exe traffic                               # 取樣 1 秒，看各網卡速度
.\nic-switch_x64.exe schedule-add --action disable --nic "乙太網路 2" --mode weekly --day fri --time 22:30
.\nic-switch_x64.exe /? >> readme.txt                       # 說明寫入檔案
```

## 從原始碼建置

需要 Rust 工具鏈（`x86_64-pc-windows-msvc`）與 Visual Studio / Build Tools（MSVC x64 與 Windows SDK `rc.exe`）。沒有 `nic-switch_x64` 簽章憑證時，先執行 `set NOSIGN=1`：

```bat
.\build.bat
```

產出 `build\nic-switch_x64.exe`；檔案版本為建置時間 `YYYYMMDD_HHMMSS`。執行核心模組整合測試：

```bat
cargo test --offline
```

## 文件

| 文件 | 內容 |
|---|---|
| [使用說明](docs/usage.md) | 安裝、各頁籤操作、CLI 範例、疑難排解 |
| [功能說明](docs/features.md) | 完整功能與 CLI 指令表、設定檔格式 |
| [規格](docs/spec.md) | 資料來源、系統呼叫、排程規格、規範對照 |
| [架構與重構紀錄](docs/architecture.md) | 模組架構、背景非同步模型、缺陷修補清單與驗證紀錄 |
| [差異說明](docs/differences.md) | 與原始需求的差異、GUI／CLI 對照、版本演進 |
| [異動紀錄](docs/changelog.md) | 各版本的異動與目前版本 |

## 授權

[MIT License](LICENSE)，Copyright (c) 2026 mybobtw。
