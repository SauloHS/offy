use std::{fs, path::Path};

use lofty::{file::AudioFile, file::TaggedFileExt, tag::Accessor};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::{
    lyrics,
    mus::{Meta, Mus, MusLyrics},
    store::{decode_b64, encode_b64, err, free_name, write_atomic, Store, Track},
};

const STARTERS: [(&str, &[u8]); 3] = [
    (
        "offy-pocket-atlas-01-window-seat.mus",
        include_bytes!("../starter/offy-pocket-atlas-01-window-seat.mus"),
    ),
    (
        "offy-pocket-atlas-02-switchyard.mus",
        include_bytes!("../starter/offy-pocket-atlas-02-switchyard.mus"),
    ),
    (
        "offy-pocket-atlas-03-lantern-ferry.mus",
        include_bytes!("../starter/offy-pocket-atlas-03-lantern-ferry.mus"),
    ),
];

#[derive(Serialize, Deserialize)]
pub struct Playlist {
    #[serde(default, skip_deserializing)]
    pub path: String,
    pub name: String,
    pub description: String,
    pub owner: String,
    pub tracks: Vec<String>,
    pub cover_b64: Option<String>,
}

#[derive(Serialize)]
struct PlayFile<'a> {
    name: &'a str,
    description: &'a str,
    owner: &'a str,
    tracks: &'a [String],
    cover_b64: &'a Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Artist {
    pub name: String,
    pub image_b64: String,
    pub bio: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Recent {
    kind: String,
    key: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub jamendo_client_id: String,
    pub captions_enabled: bool,
    pub volume_balancing: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            jamendo_client_id: String::new(),
            captions_enabled: true,
            volume_balancing: false,
        }
    }
}

#[derive(Serialize)]
pub struct Prefill {
    title: String,
    artist: String,
    album: String,
    cover_b64: String,
}

struct Source {
    prefill: Prefill,
    duration_secs: u64,
}

fn probe(path: &Path) -> Result<Source, String> {
    let file = lofty::read_from_path(path).map_err(err)?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
    let text = |value: Option<std::borrow::Cow<str>>, fallback: &str| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    Ok(Source {
        prefill: Prefill {
            title: text(tag.and_then(|t| t.title()), stem),
            artist: text(tag.and_then(|t| t.artist()), "Unknown Artist"),
            album: text(tag.and_then(|t| t.album()), "Unknown Album"),
            cover_b64: tag
                .and_then(|t| t.pictures().first())
                .map(|p| encode_b64(p.data()))
                .unwrap_or_default(),
        },
        duration_secs: file.properties().duration().as_secs(),
    })
}

#[tauri::command(async)]
pub fn list_library(store: State<Store>) -> Result<Vec<Track>, String> {
    let mut tracks: Vec<Track> = fs::read_dir(store.library())
        .map_err(err)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| store.track(&name).ok())
        .collect();
    tracks.sort_by_key(|t| t.title.to_lowercase());
    Ok(tracks)
}

#[tauri::command(async)]
pub fn read_prefill(path: String) -> Result<Prefill, String> {
    Ok(probe(Path::new(&path))?.prefill)
}

#[tauri::command(async)]
pub fn read_image_b64(path: String) -> Result<String, String> {
    if fs::metadata(&path).map_err(err)?.len() > 10 * 1024 * 1024 {
        return Err("Choose an image smaller than 10 MiB.".into());
    }
    let data = fs::read(path).map_err(err)?;
    if !data.starts_with(b"\x89PNG") && !data.starts_with(b"\xff\xd8\xff") {
        return Err("Choose a PNG or JPEG image.".into());
    }
    Ok(encode_b64(&data))
}

