#include "net.h"
#include <objbase.h>
#include <wbemidl.h>
#include <algorithm>

vector<Nic> g_nics;
std::map<wstring, Traf> g_traf;

wstring Esc(const wstring& v) {
    wstring o;
    for (wchar_t c : v) {
        if (c == L'&') o += L"&amp;";
        else if (c == L'<') o += L"&lt;";
        else if (c == L'>') o += L"&gt;";
        else if (c == L'"') o += L"&quot;";
        else o += c;
    }
    return o;
}

wstring Utf8W(const char* b, int n) {
    if (n <= 0) return L"";
    int w = MultiByteToWideChar(CP_UTF8, 0, b, n, nullptr, 0);
    wstring u(w, 0);
    MultiByteToWideChar(CP_UTF8, 0, b, n, &u[0], w);
    return u;
}

bool ValidIp(const wstring& s) {
    in_addr a;
    return InetPtonW(AF_INET, s.c_str(), &a) == 1;
}

wstring FmtRate(double b) {
    wchar_t t[40];
    if (b < 1024) swprintf_s(t, L"%.0f B/s", b);
    else if (b < 1048576) swprintf_s(t, L"%.1f KB/s", b / 1024);
    else swprintf_s(t, L"%.2f MB/s", b / 1048576);
    return t;
}

wstring SysExe(const wchar_t* n) {
    wchar_t sys[MAX_PATH];
    GetSystemDirectoryW(sys, MAX_PATH);
    return wstring(sys) + L"\\" + n;
}

int RunExe(const wstring& exe, const wstring& args) {
    wstring cmd = L"\"" + exe + L"\" " + args;
    STARTUPINFOW si{ sizeof si };
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi))
        return -1;
    WaitForSingleObject(pi.hProcess, 60000);
    DWORD ec = 1;
    GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return (int)ec;
}

int RunCmd(const wstring& args) {
    return RunExe(SysExe(L"netsh.exe"), args);
}

wstring SetNicAdmin(const wstring& nic, bool en, int* outEc) {
    if (nic.find(L'"') != wstring::npos) {
        if (outEc) *outEc = 1;
        return L"網卡名稱含不支援字元";
    }
    int rc = RunCmd(L"interface set interface name=\"" + nic + L"\" admin=" + (en ? L"enabled" : L"disabled"));
    if (outEc) *outEc = rc;
    return rc ? L"操作失敗（請確認以系統管理員身分執行）" : (en ? L"已啟用 " : L"已停用 ") + nic;
}

void CheckEnv() {
    wstring msg;
    if (GetFileAttributesW(SysExe(L"netsh.exe").c_str()) == INVALID_FILE_ATTRIBUTES)
        msg += L"缺少 netsh.exe。請以系統管理員開啟「命令提示字元」執行：\r\nsfc /scannow\r\n\r\n";
    if (GetFileAttributesW(SysExe(L"schtasks.exe").c_str()) == INVALID_FILE_ATTRIBUTES)
        msg += L"缺少 schtasks.exe（排程功能需要）。請以系統管理員開啟「命令提示字元」執行：\r\nsfc /scannow\r\n\r\n";

    HANDLE t = nullptr;
    TOKEN_ELEVATION te{};
    DWORD n = 0;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t)) {
        GetTokenInformation(t, TokenElevation, &te, sizeof te, &n);
        CloseHandle(t);
    }
    if (!te.TokenIsElevated) {
        wchar_t p[MAX_PATH];
        GetModuleFileNameW(nullptr, p, MAX_PATH);
        msg += L"未以系統管理員身分執行，無法變更網卡。請在程式上按右鍵選「以系統管理員身分執行」，\r\n"
               L"或以系統管理員開啟「命令提示字元」執行：\r\nstart /wait \"\" \"" + wstring(p) + L"\"\r\n\r\n";
    }

    if (HMODULE hm = LoadLibraryW(L"iphlpapi.dll")) FreeLibrary(hm);
    else msg += L"缺少 iphlpapi.dll。請執行：\r\nsfc /scannow\r\n\r\n";

    if (HMODULE hm = LoadLibraryW(L"wlanapi.dll")) FreeLibrary(hm);
    else msg += L"缺少 wlanapi.dll（Wi-Fi 功能需要）。請執行：\r\nsfc /scannow\r\n\r\n";

    // 測試 WMI 連線（列出網卡需要）
    bool wmiOk = false;
    IWbemLocator* loc = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_WbemLocator, nullptr, CLSCTX_INPROC_SERVER, IID_IWbemLocator, (void**)&loc))) {
        IWbemServices* svc = nullptr;
        BSTR ns = SysAllocString(L"ROOT\\CIMV2");
        if (SUCCEEDED(loc->ConnectServer(ns, nullptr, nullptr, nullptr, 0, nullptr, nullptr, &svc))) {
            wmiOk = true;
            svc->Release();
        }
        SysFreeString(ns);
        loc->Release();
    }
    if (!wmiOk) {
        msg += L"無法連線至 WMI 服務（ROOT\\CIMV2），將無法列出網卡。請以系統管理員執行：\r\n"
               L"net start winmgmt\r\nwinmgmt /verifyrepository\r\n";
    }

    if (!msg.empty()) MessageBoxW(nullptr, msg.c_str(), L"環境檢查", MB_ICONWARNING);
}

