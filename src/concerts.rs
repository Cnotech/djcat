use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use url::Url;

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const CONCERT_LIST_URL: &str = "https://st.music.163.com/api/concert/list/artconcerts";
const PAGE_SIZE: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConcertPage {
    code: u32,
    has_more: bool,
    data: Vec<Listing>,
}

#[derive(Deserialize)]
pub struct Listing {
    #[serde(flatten)]
    pub concert: Concert,
    pub cover: Option<String>,
    #[serde(default, deserialize_with = "deserialize_location")]
    pub location: Option<VenueLocation>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct VenueLocation {
    pub lat: f64,
    pub lon: f64,
}

fn deserialize_location<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<VenueLocation>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    let number = |field| {
        value
            .get(field)
            .and_then(|value| value.as_f64().or_else(|| value.as_str()?.parse().ok()))
    };
    let location = match (number("lat"), number("lon")) {
        (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat)
                && (-180.0..=180.0).contains(&lon)
                && (lat != 0.0 || lon != 0.0) =>
        {
            Some(VenueLocation { lat, lon })
        }
        _ => None,
    };
    Ok(location)
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ArtistProfile {
    pub name: String,
    #[serde(rename = "img1v1Url")]
    pub avatar: Option<String>,
}

#[derive(Deserialize)]
struct ProfileResponse {
    code: u32,
    artist: Option<ArtistProfile>,
}

#[derive(Deserialize)]
struct ArtistSearchResponse {
    code: u32,
    result: Option<ArtistSearchResult>,
}

impl ArtistSearchResponse {
    fn into_matches(self) -> Result<Vec<ArtistMatch>> {
        ensure!(
            self.code == 200,
            "网易云艺人搜索返回业务状态码 {}",
            self.code
        );
        let mut artists = self
            .result
            .and_then(|result| result.artists)
            .unwrap_or_default();
        artists.retain(|artist| artist.id != 0 && !artist.name.trim().is_empty());
        Ok(artists)
    }
}

#[derive(Deserialize)]
struct ArtistSearchResult {
    artists: Option<Vec<ArtistMatch>>,
}

#[derive(Deserialize)]
pub struct ArtistMatch {
    pub id: u64,
    pub name: String,
    #[serde(rename = "trans")]
    pub translated_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Concert {
    #[serde(rename = "concertId")]
    pub id: u64,
    pub title: String,
    #[serde(rename = "stime")]
    pub start_ms: i64,
    #[serde(rename = "etime")]
    pub end_ms: Option<i64>,
    pub address: Option<String>,
    pub url: String,
    pub art_name: Option<String>,
}

impl Concert {
    pub fn is_active(&self, now_ms: i64) -> bool {
        self.end_ms
            .filter(|&end| end >= self.start_ms)
            .unwrap_or(self.start_ms)
            > now_ms
    }

    pub fn detail_url(&self) -> String {
        if let Ok(mut url) = Url::parse(&self.url)
            && matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|host| host == "music.163.com" || host.ends_with(".music.163.com"))
            && url.username().is_empty()
            && url.password().is_none()
        {
            let _ = url.set_scheme("https");
            return url.into();
        }
        format!("https://music.163.com/show/m/detail/{}", self.id)
    }
}

pub fn format_time(timestamp_ms: i64, timezone: Tz) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp_ms)
        .map(|time| {
            time.with_timezone(&timezone)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "时间未知".into())
}

pub struct Client {
    agent: ureq::Agent,
}

