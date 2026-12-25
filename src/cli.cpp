#include "cli.h"
#include "config.h"
#include "net.h"
#include "sched.h"

static bool g_cliCon = false;   // CLI 輸出至主控台（非導向）

void Out(const wstring& t) {
    static HANDLE o = INVALID_HANDLE_VALUE;
    static bool con = false, init = false;
    if (!init) {
        init = true;
        HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE);
        DWORD m;   // 先取得標準輸出（AttachConsole 可能改寫標準代碼）
        AttachConsole(ATTACH_PARENT_PROCESS);
        if (h && h != INVALID_HANDLE_VALUE && !GetConsoleMode(h, &m)) {
            o = h;
            con = false;   // 已導向檔案／管線
        } else {
            o = CreateFileW(L"CONOUT$", GENERIC_WRITE, FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
            con = true;
            g_cliCon = o != INVALID_HANDLE_VALUE;
            if (g_cliCon) { DWORD w; WriteConsoleW(o, L"\r\n", 2, &w, nullptr); }
        }
    }
    if (o == INVALID_HANDLE_VALUE) return;
    DWORD w;
    if (con) {
        WriteConsoleW(o, t.c_str(), (DWORD)t.size(), &w, nullptr);
    } else {
        int n = WideCharToMultiByte(CP_UTF8, 0, t.c_str(), (int)t.size(), nullptr, 0, nullptr, nullptr);
        std::string u(n, 0);
        WideCharToMultiByte(CP_UTF8, 0, t.c_str(), (int)t.size(), &u[0], n, nullptr, nullptr);
        WriteFile(o, u.data(), (DWORD)u.size(), &w, nullptr);
    }
}

static wstring JEsc(const wstring& v) {
    wstring o;
    for (wchar_t c : v) {
        if (c == L'"' || c == L'\\') { o += L'\\'; o += c; }
        else if (c < 32) o += L' ';
        else o += c;
    }
    return o;
}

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
    L"  --json      Machine-readable output (list, profiles, schedules, traffic, wifi-list).",
    L"",
    L"EXIT CODES",
    L"  0  success",
    L"  1  command failed",
    L"  2  invalid arguments",
    L"",
    L"TIP",
    L"  nic-switch_x64 is a GUI program, so a console does not wait for it. To wait for it:",
    L"  start /wait \"\" nic-switch_x64.exe list --json   (Command Prompt)"
};

static void CliHelp() {
    for (auto l : kHelp) Out(wstring(l) + L"\r\n");
}

struct CliArgs {
    vector<wstring> pos;
    std::map<wstring, wstring> kv;
};

static bool CliParse(const vector<wstring>& a, CliArgs& r) {
    static const wchar_t* bools[] = { L"--no-scan", L"--json", L"--dhcp", L"--static", L"--disabled", L"--enabled" };
    static const wchar_t* vals[] = { L"--ssid", L"--password", L"--nic", L"--profile", L"--name", L"--ip", L"--mask", L"--gw", L"--dns1", L"--dns2", L"--action", L"--mode", L"--day", L"--time", L"--id" };
    for (size_t i = 1; i < a.size(); i++) {
        if (a[i].rfind(L"--", 0) != 0) { r.pos.push_back(a[i]); continue; }
        bool ok = false;
        for (auto b : bools) if (a[i] == b) { r.kv[a[i]] = L"1"; ok = true; }
        for (auto v : vals) if (!ok && a[i] == v) {
            if (i + 1 >= a.size()) { Out(L"參數 " + a[i] + L" 缺少值\r\n"); return false; }
            wstring k = a[i];
            r.kv[k] = a[i + 1];
            i++;
            ok = true;
        }
        if (!ok) { Out(L"未知參數：" + a[i] + L"\r\n"); return false; }
    }
    return true;
}

static bool Has(const CliArgs& c, const wchar_t* k) { return c.kv.count(k) != 0; }
static wstring Val(const CliArgs& c, const wchar_t* k) { auto i = c.kv.find(k); return i == c.kv.end() ? L"" : i->second; }
static wstring ProfDesc(const Prof& p) { return p.dhcp ? wstring(L"DHCP") : p.ip + L"/" + p.mask + L" gw " + p.gw + L" dns " + p.dns1 + L" " + p.dns2; }