static wstring SaStr(SOCKET_ADDRESS& a) {
    wchar_t b[64] = L"";
    if (a.lpSockaddr && a.lpSockaddr->sa_family == AF_INET)
        InetNtopW(AF_INET, &((sockaddr_in*)a.lpSockaddr)->sin_addr, b, 64);
    return b;
}

std::map<wstring, Info> IpMap() {
    std::map<wstring, Info> m;
    ULONG len = 32768;
    vector<BYTE> buf;
    ULONG r;
    ULONG fl = GAA_FLAG_INCLUDE_ALL_INTERFACES | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS;
    do {
        buf.resize(len);
        r = GetAdaptersAddresses(AF_INET, fl, nullptr, (PIP_ADAPTER_ADDRESSES)buf.data(), &len);
    } while (r == ERROR_BUFFER_OVERFLOW);
    if (r != NO_ERROR) return m;

    for (auto a = (PIP_ADAPTER_ADDRESSES)buf.data(); a; a = a->Next) {
        Info in;
        wstring d = L"說明：" + wstring(a->Description) + L"\r\n";
        wchar_t t[64] = L"";
        for (DWORD i = 0; i < a->PhysicalAddressLength && i < 20; i++)
            wsprintfW(t + i * 3, L"%02X%s", a->PhysicalAddress[i], i + 1 < a->PhysicalAddressLength ? L"-" : L"");
        d += L"MAC：" + wstring(t) + L"\r\n";
        bool dh = (a->Flags & IP_ADAPTER_DHCP_ENABLED) != 0;
        d += wstring(L"DHCP：") + (dh ? L"已啟用" : L"未啟用");
        if (dh && a->Dhcpv4Server.lpSockaddr) d += L"（伺服器 " + SaStr(a->Dhcpv4Server) + L"）";
        d += L"\r\n";
        for (auto u = a->FirstUnicastAddress; u; u = u->Next) {
            wstring ip = SaStr(u->Address);
            if (ip.empty()) continue;
            in.ip += (in.ip.empty() ? L"" : L", ") + ip;   // 多組 IPv4 全部顯示
            ULONG mk = u->OnLinkPrefixLength ? htonl(0xFFFFFFFFu << (32 - u->OnLinkPrefixLength)) : 0;
            wchar_t ms[32];
            InetNtopW(AF_INET, &mk, ms, 32);
            d += L"IPv4 位址：" + ip + L"\r\n子網路遮罩：" + ms + L"\r\n";
        }
        d += L"預設閘道：";
        for (auto g = a->FirstGatewayAddress; g; g = g->Next) d += SaStr(g->Address) + L" ";
        d += L"\r\nDNS 伺服器：";
        for (auto s2 = a->FirstDnsServerAddress; s2; s2 = s2->Next) d += SaStr(s2->Address) + L" ";
        d += L"\r\nDNS 尾碼：" + wstring(a->DnsSuffix ? a->DnsSuffix : L"") + L"\r\n";
        if (a->TransmitLinkSpeed && a->TransmitLinkSpeed != (ULONG64)-1)
            d += L"連線速度：" + std::to_wstring(a->TransmitLinkSpeed / 1000000) + L" Mbps\r\n";
        d += L"MTU：" + std::to_wstring(a->Mtu) + L"\r\n介面索引：" + std::to_wstring(a->IfIndex);
        in.detail = d;
        m[a->FriendlyName] = in;
    }
    return m;
}

