#pragma once
#include "common.h"

const wchar_t* ActName(int a);
wstring TaskName(int id);
void TaskDelete(int id);
wstring TaskNextRun(int id);
bool TaskCreate(const Sched& e, const wstring& profName);
bool TaskCreate(const Sched& e);
bool TaskSync(const Sched& e, const wstring& profName);
bool TaskSync(const Sched& e);
bool DupSched(const Sched& e, int skip);
int ExecSchedule(int id);

// 同步受方案變更影響的已啟用排程工作（profIdx == -1 表示同步全部套用方案排程）
int SyncTasksForProfile(int profIdx);
