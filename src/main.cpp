#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>
#include <windows.h>
#include <commctrl.h>
#include <shellapi.h>
#include <objbase.h>
#include <wbemidl.h>
#include <wlanapi.h>
#import <msxml6.dll> rename_namespace("X")
#include <string>
#include <vector>
#include <map>
#include <algorithm>
#include <cmath>
using std::min; using std::max;   // gdiplus.h 需要（NOMINMAX）
#include <shlwapi.h>
#include <gdiplus.h>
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
#pragma comment(linker, "\"/manifestdependency:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\"")
#ifndef APP_VER
#define APP_VER L"dev"
#endif
using std::wstring; using std::vector;

enum { ID_TAB = 100, ID_LIST, ID_DETAIL, ID_HELP, ID_APPLYSEL, ID_BTN_APPLY, ID_BTN_ENABLE, ID_BTN_DISABLE, ID_BTN_REFRESH,
       ID_P_SEL, ID_P_NAME, ID_P_DHCP, ID_P_IP, ID_P_MASK, ID_P_GW, ID_P_DNS1, ID_P_DNS2, ID_P_SAVE, ID_P_ADD, ID_P_DEL,
       ID_S_LIST, ID_S_ACT, ID_S_EN, ID_S_NIC, ID_S_PROF, ID_S_MODE, ID_S_DAY, ID_S_HH, ID_S_MM, ID_S_ADD, ID_S_UPD, ID_S_DEL,
       ID_O_AUTO, ID_STATUS, ID_TM_POLL = 900, ID_TM_SCHED, ID_TM_TRAF, ID_TM_BLINK, ID_TRAY_SHOW = 950, ID_TRAY_EXIT };
const UINT WM_TRAY = WM_APP + 1;

struct Prof { wstring name, ip, mask, gw, dns1, dns2; bool dhcp = true; };
struct Sched { int id = 0; bool en = true; int action = 0; wstring nic; int prof = 0, mode = 0, day = 1, hh = 8, mm = 0; };   // action: 0 套用方案 1 啟用網卡 2 停用網卡
struct Nic { wstring name, desc, type, ip, status, detail, signal, guid; int sigLevel = 0, sigPct = -1; };
struct Wlan { int pct; wstring ssid; };
struct Info { wstring ip, detail; };
static int g_sortCol = -1; static bool g_sortAsc = true;

static vector<Prof> g_prof;
static const int MAX_PROF = 20;
static Prof NewProf(int n) { Prof p; p.name = L"方案" + std::to_wstring(n); p.mask = L"255.255.255.0"; return p; }
static Prof& CurProf(int i) { return g_prof[std::max(0, std::min(i, (int)g_prof.size() - 1))]; }
static vector<Sched> g_sch; static int g_nextId = 1;
static bool AnySched() { for (auto& x : g_sch) if (x.en) return true; return false; }
static vector<Nic> g_nics;
static wstring g_sig, g_cfg;
static HWND g_wnd, g_tab, g_list, g_status;
static HFONT g_font, g_fontBig;
static vector<std::pair<HWND, int>> g_ctl;
static vector<HWND> g_cpText;   // 版權頁的內容控制項（黑色字）
static std::map<int, COLORREF> g_btnClr;
static const COLORREF g_tabClr[6] = { RGB(0,120,215), RGB(16,137,62), RGB(202,80,16), RGB(136,23,152), RGB(0,130,153), RGB(160,110,0) };
static NOTIFYICONDATAW g_nid;

// ---------- helpers ----------
static HWND H(int id) { return GetDlgItem(g_wnd, id); }
static wstring Txt(int id) { wchar_t b[256]; GetWindowTextW(H(id), b, 256); return b; }
static void SetStatus(const wstring& s) { SetWindowTextW(g_status, s.c_str()); }
static bool ValidIp(const wstring& s) { in_addr a; return InetPtonW(AF_INET, s.c_str(), &a) == 1; }

static int RunCmd(const wstring& args) {
    wchar_t sys[MAX_PATH]; GetSystemDirectoryW(sys, MAX_PATH);
    wstring cmd = L"\"" + wstring(sys) + L"\\netsh.exe\" " + args;
    STARTUPINFOW si{ sizeof si }; PROCESS_INFORMATION pi{};
    if (!CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) return -1;
    WaitForSingleObject(pi.hProcess, 60000);
    DWORD ec = 1; GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    return (int)ec;
}

// ---------- config (XML) ----------
static wstring Esc(const wstring& v) { wstring o; for (wchar_t c : v) { if (c=='&') o+=L"&amp;"; else if (c=='<') o+=L"&lt;"; else if (c=='>') o+=L"&gt;"; else if (c=='"') o+=L"&quot;"; else o+=c; } return o; }
static wstring Attr(X::IXMLDOMNodePtr n, const wchar_t* a, const wchar_t* def = L"") {
    if (!n) return def; X::IXMLDOMElementPtr e = n; _variant_t v = e->getAttribute(a);
    return v.vt == VT_BSTR ? wstring((BSTR)v.bstrVal) : wstring(def); }
static int AttrI(X::IXMLDOMNodePtr n, const wchar_t* a, int d) { wstring s = Attr(n, a, L""); return s.empty() ? d : _wtoi(s.c_str()); }
static void LoadCfg() {
    for (int i = 1; i <= 5; i++) g_prof.push_back(NewProf(i));   // 預設五組
    X::IXMLDOMDocument2Ptr d; if (FAILED(d.CreateInstance(__uuidof(X::DOMDocument60)))) return;
    d->async = VARIANT_FALSE; if (d->load(_variant_t(g_cfg.c_str())) != VARIANT_TRUE) return;
    X::IXMLDOMNodeListPtr pl = d->selectNodes(L"/Config/Profiles/Profile");
    if (pl && pl->length > 0) {
        g_prof.clear();
        for (long i = 0; i < pl->length && i < MAX_PROF; i++) {
            X::IXMLDOMNodePtr n = pl->item[i]; Prof p = NewProf(i + 1);
            p.name = Attr(n, L"name", p.name.c_str()); p.dhcp = AttrI(n, L"dhcp", 1) != 0;
            p.ip = Attr(n, L"ip"); p.mask = Attr(n, L"mask", L"255.255.255.0"); p.gw = Attr(n, L"gateway"); p.dns1 = Attr(n, L"dns1"); p.dns2 = Attr(n, L"dns2");
            g_prof.push_back(p);
        }
    }
    X::IXMLDOMNodePtr root = d->selectSingleNode(L"/Config/Schedules"); g_nextId = AttrI(root, L"nextId", 1);
    X::IXMLDOMNodeListPtr sl = d->selectNodes(L"/Config/Schedules/Schedule");
    for (long i = 0; sl && i < sl->length; i++) {
        X::IXMLDOMNodePtr n = sl->item[i]; Sched x; x.id = AttrI(n, L"id", 0); if (x.id <= 0) continue;
        x.en = AttrI(n, L"enabled", 1) != 0; x.action = AttrI(n, L"action", 0); x.nic = Attr(n, L"nic"); x.prof = AttrI(n, L"profile", 0);
        x.mode = AttrI(n, L"mode", 0); x.day = AttrI(n, L"day", 1); x.hh = AttrI(n, L"hour", 8); x.mm = AttrI(n, L"minute", 0);
        if (x.prof < 0 || x.prof >= (int)g_prof.size()) x.prof = 0;
        g_sch.push_back(x); if (x.id >= g_nextId) g_nextId = x.id + 1;
    }
}
static void SaveAll() {
    wstring x = L"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Config>\r\n  <Profiles>\r\n";
    for (int i = 0; i < (int)g_prof.size(); i++) { Prof& p = g_prof[i];
        x += L"    <Profile id=\"" + std::to_wstring(i + 1) + L"\" name=\"" + Esc(p.name) + L"\" dhcp=\"" + (p.dhcp ? L"1" : L"0") + L"\" ip=\"" + Esc(p.ip) +
             L"\" mask=\"" + Esc(p.mask) + L"\" gateway=\"" + Esc(p.gw) + L"\" dns1=\"" + Esc(p.dns1) + L"\" dns2=\"" + Esc(p.dns2) + L"\"/>\r\n"; }
    x += L"  </Profiles>\r\n  <Schedules nextId=\"" + std::to_wstring(g_nextId) + L"\">\r\n";
    for (auto& e : g_sch)
        x += L"    <Schedule id=\"" + std::to_wstring(e.id) + L"\" enabled=\"" + (e.en ? L"1" : L"0") + L"\" action=\"" + std::to_wstring(e.action) +
             L"\" nic=\"" + Esc(e.nic) + L"\" profile=\"" + std::to_wstring(e.prof) + L"\" mode=\"" + std::to_wstring(e.mode) + L"\" day=\"" + std::to_wstring(e.day) +
             L"\" hour=\"" + std::to_wstring(e.hh) + L"\" minute=\"" + std::to_wstring(e.mm) + L"\"/>\r\n";
    x += L"  </Schedules>\r\n</Config>\r\n";
    int n = WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), nullptr, 0, nullptr, nullptr); std::string u(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), &u[0], n, nullptr, nullptr);
    HANDLE f = CreateFileW(g_cfg.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f != INVALID_HANDLE_VALUE) { DWORD w; WriteFile(f, u.data(), (DWORD)u.size(), &w, nullptr); CloseHandle(f); }
}

// ---------- adapters ----------
static wstring SaStr(SOCKET_ADDRESS& a) { wchar_t b[64] = L""; if (a.lpSockaddr && a.lpSockaddr->sa_family == AF_INET) InetNtopW(AF_INET, &((sockaddr_in*)a.lpSockaddr)->sin_addr, b, 64); return b; }
static std::map<wstring, Info> IpMap() {
    std::map<wstring, Info> m; ULONG len = 32768; vector<BYTE> buf; ULONG r;
    ULONG fl = GAA_FLAG_INCLUDE_ALL_INTERFACES | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS;
    do { buf.resize(len); r = GetAdaptersAddresses(AF_INET, fl, nullptr, (PIP_ADAPTER_ADDRESSES)buf.data(), &len); } while (r == ERROR_BUFFER_OVERFLOW);
    if (r != NO_ERROR) return m;
    for (auto a = (PIP_ADAPTER_ADDRESSES)buf.data(); a; a = a->Next) {
        Info in; wstring d = L"說明：" + wstring(a->Description) + L"\r\n";
        wchar_t t[64] = L""; for (DWORD i = 0; i < a->PhysicalAddressLength; i++) wsprintfW(t + i * 3, L"%02X%s", a->PhysicalAddress[i], i + 1 < a->PhysicalAddressLength ? L"-" : L"");
        d += L"MAC：" + wstring(t) + L"\r\n";
        bool dh = (a->Flags & IP_ADAPTER_DHCP_ENABLED) != 0;
        d += wstring(L"DHCP：") + (dh ? L"已啟用" : L"未啟用");
        if (dh && a->Dhcpv4Server.lpSockaddr) d += L"（伺服器 " + SaStr(a->Dhcpv4Server) + L"）";
        d += L"\r\n";
        for (auto u = a->FirstUnicastAddress; u; u = u->Next) {
            wstring ip = SaStr(u->Address); if (ip.empty()) continue; in.ip += (in.ip.empty() ? L"" : L", ") + ip;   // 多組 IPv4 全部顯示
            ULONG mk = u->OnLinkPrefixLength ? htonl(0xFFFFFFFFu << (32 - u->OnLinkPrefixLength)) : 0; wchar_t ms[32]; InetNtopW(AF_INET, &mk, ms, 32);
            d += L"IPv4 位址：" + ip + L"\r\n子網路遮罩：" + ms + L"\r\n";
        }
        d += L"預設閘道："; for (auto g = a->FirstGatewayAddress; g; g = g->Next) d += SaStr(g->Address) + L" "; d += L"\r\n";
        d += L"DNS 伺服器："; for (auto s2 = a->FirstDnsServerAddress; s2; s2 = s2->Next) d += SaStr(s2->Address) + L" "; d += L"\r\n";
        d += L"DNS 尾碼：" + wstring(a->DnsSuffix ? a->DnsSuffix : L"") + L"\r\n";
        if (a->TransmitLinkSpeed && a->TransmitLinkSpeed != (ULONG64)-1) d += L"連線速度：" + std::to_wstring(a->TransmitLinkSpeed / 1000000) + L" Mbps\r\n";
        d += L"MTU：" + std::to_wstring(a->Mtu) + L"\r\n介面索引：" + std::to_wstring(a->IfIndex);
        in.detail = d; m[a->FriendlyName] = in;
    }
    return m;
}
// 無線網卡：GUID -> 連線訊號品質 (0-100，未連線為 -1) 與 SSID
static std::map<wstring, Wlan> WlanInfo() {
    std::map<wstring, Wlan> m; HANDLE h; DWORD ver;
    if (WlanOpenHandle(2, nullptr, &ver, &h) != ERROR_SUCCESS) return m;
    PWLAN_INTERFACE_INFO_LIST L = nullptr;
    if (WlanEnumInterfaces(h, nullptr, &L) == ERROR_SUCCESS) {
        for (DWORD i = 0; i < L->dwNumberOfItems; i++) {
            WLAN_INTERFACE_INFO& f = L->InterfaceInfo[i]; wchar_t g[64]; StringFromGUID2(f.InterfaceGuid, g, 64);
            Wlan w{ -1, L"" };
            if (f.isState == wlan_interface_state_connected) {
                PWLAN_CONNECTION_ATTRIBUTES a = nullptr; DWORD sz = 0;
                if (WlanQueryInterface(h, &f.InterfaceGuid, wlan_intf_opcode_current_connection, nullptr, &sz, (PVOID*)&a, nullptr) == ERROR_SUCCESS) {
                    w.pct = (int)a->wlanAssociationAttributes.wlanSignalQuality;
                    auto& ss = a->wlanAssociationAttributes.dot11Ssid; 
                    int n = MultiByteToWideChar(CP_UTF8, 0, (char*)ss.ucSSID, ss.uSSIDLength, nullptr, 0); wstring u(n, 0);
                    MultiByteToWideChar(CP_UTF8, 0, (char*)ss.ucSSID, ss.uSSIDLength, &u[0], n); w.ssid = u;
                    WlanFreeMemory(a);
                }
            }
            m[g] = w;
        }
        WlanFreeMemory(L);
    }
    WlanCloseHandle(h, nullptr); return m;
}
// ---------- Wi-Fi 掃描／連線（WLAN API） ----------
struct WNet { wstring ssid, profile; int pct = 0; bool secured = false, connectable = true, connected = false, saved = false;
              DOT11_AUTH_ALGORITHM auth = DOT11_AUTH_ALGO_80211_OPEN; DOT11_CIPHER_ALGORITHM cipher = DOT11_CIPHER_ALGO_NONE; };
