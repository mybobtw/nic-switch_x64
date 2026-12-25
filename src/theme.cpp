#include "theme.h"

// 全部配色集中於此（程式其他地方不得寫死主題色）
const Theme THEMES[] = {
    { L"清爽辦公（淺）", false, Hex(0xF4F6F9), Hex(0xFFFFFF), Hex(0xCBD5E1), Hex(0x1E293B), Hex(0x475569), Hex(0x2563EB),
      { Hex(0x2563EB), Hex(0x0D7A5F), Hex(0xB45309), Hex(0x7E3AA0), Hex(0x0E7490), Hex(0xB23A48) }, Hex(0x2563EB), Hex(0x64748B) },
    { L"護眼紙張（淺）", false, Hex(0xF5F3EF), Hex(0xFFFFFF), Hex(0xCBD5E1), Hex(0x292524), Hex(0x57534E), Hex(0x0F766E),
      { Hex(0x0F766E), Hex(0x4D7C0F), Hex(0xB45309), Hex(0x86469C), Hex(0x0369A1), Hex(0xAA3E3E) }, Hex(0x0F766E), Hex(0x78716C) },
    { L"極簡冷灰（淺）", false, Hex(0xEEF2F6), Hex(0xFFFFFF), Hex(0xCBD5E1), Hex(0x0F172A), Hex(0x475569), Hex(0x0284C7),
      { Hex(0x0284C7), Hex(0x337864), Hex(0xA16207), Hex(0x6366F1), Hex(0x155E75), Hex(0x9F465A) }, Hex(0x0284C7), Hex(0x64748B) },
    { L"晨霧鼠尾草（淺）", false, Hex(0xF2F6F4), Hex(0xFFFFFF), Hex(0xCBD5E1), Hex(0x1B2B25), Hex(0x4A6158), Hex(0x059669),
      { Hex(0x059669), Hex(0x2F6690), Hex(0xA16207), Hex(0x7E3AA0), Hex(0x0E7490), Hex(0xA8475A) }, Hex(0x2F6690), Hex(0x64748B) },
    { L"溫潤砂岩（淺）", false, Hex(0xF8F4F0), Hex(0xFFFFFF), Hex(0xD6D3D1), Hex(0x2E231C), Hex(0x615247), Hex(0xC2410C),
      { Hex(0xC2410C), Hex(0x4D7C0F), Hex(0x0F766E), Hex(0x7E3AA0), Hex(0x0369A1), Hex(0x9F1D5A) }, Hex(0x2F6690), Hex(0x78716C) },
    { L"霧面薰衣（淺）", false, Hex(0xF5F3F8), Hex(0xFFFFFF), Hex(0xCBD5E1), Hex(0x241E30), Hex(0x574D68), Hex(0x6D28D9),
      { Hex(0x6D28D9), Hex(0x0D7A5F), Hex(0xB45309), Hex(0x2F6690), Hex(0x0E7490), Hex(0xB23A48) }, Hex(0x6D28D9), Hex(0x6B6480) },
    // 深色主題的邊框：白色 10% 預先與卡片色混合
    { L"沉穩石墨（深）", true, Hex(0x1E222A), Hex(0x282C34), Hex(0x3E4148), Hex(0xE2E8F0), Hex(0x94A3B8), Hex(0x38BDF8),
      { Hex(0x38BDF8), Hex(0x5EC8A8), Hex(0xE8A25C), Hex(0xC4A1F0), Hex(0x5FC4D8), Hex(0xF092A0) }, Hex(0x38BDF8), Hex(0xA3B1C6) },
    { L"柔和深綠（深）", true, Hex(0x1A201E), Hex(0x232B28), Hex(0x39403E), Hex(0xE2ECE9), Hex(0x9BB0A8), Hex(0x34D399),
      { Hex(0x34D399), Hex(0xB8CC6A), Hex(0xE8A25C), Hex(0xC4A1F0), Hex(0x5FC4D8), Hex(0xF092A0) }, Hex(0x7CB7F5), Hex(0xA3B1C6) },
    { L"午夜深藍（深）", true, Hex(0x141B29), Hex(0x1D273B), Hex(0x343D4F), Hex(0xE2E8F0), Hex(0x94A3B8), Hex(0x60A5FA),
      { Hex(0x60A5FA), Hex(0x5EC8A8), Hex(0xE8A25C), Hex(0xC4A1F0), Hex(0x5FC4D8), Hex(0xF092A0) }, Hex(0x60A5FA), Hex(0xA3B1C6) },
    { L"暖炭琥珀（深）", true, Hex(0x1F1D1B), Hex(0x2A2724), Hex(0x3F3D3A), Hex(0xEFECE6), Hex(0xA8A29E), Hex(0xF59E0B),
      { Hex(0xF59E0B), Hex(0x5EC8A8), Hex(0xB8CC6A), Hex(0xC4A1F0), Hex(0x5FC4D8), Hex(0xF092A0) }, Hex(0x7CB7F5), Hex(0xA3B1C6) },
};
const int THEME_N = (int)(sizeof THEMES / sizeof THEMES[0]);
int g_theme = 0;
UINT g_dpi = 96;
HFONT g_font = nullptr, g_bold = nullptr, g_fontBig = nullptr, g_head = nullptr, g_title = nullptr, g_mono = nullptr, g_monoB = nullptr;
HBRUSH g_brBg = nullptr, g_brCard = nullptr;
HIMAGELIST g_rowImg = nullptr;
std::map<int, int> g_btnClr;