#[allow(non_snake_case)]
#[tauri::command(async)]
pub fn import_track(
    store: State<Store>,
    mp3Path: String,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    coverB64: Option<String>,
) -> Result<Track, String> {
    let path = Path::new(&mp3Path);
    let source = probe(path)?;
    let found = source.prefill;
    let mus = Mus {
        meta: Meta {
            title: title.unwrap_or(found.title),
            artist: artist.unwrap_or(found.artist),
            album: album.unwrap_or(found.album),
            duration_secs: source.duration_secs,
            lyrics: None,
        },
        cover: decode_b64(&coverB64.unwrap_or(found.cover_b64))?,
        audio: fs::read(path).map_err(err)?,
        extra: Vec::new(),
    };
    let name = free_name(&store.library(), &mus.meta.title, "mus");
    write_atomic(&store.library().join(&name), &mus.encode()?)?;
    store.track(&name)
}

#[allow(non_snake_case, clippy::too_many_arguments)]
#[tauri::command(async)]
pub fn edit_track(
    store: State<Store>,
    path: String,
    title: String,
    artist: String,
    album: String,
    coverB64: Option<String>,
    lyricsText: Option<String>,
) -> Result<Track, String> {
    let mut mus = store.read_mus(&path)?;
    mus.meta.title = title;
    mus.meta.artist = artist;
    mus.meta.album = album;
    if let Some(cover) = coverB64 {
        mus.cover = decode_b64(&cover)?;
    }
    if let Some(lrc) = lyricsText {
        mus.meta.lyrics = if lrc.trim().is_empty() {
            None
        } else {
            if lrc.len() > 512 * 1024 || lyrics::parse_lrc(&lrc, mus.meta.duration_secs).is_empty()
            {
                return Err(
                    "Choose a UTF-8 .lrc file with timed lines, such as [00:12.50]Hello.".into(),
                );
            }
            Some(MusLyrics {
                lrc,
                lrclib_duration_secs: None,
            })
        };
    }
    write_atomic(&store.track_path(&path)?, &mus.encode()?)?;
    store.track(&path)
}

#[tauri::command(async)]
pub fn delete_track(store: State<Store>, path: String) -> Result<(), String> {
    fs::remove_file(store.track_path(&path)?).map_err(err)?;
    for mut playlist in read_playlists(&store)? {
        if playlist.tracks.contains(&path) {
            playlist.tracks.retain(|t| t != &path);
            write_playlist(&store, &playlist)?;
        }
    }
    Ok(())
}

pub fn read_playlists(store: &Store) -> Result<Vec<Playlist>, String> {
    let mut playlists = Vec::new();
    for entry in fs::read_dir(store.playlists()).map_err(err)? {
        let Ok(name) = entry.map_err(err)?.file_name().into_string() else {
            continue;
        };
        let Ok(file) = store.playlist_path(&name) else {
            continue;
        };
        let data = fs::read(file).map_err(err)?;
        if let Ok(mut playlist) = serde_json::from_slice::<Playlist>(&data) {
            playlist.path = name;
            playlists.push(playlist);
        }
    }
    playlists.sort_by_key(|p| p.name.to_lowercase());
    Ok(playlists)
}

fn write_playlist(store: &Store, playlist: &Playlist) -> Result<(), String> {
    let file = PlayFile {
        name: &playlist.name,
        description: &playlist.description,
        owner: &playlist.owner,
        tracks: &playlist.tracks,
        cover_b64: &playlist.cover_b64,
    };
    let data = serde_json::to_vec_pretty(&file).map_err(err)?;
    write_atomic(&store.playlist_path(&playlist.path)?, &data)
}

#[tauri::command(async)]
pub fn list_playlists(store: State<Store>) -> Result<Vec<Playlist>, String> {
    read_playlists(&store)
}

#[allow(non_snake_case)]
#[tauri::command(async)]
pub fn save_playlist(
    store: State<Store>,
    path: Option<String>,
    name: String,
    description: String,
    owner: String,
    tracks: Vec<String>,
    coverB64: Option<String>,
) -> Result<(), String> {
    let path = path.unwrap_or_else(|| free_name(&store.playlists(), &name, "play"));
    write_playlist(
        &store,
        &Playlist {
            path,
            name,
            description,
            owner,
            tracks,
            cover_b64: coverB64,
        },
    )
}