// 無線網卡：GUID -> 連線訊號品質 (0-100，未連線為 -1) 與 SSID
std::map<wstring, Wlan> WlanInfo() {
    std::map<wstring, Wlan> m;
    HANDLE h;
    DWORD ver;
    if (WlanOpenHandle(2, nullptr, &ver, &h) != ERROR_SUCCESS) return m;
    PWLAN_INTERFACE_INFO_LIST L = nullptr;
    if (WlanEnumInterfaces(h, nullptr, &L) == ERROR_SUCCESS) {
        for (DWORD i = 0; i < L->dwNumberOfItems; i++) {
            WLAN_INTERFACE_INFO& f = L->InterfaceInfo[i];
            wchar_t g[64];
            StringFromGUID2(f.InterfaceGuid, g, 64);
            Wlan w{ -1, L"" };
            if (f.isState == wlan_interface_state_connected) {
                PWLAN_CONNECTION_ATTRIBUTES a = nullptr;
                DWORD sz = 0;
                if (WlanQueryInterface(h, &f.InterfaceGuid, wlan_intf_opcode_current_connection, nullptr, &sz, (PVOID*)&a, nullptr) == ERROR_SUCCESS) {
                    w.pct = (int)a->wlanAssociationAttributes.wlanSignalQuality;
                    auto& ss = a->wlanAssociationAttributes.dot11Ssid;
                    w.ssid = Utf8W((char*)ss.ucSSID, (int)ss.uSSIDLength);
                    WlanFreeMemory(a);
                }
            }
            m[g] = w;
        }
        WlanFreeMemory(L);
    }
    WlanCloseHandle(h, nullptr);
    return m;
}

int SigLevelOf(int pct) { return pct >= 70 ? 1 : pct >= 40 ? 2 : 3; }

wstring SigTextOf(int pct) {
    static const wchar_t* t[] = { L"", L"優", L"良", L"劣" };
    return wstring(t[SigLevelOf(pct)]) + L" (" + std::to_wstring(pct) + L"%)";
}

wstring SecTextOf(const WNet& w) {
    if (!w.secured) return L"開放";
    switch (w.auth) {
    case DOT11_AUTH_ALGO_RSNA_PSK: return L"WPA2-個人";
    case DOT11_AUTH_ALGO_WPA3_SAE: return L"WPA3-個人";
    case DOT11_AUTH_ALGO_RSNA:     return L"WPA2-企業";
    case DOT11_AUTH_ALGO_WPA:      return L"WPA-企業";
    case DOT11_AUTH_ALGO_WPA_PSK:  return L"WPA-個人";
    default:                       return L"加密";
    }
}

bool WlanOpenFor(const wstring& guidStr, HANDLE& h, GUID& g) {
    DWORD v;
    h = nullptr;
    if (CLSIDFromString(guidStr.c_str(), &g) != S_OK) return false;
    return WlanOpenHandle(2, nullptr, &v, &h) == ERROR_SUCCESS;
}

void WlanRescan(HANDLE h, const GUID& g) {
    WlanScan(h, &g, nullptr, nullptr, nullptr);
}