static Gdiplus::Bitmap* g_logoBmp = nullptr;
static bool g_logoTried = false;

const Theme& T() { return THEMES[g_theme]; }
COLORREF COk()   { return T().dark ? Hex(0x4ADE80) : Hex(0x16A34A); }
COLORREF CWarn() { return T().dark ? Hex(0xFBBF24) : Hex(0xD97706); }
COLORREF CDel()  { return T().dark ? Hex(0xF87171) : Hex(0xDC2626); }
COLORREF CBlue() { return T().dark ? Hex(0x60A5FA) : Hex(0x2563EB); }

// 實色底上的文字：依亮度選黑或白以保對比
COLORREF OnColor(COLORREF c) {
    auto lin = [](int v) { double x = v / 255.0; return x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4); };
    double y = 0.2126 * lin(GetRValue(c)) + 0.7152 * lin(GetGValue(c)) + 0.0722 * lin(GetBValue(c));
    return y > 0.30 ? Hex(0x111111) : Hex(0xFFFFFF);
}

// 混色：pct% 的 a 加上其餘的 b
COLORREF Mix(COLORREF a, COLORREF b, int pct) {
    return RGB(
        (GetRValue(a) * pct + GetRValue(b) * (100 - pct)) / 100,
        (GetGValue(a) * pct + GetGValue(b) * (100 - pct)) / 100,
        (GetBValue(a) * pct + GetBValue(b) * (100 - pct)) / 100);
}

// 按鈕與選單的四種狀態色：一般、懸停、按下、停用
COLORREF StateColor(COLORREF c, bool hot, bool down, bool disabled) {
    if (disabled) return Mix(c, T().card, 30);
    if (down) return Mix(c, Hex(0x000000), 72);
    if (hot) return Mix(c, T().dark ? Hex(0xFFFFFF) : Hex(0x000000), 87);
    return c;
}

COLORREF Ink(COLORREF c) { return T().dark ? c : Mix(c, T().text, 75); }

int S(int v) { return MulDiv(v, (int)g_dpi, 96); }
RECT SR(const RECT& r) { return RECT{ S(r.left), S(r.top), S(r.right), S(r.bottom) }; }

void Fill(HDC dc, RECT r, COLORREF c) {
    HBRUSH b = CreateSolidBrush(c);
    FillRect(dc, &r, b);
    DeleteObject(b);
}

Gdiplus::Color GC(COLORREF c) {
    return Gdiplus::Color(255, GetRValue(c), GetGValue(c), GetBValue(c));
}

