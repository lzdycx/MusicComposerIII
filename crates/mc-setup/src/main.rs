//! Music Composer III 安装程序（自解压）。
//!
//! 打包：`music-composer-iii-setup --pack <程序目录> <输出.exe>` 会把目录打成自定义容器，
//!       追加到本程序副本末尾并写入 24 字节页脚（魔数 + 偏移 + 长度）。
//! 安装：双击运行（或 `--silent`）→ 解压到 `%LOCALAPPDATA%\Programs\MusicComposerIII`，
//!       写卸载信息、建开始菜单 / 桌面快捷方式，然后启动桌面窗口版。
//! 卸载：`music-composer-iii-setup --uninstall`。

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const MAGIC: &[u8; 8] = b"MC3SETUP";
const FOOTER: u64 = 24;
const APP_NAME: &str = "Music Composer III";
const APP_EXE: &str = "music-composer-iii-app.exe";
const CLI_EXE: &str = "music-composer-iii.exe";
/// 安装目录里的高清图标（快捷方式与「设置 → 应用」优先用它）
const ICON_FILE: &str = "icon.ico";
const UNINST_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MusicComposerIII";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();

    if flag("--pack") {
        let dir = value("--pack").map(PathBuf::from);
        let out = value("--out").map(PathBuf::from);
        match (dir, out) {
            (Some(dir), Some(out)) => match pack(&dir, &out) {
                Ok(n) => println!("已生成安装包：{}（{} 个文件，{:.1} MB）", out.display(), n.0, n.1 as f64 / 1_048_576.0),
                Err(e) => {
                    eprintln!("打包失败：{e}");
                    std::process::exit(1);
                }
            },
            _ => {
                eprintln!("用法：--pack <目录> --out <安装包.exe>");
                std::process::exit(2);
            }
        }
        return;
    }
    if flag("--uninstall") {
        uninstall(flag("--silent"), value("--dir").map(PathBuf::from));
        return;
    }
    let silent = flag("--silent");
    let no_launch = flag("--no-launch");
    let target = value("--dir").map(PathBuf::from).unwrap_or_else(default_dir);
    if !silent {
        let ok = message(
            &format!("将把 {} 安装到：\n{}\n\n包含程序、界面与内置采样音色库。\n\n继续安装？", APP_NAME, target.display()),
            "安装 Music Composer III",
            0x0000_0004 | 0x0000_0001,
        );
        if ok != 6 {
            return;
        }
    }
    match install(&target, |p| {
        if !silent {
            print!("\r解压中… {:.0}%", p * 100.0);
            let _ = std::io::stdout().flush();
        }
    }) {
        Ok(stats) => {
            if !silent {
                println!("\r解压完成：{} 个文件 / {:.1} MB", stats.0, stats.1 as f64 / 1_048_576.0);
            }
            // 优先用无控制台的窗口版；没有时退回命令行版
            let exe = if target.join(APP_EXE).exists() { target.join(APP_EXE) } else { target.join(CLI_EXE) };
            if let Err(e) = write_shortcuts(&exe) {
                eprintln!("创建快捷方式失败（不影响使用）：{e}");
            }
            if let Err(e) = write_uninstall_entry(&target, &exe) {
                eprintln!("写卸载信息失败（不影响使用）：{e}");
            }
            if !no_launch {
                let mut cmd = Command::new(&exe);
                if exe.file_name().map(|n| n == CLI_EXE).unwrap_or(false) {
                    cmd.arg("app");
                }
                match cmd.current_dir(&target).spawn() {
                    Ok(_) => {
                        if !silent {
                            message(&format!("{} 已安装并启动。\n\n开始菜单与桌面已创建快捷方式；设置 → 应用 里可卸载。", APP_NAME), "安装完成", 0x0000_0040);
                        }
                    }
                    Err(e) => {
                        let msg = format!("安装完成，但启动失败：{e}\n\n请直接运行 {}", exe.display());
                        if silent {
                            eprintln!("{msg}");
                        } else {
                            message(&msg, "安装完成", 0x0000_0030);
                        }
                    }
                }
            }
        }
        Err(e) => {
            let msg = format!("安装失败：{e}");
            if silent {
                eprintln!("{msg}");
                std::process::exit(1);
            }
            message(&msg, "安装失败", 0x0000_0010);
        }
    }
}

fn default_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Programs").join("MusicComposerIII")
}

