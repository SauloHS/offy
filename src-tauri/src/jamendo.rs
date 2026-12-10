use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{
    commands::Settings,
    mus::{Meta, Mus},
    store::{err, free_name, write_atomic, Store},
};

#[derive(Serialize, Deserialize)]
pub struct JamendoTrack {
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_secs: u64,
    cover_url: String,
    stream_url: String,
    download_url: String,
    download_allowed: bool,
    license_url: String,
}

#[derive(Deserialize)]
struct ApiResponse {
    headers: ApiHeaders,
    #[serde(default)]
    results: Vec<ApiTrack>,
}

#[derive(Deserialize)]
struct ApiHeaders {
    status: String,
    #[serde(default)]
    error_message: String,
}

#[derive(Deserialize)]
struct ApiTrack {
    id: String,
    name: String,
    artist_name: String,
    #[serde(default)]
    album_name: String,
    duration: u64,
    #[serde(default)]
    album_image: String,
    #[serde(default)]
    audio: String,
    #[serde(default)]
    audiodownload: String,
    #[serde(default)]
    audiodownload_allowed: bool,
    #[serde(default)]
    license_ccurl: String,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Offy/0.2.2")
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(err)
}

pub async fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut response = client()?.get(url).send().await.map_err(err)?;
    if !response.status().is_success() {
        return Err(format!("Jamendo returned HTTP {}", response.status()));
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(err)? {
        if data.len() + chunk.len() > limit {
            return Err("The download is too large.".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

#[tauri::command]
pub async fn jamendo_search(
    store: State<'_, Store>,
    query: String,
) -> Result<Vec<JamendoTrack>, String> {
    let settings: Settings = store.load("settings.json");
    if settings.jamendo_client_id.is_empty() {
        return Err("no_client_id".into());
    }
    let mut params = vec![
        ("client_id", settings.jamendo_client_id.as_str()),
        ("format", "json"),
        ("limit", "30"),
        ("include", "musicinfo"),
        ("audioformat", "mp32"),
        ("imagesize", "300"),
    ];
    if query.trim().is_empty() {
        params.push(("order", "popularity_week"));
    } else {
        params.push(("search", query.trim()));
    }
    let url = reqwest::Url::parse_with_params("https://api.jamendo.com/v3.0/tracks/", &params)
        .map_err(err)?;
    let response: ApiResponse = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| err(e.without_url()))?
        .json()
        .await
        .map_err(|e| err(e.without_url()))?;
    if response.headers.status != "success" {
        return Err(response.headers.error_message);
    }
    Ok(response
        .results
        .into_iter()
        .map(|t| JamendoTrack {
            id: t.id,
            title: t.name,
            artist: t.artist_name,
            album: t.album_name,
            duration_secs: t.duration,
            cover_url: t.album_image,
            stream_url: t.audio,
            download_url: t.audiodownload,
            download_allowed: t.audiodownload_allowed,
            license_url: t.license_ccurl,
        })
        .collect())
}

#[tauri::command]
pub async fn jamendo_download(store: State<'_, Store>, track: JamendoTrack) -> Result<(), String> {
    if !track.download_allowed || !track.download_url.starts_with("https://") {
        return Err("The artist does not allow downloading this track.".into());
    }
    let audio = fetch(&track.download_url, 40 * 1024 * 1024).await?;
    let cover = if track.cover_url.starts_with("https://") {
        fetch(&track.cover_url, 5 * 1024 * 1024)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mus = Mus {
        meta: Meta {
            title: track.title,
            artist: track.artist,
            album: track.album,
            duration_secs: track.duration_secs,
            lyrics: None,
        },
        cover,
        audio,
        extra: Vec::new(),
    };
    let name = free_name(&store.library(), &mus.meta.title, "mus");
    write_atomic(&store.library().join(&name), &mus.encode()?)?;
    let mut downloaded: Vec<(String, String)> = store.load("jamendo.json");
    downloaded.push((track.id, name));
    store.save("jamendo.json", &downloaded)
}

#[tauri::command]
pub fn jamendo_downloaded(store: State<Store>) -> Vec<String> {
    let downloaded: Vec<(String, String)> = store.load("jamendo.json");
    downloaded
        .into_iter()
        .filter(|(_, file)| store.library().join(file).exists())
        .map(|(id, _)| id)
        .collect()
}