// 反鋸齒圓角矩形；edge 為 CLR_NONE 表示不畫框線
void Round(HDC dc, RECT r, int rad, COLORREF fill, COLORREF edge) {
    Gdiplus::Graphics g(dc);
    g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    Gdiplus::REAL x = r.left + 0.5f, y = r.top + 0.5f;
    Gdiplus::REAL w = (Gdiplus::REAL)(r.right - r.left - 1), h = (Gdiplus::REAL)(r.bottom - r.top - 1), d = (Gdiplus::REAL)(rad * 2);
    Gdiplus::GraphicsPath p;
    p.AddArc(x, y, d, d, 180, 90);
    p.AddArc(x + w - d, y, d, d, 270, 90);
    p.AddArc(x + w - d, y + h - d, d, d, 0, 90);
    p.AddArc(x, y + h - d, d, d, 90, 90);
    p.CloseFigure();
    Gdiplus::SolidBrush br(GC(fill));
    g.FillPath(&br, &p);
    if (edge != CLR_NONE) {
        Gdiplus::Pen pen(GC(edge));
        g.DrawPath(&pen, &p);
    }
}

void Text(HDC dc, const wchar_t* s, RECT r, HFONT f, COLORREF c, UINT fmt) {
    HGDIOBJ of = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, c);
    DrawTextW(dc, s, -1, &r, fmt | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    SelectObject(dc, of);
}

// 數字等 ASCII 段落用等寬字型，中文用介面字型（Consolas 沒有中文字形）
void TextMix(HDC dc, const wchar_t* s, RECT r, COLORREF c) {
    for (size_t i = 0, n = wcslen(s), j; i < n && r.left < r.right; i = j) {
        bool a = s[i] < 128;
        for (j = i + 1; j < n && (s[j] < 128) == a; j++) {}
        wstring run(s + i, j - i);
        HFONT f = a ? g_mono : g_font;
        HGDIOBJ of = SelectObject(dc, f);
        SIZE sz{};
        GetTextExtentPoint32W(dc, run.c_str(), (int)run.size(), &sz);
        SelectObject(dc, of);
        Text(dc, run.c_str(), r, f, c, DT_LEFT);
        r.left += sz.cx;
    }
}

int MixWidth(HDC dc, const wchar_t* s) {
    int w = 0;
    for (size_t i = 0, n = wcslen(s), j; i < n; i = j) {
        bool a = s[i] < 128;
        for (j = i + 1; j < n && (s[j] < 128) == a; j++) {}
        SelectObject(dc, a ? g_mono : g_font);
        SIZE sz{};
        GetTextExtentPoint32W(dc, s + i, (int)(j - i), &sz);
        w += sz.cx;
    }
    return w;
}

bool IsHot(HWND h) { return GetPropW(h, L"hot") != nullptr; }

// 清單格線依主題自繪（系統格線在深色底上過亮）
void DrawGrid(HWND h, HDC dc) {
    HWND hd = ListView_GetHeader(h);
    RECT cr, hr;
    GetClientRect(h, &cr);
    GetWindowRect(hd, &hr);
    MapWindowPoints(nullptr, h, (POINT*)&hr, 2);
    int top = hr.bottom, rowH = S(24), y = top;
    RECT ir;
    if (ListView_GetItemCount(h) && ListView_GetItemRect(h, ListView_GetTopIndex(h), &ir, LVIR_BOUNDS)) {
        y = ir.top;
        rowH = std::max<int>(1, ir.bottom - ir.top);
    }
    COLORREF c = Mix(T().border, T().card, 70);
    for (y += rowH; y < cr.bottom; y += rowH) if (y > top) { RECT l{ 0, y - 1, cr.right, y }; Fill(dc, l, c); }
    for (int i = 0, n = Header_GetItemCount(hd); i < n; i++) {
        RECT r;
        Header_GetItemRect(hd, i, &r);
        MapWindowPoints(hd, h, (POINT*)&r, 2);
        RECT l{ r.right - 1, top, r.right, cr.bottom };
        Fill(dc, l, c);
    }
}

// 畫訊號三角形與文字（依 DPI 縮放、反鋸齒）
void DrawSig(HDC dc, RECT rc, int lv, const wchar_t* txt) {
    int w = S(12), sp = S(15);
    COLORREF clr = Ink(lv == 1 ? COk() : lv == 2 ? CWarn() : CDel());
    int on = 4 - lv, x = rc.left + S(8), yb = rc.top + (rc.bottom - rc.top + w) / 2;
    {
        Gdiplus::Graphics g(dc);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        for (int i = 0; i < 3; i++) {
            Gdiplus::SolidBrush b(GC(i < on ? clr : T().border));
            Gdiplus::Point pt[3] = { { x, yb }, { x + w, yb }, { x + w / 2, yb - w } };
            g.FillPolygon(&b, pt, 3);
            x += sp;
        }
    }
    RECT tr = rc;
    tr.left = x + S(4);
    TextMix(dc, txt, tr, clr);
}