impl Client {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .max_redirects(0)
            .build()
            .new_agent();
        Self { agent }
    }

    #[cfg(test)]
    pub(crate) fn with_agent(agent: ureq::Agent) -> Self {
        Self { agent }
    }

    // The caller controls pacing and retries for each page request.
    pub fn fetch(
        &self,
        artist_id: u64,
        mut request: impl FnMut(&mut dyn FnMut() -> Result<ConcertPage>) -> Result<Result<ConcertPage>>,
    ) -> Result<Result<Vec<Listing>>> {
        let id = artist_id.to_string();
        let referer = format!("https://st.music.163.com/g/show/artist?nm_style=sbt&id={id}");
        let mut concerts = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0;

        loop {
            let mut page_request = || self.request_page(&id, &referer, offset);
            let page = match request(&mut page_request)? {
                Ok(page) => page,
                Err(error) => return Ok(Err(error)),
            };
            let before = concerts.len();
            concerts.extend(
                page.data
                    .into_iter()
                    .filter(|entry| seen.insert(entry.concert.id)),
            );
            if !page.has_more {
                concerts.sort_by_key(|entry| entry.concert.start_ms);
                return Ok(Ok(concerts));
            }
            if concerts.len() == before {
                return Ok(Err(anyhow::anyhow!(
                    "网易云在 offset={offset} 未返回新记录，但仍标记有下一页"
                )));
            }
            offset += PAGE_SIZE;
        }
    }

    pub fn profile(&self, id: u64) -> Result<ArtistProfile> {
        let mut response = self
            .agent
            .get(format!("https://music.163.com/api/artist/{id}"))
            .header("Accept", "application/json")
            .call()
            .context("请求艺人资料失败")?;
        ensure!(
            response.status().is_success(),
            "艺人资料接口返回 HTTP {}",
            response.status()
        );
        let result: ProfileResponse = response
            .body_mut()
            .read_json()
            .context("解析艺人资料失败")?;
        ensure!(
            result.code == 200,
            "艺人资料接口返回业务状态码 {}",
            result.code
        );
        result.artist.context("艺人资料为空")
    }

    pub fn search_artists(&self, keyword: &str) -> Result<Vec<ArtistMatch>> {
        let mut response = self
            .agent
            .post("https://music.163.com/api/search/suggest/web")
            .header("Accept", "application/json")
            .header("Referer", "https://music.163.com/")
            .send_form([("s", keyword)])
            .context("请求网易云艺人搜索失败")?;
        let response: ArtistSearchResponse = response
            .body_mut()
            .read_json()
            .context("解析网易云艺人搜索结果失败")?;
        response.into_matches()
    }

    fn request_page(&self, artist_id: &str, referer: &str, offset: usize) -> Result<ConcertPage> {
        let mut response = self
            .agent
            .get(CONCERT_LIST_URL)
            .header("Accept", "application/json")
            .header("Referer", referer)
            .query("artistId", artist_id)
            .query("offset", offset.to_string())
            .query("limit", PAGE_SIZE.to_string())
            .call()
            .with_context(|| format!("请求歌手 {artist_id} 的演出列表失败 (offset={offset})"))?;
        ensure!(
            response.status().is_success(),
            "网易云返回 HTTP {}",
            response.status()
        );
        let page: ConcertPage = response
            .body_mut()
            .read_json()
            .with_context(|| format!("解析歌手 {artist_id} 的演出列表失败 (offset={offset})"))?;
        ensure!(
            page.code == 200,
            "网易云演出接口返回业务状态码 {}",
            page.code
        );
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::ArtistSearchResponse;

    #[test]
    fn search_suggestions_use_the_artist_group_in_upstream_order() -> anyhow::Result<()> {
        let response: ArtistSearchResponse = serde_json::from_str(
            r#"{"code":200,"result":{
                "artists":[{"id":6452,"name":"周杰伦"},{"id":1871,"name":"周深"}],
                "songs":[{"artists":[{"id":9621,"name":"王菲"}]}]
            }}"#,
        )?;
        let ids: Vec<_> = response
            .into_matches()?
            .into_iter()
            .map(|artist| artist.id)
            .collect();
        assert_eq!(ids, [6452, 1871]);
        Ok(())
    }

    #[test]
    fn search_suggestions_can_have_no_artist_group() -> anyhow::Result<()> {
        for body in [
            r#"{"code":200}"#,
            r#"{"code":200,"result":{"playlists":[]}}"#,
        ] {
            let response: ArtistSearchResponse = serde_json::from_str(body)?;
            assert!(response.into_matches()?.is_empty());
        }
        Ok(())
    }
}
