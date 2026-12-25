#pragma once
#include "common.h"
#include <algorithm>
#include <cmath>
using std::min;
using std::max;
#include <shlwapi.h>
#include <gdiplus.h>
#include <uxtheme.h>
#include <dwmapi.h>

enum BtnKind { BK_PRIMARY = 1, BK_OK, BK_WARN, BK_DEL, BK_SLATE };

struct Theme {
    const wchar_t* name;
    bool dark;
    COLORREF bg, card, border, text, sub, accent, tab[6], primary, slate;
};

constexpr COLORREF Hex(unsigned v) {
    return ((v >> 16) & 0xFF) | (v & 0xFF00) | ((v & 0xFF) << 16);
}

extern const Theme THEMES[];
extern const int THEME_N;
extern int g_theme;
extern UINT g_dpi;
extern HFONT g_font, g_bold, g_fontBig, g_head, g_title, g_mono, g_monoB;
extern HBRUSH g_brBg, g_brCard;
extern HIMAGELIST g_rowImg;

const Theme& T();
constexpr COLORREF LOGO_PLATE = Hex(0xF0F0F0);   // 深色主題下 logo／圖示的淺色襯底

COLORREF COk();
COLORREF CWarn();
COLORREF CDel();
COLORREF CBlue();
COLORREF OnColor(COLORREF c);
COLORREF Mix(COLORREF a, COLORREF b, int pct);
COLORREF StateColor(COLORREF c, bool hot, bool down, bool disabled);
COLORREF Ink(COLORREF c);

int S(int v);
RECT SR(const RECT& r);
void Fill(HDC dc, RECT r, COLORREF c);
Gdiplus::Color GC(COLORREF c);
void Round(HDC dc, RECT r, int rad, COLORREF fill, COLORREF edge = CLR_NONE);
void Text(HDC dc, const wchar_t* s, RECT r, HFONT f, COLORREF c, UINT fmt);
void TextMix(HDC dc, const wchar_t* s, RECT r, COLORREF c);
int MixWidth(HDC dc, const wchar_t* s);

// 雙緩衝：先畫到記憶體點陣圖，再一次貼上
template<class F>
inline void Buffered(HDC dc, const RECT& r, F draw) {
    HDC m = CreateCompatibleDC(dc);
    HBITMAP b = CreateCompatibleBitmap(dc, std::max<int>(1, r.right - r.left), std::max<int>(1, r.bottom - r.top));
    HGDIOBJ ob = SelectObject(m, b);
    SetViewportOrgEx(m, -r.left, -r.top, nullptr);
    draw(m);
    BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, m, r.left, r.top, SRCCOPY);
    SelectObject(m, ob);
    DeleteObject(b);
    DeleteDC(m);
}

bool IsHot(HWND h);
void DrawGrid(HWND h, HDC dc);

// 清單共用自繪：整列由程式繪製，選取色不受系統佈景影響。cell 回傳 true 表示該欄已自行畫完
struct Cell {
    COLORREF fg;
    HFONT font;
    bool mono;
};

template<class F>
inline LRESULT DrawList(NMLVCUSTOMDRAW* cd, F cell) {
    HWND h = cd->nmcd.hdr.hwndFrom;
    HDC dc = cd->nmcd.hdc;
    if (cd->nmcd.dwDrawStage == CDDS_PREPAINT) return CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT;
    if (cd->nmcd.dwDrawStage == CDDS_POSTPAINT) { DrawGrid(h, dc); return CDRF_DODEFAULT; }
    if (cd->nmcd.dwDrawStage != CDDS_ITEMPREPAINT) return CDRF_DODEFAULT;
    int row = (int)cd->nmcd.dwItemSpec;
    RECT rr;
    if (!ListView_GetItemRect(h, row, &rr, LVIR_BOUNDS)) return CDRF_DODEFAULT;
    bool sel = (ListView_GetItemState(h, row, LVIS_SELECTED) & LVIS_SELECTED) != 0;
    COLORREF bk = sel ? Mix(T().accent, T().card, T().dark ? 28 : 16) : T().card;
    Fill(dc, rr, bk);
    HWND hd = ListView_GetHeader(h);
    for (int col = 0, n = Header_GetItemCount(hd); col < n; col++) {
        RECT r;
        Header_GetItemRect(hd, col, &r);
        MapWindowPoints(hd, h, (POINT*)&r, 2);
        r.top = rr.top;
        r.bottom = rr.bottom;
        wchar_t s[512] = L"";
        ListView_GetItemText(h, row, col, s, 512);
        Cell k{ T().text, g_font, false };
        if (cell(row, col, s, r, dc, bk, k)) continue;
        r.left += S(8);
        r.right -= S(6);
        if (r.left >= r.right) continue;
        if (k.mono) TextMix(dc, s, r, k.fg);
        else Text(dc, s, r, k.font, k.fg, DT_LEFT | DT_END_ELLIPSIS);
    }
    if (sel) {
        RECT bar{ rr.left, rr.top, rr.left + S(3), rr.bottom };
        Fill(dc, bar, T().accent);
    }
    return CDRF_SKIPDEFAULT;
}

void DrawSig(HDC dc, RECT rc, int lv, const wchar_t* txt);
void DrawBtn(DRAWITEMSTRUCT* d);
void EditFrame(HDC dc, const RECT& r, HWND e);
void MakeFonts();
void ThemeTitle(HWND h);
void StyleList(HWND h);
Gdiplus::Bitmap* LoadLogo();
HICON MakeTrayIcon(bool ld, bool lu);
void FreeThemeResources();

LRESULT CALLBACK CtlProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR kind, DWORD_PTR);
LRESULT CALLBACK ListProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR);
LRESULT CALLBACK TabProc(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR);