void DrawBtn(DRAWITEMSTRUCT* d) {
    RECT r = d->rcItem;
    Buffered(d->hDC, r, [&](HDC dc) {
        wchar_t txt[64];
        GetWindowTextW(d->hwndItem, txt, 64);
        bool off = (d->itemState & ODS_DISABLED) != 0, down = (d->itemState & ODS_SELECTED) != 0;
        int k = g_btnClr[d->CtlID];
        COLORREF base = k == BK_OK ? COk() : k == BK_WARN ? CWarn() : k == BK_DEL ? CDel() : k == BK_SLATE ? T().slate : T().primary;
        COLORREF bg = StateColor(base, IsHot(d->hwndItem), down, off);
        Fill(dc, r, T().card);
        Round(dc, r, S(8), bg);
        if ((d->itemState & ODS_FOCUS) && !(d->itemState & ODS_NOFOCUSRECT)) {
            RECT in = r;
            InflateRect(&in, -S(3), -S(3));
            Round(dc, in, S(6), bg, OnColor(base));
        }
        Text(dc, txt, r, g_bold, off ? Mix(T().sub, bg, 70) : OnColor(base), DT_CENTER);
    });
}

void EditFrame(HDC dc, const RECT& r, HWND e) {
    bool off = !IsWindowEnabled(e);
    Round(dc, r, S(8), off ? T().bg : T().card, !off && (GetFocus() == e || IsHot(e)) ? T().accent : T().border);
}

static HFONT MkFont(int px, int weight, const wchar_t* face) {
    return CreateFontW(-S(px), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, face);
}

void MakeFonts() {
    const wchar_t* ui = L"Microsoft JhengHei UI";
    g_font = MkFont(14, FW_NORMAL, ui);
    g_bold = MkFont(14, FW_BOLD, ui);
    g_fontBig = MkFont(16, FW_NORMAL, ui);
    g_head = MkFont(16, FW_BOLD, ui);
    g_title = MkFont(20, FW_BOLD, ui);
    g_mono = MkFont(14, FW_NORMAL, L"Consolas");
    g_monoB = MkFont(16, FW_BOLD, L"Consolas");
}

