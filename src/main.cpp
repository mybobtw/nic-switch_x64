#include "common.h"
#include "config.h"
#include "net.h"
#include "sched.h"
#include "theme.h"
#include "cli.h"
#include "wifi_dlg.h"
#include <objbase.h>
#include <thread>
#include <utility>

#pragma comment(lib, "iphlpapi.lib")
#pragma comment(lib, "ws2_32.lib")
#pragma comment(lib, "comctl32.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "wbemuuid.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "wlanapi.lib")
#pragma comment(lib, "oleaut32.lib")
#pragma comment(lib, "gdiplus.lib")
#pragma comment(lib, "shlwapi.lib")
#pragma comment(lib, "uxtheme.lib")
#pragma comment(lib, "dwmapi.lib")
#pragma comment(linker, "\"/manifestdependency:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\"")

namespace {

int g_sortCol = -1;
bool g_sortAsc = true;
bool g_colsSized = false;
wstring g_sig;
HWND g_wnd = nullptr, g_tab = nullptr, g_list = nullptr, g_status = nullptr;
NOTIFYICONDATAW g_nid{};
ULONG_PTR g_gdipToken = 0;

enum { CK_PLAIN, CK_EDIT, CK_LIST, CK_COMBO };
enum { R_LABEL, R_TEXT };
struct Ctl { HWND h; int pg; RECT r; int kind; HFONT* f; int role; };   // r：96 DPI 邏輯座標；pg = -1 永遠顯示
vector<Ctl> g_ctl;

// 系統匣圖示閃爍狀態
bool g_actD = false, g_actU = false, g_ph = false;
HICON g_dynIcon = nullptr;
int g_lastKey = -1;

// 背景非同步工作狀態（全部在 UI 執行緒讀寫；closing 供背景執行緒檢查）
std::shared_ptr<std::atomic<bool>> g_closing;
bool g_pollBusy = false, g_pollPending = false, g_pollPendingForce = false, g_pollPendingStatus = false, g_pollPendingCols = false;
bool g_opBusy = false;
bool g_schedOpBusy = false;
unsigned g_schedSeq = 0;

struct NicsResult {
    vector<Nic> nics;
    bool force = false;
    bool showStatus = false;
    bool resetCols = false;
};

struct OpResult {
    wstring msg;
    vector<Nic> nics;
};

struct SchedNextResult {
    unsigned seq = 0;
    std::map<int, wstring> nextRuns;
};

enum SchedOpKind { SOP_ADD, SOP_UPD, SOP_DEL };
struct SchedOpResult {
    SchedOpKind kind = SOP_ADD;
    bool en = false;
    bool ok = false;
    int selectIdx = -1;
    wstring nextRun;
};

struct ProfSyncResult {
    int failCount = 0;
    wstring baseMsg;
};

HWND H(int id) { return GetDlgItem(g_wnd, id); }
wstring Txt(int id) { wchar_t b[256]; GetWindowTextW(H(id), b, 256); return b; }
void SetStatus(const wstring& s) { if (g_status) SetWindowTextW(g_status, s.c_str()); }
int SelNic() { return ListView_GetNextItem(g_list, -1, LVNI_SELECTED); }
int SelSch() { return ListView_GetNextItem(H(ID_S_LIST), -1, LVNI_SELECTED); }

void TrayIconUpdate() {
    bool ld = g_actD && g_ph, lu = g_actU && g_ph;
    int key = (ld ? 2 : 0) + (lu ? 1 : 0);
    if (key == g_lastKey) return;
    g_lastKey = key;
    HICON n = MakeTrayIcon(ld, lu);
    if (!n) return;
    g_nid.hIcon = n;
    g_nid.uFlags |= NIF_ICON;
    Shell_NotifyIconW(NIM_MODIFY, &g_nid);
    if (g_dynIcon) DestroyIcon(g_dynIcon);
    g_dynIcon = n;
}

void TrafSample() {
    double sd = 0, su = 0;
    for (int i = 0; i < (int)g_nics.size(); i++) {
        Nic& n = g_nics[i];
        ULONG64 rx, tx;
        Traf& t = g_traf[n.guid];
        if (n.guid.empty() || n.status == L"已停用" || !IfOctets(n.guid, rx, tx)) {
            t.has = false;
        } else {
            ULONGLONG now = GetTickCount64();
            if (t.has && now > t.tick && rx >= t.rx && tx >= t.tx) {
                double dt = (now - t.tick) / 1000.0;
                t.down = (rx - t.rx) / dt;
                t.up = (tx - t.tx) / dt;
            } else {
                t.down = t.up = 0;
            }
            t.rx = rx;
            t.tx = tx;
            t.tick = now;
            t.has = true;
        }
        const Traf* tp = TrafOf(n);
        wstring d = tp ? FmtRate(tp->down) : L"", u = tp ? FmtRate(tp->up) : L"";
        ListView_SetItemText(g_list, i, 5, (LPWSTR)d.c_str());
        ListView_SetItemText(g_list, i, 6, (LPWSTR)u.c_str());
        if (tp) { sd += tp->down; su += tp->up; }
    }
    g_actD = sd > 100;
    g_actU = su > 100;   // 超過 100 B/s 視為有流量（排除背景雜訊）
    wstring tip = L"Nic Switch  下載 " + FmtRate(sd) + L"  上傳 " + FmtRate(su);
    if (tip != g_nid.szTip) {
        wcsncpy_s(g_nid.szTip, tip.c_str(), _TRUNCATE);
        g_nid.uFlags |= NIF_TIP;
        Shell_NotifyIconW(NIM_MODIFY, &g_nid);
    }
}

void SortNicsVec(vector<Nic>& v) {
    if (g_sortCol < 0) return;
    std::stable_sort(v.begin(), v.end(), [](const Nic& a, const Nic& b) {
        int c;
        switch (g_sortCol) {
        case 0: c = _wcsicmp(a.name.c_str(), b.name.c_str()); break;
        case 1: c = a.type.compare(b.type); break;
        case 2: c = a.status.compare(b.status); break;
        case 3: c = a.sigPct < b.sigPct ? -1 : a.sigPct > b.sigPct; break;
        case 4: { ULONG x = IpNum(a.ip), y = IpNum(b.ip); c = x < y ? -1 : x > y; break; }
        case 5: case 6: {
            const Traf* x = TrafOf(a);
            const Traf* y = TrafOf(b);
            double u = x ? (g_sortCol == 5 ? x->down : x->up) : -1;
            double vv = y ? (g_sortCol == 5 ? y->down : y->up) : -1;
            c = u < vv ? -1 : u > vv;
            break;
        }
        default: c = _wcsicmp(a.desc.c_str(), b.desc.c_str());
        }
        return g_sortAsc ? c < 0 : c > 0;
    });
}

// 就地更新網卡參數表：列數與項目鍵相同時僅更新變更欄位，保留使用者捲動位置
void ShowDetail() {
    int s = SelNic();
    HWND dl = H(ID_DETAIL);
    wstring d = (s >= 0 && s < (int)g_nics.size()) ? g_nics[s].detail : L"（點選上方網卡以查看網路參數）";
    vector<std::pair<wstring, wstring>> rows;
    size_t pos = 0;
    while (pos <= d.size()) {
        size_t e = d.find(L"\r\n", pos);
        if (e == wstring::npos) e = d.size();
        wstring ln = d.substr(pos, e - pos);
        pos = e + 2;
        if (ln.empty()) continue;
        size_t c = ln.find(L'：');
        wstring k = c == wstring::npos ? L"" : ln.substr(0, c);
        wstring v = c == wstring::npos ? ln : ln.substr(c + 1);
        rows.emplace_back(std::move(k), std::move(v));
    }

    int curCount = ListView_GetItemCount(dl);
    bool sameShape = (curCount == (int)rows.size());
    if (sameShape) {
        wchar_t buf[128];
        for (int i = 0; i < curCount; i++) {
            buf[0] = 0;
            ListView_GetItemText(dl, i, 0, buf, 128);
            if (rows[i].first != buf) { sameShape = false; break; }
        }
    }

    if (sameShape) {
        wchar_t buf[512];
        bool changed = false;
        for (int i = 0; i < curCount; i++) {
            buf[0] = 0;
            ListView_GetItemText(dl, i, 1, buf, 512);
            if (rows[i].second != buf) {
                ListView_SetItemText(dl, i, 1, (LPWSTR)rows[i].second.c_str());
                changed = true;
            }
        }
        if (changed) InvalidateRect(dl, nullptr, FALSE);
        return;
    }

    SendMessageW(dl, WM_SETREDRAW, FALSE, 0);
    ListView_DeleteAllItems(dl);
    for (int i = 0; i < (int)rows.size(); i++) {
        LVITEMW it{};
        it.mask = LVIF_TEXT;
        it.iItem = i;
        it.pszText = (LPWSTR)rows[i].first.c_str();
        ListView_InsertItem(dl, &it);
        ListView_SetItemText(dl, i, 1, (LPWSTR)rows[i].second.c_str());
    }
    SendMessageW(dl, WM_SETREDRAW, TRUE, 0);
    InvalidateRect(dl, nullptr, FALSE);
}

// 各欄寬依內容自動調整（至少容納標題）；下載／上傳每秒變動，用固定寬度避免跳動
void AutoCols() {
    static const wchar_t* hd[] = { L"網路卡名稱", L"類型", L"狀態", L"訊號", L"IPv4", L"下載", L"上傳", L"說明" };
    HDC dc = GetDC(g_list);
    HGDIOBJ of = SelectObject(dc, g_bold);
    auto width = [&](HFONT f, const wchar_t* s) {
        SelectObject(dc, f);
        SIZE sz{};
        GetTextExtentPoint32W(dc, s, (int)wcslen(s), &sz);
        return (int)sz.cx;
    };
    int w[8];
    for (int i = 0; i < 8; i++) w[i] = width(g_bold, hd[i]) + S(24);
    int rate = width(g_mono, L"999.99 MB/s");
    w[5] = std::max(w[5], rate);
    w[6] = std::max(w[6], rate);
    for (auto& n : g_nics) {
        const wstring* t[] = { &n.name, &n.type, &n.status, &n.signal, &n.ip, nullptr, nullptr, &n.desc };
        for (int i = 0; i < 8; i++)
            if (t[i]) w[i] = std::max(w[i], i == 3 ? MixWidth(dc, t[i]->c_str()) : width(i >= 4 && i <= 6 ? g_mono : g_font, t[i]->c_str()));
    }
    SelectObject(dc, of);
    ReleaseDC(g_list, dc);
    for (int i = 0; i < 8; i++) ListView_SetColumnWidth(g_list, i, w[i] + S(18));
    g_colsSized = true;
}

void UpdateNicRow(int i, const Nic& n) {
    ListView_SetItemText(g_list, i, 1, (LPWSTR)n.type.c_str());
    ListView_SetItemText(g_list, i, 2, (LPWSTR)n.status.c_str());
    ListView_SetItemText(g_list, i, 3, (LPWSTR)n.signal.c_str());
    ListView_SetItemText(g_list, i, 4, (LPWSTR)n.ip.c_str());
    const Traf* tp = TrafOf(n);
    wstring d = tp ? FmtRate(tp->down) : L"", u = tp ? FmtRate(tp->up) : L"";
    ListView_SetItemText(g_list, i, 5, (LPWSTR)d.c_str());
    ListView_SetItemText(g_list, i, 6, (LPWSTR)u.c_str());
    ListView_SetItemText(g_list, i, 7, (LPWSTR)n.desc.c_str());
}

void Repopulate(const wstring& keep, bool resetCols) {
    SendMessageW(g_list, WM_SETREDRAW, FALSE, 0);
    ListView_DeleteAllItems(g_list);
    int selIdx = -1;
    HWND cb = H(ID_S_NIC);
    wstring cur = Txt(ID_S_NIC);
    SendMessageW(cb, CB_RESETCONTENT, 0, 0);
    for (int i = 0; i < (int)g_nics.size(); i++) {
        Nic& n = g_nics[i];
        LVITEMW it{};
        it.mask = LVIF_TEXT;
        it.iItem = i;
        it.pszText = (LPWSTR)n.name.c_str();
        ListView_InsertItem(g_list, &it);
        UpdateNicRow(i, n);
        SendMessageW(cb, CB_ADDSTRING, 0, (LPARAM)n.name.c_str());
        if (n.name == keep) selIdx = i;
    }
    int idx = (int)SendMessageW(cb, CB_FINDSTRINGEXACT, -1, (LPARAM)cur.c_str());
    SendMessageW(cb, CB_SETCURSEL, idx >= 0 ? idx : (g_nics.empty() ? -1 : 0), 0);
    if (selIdx >= 0) ListView_SetItemState(g_list, selIdx, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    if (resetCols || !g_colsSized) AutoCols();
    SendMessageW(g_list, WM_SETREDRAW, TRUE, 0);
    InvalidateRect(g_list, nullptr, FALSE);
    ShowDetail();
}

void ApplyNics(vector<Nic> v, bool force, bool resetCols) {
    wstring sig;
    for (auto& n : v) sig += n.name + L"|" + n.status + L"|" + n.signal + L"|" + n.detail + L";";
    if (!force && sig == g_sig) return;
    g_sig = sig;
    SortNicsVec(v);

    // 網卡清單順序與名稱未變時，就地更新欄位而不重建 ListView、不覆寫使用者手動調整的欄寬
    bool sameOrder = !resetCols && g_colsSized && v.size() == g_nics.size();
    if (sameOrder) {
        for (size_t i = 0; i < v.size(); i++) {
            if (v[i].name != g_nics[i].name) { sameOrder = false; break; }
        }
    }

    if (sameOrder) {
        g_nics = std::move(v);
        for (int i = 0; i < (int)g_nics.size(); i++) UpdateNicRow(i, g_nics[i]);
        InvalidateRect(g_list, nullptr, FALSE);
        ShowDetail();
        return;
    }

    int sel = SelNic();
    wstring keep = (sel >= 0 && sel < (int)g_nics.size()) ? g_nics[sel].name : L"";
    g_nics = std::move(v);
    Repopulate(keep, resetCols || !g_colsSized);
}

void RefreshNicsAsync(bool force, bool showStatus = false, bool resetCols = false) {
    if (g_pollBusy) {
        g_pollPending = true;
        g_pollPendingForce |= force;
        g_pollPendingStatus |= showStatus;
        g_pollPendingCols |= resetCols;
        return;
    }
    g_pollBusy = true;
    HWND wnd = g_wnd;
    auto closing = g_closing;
    std::thread([wnd, closing, force, showStatus, resetCols]() {
        HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        auto* res = new NicsResult();
        res->nics = EnumNics();
        res->force = force;
        res->showStatus = showStatus;
        res->resetCols = resetCols;
        if (SUCCEEDED(hr)) CoUninitialize();
        if (closing->load() || !PostMessageW(wnd, WM_APP_NICS_READY, 0, (LPARAM)res)) delete res;
    }).detach();
}

void SetNicOpBusy(bool busy) {
    g_opBusy = busy;
    EnableWindow(H(ID_BTN_APPLY), !busy);
    EnableWindow(H(ID_BTN_ENABLE), !busy);
    EnableWindow(H(ID_BTN_DISABLE), !busy);
}

void RunNicOpAsync(int btnId, wstring nicName, Prof prof) {
    if (g_opBusy) return;
    SetNicOpBusy(true);
    SetStatus(btnId == ID_BTN_APPLY ? L"正在套用方案至 " + nicName + L"…"
            : btnId == ID_BTN_ENABLE ? L"正在啟用 " + nicName + L"…" : L"正在停用 " + nicName + L"…");
    HWND wnd = g_wnd;
    auto closing = g_closing;
    std::thread([wnd, closing, btnId, nicName = std::move(nicName), prof = std::move(prof)]() {
        HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        auto* res = new OpResult();
        if (btnId == ID_BTN_APPLY) res->msg = ApplyProfile(nicName, prof);
        else res->msg = SetNicAdmin(nicName, btnId == ID_BTN_ENABLE);
        for (int i = 0; i < 8 && !closing->load(); i++) Sleep(100);
        if (!closing->load()) res->nics = EnumNics();
        if (SUCCEEDED(hr)) CoUninitialize();
        if (closing->load() || !PostMessageW(wnd, WM_APP_OP_DONE, 0, (LPARAM)res)) delete res;
    }).detach();
}

void SetSchedOpBusy(bool busy) {
    g_schedOpBusy = busy;
    EnableWindow(H(ID_S_ADD), !busy);
    EnableWindow(H(ID_S_UPD), !busy);
    EnableWindow(H(ID_S_DEL), !busy);
}

void RefreshSchedList() {
    HWND l = H(ID_S_LIST);
    ListView_DeleteAllItems(l);
    static const wchar_t* dn[] = { L"日", L"一", L"二", L"三", L"四", L"五", L"六" };
    vector<int> queryIds;
    for (int i = 0; i < (int)g_sch.size(); i++) {
        Sched& e = g_sch[i];
        wchar_t tm[16];
        wsprintfW(tm, L"%02d:%02d", e.hh, e.mm);
        wstring pr = e.action == 0 ? CurProf(e.prof).name : L"-";
        wstring md = e.mode == 0 ? L"每日" : L"每週 週" + wstring(dn[e.day % 7]);
        LVITEMW it{};
        it.mask = LVIF_TEXT;
        it.iItem = i;
        it.pszText = (LPWSTR)(e.en ? L"是" : L"否");
        ListView_InsertItem(l, &it);
        ListView_SetItemText(l, i, 1, (LPWSTR)ActName(e.action));
        ListView_SetItemText(l, i, 2, (LPWSTR)e.nic.c_str());
        ListView_SetItemText(l, i, 3, (LPWSTR)pr.c_str());
        ListView_SetItemText(l, i, 4, (LPWSTR)md.c_str());
        ListView_SetItemText(l, i, 5, tm);
        ListView_SetItemText(l, i, 6, (LPWSTR)(e.en ? L"查詢中…" : L"（未啟用）"));
        if (e.en) queryIds.push_back(e.id);
    }
    unsigned seq = ++g_schedSeq;
    if (queryIds.empty()) return;
    HWND wnd = g_wnd;
    auto closing = g_closing;
    std::thread([wnd, closing, seq, queryIds = std::move(queryIds)]() {
        auto* res = new SchedNextResult();
        res->seq = seq;
        for (int id : queryIds) {
            if (closing->load()) break;
            res->nextRuns[id] = TaskNextRun(id);
        }
        if (closing->load() || !PostMessageW(wnd, WM_APP_SCHED_NEXT, 0, (LPARAM)res)) delete res;
    }).detach();
}

void RunSchedOpAsync(SchedOpKind kind, Sched e, wstring profName, int selectIdx) {
    SetSchedOpBusy(true);
    SetStatus(L"正在更新工作排程器…");
    HWND wnd = g_wnd;
    auto closing = g_closing;
    std::thread([wnd, closing, kind, e = std::move(e), profName = std::move(profName), selectIdx]() {
        auto* res = new SchedOpResult();
        res->kind = kind;
        res->en = e.en;
        res->selectIdx = selectIdx;
        if (kind == SOP_DEL) {
            TaskDelete(e.id);
            res->ok = true;
        } else {
            res->ok = TaskSync(e, profName);
            if (res->ok && e.en && !closing->load()) res->nextRun = TaskNextRun(e.id);
        }
        if (closing->load() || !PostMessageW(wnd, WM_APP_SCHED_OP_DONE, 0, (LPARAM)res)) delete res;
    }).detach();
}

void SyncProfTasksAsync(int profIdx, wstring baseMsg) {
    vector<std::pair<Sched, wstring>> items;
    for (const auto& e : g_sch) {
        if (e.en && e.action == 0 && (profIdx < 0 || e.prof == profIdx)) {
            items.emplace_back(e, CurProf(e.prof).name);
        }
    }
    if (items.empty()) {
        SetStatus(baseMsg);
        return;
    }
    SetStatus(baseMsg + L"（正在同步工作排程器…）");
    HWND wnd = g_wnd;
    auto closing = g_closing;
    std::thread([wnd, closing, items = std::move(items), baseMsg = std::move(baseMsg)]() {
        auto* res = new ProfSyncResult();
        res->baseMsg = baseMsg;
        for (const auto& kv : items) {
            if (closing->load()) break;
            if (!TaskSync(kv.first, kv.second)) res->failCount++;
        }
        if (closing->load() || !PostMessageW(wnd, WM_APP_PROF_SYNC, 0, (LPARAM)res)) delete res;
    }).detach();
}

void ShowPage(int pg) {
    for (auto& c : g_ctl) if (c.pg >= 0) ShowWindow(c.h, c.pg == pg ? SW_SHOW : SW_HIDE);
    InvalidateRect(g_wnd, nullptr, FALSE);
}

void AddItems(int id, std::initializer_list<const wchar_t*> l) {
    for (auto s : l) SendMessageW(H(id), CB_ADDSTRING, 0, (LPARAM)s);
}

void RefreshProfCombos() {
    for (int id : { ID_APPLYSEL, ID_P_SEL, ID_S_PROF }) {
        int c = (int)SendMessageW(H(id), CB_GETCURSEL, 0, 0);
        if (c < 0) c = 0;
        if (c >= (int)g_prof.size()) c = (int)g_prof.size() - 1;
        SendMessageW(H(id), CB_RESETCONTENT, 0, 0);
        for (auto& p : g_prof) SendMessageW(H(id), CB_ADDSTRING, 0, (LPARAM)p.name.c_str());
        SendMessageW(H(id), CB_SETCURSEL, c, 0);
    }
}

void LoadProfUi() {
    int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0);
    if (i < 0) return;
    Prof& p = CurProf(i);
    SetWindowTextW(H(ID_P_NAME), p.name.c_str());
    SendMessageW(H(ID_P_DHCP), BM_SETCHECK, p.dhcp, 0);
    SetWindowTextW(H(ID_P_IP), p.ip.c_str());
    SetWindowTextW(H(ID_P_MASK), p.mask.c_str());
    SetWindowTextW(H(ID_P_GW), p.gw.c_str());
    SetWindowTextW(H(ID_P_DNS1), p.dns1.c_str());
    SetWindowTextW(H(ID_P_DNS2), p.dns2.c_str());
    for (int id = ID_P_IP; id <= ID_P_DNS2; id++) EnableWindow(H(id), !p.dhcp);
}

void ToTray() { ShowWindow(g_wnd, SW_HIDE); }
void FromTray() { ShowWindow(g_wnd, SW_RESTORE); ShowWindow(g_wnd, SW_SHOW); SetForegroundWindow(g_wnd); }

void BringOut() {
    FromTray();
    RECT r;
    GetWindowRect(g_wnd, &r);
    MONITORINFO mi{ sizeof mi };
    GetMonitorInfoW(MonitorFromWindow(g_wnd, MONITOR_DEFAULTTONEAREST), &mi);
    int x = (mi.rcWork.left + mi.rcWork.right - (r.right - r.left)) / 2;
    int y = (mi.rcWork.top + mi.rcWork.bottom - (r.bottom - r.top)) / 2;
    SetWindowPos(g_wnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE);
    SetWindowPos(g_wnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    FLASHWINFO f{ sizeof f, g_wnd, FLASHW_ALL, 5, 0 };
    FlashWindowEx(&f);
}

void LoadSchedUi() {
    int i = SelSch();
    if (i < 0 || i >= (int)g_sch.size()) return;
    Sched& e = g_sch[i];
    SendMessageW(H(ID_S_ACT), CB_SETCURSEL, e.action, 0);
    SendMessageW(H(ID_S_PROF), CB_SETCURSEL, e.prof, 0);
    SendMessageW(H(ID_S_MODE), CB_SETCURSEL, e.mode, 0);
    SendMessageW(H(ID_S_DAY), CB_SETCURSEL, e.day, 0);
    SendMessageW(H(ID_S_EN), BM_SETCHECK, e.en, 0);
    EnableWindow(H(ID_S_DAY), e.mode == 1);
    EnableWindow(H(ID_S_PROF), e.action == 0);
    SetWindowTextW(H(ID_S_HH), std::to_wstring(e.hh).c_str());
    SetWindowTextW(H(ID_S_MM), std::to_wstring(e.mm).c_str());
    int c = (int)SendMessageW(H(ID_S_NIC), CB_FINDSTRINGEXACT, -1, (LPARAM)e.nic.c_str());
    if (c >= 0) SendMessageW(H(ID_S_NIC), CB_SETCURSEL, c, 0);
}

bool ReadSchedUi(Sched& e) {
    int hh = _wtoi(Txt(ID_S_HH).c_str()), mm = _wtoi(Txt(ID_S_MM).c_str());
    if (hh < 0 || hh > 23 || mm < 0 || mm > 59) { SetStatus(L"時間格式錯誤"); return false; }
    e.nic = Txt(ID_S_NIC);
    if (e.nic.empty()) { SetStatus(L"請選擇網卡"); return false; }
    e.action = std::max(0, (int)SendMessageW(H(ID_S_ACT), CB_GETCURSEL, 0, 0));
    e.prof = std::max(0, (int)SendMessageW(H(ID_S_PROF), CB_GETCURSEL, 0, 0));
    e.mode = std::max(0, (int)SendMessageW(H(ID_S_MODE), CB_GETCURSEL, 0, 0));
    e.day = std::max(0, (int)SendMessageW(H(ID_S_DAY), CB_GETCURSEL, 0, 0));
    e.hh = hh;
    e.mm = mm;
    e.en = SendMessageW(H(ID_S_EN), BM_GETCHECK, 0, 0) == BST_CHECKED;
    return true;
}

HWND Mk(int pg, const wchar_t* cls, const wchar_t* txt, DWORD st, int x, int y, int w, int h, int id, int role = R_TEXT, HFONT* f = &g_font) {
    int kind = CK_PLAIN;
    UINT_PTR sub = 0;
    if (!_wcsicmp(cls, L"EDIT")) { kind = CK_EDIT; sub = 4; st &= ~WS_BORDER; }
    else if (!_wcsicmp(cls, WC_LISTVIEWW)) { kind = CK_LIST; st = (st & ~WS_BORDER) | LVS_SHAREIMAGELISTS; }
    else if (!_wcsicmp(cls, L"COMBOBOX")) { kind = CK_COMBO; sub = 3; st |= CBS_OWNERDRAWFIXED | CBS_HASSTRINGS; }
    else if (!_wcsicmp(cls, L"BUTTON")) sub = (st & BS_TYPEMASK) == BS_OWNERDRAW ? 1 : 2;
    HWND c = CreateWindowExW(0, cls, txt, WS_CHILD | st, S(x), S(y), S(w), S(h), g_wnd, (HMENU)(INT_PTR)id, nullptr, nullptr);
    if (sub) SetWindowSubclass(c, CtlProc, sub, 0);
    g_ctl.push_back({ c, pg, RECT{ x, y, x + w, y + h }, kind, f, role });
    return c;
}

void Lbl(int pg, const wchar_t* t, int x, int y, int w = 120) { Mk(pg, L"STATIC", t, SS_LEFT | SS_CENTERIMAGE, x, y, w, 32, 0, R_LABEL); }
HWND Btn(int pg, const wchar_t* t, int x, int y, int w, int id, BtnKind k) { g_btnClr[id] = k; return Mk(pg, L"BUTTON", t, BS_OWNERDRAW | WS_TABSTOP, x, y, w, 32, id); }
HWND Edt(int pg, int x, int y, int w, int id, HFONT* f = &g_font) { return Mk(pg, L"EDIT", L"", ES_AUTOHSCROLL | WS_TABSTOP, x, y, w, 32, id, R_TEXT, f); }
HWND Cmb(int pg, int x, int y, int w, int id) { return Mk(pg, L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, x, y, w, 260, id); }

void Place(const Ctl& c) {
    RECT r = SR(c.r);
    if (c.kind == CK_EDIT) {
        HDC dc = GetDC(c.h);
        HGDIOBJ of = SelectObject(dc, *c.f);
        TEXTMETRICW tm;
        GetTextMetricsW(dc, &tm);
        SelectObject(dc, of);
        ReleaseDC(c.h, dc);
        r.left += S(10);
        r.right -= S(10);
        r.top += (r.bottom - r.top - tm.tmHeight) / 2;
        r.bottom = r.top + tm.tmHeight;
    } else if (c.kind == CK_LIST) {
        InflateRect(&r, -S(4), -S(4));
    }
    MoveWindow(c.h, r.left, r.top, r.right - r.left, r.bottom - r.top, TRUE);
}

void ColWidths(int id, std::initializer_list<int> w) {
    int i = 0;
    for (int v : w) ListView_SetColumnWidth(H(id), i++, S(v));
}

void ApplyDpi() {
    HFONT old[] = { g_font, g_bold, g_fontBig, g_head, g_title, g_mono, g_monoB };
    HIMAGELIST oldImg = g_rowImg;
    MakeFonts();
    g_rowImg = ImageList_Create(1, S(24), ILC_COLOR, 1, 1);
    for (auto& c : g_ctl) {
        SendMessageW(c.h, WM_SETFONT, (WPARAM)*c.f, TRUE);
        if (c.kind == CK_COMBO) {
            SendMessageW(c.h, CB_SETITEMHEIGHT, (WPARAM)-1, S(32) - 6);
            SendMessageW(c.h, CB_SETITEMHEIGHT, 0, S(28));
        }
        if (c.kind == CK_LIST) ListView_SetImageList(c.h, g_rowImg, LVSIL_SMALL);
        Place(c);
    }
    SendMessageW(g_tab, WM_SETFONT, (WPARAM)g_font, TRUE);
    MoveWindow(g_tab, S(12), S(50), S(776), S(36), TRUE);
    TabCtrl_SetItemSize(g_tab, S(96), S(32));
    ColWidths(ID_DETAIL, { 140, 585 });
    ColWidths(ID_S_LIST, { 46, 76, 132, 96, 84, 56, 235 });
    ColWidths(ID_HELP, { 150, 575 });
    g_colsSized = false;
    if (!g_nics.empty()) AutoCols();
    for (HFONT f : old) if (f) DeleteObject(f);
    if (oldImg) ImageList_Destroy(oldImg);
}

void ApplyTheme() {
    if (g_brBg) DeleteObject(g_brBg);
    if (g_brCard) DeleteObject(g_brCard);
    g_brBg = CreateSolidBrush(T().bg);
    g_brCard = CreateSolidBrush(T().card);
    for (auto& c : g_ctl) {
        if (c.kind == CK_LIST) StyleList(c.h);
        if (c.kind == CK_COMBO) {
            COMBOBOXINFO ci{ sizeof ci };
            if (GetComboBoxInfo(c.h, &ci)) SetWindowTheme(ci.hwndList, T().dark ? L"DarkMode_Explorer" : L"Explorer", nullptr);
        }
    }
    ThemeTitle(g_wnd);
    RedrawWindow(g_wnd, nullptr, nullptr, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
}

void PaintMain(HDC dc, const RECT& rc) {
    Fill(dc, rc, T().bg);
    RECT title{ S(16), S(8), S(360), S(44) };
    Text(dc, L"網卡切換工具", title, g_title, T().text, DT_LEFT);
    Round(dc, SR(RECT{ 12, 92, 788, 580 }), S(10), T().card, T().border);
    int page = TabCtrl_GetCurSel(g_tab);
    for (auto& c : g_ctl) {
        if (c.pg != page) continue;
        if (c.kind == CK_EDIT) EditFrame(dc, SR(c.r), c.h);
        if (c.kind == CK_LIST) Round(dc, SR(c.r), S(8), T().card, T().border);
    }
    if (page == 3) {
        RECT r = SR(RECT{ 40, 210, 168, 338 });
        if (T().dark) Round(dc, r, S(12), LOGO_PLATE);
        if (HICON ic = (HICON)LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1), IMAGE_ICON, S(128), S(128), 0)) {
            DrawIconEx(dc, r.left, r.top, ic, S(128), S(128), 0, nullptr, DI_NORMAL);
            DestroyIcon(ic);
        }
    }
    if (page == 5) if (Gdiplus::Bitmap* logo = LoadLogo()) {
        int w = S((int)logo->GetWidth()), h = S((int)logo->GetHeight());
        RECT r{ S(760) - w, S(556) - h, S(760), S(556) };
        if (T().dark) { RECT p = r; InflateRect(&p, S(6), S(6)); Round(dc, p, S(12), LOGO_PLATE); }
        Gdiplus::Graphics g(dc);
        g.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
        g.DrawImage(logo, Gdiplus::Rect(r.left, r.top, w, h));
    }
}

const Ctl* FindCtl(HWND h) {
    for (auto& c : g_ctl) if (c.h == h) return &c;
    return nullptr;
}

LRESULT ListDraw(NMHDR* nh) {
    NMLVCUSTOMDRAW* cd = (NMLVCUSTOMDRAW*)nh;
    if (nh->idFrom == ID_LIST) return DrawList(cd, [](int row, int col, const wchar_t*, RECT r, HDC dc, COLORREF bk, Cell& k) {
        if (row >= (int)g_nics.size()) return false;
        const Nic& n = g_nics[row];
        if (col == 2) k.fg = n.status == L"已連線" ? Ink(COk()) : n.status == L"未連線" ? Ink(CWarn()) : T().sub;
        if (col == 3) { k.fg = Ink(n.sigLevel == 1 ? COk() : n.sigLevel == 2 ? CWarn() : CDel()); k.mono = true; }
        if (col == 4) k.mono = true;
        if (col == 5 || col == 6) {
            const Traf* tp = TrafOf(n);
            bool dn = col == 5;
            COLORREF c = dn ? COk() : CBlue();
            if (tp) {
                double bps = dn ? tp->down : tp->up, fr = log10(1 + bps) / 8.1;
                if (fr > 1) fr = 1;
                RECT br = r;
                br.top += S(3);
                br.bottom -= S(3);
                br.right = br.left + (LONG)((r.right - r.left) * fr);
                Fill(dc, br, Mix(c, bk, 30));
                RECT tr = r;
                tr.left += S(4);
                TextMix(dc, FmtRate(bps).c_str(), tr, Ink(c));
            }
            return true;
        }
        return false;
    });
    if (nh->idFrom == ID_DETAIL) return DrawList(cd, [](int row, int col, const wchar_t* s, RECT r, HDC dc, COLORREF, Cell& k) {
        if (col == 0) { k.fg = T().sub; return false; }
        wchar_t key[64] = L"";
        ListView_GetItemText(H(ID_DETAIL), row, 0, key, 64);
        int ns = SelNic();
        if (wcscmp(key, L"訊號強度") == 0 && ns >= 0 && ns < (int)g_nics.size() && g_nics[ns].sigLevel > 0) {
            DrawSig(dc, r, g_nics[ns].sigLevel, s);
            return true;
        }
        k.mono = wcscmp(key, L"說明") != 0 && wcscmp(key, L"DNS 尾碼") != 0 && !wcsstr(key, L"SSID");
        return false;
    });
    if (nh->idFrom == ID_S_LIST) return DrawList(cd, [](int, int col, const wchar_t*, RECT, HDC, COLORREF, Cell& k) {
        k.mono = col == 5 || col == 6;
        return false;
    });
    return DrawList(cd, [](int, int, const wchar_t*, RECT, HDC, COLORREF, Cell&) { return false; });
}

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_CREATE: {
        g_wnd = h;
        g_dpi = GetDpiForWindow(h);
        g_closing = std::make_shared<std::atomic<bool>>(false);
        g_tab = CreateWindowExW(0, WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TCS_FIXEDWIDTH, S(12), S(50), S(776), S(36), h, (HMENU)ID_TAB, nullptr, nullptr);
        SetWindowSubclass(g_tab, TabProc, 1, 0);
        const wchar_t* tn[] = { L"網卡管理", L"網路方案", L"排程", L"選項", L"說明", L"版權" };
        for (int i = 0; i < 6; i++) {
            TCITEMW ti{};
            ti.mask = TCIF_TEXT;
            ti.pszText = (LPWSTR)tn[i];
            TabCtrl_InsertItem(g_tab, i, &ti);
        }
        // 標題列右上角：佈景主題
        Mk(-1, L"STATIC", L"佈景主題", SS_LEFT | SS_CENTERIMAGE | WS_VISIBLE, 542, 10, 64, 32, 0, R_LABEL);
        Mk(-1, L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP | WS_VISIBLE, 614, 10, 170, 260, ID_THEME);
        // page 0
        g_list = Mk(0, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP, 24, 104, 752, 261, ID_LIST);
        const wchar_t* cn[] = { L"網路卡名稱", L"類型", L"狀態", L"訊號", L"IPv4", L"下載", L"上傳", L"說明" };
        int cw[] = { 110, 50, 70, 150, 125, 95, 95, 170 };
        for (int i = 0; i < 8; i++) {
            LVCOLUMNW c{};
            c.mask = LVCF_TEXT | LVCF_WIDTH;
            c.pszText = (LPWSTR)cn[i];
            c.cx = S(cw[i]);
            ListView_InsertColumn(g_list, i, &c);
        }
        Lbl(0, L"套用方案：", 24, 375, 76);
        Cmb(0, 102, 375, 170, ID_APPLYSEL);
        Btn(0, L"套用方案", 284, 375, 110, ID_BTN_APPLY, BK_PRIMARY);
        Btn(0, L"啟用網卡", 404, 375, 110, ID_BTN_ENABLE, BK_OK);
        Btn(0, L"停用網卡", 524, 375, 110, ID_BTN_DISABLE, BK_DEL);
        Btn(0, L"重新整理", 666, 375, 110, ID_BTN_REFRESH, BK_SLATE);
        Mk(0, L"STATIC", L"網卡參數", SS_LEFT | SS_CENTERIMAGE, 24, 413, 200, 26, 0, R_TEXT, &g_head);
        {
            HWND dl = Mk(0, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL, 24, 441, 752, 127, ID_DETAIL);
            LVCOLUMNW c{};
            c.mask = LVCF_TEXT | LVCF_WIDTH;
            c.pszText = (LPWSTR)L"項目";
            c.cx = S(140);
            ListView_InsertColumn(dl, 0, &c);
            c.pszText = (LPWSTR)L"內容";
            c.cx = S(585);
            ListView_InsertColumn(dl, 1, &c);
        }
        // page 1
        Lbl(1, L"選擇方案：", 40, 116);
        Cmb(1, 170, 116, 240, ID_P_SEL);
        Btn(1, L"新增方案", 424, 116, 100, ID_P_ADD, BK_PRIMARY);
        Btn(1, L"刪除方案", 534, 116, 100, ID_P_DEL, BK_DEL);
        Lbl(1, L"方案名稱：", 40, 156); Edt(1, 170, 156, 240, ID_P_NAME);
        Mk(1, L"BUTTON", L"使用 DHCP（自動取得）", BS_AUTOCHECKBOX | WS_TABSTOP, 170, 196, 260, 32, ID_P_DHCP);
        Lbl(1, L"IP 位址：", 40, 236); Edt(1, 170, 236, 240, ID_P_IP, &g_mono);
        Lbl(1, L"子網路遮罩：", 40, 276); Edt(1, 170, 276, 240, ID_P_MASK, &g_mono);
        Lbl(1, L"預設閘道：", 40, 316); Edt(1, 170, 316, 240, ID_P_GW, &g_mono);
        Lbl(1, L"慣用 DNS：", 40, 356); Edt(1, 170, 356, 240, ID_P_DNS1, &g_mono);
        Lbl(1, L"其他 DNS：", 40, 396); Edt(1, 170, 396, 240, ID_P_DNS2, &g_mono);
        Btn(1, L"儲存方案", 170, 440, 120, ID_P_SAVE, BK_OK);
        // page 2
        {
            HWND sl = Mk(2, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP, 24, 104, 752, 262, ID_S_LIST);
            const wchar_t* sn[] = { L"啟用", L"動作", L"網卡", L"方案", L"週期", L"時間", L"下次執行（Windows 工作排程器）" };
            for (int i = 0; i < 7; i++) {
                LVCOLUMNW c{};
                c.mask = LVCF_TEXT;
                c.pszText = (LPWSTR)sn[i];
                ListView_InsertColumn(sl, i, &c);
            }
        }
        Lbl(2, L"動作：", 24, 378, 44); Cmb(2, 68, 378, 130, ID_S_ACT);
        Lbl(2, L"網卡：", 212, 378, 44); Cmb(2, 256, 378, 240, ID_S_NIC);
        Lbl(2, L"方案：", 510, 378, 44); Cmb(2, 554, 378, 222, ID_S_PROF);
        Lbl(2, L"週期：", 24, 420, 44); Cmb(2, 68, 420, 100, ID_S_MODE);
        Lbl(2, L"星期：", 182, 420, 44); Cmb(2, 226, 420, 100, ID_S_DAY);
        Lbl(2, L"時間：", 340, 420, 44); Edt(2, 384, 420, 50, ID_S_HH, &g_mono); Lbl(2, L":", 438, 420, 10); Edt(2, 450, 420, 50, ID_S_MM, &g_mono);
        Mk(2, L"BUTTON", L"啟用此排程", BS_AUTOCHECKBOX | WS_TABSTOP, 524, 420, 160, 32, ID_S_EN);
        Btn(2, L"確定新增", 24, 464, 110, ID_S_ADD, BK_OK);
        Btn(2, L"確定修改", 144, 464, 110, ID_S_UPD, BK_WARN);
        Btn(2, L"刪除", 264, 464, 110, ID_S_DEL, BK_DEL);
        Mk(2, L"STATIC", L"排程交由 Windows 工作排程器執行（工作名稱 \\NicSwitch\\Sched_編號），程式不需常駐；電腦睡眠或關機而錯過時，會在開機或喚醒後補跑。", SS_LEFT, 24, 508, 752, 48, 0, R_LABEL);
        // page 3
        Mk(3, L"BUTTON", L"隨 Windows 開機自動啟動（啟動後隱藏至系統匣）", BS_AUTOCHECKBOX | WS_TABSTOP, 40, 116, 500, 28, ID_O_AUTO);
        Lbl(3, L"版本：", 40, 160, 60);
        Mk(3, L"STATIC", APP_VER, SS_LEFT | SS_CENTERIMAGE, 100, 160, 300, 32, 0, R_TEXT, &g_monoB);
        // page 5：版權
        Mk(5, L"STATIC", L"使用說明：", SS_LEFT, 40, 116, 92, 26, 0, R_LABEL, &g_fontBig);
        Mk(5, L"STATIC", L"所有檔案依 MIT License 自由使用、修改與散佈。", SS_LEFT, 134, 116, 600, 26, 0, R_TEXT, &g_fontBig);
        Mk(5, L"STATIC", L"歡迎用於推廣下列網站，形式不限。", SS_LEFT, 134, 140, 600, 26, 0, R_TEXT, &g_fontBig);
        Mk(5, L"SysLink", L"<a href=\"https://web.ija.one\">https://web.ija.one</a>", WS_TABSTOP, 134, 164, 600, 26, 993, R_TEXT, &g_fontBig);
        Mk(5, L"STATIC", L"專案網址：", SS_LEFT, 40, 210, 92, 26, 0, R_LABEL, &g_fontBig);
        Mk(5, L"SysLink", L"<a href=\"https://github.com/mybobtw\">https://github.com/mybobtw</a>", WS_TABSTOP, 134, 210, 600, 26, 991, R_TEXT, &g_fontBig);
        Mk(5, L"STATIC", L"開源授權：", SS_LEFT, 40, 250, 92, 26, 0, R_LABEL, &g_fontBig);
        Mk(5, L"SysLink", L"<a href=\"https://github.com/mybobtw/nic-switch_x64/blob/main/LICENSE\">MIT License</a>，Copyright (c) 2026 mybobtw", WS_TABSTOP, 134, 250, 600, 26, 992, R_TEXT, &g_fontBig);
        // page 4：說明
        {
            HWND hl = Mk(4, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL, 24, 104, 752, 464, ID_HELP);
            LVCOLUMNW c{};
            c.mask = LVCF_TEXT | LVCF_WIDTH;
            c.pszText = (LPWSTR)L"項目";
            c.cx = S(150);
            ListView_InsertColumn(hl, 0, &c);
            c.pszText = (LPWSTR)L"說明";
            c.cx = S(575);
            ListView_InsertColumn(hl, 1, &c);
            const wchar_t* rows[][2] = {
                { L"已連線（綠）", L"網卡已啟用，且已連上網路" },
                { L"未連線（橘）", L"網卡已啟用，但沒連上網路（網路線拔除、未連上 Wi-Fi）" },
                { L"已停用（灰）", L"網卡在 Windows 被停用，可按「啟用網卡」恢復" },
                { L"訊號：優（綠）", L"網卡參數表三角 3 格全亮，訊號品質 70% 以上" },
                { L"訊號：良（橘）", L"三角 2 格亮，訊號品質 40%–69%" },
                { L"訊號：劣（紅）", L"三角 1 格亮，訊號品質低於 40%" },
                { L"訊號顯示條件", L"僅無線網卡且已連線；其他情況留白" },
                { L"訊號百分比", L"Windows 回報的訊號品質（0–100）" },
                { L"無線網卡參數", L"選取無線網卡，網卡參數會顯示 SSID 與訊號強度（含三角形）" },
                { L"雙擊網卡", L"已停用的啟用；有線網卡停用；已啟用的無線網卡開啟 Wi-Fi 視窗" },
                { L"連接 Wi-Fi", L"雙擊無線網卡：掃描附近網路並連線；已儲存的免密碼，新網路輸入密碼" },
                { L"Wi-Fi 狀態", L"已連線（綠）、已儲存（藍）、未儲存（橘，第一次連線）" },
                { L"流量欄", L"下載（綠）、上傳（藍）每秒更新，長條為對數刻度" },
                { L"系統匣燈號", L"圖示底部左格＝下載、右格＝上傳；有流量時閃爍，滑鼠移上去看總速度" },
                { L"排序", L"點欄位標題排序，再點一次切換遞增／遞減" },
                { L"自動更新", L"清單每 3 秒於背景更新；插拔網卡會自動反映並保留欄寬與捲軸" },
                { L"網卡清單", L"與 Windows「網路連線」資料夾一致" },
                { L"排程", L"由 Windows 工作排程器執行（\\NicSwitch\\Sched_編號），程式不需常駐" },
                { L"排程動作", L"套用方案、啟用網卡、停用網卡；可建立多筆，每日或每週" },
                { L"錯過排程", L"睡眠或關機而錯過時，開機或喚醒後補跑；結果記於 nic-switch_x64.log" },
                { L"設定檔", L"與 exe 同資料夾的 nic-switch_x64.xml" },
                { L"佈景主題", L"右上角下拉選單切換 10 組配色，立即生效並記錄於設定檔" }
            };
            for (int r = 0; r < (int)(sizeof rows / sizeof rows[0]); r++) {
                LVITEMW it{};
                it.mask = LVIF_TEXT;
                it.iItem = r;
                it.pszText = (LPWSTR)rows[r][0];
                ListView_InsertItem(hl, &it);
                ListView_SetItemText(hl, r, 1, (LPWSTR)rows[r][1]);
            }
        }
        g_status = Mk(-1, L"STATIC", L"正在載入網卡清單…", SS_LEFT | SS_CENTERIMAGE | WS_VISIBLE, 16, 586, 768, 24, ID_STATUS);
        for (int i = 0; i < THEME_N; i++) SendMessageW(H(ID_THEME), CB_ADDSTRING, 0, (LPARAM)THEMES[i].name);
        SendMessageW(H(ID_THEME), CB_SETCURSEL, g_theme, 0);
        ApplyDpi();
        AddItems(ID_S_ACT, { L"套用方案", L"啟用網卡", L"停用網卡" });
        AddItems(ID_S_MODE, { L"每日", L"每週" });
        AddItems(ID_S_DAY, { L"週日", L"週一", L"週二", L"週三", L"週四", L"週五", L"週六" });
        RefreshProfCombos();
        SendMessageW(H(ID_P_SEL), CB_SETCURSEL, 0, 0);
        LoadProfUi();
        SendMessageW(H(ID_S_ACT), CB_SETCURSEL, 0, 0);
        SendMessageW(H(ID_S_MODE), CB_SETCURSEL, 0, 0);
        SendMessageW(H(ID_S_DAY), CB_SETCURSEL, 1, 0);
        SendMessageW(H(ID_S_EN), BM_SETCHECK, BST_CHECKED, 0);
        SetWindowTextW(H(ID_S_HH), L"8");
        SetWindowTextW(H(ID_S_MM), L"0");
        SendMessageW(H(ID_O_AUTO), BM_SETCHECK, AutoGet(), 0);
        EnableWindow(H(ID_S_DAY), FALSE);
        ShowDetail();
        RefreshSchedList();
        ShowPage(0);

        g_nid = { sizeof g_nid };
        g_nid.hWnd = h;
        g_nid.uID = 1;
        g_nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        g_nid.uCallbackMessage = WM_TRAY;
        g_nid.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1));
        wcscpy_s(g_nid.szTip, L"Nic Switch");
        Shell_NotifyIconW(NIM_ADD, &g_nid);

        SetTimer(h, ID_TM_POLL, 3000, nullptr);
        SetTimer(h, ID_TM_TRAF, 1000, nullptr);
        SetTimer(h, ID_TM_BLINK, 300, nullptr);
        ApplyTheme();
        RefreshNicsAsync(true, false, true);
        return 0;
    }
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC pdc = BeginPaint(h, &ps);
        RECT rc;
        GetClientRect(h, &rc);
        Buffered(pdc, rc, [&](HDC dc) { PaintMain(dc, rc); });
        EndPaint(h, &ps);
        return 0;
    }
    case WM_LBUTTONDOWN: {
        POINT p{ (short)LOWORD(l), (short)HIWORD(l) };
        int page = TabCtrl_GetCurSel(g_tab);
        for (auto& c : g_ctl) {
            RECT r = SR(c.r);
            if (c.pg == page && c.kind == CK_EDIT && IsWindowEnabled(c.h) && PtInRect(&r, p)) SetFocus(c.h);
        }
        return 0;
    }
    case WM_DPICHANGED: {
        g_dpi = HIWORD(w);
        ApplyDpi();
        const RECT* s = (const RECT*)l;
        RECT r{ 0, 0, S(800), S(620) };
        AdjustWindowRectExForDpi(&r, (DWORD)GetWindowLongW(h, GWL_STYLE), FALSE, 0, g_dpi);
        SetWindowPos(h, nullptr, s->left, s->top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        RedrawWindow(h, nullptr, nullptr, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        return 0;
    }
    case WM_MEASUREITEM: ((MEASUREITEMSTRUCT*)l)->itemHeight = S(28); return TRUE;
    case WM_DRAWITEM: {
        auto d = (DRAWITEMSTRUCT*)l;
        if (d->CtlType == ODT_COMBOBOX) {
            if (d->itemState & ODS_COMBOBOXEDIT) { InvalidateRect(d->hwndItem, nullptr, FALSE); return TRUE; }
            bool sel = (d->itemState & ODS_SELECTED) != 0;
            Fill(d->hDC, d->rcItem, sel ? T().accent : T().card);
            wchar_t s[256] = L"";
            if ((int)d->itemID >= 0 && SendMessageW(d->hwndItem, CB_GETLBTEXTLEN, d->itemID, 0) < 256)
                SendMessageW(d->hwndItem, CB_GETLBTEXT, d->itemID, (LPARAM)s);
            RECT t = d->rcItem;
            t.left += S(10);
            Text(d->hDC, s, t, g_font, sel ? OnColor(T().accent) : T().text, DT_LEFT | DT_END_ELLIPSIS);
            return TRUE;
        }
        if (d->CtlType == ODT_BUTTON) { DrawBtn(d); return TRUE; }
        break;
    }
    case WM_CTLCOLORSTATIC: {
        HDC dc = (HDC)w;
        const Ctl* c = FindCtl((HWND)l);
        bool edit = c && c->kind == CK_EDIT;
        bool onBg = edit || (c && c->pg < 0);
        SetTextColor(dc, (HWND)l == g_status ? Ink(T().accent) : c && c->role == R_LABEL ? T().sub : T().text);
        SetBkColor(dc, onBg ? T().bg : T().card);
        return (LRESULT)(onBg ? g_brBg : g_brCard);
    }
    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORLISTBOX:
        SetTextColor((HDC)w, T().text);
        SetBkColor((HDC)w, T().card);
        return (LRESULT)g_brCard;
    case WM_CTLCOLORBTN:
        return (LRESULT)g_brCard;
    case WM_APP_NICS_READY: {
        std::unique_ptr<NicsResult> res((NicsResult*)l);
        bool firstLoad = !g_colsSized;
        ApplyNics(std::move(res->nics), res->force, res->resetCols);
        if (res->showStatus) SetStatus(L"已重新整理");
        else if (firstLoad && !g_opBusy) SetStatus(L"就緒");
        g_pollBusy = false;
        if (g_pollPending) {
            bool f = g_pollPendingForce, st = g_pollPendingStatus, rc = g_pollPendingCols;
            g_pollPending = g_pollPendingForce = g_pollPendingStatus = g_pollPendingCols = false;
            RefreshNicsAsync(f, st, rc);
        }
        return 0;
    }
    case WM_APP_OP_DONE: {
        std::unique_ptr<OpResult> res((OpResult*)l);
        SetNicOpBusy(false);
        if (!res->nics.empty()) ApplyNics(std::move(res->nics), true, false);
        SetStatus(res->msg);
        return 0;
    }
    case WM_APP_SCHED_NEXT: {
        std::unique_ptr<SchedNextResult> res((SchedNextResult*)l);
        if (res->seq != g_schedSeq) return 0;
        HWND sl = H(ID_S_LIST);
        for (int i = 0; i < (int)g_sch.size(); i++) {
            auto it = res->nextRuns.find(g_sch[i].id);
            if (it != res->nextRuns.end()) ListView_SetItemText(sl, i, 6, (LPWSTR)it->second.c_str());
        }
        InvalidateRect(sl, nullptr, FALSE);
        return 0;
    }
    case WM_APP_SCHED_OP_DONE: {
        std::unique_ptr<SchedOpResult> res((SchedOpResult*)l);
        SetSchedOpBusy(false);
        RefreshSchedList();
        if (res->selectIdx >= 0 && res->selectIdx < (int)g_sch.size()) {
            ListView_SetItemState(H(ID_S_LIST), res->selectIdx, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
        }
        if (res->kind == SOP_DEL) {
            SetStatus(L"已刪除排程");
        } else if (res->kind == SOP_ADD) {
            SetStatus(res->ok ? (res->en ? L"排程已建立並啟用" : L"排程已建立（未啟用）") : L"寫入工作排程器失敗");
            wstring boxMsg = res->ok
                ? (res->en ? L"排程已建立並啟用。\r\n下次執行：" + res->nextRun : wstring(L"排程已建立（未啟用）。"))
                : wstring(L"已儲存設定，但寫入 Windows 工作排程器失敗（請確認以系統管理員身分執行）。");
            MessageBoxW(h, boxMsg.c_str(), L"排程", res->ok ? MB_ICONINFORMATION : MB_ICONWARNING);
        } else {
            SetStatus(res->ok ? (res->en ? L"排程已更新" : L"排程已更新（未啟用）") : L"寫入工作排程器失敗");
            wstring boxMsg = res->ok
                ? (res->en ? L"排程已更新。\r\n下次執行：" + res->nextRun : wstring(L"排程已更新（未啟用）。"))
                : wstring(L"已儲存設定，但寫入 Windows 工作排程器失敗。");
            MessageBoxW(h, boxMsg.c_str(), L"排程", res->ok ? MB_ICONINFORMATION : MB_ICONWARNING);
        }
        return 0;
    }
    case WM_APP_PROF_SYNC: {
        std::unique_ptr<ProfSyncResult> res((ProfSyncResult*)l);
        SetStatus(res->failCount > 0 ? res->baseMsg + L"（部分工作排程器描述同步失敗）" : res->baseMsg);
        RefreshSchedList();
        return 0;
    }
    case WM_NOTIFY: {
        NMHDR* nh = (NMHDR*)l;
        if (nh->idFrom >= 991 && nh->idFrom <= 993) {   // 版權頁連結
            if (nh->code == NM_CLICK || nh->code == NM_RETURN) {
                ShellExecuteW(h, L"open", ((NMLINK*)l)->item.szUrl, nullptr, nullptr, SW_SHOWNORMAL);
                return 0;
            }
            if (nh->code == NM_CUSTOMDRAW) {
                auto* cd = (NMCUSTOMDRAW*)l;
                if (cd->dwDrawStage == CDDS_PREPAINT) return CDRF_NOTIFYITEMDRAW;
                if (cd->dwDrawStage == CDDS_ITEMPREPAINT) {
                    if (GetTextColor(cd->hdc) != T().text) SetTextColor(cd->hdc, T().accent);
                    return CDRF_NEWFONT;
                }
                return CDRF_DODEFAULT;
            }
        }
        if (nh->code == NM_CUSTOMDRAW && (nh->idFrom == ID_LIST || nh->idFrom == ID_DETAIL || nh->idFrom == ID_S_LIST || nh->idFrom == ID_HELP))
            return ListDraw(nh);
        if (nh->idFrom == ID_TAB && nh->code == TCN_SELCHANGE) ShowPage(TabCtrl_GetCurSel(g_tab));
        else if (nh->idFrom == ID_LIST && nh->code == LVN_COLUMNCLICK) {
            int c = ((NMLISTVIEW*)l)->iSubItem;
            if (c == g_sortCol) g_sortAsc = !g_sortAsc;
            else { g_sortCol = c; g_sortAsc = true; }
            int sel = SelNic();
            wstring keep = (sel >= 0 && sel < (int)g_nics.size()) ? g_nics[sel].name : L"";
            SortNicsVec(g_nics);
            Repopulate(keep, false);
            HWND hd = ListView_GetHeader(g_list);
            for (int i = 0; i < 8; i++) {
                HDITEMW hi{};
                hi.mask = HDI_FORMAT;
                Header_GetItem(hd, i, &hi);
                hi.fmt &= ~(HDF_SORTUP | HDF_SORTDOWN);
                if (i == g_sortCol) hi.fmt |= g_sortAsc ? HDF_SORTUP : HDF_SORTDOWN;
                Header_SetItem(hd, i, &hi);
            }
        }
        else if (nh->idFrom == ID_S_LIST && nh->code == LVN_ITEMCHANGED && (((NMLISTVIEW*)l)->uChanged & LVIF_STATE) && (((NMLISTVIEW*)l)->uNewState & LVIS_SELECTED))
            LoadSchedUi();
        else if (nh->idFrom == ID_LIST && nh->code == NM_DBLCLK) {
            int i = ((NMITEMACTIVATE*)l)->iItem;
            if (i >= 0 && i < (int)g_nics.size()) {
                Nic n = g_nics[i];
                if (n.status == L"已停用") SendMessageW(h, WM_COMMAND, ID_BTN_ENABLE, 0);
                else if (n.type == L"無線" && !n.guid.empty()) {
                    if (!ShowWifiDialog(h, n, []() { RefreshNicsAsync(true, false, false); }))
                        SetStatus(L"無法開啟 WLAN 服務");
                }
                else SendMessageW(h, WM_COMMAND, ID_BTN_DISABLE, 0);
            }
        }
        else if (nh->idFrom == ID_LIST && nh->code == LVN_ITEMCHANGED && (((NMLISTVIEW*)l)->uChanged & LVIF_STATE))
            ShowDetail();
        return 0;
    }
    case WM_COMMAND: {
        int id = LOWORD(w), ev = HIWORD(w);
        switch (id) {
        case ID_THEME:
            if (ev == CBN_SELCHANGE) {
                int i = (int)SendMessageW(H(ID_THEME), CB_GETCURSEL, 0, 0);
                if (i < 0 || i >= THEME_N || i == g_theme) break;
                g_theme = i;
                ApplyTheme();
                SetStatus(SaveTheme() ? L"已套用佈景主題：" + wstring(T().name) : wstring(L"佈景主題已套用，但設定檔無法寫入"));
            }
            break;
        case ID_BTN_REFRESH:
            SetStatus(L"正在重新整理…");
            RefreshNicsAsync(true, true, true);
            break;
        case ID_BTN_APPLY:
        case ID_BTN_ENABLE:
        case ID_BTN_DISABLE: {
            if (g_opBusy) break;
            int s = SelNic();
            if (s < 0 || s >= (int)g_nics.size()) { SetStatus(L"請先選取網卡"); break; }
            const wstring nm = g_nics[s].name;
            Prof p = CurProf((int)SendMessageW(H(ID_APPLYSEL), CB_GETCURSEL, 0, 0));
            RunNicOpAsync(id, nm, p);
            break;
        }
        case ID_P_SEL: if (ev == CBN_SELCHANGE) LoadProfUi(); break;
        case ID_P_DHCP:
            if (ev == BN_CLICKED) {
                bool d = SendMessageW(H(ID_P_DHCP), BM_GETCHECK, 0, 0) == BST_CHECKED;
                for (int i = ID_P_IP; i <= ID_P_DNS2; i++) EnableWindow(H(i), !d);
            }
            break;
        case ID_P_ADD: {
            if ((int)g_prof.size() >= MAX_PROF) { SetStatus(L"方案數已達上限 20 組"); break; }
            g_prof.push_back(NewProf((int)g_prof.size() + 1));
            SaveAll();
            RefreshProfCombos();
            SendMessageW(H(ID_P_SEL), CB_SETCURSEL, g_prof.size() - 1, 0);
            LoadProfUi();
            SetStatus(L"已新增方案（目前 " + std::to_wstring(g_prof.size()) + L" 組）");
            break;
        }
        case ID_P_DEL: {
            int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0);
            if (g_prof.size() <= 1) { SetStatus(L"至少保留一組方案"); break; }
            if (i < 0 || MessageBoxW(h, (L"刪除「" + g_prof[i].name + L"」？").c_str(), L"刪除方案", MB_YESNO | MB_ICONQUESTION) != IDYES) break;
            g_prof.erase(g_prof.begin() + i);
            int reassigned = 0;
            for (auto& e : g_sch) {
                if (e.action == 0 && e.prof == i) { e.prof = 0; reassigned++; }
                else if (e.prof > i) e.prof--;
            }
            SaveAll();
            RefreshProfCombos();
            LoadProfUi();
            RefreshSchedList();
            wstring msg = L"已刪除方案";
            if (reassigned > 0) msg += L"（" + std::to_wstring(reassigned) + L" 筆排程已改指「" + g_prof[0].name + L"」）";
            SyncProfTasksAsync(-1, msg);
            break;
        }
        case ID_P_SAVE: {
            int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0);
            if (i < 0) break;
            Prof& p = CurProf(i);
            Prof q = p;
            wstring oldName = p.name;
            q.name = Txt(ID_P_NAME);
            q.dhcp = SendMessageW(H(ID_P_DHCP), BM_GETCHECK, 0, 0) == BST_CHECKED;
            q.ip = Txt(ID_P_IP);
            q.mask = Txt(ID_P_MASK);
            q.gw = Txt(ID_P_GW);
            q.dns1 = Txt(ID_P_DNS1);
            q.dns2 = Txt(ID_P_DNS2);
            if (q.name.empty()) q.name = p.name;
            if (!ProfOk(q)) { SetStatus(L"IP 格式錯誤，未儲存"); break; }
            p = q;
            SaveAll();
            RefreshProfCombos();
            if (p.name != oldName) {
                RefreshSchedList();
                SyncProfTasksAsync(i, L"方案已儲存");
            } else {
                SetStatus(L"方案已儲存");
            }
            break;
        }
        case ID_S_MODE: if (ev == CBN_SELCHANGE) EnableWindow(H(ID_S_DAY), SendMessageW(H(ID_S_MODE), CB_GETCURSEL, 0, 0) == 1); break;
        case ID_S_ACT:  if (ev == CBN_SELCHANGE) EnableWindow(H(ID_S_PROF), SendMessageW(H(ID_S_ACT), CB_GETCURSEL, 0, 0) == 0); break;
        case ID_S_ADD: {
            if (g_schedOpBusy) break;
            Sched e;
            if (!ReadSchedUi(e)) break;
            if (DupSched(e, -1)) { MessageBoxW(h, L"已有相同的排程（動作、網卡、週期、時間都相同），未新增。", L"排程", MB_ICONWARNING); break; }
            e.id = g_nextId++;
            g_sch.push_back(e);
            SaveAll();
            RunSchedOpAsync(SOP_ADD, e, e.action == 0 ? CurProf(e.prof).name : L"", (int)g_sch.size() - 1);
            break;
        }
        case ID_S_UPD: {
            if (g_schedOpBusy) break;
            int i = SelSch();
            if (i < 0 || i >= (int)g_sch.size()) { SetStatus(L"請先選取排程"); break; }
            Sched e = g_sch[i];
            if (!ReadSchedUi(e)) break;
            if (DupSched(e, i)) { MessageBoxW(h, L"已有相同的排程（動作、網卡、週期、時間都相同），未修改。", L"排程", MB_ICONWARNING); break; }
            g_sch[i] = e;
            SaveAll();
            RunSchedOpAsync(SOP_UPD, e, e.action == 0 ? CurProf(e.prof).name : L"", i);
            break;
        }
        case ID_S_DEL: {
            if (g_schedOpBusy) break;
            int i = SelSch();
            if (i < 0 || i >= (int)g_sch.size()) { SetStatus(L"請先選取排程"); break; }
            Sched e = g_sch[i];
            g_sch.erase(g_sch.begin() + i);
            SaveAll();
            RunSchedOpAsync(SOP_DEL, e, L"", -1);
            break;
        }
        case ID_O_AUTO: if (ev == BN_CLICKED) AutoSet(SendMessageW(H(ID_O_AUTO), BM_GETCHECK, 0, 0) == BST_CHECKED); break;
        case ID_TRAY_SHOW: FromTray(); break;
        case ID_TRAY_EXIT: DestroyWindow(h); break;
        }
        return 0;
    }
    case WM_TIMER:
        if (w == ID_TM_POLL) RefreshNicsAsync(false, false, false);
        if (w == ID_TM_TRAF) TrafSample();
        if (w == ID_TM_BLINK) { g_ph = !g_ph; TrayIconUpdate(); }
        return 0;
    case WM_BRINGOUT: BringOut(); return 0;
    case WM_TRAY:
        if (l == WM_LBUTTONDBLCLK) FromTray();
        else if (l == WM_RBUTTONUP) {
            HMENU mn = CreatePopupMenu();
            AppendMenuW(mn, MF_STRING, ID_TRAY_SHOW, L"顯示");
            AppendMenuW(mn, MF_STRING, ID_TRAY_EXIT, L"結束");
            POINT p;
            GetCursorPos(&p);
            SetForegroundWindow(h);
            TrackPopupMenu(mn, TPM_RIGHTBUTTON, p.x, p.y, 0, h, nullptr);
            DestroyMenu(mn);
        }
        return 0;
    case WM_SIZE: if (w == SIZE_MINIMIZED) ToTray(); return 0;
    case WM_CLOSE:
        if (AnySched()) { ToTray(); return 0; }
        break;
    case WM_DESTROY:
        if (g_closing) g_closing->store(true);
        Shell_NotifyIconW(NIM_DELETE, &g_nid);
        if (g_dynIcon) { DestroyIcon(g_dynIcon); g_dynIcon = nullptr; }
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

void UiInit() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    g_dpi = GetDpiForSystem();
    INITCOMMONCONTROLSEX ic{ sizeof ic, ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES | ICC_LINK_CLASS };
    InitCommonControlsEx(&ic);
    Gdiplus::GdiplusStartupInput in;
    Gdiplus::GdiplusStartup(&g_gdipToken, &in, nullptr);
}

