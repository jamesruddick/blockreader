//! BlockReader: finds the messages, images and files hidden in the Bitcoin blockchain.

mod config;
mod content;
mod joiner;
mod log;
mod scanner;
mod server;
mod state;
mod storage;
#[cfg(test)]
mod tests;

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use config::{Command, Config};
use state::App;

fn main() -> ExitCode {
    let config = Config::parse();
    let result = match &config.command {
        Some(Command::Health) => health(config.listen),
        Some(Command::Restore { file }) => restore(&config, file),
        None => run(config),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            log!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config) -> Result<(), String> {
    let scan_threads = rayon::ThreadPoolBuilder::new()
        .num_threads(config.threads)
        .thread_name(|n| format!("scan-{n}"))
        .stack_size(8 * 1024 * 1024);
    scan_threads.build_global().map_err(|e| format!("The scan threads could not start: {e}."))?;
    let listen = config.listen;
    let app = App::open(config)?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("The server could not start: {e}."))?;
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind(listen))
        .map_err(|e| format!("Port {} could not be used: {e}. Another program may be using it.", listen.port()))?;
    log!("BlockReader {} is ready at http://localhost:{}", env!("CARGO_PKG_VERSION"), listen.port());
    if !listen.ip().is_loopback() {
        log!("Anyone on this network can open it and change notes. Never forward this port to the internet");
    }
    let worker = {
        let app = app.clone();
        std::thread::spawn(move || scanner::run(&app))
    };
    let served = runtime.block_on(server::serve(app.clone(), listener));
    app.stop();
    let _ = worker.join();
    served.map_err(|e| format!("The server stopped: {e}."))
}

pub async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn health(listen: SocketAddr) -> Result<(), String> {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let time = Duration::from_secs(5);
    let ask = || -> std::io::Result<String> {
        let mut stream = TcpStream::connect_timeout(&(ip, listen.port()).into(), time)?;
        stream.set_read_timeout(Some(time))?;
        stream.write_all(b"GET /api/health HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut reply = String::new();
        stream.take(4096).read_to_string(&mut reply)?;
        Ok(reply)
    };
    match ask() {
        Ok(reply) if reply.split(' ').nth(1) == Some("200") => Ok(()),
        Ok(_) => Err("BlockReader is running, but reports a problem.".into()),
        Err(e) => Err(format!("BlockReader did not answer: {e}.")),
    }
}

fn restore(config: &Config, file: &std::path::Path) -> Result<(), String> {
    let _lock = state::claim(&config.data)?;
    match notes::restore(file, &config.data, &config.backups()).map_err(|e| e.to_string())? {
        Some(kept) => log!("Notes restored. The previous notes were kept in {}", kept.display()),
        None => log!("Notes restored"),
    }
    Ok(())
}