/// 读出自身尾部的容器并解压
fn install(target: &Path, mut progress: impl FnMut(f32)) -> Result<(usize, u64), String> {
    let exe = std::env::current_exe().map_err(|e| format!("取不到安装程序路径：{e}"))?;
    let mut file = fs::File::open(&exe).map_err(|e| format!("打不开安装程序：{e}"))?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size < FOOTER {
        return Err("安装包不完整（缺少负载页脚）。请用 --pack 重新打包。".into());
    }
    let mut footer = [0u8; FOOTER as usize];
    file.seek(SeekFrom::End(-(FOOTER as i64))).map_err(|e| e.to_string())?;
    file.read_exact(&mut footer).map_err(|e| e.to_string())?;
    if &footer[0..8] != MAGIC {
        return Err("这个文件不含安装负载（可能被截断）。请从官方安装包运行，或用 --pack 打包。".into());
    }
    let offset = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    let len = u64::from_le_bytes(footer[16..24].try_into().unwrap());
    if offset + len > size {
        return Err("安装负载越界（文件被截断？）".into());
    }
    file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;

    fs::create_dir_all(target).map_err(|e| format!("创建安装目录失败：{e}"))?;
    let mut count = 0usize;
    let mut total = 0u64;
    let mut consumed = 0u64;
    loop {
        if consumed >= len {
            break;
        }
        let mut nbuf = [0u8; 4];
        file.read_exact(&mut nbuf).map_err(|e| format!("读包失败：{e}"))?;
        let name_len = u32::from_le_bytes(nbuf) as usize;
        let mut name = vec![0u8; name_len];
        file.read_exact(&mut name).map_err(|e| e.to_string())?;
        let mut sbuf = [0u8; 8];
        file.read_exact(&mut sbuf).map_err(|e| e.to_string())?;
        let data_len = u64::from_le_bytes(sbuf) as usize;
        let name = String::from_utf8(name).map_err(|_| "包内文件名损坏".to_string())?;
        if name.contains("..") || name.starts_with('/') || name.contains(':') {
            return Err(format!("包内路径非法：{name}"));
        }
        let dest = target.join(&name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录 {} 失败：{e}", parent.display()))?;
        }
        let mut data = vec![0u8; data_len];
        file.read_exact(&mut data).map_err(|e| e.to_string())?;
        fs::write(&dest, &data).map_err(|e| format!("写入 {} 失败：{e}", dest.display()))?;
        count += 1;
        total += data_len as u64;
        consumed += 4 + name_len as u64 + 8 + data_len as u64;
        progress((consumed as f32 / len as f32).min(1.0));
    }
    Ok((count, total))
}

/// 把目录打成容器追加到自身副本后面
fn pack(dir: &Path, out: &Path) -> Result<(usize, u64), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut entries: Vec<(String, PathBuf, u64)> = Vec::new();
    collect(dir, dir, &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut payload = fs::File::create(out.with_extension("payload.tmp")).map_err(|e| format!("创建负载失败：{e}"))?;
    let mut total = 0u64;
    for (rel, path, len) in &entries {
        payload.write_all(&(rel.as_bytes().len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        payload.write_all(rel.as_bytes()).map_err(|e| e.to_string())?;
        payload.write_all(&len.to_le_bytes()).map_err(|e| e.to_string())?;
        let mut f = fs::File::open(path).map_err(|e| format!("读 {} 失败：{e}", path.display()))?;
        std::io::copy(&mut f, &mut payload).map_err(|e| e.to_string())?;
        total += len;
    }
    payload.flush().map_err(|e| e.to_string())?;
    drop(payload);

    let payload_path = out.with_extension("payload.tmp");
    let payload_len = fs::metadata(&payload_path).map_err(|e| e.to_string())?.len();
    let mut dst = fs::File::create(out).map_err(|e| format!("创建安装包失败：{e}"))?;
    let mut src = fs::File::open(&exe).map_err(|e| e.to_string())?;
    std::io::copy(&mut src, &mut dst).map_err(|e| e.to_string())?;
    let offset = dst.stream_position().map_err(|e| e.to_string())?;
    let mut p = fs::File::open(&payload_path).map_err(|e| e.to_string())?;
    std::io::copy(&mut p, &mut dst).map_err(|e| e.to_string())?;
    dst.write_all(MAGIC).map_err(|e| e.to_string())?;
    dst.write_all(&offset.to_le_bytes()).map_err(|e| e.to_string())?;
    dst.write_all(&payload_len.to_le_bytes()).map_err(|e| e.to_string())?;
    dst.flush().map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&payload_path);
    Ok((entries.len(), total))
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, u64)>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("读目录 {} 失败：{e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out)?;
        } else {
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
            let len = entry.metadata().map_err(|e| e.to_string())?.len();
            out.push((rel, path, len));
        }
    }
    Ok(())
}