static int SigLevelOf(int pct) { return pct >= 70 ? 1 : pct >= 40 ? 2 : 3; }
static wstring SigTextOf(int pct) { static const wchar_t* t[] = { L"", L"優", L"良", L"劣" }; return wstring(t[SigLevelOf(pct)]) + L" (" + std::to_wstring(pct) + L"%)"; }
static wstring SecTextOf(const WNet& w) {
    if (!w.secured) return L"開放";
    switch (w.auth) { case DOT11_AUTH_ALGO_RSNA_PSK: return L"WPA2-個人"; case DOT11_AUTH_ALGO_WPA3_SAE: return L"WPA3-個人";
        case DOT11_AUTH_ALGO_RSNA: return L"WPA2-企業"; case DOT11_AUTH_ALGO_WPA: return L"WPA-企業"; case DOT11_AUTH_ALGO_WPA_PSK: return L"WPA-個人"; default: return L"加密"; }
}
static wstring Utf8W(const char* b, int n) { int w = MultiByteToWideChar(CP_UTF8, 0, b, n, nullptr, 0); wstring u(w, 0); MultiByteToWideChar(CP_UTF8, 0, b, n, &u[0], w); return u; }
static bool WlanOpenFor(const wstring& guidStr, HANDLE& h, GUID& g) {
    DWORD v; h = nullptr; if (CLSIDFromString(guidStr.c_str(), &g) != S_OK) return false;
    return WlanOpenHandle(2, nullptr, &v, &h) == ERROR_SUCCESS;
}
static void WlanRescan(HANDLE h, const GUID& g) { WlanScan(h, &g, nullptr, nullptr, nullptr); }
static vector<WNet> WlanNetworks(HANDLE h, const GUID& g) {
    vector<WNet> out; PWLAN_AVAILABLE_NETWORK_LIST L = nullptr;
    if (WlanGetAvailableNetworkList(h, &g, 0, nullptr, &L) != ERROR_SUCCESS) return out;
    for (DWORD i = 0; i < L->dwNumberOfItems; i++) {
        WLAN_AVAILABLE_NETWORK& a = L->Network[i]; if (a.dot11Ssid.uSSIDLength == 0) continue;
        WNet w; w.ssid = Utf8W((char*)a.dot11Ssid.ucSSID, (int)a.dot11Ssid.uSSIDLength); w.pct = (int)a.wlanSignalQuality; w.secured = a.bSecurityEnabled != 0;
        w.connectable = a.bNetworkConnectable != 0; w.connected = (a.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0;
        w.saved = (a.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0; w.profile = a.strProfileName; w.auth = a.dot11DefaultAuthAlgorithm; w.cipher = a.dot11DefaultCipherAlgorithm;
        bool dup = false; for (auto& o : out) if (o.ssid == w.ssid) { dup = true; if (w.connected || w.pct > o.pct) { bool sv = o.saved || w.saved; wstring pf = o.profile.empty() ? w.profile : o.profile; o = w; o.saved = sv; o.profile = pf; } }
        if (!dup) out.push_back(w);
    }
    WlanFreeMemory(L);
    std::stable_sort(out.begin(), out.end(), [](const WNet& a, const WNet& b) { return a.connected != b.connected ? a.connected : a.pct > b.pct; });
    return out;
}
static bool WlanCurrent(HANDLE h, const GUID& g, wstring* ssid = nullptr) {
    PWLAN_CONNECTION_ATTRIBUTES a = nullptr; DWORD sz = 0; bool ok = false;
    if (WlanQueryInterface(h, &g, wlan_intf_opcode_current_connection, nullptr, &sz, (PVOID*)&a, nullptr) == ERROR_SUCCESS) {
        ok = a->isState == wlan_interface_state_connected;
        if (ok && ssid) *ssid = Utf8W((char*)a->wlanAssociationAttributes.dot11Ssid.ucSSID, (int)a->wlanAssociationAttributes.dot11Ssid.uSSIDLength);
        WlanFreeMemory(a);
    }
    return ok;
}
// 連線到指定網路；已儲存者直接用 Windows 設定，新網路（開放或 WPA2-個人）以密碼建立設定。成功回傳 true
static bool WlanConnectNet(HANDLE h, const GUID& g, const WNet& n, const wstring& pwd, wstring& msg) {
    bool created = false; wstring prof = n.profile.empty() ? n.ssid : n.profile;
    if (!n.saved) {
        if (!n.connectable) { msg = L"此網路目前無法連線"; return false; }
        if (n.secured && n.auth != DOT11_AUTH_ALGO_RSNA_PSK) { msg = L"此網路的驗證方式（企業、WPA3 等）尚不支援由本程式新增，請先用 Windows 連線一次"; return false; }
        if (n.secured && (pwd.size() < 8 || pwd.size() > 64)) { msg = L"請輸入密碼（WPA2 密碼為 8–64 個字元）"; return false; }
        wstring sec = n.secured
            ? wstring(L"<authEncryption><authentication>WPA2PSK</authentication><encryption>") + (n.cipher == DOT11_CIPHER_ALGO_TKIP ? L"TKIP" : L"AES") +
              L"</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>" + Esc(pwd) + L"</keyMaterial></sharedKey>"
            : wstring(L"<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>");
        wstring xml = L"<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>" + Esc(n.ssid) + L"</name><SSIDConfig><SSID><name>" +
            Esc(n.ssid) + L"</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>" + sec + L"</security></MSM></WLANProfile>";
        DWORD reason = 0;
        if (WlanSetProfile(h, &g, 0, xml.c_str(), nullptr, TRUE, nullptr, &reason) != ERROR_SUCCESS) { msg = L"建立無線設定失敗（密碼或名稱格式不符）"; return false; }
        created = true; prof = n.ssid;
    }
    WLAN_CONNECTION_PARAMETERS cp{}; cp.wlanConnectionMode = wlan_connection_mode_profile; cp.strProfile = prof.c_str(); cp.dot11BssType = dot11_BSS_type_infrastructure;
    if (WlanConnect(h, &g, &cp, nullptr) != ERROR_SUCCESS) { if (created) WlanDeleteProfile(h, &g, prof.c_str(), nullptr); msg = L"連線要求失敗"; return false; }
    for (int i = 0; i < 30; i++) {   // 最多等 15 秒
        wstring cur; if (WlanCurrent(h, g, &cur) && cur == n.ssid) { msg = L"已連線到 " + n.ssid; return true; }
        Sleep(500);
    }
    if (created) WlanDeleteProfile(h, &g, prof.c_str(), nullptr);
    msg = L"連線逾時或失敗" + wstring(n.saved ? L"（請確認已儲存的設定／密碼是否正確）" : L"（密碼可能錯誤，已移除新建的設定）"); return false;
}
// 與「網路連線」資料夾相同：Win32_NetworkAdapter 中 NetConnectionID 不為空者
static vector<Nic> EnumNics() {
    vector<Nic> out; auto ips = IpMap(); auto wl_ = WlanInfo();
    IWbemLocator* loc = nullptr; IWbemServices* svc = nullptr;
    if (FAILED(CoCreateInstance(CLSID_WbemLocator, nullptr, CLSCTX_INPROC_SERVER, IID_IWbemLocator, (void**)&loc))) return out;
    BSTR ns = SysAllocString(L"ROOT\\CIMV2");
    if (SUCCEEDED(loc->ConnectServer(ns, nullptr, nullptr, nullptr, 0, nullptr, nullptr, &svc))) {
        CoSetProxyBlanket(svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, nullptr, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, nullptr, EOAC_NONE);
        BSTR lang = SysAllocString(L"WQL");
        BSTR q = SysAllocString(L"SELECT NetConnectionID,Name,ConfigManagerErrorCode,NetConnectionStatus,AdapterTypeId,GUID FROM Win32_NetworkAdapter WHERE NetConnectionID IS NOT NULL");
        IEnumWbemClassObject* e = nullptr;
        if (SUCCEEDED(svc->ExecQuery(lang, q, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, nullptr, &e))) {
            IWbemClassObject* o; ULONG n;
            while (e->Next(WBEM_INFINITE, 1, &o, &n) == S_OK && n) {
                VARIANT a, b, c, d, f, gv; VariantInit(&gv); VariantInit(&a); VariantInit(&b); VariantInit(&c); VariantInit(&d); VariantInit(&f);
                o->Get(L"NetConnectionID", 0, &a, nullptr, nullptr); o->Get(L"Name", 0, &b, nullptr, nullptr);
                o->Get(L"ConfigManagerErrorCode", 0, &c, nullptr, nullptr); o->Get(L"NetConnectionStatus", 0, &d, nullptr, nullptr);
                o->Get(L"AdapterTypeId", 0, &f, nullptr, nullptr); o->Get(L"GUID", 0, &gv, nullptr, nullptr);
                Nic nic; nic.name = a.vt == VT_BSTR ? a.bstrVal : L""; nic.desc = b.vt == VT_BSTR ? b.bstrVal : L"";
                bool wl = (f.vt == VT_I4 && f.lVal == 9) || nic.desc.find(L"Wireless") != wstring::npos || nic.desc.find(L"Wi-Fi") != wstring::npos || nic.desc.find(L"802.11") != wstring::npos;
                wstring guid = gv.vt == VT_BSTR ? gv.bstrVal : L""; for (auto& ch : guid) ch = towupper(ch);
                auto wi = wl_.end(); for (auto q = wl_.begin(); q != wl_.end(); ++q) { wstring k = q->first; for (auto& ch : k) ch = towupper(ch); if (k == guid) { wi = q; break; } }
                if (wi != wl_.end()) wl = true;
                nic.type = wl ? L"無線" : L"有線"; nic.guid = guid;
                int st = d.vt == VT_I4 ? d.lVal : -1;
                if (c.vt == VT_I4 && c.lVal == 22) nic.status = L"已停用";   // CM_PROB_DISABLED
                else if (st == 2) nic.status = L"已連線";
                else nic.status = L"未連線";
                auto it = ips.find(nic.name);
                if (it != ips.end()) { nic.detail = it->second.detail; if (nic.status != L"已停用") nic.ip = it->second.ip; }
                else nic.detail = L"說明：" + nic.desc + L"\r\n（無網路參數資料）";
                if (nic.status == L"已停用") nic.detail += L"\r\n（此網卡已停用）";
                if (wi != wl_.end() && nic.status == L"已連線" && wi->second.pct >= 0) {
                    int pc = wi->second.pct; nic.sigPct = pc;
                    nic.sigLevel = pc >= 70 ? 1 : pc >= 40 ? 2 : 3;
                    const wchar_t* lvl[] = { L"", L"優", L"良", L"劣" };
                    nic.signal = wstring(lvl[nic.sigLevel]) + L" (" + std::to_wstring(pc) + L"%)";
                    nic.detail += L"\r\nWi-Fi 網路 (SSID)：" + wi->second.ssid + L"\r\n訊號強度：" + nic.signal;
                }
                VariantClear(&gv); VariantClear(&a); VariantClear(&b); VariantClear(&c); VariantClear(&d); VariantClear(&f); o->Release();
                if (!nic.name.empty()) out.push_back(nic);
            }
            e->Release();
        }
        SysFreeString(lang); SysFreeString(q); svc->Release();
    }
    SysFreeString(ns); loc->Release(); return out;
}
// ---------- 網路流量（GetIfEntry2 位元組計數器，每秒取樣） ----------
struct Traf { ULONG64 rx = 0, tx = 0; DWORD tick = 0; double down = 0, up = 0; bool has = false; };
static std::map<wstring, Traf> g_traf;
static bool IfOctets(const wstring& guid, ULONG64& rx, ULONG64& tx) {
    GUID g; NET_LUID lu; if (CLSIDFromString(guid.c_str(), &g) != S_OK || ConvertInterfaceGuidToLuid(&g, &lu) != NO_ERROR) return false;
    MIB_IF_ROW2 r{}; r.InterfaceLuid = lu; if (GetIfEntry2(&r) != NO_ERROR) return false; rx = r.InOctets; tx = r.OutOctets; return true;
}
static wstring FmtRate(double b) {
    wchar_t t[40]; if (b < 1024) swprintf_s(t, L"%.0f B/s", b); else if (b < 1048576) swprintf_s(t, L"%.1f KB/s", b / 1024); else swprintf_s(t, L"%.2f MB/s", b / 1048576);
    return t;
}
static const Traf* TrafOf(const Nic& n) { auto it = g_traf.find(n.guid); return (it != g_traf.end() && it->second.has && n.status == L"已連線") ? &it->second : nullptr; }
// 系統匣圖示：底部兩格指示燈（左＝下載、右＝上傳），有流量時閃爍
static bool g_actD = false, g_actU = false, g_ph = false; static HICON g_dynIcon = nullptr; static int g_lastKey = -1;
static HICON MakeTrayIcon(bool ld, bool lu) {
    int sz = GetSystemMetrics(SM_CXSMICON); if (sz < 16) sz = 16;
    BITMAPINFO bi{}; bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER); bi.bmiHeader.biWidth = sz; bi.bmiHeader.biHeight = -sz; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    void* bits = nullptr; HDC sdc = GetDC(nullptr); HDC dc = CreateCompatibleDC(sdc);
    HBITMAP bm = CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &bits, nullptr, 0); HGDIOBJ ob = SelectObject(dc, bm);
    HICON base = (HICON)LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1), IMAGE_ICON, sz, sz, 0);
    DrawIconEx(dc, 0, 0, base, sz, sz, 0, nullptr, DI_NORMAL); GdiFlush();
    DWORD* px = (DWORD*)bits; for (int i = 0; i < sz * sz; i++) if (px[i] & 0x00FFFFFF) px[i] |= 0xFF000000;   // GDI 不保留 alpha：有顏色的點設為不透明
    int h = sz / 3;
    for (int y = sz - h; y < sz; y++) for (int x = 0; x < sz; x++) px[y * sz + x] = 0xFF202020;
    for (int y = sz - h + 1; y < sz - 1; y++) for (int x = 1; x < sz - 1; x++) {
        if (x == sz / 2 - 1 || x == sz / 2) continue;
        bool left = x < sz / 2; px[y * sz + x] = left ? (ld ? 0xFF00DC3C : 0xFF606060) : (lu ? 0xFF3C8CFF : 0xFF606060); }
    HBITMAP mk = CreateBitmap(sz, sz, 1, 1, nullptr); ICONINFO ii{}; ii.fIcon = TRUE; ii.hbmMask = mk; ii.hbmColor = bm; HICON ic = CreateIconIndirect(&ii);
    DeleteObject(mk); SelectObject(dc, ob); DeleteObject(bm); DeleteDC(dc); ReleaseDC(nullptr, sdc); if (base) DestroyIcon(base); return ic;
}
static void TrayIconUpdate() {
    bool ld = g_actD && g_ph, lu = g_actU && g_ph; int key = (ld ? 2 : 0) + (lu ? 1 : 0); if (key == g_lastKey) return; g_lastKey = key;
    HICON n = MakeTrayIcon(ld, lu); if (!n) return; g_nid.hIcon = n; g_nid.uFlags |= NIF_ICON; Shell_NotifyIconW(NIM_MODIFY, &g_nid);
    if (g_dynIcon) DestroyIcon(g_dynIcon); g_dynIcon = n;
}
static void TrafSample() {
    double sd = 0, su = 0;
    for (int i = 0; i < (int)g_nics.size(); i++) {
        Nic& n = g_nics[i]; ULONG64 rx, tx; Traf& t = g_traf[n.guid];
        if (n.guid.empty() || n.status == L"已停用" || !IfOctets(n.guid, rx, tx)) { t.has = false; }
        else {
            DWORD now = GetTickCount();
            if (t.has && now > t.tick && rx >= t.rx && tx >= t.tx) { double dt = (now - t.tick) / 1000.0; t.down = (rx - t.rx) / dt; t.up = (tx - t.tx) / dt; } else { t.down = t.up = 0; }
            t.rx = rx; t.tx = tx; t.tick = now; t.has = true;
        }
        const Traf* tp = TrafOf(n); wstring d = tp ? FmtRate(tp->down) : L"", u = tp ? FmtRate(tp->up) : L"";
        ListView_SetItemText(g_list, i, 5, (LPWSTR)d.c_str()); ListView_SetItemText(g_list, i, 6, (LPWSTR)u.c_str());
        if (tp) { sd += tp->down; su += tp->up; }
    }
    g_actD = sd > 100; g_actU = su > 100;   // 超過 100 B/s 視為有流量（排除背景雜訊）
    wstring tip = L"Nic Switch  下載 " + FmtRate(sd) + L"  上傳 " + FmtRate(su);
    if (tip != g_nid.szTip) { wcsncpy_s(g_nid.szTip, tip.c_str(), _TRUNCATE); g_nid.uFlags |= NIF_TIP; Shell_NotifyIconW(NIM_MODIFY, &g_nid); }
}
static ULONG IpNum(const wstring& s0) { wstring s = s0.substr(0, s0.find(L',')); in_addr a; return InetPtonW(AF_INET, s.c_str(), &a) == 1 ? ntohl(a.s_addr) : 0; }
static void SortNics() {
    if (g_sortCol < 0) return;
    std::stable_sort(g_nics.begin(), g_nics.end(), [](const Nic& a, const Nic& b) {
        int c;
        switch (g_sortCol) { case 0: c = _wcsicmp(a.name.c_str(), b.name.c_str()); break; case 1: c = a.type.compare(b.type); break;
            case 2: c = a.status.compare(b.status); break; case 3: c = a.sigPct < b.sigPct ? -1 : a.sigPct > b.sigPct; break;
            case 4: { ULONG x = IpNum(a.ip), y = IpNum(b.ip); c = x < y ? -1 : x > y; break; }
            case 5: case 6: { const Traf* x = TrafOf(a); const Traf* y = TrafOf(b); double u = x ? (g_sortCol == 5 ? x->down : x->up) : -1, v = y ? (g_sortCol == 5 ? y->down : y->up) : -1; c = u < v ? -1 : u > v; break; }
            default: c = _wcsicmp(a.desc.c_str(), b.desc.c_str()); }
        return g_sortAsc ? c < 0 : c > 0; });
}
// 畫訊號三角形與文字（依 DPI 縮放）
static void DrawSig(HDC dc, RECT rc, int lv, const wstring& txt) {
    double k = GetDeviceCaps(dc, LOGPIXELSX) / 96.0; int w = (int)(12 * k), sp = (int)(15 * k);
    COLORREF clr = lv == 1 ? RGB(0,140,40) : lv == 2 ? RGB(215,110,0) : RGB(200,30,30);
    int on = 4 - lv, x = rc.left + (int)(6 * k), yb = rc.top + (rc.bottom - rc.top + w) / 2;
    for (int i = 0; i < 3; i++) {
        HBRUSH b = CreateSolidBrush(i < on ? clr : RGB(200,200,200)); HGDIOBJ ob = SelectObject(dc, b); HGDIOBJ op = SelectObject(dc, GetStockObject(NULL_PEN));
        POINT pt[3] = { { x, yb }, { x + w, yb }, { x + w / 2, yb - w } }; Polygon(dc, pt, 3);
        SelectObject(dc, ob); SelectObject(dc, op); DeleteObject(b); x += sp;
    }
    RECT tr = rc; tr.left = x + (int)(4 * k); SetBkMode(dc, TRANSPARENT); SetTextColor(dc, clr);
    DrawTextW(dc, txt.c_str(), -1, &tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
}
static void ShowDetail() {
    int s = ListView_GetNextItem(g_list, -1, LVNI_SELECTED);
    HWND dl = H(ID_DETAIL); ListView_DeleteAllItems(dl);
    wstring d = (s >= 0 && s < (int)g_nics.size()) ? g_nics[s].detail : L"（點選上方網卡以查看網路參數）";
    int row = 0; size_t pos = 0;
    while (pos <= d.size()) {
        size_t e = d.find(L"\r\n", pos); if (e == wstring::npos) e = d.size();
        wstring ln = d.substr(pos, e - pos); pos = e + 2;
        if (ln.empty()) continue;
        size_t c = ln.find(L'：'); wstring k = c == wstring::npos ? L"" : ln.substr(0, c), v = c == wstring::npos ? ln : ln.substr(c + 1);
        LVITEMW it{}; it.mask = LVIF_TEXT; it.iItem = row; it.pszText = (LPWSTR)k.c_str(); ListView_InsertItem(dl, &it);
        ListView_SetItemText(dl, row, 1, (LPWSTR)v.c_str()); row++;
    }
}
// 各欄寬依內容自動調整（至少容納標題）；下載／上傳每秒變動，用固定寬度避免跳動
static void AutoCols() {
    static const wchar_t* hd[] = { L"名稱", L"類型", L"狀態", L"訊號", L"IPv4", L"下載", L"上傳", L"說明" };
    HDC sdc = GetDC(nullptr); double k = GetDeviceCaps(sdc, LOGPIXELSX) / 96.0; ReleaseDC(nullptr, sdc);
    int w[8]; for (int i = 0; i < 8; i++) w[i] = ListView_GetStringWidth(g_list, hd[i]) + (int)(20 * k);   // 標題 + 排序箭頭
    int rate = ListView_GetStringWidth(g_list, L"999.99 MB/s"); w[5] = std::max(w[5], rate); w[6] = std::max(w[6], rate);
    for (auto& n : g_nics) { const wstring* t[] = { &n.name, &n.type, &n.status, &n.signal, &n.ip, nullptr, nullptr, &n.desc };
        for (int i = 0; i < 8; i++) if (t[i]) w[i] = std::max(w[i], ListView_GetStringWidth(g_list, t[i]->c_str())); }
    for (int i = 0; i < 8; i++) ListView_SetColumnWidth(g_list, i, w[i] + (int)(16 * k));
}
static void Repopulate(const wstring& keep) {
    ListView_DeleteAllItems(g_list); int selIdx = -1;
    HWND cb = H(ID_S_NIC); wstring cur = Txt(ID_S_NIC);
    SendMessageW(cb, CB_RESETCONTENT, 0, 0);
    for (int i = 0; i < (int)g_nics.size(); i++) {
        Nic& n = g_nics[i];
        LVITEMW it{}; it.mask = LVIF_TEXT; it.iItem = i; it.pszText = (LPWSTR)n.name.c_str();
        ListView_InsertItem(g_list, &it);
        ListView_SetItemText(g_list, i, 1, (LPWSTR)n.type.c_str());
        ListView_SetItemText(g_list, i, 2, (LPWSTR)n.status.c_str());
        ListView_SetItemText(g_list, i, 3, (LPWSTR)n.signal.c_str());
        ListView_SetItemText(g_list, i, 4, (LPWSTR)n.ip.c_str());
        { const Traf* tp = TrafOf(n); wstring d = tp ? FmtRate(tp->down) : L"", u = tp ? FmtRate(tp->up) : L"";
          ListView_SetItemText(g_list, i, 5, (LPWSTR)d.c_str()); ListView_SetItemText(g_list, i, 6, (LPWSTR)u.c_str()); }
        ListView_SetItemText(g_list, i, 7, (LPWSTR)n.desc.c_str());
        SendMessageW(cb, CB_ADDSTRING, 0, (LPARAM)n.name.c_str());
        if (n.name == keep) selIdx = i;
    }
    int idx = (int)SendMessageW(cb, CB_FINDSTRINGEXACT, -1, (LPARAM)cur.c_str());
    SendMessageW(cb, CB_SETCURSEL, idx >= 0 ? idx : (g_nics.empty() ? -1 : 0), 0);
    if (selIdx >= 0) ListView_SetItemState(g_list, selIdx, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    AutoCols(); ShowDetail();
}
static void RefreshNics(bool force) {
    auto v = EnumNics(); wstring sig;
    for (auto& n : v) sig += n.name + L"|" + n.status + L"|" + n.signal + L"|" + n.detail + L";";
    if (!force && sig == g_sig) return;
    int sel = ListView_GetNextItem(g_list, -1, LVNI_SELECTED);
    wstring keep = (sel >= 0 && sel < (int)g_nics.size()) ? g_nics[sel].name : L"";
    g_sig = sig; g_nics = v; SortNics(); Repopulate(keep);
}
static wstring ApplyProfile(const wstring& nic, const Prof& p) {
    if (nic.find(L'"') != wstring::npos) return L"網卡名稱含不支援字元";
    wstring q = L"name=\"" + nic + L"\"";
    int e = 0;
    if (p.dhcp) {
        e |= RunCmd(L"interface ip set address " + q + L" source=dhcp");
        e |= RunCmd(L"interface ip set dnsservers " + q + L" source=dhcp");
    } else {
        if (!ValidIp(p.ip) || !ValidIp(p.mask) || (!p.gw.empty() && !ValidIp(p.gw)) ||
            (!p.dns1.empty() && !ValidIp(p.dns1)) || (!p.dns2.empty() && !ValidIp(p.dns2))) return L"IP 格式錯誤";
        e |= RunCmd(L"interface ip set address " + q + L" static " + p.ip + L" " + p.mask + (p.gw.empty() ? L"" : L" " + p.gw));
        if (p.dns1.empty()) e |= RunCmd(L"interface ip set dnsservers " + q + L" source=dhcp");
        else {
            e |= RunCmd(L"interface ip set dnsservers " + q + L" static " + p.dns1 + L" primary validate=no");
            if (!p.dns2.empty()) e |= RunCmd(L"interface ip add dnsservers " + q + L" " + p.dns2 + L" index=2 validate=no");
        }
    }
    return e ? L"套用失敗（netsh 回傳錯誤）" : L"已套用「" + p.name + L"」至 " + nic;
}

// ---------- Windows 工作排程器 ----------
static int RunExe(const wstring& exe, const wstring& args) {
    wstring cmd = L"\"" + exe + L"\" " + args;
    STARTUPINFOW si{ sizeof si }; PROCESS_INFORMATION pi{};
    if (!CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) return -1;
    WaitForSingleObject(pi.hProcess, 60000); DWORD ec = 1; GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hProcess); CloseHandle(pi.hThread); return (int)ec;
}
static wstring SysExe(const wchar_t* n) { wchar_t sys[MAX_PATH]; GetSystemDirectoryW(sys, MAX_PATH); return wstring(sys) + L"\\" + n; }
static wstring TaskName(int id) { return L"\\NicSwitch\\Sched_" + std::to_wstring(id); }
static void TaskDelete(int id) { RunExe(SysExe(L"schtasks.exe"), L"/Delete /TN \"" + TaskName(id) + L"\" /F"); }
// 查詢 Windows 工作排程器中該工作的「下次執行」時間；未建立回傳 L"未建立"
static wstring TaskNextRun(int id) {
    SECURITY_ATTRIBUTES sa{ sizeof sa, nullptr, TRUE }; HANDLE rd, wr; if (!CreatePipe(&rd, &wr, &sa, 0)) return L"?";
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    wstring cmd = L"\"" + SysExe(L"schtasks.exe") + L"\" /Query /FO CSV /NH /TN \"" + TaskName(id) + L"\"";
    STARTUPINFOW si{ sizeof si }; si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = wr; si.hStdError = wr; PROCESS_INFORMATION pi{};
    if (!CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, TRUE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) { CloseHandle(rd); CloseHandle(wr); return L"?"; }
    CloseHandle(wr); std::string o; char b[512]; DWORD n;
    while (ReadFile(rd, b, sizeof b, &n, nullptr) && n) o.append(b, n);
    WaitForSingleObject(pi.hProcess, 10000); DWORD ec = 1; GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hProcess); CloseHandle(pi.hThread); CloseHandle(rd);
    if (ec != 0) return L"未建立";
    int w = MultiByteToWideChar(CP_OEMCP, 0, o.c_str(), (int)o.size(), nullptr, 0); wstring u(w, 0); MultiByteToWideChar(CP_OEMCP, 0, o.c_str(), (int)o.size(), &u[0], w);
    size_t a = u.find(L"\",\""); if (a == wstring::npos) return L"?"; a += 3; size_t e = u.find(L"\",\"", a); if (e == wstring::npos) return L"?";
    wstring t = u.substr(a, e - a); return t == L"N/A" || t == L"不適用" ? L"-" : t;
}
static const wchar_t* ActName(int a);
static bool TaskCreate(const Sched& e) {
    static const wchar_t* dn[] = { L"Sunday", L"Monday", L"Tuesday", L"Wednesday", L"Thursday", L"Friday", L"Saturday" };
    wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
    wchar_t un[256] = L"", dom[256] = L""; DWORD n = 256; GetUserNameW(un, &n); GetEnvironmentVariableW(L"USERDOMAIN", dom, 256);
    wchar_t tm[32]; wsprintfW(tm, L"2026-01-01T%02d:%02d:00", e.hh, e.mm);
    wstring sch = e.mode == 0 ? L"<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>"
                              : L"<ScheduleByWeek><DaysOfWeek><" + wstring(dn[e.day % 7]) + L"/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>";
    wstring desc = L"nic-switch_x64 排程 #" + std::to_wstring(e.id) + L"：" + ActName(e.action) + L"／" + e.nic + (e.action == 0 ? L"／" + CurProf(e.prof).name : L"") +
        L"／" + (e.mode == 0 ? L"每日" : L"每週") + wstring(tm + 11);
    wstring x = L"<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">"
        L"<RegistrationInfo><Description>" + Esc(desc) + L"</Description></RegistrationInfo>"
        L"<Triggers><CalendarTrigger><StartBoundary>" + wstring(tm) + L"</StartBoundary><Enabled>true</Enabled>" + sch + L"</CalendarTrigger></Triggers>"
        L"<Principals><Principal id=\"Author\"><UserId>" + Esc(wstring(dom) + L"\\" + un) + L"</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>"
        L"<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"
        L"<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT5M</ExecutionTimeLimit><Enabled>true</Enabled></Settings>"
        L"<Actions Context=\"Author\"><Exec><Command>" + Esc(exe) + L"</Command><Arguments>--run-schedule " + std::to_wstring(e.id) + L"</Arguments></Exec></Actions></Task>";
    wchar_t tp[MAX_PATH]; GetTempPathW(MAX_PATH, tp); wstring f = wstring(tp) + L"nicswitch_task_" + std::to_wstring(e.id) + L".xml";
    HANDLE h = CreateFileW(f.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD w; WORD bom = 0xFEFF; WriteFile(h, &bom, 2, &w, nullptr); WriteFile(h, x.data(), (DWORD)(x.size() * 2), &w, nullptr); CloseHandle(h);
    int r = RunExe(SysExe(L"schtasks.exe"), L"/Create /TN \"" + TaskName(e.id) + L"\" /XML \"" + f + L"\" /F");
    DeleteFileW(f.c_str()); return r == 0;
}
static bool TaskSync(const Sched& e) { if (!e.en) { TaskDelete(e.id); return true; } return TaskCreate(e); }
static const wchar_t* ActName(int a) { return a == 1 ? L"啟用網卡" : a == 2 ? L"停用網卡" : L"套用方案"; }
static void AppendLog(const wstring& m) {
    wstring f = g_cfg.substr(0, g_cfg.find_last_of(L'\\')) + L"\\nic-switch_x64.log"; SYSTEMTIME t; GetLocalTime(&t);
    wchar_t ts[40]; wsprintfW(ts, L"%04d-%02d-%02d %02d:%02d:%02d ", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    wstring x = wstring(ts) + m + L"\r\n"; int n = WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), nullptr, 0, nullptr, nullptr); std::string u(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), &u[0], n, nullptr, nullptr);
    HANDLE h = CreateFileW(f.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ, nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h != INVALID_HANDLE_VALUE) { DWORD w; WriteFile(h, u.data(), (DWORD)u.size(), &w, nullptr); CloseHandle(h); }
}
// 由工作排程器以 --run-schedule <id> 啟動（無視窗）
static int ExecSchedule(int id) {
    for (auto& e : g_sch) if (e.id == id) {
        wstring r;
        if (e.action == 0) r = ApplyProfile(e.nic, CurProf(e.prof));
        else { bool en = e.action == 1; r = RunCmd(L"interface set interface name=\"" + e.nic + L"\" admin=" + (en ? L"enabled" : L"disabled")) ? L"操作失敗" : (en ? L"已啟用 " : L"已停用 ") + e.nic; }
        AppendLog(L"[排程 " + std::to_wstring(id) + L"] " + ActName(e.action) + L"：" + r); return 0;
    }
    AppendLog(L"[排程 " + std::to_wstring(id) + L"] 找不到排程設定"); return 2;
}