#[tauri::command]
pub fn delete_playlist(store: State<Store>, path: String) -> Result<(), String> {
    fs::remove_file(store.playlist_path(&path)?).map_err(err)
}

#[tauri::command(async)]
pub fn list_artists(store: State<Store>) -> Vec<Artist> {
    store.load("artists.json")
}

#[allow(non_snake_case)]
#[tauri::command(async)]
pub fn save_artist(
    store: State<Store>,
    originalName: Option<String>,
    name: String,
    imageB64: Option<String>,
    bio: String,
) -> Result<(), String> {
    let mut artists: Vec<Artist> = store.load("artists.json");
    let old = originalName.unwrap_or_else(|| name.clone());
    artists.retain(|a| a.name != old && a.name != name);
    artists.push(Artist {
        name: name.clone(),
        image_b64: imageB64.unwrap_or_default(),
        bio,
    });
    artists.sort_by_key(|a| a.name.to_lowercase());
    store.save("artists.json", &artists)?;
    if old != name {
        for entry in fs::read_dir(store.library()).map_err(err)? {
            let Ok(file) = entry.map_err(err)?.file_name().into_string() else {
                continue;
            };
            let Ok(mut mus) = store.read_mus(&file) else {
                continue;
            };
            if mus.meta.artist == old {
                mus.meta.artist = name.clone();
                write_atomic(&store.track_path(&file)?, &mus.encode()?)?;
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_recents(store: State<Store>) -> Vec<Recent> {
    store.load("recents.json")
}

#[tauri::command]
pub fn push_recent(store: State<Store>, kind: String, key: String) -> Result<(), String> {
    let mut recents: Vec<Recent> = store.load("recents.json");
    let entry = Recent { kind, key };
    recents.retain(|r| r != &entry);
    recents.insert(0, entry);
    recents.truncate(12);
    store.save("recents.json", &recents)
}

#[tauri::command]
pub fn get_settings(store: State<Store>) -> Settings {
    store.load("settings.json")
}

#[allow(non_snake_case)]
#[tauri::command]
pub fn save_settings(
    store: State<Store>,
    jamendoClientId: Option<String>,
    captionsEnabled: Option<bool>,
    volumeBalancing: Option<bool>,
) -> Result<Settings, String> {
    let mut settings: Settings = store.load("settings.json");
    if let Some(id) = jamendoClientId {
        settings.jamendo_client_id = id.trim().to_string();
    }
    settings.captions_enabled = captionsEnabled.unwrap_or(settings.captions_enabled);
    settings.volume_balancing = volumeBalancing.unwrap_or(settings.volume_balancing);
    store.save("settings.json", &settings)?;
    Ok(settings)
}

#[tauri::command]
pub fn starter_set_status(store: State<Store>) -> Vec<String> {
    STARTERS
        .iter()
        .filter(|(name, _)| store.library().join(name).exists())
        .map(|(name, _)| name.to_string())
        .collect()
}

#[tauri::command(async)]
pub fn import_starter_set(store: State<Store>) -> Result<Vec<Track>, String> {
    STARTERS
        .iter()
        .map(|(name, data)| {
            let path = store.library().join(name);
            if !path.exists() {
                write_atomic(&path, data)?;
            }
            store.track(name)
        })
        .collect()
}

#[tauri::command]
pub fn ensure_dir(app: AppHandle, path: String) -> Result<(), String> {
    let cache = app.path().app_cache_dir().map_err(err)?;
    let path = Path::new(&path);
    let escapes = path
        .components()
        .any(|c| c == std::path::Component::ParentDir);
    if escapes || !path.starts_with(cache) {
        return Err("Invalid directory.".into());
    }
    fs::create_dir_all(path).map_err(err)
}

#[tauri::command]
pub fn share_file(path: String) -> String {
    path
}
