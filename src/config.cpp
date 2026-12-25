#include "config.h"
#include "net.h"
#include "theme.h"
#include <objbase.h>
#include <algorithm>
#ifdef __INTELLISENSE__
#include "../build/msxml6.tlh"   // 僅供 IntelliSense：#import 於建置時產生的標頭，實際編譯走下方 #import
#else
#import <msxml6.dll> rename_namespace("X")
#endif

vector<Prof> g_prof;
vector<Sched> g_sch;
int g_nextId = 1;
wstring g_cfg;

Prof NewProf(int n) {
    Prof p;
    p.name = L"方案" + std::to_wstring(n);
    p.mask = L"255.255.255.0";
    return p;
}

Prof& CurProf(int i) {
    return g_prof[std::max(0, std::min(i, (int)g_prof.size() - 1))];
}

bool AnySched() {
    for (auto& x : g_sch) if (x.en) return true;
    return false;
}

bool ProfOk(const Prof& q) {
    return q.dhcp || (ValidIp(q.ip) && ValidIp(q.mask) &&
        (q.gw.empty() || ValidIp(q.gw)) &&
        (q.dns1.empty() || ValidIp(q.dns1)) &&
        (q.dns2.empty() || ValidIp(q.dns2)));
}

int ResolveProf(const wstring& s) {
    wchar_t* end = nullptr;
    long v = wcstol(s.c_str(), &end, 10);
    if (!s.empty() && end && !*end && v >= 1 && v <= (long)g_prof.size()) return (int)v - 1;
    for (size_t i = 0; i < g_prof.size(); i++)
        if (_wcsicmp(g_prof[i].name.c_str(), s.c_str()) == 0) return (int)i;
    return -1;
}

static wstring Attr(X::IXMLDOMNodePtr n, const wchar_t* a, const wchar_t* def = L"") {
    if (!n) return def;
    X::IXMLDOMElementPtr e = n;
    _variant_t v = e->getAttribute(a);
    return v.vt == VT_BSTR ? wstring((BSTR)v.bstrVal) : wstring(def);
}

static int AttrI(X::IXMLDOMNodePtr n, const wchar_t* a, int d) {
    wstring s = Attr(n, a, L"");
    return s.empty() ? d : _wtoi(s.c_str());
}

void LoadCfg() {
    g_prof.clear();
    g_sch.clear();
    g_nextId = 1;
    for (int i = 1; i <= 5; i++) g_prof.push_back(NewProf(i));   // 預設五組

    X::IXMLDOMDocument2Ptr d;
    if (FAILED(d.CreateInstance(__uuidof(X::DOMDocument60)))) return;
    d->async = VARIANT_FALSE;
    if (d->load(_variant_t(g_cfg.c_str())) != VARIANT_TRUE) return;

    wstring th = Attr(d->selectSingleNode(L"/Config/Theme"), L"name");
    for (int i = 0; i < THEME_N; i++) if (th == THEMES[i].name) g_theme = i;

    X::IXMLDOMNodeListPtr pl = d->selectNodes(L"/Config/Profiles/Profile");
    if (pl && pl->length > 0) {
        g_prof.clear();
        for (long i = 0; i < pl->length && i < MAX_PROF; i++) {
            X::IXMLDOMNodePtr n = pl->item[i];
            Prof p = NewProf(i + 1);
            p.name = Attr(n, L"name", p.name.c_str());
            p.dhcp = AttrI(n, L"dhcp", 1) != 0;
            p.ip = Attr(n, L"ip");
            p.mask = Attr(n, L"mask", L"255.255.255.0");
            p.gw = Attr(n, L"gateway");
            p.dns1 = Attr(n, L"dns1");
            p.dns2 = Attr(n, L"dns2");
            g_prof.push_back(p);
        }
    }

    X::IXMLDOMNodePtr root = d->selectSingleNode(L"/Config/Schedules");
    g_nextId = AttrI(root, L"nextId", 1);
    X::IXMLDOMNodeListPtr sl = d->selectNodes(L"/Config/Schedules/Schedule");
    for (long i = 0; sl && i < sl->length; i++) {
        X::IXMLDOMNodePtr n = sl->item[i];
        Sched x;
        x.id = AttrI(n, L"id", 0);
        if (x.id <= 0) continue;
        x.en = AttrI(n, L"enabled", 1) != 0;
        x.action = AttrI(n, L"action", 0);
        x.nic = Attr(n, L"nic");
        x.prof = AttrI(n, L"profile", 0);
        x.mode = AttrI(n, L"mode", 0);
        x.day = AttrI(n, L"day", 1);
        x.hh = AttrI(n, L"hour", 8);
        x.mm = AttrI(n, L"minute", 0);
        if (x.prof < 0 || x.prof >= (int)g_prof.size()) x.prof = 0;
        g_sch.push_back(x);
        if (x.id >= g_nextId) g_nextId = x.id + 1;
    }
}