// ---------- UI ----------
// 載入內嵌的 PNG（資源 2），以頁面底色合成成 HBITMAP（透明處與底色融合）
static HBITMAP LoadLogo() {
    ULONG_PTR tok; Gdiplus::GdiplusStartupInput in; if (Gdiplus::GdiplusStartup(&tok, &in, nullptr) != Gdiplus::Ok) return nullptr;
    HBITMAP hb = nullptr;
    if (HRSRC r = FindResourceW(nullptr, MAKEINTRESOURCEW(2), RT_RCDATA)) {
        if (HGLOBAL g = LoadResource(nullptr, r)) {
            if (IStream* st = SHCreateMemStream((const BYTE*)LockResource(g), SizeofResource(nullptr, r))) {
                Gdiplus::Bitmap* bm = Gdiplus::Bitmap::FromStream(st);
                if (bm && bm->GetLastStatus() == Gdiplus::Ok) { COLORREF c = GetSysColor(COLOR_BTNFACE); bm->GetHBITMAP(Gdiplus::Color(255, GetRValue(c), GetGValue(c), GetBValue(c)), &hb); }
                delete bm; st->Release();
            } } }
    return hb;   // GDI+ 保持開啟至程式結束
}
static void ShowPage(int pg) { for (auto& c : g_ctl) ShowWindow(c.first, c.second == pg ? SW_SHOW : SW_HIDE); }
static HWND Mk(int pg, const wchar_t* cls, const wchar_t* txt, DWORD st, int x, int y, int w, int h, int id, COLORREF clr = 0) {
    HWND c = CreateWindowExW(0, cls, txt, WS_CHILD | st, x, y, w, h, g_wnd, (HMENU)(INT_PTR)id, nullptr, nullptr);
    g_ctl.push_back({ c, pg }); if (clr) g_btnClr[id] = clr; return c;
}
static void Lbl(int pg, const wchar_t* t, int x, int y, int w = 120) { Mk(pg, L"STATIC", t, SS_LEFT, x, y + 4, w, 24, 0); }
static HWND Btn(int pg, const wchar_t* t, int x, int y, int w, int id, COLORREF c) { return Mk(pg, L"BUTTON", t, BS_OWNERDRAW | WS_TABSTOP, x, y, w, 32, id, c); }
static HWND Edt(int pg, int x, int y, int w, int id) { return Mk(pg, L"EDIT", L"", WS_BORDER | ES_AUTOHSCROLL | WS_TABSTOP, x, y, w, 26, id); }
static HWND Cmb(int pg, int x, int y, int w, int id) { return Mk(pg, L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, x, y, w, 220, id); }
static void AddItems(int id, std::initializer_list<const wchar_t*> l) { for (auto s : l) SendMessageW(H(id), CB_ADDSTRING, 0, (LPARAM)s); }
static void RefreshProfCombos() {
    for (int id : { ID_APPLYSEL, ID_P_SEL, ID_S_PROF }) {
        int c = (int)SendMessageW(H(id), CB_GETCURSEL, 0, 0); if (c < 0) c = 0; if (c >= (int)g_prof.size()) c = (int)g_prof.size() - 1;
        SendMessageW(H(id), CB_RESETCONTENT, 0, 0);
        for (auto& p : g_prof) SendMessageW(H(id), CB_ADDSTRING, 0, (LPARAM)p.name.c_str());
        SendMessageW(H(id), CB_SETCURSEL, c, 0);
    }
}
static void LoadProfUi() {
    int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0); if (i < 0) return; Prof& p = CurProf(i);
    SetWindowTextW(H(ID_P_NAME), p.name.c_str()); SendMessageW(H(ID_P_DHCP), BM_SETCHECK, p.dhcp, 0);
    SetWindowTextW(H(ID_P_IP), p.ip.c_str()); SetWindowTextW(H(ID_P_MASK), p.mask.c_str());
    SetWindowTextW(H(ID_P_GW), p.gw.c_str()); SetWindowTextW(H(ID_P_DNS1), p.dns1.c_str()); SetWindowTextW(H(ID_P_DNS2), p.dns2.c_str());
    for (int id = ID_P_IP; id <= ID_P_DNS2; id++) EnableWindow(H(id), !p.dhcp);
}
static const wchar_t* RUNKEY = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
static bool AutoGet() { return RegGetValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch", RRF_RT_REG_SZ, nullptr, nullptr, nullptr) == ERROR_SUCCESS; }
static void AutoSet(bool on) {
    if (on) { wchar_t p[MAX_PATH]; GetModuleFileNameW(nullptr, p, MAX_PATH); wstring v = L"\"" + wstring(p) + L"\" --tray";
        RegSetKeyValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch", REG_SZ, v.c_str(), (DWORD)((v.size() + 1) * 2)); }
    else RegDeleteKeyValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch");
}
static void ToTray() { ShowWindow(g_wnd, SW_HIDE); }
static void FromTray() { ShowWindow(g_wnd, SW_RESTORE); ShowWindow(g_wnd, SW_SHOW); SetForegroundWindow(g_wnd); }
static int SelNic() { return ListView_GetNextItem(g_list, -1, LVNI_SELECTED); }
static int SelSch() { return ListView_GetNextItem(H(ID_S_LIST), -1, LVNI_SELECTED); }
static void RefreshSchedList() {
    HWND l = H(ID_S_LIST); ListView_DeleteAllItems(l);
    static const wchar_t* dn[] = { L"日", L"一", L"二", L"三", L"四", L"五", L"六" };
    for (int i = 0; i < (int)g_sch.size(); i++) {
        Sched& e = g_sch[i]; wchar_t tm[16]; wsprintfW(tm, L"%02d:%02d", e.hh, e.mm);
        wstring pr = e.action == 0 ? CurProf(e.prof).name : L"-", md = e.mode == 0 ? L"每日" : L"每週 週" + wstring(dn[e.day % 7]);
        LVITEMW it{}; it.mask = LVIF_TEXT; it.iItem = i; it.pszText = (LPWSTR)(e.en ? L"是" : L"否"); ListView_InsertItem(l, &it);
        ListView_SetItemText(l, i, 1, (LPWSTR)ActName(e.action)); ListView_SetItemText(l, i, 2, (LPWSTR)e.nic.c_str());
        ListView_SetItemText(l, i, 3, (LPWSTR)pr.c_str()); ListView_SetItemText(l, i, 4, (LPWSTR)md.c_str()); ListView_SetItemText(l, i, 5, tm);
        wstring nx = e.en ? TaskNextRun(e.id) : L"（未啟用）"; ListView_SetItemText(l, i, 6, (LPWSTR)nx.c_str());
    }
}
static void LoadSchedUi() {
    int i = SelSch(); if (i < 0 || i >= (int)g_sch.size()) return; Sched& e = g_sch[i];
    SendMessageW(H(ID_S_ACT), CB_SETCURSEL, e.action, 0); SendMessageW(H(ID_S_PROF), CB_SETCURSEL, e.prof, 0);
    SendMessageW(H(ID_S_MODE), CB_SETCURSEL, e.mode, 0); SendMessageW(H(ID_S_DAY), CB_SETCURSEL, e.day, 0);
    SendMessageW(H(ID_S_EN), BM_SETCHECK, e.en, 0); EnableWindow(H(ID_S_DAY), e.mode == 1); EnableWindow(H(ID_S_PROF), e.action == 0);
    SetWindowTextW(H(ID_S_HH), std::to_wstring(e.hh).c_str()); SetWindowTextW(H(ID_S_MM), std::to_wstring(e.mm).c_str());
    int c = (int)SendMessageW(H(ID_S_NIC), CB_FINDSTRINGEXACT, -1, (LPARAM)e.nic.c_str()); if (c >= 0) SendMessageW(H(ID_S_NIC), CB_SETCURSEL, c, 0);
}
static bool DupSched(const Sched& e, int skip) {
    for (int i = 0; i < (int)g_sch.size(); i++) { if (i == skip) continue; const Sched& o = g_sch[i];
        if (o.action == e.action && o.nic == e.nic && (e.action != 0 || o.prof == e.prof) && o.mode == e.mode && (e.mode == 0 || o.day == e.day) && o.hh == e.hh && o.mm == e.mm) return true; }
    return false;
}
static bool ReadSchedUi(Sched& e) {
    int hh = _wtoi(Txt(ID_S_HH).c_str()), mm = _wtoi(Txt(ID_S_MM).c_str());
    if (hh < 0 || hh > 23 || mm < 0 || mm > 59) { SetStatus(L"時間格式錯誤"); return false; }
    e.nic = Txt(ID_S_NIC); if (e.nic.empty()) { SetStatus(L"請選擇網卡"); return false; }
    e.action = std::max(0, (int)SendMessageW(H(ID_S_ACT), CB_GETCURSEL, 0, 0)); e.prof = std::max(0, (int)SendMessageW(H(ID_S_PROF), CB_GETCURSEL, 0, 0));
    e.mode = std::max(0, (int)SendMessageW(H(ID_S_MODE), CB_GETCURSEL, 0, 0)); e.day = std::max(0, (int)SendMessageW(H(ID_S_DAY), CB_GETCURSEL, 0, 0));
    e.hh = hh; e.mm = mm; e.en = SendMessageW(H(ID_S_EN), BM_GETCHECK, 0, 0) == BST_CHECKED; return true;
}

static void CheckEnv() {
    wstring msg;
    wchar_t sys[MAX_PATH]; GetSystemDirectoryW(sys, MAX_PATH);
    if (GetFileAttributesW((wstring(sys) + L"\\netsh.exe").c_str()) == INVALID_FILE_ATTRIBUTES)
        msg += L"缺少 netsh.exe。請以系統管理員開啟「命令提示字元」執行：\r\nsfc /scannow\r\n\r\n";
    HANDLE t; TOKEN_ELEVATION te{}; DWORD n;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t)) { GetTokenInformation(t, TokenElevation, &te, sizeof te, &n); CloseHandle(t); }
    if (!te.TokenIsElevated) {
        wchar_t p[MAX_PATH]; GetModuleFileNameW(nullptr, p, MAX_PATH);
        msg += L"未以系統管理員身分執行，無法變更網卡。請執行：\r\nStart-Process \"" + wstring(p) + L"\" -Verb RunAs\r\n\r\n";
    }
    if (!LoadLibraryW(L"iphlpapi.dll")) msg += L"缺少 iphlpapi.dll。請執行：\r\nsfc /scannow\r\n";
    if (!msg.empty()) MessageBoxW(nullptr, msg.c_str(), L"環境檢查", MB_ICONWARNING);
}