/// 图标来源：优先安装目录里的 icon.ico（7 个尺寸，含 256），退回 exe 内嵌图标
fn icon_source(app_exe: &Path) -> String {
    if let Some(dir) = app_exe.parent() {
        let ico = dir.join(ICON_FILE);
        if ico.is_file() {
            return ico.display().to_string();
        }
    }
    format!("{},0", app_exe.display())
}

fn write_shortcuts(app_exe: &Path) -> Result<(), String> {
    let target = app_exe.display().to_string();
    let workdir = app_exe.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let icon = icon_source(app_exe);
    let mut links: Vec<String> = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        links.push(format!("{}\\Microsoft\\Windows\\Start Menu\\Programs\\{APP_NAME}.lnk", appdata));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        links.push(format!("{}\\Desktop\\{APP_NAME}.lnk", profile));
    }
    if links.is_empty() {
        return Ok(());
    }
    let mut script = String::new();
    for link in &links {
        script.push_str(&format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{}';$s.Description='Music Composer III 编曲工作站';$s.Save();",
            ps_escape(link),
            ps_escape(&target),
            ps_escape(&workdir),
            ps_escape(&icon)
        ));
    }
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .output()
        .map_err(|e| format!("调用 PowerShell 失败：{e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

fn write_uninstall_entry(dir: &Path, exe: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let uninstall = format!("\"{}\" --uninstall --dir \"{}\"", me.display(), dir.display());
    let entries = [
        ("DisplayName", APP_NAME.to_string()),
        ("DisplayVersion", format!("{}", env!("CARGO_PKG_VERSION"))),
        ("DisplayIcon", icon_source(exe)),
        ("InstallLocation", dir.display().to_string()),
        ("UninstallString", uninstall),
        ("QuietUninstallString", format!("\"{}\" --uninstall --silent --dir \"{}\"", me.display(), dir.display())),
        ("Publisher", "Music Composer".to_string()),
        ("NoModify", "1".to_string()),
        ("NoRepair", "1".to_string()),
    ];
    for (name, value) in entries {
        let status = Command::new("reg")
            .args(["add", UNINST_KEY, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
            .output()
            .map_err(|e| format!("reg.exe 不可用：{e}"))?;
        if !status.status.success() {
            return Err(String::from_utf8_lossy(&status.stderr).trim().to_string());
        }
    }
    let _ = Command::new("reg")
        .args(["add", UNINST_KEY, "/v", "EstimatedSize", "/t", "REG_DWORD", "/d", "95000", "/f"])
        .output();
    Ok(())
}

fn uninstall(silent: bool, dir: Option<PathBuf>) {
    let dir = dir.unwrap_or_else(default_dir);
    if !silent {
        let ok = message(&format!("确定要卸载 {} 吗？\n\n程序文件会被删除；你的作品保存在\n%APPDATA%\\music-composer-iii\\library（不会被删除）。", APP_NAME), "卸载 Music Composer III", 0x0000_0004 | 0x0000_0030);
        if ok != 6 {
            return;
        }
    }
    // 结束正在运行的实例（只能结束安装目录里的那个）
    for name in [APP_EXE, CLI_EXE] {
        let _ = Command::new("taskkill").args(["/IM", name, "/F"]).output();
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    let mut removed = 0usize;
    if dir.exists() {
        match fs::remove_dir_all(&dir) {
            Ok(_) => removed = 1,
            Err(e) => eprintln!("删除 {} 失败：{e}", dir.display()),
        }
    }
    let mut links: Vec<PathBuf> = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        links.push(PathBuf::from(format!("{}\\Microsoft\\Windows\\Start Menu\\Programs\\{APP_NAME}.lnk", appdata)));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        links.push(PathBuf::from(format!("{}\\Desktop\\{APP_NAME}.lnk", profile)));
    }
    for link in links {
        let _ = fs::remove_file(&link);
    }
    let _ = Command::new("reg").args(["delete", UNINST_KEY, "/f"]).output();
    let msg = if removed == 1 { format!("{} 已卸载。作品资料库仍保留在 %APPDATA%\\music-composer-iii\\library。", APP_NAME) } else { format!("{} 已卸载（安装目录本来就不存在）。", APP_NAME) };
    if silent {
        println!("{msg}");
    } else {
        message(&msg, "卸载完成", 0x0000_0040);
    }
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

/// 简易消息框（0x4 是 MB_YESNO，6 是 IDYES）
fn message(text: &str, title: &str, flags: u32) -> i32 {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION};
        let wide = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
        let t = wide(title);
        let b = wide(text);
        let flags = if flags & 0xF0 == 0 { flags | MB_ICONINFORMATION } else { flags };
        unsafe { MessageBoxW(std::ptr::null_mut(), b.as_ptr(), t.as_ptr(), flags) }
    }
    #[cfg(not(windows))]
    {
        let _ = (text, title, flags);
        6
    }
}