static void ProfFromArgs(const CliArgs& c, Prof& p) {
    if (Has(c, L"--name")) p.name = Val(c, L"--name");
    if (Has(c, L"--ip")) { p.ip = Val(c, L"--ip"); p.dhcp = false; }
    if (Has(c, L"--mask")) { p.mask = Val(c, L"--mask"); p.dhcp = false; }
    if (Has(c, L"--gw")) { p.gw = Val(c, L"--gw"); p.dhcp = false; }
    if (Has(c, L"--dns1")) { p.dns1 = Val(c, L"--dns1"); p.dhcp = false; }
    if (Has(c, L"--dns2")) { p.dns2 = Val(c, L"--dns2"); p.dhcp = false; }
    if (Has(c, L"--static")) p.dhcp = false;
    if (Has(c, L"--dhcp")) p.dhcp = true;
}

static int ParseAction(wstring s) {
    for (auto& c : s) c = towlower(c);
    return (s == L"apply" || s == L"套用方案" || s == L"套用") ? 0
         : (s == L"enable" || s == L"啟用網卡" || s == L"啟用") ? 1
         : (s == L"disable" || s == L"停用網卡" || s == L"停用") ? 2 : -1;
}

static int ParseDay(wstring s) {
    for (auto& c : s) c = towlower(c);
    static const wchar_t* en[] = { L"sun", L"mon", L"tue", L"wed", L"thu", L"fri", L"sat" };
    static const wchar_t* zh[] = { L"日", L"一", L"二", L"三", L"四", L"五", L"六" };
    for (int i = 0; i < 7; i++) if (s == en[i] || s == zh[i]) return i;
    if (s.size() == 1 && s[0] >= L'0' && s[0] <= L'6') return s[0] - L'0';
    return -1;
}

static bool ParseTime(const wstring& s, int& h, int& m) {
    return swscanf_s(s.c_str(), L"%d:%d", &h, &m) == 2 && h >= 0 && h <= 23 && m >= 0 && m <= 59;
}

static wstring SchedDesc(const Sched& e) {
    static const wchar_t* dn[] = { L"sun", L"mon", L"tue", L"wed", L"thu", L"fri", L"sat" };
    wchar_t t[16];
    wsprintfW(t, L"%02d:%02d", e.hh, e.mm);
    return wstring(e.action == 0 ? L"apply" : e.action == 1 ? L"enable" : L"disable") + L"\t" + e.nic + L"\t" +
           (e.action == 0 ? CurProf(e.prof).name : L"-") + L"\t" +
           (e.mode == 0 ? wstring(L"daily") : L"weekly " + wstring(dn[e.day % 7])) + L"\t" + t;
}

static bool SchedFromArgs(const CliArgs& c, Sched& e, const vector<Nic>& nics) {
    if (Has(c, L"--action")) {
        e.action = ParseAction(Val(c, L"--action"));
        if (e.action < 0) { Out(L"--action 須為 apply、enable 或 disable\r\n"); return false; }
    }
    if (Has(c, L"--nic")) {
        wstring q = Val(c, L"--nic"), f;
        for (auto& n : nics) if (_wcsicmp(n.name.c_str(), q.c_str()) == 0) f = n.name;
        if (f.empty()) { Out(L"找不到網卡：" + q + L"\r\n"); return false; }
        e.nic = f;
    }
    if (Has(c, L"--profile")) {
        int i = ResolveProf(Val(c, L"--profile"));
        if (i < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"\r\n"); return false; }
        e.prof = i;
    }
    if (Has(c, L"--mode")) {
        wstring m = Val(c, L"--mode");
        for (auto& ch : m) ch = towlower(ch);
        if (m == L"daily" || m == L"每日") e.mode = 0;
        else if (m == L"weekly" || m == L"每週") e.mode = 1;
        else { Out(L"--mode 須為 daily 或 weekly\r\n"); return false; }
    }
    if (Has(c, L"--day")) {
        int d = ParseDay(Val(c, L"--day"));
        if (d < 0) { Out(L"--day 須為 0-6 或 sun..sat（0 = 週日）\r\n"); return false; }
        e.day = d;
    }
    if (Has(c, L"--time")) {
        if (!ParseTime(Val(c, L"--time"), e.hh, e.mm)) { Out(L"--time 須為 HH:MM（00:00–23:59）\r\n"); return false; }
    }
    if (Has(c, L"--enabled")) e.en = true;
    if (Has(c, L"--disabled")) e.en = false;
    return true;
}