// ---------- 命令列 (CLI)：所有功能皆可由命令列操作 ----------
static bool g_cliCon = false;   // CLI 輸出至主控台（非導向）
static void Out(const wstring& t) {
    static HANDLE o = INVALID_HANDLE_VALUE; static bool con = false, init = false;
    if (!init) {
        init = true; HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE); DWORD m;   // 先取得標準輸出（AttachConsole 可能改寫標準代碼）
        AttachConsole(ATTACH_PARENT_PROCESS);
        if (h && h != INVALID_HANDLE_VALUE && !GetConsoleMode(h, &m)) { o = h; con = false; }   // 已導向檔案／管線
        else { o = CreateFileW(L"CONOUT$", GENERIC_WRITE, FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr); con = true; g_cliCon = o != INVALID_HANDLE_VALUE;
               if (g_cliCon) { DWORD w; WriteConsoleW(o, L"\r\n", 2, &w, nullptr); }   // 殼層提示字元已先印出，換行避免與輸出黏在一起
        }
    }
    if (o == INVALID_HANDLE_VALUE) return; DWORD w;
    if (con) WriteConsoleW(o, t.c_str(), (DWORD)t.size(), &w, nullptr);
    else { int n = WideCharToMultiByte(CP_UTF8, 0, t.c_str(), (int)t.size(), nullptr, 0, nullptr, nullptr); std::string u(n, 0);
           WideCharToMultiByte(CP_UTF8, 0, t.c_str(), (int)t.size(), &u[0], n, nullptr, nullptr); WriteFile(o, u.data(), (DWORD)u.size(), &w, nullptr); }
}
static wstring JEsc(const wstring& v) { wstring o; for (wchar_t c : v) { if (c == L'"' || c == L'\\') { o += L'\\'; o += c; } else if (c < 32) o += L' '; else o += c; } return o; }
static const wchar_t* kHelp[] = {
    L"nic-switch_x64 - Windows network adapter manager",
    L"",
    L"USAGE",
    L"  nic-switch_x64                       Open the GUI",
    L"  nic-switch_x64 <command> [options]   Run a command (needs an Administrator console)",
    L"",
    L"ADAPTERS",
    L"  list [--json]",
    L"      List adapters (same list as Windows Network Connections).",
    L"  show --nic <name>",
    L"      Show IP address, mask, gateway, DNS and other parameters.",
    L"  enable --nic <name>",
    L"      Enable an adapter.",
    L"  disable --nic <name>",
    L"      Disable an adapter.",
    L"  apply --nic <name> --profile <id|name>",
    L"      Apply a network profile to an adapter.",
    L"",
    L"TRAFFIC",
    L"  traffic [--nic <name>] [--json]",
    L"      Sample 1 second; print download/upload speed and total bytes per adapter.",
    L"",
    L"WI-FI (wireless adapters only)",
    L"  wifi-list --nic <name> [--no-scan] [--json]",
    L"      Scan and list nearby networks (SSID, signal, security, state).",
    L"  wifi-connect --nic <name> --ssid <ssid> [--password <text>]",
    L"      Connect. Saved networks need no password; new WPA2-Personal networks need one.",
    L"      Note: a password typed on the command line stays in the shell history.",
    L"  wifi-disconnect --nic <name>",
    L"      Disconnect the adapter.",
    L"",
    L"PROFILES (1-20, default 5)",
    L"  profiles [--json]",
    L"      List profiles.",
    L"  profile-add [--name <text>] [--dhcp | --ip <addr> --mask <mask>",
    L"              [--gw <addr>] [--dns1 <addr>] [--dns2 <addr>]]",
    L"      Add a profile.",
    L"  profile-set --profile <id|name> [--name <text>] [--dhcp | --static]",
    L"              [--ip <addr>] [--mask <mask>] [--gw <addr>] [--dns1 <addr>] [--dns2 <addr>]",
    L"      Change a profile. Any IP option implies a static profile.",
    L"  profile-delete --profile <id|name>",
    L"      Delete a profile (at least one must remain).",
    L"",
    L"SCHEDULES (run by Windows Task Scheduler)",
    L"  schedules [--json]",
    L"      List schedules with the next run time.",
    L"  schedule-add --action <apply|enable|disable> --nic <name> [--profile <id|name>]",
    L"               --mode <daily|weekly> [--day <0-6|sun..sat>] --time <HH:MM> [--disabled]",
    L"      Add a schedule. apply needs --profile; weekly needs --day.",
    L"  schedule-set --id <n> [--action <..>] [--nic <name>] [--profile <id|name>]",
    L"               [--mode <..>] [--day <..>] [--time <HH:MM>] [--enabled | --disabled]",
    L"      Change a schedule.",
    L"  schedule-delete --id <n>",
    L"      Delete a schedule and its Windows task.",
    L"  schedule-run --id <n>",
    L"      Run a schedule now (same as --run-schedule <n>).",
    L"",
    L"OTHER",
    L"  autostart [on|off]",
    L"      Show or set start with Windows (starts hidden in the system tray).",
    L"  version",
    L"      Show the build version.",
    L"  --tray",
    L"      Start the GUI hidden in the system tray.",
    L"  --help",
    L"      Show this help.",
    L"",
    L"NOTES",
    L"  <id|name>   Profile number (1-based) or profile name.",
    L"  --day       0-6 (0 = Sunday) or sun, mon, tue, wed, thu, fri, sat.",
    L"  --time      24-hour HH:MM, e.g. 08:30.",
    L"  --json      Machine-readable output (list, profiles, schedules).",
    L"",
    L"EXIT CODES",
    L"  0  success",
    L"  1  command failed",
    L"  2  invalid arguments",
    L"",
    L"TIP",
    L"  nic-switch_x64 is a GUI program, so a console does not wait for it. To wait for it:",
    L"  Start-Process .\\nic-switch_x64.exe -Wait -NoNewWindow -ArgumentList \"list --json\""
};
static void CliHelp() { for (auto l : kHelp) Out(wstring(l) + L"\r\n"); }
struct CliArgs { vector<wstring> pos; std::map<wstring, wstring> kv; };
static bool CliParse(const vector<wstring>& a, CliArgs& r) {
    static const wchar_t* bools[] = { L"--no-scan", L"--json", L"--dhcp", L"--static", L"--disabled", L"--enabled" };
    static const wchar_t* vals[] = { L"--ssid", L"--password", L"--nic", L"--profile", L"--name", L"--ip", L"--mask", L"--gw", L"--dns1", L"--dns2", L"--action", L"--mode", L"--day", L"--time", L"--id" };
    for (size_t i = 1; i < a.size(); i++) {
        if (a[i].rfind(L"--", 0) != 0) { r.pos.push_back(a[i]); continue; }
        bool ok = false;
        for (auto b : bools) if (a[i] == b) { r.kv[a[i]] = L"1"; ok = true; }
        for (auto v : vals) if (!ok && a[i] == v) { if (i + 1 >= a.size()) { Out(L"參數 " + a[i] + L" 缺少值\r\n"); return false; } wstring k = a[i]; r.kv[k] = a[i + 1]; i++; ok = true; }   // 先取鍵再位移（C++17 賦值右側先求值）
        if (!ok) { Out(L"未知參數：" + a[i] + L"\r\n"); return false; }
    }
    return true;
}
static bool Has(const CliArgs& c, const wchar_t* k) { return c.kv.count(k) != 0; }
static wstring Val(const CliArgs& c, const wchar_t* k) { auto i = c.kv.find(k); return i == c.kv.end() ? L"" : i->second; }
static int ResolveProf(const wstring& s) {
    wchar_t* end = nullptr; long v = wcstol(s.c_str(), &end, 10);
    if (!s.empty() && end && !*end && v >= 1 && v <= (long)g_prof.size()) return (int)v - 1;
    for (size_t i = 0; i < g_prof.size(); i++) if (_wcsicmp(g_prof[i].name.c_str(), s.c_str()) == 0) return (int)i;
    return -1;
}
static bool ProfOk(const Prof& q) {
    return q.dhcp || (ValidIp(q.ip) && ValidIp(q.mask) && (q.gw.empty() || ValidIp(q.gw)) && (q.dns1.empty() || ValidIp(q.dns1)) && (q.dns2.empty() || ValidIp(q.dns2)));
}
static wstring ProfDesc(const Prof& p) { return p.dhcp ? wstring(L"DHCP") : p.ip + L"/" + p.mask + L" gw " + p.gw + L" dns " + p.dns1 + L" " + p.dns2; }
static void ProfFromArgs(const CliArgs& c, Prof& p) {
    if (Has(c, L"--name")) p.name = Val(c, L"--name");
    if (Has(c, L"--ip")) { p.ip = Val(c, L"--ip"); p.dhcp = false; } if (Has(c, L"--mask")) { p.mask = Val(c, L"--mask"); p.dhcp = false; }
    if (Has(c, L"--gw")) { p.gw = Val(c, L"--gw"); p.dhcp = false; } if (Has(c, L"--dns1")) { p.dns1 = Val(c, L"--dns1"); p.dhcp = false; }
    if (Has(c, L"--dns2")) { p.dns2 = Val(c, L"--dns2"); p.dhcp = false; }
    if (Has(c, L"--static")) p.dhcp = false; if (Has(c, L"--dhcp")) p.dhcp = true;
}
static int ParseAction(wstring s) { for (auto& c : s) c = towlower(c); return (s == L"apply" || s == L"套用方案" || s == L"套用") ? 0 : (s == L"enable" || s == L"啟用網卡" || s == L"啟用") ? 1 : (s == L"disable" || s == L"停用網卡" || s == L"停用") ? 2 : -1; }
static int ParseDay(wstring s) {
    for (auto& c : s) c = towlower(c); static const wchar_t* en[] = { L"sun", L"mon", L"tue", L"wed", L"thu", L"fri", L"sat" }, *zh[] = { L"日", L"一", L"二", L"三", L"四", L"五", L"六" };
    for (int i = 0; i < 7; i++) if (s == en[i] || s == zh[i]) return i;
    if (s.size() == 1 && s[0] >= L'0' && s[0] <= L'6') return s[0] - L'0'; return -1;
}
static bool ParseTime(const wstring& s, int& h, int& m) { return swscanf_s(s.c_str(), L"%d:%d", &h, &m) == 2 && h >= 0 && h <= 23 && m >= 0 && m <= 59; }
static wstring SchedDesc(const Sched& e) {
    static const wchar_t* dn[] = { L"sun", L"mon", L"tue", L"wed", L"thu", L"fri", L"sat" }; wchar_t t[16]; wsprintfW(t, L"%02d:%02d", e.hh, e.mm);
    return wstring(e.action == 0 ? L"apply" : e.action == 1 ? L"enable" : L"disable") + L"\t" + e.nic + L"\t" + (e.action == 0 ? CurProf(e.prof).name : L"-") + L"\t" +
           (e.mode == 0 ? wstring(L"daily") : L"weekly " + wstring(dn[e.day % 7])) + L"\t" + t;
}
// 套用 --action/--nic/--profile/--mode/--day/--time/--enabled/--disabled 到排程；失敗回傳 false 並已輸出訊息
static bool SchedFromArgs(const CliArgs& c, Sched& e, const vector<Nic>& nics) {
    if (Has(c, L"--action")) { e.action = ParseAction(Val(c, L"--action")); if (e.action < 0) { Out(L"--action 須為 apply、enable 或 disable\r\n"); return false; } }
    if (Has(c, L"--nic")) { wstring q = Val(c, L"--nic"), f; for (auto& n : nics) if (_wcsicmp(n.name.c_str(), q.c_str()) == 0) f = n.name;
        if (f.empty()) { Out(L"找不到網卡：" + q + L"\r\n"); return false; } e.nic = f; }
    if (Has(c, L"--profile")) { int i = ResolveProf(Val(c, L"--profile")); if (i < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"\r\n"); return false; } e.prof = i; }
    if (Has(c, L"--mode")) { wstring m = Val(c, L"--mode"); for (auto& ch : m) ch = towlower(ch);
        if (m == L"daily" || m == L"每日") e.mode = 0; else if (m == L"weekly" || m == L"每週") e.mode = 1; else { Out(L"--mode 須為 daily 或 weekly\r\n"); return false; } }
    if (Has(c, L"--day")) { int d = ParseDay(Val(c, L"--day")); if (d < 0) { Out(L"--day 須為 0-6 或 sun..sat（0 = 週日）\r\n"); return false; } e.day = d; }
    if (Has(c, L"--time")) { if (!ParseTime(Val(c, L"--time"), e.hh, e.mm)) { Out(L"--time 須為 HH:MM（00:00–23:59）\r\n"); return false; } }
    if (Has(c, L"--enabled")) e.en = true; if (Has(c, L"--disabled")) e.en = false;
    return true;
}
// GUI 子系統程式不會讓 cmd 等待，殼層提示字元早已印出；輸出結束後補送一個 Enter，讓殼層立即重繪提示字元
static void CliFinish() {
    if (!g_cliCon) return;
    HANDLE in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (in == INVALID_HANDLE_VALUE) return;
    INPUT_RECORD r[2] = {}; for (int i = 0; i < 2; i++) { r[i].EventType = KEY_EVENT; r[i].Event.KeyEvent.bKeyDown = i == 0; r[i].Event.KeyEvent.wRepeatCount = 1;
        r[i].Event.KeyEvent.wVirtualKeyCode = VK_RETURN; r[i].Event.KeyEvent.wVirtualScanCode = 0x1C; r[i].Event.KeyEvent.uChar.UnicodeChar = L'\r'; }
    DWORD w; WriteConsoleInputW(in, r, 2, &w); CloseHandle(in);
}
// 回傳 -1 表示不是命令列指令，應啟動視窗
static int RunCli(const vector<wstring>& a) {
    if (a.empty()) return -1;
    wstring cmd = a[0]; for (auto& ch : cmd) ch = towlower(ch);
    if (cmd == L"--tray") return -1;
    if (cmd == L"--run-schedule") return a.size() > 1 ? ExecSchedule(_wtoi(a[1].c_str())) : 2;
    if (cmd == L"--help" || cmd == L"-h" || cmd == L"/?" || cmd == L"help") { CliHelp(); return 0; }
    if (cmd == L"version" || cmd == L"--version") { Out(wstring(APP_VER) + L"\r\n"); return 0; }
    CliArgs c; if (!CliParse(a, c)) return 2;
    bool json = Has(c, L"--json");
    // ---- 方案 ----
    if (cmd == L"profiles") {
        if (json) { wstring o = L"["; for (size_t i = 0; i < g_prof.size(); i++) { const Prof& p = g_prof[i];
            o += wstring(i ? L"," : L"") + L"\r\n  {\"id\":" + std::to_wstring(i + 1) + L",\"name\":\"" + JEsc(p.name) + L"\",\"dhcp\":" + (p.dhcp ? L"true" : L"false") + L",\"ip\":\"" + JEsc(p.ip) +
                 L"\",\"mask\":\"" + JEsc(p.mask) + L"\",\"gateway\":\"" + JEsc(p.gw) + L"\",\"dns1\":\"" + JEsc(p.dns1) + L"\",\"dns2\":\"" + JEsc(p.dns2) + L"\"}"; }
            Out(o + L"\r\n]\r\n"); }
        else for (size_t i = 0; i < g_prof.size(); i++) Out(std::to_wstring(i + 1) + L"\t" + g_prof[i].name + L"\t" + ProfDesc(g_prof[i]) + L"\r\n");
        return 0;
    }
    if (cmd == L"profile-add") {
        if ((int)g_prof.size() >= MAX_PROF) { Out(L"方案數已達上限 20 組\r\n"); return 1; }
        Prof p = NewProf((int)g_prof.size() + 1); ProfFromArgs(c, p);
        if (!ProfOk(p)) { Out(L"IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask）\r\n"); return 2; }
        g_prof.push_back(p); SaveAll(); Out(L"已新增方案 " + std::to_wstring(g_prof.size()) + L"：" + p.name + L"\r\n"); return 0;
    }
    if (cmd == L"profile-set" || cmd == L"profile-delete") {
        if (!Has(c, L"--profile")) { Out(L"缺少 --profile <編號|名稱>\r\n"); return 2; }
        int i = ResolveProf(Val(c, L"--profile")); if (i < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"\r\n"); return 1; }
        if (cmd == L"profile-delete") {
            if (g_prof.size() <= 1) { Out(L"至少保留一組方案\r\n"); return 1; }
            wstring nm = g_prof[i].name; g_prof.erase(g_prof.begin() + i);
            for (auto& e : g_sch) { if (e.prof == i) e.prof = 0; else if (e.prof > i) e.prof--; }
            SaveAll(); Out(L"已刪除方案：" + nm + L"\r\n"); return 0;
        }
        Prof p = g_prof[i]; ProfFromArgs(c, p); if (p.name.empty()) p.name = g_prof[i].name;
        if (!ProfOk(p)) { Out(L"IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask）\r\n"); return 2; }
        g_prof[i] = p; SaveAll(); Out(L"已更新方案 " + std::to_wstring(i + 1) + L"：" + p.name + L"（" + ProfDesc(p) + L"）\r\n"); return 0;
    }
    // ---- 排程 ----
    if (cmd == L"schedules") {
        if (json) { wstring o = L"["; for (size_t i = 0; i < g_sch.size(); i++) { const Sched& e = g_sch[i]; wchar_t t[16]; wsprintfW(t, L"%02d:%02d", e.hh, e.mm);
            o += wstring(i ? L"," : L"") + L"\r\n  {\"id\":" + std::to_wstring(e.id) + L",\"enabled\":" + (e.en ? L"true" : L"false") + L",\"action\":\"" +
                 (e.action == 0 ? L"apply" : e.action == 1 ? L"enable" : L"disable") + L"\",\"nic\":\"" + JEsc(e.nic) + L"\",\"profile\":\"" + JEsc(e.action == 0 ? CurProf(e.prof).name : L"") +
                 L"\",\"mode\":\"" + (e.mode == 0 ? L"daily" : L"weekly") + L"\",\"day\":" + std::to_wstring(e.day) + L",\"time\":\"" + t + L"\",\"nextRun\":\"" + JEsc(e.en ? TaskNextRun(e.id) : L"") + L"\"}"; }
            Out(o + L"\r\n]\r\n"); }
        else for (auto& e : g_sch) Out(std::to_wstring(e.id) + L"\t" + (e.en ? L"on" : L"off") + L"\t" + SchedDesc(e) + L"\t" + (e.en ? TaskNextRun(e.id) : L"-") + L"\r\n");
        return 0;
    }
    if (cmd == L"schedule-add" || cmd == L"schedule-set" || cmd == L"schedule-delete" || cmd == L"schedule-run") {
        if (cmd == L"schedule-add") {
            if (!Has(c, L"--action") || !Has(c, L"--nic") || !Has(c, L"--mode") || !Has(c, L"--time")) { Out(L"schedule-add 需要 --action、--nic、--mode、--time\r\n"); return 2; }
            Sched e; auto nics = EnumNics(); if (!SchedFromArgs(c, e, nics)) return 2;
            if (e.action == 0 && !Has(c, L"--profile")) { Out(L"action 為 apply 時需要 --profile\r\n"); return 2; }
            if (e.mode == 1 && !Has(c, L"--day")) { Out(L"weekly 需要 --day\r\n"); return 2; }
            if (DupSched(e, -1)) { Out(L"已有相同的排程，未新增\r\n"); return 1; }
            e.id = g_nextId++; g_sch.push_back(e); SaveAll(); bool ok = TaskSync(e);
            Out(ok ? L"排程 #" + std::to_wstring(e.id) + L" 已建立" + (e.en ? L"，下次執行：" + TaskNextRun(e.id) : L"（未啟用）") + L"\r\n" : L"排程 #" + std::to_wstring(e.id) + L" 已儲存，但寫入工作排程器失敗（請確認以系統管理員身分執行）\r\n");
            return ok ? 0 : 1;
        }
        if (!Has(c, L"--id")) { Out(L"缺少 --id N\r\n"); return 2; }
        int id = _wtoi(Val(c, L"--id").c_str()), i = -1; for (size_t k = 0; k < g_sch.size(); k++) if (g_sch[k].id == id) i = (int)k;
        if (i < 0) { Out(L"找不到排程 #" + Val(c, L"--id") + L"\r\n"); return 1; }
        if (cmd == L"schedule-run") return ExecSchedule(id);
        if (cmd == L"schedule-delete") { TaskDelete(id); g_sch.erase(g_sch.begin() + i); SaveAll(); Out(L"已刪除排程 #" + std::to_wstring(id) + L"\r\n"); return 0; }
        Sched e = g_sch[i]; auto nics = EnumNics(); if (!SchedFromArgs(c, e, nics)) return 2;
        if (DupSched(e, i)) { Out(L"已有相同的排程，未修改\r\n"); return 1; }
        g_sch[i] = e; SaveAll(); bool ok = TaskSync(e);
        Out(ok ? L"排程 #" + std::to_wstring(id) + L" 已更新" + (e.en ? L"，下次執行：" + TaskNextRun(id) : L"（未啟用）") + L"\r\n" : L"已儲存，但寫入工作排程器失敗\r\n"); return ok ? 0 : 1;
    }
    // ---- 選項 ----
    if (cmd == L"autostart") {
        if (!c.pos.empty()) { wstring v = c.pos[0]; for (auto& ch : v) ch = towlower(ch);
            if (v == L"on") AutoSet(true); else if (v == L"off") AutoSet(false); else { Out(L"autostart 參數須為 on 或 off\r\n"); return 2; } }
        Out(wstring(L"autostart: ") + (AutoGet() ? L"on" : L"off") + L"\r\n"); return 0;
    }
    // ---- 網卡 ----
    auto nics = EnumNics();
    if (cmd == L"list") {
        if (json) {
            wstring o = L"[";
            for (size_t i = 0; i < nics.size(); i++) { const Nic& n = nics[i];
                o += wstring(i ? L"," : L"") + L"\r\n  {\"name\":\"" + JEsc(n.name) + L"\",\"type\":\"" + JEsc(n.type) + L"\",\"status\":\"" + JEsc(n.status) +
                     L"\",\"signal\":\"" + JEsc(n.signal) + L"\",\"ipv4\":\"" + JEsc(n.ip) + L"\",\"description\":\"" + JEsc(n.desc) + L"\"}"; }
            Out(o + L"\r\n]\r\n");
        } else {
            Out(L"名稱\t類型\t狀態\t訊號\tIPv4\t說明\r\n");
            for (auto& n : nics) Out(n.name + L"\t" + n.type + L"\t" + n.status + L"\t" + n.signal + L"\t" + n.ip + L"\t" + n.desc + L"\r\n");
        }
        return 0;
    }
    if (cmd == L"traffic") {
        for (auto& n : nics) { g_traf[n.guid] = Traf(); }
        vector<const Nic*> sl; for (auto& n : nics) if (n.status != L"已停用" && !n.guid.empty() && (!Has(c, L"--nic") || _wcsicmp(n.name.c_str(), Val(c, L"--nic").c_str()) == 0)) sl.push_back(&n);
        if (sl.empty()) { Out(L"找不到可取樣的網卡\r\n"); return 1; }
        vector<ULONG64> r0(sl.size()), t0(sl.size()); vector<bool> ok(sl.size()); DWORD s0 = GetTickCount();
        for (size_t i = 0; i < sl.size(); i++) ok[i] = IfOctets(sl[i]->guid, r0[i], t0[i]);
        Sleep(1000); double dt = (GetTickCount() - s0) / 1000.0; wstring o = json ? L"[" : L"名稱\t下載\t上傳\t累計接收(Bytes)\t累計傳送(Bytes)\r\n"; bool first = true;
        for (size_t i = 0; i < sl.size(); i++) { ULONG64 r1, t1; if (!ok[i] || !IfOctets(sl[i]->guid, r1, t1)) continue;
            double d = r1 >= r0[i] ? (r1 - r0[i]) / dt : 0, u = t1 >= t0[i] ? (t1 - t0[i]) / dt : 0;
            if (json) { wchar_t b[160]; swprintf_s(b, L"\",\"down_bps\":%.0f,\"up_bps\":%.0f,\"rx_bytes\":%llu,\"tx_bytes\":%llu}", d, u, r1, t1); o += wstring(first ? L"" : L",") + L"\r\n  {\"name\":\"" + JEsc(sl[i]->name) + b; }
            else { o += sl[i]->name + L"\t" + FmtRate(d) + L"\t" + FmtRate(u) + L"\t" + std::to_wstring(r1) + L"\t" + std::to_wstring(t1) + L"\r\n"; }
            first = false; }
        Out(json ? o + L"\r\n]\r\n" : o); return 0;
    }
    if (cmd != L"wifi-list" && cmd != L"wifi-connect" && cmd != L"wifi-disconnect" && cmd != L"show" && cmd != L"enable" && cmd != L"disable" && cmd != L"apply") { Out(L"未知指令：" + a[0] + L"\r\n"); CliHelp(); return 2; }
    if (!Has(c, L"--nic")) { Out(L"缺少 --nic <名稱>\r\n"); return 2; }
    wstring nicArg = Val(c, L"--nic"), nic; const Nic* sel = nullptr;
    for (auto& n : nics) if (_wcsicmp(n.name.c_str(), nicArg.c_str()) == 0) { nic = n.name; sel = &n; break; }
    if (nic.empty()) { Out(L"找不到網卡：" + nicArg + L"\r\n可用網卡：\r\n"); for (auto& n : nics) Out(L"  " + n.name + L"\r\n"); return 1; }
    if (cmd == L"wifi-list" || cmd == L"wifi-connect" || cmd == L"wifi-disconnect") {
        if (sel->type != L"無線" || sel->guid.empty()) { Out(L"這不是無線網卡：" + nic + L"\r\n"); return 1; }
        if (sel->status == L"已停用") { Out(L"無線網卡已停用，請先 enable\r\n"); return 1; }
        HANDLE wh; GUID wg; if (!WlanOpenFor(sel->guid, wh, wg)) { Out(L"無法開啟 WLAN 服務\r\n"); return 1; }
        int rc = 0;
        if (cmd == L"wifi-disconnect") { WlanDisconnect(wh, &wg, nullptr); Out(L"已要求中斷 " + nic + L"\r\n"); }
        else {
            if (!Has(c, L"--no-scan")) { WlanRescan(wh, wg); Sleep(3000); }
            auto nets = WlanNetworks(wh, wg);
            if (cmd == L"wifi-list") {
                if (json) { wstring o = L"["; for (size_t i = 0; i < nets.size(); i++) { const WNet& w = nets[i];
                    o += wstring(i ? L"," : L"") + L"\r\n  {\"ssid\":\"" + JEsc(w.ssid) + L"\",\"signal\":" + std::to_wstring(w.pct) + L",\"level\":\"" + JEsc(SigTextOf(w.pct).substr(0, 1)) + L"\",\"security\":\"" +
                         JEsc(SecTextOf(w)) + L"\",\"connected\":" + (w.connected ? L"true" : L"false") + L",\"saved\":" + (w.saved ? L"true" : L"false") + L"}"; }
                    Out(o + L"\r\n]\r\n"); }
                else { Out(L"SSID\t訊號\t安全性\t狀態\r\n"); for (auto& w : nets) Out(w.ssid + L"\t" + SigTextOf(w.pct) + L"\t" + SecTextOf(w) + L"\t" + (w.connected ? L"已連線" : w.saved ? L"已儲存" : L"未儲存") + L"\r\n"); }
            } else {
                if (!Has(c, L"--ssid")) { Out(L"缺少 --ssid <名稱>\r\n"); rc = 2; }
                else { const WNet* t = nullptr; for (auto& w : nets) if (w.ssid == Val(c, L"--ssid")) t = &w;
                    if (!t) { Out(L"找不到網路：" + Val(c, L"--ssid") + L"（可先用 wifi-list 查看）\r\n"); rc = 1; }
                    else { wstring m; bool ok = WlanConnectNet(wh, wg, *t, Val(c, L"--password"), m); Out(m + L"\r\n"); rc = ok ? 0 : 1; } }
            }
        }
        WlanCloseHandle(wh, nullptr); return rc;
    }
    if (cmd == L"show") { Out(L"名稱：" + sel->name + L"\r\n類型：" + sel->type + L"\r\n狀態：" + sel->status + L"\r\n" + sel->detail + L"\r\n"); return 0; }
    if (cmd == L"apply") {
        if (!Has(c, L"--profile")) { Out(L"缺少 --profile <編號|名稱>\r\n"); return 2; }
        int idx = ResolveProf(Val(c, L"--profile")); if (idx < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"（用 profiles 查看）\r\n"); return 1; }
        wstring r = ApplyProfile(nic, g_prof[idx]); Out(r + L"\r\n"); return r.rfind(L"已套用", 0) == 0 ? 0 : 1;
    }
    bool en = cmd == L"enable";
    int rc = RunCmd(L"interface set interface name=\"" + nic + L"\" admin=" + (en ? L"enabled" : L"disabled"));
    Out(rc ? L"操作失敗（請確認以系統管理員身分執行）\r\n" : (en ? L"已啟用 " : L"已停用 ") + nic + L"\r\n"); return rc ? 1 : 0;
}

