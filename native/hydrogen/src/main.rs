#![cfg_attr(all(windows, feature = "desktop"), windows_subsystem = "windows")]

use directories::ProjectDirs;
use hydrogen_music::{gateway, library, Result};
use std::{env, net::SocketAddr, path::PathBuf};

fn data_dir() -> Result<PathBuf> {
    if let Some(path) = env::var_os("HYDROGEN_DATA_DIR").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    ProjectDirs::from("cn", "Hydrogen", "Hydrogen Music Rust")
        .map(|p| p.data_local_dir().to_owned())
        .ok_or_else(|| "找不到用户数据目录，请指定 HYDROGEN_DATA_DIR".to_string())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let command = args.first().and_then(|s| s.to_str());
    #[cfg(all(windows, feature = "desktop"))]
    if matches!(command, Some("-h" | "--help" | "scan" | "serve")) {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: 仅命令行模式连接已有终端；没有父控制台时仍可使用继承的重定向管道。
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    match command {
        Some("-h" | "--help") => {
            println!("Hydrogen Music\n  hydrogen-music [音乐文件或目录 ...]\n  hydrogen-music scan <音乐目录 ...>\n  hydrogen-music serve [IP:端口] [静态站点目录]");
            Ok(())
        }
        Some("scan") => {
            let roots: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            if roots.is_empty() {
                return Err("请指定要扫描的目录".into());
            }
            let tracks = library::scan(&roots, |_| true)?;
            serde_json::to_writer(std::io::stdout().lock(), &tracks).map_err(|e| e.to_string())
        }
        Some("serve") => {
            let addr: SocketAddr = args
                .get(1)
                .and_then(|a| a.to_str())
                .unwrap_or("127.0.0.1:37890")
                .parse()
                .map_err(|_| "监听地址必须是 IP:端口")?;
            let root = data_dir()?.join("gateway");
            std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            let web = args.get(2).map(PathBuf::from);
            tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())?
                .block_on(gateway::serve(addr, root, web))
        }
        #[cfg(feature = "desktop")]
        _ => {
            hydrogen_music::desktop::run(data_dir()?, args.into_iter().map(PathBuf::from).collect())
        }
        #[cfg(not(feature = "desktop"))]
        _ => Err("这是无界面构建，请使用 serve 或 scan".into()),
    }
}

fn main() {
    if let Err(message) = run() {
        eprintln!("Hydrogen Music: {message}");
        std::process::exit(1);
    }
}
