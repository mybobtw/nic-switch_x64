#pragma once
#include "common.h"
#include <functional>

bool ShowWifiDialog(HWND parent, const Nic& n, std::function<void()> onChanged);