// GUI 子系統程式不會讓 cmd 等待，殼層提示字元早已印出；輸出結束後補送一個 Enter，讓殼層立即重繪提示字元
void CliFinish() {
    if (!g_cliCon) return;
    HANDLE in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (in == INVALID_HANDLE_VALUE) return;
    INPUT_RECORD r[2] = {};
    for (int i = 0; i < 2; i++) {
        r[i].EventType = KEY_EVENT;
        r[i].Event.KeyEvent.bKeyDown = i == 0;
        r[i].Event.KeyEvent.wRepeatCount = 1;
        r[i].Event.KeyEvent.wVirtualKeyCode = VK_RETURN;
        r[i].Event.KeyEvent.wVirtualScanCode = 0x1C;
        r[i].Event.KeyEvent.uChar.UnicodeChar = L'\r';
    }
    DWORD w;
    WriteConsoleInputW(in, r, 2, &w);
    CloseHandle(in);
}

// 回傳 -1 表示不是命令列指令，應啟動視窗
int RunCli(const vector<wstring>& a) {
    if (a.empty()) return -1;
    wstring cmd = a[0];
    for (auto& ch : cmd) ch = towlower(ch);
    if (cmd == L"--tray") return -1;
    if (cmd == L"--run-schedule") return a.size() > 1 ? ExecSchedule(_wtoi(a[1].c_str())) : 2;
    if (cmd == L"--help" || cmd == L"-h" || cmd == L"/?" || cmd == L"help") { CliHelp(); return 0; }
    if (cmd == L"version" || cmd == L"--version") { Out(wstring(APP_VER) + L"\r\n"); return 0; }

    CliArgs c;
    if (!CliParse(a, c)) return 2;
    bool json = Has(c, L"--json");

    // ---- 方案 ----
    if (cmd == L"profiles") {
        if (json) {
            wstring o = L"[";
            for (size_t i = 0; i < g_prof.size(); i++) {
                const Prof& p = g_prof[i];
                o += wstring(i ? L"," : L"") + L"\r\n  {\"id\":" + std::to_wstring(i + 1) + L",\"name\":\"" + JEsc(p.name) +
                     L"\",\"dhcp\":" + (p.dhcp ? L"true" : L"false") + L",\"ip\":\"" + JEsc(p.ip) +
                     L"\",\"mask\":\"" + JEsc(p.mask) + L"\",\"gateway\":\"" + JEsc(p.gw) +
                     L"\",\"dns1\":\"" + JEsc(p.dns1) + L"\",\"dns2\":\"" + JEsc(p.dns2) + L"\"}";
            }
            Out(o + L"\r\n]\r\n");
        } else {
            for (size_t i = 0; i < g_prof.size(); i++)
                Out(std::to_wstring(i + 1) + L"\t" + g_prof[i].name + L"\t" + ProfDesc(g_prof[i]) + L"\r\n");
        }
        return 0;
    }
    if (cmd == L"profile-add") {
        if ((int)g_prof.size() >= MAX_PROF) { Out(L"方案數已達上限 20 組\r\n"); return 1; }
        Prof p = NewProf((int)g_prof.size() + 1);
        ProfFromArgs(c, p);
        if (!ProfOk(p)) { Out(L"IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask）\r\n"); return 2; }
        g_prof.push_back(p);
        SaveAll();
        Out(L"已新增方案 " + std::to_wstring(g_prof.size()) + L"：" + p.name + L"\r\n");
        return 0;
    }
    if (cmd == L"profile-set" || cmd == L"profile-delete") {
        if (!Has(c, L"--profile")) { Out(L"缺少 --profile <編號|名稱>\r\n"); return 2; }
        int i = ResolveProf(Val(c, L"--profile"));
        if (i < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"\r\n"); return 1; }
        if (cmd == L"profile-delete") {
            if (g_prof.size() <= 1) { Out(L"至少保留一組方案\r\n"); return 1; }
            wstring nm = g_prof[i].name;
            g_prof.erase(g_prof.begin() + i);
            int reassigned = 0;
            for (auto& e : g_sch) {
                if (e.action == 0 && e.prof == i) { e.prof = 0; reassigned++; }
                else if (e.prof > i) e.prof--;
            }
            SaveAll();
            int syncFail = SyncTasksForProfile(-1);
            wstring msg = L"已刪除方案：" + nm;
            if (reassigned > 0) msg += L"（" + std::to_wstring(reassigned) + L" 筆排程已改指「" + g_prof[0].name + L"」）";
            if (syncFail > 0) msg += L"；部分工作排程器描述同步失敗";
            Out(msg + L"\r\n");
            return 0;
        }
        Prof p = g_prof[i];
        wstring oldName = p.name;
        ProfFromArgs(c, p);
        if (p.name.empty()) p.name = g_prof[i].name;
        if (!ProfOk(p)) { Out(L"IP 格式錯誤（固定 IP 需有效的 --ip 與 --mask）\r\n"); return 2; }
        g_prof[i] = p;
        SaveAll();
        int syncFail = (p.name != oldName) ? SyncTasksForProfile(i) : 0;
        wstring msg = L"已更新方案 " + std::to_wstring(i + 1) + L"：" + p.name + L"（" + ProfDesc(p) + L"）";
        if (syncFail > 0) msg += L"；部分工作排程器描述同步失敗";
        Out(msg + L"\r\n");
        return 0;
    }

    // ---- 排程 ----
    if (cmd == L"schedules") {
        if (json) {
            wstring o = L"[";
            for (size_t i = 0; i < g_sch.size(); i++) {
                const Sched& e = g_sch[i];
                wchar_t t[16];
                wsprintfW(t, L"%02d:%02d", e.hh, e.mm);
                o += wstring(i ? L"," : L"") + L"\r\n  {\"id\":" + std::to_wstring(e.id) + L",\"enabled\":" + (e.en ? L"true" : L"false") +
                     L",\"action\":\"" + (e.action == 0 ? L"apply" : e.action == 1 ? L"enable" : L"disable") +
                     L"\",\"nic\":\"" + JEsc(e.nic) + L"\",\"profile\":\"" + JEsc(e.action == 0 ? CurProf(e.prof).name : L"") +
                     L"\",\"mode\":\"" + (e.mode == 0 ? L"daily" : L"weekly") + L"\",\"day\":" + std::to_wstring(e.day) +
                     L",\"time\":\"" + t + L"\",\"nextRun\":\"" + JEsc(e.en ? TaskNextRun(e.id) : L"") + L"\"}";
            }
            Out(o + L"\r\n]\r\n");
        } else {
            for (auto& e : g_sch)
                Out(std::to_wstring(e.id) + L"\t" + (e.en ? L"on" : L"off") + L"\t" + SchedDesc(e) + L"\t" + (e.en ? TaskNextRun(e.id) : L"-") + L"\r\n");
        }
        return 0;
    }
    if (cmd == L"schedule-add" || cmd == L"schedule-set" || cmd == L"schedule-delete" || cmd == L"schedule-run") {
        if (cmd == L"schedule-add") {
            if (!Has(c, L"--action") || !Has(c, L"--nic") || !Has(c, L"--mode") || !Has(c, L"--time")) {
                Out(L"schedule-add 需要 --action、--nic、--mode、--time\r\n");
                return 2;
            }
            Sched e;
            auto nics = EnumNics();
            if (!SchedFromArgs(c, e, nics)) return 2;
            if (e.action == 0 && !Has(c, L"--profile")) { Out(L"action 為 apply 時需要 --profile\r\n"); return 2; }
            if (e.mode == 1 && !Has(c, L"--day")) { Out(L"weekly 需要 --day\r\n"); return 2; }
            if (DupSched(e, -1)) { Out(L"已有相同的排程，未新增\r\n"); return 1; }
            e.id = g_nextId++;
            g_sch.push_back(e);
            SaveAll();
            bool ok = TaskSync(e);
            Out(ok
                ? L"排程 #" + std::to_wstring(e.id) + L" 已建立" + (e.en ? L"，下次執行：" + TaskNextRun(e.id) : L"（未啟用）") + L"\r\n"
                : L"排程 #" + std::to_wstring(e.id) + L" 已儲存，但寫入工作排程器失敗（請確認以系統管理員身分執行）\r\n");
            return ok ? 0 : 1;
        }
        if (!Has(c, L"--id")) { Out(L"缺少 --id N\r\n"); return 2; }
        int id = _wtoi(Val(c, L"--id").c_str()), i = -1;
        for (size_t k = 0; k < g_sch.size(); k++) if (g_sch[k].id == id) i = (int)k;
        if (i < 0) { Out(L"找不到排程 #" + Val(c, L"--id") + L"\r\n"); return 1; }
        if (cmd == L"schedule-run") return ExecSchedule(id);
        if (cmd == L"schedule-delete") {
            TaskDelete(id);
            g_sch.erase(g_sch.begin() + i);
            SaveAll();
            Out(L"已刪除排程 #" + std::to_wstring(id) + L"\r\n");
            return 0;
        }
        Sched e = g_sch[i];
        auto nics = EnumNics();
        if (!SchedFromArgs(c, e, nics)) return 2;
        if (DupSched(e, i)) { Out(L"已有相同的排程，未修改\r\n"); return 1; }
        g_sch[i] = e;
        SaveAll();
        bool ok = TaskSync(e);
        Out(ok
            ? L"排程 #" + std::to_wstring(id) + L" 已更新" + (e.en ? L"，下次執行：" + TaskNextRun(id) : L"（未啟用）") + L"\r\n"
            : L"已儲存，但寫入工作排程器失敗\r\n");
        return ok ? 0 : 1;
    }

    // ---- 選項 ----
    if (cmd == L"autostart") {
        if (!c.pos.empty()) {
            wstring v = c.pos[0];
            for (auto& ch : v) ch = towlower(ch);
            if (v == L"on") AutoSet(true);
            else if (v == L"off") AutoSet(false);
            else { Out(L"autostart 參數須為 on 或 off\r\n"); return 2; }
        }
        Out(wstring(L"autostart: ") + (AutoGet() ? L"on" : L"off") + L"\r\n");
        return 0;
    }

    // ---- 網卡 ----
    auto nics = EnumNics();
    if (cmd == L"list") {
        if (json) {
            wstring o = L"[";
            for (size_t i = 0; i < nics.size(); i++) {
                const Nic& n = nics[i];
                o += wstring(i ? L"," : L"") + L"\r\n  {\"name\":\"" + JEsc(n.name) + L"\",\"type\":\"" + JEsc(n.type) +
                     L"\",\"status\":\"" + JEsc(n.status) + L"\",\"signal\":\"" + JEsc(n.signal) +
                     L"\",\"ipv4\":\"" + JEsc(n.ip) + L"\",\"description\":\"" + JEsc(n.desc) + L"\"}";
            }
            Out(o + L"\r\n]\r\n");
        } else {
            Out(L"名稱\t類型\t狀態\t訊號\tIPv4\t說明\r\n");
            for (auto& n : nics)
                Out(n.name + L"\t" + n.type + L"\t" + n.status + L"\t" + n.signal + L"\t" + n.ip + L"\t" + n.desc + L"\r\n");
        }
        return 0;
    }
    if (cmd == L"traffic") {
        vector<const Nic*> sl;
        for (auto& n : nics)
            if (n.status != L"已停用" && !n.guid.empty() && (!Has(c, L"--nic") || _wcsicmp(n.name.c_str(), Val(c, L"--nic").c_str()) == 0))
                sl.push_back(&n);
        if (sl.empty()) { Out(L"找不到可取樣的網卡\r\n"); return 1; }
        vector<ULONG64> r0(sl.size()), t0(sl.size());
        vector<bool> ok(sl.size());
        ULONGLONG s0 = GetTickCount64();
        for (size_t i = 0; i < sl.size(); i++) ok[i] = IfOctets(sl[i]->guid, r0[i], t0[i]);
        Sleep(1000);
        double dt = (GetTickCount64() - s0) / 1000.0;
        if (dt <= 0.0) dt = 1.0;
        wstring o = json ? L"[" : L"名稱\t下載\t上傳\t累計接收(Bytes)\t累計傳送(Bytes)\r\n";
        bool first = true;
        for (size_t i = 0; i < sl.size(); i++) {
            ULONG64 r1, t1;
            if (!ok[i] || !IfOctets(sl[i]->guid, r1, t1)) continue;
            double d = r1 >= r0[i] ? (r1 - r0[i]) / dt : 0;
            double u = t1 >= t0[i] ? (t1 - t0[i]) / dt : 0;
            if (json) {
                wchar_t b[160];
                swprintf_s(b, L"\",\"down_bps\":%.0f,\"up_bps\":%.0f,\"rx_bytes\":%llu,\"tx_bytes\":%llu}", d, u, r1, t1);
                o += wstring(first ? L"" : L",") + L"\r\n  {\"name\":\"" + JEsc(sl[i]->name) + b;
            } else {
                o += sl[i]->name + L"\t" + FmtRate(d) + L"\t" + FmtRate(u) + L"\t" + std::to_wstring(r1) + L"\t" + std::to_wstring(t1) + L"\r\n";
            }
            first = false;
        }
        Out(json ? o + L"\r\n]\r\n" : o);
        return 0;
    }

    if (cmd != L"wifi-list" && cmd != L"wifi-connect" && cmd != L"wifi-disconnect" &&
        cmd != L"show" && cmd != L"enable" && cmd != L"disable" && cmd != L"apply") {
        Out(L"未知指令：" + a[0] + L"\r\n");
        CliHelp();
        return 2;
    }
    if (!Has(c, L"--nic")) { Out(L"缺少 --nic <名稱>\r\n"); return 2; }
    wstring nicArg = Val(c, L"--nic"), nic;
    const Nic* sel = nullptr;
    for (auto& n : nics) if (_wcsicmp(n.name.c_str(), nicArg.c_str()) == 0) { nic = n.name; sel = &n; break; }
    if (nic.empty()) {
        Out(L"找不到網卡：" + nicArg + L"\r\n可用網卡：\r\n");
        for (auto& n : nics) Out(L"  " + n.name + L"\r\n");
        return 1;
    }

    if (cmd == L"wifi-list" || cmd == L"wifi-connect" || cmd == L"wifi-disconnect") {
        if (sel->type != L"無線" || sel->guid.empty()) { Out(L"這不是無線網卡：" + nic + L"\r\n"); return 1; }
        if (sel->status == L"已停用") { Out(L"無線網卡已停用，請先 enable\r\n"); return 1; }
        HANDLE wh;
        GUID wg;
        if (!WlanOpenFor(sel->guid, wh, wg)) { Out(L"無法開啟 WLAN 服務\r\n"); return 1; }
        int rc = 0;
        if (cmd == L"wifi-disconnect") {
            WlanDisconnect(wh, &wg, nullptr);
            Out(L"已要求中斷 " + nic + L"\r\n");
        } else {
            if (!Has(c, L"--no-scan")) { WlanRescan(wh, wg); Sleep(3000); }
            auto nets = WlanNetworks(wh, wg);
            if (cmd == L"wifi-list") {
                if (json) {
                    wstring o = L"[";
                    for (size_t i = 0; i < nets.size(); i++) {
                        const WNet& w = nets[i];
                        o += wstring(i ? L"," : L"") + L"\r\n  {\"ssid\":\"" + JEsc(w.ssid) + L"\",\"signal\":" + std::to_wstring(w.pct) +
                             L",\"level\":\"" + JEsc(SigTextOf(w.pct).substr(0, 1)) + L"\",\"security\":\"" + JEsc(SecTextOf(w)) +
                             L"\",\"connected\":" + (w.connected ? L"true" : L"false") + L",\"saved\":" + (w.saved ? L"true" : L"false") + L"}";
                    }
                    Out(o + L"\r\n]\r\n");
                } else {
                    Out(L"SSID\t訊號\t安全性\t狀態\r\n");
                    for (auto& w : nets)
                        Out(w.ssid + L"\t" + SigTextOf(w.pct) + L"\t" + SecTextOf(w) + L"\t" + (w.connected ? L"已連線" : w.saved ? L"已儲存" : L"未儲存") + L"\r\n");
                }
            } else {
                if (!Has(c, L"--ssid")) { Out(L"缺少 --ssid <名稱>\r\n"); rc = 2; }
                else {
                    const WNet* t = nullptr;
                    for (auto& w : nets) if (w.ssid == Val(c, L"--ssid")) t = &w;
                    if (!t) { Out(L"找不到網路：" + Val(c, L"--ssid") + L"（可先用 wifi-list 查看）\r\n"); rc = 1; }
                    else {
                        wstring m;
                        bool ok = WlanConnectNet(wh, wg, *t, Val(c, L"--password"), m);
                        Out(m + L"\r\n");
                        rc = ok ? 0 : 1;
                    }
                }
            }
        }
        WlanCloseHandle(wh, nullptr);
        return rc;
    }

    if (cmd == L"show") {
        Out(L"名稱：" + sel->name + L"\r\n類型：" + sel->type + L"\r\n狀態：" + sel->status + L"\r\n" + sel->detail + L"\r\n");
        return 0;
    }
    if (cmd == L"apply") {
        if (!Has(c, L"--profile")) { Out(L"缺少 --profile <編號|名稱>\r\n"); return 2; }
        int idx = ResolveProf(Val(c, L"--profile"));
        if (idx < 0) { Out(L"找不到方案：" + Val(c, L"--profile") + L"（用 profiles 查看）\r\n"); return 1; }
        wstring r = ApplyProfile(nic, g_prof[idx]);
        Out(r + L"\r\n");
        return r.rfind(L"已套用", 0) == 0 ? 0 : 1;
    }

    int ec = 0;
    wstring r = SetNicAdmin(nic, cmd == L"enable", &ec);
    Out(r + L"\r\n");
    return ec ? 1 : 0;
}
