//! 把 assets/icon.ico 编进 Windows 可执行文件（资源 id 1 = 应用图标）。
//!
//! 工具链是 x86_64-pc-windows-gnu，用 windres 生成 COFF 目标文件后直接链接；
//! 找不到 windres 时只告警（程序照常构建，桌面快捷方式另有 icon.ico 兜底）。

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico = manifest.join("../../assets/icon.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = match ico.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            println!("cargo:warning=缺少 assets/icon.ico（先运行 scripts/make-icon.ps1），本次不嵌入图标");
            return;
        }
    };
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc = out.join("app_icon.rc");
    let rc_text = format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "/"));
    if fs::write(&rc, rc_text).is_err() {
        return;
    }
    let obj = out.join("app_icon.o");
    for exe in ["x86_64-w64-mingw32-windres", "windres"] {
        if let Ok(status) = Command::new(exe).arg("-i").arg(&rc).arg("-o").arg(&obj).arg("-O").arg("coff").status() {
            if status.success() {
                println!("cargo:rustc-link-arg={}", obj.display());
                println!("cargo:rerun-if-changed={}", rc.display());
                return;
            }
        }
    }
    println!("cargo:warning=找不到 windres，可执行文件将不带自定义图标（快捷方式仍用 icon.ico）");
}
