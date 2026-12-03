mod concerts;
mod config;
mod images;
mod scheduler;
mod store;
mod web;
mod wechat;

use std::{env, num::NonZeroU64, path::Path, sync::Arc, thread};

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::{
    concerts::{Client, format_time},
    config::Config,
    store::{Settings, Store},
    wechat::Gateway,
};

const DEFAULT_ARTIST_ID: &str = "747030";
const USAGE: &str = "用法：djcat [--config <配置文件>]  启动服务，默认读取 config.toml
      djcat fetch [歌手 ID]          单次抓取，省略 ID 时查询默认歌手";

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        None => run_service(Path::new("config.toml")),
        Some("--config") => {
            let path = args.next().context(USAGE)?;
            ensure!(args.next().is_none(), "{USAGE}");
            run_service(Path::new(&path))
        }
        Some("fetch") => {
            let id = args.next();
            ensure!(args.next().is_none(), "{USAGE}");
            if matches!(id.as_deref(), Some("--help" | "-h")) {
                println!("{USAGE}");
                return Ok(());
            }
            let id: NonZeroU64 = id
                .as_deref()
                .unwrap_or(DEFAULT_ARTIST_ID)
                .parse()
                .context("歌手 ID 必须是正整数")?;
            lookup(id.get())
        }
        Some("--help" | "-h") => {
            ensure!(args.next().is_none(), "{USAGE}");
            println!("{USAGE}");
            Ok(())
        }
        Some(action) => bail!("未知命令或选项：{action}\n{USAGE}"),
    }
}

fn run_service(path: &Path) -> Result<()> {
    // Load process variables before Tokio or the service starts any threads.
    load_service_env(path)?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("无法启动异步运行时")?
        .block_on(serve(path))
}

fn load_service_env(config_path: &Path) -> Result<()> {
    let path = config_path.with_file_name(".env");
    match dotenvy::from_path(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.not_found() => Ok(()),
        Err(dotenvy::Error::LineParse(..)) => {
            Err(anyhow!("无法解析 {}，请检查文件语法", path.display()))
        }
        Err(error) => Err(error).with_context(|| format!("无法读取 {}", path.display())),
    }
}

fn lookup(id: u64) -> Result<()> {
    let timezone = chrono_tz::Asia::Shanghai;
    let concerts = Client::new().fetch(id, |request| Ok(request()))??;
    if concerts.is_empty() {
        println!("歌手 {id} 的演出列表为空");
        return Ok(());
    }
    println!("歌手 {id} 查到 {} 场演出（北京时间）", concerts.len());
    for listing in concerts {
        let concert = listing.concert;
        println!("\n{}（演出 ID {}）", concert.title, concert.id);
        println!("  开始 {}", format_time(concert.start_ms, timezone));
        if let Some(end_ms) = concert.end_ms {
            println!("  结束 {}", format_time(end_ms, timezone));
        }
        if let Some(address) = concert.address {
            println!("  地点 {address}");
        }
        println!("  详情 {}", concert.url);
    }
    Ok(())
}

async fn serve(path: &Path) -> Result<()> {
    let config = Config::load(path)?;
    let gateway = Gateway::from_env().map_err(|error| error.to_string());
    let gateway_error = gateway.as_ref().err().cloned();
    let map_key = env::var("TIANDITU_WEB_KEY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let store = Arc::new(Store::open(
        &config.storage.path,
        &config.artist_ids,
        Settings {
            schedule: config.schedule,
            wechat_enabled: config.wechat.enabled,
        },
    )?);
    let image_directory = Arc::new(config.storage.path.with_file_name("images"));
    let image_cache = Arc::new(images::ImageCache::new(Arc::clone(&image_directory)));
    let listener = tokio::net::TcpListener::bind(config.web.bind)
        .await
        .with_context(|| format!("无法监听 {}", config.web.bind))?;
    let addr = listener.local_addr()?;
    let (worker_errors, mut errors) = tokio::sync::mpsc::unbounded_channel();

    let crawl_store = Arc::clone(&store);
    let crawl_images = Arc::clone(&image_cache);
    let report = worker_errors.clone();
    let crawl_thread = thread::Builder::new()
        .name("网易云抓取".into())
        .spawn(move || {
            let result = scheduler::run(crawl_store, &crawl_images).context("抓取任务停止");
            let _ = report.send(result);
        })?;

    let notify_thread = if let Ok(gateway) = gateway {
        let notify_store = Arc::clone(&store);
        Some(
            thread::Builder::new()
                .name("企业微信通知".into())
                .spawn(move || {
                    let result = wechat::run(gateway, notify_store).context("通知任务停止");
                    let _ = worker_errors.send(result);
                })?,
        )
    } else {
        None
    };
    let image_store = Arc::clone(&store);
    thread::Builder::new()
        .name("图片缓存".into())
        .spawn(move || {
            if let Err(error) = images::run(image_store, &image_cache) {
                eprintln!("图片缓存任务停止：{error:#}");
            }
        })?;
    let site = web::router(
        store,
        image_directory,
        crawl_thread.thread().clone(),
        notify_thread.as_ref().map(|worker| worker.thread().clone()),
        gateway_error,
        map_key,
    );

    eprintln!("状态页监听 {addr}");
    tokio::select! {
        result = axum::serve(listener, site) => result.context("状态页服务出错"),
        result = errors.recv() => result.unwrap_or_else(|| Err(anyhow!("后台任务意外退出"))),
        result = shutdown_signal() => result,
    }
}

async fn shutdown_signal() -> Result<()> {
    #[cfg(unix)]
    {
        let mut signal = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = signal.recv() => {}
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}