void ThemeTitle(HWND h) {   // Windows 10 不支援標題列顏色時忽略失敗
    BOOL dark = T().dark;
    COLORREF bg = T().bg, fg = T().text;
    DwmSetWindowAttribute(h, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    DwmSetWindowAttribute(h, 35 /* DWMWA_CAPTION_COLOR */, &bg, sizeof bg);
    DwmSetWindowAttribute(h, 36 /* DWMWA_TEXT_COLOR */, &fg, sizeof fg);
}

void StyleList(HWND h) {
    ListView_SetExtendedListViewStyle(h, LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER);
    ListView_SetBkColor(h, T().card);
    ListView_SetTextBkColor(h, T().card);
    ListView_SetTextColor(h, T().text);
    SetWindowTheme(h, T().dark ? L"DarkMode_Explorer" : L"Explorer", nullptr);
    ListView_SetImageList(h, g_rowImg, LVSIL_SMALL);
    SetWindowSubclass(h, ListProc, 1, 0);
}

// 載入內嵌的 PNG（資源 2），只載入一次
Gdiplus::Bitmap* LoadLogo() {
    if (!g_logoTried) {
        g_logoTried = true;
        if (HRSRC r = FindResourceW(nullptr, MAKEINTRESOURCEW(2), RT_RCDATA))
            if (HGLOBAL g = LoadResource(nullptr, r))
                if (IStream* st = SHCreateMemStream((const BYTE*)LockResource(g), SizeofResource(nullptr, r))) {
                    g_logoBmp = Gdiplus::Bitmap::FromStream(st);
                    if (g_logoBmp && g_logoBmp->GetLastStatus() != Gdiplus::Ok) {
                        delete g_logoBmp;
                        g_logoBmp = nullptr;
                    }
                    st->Release();
                }
    }
    return g_logoBmp;
}

HICON MakeTrayIcon(bool ld, bool lu) {
    int sz = GetSystemMetrics(SM_CXSMICON);
    if (sz < 16) sz = 16;
    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = sz;
    bi.bmiHeader.biHeight = -sz;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void* bits = nullptr;
    HDC sdc = GetDC(nullptr);
    HDC dc = CreateCompatibleDC(sdc);
    HBITMAP bm = CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &bits, nullptr, 0);
    HGDIOBJ ob = SelectObject(dc, bm);
    HICON base = (HICON)LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1), IMAGE_ICON, sz, sz, 0);
    DrawIconEx(dc, 0, 0, base, sz, sz, 0, nullptr, DI_NORMAL);
    GdiFlush();
    DWORD* px = (DWORD*)bits;
    for (int i = 0; i < sz * sz; i++) if (px[i] & 0x00FFFFFF) px[i] |= 0xFF000000;   // GDI 不保留 alpha：有顏色的點設為不透明
    int h = sz / 3;
    for (int y = sz - h; y < sz; y++) for (int x = 0; x < sz; x++) px[y * sz + x] = 0xFF202020;
    for (int y = sz - h + 1; y < sz - 1; y++) for (int x = 1; x < sz - 1; x++) {
        if (x == sz / 2 - 1 || x == sz / 2) continue;
        bool left = x < sz / 2;
        px[y * sz + x] = left ? (ld ? 0xFF00DC3C : 0xFF606060) : (lu ? 0xFF3C8CFF : 0xFF606060);
    }
    // 單色遮罩點陣圖以零初始化（每列 16-bit 對齊），避免未定義記憶體內容
    vector<BYTE> maskBits(((sz + 15) / 16) * 2 * sz, 0);
    HBITMAP mk = CreateBitmap(sz, sz, 1, 1, maskBits.data());
    ICONINFO ii{};
    ii.fIcon = TRUE;
    ii.hbmMask = mk;
    ii.hbmColor = bm;
    HICON ic = CreateIconIndirect(&ii);
    DeleteObject(mk);
    SelectObject(dc, ob);
    DeleteObject(bm);
    DeleteDC(dc);
    ReleaseDC(nullptr, sdc);
    if (base) DestroyIcon(base);
    return ic;
}

void FreeThemeResources() {
    if (g_logoBmp) { delete g_logoBmp; g_logoBmp = nullptr; }
    if (g_brBg) { DeleteObject(g_brBg); g_brBg = nullptr; }
    if (g_brCard) { DeleteObject(g_brCard); g_brCard = nullptr; }
    if (g_rowImg) { ImageList_Destroy(g_rowImg); g_rowImg = nullptr; }
    HFONT* fs[] = { &g_font, &g_bold, &g_fontBig, &g_head, &g_title, &g_mono, &g_monoB };
    for (auto* fp : fs) if (*fp) { DeleteObject(*fp); *fp = nullptr; }
}

static void InvalidateAround(HWND h) {   // 輸入框外框畫在父視窗上
    HWND p = GetParent(h);
    RECT r;
    GetWindowRect(h, &r);
    MapWindowPoints(nullptr, p, (POINT*)&r, 2);
    InflateRect(&r, S(12), S(12));
    InvalidateRect(p, &r, FALSE);
}