// ---------- 連接無線網路對話框（雙擊無線網卡） ----------
static void DrawBtn(DRAWITEMSTRUCT* d) {
    COLORREF c = g_btnClr[d->CtlID]; if (d->itemState & ODS_SELECTED) c = RGB(GetRValue(c) / 2, GetGValue(c) / 2, GetBValue(c) / 2);
    if (d->itemState & ODS_DISABLED) c = RGB(170,170,170);
    HBRUSH b = CreateSolidBrush(c); FillRect(d->hDC, &d->rcItem, b); DeleteObject(b);
    wchar_t t[64]; GetWindowTextW(d->hwndItem, t, 64);
    SetBkMode(d->hDC, TRANSPARENT); SetTextColor(d->hDC, RGB(255,255,255));
    DrawTextW(d->hDC, t, -1, &d->rcItem, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}
enum { WD_LIST = 2001, WD_PWD, WD_SHOW, WD_CONNECT, WD_DISC, WD_SCAN, WD_CLOSE, WD_STATUS, WD_CUR, WD_TM = 77 };
struct WifiDlg { HWND hw = nullptr, list = nullptr; wstring nic, guid; GUID g{}; HANDLE h = nullptr; vector<WNet> nets; bool done = false; };
static WifiDlg* g_wd = nullptr;
static HWND WD(int id) { return GetDlgItem(g_wd->hw, id); }
static void WdStatus(const wstring& t) { SetWindowTextW(WD(WD_STATUS), t.c_str()); UpdateWindow(WD(WD_STATUS)); }
static void WdRefresh() {
    int sel = ListView_GetNextItem(g_wd->list, -1, LVNI_SELECTED); wstring keep = (sel >= 0 && sel < (int)g_wd->nets.size()) ? g_wd->nets[sel].ssid : L"";
    g_wd->nets = WlanNetworks(g_wd->h, g_wd->g); ListView_DeleteAllItems(g_wd->list); wstring cur = L"目前未連線", cursel;
    for (int i = 0; i < (int)g_wd->nets.size(); i++) { WNet& w = g_wd->nets[i];
        LVITEMW it{}; it.mask = LVIF_TEXT; it.iItem = i; it.pszText = (LPWSTR)w.ssid.c_str(); ListView_InsertItem(g_wd->list, &it);
        wstring sg = SigTextOf(w.pct), sc = SecTextOf(w), st = w.connected ? L"已連線" : w.saved ? L"已儲存" : L"未儲存";
        ListView_SetItemText(g_wd->list, i, 1, (LPWSTR)sg.c_str()); ListView_SetItemText(g_wd->list, i, 2, (LPWSTR)sc.c_str()); ListView_SetItemText(g_wd->list, i, 3, (LPWSTR)st.c_str());
        if (w.connected) cur = L"目前連線：" + w.ssid + L"（" + sg + L"）";
        if (w.ssid == keep) ListView_SetItemState(g_wd->list, i, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    }
    SetWindowTextW(WD(WD_CUR), cur.c_str());
}
static void WdConnect() {
    int i = ListView_GetNextItem(g_wd->list, -1, LVNI_SELECTED); if (i < 0 || i >= (int)g_wd->nets.size()) { WdStatus(L"請先選取一個網路"); return; }
    WNet n = g_wd->nets[i]; if (n.connected) { WdStatus(L"已連線到 " + n.ssid); return; }
    wchar_t pw[130]; GetWindowTextW(WD(WD_PWD), pw, 130);
    WdStatus(L"連線中…（最多 15 秒）"); SetCursor(LoadCursorW(nullptr, IDC_WAIT)); wstring m; bool ok = WlanConnectNet(g_wd->h, g_wd->g, n, pw, m);
    SecureZeroMemory(pw, sizeof pw); if (ok) SetWindowTextW(WD(WD_PWD), L"");
    WdRefresh(); WdStatus(m); RefreshNics(true);
}
static LRESULT CALLBACK WifiProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_CREATE: {
        g_wd->hw = h; auto mk = [&](const wchar_t* cls, const wchar_t* t, DWORD st, int x, int y, int cw, int ch, int id, COLORREF c = 0) {
            HWND k = CreateWindowExW(0, cls, t, WS_CHILD | WS_VISIBLE | st, x, y, cw, ch, h, (HMENU)(INT_PTR)id, nullptr, nullptr); if (c) g_btnClr[id] = c; return k; };
        mk(L"STATIC", L"", SS_LEFT, 10, 10, 620, 24, WD_CUR);
        g_wd->list = mk(WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_BORDER | WS_TABSTOP, 10, 40, 620, 230, WD_LIST);
        ListView_SetExtendedListViewStyle(g_wd->list, LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES);
        const wchar_t* cn[] = { L"網路名稱 (SSID)", L"訊號", L"安全性", L"狀態" }; int cw[] = { 250, 110, 130, 110 };
        for (int i = 0; i < 4; i++) { LVCOLUMNW c{}; c.mask = LVCF_TEXT | LVCF_WIDTH; c.pszText = (LPWSTR)cn[i]; c.cx = cw[i]; ListView_InsertColumn(g_wd->list, i, &c); }
        mk(L"STATIC", L"密碼（新網路才需要）：", SS_LEFT, 10, 284, 190, 24, 0);
        mk(L"EDIT", L"", WS_BORDER | ES_AUTOHSCROLL | ES_PASSWORD | WS_TABSTOP, 205, 281, 240, 26, WD_PWD);
        mk(L"BUTTON", L"顯示密碼", BS_AUTOCHECKBOX | WS_TABSTOP, 460, 283, 150, 26, WD_SHOW);
        mk(L"BUTTON", L"連線", BS_OWNERDRAW | WS_TABSTOP, 10, 325, 120, 34, WD_CONNECT, RGB(16,137,62));
        mk(L"BUTTON", L"中斷連線", BS_OWNERDRAW | WS_TABSTOP, 140, 325, 120, 34, WD_DISC, RGB(196,43,28));
        mk(L"BUTTON", L"重新掃描", BS_OWNERDRAW | WS_TABSTOP, 270, 325, 120, 34, WD_SCAN, RGB(0,120,215));
        mk(L"BUTTON", L"關閉", BS_OWNERDRAW | WS_TABSTOP, 510, 325, 120, 34, WD_CLOSE, RGB(96,96,96));
        mk(L"STATIC", L"雙擊網路或按「連線」。", SS_LEFT, 10, 372, 620, 24, WD_STATUS);
        EnumChildWindows(h, [](HWND c, LPARAM) -> BOOL { SendMessageW(c, WM_SETFONT, (WPARAM)g_font, TRUE); return TRUE; }, 0);
        return 0; }
    case WM_DRAWITEM: { auto d = (DRAWITEMSTRUCT*)l; if (d->CtlType == ODT_BUTTON) { DrawBtn(d); return TRUE; } break; }
    case WM_CTLCOLORSTATIC: { HDC dc = (HDC)w; SetBkMode(dc, TRANSPARENT); SetTextColor(dc, (HWND)l == WD(WD_STATUS) ? RGB(180,60,0) : RGB(20,60,140)); return (LRESULT)GetSysColorBrush(COLOR_BTNFACE); }
    case WM_NOTIFY: {
        NMHDR* nh = (NMHDR*)l;
        if (nh->idFrom == WD_LIST && nh->code == NM_DBLCLK) { WdConnect(); return 0; }
        if (nh->idFrom == WD_LIST && nh->code == NM_CUSTOMDRAW) {
            auto cd = (NMLVCUSTOMDRAW*)l;
            if (cd->nmcd.dwDrawStage == CDDS_PREPAINT) return CDRF_NOTIFYITEMDRAW;
            if (cd->nmcd.dwDrawStage == CDDS_ITEMPREPAINT) return CDRF_NOTIFYSUBITEMDRAW;
            if (cd->nmcd.dwDrawStage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) && cd->nmcd.dwItemSpec < g_wd->nets.size()) {
                const WNet& n = g_wd->nets[cd->nmcd.dwItemSpec];
                cd->clrText = GetSysColor(COLOR_WINDOWTEXT);   // clrText 會沿用上一欄，每欄都要重設
                if (cd->iSubItem == 1) { int lv = SigLevelOf(n.pct); cd->clrText = lv == 1 ? RGB(0,140,40) : lv == 2 ? RGB(215,110,0) : RGB(200,30,30); }
                if (cd->iSubItem == 3) cd->clrText = n.connected ? RGB(0,140,40) : n.saved ? RGB(0,90,200) : RGB(215,110,0);   // 已連線＝綠、已儲存＝藍、未儲存＝橘
                return CDRF_NEWFONT;
            }
            return CDRF_DODEFAULT;
        }
        return 0; }
    case WM_COMMAND:
        switch (LOWORD(w)) {
        case WD_CONNECT: WdConnect(); break;
        case WD_DISC: WlanDisconnect(g_wd->h, &g_wd->g, nullptr); Sleep(800); WdRefresh(); WdStatus(L"已要求中斷連線"); RefreshNics(true); break;
        case WD_SCAN: WlanRescan(g_wd->h, g_wd->g); WdStatus(L"掃描中…（約 3 秒）"); SetTimer(h, WD_TM, 3000, nullptr); break;
        case WD_SHOW: SendMessageW(WD(WD_PWD), EM_SETPASSWORDCHAR, SendMessageW(WD(WD_SHOW), BM_GETCHECK, 0, 0) == BST_CHECKED ? 0 : L'\u25CF', 0); InvalidateRect(WD(WD_PWD), nullptr, TRUE); break;
        case WD_CLOSE: g_wd->done = true; break;
        }
        return 0;
    case WM_TIMER: if (w == WD_TM) { KillTimer(h, WD_TM); WdRefresh(); WdStatus(L"掃描完成"); } return 0;
    case WM_CLOSE: g_wd->done = true; return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static void ShowWifiDialog(HWND parent, const Nic& n) {
    WifiDlg d; d.nic = n.name; d.guid = n.guid; g_wd = &d;
    if (!WlanOpenFor(n.guid, d.h, d.g)) { SetStatus(L"無法開啟 WLAN 服務"); g_wd = nullptr; return; }
    static bool reg = false; if (!reg) { reg = true; WNDCLASSW wc{}; wc.lpfnWndProc = WifiProc; wc.hInstance = GetModuleHandleW(nullptr); wc.lpszClassName = L"NicSwitchWifi";
        wc.hbrBackground = GetSysColorBrush(COLOR_BTNFACE); wc.hCursor = LoadCursorW(nullptr, IDC_ARROW); wc.hIcon = LoadIconW(wc.hInstance, MAKEINTRESOURCEW(1)); RegisterClassW(&wc); }
    RECT r{ 0, 0, 640, 405 }; DWORD st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU; AdjustWindowRect(&r, st, FALSE); RECT pr; GetWindowRect(parent, &pr);
    HWND hw = CreateWindowW(L"NicSwitchWifi", (L"連接無線網路 - " + n.name).c_str(), st, pr.left + 40, pr.top + 40, r.right - r.left, r.bottom - r.top, parent, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!hw) { WlanCloseHandle(d.h, nullptr); g_wd = nullptr; return; }
    EnableWindow(parent, FALSE); ShowWindow(hw, SW_SHOW); WlanRescan(d.h, d.g); WdRefresh(); WdStatus(L"掃描中…（約 3 秒）"); SetTimer(hw, WD_TM, 3000, nullptr);
    MSG m; while (!d.done && GetMessageW(&m, nullptr, 0, 0) > 0) { if (!IsDialogMessageW(hw, &m)) { TranslateMessage(&m); DispatchMessageW(&m); } }
    EnableWindow(parent, TRUE); DestroyWindow(hw); WlanCloseHandle(d.h, nullptr); g_wd = nullptr; SetForegroundWindow(parent);
}

static LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_CREATE: {
        g_wnd = h;
        g_tab = CreateWindowExW(0, WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TCS_OWNERDRAWFIXED, 10, 10, 740, 520, h, (HMENU)ID_TAB, nullptr, nullptr);
        const wchar_t* tn[] = { L"網卡管理", L"網路方案", L"排程", L"選項", L"說明", L"版權" };
        for (int i = 0; i < 6; i++) { TCITEMW ti{}; ti.mask = TCIF_TEXT; ti.pszText = (LPWSTR)tn[i]; TabCtrl_InsertItem(g_tab, i, &ti); }
        // page 0
        g_list = Mk(0, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_BORDER | WS_TABSTOP, 20, 50, 720, 200, ID_LIST);
        ListView_SetExtendedListViewStyle(g_list, LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES);
        const wchar_t* cn[] = { L"名稱", L"類型", L"狀態", L"訊號", L"IPv4", L"下載", L"上傳", L"說明" }; int cw[] = { 110, 50, 70, 150, 125, 95, 95, 170 }; HDC sdc = GetDC(nullptr); double dk = GetDeviceCaps(sdc, LOGPIXELSX) / 96.0; ReleaseDC(nullptr, sdc);   // 欄寬依 DPI 縮放，避免文字被截斷
        for (int i = 0; i < 8; i++) { LVCOLUMNW c{}; c.mask = LVCF_TEXT | LVCF_WIDTH; c.pszText = (LPWSTR)cn[i]; c.cx = (int)(cw[i] * dk); ListView_InsertColumn(g_list, i, &c); }
        Lbl(0, L"套用方案：", 20, 262, 90); Cmb(0, 115, 262, 200, ID_APPLYSEL);
        Btn(0, L"套用方案", 325, 260, 150, ID_BTN_APPLY, RGB(0,120,215));
        Btn(0, L"啟用網卡", 485, 260, 110, ID_BTN_ENABLE, RGB(16,137,62));
        Btn(0, L"停用網卡", 605, 260, 110, ID_BTN_DISABLE, RGB(196,43,28));
        Lbl(0, L"網卡參數：", 20, 298, 100);
        Btn(0, L"重新整理", 130, 300, 110, ID_BTN_REFRESH, RGB(96,96,96));
        { HWND dl = Mk(0, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | WS_BORDER, 20, 342, 720, 178, ID_DETAIL);
          ListView_SetExtendedListViewStyle(dl, LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES);
          LVCOLUMNW c{}; c.mask = LVCF_TEXT | LVCF_WIDTH; c.pszText = (LPWSTR)L"項目"; c.cx = 140; ListView_InsertColumn(dl, 0, &c);
          c.pszText = (LPWSTR)L"內容"; c.cx = 560; ListView_InsertColumn(dl, 1, &c); }
        // page 1
        Lbl(1, L"選擇方案：", 40, 60); Cmb(1, 170, 60, 220, ID_P_SEL);
        Btn(1, L"新增方案", 400, 58, 100, ID_P_ADD, RGB(0,120,215)); Btn(1, L"刪除方案", 510, 58, 100, ID_P_DEL, RGB(196,43,28));
        Lbl(1, L"方案名稱：", 40, 96); Edt(1, 170, 96, 220, ID_P_NAME);
        Mk(1, L"BUTTON", L"使用 DHCP（自動取得）", BS_AUTOCHECKBOX | WS_TABSTOP, 170, 132, 260, 26, ID_P_DHCP);
        Lbl(1, L"IP 位址：", 40, 168); Edt(1, 170, 168, 220, ID_P_IP);
        Lbl(1, L"子網路遮罩：", 40, 204); Edt(1, 170, 204, 220, ID_P_MASK);
        Lbl(1, L"預設閘道：", 40, 240); Edt(1, 170, 240, 220, ID_P_GW);
        Lbl(1, L"慣用 DNS：", 40, 276); Edt(1, 170, 276, 220, ID_P_DNS1);
        Lbl(1, L"其他 DNS：", 40, 312); Edt(1, 170, 312, 220, ID_P_DNS2);
        Btn(1, L"儲存方案", 170, 360, 120, ID_P_SAVE, RGB(16,137,62));
        // page 2
        { HWND sl = Mk(2, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_BORDER | WS_TABSTOP, 20, 50, 720, 170, ID_S_LIST);
          ListView_SetExtendedListViewStyle(sl, LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES);
          const wchar_t* sn[] = { L"啟用", L"動作", L"網卡", L"方案", L"週期", L"時間", L"下次執行（Windows 工作排程器）" }; int sw[] = { 55, 90, 150, 100, 100, 60, 165 };
          for (int i = 0; i < 7; i++) { LVCOLUMNW c{}; c.mask = LVCF_TEXT | LVCF_WIDTH; c.pszText = (LPWSTR)sn[i]; c.cx = sw[i]; ListView_InsertColumn(sl, i, &c); } }
        Lbl(2, L"動作：", 20, 236, 60); Cmb(2, 80, 236, 130, ID_S_ACT);
        Lbl(2, L"網卡：", 225, 236, 60); Cmb(2, 285, 236, 230, ID_S_NIC);
        Lbl(2, L"方案：", 530, 236, 60); Cmb(2, 590, 236, 150, ID_S_PROF);
        Lbl(2, L"週期：", 20, 276, 60); Cmb(2, 80, 276, 100, ID_S_MODE);
        Lbl(2, L"星期：", 200, 276, 60); Cmb(2, 260, 276, 100, ID_S_DAY);
        Lbl(2, L"時間：", 380, 276, 60); Edt(2, 440, 276, 45, ID_S_HH); Lbl(2, L":", 490, 276, 10); Edt(2, 505, 276, 45, ID_S_MM);
        Mk(2, L"BUTTON", L"啟用此排程", BS_AUTOCHECKBOX | WS_TABSTOP, 580, 278, 160, 26, ID_S_EN);
        Btn(2, L"確定新增", 20, 322, 110, ID_S_ADD, RGB(16,137,62));
        Btn(2, L"確定修改", 140, 322, 110, ID_S_UPD, RGB(202,80,16));
        Btn(2, L"刪除", 260, 322, 110, ID_S_DEL, RGB(196,43,28));
        Mk(2, L"STATIC", L"排程交由 Windows 工作排程器執行（工作名稱 \\NicSwitch\\Sched_編號），程式不需常駐；電腦睡眠或關機而錯過時，會在開機或喚醒後補跑。", SS_LEFT, 20, 370, 720, 50, 0);
        // page 3
        Mk(3, L"BUTTON", L"隨 Windows 開機自動啟動（啟動後隱藏至系統匣）", BS_AUTOCHECKBOX | WS_TABSTOP, 40, 60, 500, 26, ID_O_AUTO);
        Lbl(3, (L"版本：" + wstring(APP_VER)).c_str(), 40, 110, 400);
        { HWND lg = Mk(3, L"STATIC", L"", SS_ICON, 40, 150, 128, 128, 0);
          SendMessageW(lg, STM_SETICON, (WPARAM)(HICON)LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1), IMAGE_ICON, 128, 128, 0), 0); }
        // page 5：版權（標籤深褐色、內容黑色；授權說明固定兩行）
        Mk(5, L"STATIC", L"授權說明：", SS_LEFT, 40, 54, 92, 26, 0);
        g_cpText.push_back(Mk(5, L"SysLink", L"凡用於推廣 <a href=\"https://web.ija.one\">https://web.ija.one</a> 者，形式不限，", WS_TABSTOP, 134, 54, 600, 26, 990));   // 可點擊的連結
        g_cpText.push_back(Mk(5, L"STATIC", L"所有檔案皆可自由使用、修改與散佈。", SS_LEFT, 134, 76, 600, 26, 0));   // 固定折行
        Mk(5, L"STATIC", L"專案網址：", SS_LEFT, 40, 118, 92, 26, 0);
        g_cpText.push_back(Mk(5, L"SysLink", L"<a href=\"https://github.com/mybobtw\">https://github.com/mybobtw</a>", WS_TABSTOP, 134, 118, 600, 26, 991));
        if (HBITMAP lb = LoadLogo()) {   // 右下角標誌
            BITMAP bi; GetObjectW(lb, sizeof bi, &bi);
            HWND lg = Mk(5, L"STATIC", L"", SS_BITMAP | SS_CENTERIMAGE, 740 - bi.bmWidth - 30, 500 - bi.bmHeight - 20, bi.bmWidth, bi.bmHeight, 0);
            SendMessageW(lg, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)lb); }
        { HWND hl = Mk(4, WC_LISTVIEWW, L"", LVS_REPORT | LVS_SINGLESEL | WS_BORDER, 20, 50, 720, 460, ID_HELP);
          ListView_SetExtendedListViewStyle(hl, LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES);
          LVCOLUMNW c{}; c.mask = LVCF_TEXT | LVCF_WIDTH; c.pszText = (LPWSTR)L"項目"; c.cx = 150; ListView_InsertColumn(hl, 0, &c);
          c.pszText = (LPWSTR)L"說明"; c.cx = 550; ListView_InsertColumn(hl, 1, &c);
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
            { L"連接 Wi-Fi", L"雙擊無線網卡：掃描附近網路並連線；已儲存的免密碼，新網路輸入密碼" },
            { L"Wi-Fi 狀態", L"已連線（綠）、已儲存（藍）、未儲存（橘，第一次連線）" },
            { L"流量欄", L"下載（綠）、上傳（藍）每秒更新，長條為對數刻度" },
            { L"系統匣燈號", L"圖示底部左格＝下載、右格＝上傳；有流量時閃爍，滑鼠移上去看總速度" },
            { L"排序", L"點欄位標題排序，再點一次切換遞增／遞減" },
            { L"自動更新", L"清單每 3 秒更新；插拔網卡會自動反映" },
            { L"網卡清單", L"與 Windows「網路連線」資料夾一致" },
            { L"排程", L"由 Windows 工作排程器執行（\\NicSwitch\\Sched_編號），程式不需常駐" },
            { L"排程動作", L"套用方案、啟用網卡、停用網卡；可建立多筆，每日或每週" },
            { L"錯過排程", L"睡眠或關機而錯過時，開機或喚醒後補跑；結果記於 nic-switch_x64.log" },
            { L"設定檔", L"與 exe 同資料夾的 nic-switch_x64.xml" } };
          for (int r = 0; r < (int)(sizeof rows / sizeof rows[0]); r++) { LVITEMW it{}; it.mask = LVIF_TEXT; it.iItem = r; it.pszText = (LPWSTR)rows[r][0]; ListView_InsertItem(hl, &it);
              ListView_SetItemText(hl, r, 1, (LPWSTR)rows[r][1]); } }
        g_status = Mk(-1, L"STATIC", L"就緒", SS_LEFT | WS_VISIBLE, 10, 536, 740, 24, ID_STATUS);
        AddItems(ID_S_ACT, { L"套用方案", L"啟用網卡", L"停用網卡" });
        AddItems(ID_S_MODE, { L"每日", L"每週" });
        AddItems(ID_S_DAY, { L"週日", L"週一", L"週二", L"週三", L"週四", L"週五", L"週六" });
        RefreshProfCombos();
        SendMessageW(H(ID_P_SEL), CB_SETCURSEL, 0, 0); LoadProfUi();
        SendMessageW(H(ID_S_ACT), CB_SETCURSEL, 0, 0); SendMessageW(H(ID_S_MODE), CB_SETCURSEL, 0, 0); SendMessageW(H(ID_S_DAY), CB_SETCURSEL, 1, 0);
        SendMessageW(H(ID_S_EN), BM_SETCHECK, BST_CHECKED, 0); SetWindowTextW(H(ID_S_HH), L"8"); SetWindowTextW(H(ID_S_MM), L"0");
        SendMessageW(H(ID_O_AUTO), BM_SETCHECK, AutoGet(), 0);
        EnableWindow(H(ID_S_DAY), FALSE);
        EnumChildWindows(h, [](HWND c, LPARAM) -> BOOL { SendMessageW(c, WM_SETFONT, (WPARAM)g_font, TRUE); return TRUE; }, 0);
        for (auto& c : g_ctl) if (c.second == 5) SendMessageW(c.first, WM_SETFONT, (WPARAM)g_fontBig, TRUE);   // 版權頁字型加大一級（16px）
        RefreshNics(true); RefreshSchedList(); ShowPage(0);
        g_nid = { sizeof g_nid }; g_nid.hWnd = h; g_nid.uID = 1; g_nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        g_nid.uCallbackMessage = WM_TRAY; g_nid.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1)); wcscpy_s(g_nid.szTip, L"Nic Switch");
        Shell_NotifyIconW(NIM_ADD, &g_nid);
        SetTimer(h, ID_TM_POLL, 3000, nullptr); SetTimer(h, ID_TM_TRAF, 1000, nullptr); SetTimer(h, ID_TM_BLINK, 300, nullptr);
        return 0; }
    case WM_NOTIFY: {
        NMHDR* nh = (NMHDR*)l;
        if ((nh->idFrom == 990 || nh->idFrom == 991) && (nh->code == NM_CLICK || nh->code == NM_RETURN)) {   // 版權頁連結：開啟預設瀏覽器
            ShellExecuteW(h, L"open", ((NMLINK*)l)->item.szUrl, nullptr, nullptr, SW_SHOWNORMAL); return 0; }
        if (nh->idFrom == ID_DETAIL && nh->code == NM_CUSTOMDRAW) {   // 加深列與欄隔線
            auto cd = (NMLVCUSTOMDRAW*)l;
            if (cd->nmcd.dwDrawStage == CDDS_PREPAINT) return CDRF_NOTIFYITEMDRAW;
            if (cd->nmcd.dwDrawStage == CDDS_ITEMPREPAINT) return CDRF_NOTIFYPOSTPAINT;
            if (cd->nmcd.dwDrawStage == CDDS_ITEMPOSTPAINT) {
                RECT rc; ListView_GetItemRect(nh->hwndFrom, (int)cd->nmcd.dwItemSpec, &rc, LVIR_BOUNDS);
                { wchar_t kt[64] = L"", vt[128] = L""; int row = (int)cd->nmcd.dwItemSpec, ns = ListView_GetNextItem(g_list, -1, LVNI_SELECTED);
                  ListView_GetItemText(nh->hwndFrom, row, 0, kt, 64); ListView_GetItemText(nh->hwndFrom, row, 1, vt, 128);
                  if (wcscmp(kt, L"訊號強度") == 0 && ns >= 0 && ns < (int)g_nics.size() && g_nics[ns].sigLevel > 0) {   // 無線訊號：三角形＋文字畫在內容欄
                      RECT vr = rc; vr.left += ListView_GetColumnWidth(nh->hwndFrom, 0); vr.bottom -= 1; FillRect(cd->nmcd.hdc, &vr, GetSysColorBrush(COLOR_WINDOW));
                      DrawSig(cd->nmcd.hdc, vr, g_nics[ns].sigLevel, vt); } }
                HPEN pn = CreatePen(PS_SOLID, 1, RGB(120,120,120)); HGDIOBJ old = SelectObject(cd->nmcd.hdc, pn);
                int cx = ListView_GetColumnWidth(nh->hwndFrom, 0);
                MoveToEx(cd->nmcd.hdc, rc.left, rc.bottom - 1, nullptr); LineTo(cd->nmcd.hdc, rc.right, rc.bottom - 1);
                MoveToEx(cd->nmcd.hdc, rc.left + cx - 1, rc.top, nullptr); LineTo(cd->nmcd.hdc, rc.left + cx - 1, rc.bottom);
                SelectObject(cd->nmcd.hdc, old); DeleteObject(pn);
            }
            return CDRF_DODEFAULT;
        }
        if (nh->idFrom == ID_LIST && nh->code == NM_CUSTOMDRAW) {
            auto cd = (NMLVCUSTOMDRAW*)l;
            if (cd->nmcd.dwDrawStage == CDDS_PREPAINT) return CDRF_NOTIFYITEMDRAW;
            if (cd->nmcd.dwDrawStage == CDDS_ITEMPREPAINT) return CDRF_NOTIFYSUBITEMDRAW;
            if (cd->nmcd.dwDrawStage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) && cd->iSubItem == 3 && cd->nmcd.dwItemSpec < g_nics.size()) {   // 清單只顯示文字（三角形在網卡參數表）
                int lv = g_nics[cd->nmcd.dwItemSpec].sigLevel;
                cd->clrText = lv == 1 ? RGB(0,140,40) : lv == 2 ? RGB(215,110,0) : RGB(200,30,30);
                return CDRF_NEWFONT;
            }
            if (cd->nmcd.dwDrawStage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) && (cd->iSubItem == 5 || cd->iSubItem == 6) && cd->nmcd.dwItemSpec < g_nics.size()) {
                const Traf* tp = TrafOf(g_nics[cd->nmcd.dwItemSpec]); HDC dc = cd->nmcd.hdc; bool dn = cd->iSubItem == 5;
                RECT rc; ListView_GetSubItemRect(g_list, (int)cd->nmcd.dwItemSpec, cd->iSubItem, LVIR_BOUNDS, &rc); rc.right -= 1; rc.bottom -= 1;
                bool sel = (ListView_GetItemState(g_list, (int)cd->nmcd.dwItemSpec, LVIS_SELECTED) & LVIS_SELECTED) != 0;
                HBRUSH bg = CreateSolidBrush(sel ? RGB(229,229,229) : RGB(255,255,255)); FillRect(dc, &rc, bg); DeleteObject(bg);
                if (tp) {
                    double bps = dn ? tp->down : tp->up, fr = log10(1 + bps) / 8.1; if (fr > 1) fr = 1;   // 對數刻度，滿格約 1 Gbps
                    RECT br = rc; br.top += 3; br.bottom -= 3; br.right = br.left + (LONG)((rc.right - rc.left) * fr);
                    HBRUSH b = CreateSolidBrush(dn ? RGB(160,215,170) : RGB(160,195,240)); FillRect(dc, &br, b); DeleteObject(b);
                    RECT tr = rc; tr.left += 4; SetBkMode(dc, TRANSPARENT); SetTextColor(dc, dn ? RGB(0,110,30) : RGB(0,70,160));
                    wstring t = FmtRate(bps); DrawTextW(dc, t.c_str(), -1, &tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
                return CDRF_SKIPDEFAULT;
            }
            if (cd->nmcd.dwDrawStage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) && cd->iSubItem == 2 && cd->nmcd.dwItemSpec < g_nics.size()) {
                const wstring& st = g_nics[cd->nmcd.dwItemSpec].status;
                cd->clrText = st == L"已連線" ? RGB(0,140,40) : st == L"未連線" ? RGB(215,110,0) : RGB(120,120,120);
                return CDRF_NEWFONT;
            }
            if (cd->nmcd.dwDrawStage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM)) { cd->clrText = GetSysColor(COLOR_WINDOWTEXT); return CDRF_NEWFONT; }   // 其他欄用一般顏色（clrText 會沿用上一欄，須重設）
            return CDRF_DODEFAULT;
        }
        if (nh->idFrom == ID_TAB && nh->code == TCN_SELCHANGE) ShowPage(TabCtrl_GetCurSel(g_tab));
        else if (nh->idFrom == ID_LIST && nh->code == LVN_COLUMNCLICK) {
            int c = ((NMLISTVIEW*)l)->iSubItem; if (c == g_sortCol) g_sortAsc = !g_sortAsc; else { g_sortCol = c; g_sortAsc = true; }
            int sel = SelNic(); wstring keep = (sel >= 0 && sel < (int)g_nics.size()) ? g_nics[sel].name : L"";
            SortNics(); Repopulate(keep);
            HWND hd = ListView_GetHeader(g_list);
            for (int i = 0; i < 8; i++) { HDITEMW hi{}; hi.mask = HDI_FORMAT; Header_GetItem(hd, i, &hi); hi.fmt &= ~(HDF_SORTUP | HDF_SORTDOWN);
                if (i == g_sortCol) hi.fmt |= g_sortAsc ? HDF_SORTUP : HDF_SORTDOWN; Header_SetItem(hd, i, &hi); }
        }
        else if (nh->idFrom == ID_S_LIST && nh->code == LVN_ITEMCHANGED && (((NMLISTVIEW*)l)->uChanged & LVIF_STATE) && (((NMLISTVIEW*)l)->uNewState & LVIS_SELECTED)) LoadSchedUi();
        else if (nh->idFrom == ID_LIST && nh->code == NM_DBLCLK) {
            int i = SelNic(); if (i >= 0 && i < (int)g_nics.size()) { Nic n = g_nics[i];
                if (n.type != L"無線" || n.guid.empty()) SetStatus(L"雙擊連線僅適用於無線網卡");
                else if (n.status == L"已停用") SetStatus(L"無線網卡已停用，請先按「啟用網卡」");
                else ShowWifiDialog(h, n); }
        }
        else if (nh->idFrom == ID_LIST && nh->code == LVN_ITEMCHANGED && (((NMLISTVIEW*)l)->uChanged & LVIF_STATE)) ShowDetail();
        return 0; }
    case WM_DRAWITEM: {
        auto d = (DRAWITEMSTRUCT*)l;
        if (d->CtlType == ODT_TAB) {
            wchar_t t[32]; TCITEMW ti{}; ti.mask = TCIF_TEXT; ti.pszText = t; ti.cchTextMax = 32; TabCtrl_GetItem(g_tab, d->itemID, &ti);
            COLORREF c = g_tabClr[d->itemID % 6]; bool sel = (d->itemState & ODS_SELECTED) != 0;
            if (!sel) c = RGB((GetRValue(c) + 255 * 2) / 3, (GetGValue(c) + 255 * 2) / 3, (GetBValue(c) + 255 * 2) / 3);
            HBRUSH b = CreateSolidBrush(c); FillRect(d->hDC, &d->rcItem, b); DeleteObject(b);
            SetBkMode(d->hDC, TRANSPARENT); SetTextColor(d->hDC, sel ? RGB(255,255,255) : RGB(30,30,30));
            DrawTextW(d->hDC, t, -1, &d->rcItem, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            return TRUE;
        }
        if (d->CtlType == ODT_BUTTON) { DrawBtn(d); return TRUE; }
        break; }
    case WM_CTLCOLORSTATIC: {
        HDC dc = (HDC)w; SetBkMode(dc, TRANSPARENT);
        bool cp = false; for (HWND x : g_cpText) if (x == (HWND)l) cp = true;
        bool cl = false; for (auto& c : g_ctl) if (c.second == 5 && c.first == (HWND)l) cl = true;   // 版權頁：標籤深褐、內容黑
        SetTextColor(dc, (HWND)l == g_status ? RGB(180,60,0) : cp ? RGB(0,0,0) : cl ? RGB(130,50,20) : RGB(20,60,140));
        return (LRESULT)GetSysColorBrush(COLOR_BTNFACE); }
    case WM_COMMAND: {
        int id = LOWORD(w), ev = HIWORD(w);
        switch (id) {
        case ID_BTN_REFRESH: RefreshNics(true); SetStatus(L"已重新整理"); break;
        case ID_BTN_APPLY: case ID_BTN_ENABLE: case ID_BTN_DISABLE: {
            int s = SelNic(); if (s < 0 || s >= (int)g_nics.size()) { SetStatus(L"請先選取網卡"); break; }
            const wstring nm = g_nics[s].name; wstring r;
            SetCursor(LoadCursorW(nullptr, IDC_WAIT));
            if (id == ID_BTN_APPLY) r = ApplyProfile(nm, CurProf((int)SendMessageW(H(ID_APPLYSEL), CB_GETCURSEL, 0, 0)));
            else { bool en = id == ID_BTN_ENABLE;
                r = RunCmd(L"interface set interface name=\"" + nm + L"\" admin=" + (en ? L"enabled" : L"disabled")) ? L"操作失敗" : (en ? L"已啟用 " : L"已停用 ") + nm; }
            Sleep(800); RefreshNics(true); SetStatus(r); break; }
        case ID_P_SEL: if (ev == CBN_SELCHANGE) LoadProfUi(); break;
        case ID_P_DHCP: if (ev == BN_CLICKED) { bool d = SendMessageW(H(ID_P_DHCP), BM_GETCHECK, 0, 0) == BST_CHECKED;
            for (int i = ID_P_IP; i <= ID_P_DNS2; i++) EnableWindow(H(i), !d); } break;
        case ID_P_ADD: {
            if ((int)g_prof.size() >= MAX_PROF) { SetStatus(L"方案數已達上限 20 組"); break; }
            g_prof.push_back(NewProf((int)g_prof.size() + 1)); SaveAll(); RefreshProfCombos();
            SendMessageW(H(ID_P_SEL), CB_SETCURSEL, g_prof.size() - 1, 0); LoadProfUi(); SetStatus(L"已新增方案（目前 " + std::to_wstring(g_prof.size()) + L" 組）"); break; }
        case ID_P_DEL: {
            int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0);
            if (g_prof.size() <= 1) { SetStatus(L"至少保留一組方案"); break; }
            if (i < 0 || MessageBoxW(h, (L"刪除「" + g_prof[i].name + L"」？").c_str(), L"刪除方案", MB_YESNO | MB_ICONQUESTION) != IDYES) break;
            g_prof.erase(g_prof.begin() + i);
            for (auto& e : g_sch) { if (e.prof == i) e.prof = 0; else if (e.prof > i) e.prof--; }
            SaveAll(); RefreshProfCombos(); LoadProfUi(); RefreshSchedList(); SetStatus(L"已刪除方案"); break; }
        case ID_P_SAVE: {
            int i = (int)SendMessageW(H(ID_P_SEL), CB_GETCURSEL, 0, 0); if (i < 0) break; Prof& p = CurProf(i);
            Prof q = p; q.name = Txt(ID_P_NAME); q.dhcp = SendMessageW(H(ID_P_DHCP), BM_GETCHECK, 0, 0) == BST_CHECKED;
            q.ip = Txt(ID_P_IP); q.mask = Txt(ID_P_MASK); q.gw = Txt(ID_P_GW); q.dns1 = Txt(ID_P_DNS1); q.dns2 = Txt(ID_P_DNS2);
            if (q.name.empty()) q.name = p.name;
            if (!q.dhcp && (!ValidIp(q.ip) || !ValidIp(q.mask) || (!q.gw.empty() && !ValidIp(q.gw)) ||
                (!q.dns1.empty() && !ValidIp(q.dns1)) || (!q.dns2.empty() && !ValidIp(q.dns2)))) { SetStatus(L"IP 格式錯誤，未儲存"); break; }
            p = q; SaveAll(); RefreshProfCombos(); SetStatus(L"方案已儲存"); break; }
        case ID_S_MODE: if (ev == CBN_SELCHANGE) EnableWindow(H(ID_S_DAY), SendMessageW(H(ID_S_MODE), CB_GETCURSEL, 0, 0) == 1); break;
        case ID_S_ACT: if (ev == CBN_SELCHANGE) EnableWindow(H(ID_S_PROF), SendMessageW(H(ID_S_ACT), CB_GETCURSEL, 0, 0) == 0); break;
        case ID_S_ADD: { Sched e; if (!ReadSchedUi(e)) break;
            if (DupSched(e, -1)) { MessageBoxW(h, L"已有相同的排程（動作、網卡、週期、時間都相同），未新增。", L"排程", MB_ICONWARNING); break; }
            e.id = g_nextId++; g_sch.push_back(e); SaveAll();
            bool ok = TaskSync(e); RefreshSchedList(); wstring nx = ok && e.en ? TaskNextRun(e.id) : L"";
            SetStatus(ok ? L"排程已建立" : L"寫入工作排程器失敗");
            MessageBoxW(h, ok ? (L"排程已建立並啟用。\r\n下次執行：" + nx).c_str() : L"已儲存設定，但寫入 Windows 工作排程器失敗（請確認以系統管理員身分執行）。", L"排程", ok ? MB_ICONINFORMATION : MB_ICONWARNING); break; }
        case ID_S_UPD: { int i = SelSch(); if (i < 0 || i >= (int)g_sch.size()) { SetStatus(L"請先選取排程"); break; }
            Sched e = g_sch[i]; if (!ReadSchedUi(e)) break;
            if (DupSched(e, i)) { MessageBoxW(h, L"已有相同的排程（動作、網卡、週期、時間都相同），未修改。", L"排程", MB_ICONWARNING); break; }
            g_sch[i] = e; SaveAll();
            bool ok = TaskSync(e); RefreshSchedList(); ListView_SetItemState(H(ID_S_LIST), i, LVIS_SELECTED, LVIS_SELECTED);
            SetStatus(ok ? L"排程已更新" : L"寫入工作排程器失敗");
            MessageBoxW(h, ok ? L"排程已更新。" : L"已儲存設定，但寫入 Windows 工作排程器失敗。", L"排程", ok ? MB_ICONINFORMATION : MB_ICONWARNING); break; }
        case ID_S_DEL: { int i = SelSch(); if (i < 0 || i >= (int)g_sch.size()) { SetStatus(L"請先選取排程"); break; }
            TaskDelete(g_sch[i].id); g_sch.erase(g_sch.begin() + i); SaveAll(); RefreshSchedList(); SetStatus(L"已刪除排程"); break; }
        case ID_O_AUTO: if (ev == BN_CLICKED) AutoSet(SendMessageW(H(ID_O_AUTO), BM_GETCHECK, 0, 0) == BST_CHECKED); break;
        case ID_TRAY_SHOW: FromTray(); break;
        case ID_TRAY_EXIT: DestroyWindow(h); break;
        }
        return 0; }
    case WM_TIMER:
        if (w == ID_TM_POLL) RefreshNics(false);
        if (w == ID_TM_TRAF) TrafSample();
        if (w == ID_TM_BLINK) { g_ph = !g_ph; TrayIconUpdate(); }

        return 0;
    case WM_TRAY:
        if (l == WM_LBUTTONDBLCLK) FromTray();
        else if (l == WM_RBUTTONUP) {
            HMENU mn = CreatePopupMenu(); AppendMenuW(mn, MF_STRING, ID_TRAY_SHOW, L"顯示"); AppendMenuW(mn, MF_STRING, ID_TRAY_EXIT, L"結束");
            POINT p; GetCursorPos(&p); SetForegroundWindow(h); TrackPopupMenu(mn, TPM_RIGHTBUTTON, p.x, p.y, 0, h, nullptr); DestroyMenu(mn);
        }
        return 0;
    case WM_SIZE: if (w == SIZE_MINIMIZED) ToTray(); return 0;
    case WM_CLOSE:
        if (AnySched()) { ToTray(); return 0; }
        break;
    case WM_DESTROY: Shell_NotifyIconW(NIM_DELETE, &g_nid); PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

