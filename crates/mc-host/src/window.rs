//! 桌面窗口：用系统自带的 WebView2 打开本机界面，双击即用，不再是浏览器标签页。
//!
//! 进程结构：主线程跑 tao 事件循环与 WebView2，后台线程跑 axum 主机（回环端口）。
//! 关窗即结束主机；`serve` 子命令仍保留给无界面 / 远程 / 调试场景。

use std::sync::mpsc;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::{Icon, WindowBuilder};
use wry::WebViewBuilder;

/// 窗口 / 任务栏图标（64×64 RGBA，由 scripts/make-icon.ps1 生成）
fn app_icon() -> Option<Icon> {
    let rgba = include_bytes!("../../../assets/icon-64.rgba");
    Icon::from_rgba(rgba.to_vec(), 64, 64).ok()
}

/// 打开应用窗口，直到用户关闭。
pub fn run(url: String, title: String) {
    let event_loop = EventLoop::new();
    let mut builder = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(960.0, 620.0));
    if let Some(icon) = app_icon() {
        builder = builder.with_window_icon(Some(icon));
    }
    let window = match builder.build(&event_loop) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("创建窗口失败：{e}");
            return;
        }
    };
    let webview = match WebViewBuilder::new()
        .with_url(&url)
        .with_devtools(cfg!(debug_assertions))
        .with_background_color((0x16, 0x18, 0x1d, 255))
        .build(&window)
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("创建 WebView2 失败：{e}");
            eprintln!("请确认已安装 Microsoft Edge WebView2 Runtime，或改用 `music-composer-iii serve` 在浏览器里打开 {url}");
            return;
        }
    };
    let _ = webview.zoom(1.0);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                // WebView 跟随窗口自动布局
            }
            _ => {}
        }
    });
}

/// 等待主机端口就绪后再开窗口（最多等 8 秒）
pub fn wait_ready(url: String, timeout: Duration) -> bool {
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        while start.elapsed() < timeout {
            match ureq_get(&url) {
                true => {
                    let _ = tx.send(true);
                    return;
                }
                false => std::thread::sleep(Duration::from_millis(120)),
            }
        }
        let _ = tx.send(false);
    });
    rx.recv().unwrap_or(false)
}

fn ureq_get(base: &str) -> bool {
    // 只用标准库做一次最小 HTTP GET：/health → 200
    use std::io::{Read, Write};
    let Some(rest) = base.strip_prefix("http://") else { return false };
    let host_port = rest.split('/').next().unwrap_or("");
    let mut it = host_port.split(':');
    let host = it.next().unwrap_or("127.0.0.1");
    let port: u16 = it.next().and_then(|p| p.parse().ok()).unwrap_or(80);
    let addr = match format!("{host}:{port}").parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let mut stream = match std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let req = format!("GET /health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf.starts_with("HTTP/1.1 200") || buf.starts_with("HTTP/1.0 200")
}
