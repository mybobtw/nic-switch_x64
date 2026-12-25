#include "sched.h"
#include "config.h"
#include "net.h"

const wchar_t* ActName(int a) {
    return a == 1 ? L"啟用網卡" : a == 2 ? L"停用網卡" : L"套用方案";
}

wstring TaskName(int id) {
    return L"\\NicSwitch\\Sched_" + std::to_wstring(id);
}

void TaskDelete(int id) {
    RunExe(SysExe(L"schtasks.exe"), L"/Delete /TN \"" + TaskName(id) + L"\" /F");
}

// 查詢 Windows 工作排程器中該工作的「下次執行」時間；未建立回傳 L"未建立"
wstring TaskNextRun(int id) {
    SECURITY_ATTRIBUTES sa{ sizeof sa, nullptr, TRUE };
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0)) return L"?";
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    wstring cmd = L"\"" + SysExe(L"schtasks.exe") + L"\" /Query /FO CSV /NH /TN \"" + TaskName(id) + L"\"";
    STARTUPINFOW si{ sizeof si };
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, TRUE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {
        CloseHandle(rd);
        CloseHandle(wr);
        return L"?";
    }
    CloseHandle(wr);
    std::string o;
    char b[512];
    DWORD n;
    while (ReadFile(rd, b, sizeof b, &n, nullptr) && n) o.append(b, n);
    WaitForSingleObject(pi.hProcess, 10000);
    DWORD ec = 1;
    GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    CloseHandle(rd);
    if (ec != 0) return L"未建立";

    int w = MultiByteToWideChar(CP_OEMCP, 0, o.c_str(), (int)o.size(), nullptr, 0);
    wstring u(w, 0);
    MultiByteToWideChar(CP_OEMCP, 0, o.c_str(), (int)o.size(), &u[0], w);
    size_t a = u.find(L"\",\"");
    if (a == wstring::npos) return L"?";
    a += 3;
    size_t e = u.find(L"\",\"", a);
    if (e == wstring::npos) return L"?";
    wstring t = u.substr(a, e - a);
    return t == L"N/A" || t == L"不適用" ? L"-" : t;
}

bool TaskCreate(const Sched& e, const wstring& profName) {
    static const wchar_t* dn[] = { L"Sunday", L"Monday", L"Tuesday", L"Wednesday", L"Thursday", L"Friday", L"Saturday" };
    wchar_t exe[MAX_PATH];
    GetModuleFileNameW(nullptr, exe, MAX_PATH);
    wchar_t un[256] = L"", dom[256] = L"";
    DWORD n = 256;
    GetUserNameW(un, &n);
    GetEnvironmentVariableW(L"USERDOMAIN", dom, 256);
    wchar_t tm[32];
    wsprintfW(tm, L"2026-01-01T%02d:%02d:00", e.hh, e.mm);
    wstring sch = e.mode == 0
        ? L"<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>"
        : L"<ScheduleByWeek><DaysOfWeek><" + wstring(dn[e.day % 7]) + L"/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>";
    wstring desc = L"nic-switch_x64 排程 #" + std::to_wstring(e.id) + L"：" + ActName(e.action) + L"／" + e.nic +
        (e.action == 0 ? L"／" + profName : L"") + L"／" + (e.mode == 0 ? L"每日" : L"每週") + wstring(tm + 11);
    wstring x = L"<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">"
        L"<RegistrationInfo><Description>" + Esc(desc) + L"</Description></RegistrationInfo>"
        L"<Triggers><CalendarTrigger><StartBoundary>" + wstring(tm) + L"</StartBoundary><Enabled>true</Enabled>" + sch + L"</CalendarTrigger></Triggers>"
        L"<Principals><Principal id=\"Author\"><UserId>" + Esc(wstring(dom) + L"\\" + un) + L"</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>"
        L"<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"
        L"<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT5M</ExecutionTimeLimit><Enabled>true</Enabled></Settings>"
        L"<Actions Context=\"Author\"><Exec><Command>" + Esc(exe) + L"</Command><Arguments>--run-schedule " + std::to_wstring(e.id) + L"</Arguments></Exec></Actions></Task>";

    wchar_t tp[MAX_PATH];
    GetTempPathW(MAX_PATH, tp);
    wstring f = wstring(tp) + L"nicswitch_task_" + std::to_wstring(e.id) + L"_" + std::to_wstring(GetCurrentProcessId()) + L".xml";
    HANDLE h = CreateFileW(f.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD w;
    WORD bom = 0xFEFF;
    WriteFile(h, &bom, 2, &w, nullptr);
    WriteFile(h, x.data(), (DWORD)(x.size() * 2), &w, nullptr);
    CloseHandle(h);
    int r = RunExe(SysExe(L"schtasks.exe"), L"/Create /TN \"" + TaskName(e.id) + L"\" /XML \"" + f + L"\" /F");
    DeleteFileW(f.c_str());
    return r == 0;
}

bool TaskCreate(const Sched& e) {
    return TaskCreate(e, e.action == 0 ? CurProf(e.prof).name : L"");
}

bool TaskSync(const Sched& e, const wstring& profName) {
    if (!e.en) {
        TaskDelete(e.id);
        return true;
    }
    return TaskCreate(e, profName);
}

bool TaskSync(const Sched& e) {
    return TaskSync(e, e.action == 0 ? CurProf(e.prof).name : L"");
}

bool DupSched(const Sched& e, int skip) {
    for (int i = 0; i < (int)g_sch.size(); i++) {
        if (i == skip) continue;
        const Sched& o = g_sch[i];
        if (o.action == e.action && o.nic == e.nic && (e.action != 0 || o.prof == e.prof) &&
            o.mode == e.mode && (e.mode == 0 || o.day == e.day) && o.hh == e.hh && o.mm == e.mm)
            return true;
    }
    return false;
}

// 由工作排程器以 --run-schedule <id> 啟動（無視窗）
int ExecSchedule(int id) {
    for (auto& e : g_sch) {
        if (e.id == id) {
            wstring r;
            if (e.action == 0) r = ApplyProfile(e.nic, CurProf(e.prof));
            else r = SetNicAdmin(e.nic, e.action == 1);
            AppendLog(L"[排程 " + std::to_wstring(id) + L"] " + ActName(e.action) + L"：" + r);
            return 0;
        }
    }
    AppendLog(L"[排程 " + std::to_wstring(id) + L"] 找不到排程設定");
    return 2;
}

int SyncTasksForProfile(int profIdx) {
    int fail = 0;
    for (const auto& e : g_sch) {
        if (e.en && e.action == 0 && (profIdx < 0 || e.prof == profIdx)) {
            if (!TaskSync(e)) fail++;
        }
    }
    return fail;
}