int WINAPI wWinMain(HINSTANCE hi, HINSTANCE, PWSTR cmd, int) {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    INITCOMMONCONTROLSEX ic{ sizeof ic, ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES | ICC_LINK_CLASS }; InitCommonControlsEx(&ic);
    wchar_t p[MAX_PATH]; GetModuleFileNameW(nullptr, p, MAX_PATH); g_cfg = p; g_cfg = g_cfg.substr(0, g_cfg.find_last_of(L'\\')) + L"\\nic-switch_x64.xml";
    LoadCfg();
    { int ac = 0; wchar_t** av = CommandLineToArgvW(GetCommandLineW(), &ac); vector<wstring> args;
      for (int i = 1; av && i < ac; i++) args.push_back(av[i]);
      int rc = RunCli(args); if (rc >= 0) { CliFinish(); return rc; }
    }
    CheckEnv();
    g_font = CreateFontW(-14, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, L"Microsoft JhengHei UI");
    g_fontBig = CreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, L"Microsoft JhengHei UI");
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = hi; wc.lpszClassName = L"NicSwitch";
    wc.hbrBackground = GetSysColorBrush(COLOR_BTNFACE); wc.hCursor = LoadCursorW(nullptr, IDC_ARROW); wc.hIcon = LoadIconW(hi, MAKEINTRESOURCEW(1));
    RegisterClassW(&wc);
    RECT r{ 0, 0, 760, 570 }; AdjustWindowRect(&r, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, FALSE);
    HWND w = CreateWindowW(L"NicSwitch", (L"網卡切換工具 " + wstring(APP_VER)).c_str(), WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, nullptr, nullptr, hi, nullptr);
    if (!w) return 1;
    if (!wcsstr(cmd, L"--tray")) ShowWindow(w, SW_SHOW);
    MSG m; while (GetMessageW(&m, nullptr, 0, 0) > 0) { if (!IsDialogMessageW(w, &m)) { TranslateMessage(&m); DispatchMessageW(&m); } }
    return 0;
}
