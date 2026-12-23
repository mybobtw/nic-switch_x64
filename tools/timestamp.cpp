// 輸出建置版本號 YYYYMMDD_HHMMSS（本地時間），供 build.bat 使用
#include <cstdio>
#include <ctime>
int main() {
    time_t t = time(nullptr); tm m; localtime_s(&m, &t);
    char s[32]; strftime(s, sizeof s, "%Y%m%d_%H%M%S", &m);
    puts(s);
}
