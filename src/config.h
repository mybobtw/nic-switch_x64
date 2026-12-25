#pragma once
#include "common.h"

Prof NewProf(int n);
Prof& CurProf(int i);
bool AnySched();
bool ProfOk(const Prof& q);
int ResolveProf(const wstring& s);

void LoadCfg();
bool SaveAll();
bool SaveTheme();

bool AutoGet();
void AutoSet(bool on);
void AppendLog(const wstring& m);