bool SaveAll() {
    wstring x = L"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Config>\r\n";
    x += L"  <Theme name=\"" + Esc(T().name) + L"\"/>\r\n  <Profiles>\r\n";
    for (int i = 0; i < (int)g_prof.size(); i++) {
        Prof& p = g_prof[i];
        x += L"    <Profile id=\"" + std::to_wstring(i + 1) + L"\" name=\"" + Esc(p.name) +
             L"\" dhcp=\"" + (p.dhcp ? L"1" : L"0") + L"\" ip=\"" + Esc(p.ip) +
             L"\" mask=\"" + Esc(p.mask) + L"\" gateway=\"" + Esc(p.gw) +
             L"\" dns1=\"" + Esc(p.dns1) + L"\" dns2=\"" + Esc(p.dns2) + L"\"/>\r\n";
    }
    x += L"  </Profiles>\r\n  <Schedules nextId=\"" + std::to_wstring(g_nextId) + L"\">\r\n";
    for (auto& e : g_sch) {
        x += L"    <Schedule id=\"" + std::to_wstring(e.id) + L"\" enabled=\"" + (e.en ? L"1" : L"0") +
             L"\" action=\"" + std::to_wstring(e.action) + L"\" nic=\"" + Esc(e.nic) +
             L"\" profile=\"" + std::to_wstring(e.prof) + L"\" mode=\"" + std::to_wstring(e.mode) +
             L"\" day=\"" + std::to_wstring(e.day) + L"\" hour=\"" + std::to_wstring(e.hh) +
             L"\" minute=\"" + std::to_wstring(e.mm) + L"\"/>\r\n";
    }
    x += L"  </Schedules>\r\n</Config>\r\n";

    int n = WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), nullptr, 0, nullptr, nullptr);
    std::string u(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), &u[0], n, nullptr, nullptr);

    // 原子寫入：先寫入暫存檔再取代原檔，避免寫入中斷造成設定檔損毀
    wstring tmp = g_cfg + L".tmp";
    HANDLE f = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f != INVALID_HANDLE_VALUE) {
        DWORD w = 0;
        BOOL ok = WriteFile(f, u.data(), (DWORD)u.size(), &w, nullptr) && w == (DWORD)u.size();
        FlushFileBuffers(f);
        CloseHandle(f);
        if (ok && MoveFileExW(tmp.c_str(), g_cfg.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
            return true;
        DeleteFileW(tmp.c_str());
    }
    // 備援：直接覆寫
    f = CreateFileW(g_cfg.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD w = 0;
    BOOL ok = WriteFile(f, u.data(), (DWORD)u.size(), &w, nullptr) && w == (DWORD)u.size();
    CloseHandle(f);
    return ok != FALSE;
}

// 只更新佈景主題：就地修改既有 XML，不以記憶體內容覆寫整個設定檔（避免蓋掉 CLI 新增的資料或損毀的檔案）
bool SaveTheme() {
    if (GetFileAttributesW(g_cfg.c_str()) == INVALID_FILE_ATTRIBUTES) return SaveAll();
    try {
        X::IXMLDOMDocument2Ptr d;
        if (FAILED(d.CreateInstance(__uuidof(X::DOMDocument60)))) return false;
        d->async = VARIANT_FALSE;
        d->preserveWhiteSpace = VARIANT_TRUE;
        if (d->load(_variant_t(g_cfg.c_str())) != VARIANT_TRUE) return false;
        X::IXMLDOMNodePtr root = d->selectSingleNode(L"/Config");
        if (!root) return false;
        X::IXMLDOMNodePtr n = d->selectSingleNode(L"/Config/Theme");
        if (!n) n = root->appendChild(d->createElement(L"Theme"));
        X::IXMLDOMElementPtr e = n;
        e->setAttribute(L"name", _variant_t(T().name));
        d->save(_variant_t(g_cfg.c_str()));
        return true;
    } catch (const _com_error&) {
        return false;
    }
}

static const wchar_t* RUNKEY = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";

bool AutoGet() {
    return RegGetValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch", RRF_RT_REG_SZ, nullptr, nullptr, nullptr) == ERROR_SUCCESS;
}

void AutoSet(bool on) {
    if (on) {
        wchar_t p[MAX_PATH];
        GetModuleFileNameW(nullptr, p, MAX_PATH);
        wstring v = L"\"" + wstring(p) + L"\" --tray";
        RegSetKeyValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch", REG_SZ, v.c_str(), (DWORD)((v.size() + 1) * 2));
    } else {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, RUNKEY, L"NicSwitch");
    }
}

void AppendLog(const wstring& m) {
    wstring f = g_cfg.substr(0, g_cfg.find_last_of(L'\\')) + L"\\nic-switch_x64.log";
    SYSTEMTIME t;
    GetLocalTime(&t);
    wchar_t ts[40];
    wsprintfW(ts, L"%04d-%02d-%02d %02d:%02d:%02d ", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    wstring x = wstring(ts) + m + L"\r\n";
    int n = WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), nullptr, 0, nullptr, nullptr);
    std::string u(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, x.c_str(), (int)x.size(), &u[0], n, nullptr, nullptr);
    HANDLE h = CreateFileW(f.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ, nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h != INVALID_HANDLE_VALUE) {
        DWORD w;
        WriteFile(h, u.data(), (DWORD)u.size(), &w, nullptr);
        CloseHandle(h);
    }
}
