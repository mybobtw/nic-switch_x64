#pragma once
#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>
#include <windows.h>
#include <commctrl.h>
#include <shellapi.h>
#include <wlanapi.h>
#include <string>
#include <vector>
#include <map>
#include <atomic>
#include <memory>

#ifndef APP_VER
#define APP_VER L"dev"
#endif

using std::wstring;
using std::vector;

enum {
    ID_TAB = 100, ID_LIST, ID_DETAIL, ID_HELP, ID_APPLYSEL, ID_BTN_APPLY, ID_BTN_ENABLE, ID_BTN_DISABLE, ID_BTN_REFRESH,
    ID_P_SEL, ID_P_NAME, ID_P_DHCP, ID_P_IP, ID_P_MASK, ID_P_GW, ID_P_DNS1, ID_P_DNS2, ID_P_SAVE, ID_P_ADD, ID_P_DEL,
    ID_S_LIST, ID_S_ACT, ID_S_EN, ID_S_NIC, ID_S_PROF, ID_S_MODE, ID_S_DAY, ID_S_HH, ID_S_MM, ID_S_ADD, ID_S_UPD, ID_S_DEL,
    ID_O_AUTO, ID_STATUS, ID_THEME,
    ID_TM_POLL = 900, ID_TM_SCHED, ID_TM_TRAF, ID_TM_BLINK,
    ID_TRAY_SHOW = 950, ID_TRAY_EXIT
};

constexpr UINT WM_TRAY = WM_APP + 1;
constexpr UINT WM_BRINGOUT = WM_APP + 2;          // 重複開啟時，第二個執行個體要求帶出主視窗
constexpr UINT WM_APP_NICS_READY = WM_APP + 3;    // 背景網卡列舉完成
constexpr UINT WM_APP_OP_DONE = WM_APP + 4;       // 背景網卡操作（套用／啟用／停用）完成
constexpr UINT WM_APP_SCHED_NEXT = WM_APP + 5;    // 背景查詢工作排程器下次執行時間完成
constexpr UINT WM_APP_SCHED_OP_DONE = WM_APP + 6; // 背景工作排程器異動完成
constexpr UINT WM_APP_PROF_SYNC = WM_APP + 7;     // 背景方案同步至工作排程器完成

constexpr int MAX_PROF = 20;

struct Prof {
    wstring name, ip, mask, gw, dns1, dns2;
    bool dhcp = true;
};

// action: 0 套用方案 1 啟用網卡 2 停用網卡
struct Sched {
    int id = 0;
    bool en = true;
    int action = 0;
    wstring nic;
    int prof = 0, mode = 0, day = 1, hh = 8, mm = 0;
};

struct Nic {
    wstring name, desc, type, ip, status, detail, signal, guid;
    int sigLevel = 0, sigPct = -1;
};

struct Wlan {
    int pct = -1;
    wstring ssid;
};

struct Info {
    wstring ip, detail;
};

struct WNet {
    wstring ssid, profile;
    int pct = 0;
    bool secured = false, connectable = true, connected = false, saved = false;
    DOT11_AUTH_ALGORITHM auth = DOT11_AUTH_ALGO_80211_OPEN;
    DOT11_CIPHER_ALGORITHM cipher = DOT11_CIPHER_ALGO_NONE;
};

struct Traf {
    ULONG64 rx = 0, tx = 0;
    ULONGLONG tick = 0;
    double down = 0, up = 0;
    bool has = false;
};

extern vector<Prof> g_prof;
extern vector<Sched> g_sch;
extern int g_nextId;
extern wstring g_cfg;
extern vector<Nic> g_nics;
extern std::map<wstring, Traf> g_traf;
extern std::map<int, int> g_btnClr;
