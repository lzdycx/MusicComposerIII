//! 桌面窗口入口（无控制台）：双击即打开本机编曲工作站。
#![windows_subsystem = "windows"]

fn main() {
    mc_host::app::run("app");
}
