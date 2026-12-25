#include "wifi_dlg.h"
#include "net.h"
#include "theme.h"
#include <thread>

namespace {

enum {
    WD_LIST = 2001, WD_PWD, WD_SHOW, WD_CONNECT, WD_DISC, WD_SCAN, WD_CLOSE, WD_STATUS, WD_CUR,
    WD_TM = 77
};
constexpr UINT WM_APP_WIFI_DONE = WM_APP + 20;

struct WifiOpResult {
    bool ok = false;
    bool clearPwd = false;
    wstring msg;
};

struct WifiDlg {
    HWND hw = nullptr, list = nullptr;
    wstring nic, guid;
    GUID g{};
    HANDLE h = nullptr;
    vector<WNet> nets;
    bool done = false;
    bool busy = false;
    std::shared_ptr<std::atomic<bool>> cancel;
    std::function<void()> onChanged;
};

WifiDlg* g_wd = nullptr;

HWND WD(int id) { return GetDlgItem(g_wd->hw, id); }

void WdStatus(const wstring& t) {
    SetWindowTextW(WD(WD_STATUS), t.c_str());
    UpdateWindow(WD(WD_STATUS));
}

void WdSetBusy(bool busy) {
    g_wd->busy = busy;
    EnableWindow(WD(WD_CONNECT), !busy);
    EnableWindow(WD(WD_DISC), !busy);
    EnableWindow(WD(WD_SCAN), !busy);
    EnableWindow(WD(WD_PWD), !busy);
    EnableWindow(WD(WD_SHOW), !busy);
}

void WdFill(const wstring& keep) {
    ListView_DeleteAllItems(g_wd->list);
    wstring cur = L"目前未連線";
    for (int i = 0; i < (int)g_wd->nets.size(); i++) {
        WNet& w = g_wd->nets[i];
        LVITEMW it{};
        it.mask = LVIF_TEXT;
        it.iItem = i;
        it.pszText = (LPWSTR)w.ssid.c_str();
        ListView_InsertItem(g_wd->list, &it);
        wstring sg = SigTextOf(w.pct), sc = SecTextOf(w), st = w.connected ? L"已連線" : w.saved ? L"已儲存" : L"未儲存";
        ListView_SetItemText(g_wd->list, i, 1, (LPWSTR)sg.c_str());
        ListView_SetItemText(g_wd->list, i, 2, (LPWSTR)sc.c_str());
        ListView_SetItemText(g_wd->list, i, 3, (LPWSTR)st.c_str());
        if (w.connected) cur = L"目前連線：" + w.ssid + L"（" + sg + L"）";
        if (w.ssid == keep) ListView_SetItemState(g_wd->list, i, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    }
    SetWindowTextW(WD(WD_CUR), cur.c_str());
}

void WdRefresh() {
    int sel = ListView_GetNextItem(g_wd->list, -1, LVNI_SELECTED);
    wstring keep = (sel >= 0 && sel < (int)g_wd->nets.size()) ? g_wd->nets[sel].ssid : L"";
    g_wd->nets = WlanNetworks(g_wd->h, g_wd->g);
    WdFill(keep);
}

void WdConnect() {
    if (g_wd->busy) return;
    int i = ListView_GetNextItem(g_wd->list, -1, LVNI_SELECTED);
    if (i < 0 || i >= (int)g_wd->nets.size()) { WdStatus(L"請先選取一個網路"); return; }
    WNet n = g_wd->nets[i];
    if (n.connected) { WdStatus(L"已連線到 " + n.ssid); return; }

    wchar_t pw[130];
    GetWindowTextW(WD(WD_PWD), pw, 130);
    wstring pwdCopy = pw;
    SecureZeroMemory(pw, sizeof pw);

    WdSetBusy(true);
    WdStatus(L"連線中…（最多 15 秒）");

    HWND hw = g_wd->hw;
    wstring guid = g_wd->guid;
    auto cancel = g_wd->cancel;

    std::thread([hw, guid, n, pwd = std::move(pwdCopy), cancel]() mutable {
        // 結束時清除背景執行緒中的密碼複本
        struct Scrub { wstring& s; ~Scrub() { if (!s.empty()) SecureZeroMemory(&s[0], s.size() * sizeof(wchar_t)); } } scrub{ pwd };
        auto* res = new WifiOpResult();
        HANDLE wh = nullptr;
        GUID wg{};
        if (!WlanOpenFor(guid, wh, wg)) {
            res->msg = L"無法開啟 WLAN 服務";
        } else {
            res->ok = WlanConnectNet(wh, wg, n, pwd, res->msg, cancel.get());
            res->clearPwd = res->ok;
            WlanCloseHandle(wh, nullptr);
        }
        if (cancel->load() || !PostMessageW(hw, WM_APP_WIFI_DONE, 0, (LPARAM)res)) {
            delete res;
        }
    }).detach();
}

void WdDisconnect() {
    if (g_wd->busy) return;
    WdSetBusy(true);
    WdStatus(L"中斷連線中…");

    HWND hw = g_wd->hw;
    wstring guid = g_wd->guid;
    auto cancel = g_wd->cancel;

    std::thread([hw, guid, cancel]() {
        auto* res = new WifiOpResult();
        HANDLE wh = nullptr;
        GUID wg{};
        if (!WlanOpenFor(guid, wh, wg)) {
            res->msg = L"無法開啟 WLAN 服務";
        } else {
            WlanDisconnect(wh, &wg, nullptr);
            for (int i = 0; i < 8 && !cancel->load(); i++) Sleep(100);
            WlanCloseHandle(wh, nullptr);
            res->ok = true;
            res->msg = L"已要求中斷連線";
        }
        if (cancel->load() || !PostMessageW(hw, WM_APP_WIFI_DONE, 0, (LPARAM)res)) {
            delete res;
        }
    }).detach();
}

const RECT WD_LISTR{ 24, 52, 636, 282 };
const RECT WD_PWDR{ 196, 294, 426, 326 };

void WdPaint(HDC dc, const RECT& rc) {
    Fill(dc, rc, T().bg);
    Round(dc, SR(RECT{ 12, 12, 648, 392 }), S(10), T().card, T().border);
    Round(dc, SR(WD_LISTR), S(8), T().card, T().border);
    EditFrame(dc, SR(WD_PWDR), WD(WD_PWD));
}

LRESULT CALLBACK WifiProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_CREATE: {
        g_wd->hw = h;
        auto mk = [&](const wchar_t* cls, const wchar_t* t, DWORD st, int x, int y, int cw, int ch, int id, HFONT f = g_font) {
            HWND k = CreateWindowExW(0, cls, t, WS_CHILD | WS_VISIBLE | st, S(x), S(y), S(cw), S(ch), h, (HMENU)(INT_PTR)id, nullptr, nullptr);
            SendMessageW(k, WM_SETFONT, (WPARAM)f, TRUE);
            return k;
        };
        auto btn = [&](const wchar_t* t, int x, int id, BtnKind k) {
            g_btnClr[id] = k;
            SetWindowSubclass(mk(L"BUTTON", t, BS_OWNERDRAW | WS_TABSTOP, x, 340, 110, 34, id), CtlProc, 1, 0);
        };
        mk(L"STATIC", L"", SS_LEFT | SS_CENTERIMAGE, 24, 20, 612, 26, WD_CUR, g_bold);
        g_wd->list = mk(WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | WS_TABSTOP,
                        WD_LISTR.left + 4, WD_LISTR.top + 4, WD_LISTR.right - WD_LISTR.left - 8, WD_LISTR.bottom - WD_LISTR.top - 8, WD_LIST);
        StyleList(g_wd->list);
        const wchar_t* cn[] = { L"網路名稱 (SSID)", L"訊號", L"安全性", L"狀態" };
        int cw[] = { 250, 110, 130, 100 };
        for (int i = 0; i < 4; i++) {
            LVCOLUMNW c{};
            c.mask = LVCF_TEXT | LVCF_WIDTH;
            c.pszText = (LPWSTR)cn[i];
            c.cx = S(cw[i]);
            ListView_InsertColumn(g_wd->list, i, &c);
        }
        mk(L"STATIC", L"密碼（新網路才需要）：", SS_LEFT | SS_CENTERIMAGE, 24, 298, 170, 24, 0);
        HWND pw = mk(L"EDIT", L"", ES_AUTOHSCROLL | ES_PASSWORD | WS_TABSTOP, WD_PWDR.left + 10, WD_PWDR.top + 7, WD_PWDR.right - WD_PWDR.left - 20, 19, WD_PWD);
        SetWindowSubclass(pw, CtlProc, 4, 0);
        SetWindowSubclass(mk(L"BUTTON", L"顯示密碼", BS_AUTOCHECKBOX | WS_TABSTOP, 440, 297, 150, 26, WD_SHOW), CtlProc, 2, 0);
        btn(L"連線", 24, WD_CONNECT, BK_OK);
        btn(L"中斷連線", 144, WD_DISC, BK_DEL);
        btn(L"重新掃描", 264, WD_SCAN, BK_PRIMARY);
        btn(L"關閉", 526, WD_CLOSE, BK_SLATE);
        mk(L"STATIC", L"雙擊網路或按「連線」。", SS_LEFT | SS_CENTERIMAGE, 16, 400, 628, 24, WD_STATUS);
        return 0;
    }
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC pdc = BeginPaint(h, &ps);
        RECT rc;
        GetClientRect(h, &rc);
        Buffered(pdc, rc, [&](HDC dc) { WdPaint(dc, rc); });
        EndPaint(h, &ps);
        return 0;
    }
    case WM_LBUTTONDOWN: {
        RECT r = SR(WD_PWDR);
        POINT p{ (short)LOWORD(l), (short)HIWORD(l) };
        if (PtInRect(&r, p) && IsWindowEnabled(WD(WD_PWD))) SetFocus(WD(WD_PWD));
        return 0;
    }
    case WM_DRAWITEM: {
        auto d = (DRAWITEMSTRUCT*)l;
        if (d->CtlType == ODT_BUTTON) { DrawBtn(d); return TRUE; }
        break;
    }
    case WM_CTLCOLORSTATIC: {
        HDC dc = (HDC)w;
        int id = GetDlgCtrlID((HWND)l);
        bool status = id == WD_STATUS;
        SetTextColor(dc, status ? Ink(T().accent) : id == WD_CUR ? T().text : T().sub);
        SetBkColor(dc, status ? T().bg : T().card);
        return (LRESULT)(status ? g_brBg : g_brCard);
    }
    case WM_CTLCOLOREDIT:
        SetTextColor((HDC)w, T().text);
        SetBkColor((HDC)w, T().card);
        return (LRESULT)g_brCard;
    case WM_CTLCOLORBTN:
        return (LRESULT)g_brCard;
    case WM_APP_WIFI_DONE: {
        std::unique_ptr<WifiOpResult> res((WifiOpResult*)l);
        if (!g_wd) return 0;
        WdSetBusy(false);
        if (res->clearPwd) SetWindowTextW(WD(WD_PWD), L"");
        WdRefresh();
        WdStatus(res->msg);
        if (g_wd->onChanged) g_wd->onChanged();
        return 0;
    }
    case WM_NOTIFY: {
        NMHDR* nh = (NMHDR*)l;
        if (nh->idFrom == WD_LIST && nh->code == NM_DBLCLK) { WdConnect(); return 0; }
        if (nh->idFrom == WD_LIST && nh->code == NM_CUSTOMDRAW)
            return DrawList((NMLVCUSTOMDRAW*)l, [](int row, int col, const wchar_t*, RECT, HDC, COLORREF, Cell& k) {
                if (!g_wd || row >= (int)g_wd->nets.size()) return false;
                const WNet& n = g_wd->nets[row];
                if (col == 1) { int lv = SigLevelOf(n.pct); k.fg = Ink(lv == 1 ? COk() : lv == 2 ? CWarn() : CDel()); k.mono = true; }
                if (col == 3) k.fg = Ink(n.connected ? COk() : n.saved ? CBlue() : CWarn());
                return false;
            });
        return 0;
    }
    case WM_COMMAND:
        switch (LOWORD(w)) {
        case WD_CONNECT: WdConnect(); break;
        case WD_DISC: WdDisconnect(); break;
        case WD_SCAN:
            if (!g_wd->busy) {
                WlanRescan(g_wd->h, g_wd->g);
                WdStatus(L"掃描中…（約 3 秒）");
                SetTimer(h, WD_TM, 3000, nullptr);
            }
            break;
        case WD_SHOW:
            SendMessageW(WD(WD_PWD), EM_SETPASSWORDCHAR, SendMessageW(WD(WD_SHOW), BM_GETCHECK, 0, 0) == BST_CHECKED ? 0 : L'\u25CF', 0);
            InvalidateRect(WD(WD_PWD), nullptr, TRUE);
            break;
        case WD_CLOSE:
            if (g_wd->cancel) g_wd->cancel->store(true);
            g_wd->done = true;
            break;
        }
        return 0;
    case WM_TIMER:
        if (w == WD_TM) {
            KillTimer(h, WD_TM);
            WdRefresh();
            if (!g_wd->busy) WdStatus(L"掃描完成");
        }
        return 0;
    case WM_CLOSE:
        if (g_wd && g_wd->cancel) g_wd->cancel->store(true);
        if (g_wd) g_wd->done = true;
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

HWND WifiCreate(HWND parent, const wstring& nic) {
    static bool reg = false;
    if (!reg) {
        reg = true;
        WNDCLASSW wc{};
        wc.lpfnWndProc = WifiProc;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"NicSwitchWifi";
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hIcon = LoadIconW(wc.hInstance, MAKEINTRESOURCEW(1));
        RegisterClassW(&wc);
    }
    RECT r{ 0, 0, S(660), S(432) };
    DWORD st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    AdjustWindowRectExForDpi(&r, st, FALSE, 0, g_dpi);
    RECT pr;
    GetWindowRect(parent, &pr);
    HWND hw = CreateWindowW(L"NicSwitchWifi", (L"連接無線網路 - " + nic).c_str(), st,
        pr.left + S(40), pr.top + S(40), r.right - r.left, r.bottom - r.top, parent, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (hw) ThemeTitle(hw);
    return hw;
}

}   // namespace

bool ShowWifiDialog(HWND parent, const Nic& n, std::function<void()> onChanged) {
    WifiDlg d;
    d.nic = n.name;
    d.guid = n.guid;
    d.cancel = std::make_shared<std::atomic<bool>>(false);
    d.onChanged = std::move(onChanged);
    g_wd = &d;

    if (!WlanOpenFor(n.guid, d.h, d.g)) {
        g_wd = nullptr;
        return false;
    }
    HWND hw = WifiCreate(parent, n.name);
    if (!hw) {
        WlanCloseHandle(d.h, nullptr);
        g_wd = nullptr;
        return false;
    }

    EnableWindow(parent, FALSE);
    ShowWindow(hw, SW_SHOW);
    WlanRescan(d.h, d.g);
    WdRefresh();
    WdStatus(L"掃描中…（約 3 秒）");
    SetTimer(hw, WD_TM, 3000, nullptr);

    MSG m;
    while (!d.done) {
        BOOL gm = GetMessageW(&m, nullptr, 0, 0);
        if (gm == 0) {
            // 避免吞掉 WM_QUIT（例如對話框開啟期間從系統匣點「結束」）
            PostQuitMessage((int)m.wParam);
            break;
        }
        if (gm < 0) break;
        if (!IsDialogMessageW(hw, &m)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }

    d.cancel->store(true);
    if (IsWindow(parent)) EnableWindow(parent, TRUE);
    if (IsWindow(hw)) DestroyWindow(hw);
    WlanCloseHandle(d.h, nullptr);
    g_wd = nullptr;
    if (IsWindow(parent)) SetForegroundWindow(parent);
    return true;
}