// kind：1 按鈕、2 核取方塊、3 下拉選單、4 輸入框
LRESULT CALLBACK CtlProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR kind, DWORD_PTR) {
    if (m == WM_MOUSEMOVE && !IsHot(h)) {
        SetPropW(h, L"hot", (HANDLE)1);
        TRACKMOUSEEVENT t{ sizeof t, TME_LEAVE, h, 0 };
        TrackMouseEvent(&t);
        if (kind == 4) InvalidateAround(h);
        else InvalidateRect(h, nullptr, FALSE);
    }
    if (m == WM_MOUSELEAVE) {
        RemovePropW(h, L"hot");
        if (kind == 4) InvalidateAround(h);
        else InvalidateRect(h, nullptr, FALSE);
    }
    if (m == WM_NCDESTROY) {
        RemovePropW(h, L"hot");
        RemoveWindowSubclass(h, CtlProc, kind);
    }
    if (kind == 1) return DefSubclassProc(h, m, w, l);
    if (kind == 4) {
        LRESULT r = DefSubclassProc(h, m, w, l);
        if (m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_ENABLE) InvalidateAround(h);
        return r;
    }
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC pdc = BeginPaint(h, &ps);
        RECT r;
        GetClientRect(h, &r);
        Buffered(pdc, r, [&](HDC dc) {
            bool off = !IsWindowEnabled(h), hot = IsHot(h), focus = GetFocus() == h;
            Fill(dc, r, GetDlgCtrlID(h) == ID_THEME ? T().bg : T().card);
            COLORREF fg = off ? Mix(T().sub, T().card, 50) : T().text;
            if (kind == 2) {
                bool on = SendMessageW(h, BM_GETCHECK, 0, 0) == BST_CHECKED;
                bool down = (SendMessageW(h, BM_GETSTATE, 0, 0) & BST_PUSHED) != 0;
                int k = S(18), top = (r.bottom - k) / 2;
                RECT box{ 0, top, k, top + k };
                COLORREF face = on ? StateColor(T().accent, hot, down, off) : off ? T().bg : down ? Mix(T().accent, T().card, 28) : hot ? Mix(T().accent, T().card, 12) : T().card;
                Round(dc, box, S(4), face, on ? face : (hot || focus) && !off ? T().accent : Mix(T().sub, T().card, 55));
                if (on) Text(dc, L"✓", box, g_bold, OnColor(T().accent), DT_CENTER);
                wchar_t s[128];
                GetWindowTextW(h, s, 128);
                RECT t = r;
                t.left = k + S(8);
                Text(dc, s, t, g_font, fg, DT_LEFT);
            } else {
                bool open = SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0) != 0;
                COLORREF face = off ? T().bg : open ? Mix(T().accent, T().card, 20) : hot ? Mix(T().accent, T().card, 8) : T().card;
                Round(dc, r, S(8), face, (hot || open || focus) && !off ? T().accent : T().border);
                wchar_t s[256] = L"";
                int i = (int)SendMessageW(h, CB_GETCURSEL, 0, 0);
                if (i >= 0 && SendMessageW(h, CB_GETLBTEXTLEN, i, 0) < 256) SendMessageW(h, CB_GETLBTEXT, i, (LPARAM)s);
                RECT t = r;
                t.left += S(10);
                t.right -= S(24);
                Text(dc, s, t, g_font, fg, DT_LEFT | DT_END_ELLIPSIS);
                RECT a = r;
                a.left = r.right - S(26);
                Text(dc, L"▾", a, g_bold, off ? fg : T().sub, DT_CENTER);
            }
        });
        EndPaint(h, &ps);
        return 0;
    }
    LRESULT res = DefSubclassProc(h, m, w, l);
    switch (m) {
    case BM_SETCHECK: case BM_SETSTATE: case CB_SETCURSEL: case CB_RESETCONTENT: case CB_ADDSTRING: case CB_SHOWDROPDOWN:
    case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_LBUTTONDBLCLK: case WM_KEYDOWN: case WM_KEYUP: case WM_SETFOCUS:
    case WM_KILLFOCUS: case WM_ENABLE: case WM_CAPTURECHANGED: case WM_UPDATEUISTATE: case WM_SETTEXT: case WM_MOUSEWHEEL:
        InvalidateRect(h, nullptr, FALSE);
    }
    return res;
}

