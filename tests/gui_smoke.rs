// GUI 冒煙測試：完整啟動主視窗、執行 4 秒訊息迴圈（驗證背景 WMI 列舉、流量更新、系統匣燈號與 6 頁籤切換皆無崩潰）

#[test]
fn test_gui_window_lifecycle_4s() {
    nic_switch::gui::run_gui_smoke_test(4000);
}
