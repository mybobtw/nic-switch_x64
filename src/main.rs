// nic-switch_x64 單一執行檔入口（GUI + CLI 共用，MSVC x64）
#![windows_subsystem = "windows"]

fn main() {
    nic_switch::gui::run_app();
}