// 清單：標題列依主題自繪（含懸停、按下、排序箭頭）
LRESULT CALLBACK ListProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    if (m == WM_NCDESTROY) RemoveWindowSubclass(h, ListProc, id);
    if (m == WM_NOTIFY && ((NMHDR*)l)->code == NM_CUSTOMDRAW && ((NMHDR*)l)->hwndFrom == ListView_GetHeader(h)) {
        auto* cd = (NMCUSTOMDRAW*)l;
        HWND hd = cd->hdr.hwndFrom;
        COLORREF face = Mix(T().border, T().card, 30);
        if (cd->dwDrawStage == CDDS_PREPAINT) { Fill(cd->hdc, cd->rc, face); return CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT; }
        if (cd->dwDrawStage == CDDS_ITEMPREPAINT) {
            int i = (int)cd->dwItemSpec;
            RECT r = cd->rc;
            HDHITTESTINFO ht{};
            GetCursorPos(&ht.pt);
            ScreenToClient(hd, &ht.pt);
            bool hot = (int)SendMessageW(hd, HDM_HITTEST, 0, (LPARAM)&ht) == i && (ht.flags & HHT_ONHEADER);
            bool down = (cd->uItemState & CDIS_SELECTED) != 0;
            Fill(cd->hdc, r, down ? Mix(T().accent, face, 30) : hot ? Mix(T().accent, face, 14) : face);
            RECT ln{ r.right - 1, r.top + S(5), r.right, r.bottom - S(5) };
            Fill(cd->hdc, ln, T().border);
            wchar_t s[96] = L"";
            HDITEMW hi{};
            hi.mask = HDI_TEXT | HDI_FORMAT;
            hi.pszText = s;
            hi.cchTextMax = 96;
            Header_GetItem(hd, i, &hi);
            RECT t = r;
            t.left += S(8);
            t.right -= S(6);
            if (hi.fmt & (HDF_SORTUP | HDF_SORTDOWN)) {
                Text(cd->hdc, hi.fmt & HDF_SORTUP ? L"▲" : L"▼", t, g_font, T().accent, DT_RIGHT);
                t.right -= S(18);
            }
            Text(cd->hdc, s, t, g_bold, T().sub, DT_LEFT | DT_END_ELLIPSIS);
            return CDRF_SKIPDEFAULT;
        }
        if (cd->dwDrawStage == CDDS_POSTPAINT) {
            RECT last{};
            int n = Header_GetItemCount(hd);
            if (n) Header_GetItemRect(hd, n - 1, &last);
            RECT cr;
            GetClientRect(hd, &cr);
            cr.left = last.right;
            if (cr.left < cr.right) Fill(cd->hdc, cr, face);
        }
        return CDRF_DODEFAULT;
    }
    return DefSubclassProc(h, m, w, l);
}

// 自繪頁籤列：圓角頁籤（一般／懸停／按下／選中），雙緩衝
LRESULT CALLBACK TabProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
    static int hot = -1;
    static bool down = false;
    if (m == WM_NCDESTROY) RemoveWindowSubclass(h, TabProc, id);
    if (m == WM_MOUSEMOVE || m == WM_LBUTTONDOWN || m == WM_LBUTTONUP || m == WM_MOUSELEAVE) {
        int i = -1;
        if (m != WM_MOUSELEAVE) {
            TCHITTESTINFO ht{ { (short)LOWORD(l), (short)HIWORD(l) }, 0 };
            i = TabCtrl_HitTest(h, &ht);
        }
        if (m == WM_MOUSEMOVE) {
            TRACKMOUSEEVENT t{ sizeof t, TME_LEAVE, h, 0 };
            TrackMouseEvent(&t);
        }
        bool d = m == WM_LBUTTONDOWN || (down && m == WM_MOUSEMOVE && (w & MK_LBUTTON));
        if (i != hot || d != down) { hot = i; down = d; InvalidateRect(h, nullptr, FALSE); }
    }
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC pdc = BeginPaint(h, &ps);
        RECT cr;
        GetClientRect(h, &cr);
        Buffered(pdc, cr, [&](HDC dc) {
            Fill(dc, cr, T().bg);
            int sel = TabCtrl_GetCurSel(h), n = TabCtrl_GetItemCount(h);
            for (int i = 0; i < n; i++) {
                RECT r;
                TabCtrl_GetItemRect(h, i, &r);
                bool s = i == sel, ho = i == hot;
                COLORREF c = T().tab[i % 6];
                COLORREF bg = s ? StateColor(c, ho, ho && down, false) : Mix(c, T().card, (ho ? (down ? 36 : 24) : 11) + (T().dark ? 7 : 0));
                RECT t{ r.left, 0, r.right - S(2), S(32) };
                Round(dc, t, S(8), bg);
                wchar_t txt[64] = L"";
                TCITEMW ti{};
                ti.mask = TCIF_TEXT;
                ti.pszText = txt;
                ti.cchTextMax = 64;
                TabCtrl_GetItem(h, i, &ti);
                Text(dc, txt, t, g_bold, s ? OnColor(c) : Mix(c, T().text, 70), DT_CENTER);
            }
        });
        EndPaint(h, &ps);
        return 0;
    }
    LRESULT res = DefSubclassProc(h, m, w, l);
    if (m == TCM_SETCURSEL || m == WM_KEYDOWN) InvalidateRect(h, nullptr, FALSE);
    return res;
}