vector<WNet> WlanNetworks(HANDLE h, const GUID& g) {
    vector<WNet> out;
    PWLAN_AVAILABLE_NETWORK_LIST L = nullptr;
    if (WlanGetAvailableNetworkList(h, &g, 0, nullptr, &L) != ERROR_SUCCESS) return out;
    for (DWORD i = 0; i < L->dwNumberOfItems; i++) {
        WLAN_AVAILABLE_NETWORK& a = L->Network[i];
        if (a.dot11Ssid.uSSIDLength == 0) continue;
        WNet w;
        w.ssid = Utf8W((char*)a.dot11Ssid.ucSSID, (int)a.dot11Ssid.uSSIDLength);
        w.pct = (int)a.wlanSignalQuality;
        w.secured = a.bSecurityEnabled != 0;
        w.connectable = a.bNetworkConnectable != 0;
        w.connected = (a.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0;
        w.saved = (a.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0;
        w.profile = a.strProfileName;
        w.auth = a.dot11DefaultAuthAlgorithm;
        w.cipher = a.dot11DefaultCipherAlgorithm;

        bool dup = false;
        for (auto& o : out) {
            if (o.ssid == w.ssid) {
                dup = true;
                bool cn = o.connected || w.connected;
                bool sv = o.saved || w.saved;
                wstring pf = w.connected && !w.profile.empty() ? w.profile : (!o.profile.empty() ? o.profile : w.profile);
                if ((w.connected && !o.connected) || (w.connected == o.connected && w.pct > o.pct)) {
                    o = w;
                }
                o.connected = cn;
                o.saved = sv;
                o.profile = pf;
                break;
            }
        }
        if (!dup) out.push_back(w);
    }
    WlanFreeMemory(L);
    std::stable_sort(out.begin(), out.end(), [](const WNet& a, const WNet& b) {
        return a.connected != b.connected ? a.connected : a.pct > b.pct;
    });
    return out;
}

bool WlanCurrent(HANDLE h, const GUID& g, wstring* ssid) {
    PWLAN_CONNECTION_ATTRIBUTES a = nullptr;
    DWORD sz = 0;
    bool ok = false;
    if (WlanQueryInterface(h, &g, wlan_intf_opcode_current_connection, nullptr, &sz, (PVOID*)&a, nullptr) == ERROR_SUCCESS) {
        ok = a->isState == wlan_interface_state_connected;
        if (ok && ssid) *ssid = Utf8W((char*)a->wlanAssociationAttributes.dot11Ssid.ucSSID, (int)a->wlanAssociationAttributes.dot11Ssid.uSSIDLength);
        WlanFreeMemory(a);
    }
    return ok;
}

// 連線到指定網路；已儲存者直接用 Windows 設定，新網路（開放或 WPA2-個人）以密碼建立設定。成功回傳 true
bool WlanConnectNet(HANDLE h, const GUID& g, const WNet& n, const wstring& pwd, wstring& msg, const std::atomic<bool>* cancel) {
    bool created = false;
    wstring prof = n.profile.empty() ? n.ssid : n.profile;
    if (!n.saved) {
        if (!n.connectable) { msg = L"此網路目前無法連線"; return false; }
        if (n.secured && n.auth != DOT11_AUTH_ALGO_RSNA_PSK) {
            msg = L"此網路的驗證方式（企業、WPA3 等）尚不支援由本程式新增，請先用 Windows 連線一次";
            return false;
        }
        if (n.secured && (pwd.size() < 8 || pwd.size() > 64)) {
            msg = L"請輸入密碼（WPA2 密碼為 8–64 個字元）";
            return false;
        }
        wstring sec = n.secured
            ? wstring(L"<authEncryption><authentication>WPA2PSK</authentication><encryption>") +
              (n.cipher == DOT11_CIPHER_ALGO_TKIP ? L"TKIP" : L"AES") +
              L"</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>" +
              Esc(pwd) + L"</keyMaterial></sharedKey>"
            : wstring(L"<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>");
        wstring xml = L"<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>" +
            Esc(n.ssid) + L"</name><SSIDConfig><SSID><name>" + Esc(n.ssid) +
            L"</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>" +
            sec + L"</security></MSM></WLANProfile>";
        DWORD reason = 0;
        if (WlanSetProfile(h, &g, 0, xml.c_str(), nullptr, TRUE, nullptr, &reason) != ERROR_SUCCESS) {
            msg = L"建立無線設定失敗（密碼或名稱格式不符）";
            return false;
        }
        created = true;
        prof = n.ssid;
    }

    WLAN_CONNECTION_PARAMETERS cp{};
    cp.wlanConnectionMode = wlan_connection_mode_profile;
    cp.strProfile = prof.c_str();
    cp.dot11BssType = dot11_BSS_type_infrastructure;
    if (WlanConnect(h, &g, &cp, nullptr) != ERROR_SUCCESS) {
        if (created) WlanDeleteProfile(h, &g, prof.c_str(), nullptr);
        msg = L"連線要求失敗";
        return false;
    }

    for (int i = 0; i < 30; i++) {   // 最多等 15 秒
        if (cancel && cancel->load()) {
            msg = L"已取消等待連線";
            return false;
        }
        wstring cur;
        if (WlanCurrent(h, g, &cur) && cur == n.ssid) {
            msg = L"已連線到 " + n.ssid;
            return true;
        }
        Sleep(500);
    }

    if (created) WlanDeleteProfile(h, &g, prof.c_str(), nullptr);
    msg = L"連線逾時或失敗" + wstring(n.saved ? L"（請確認已儲存的設定／密碼是否正確）" : L"（密碼可能錯誤，已移除新建的設定）");
    return false;
}

// 與「網路連線」資料夾相同：Win32_NetworkAdapter 中 NetConnectionID 不為空者
vector<Nic> EnumNics() {
    vector<Nic> out;
    auto ips = IpMap();
    auto wl_ = WlanInfo();
    IWbemLocator* loc = nullptr;
    IWbemServices* svc = nullptr;
    if (FAILED(CoCreateInstance(CLSID_WbemLocator, nullptr, CLSCTX_INPROC_SERVER, IID_IWbemLocator, (void**)&loc))) return out;
    BSTR ns = SysAllocString(L"ROOT\\CIMV2");
    if (SUCCEEDED(loc->ConnectServer(ns, nullptr, nullptr, nullptr, 0, nullptr, nullptr, &svc))) {
        CoSetProxyBlanket(svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, nullptr, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, nullptr, EOAC_NONE);
        BSTR lang = SysAllocString(L"WQL");
        BSTR q = SysAllocString(L"SELECT NetConnectionID,Name,ConfigManagerErrorCode,NetConnectionStatus,AdapterTypeId,GUID FROM Win32_NetworkAdapter WHERE NetConnectionID IS NOT NULL");
        IEnumWbemClassObject* e = nullptr;
        if (SUCCEEDED(svc->ExecQuery(lang, q, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, nullptr, &e))) {
            IWbemClassObject* o;
            ULONG n;
            while (e->Next(WBEM_INFINITE, 1, &o, &n) == S_OK && n) {
                VARIANT a, b, c, d, f, gv;
                VariantInit(&gv); VariantInit(&a); VariantInit(&b); VariantInit(&c); VariantInit(&d); VariantInit(&f);
                o->Get(L"NetConnectionID", 0, &a, nullptr, nullptr);
                o->Get(L"Name", 0, &b, nullptr, nullptr);
                o->Get(L"ConfigManagerErrorCode", 0, &c, nullptr, nullptr);
                o->Get(L"NetConnectionStatus", 0, &d, nullptr, nullptr);
                o->Get(L"AdapterTypeId", 0, &f, nullptr, nullptr);
                o->Get(L"GUID", 0, &gv, nullptr, nullptr);

                Nic nic;
                nic.name = a.vt == VT_BSTR ? a.bstrVal : L"";
                nic.desc = b.vt == VT_BSTR ? b.bstrVal : L"";
                bool wl = (f.vt == VT_I4 && f.lVal == 9) || nic.desc.find(L"Wireless") != wstring::npos ||
                          nic.desc.find(L"Wi-Fi") != wstring::npos || nic.desc.find(L"802.11") != wstring::npos;
                wstring guid = gv.vt == VT_BSTR ? gv.bstrVal : L"";
                for (auto& ch : guid) ch = towupper(ch);
                auto wi = wl_.end();
                for (auto it2 = wl_.begin(); it2 != wl_.end(); ++it2) {
                    wstring k = it2->first;
                    for (auto& ch : k) ch = towupper(ch);
                    if (k == guid) { wi = it2; break; }
                }
                if (wi != wl_.end()) wl = true;
                nic.type = wl ? L"無線" : L"有線";
                nic.guid = guid;

                int st = d.vt == VT_I4 ? d.lVal : -1;
                if (c.vt == VT_I4 && c.lVal == 22) nic.status = L"已停用";   // CM_PROB_DISABLED
                else if (st == 2) nic.status = L"已連線";
                else nic.status = L"未連線";

                auto it = ips.find(nic.name);
                if (it != ips.end()) {
                    nic.detail = it->second.detail;
                    if (nic.status != L"已停用") nic.ip = it->second.ip;
                } else {
                    nic.detail = L"說明：" + nic.desc + L"\r\n（無網路參數資料）";
                }
                if (nic.status == L"已停用") nic.detail += L"\r\n（此網卡已停用）";
                if (wi != wl_.end() && nic.status == L"已連線" && wi->second.pct >= 0) {
                    int pc = wi->second.pct;
                    nic.sigPct = pc;
                    nic.sigLevel = SigLevelOf(pc);
                    nic.signal = SigTextOf(pc);
                    nic.detail += L"\r\nWi-Fi 網路 (SSID)：" + wi->second.ssid + L"\r\n訊號強度：" + nic.signal;
                }

                VariantClear(&gv); VariantClear(&a); VariantClear(&b); VariantClear(&c); VariantClear(&d); VariantClear(&f);
                o->Release();
                if (!nic.name.empty()) out.push_back(nic);
            }
            e->Release();
        }
        SysFreeString(lang);
        SysFreeString(q);
        svc->Release();
    }
    SysFreeString(ns);
    loc->Release();
    return out;
}

bool IfOctets(const wstring& guid, ULONG64& rx, ULONG64& tx) {
    GUID g;
    NET_LUID lu;
    if (CLSIDFromString(guid.c_str(), &g) != S_OK || ConvertInterfaceGuidToLuid(&g, &lu) != NO_ERROR) return false;
    MIB_IF_ROW2 r{};
    r.InterfaceLuid = lu;
    if (GetIfEntry2(&r) != NO_ERROR) return false;
    rx = r.InOctets;
    tx = r.OutOctets;
    return true;
}

const Traf* TrafOf(const Nic& n) {
    auto it = g_traf.find(n.guid);
    return (it != g_traf.end() && it->second.has && n.status == L"已連線") ? &it->second : nullptr;
}

ULONG IpNum(const wstring& s0) {
    wstring s = s0.substr(0, s0.find(L','));
    in_addr a;
    return InetPtonW(AF_INET, s.c_str(), &a) == 1 ? ntohl(a.s_addr) : 0;
}

wstring ApplyProfile(const wstring& nic, const Prof& p) {
    if (nic.find(L'"') != wstring::npos) return L"網卡名稱含不支援字元";
    wstring q = L"name=\"" + nic + L"\"";
    int e = 0;
    if (p.dhcp) {
        e |= RunCmd(L"interface ip set address " + q + L" source=dhcp");
        e |= RunCmd(L"interface ip set dnsservers " + q + L" source=dhcp");
    } else {
        if (!ValidIp(p.ip) || !ValidIp(p.mask) || (!p.gw.empty() && !ValidIp(p.gw)) ||
            (!p.dns1.empty() && !ValidIp(p.dns1)) || (!p.dns2.empty() && !ValidIp(p.dns2)))
            return L"IP 格式錯誤";
        e |= RunCmd(L"interface ip set address " + q + L" static " + p.ip + L" " + p.mask + (p.gw.empty() ? L"" : L" " + p.gw));
        if (p.dns1.empty()) {
            e |= RunCmd(L"interface ip set dnsservers " + q + L" source=dhcp");
        } else {
            e |= RunCmd(L"interface ip set dnsservers " + q + L" static " + p.dns1 + L" primary validate=no");
            if (!p.dns2.empty())
                e |= RunCmd(L"interface ip add dnsservers " + q + L" " + p.dns2 + L" index=2 validate=no");
        }
    }
    return e ? L"套用失敗（netsh 回傳錯誤）" : L"已套用「" + p.name + L"」至 " + nic;
}
