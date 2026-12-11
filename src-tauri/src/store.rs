use std::{
    fs,
    path::{Path, PathBuf},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Serialize};

use crate::mus::Mus;

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

#[derive(Serialize)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: u64,
    pub cover_b64: String,
}

pub fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn encode_b64(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub fn decode_b64(data: &str) -> Result<Vec<u8>, String> {
    STANDARD.decode(data).map_err(err)
}

pub fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*'&".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        "track".into()
    } else {
        clean
    }
}

pub fn free_name(dir: &Path, stem: &str, extension: &str) -> String {
    let stem = safe_name(stem);
    let mut name = format!("{stem}.{extension}");
    let mut number = 2;
    while dir.join(&name).exists() {
        name = format!("{stem} ({number}).{extension}");
        number += 1;
    }
    name
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, data).map_err(err)?;
    fs::rename(&temp, path).map_err(err)
}

impl Store {
    pub fn new(root: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(root.join("library"))?;
        fs::create_dir_all(root.join("library/Playlists"))?;
        Ok(Self { root })
    }

    pub fn library(&self) -> PathBuf {
        self.root.join("library")
    }

    pub fn playlists(&self) -> PathBuf {
        self.library().join("Playlists")
    }

    fn checked(dir: PathBuf, name: &str, extension: &str) -> Result<PathBuf, String> {
        let path = Path::new(name);
        if path.file_name() != Some(path.as_os_str())
            || path.extension().and_then(|e| e.to_str()) != Some(extension)
        {
            return Err("Invalid track path.".into());
        }
        Ok(dir.join(path))
    }

    pub fn track_path(&self, name: &str) -> Result<PathBuf, String> {
        Self::checked(self.library(), name, "mus")
    }

    pub fn playlist_path(&self, name: &str) -> Result<PathBuf, String> {
        Self::checked(self.playlists(), name, "play")
    }

    pub fn read_mus(&self, name: &str) -> Result<Mus, String> {
        Mus::parse(&fs::read(self.track_path(name)?).map_err(err)?)
    }

    pub fn track(&self, name: &str) -> Result<Track, String> {
        let mus = self.read_mus(name)?;
        Ok(Track {
            path: name.to_string(),
            title: mus.meta.title,
            artist: mus.meta.artist,
            album: mus.meta.album,
            duration_secs: mus.meta.duration_secs,
            cover_b64: encode_b64(&mus.cover),
        })
    }

    pub fn load<T: DeserializeOwned + Default>(&self, file: &str) -> T {
        fs::read(self.library().join(file))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save<T: Serialize>(&self, file: &str, value: &T) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(value).map_err(err)?;
        write_atomic(&self.library().join(file), &data)
    }
}
