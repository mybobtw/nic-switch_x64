#pragma once
#include "common.h"

wstring Esc(const wstring& v);
wstring Utf8W(const char* b, int n);
bool ValidIp(const wstring& s);
wstring FmtRate(double b);

wstring SysExe(const wchar_t* n);
int RunExe(const wstring& exe, const wstring& args);
int RunCmd(const wstring& args);
wstring SetNicAdmin(const wstring& nic, bool en, int* outEc = nullptr);

void CheckEnv();

std::map<wstring, Info> IpMap();
std::map<wstring, Wlan> WlanInfo();

int SigLevelOf(int pct);
wstring SigTextOf(int pct);
wstring SecTextOf(const WNet& w);
bool WlanOpenFor(const wstring& guidStr, HANDLE& h, GUID& g);
void WlanRescan(HANDLE h, const GUID& g);
vector<WNet> WlanNetworks(HANDLE h, const GUID& g);
bool WlanCurrent(HANDLE h, const GUID& g, wstring* ssid = nullptr);
bool WlanConnectNet(HANDLE h, const GUID& g, const WNet& n, const wstring& pwd, wstring& msg, const std::atomic<bool>* cancel = nullptr);

vector<Nic> EnumNics();
bool IfOctets(const wstring& guid, ULONG64& rx, ULONG64& tx);
const Traf* TrafOf(const Nic& n);
ULONG IpNum(const wstring& s0);
wstring ApplyProfile(const wstring& nic, const Prof& p);
