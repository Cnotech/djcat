use std::{collections::HashMap, fs, path::Path, sync::Arc, thread, time::Duration};

use anyhow::{Context, Result, ensure};
use url::Url;

use crate::{
    concerts::REQUEST_TIMEOUT,
    scheduler::now_ms,
    store::{CachedImage, ImageKind, ImageTask, Store},
};

const MAX_IMAGE_BYTES: u64 = 6 * 1024 * 1024;
const RETRY_MS: i64 = 15 * 60_000;

pub fn run(store: Arc<Store>, directory: &Path) -> Result<()> {
    fs::create_dir_all(directory).context("创建图片缓存目录失败")?;
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .max_redirects(0)
        .build()
        .new_agent();
    let mut retries = HashMap::new();
    loop {
        let now = now_ms();
        retries.retain(|_, time| *time > now);
        for task in store.image_tasks(now)? {
            let key = (task.kind, task.id);
            if retries.contains_key(&key)
                || task.cached.as_ref().is_some_and(|image| {
                    image.source == task.source && directory.join(&image.file).is_file()
                })
            {
                continue;
            }
            match cache(&agent, directory, &task) {
                Ok(image) => {
                    store.save_image(task.kind, task.id, &image)?;
                    if let Some(previous) = &task.cached {
                        let _ = fs::remove_file(directory.join(&previous.file));
                    }
                }
                Err(error) => {
                    eprintln!("{} {} 的图片缓存失败：{error}", task.kind.name(), task.id);
                    retries.insert(key, now_ms() + RETRY_MS);
                }
            }
            thread::sleep(Duration::from_millis(400));
        }
        thread::sleep(Duration::from_secs(3));
    }
}

fn cache(agent: &ureq::Agent, directory: &Path, task: &ImageTask) -> Result<CachedImage> {
    let mut url = Url::parse(&task.source).context("图片地址无效")?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url
                .host_str()
                .is_some_and(|host| host.ends_with(".music.126.net"))
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none(),
        "图片来源不在网易云 CDN"
    );
    url.set_scheme("https")
        .map_err(|()| anyhow::anyhow!("无法使用 HTTPS 下载图片"))?;
    if task.kind == ImageKind::Artist && !url.query_pairs().any(|(key, _)| key == "param") {
        url.query_pairs_mut().append_pair("param", "160y160");
    }
    let mut response = agent.get(url.as_str()).call().context("下载图片失败")?;
    ensure!(
        response.status().is_success(),
        "图片接口返回 HTTP {}",
        response.status()
    );
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_IMAGE_BYTES)
        .read_to_vec()?;
    let extension = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else {
        anyhow::bail!("图片格式不受支持");
    };
    let file = format!(
        "{}-{}-{:016x}.{extension}",
        task.kind.name(),
        task.id,
        rand::random::<u64>()
    );
    let temporary = directory.join(format!("{file}.tmp"));
    let result =
        fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, directory.join(&file)));
    if let Err(error) = result {
        let _ = fs::remove_file(temporary);
        return Err(error).context("保存图片文件失败");
    }
    Ok(CachedImage {
        file,
        source: task.source.clone(),
        cached_ms: now_ms(),
    })
}

pub fn content_type(file: &str) -> Option<&'static str> {
    match file.rsplit_once('.')?.1 {
        "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}