HWND CreateMain(HINSTANCE hi) {
    WNDCLASSW wc{};
    wc.lpfnWndProc = Proc;
    wc.hInstance = hi;
    wc.lpszClassName = L"NicSwitch";
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hIcon = LoadIconW(hi, MAKEINTRESOURCEW(1));
    RegisterClassW(&wc);
    const DWORD st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    RECT r{ 0, 0, S(800), S(620) };
    AdjustWindowRectExForDpi(&r, st, FALSE, 0, g_dpi);
    HWND w = CreateWindowW(L"NicSwitch", (L"網卡切換工具 " + wstring(APP_VER)).c_str(), st,
        CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, nullptr, nullptr, hi, nullptr);
    if (w) {
        RECT n{ 0, 0, S(800), S(620) };
        AdjustWindowRectExForDpi(&n, st, FALSE, 0, g_dpi);
        SetWindowPos(w, nullptr, 0, 0, n.right - n.left, n.bottom - n.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    return w;
}

}   // namespace

int WINAPI wWinMain(HINSTANCE hi, HINSTANCE, PWSTR cmd, int) {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    wchar_t p[MAX_PATH];
    GetModuleFileNameW(nullptr, p, MAX_PATH);
    g_cfg = p;
    g_cfg = g_cfg.substr(0, g_cfg.find_last_of(L'\\')) + L"\\nic-switch_x64.xml";
    LoadCfg();

    {
        int ac = 0;
        wchar_t** av = CommandLineToArgvW(GetCommandLineW(), &ac);
        vector<wstring> args;
        for (int i = 1; av && i < ac; i++) args.push_back(av[i]);
        if (av) LocalFree(av);
        int rc = RunCli(args);
        if (rc >= 0) {
            CliFinish();
            CoUninitialize();
            return rc;
        }
    }

    // GUI 只允許一個執行個體（CLI 與排程執行不受限）
    HANDLE hMutex = CreateMutexW(nullptr, FALSE, L"Global\\NicSwitch_x64_Gui");
    if (GetLastError() == ERROR_ALREADY_EXISTS || GetLastError() == ERROR_ACCESS_DENIED) {
        if (!wcsstr(cmd, L"--tray")) {
            if (HWND o = FindWindowW(L"NicSwitch", nullptr)) {
                DWORD pid = 0;
                GetWindowThreadProcessId(o, &pid);
                AllowSetForegroundWindow(pid);
                SendMessageTimeoutW(o, WM_BRINGOUT, 0, 0, SMTO_ABORTIFHUNG, 2000, nullptr);
            }
            MessageBoxW(nullptr, L"網卡切換工具已在執行中，不可重複開啟。\r\n（若看不到視窗，請點系統匣圖示）", L"網卡切換工具", MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST);
        }
        if (hMutex) CloseHandle(hMutex);
        CoUninitialize();
        return 0;
    }

    UiInit();
    CheckEnv();
    HWND w = CreateMain(hi);
    if (!w) {
        FreeThemeResources();
        if (g_gdipToken) Gdiplus::GdiplusShutdown(g_gdipToken);
        if (hMutex) CloseHandle(hMutex);
        CoUninitialize();
        return 1;
    }
    if (!wcsstr(cmd, L"--tray")) ShowWindow(w, SW_SHOW);

    MSG m;
    while (GetMessageW(&m, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(w, &m)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }

    FreeThemeResources();
    if (g_gdipToken) Gdiplus::GdiplusShutdown(g_gdipToken);
    if (hMutex) CloseHandle(hMutex);
    CoUninitialize();
    return 0;
}
