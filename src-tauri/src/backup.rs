use std::{
    fs::{self, File},
    io::{Read, Write},
};

use serde::Serialize;
use tauri::State;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{
    commands::{read_playlists, Artist, Playlist},
    mus::Mus,
    store::{err, write_atomic, Store},
};

const ENTRY_LIMIT: u64 = 200 * 1024 * 1024;

#[derive(Serialize, Default)]
pub struct Summary {
    pub songs_added: usize,
    pub songs_skipped: usize,
    pub playlists_added: usize,
    pub artists_added: usize,
}

pub fn export(store: &Store, dest: &str) -> Result<usize, String> {
    let mut zip = ZipWriter::new(File::create(dest).map_err(err)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut songs = 0;
    for entry in fs::read_dir(store.library()).map_err(err)? {
        let Ok(name) = entry.map_err(err)?.file_name().into_string() else {
            continue;
        };
        if let Ok(path) = store.track_path(&name) {
            zip.start_file(name, stored).map_err(err)?;
            zip.write_all(&fs::read(path).map_err(err)?).map_err(err)?;
            songs += 1;
        }
    }
    for playlist in read_playlists(store)? {
        zip.start_file(format!("Playlists/{}", playlist.path), deflated)
            .map_err(err)?;
        zip.write_all(&fs::read(store.playlist_path(&playlist.path)?).map_err(err)?)
            .map_err(err)?;
    }
    let artists: Vec<Artist> = store.load("artists.json");
    zip.start_file("artists.json", deflated).map_err(err)?;
    zip.write_all(&serde_json::to_vec_pretty(&artists).map_err(err)?)
        .map_err(err)?;
    zip.finish().map_err(err)?;
    Ok(songs)
}

pub fn import(store: &Store, src: &str) -> Result<Summary, String> {
    let mut zip = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut summary = Summary::default();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(err)?;
        let name = entry.name().to_string();
        let mut data = Vec::new();
        entry
            .take(ENTRY_LIMIT + 1)
            .read_to_end(&mut data)
            .map_err(err)?;
        if data.len() as u64 > ENTRY_LIMIT {
            return Err(format!("{name} is too large."));
        }
        if name == "artists.json" {
            let mut artists: Vec<Artist> = store.load("artists.json");
            for artist in serde_json::from_slice::<Vec<Artist>>(&data).map_err(err)? {
                if artists.iter().all(|a| a.name != artist.name) {
                    artists.push(artist);
                    summary.artists_added += 1;
                }
            }
            store.save("artists.json", &artists)?;
        } else if let Some(file) = name.strip_prefix("Playlists/") {
            if let Ok(path) = store.playlist_path(file) {
                if !path.exists() && serde_json::from_slice::<Playlist>(&data).is_ok() {
                    write_atomic(&path, &data)?;
                    summary.playlists_added += 1;
                }
            }
        } else if let Ok(path) = store.track_path(&name) {
            if path.exists() {
                summary.songs_skipped += 1;
            } else if Mus::parse(&data).is_ok() {
                write_atomic(&path, &data)?;
                summary.songs_added += 1;
            }
        }
    }
    Ok(summary)
}

#[tauri::command(async)]
pub fn export_backup(store: State<Store>, dest: String) -> Result<usize, String> {
    export(&store, &dest)
}

#[tauri::command(async)]
pub fn import_backup(store: State<Store>, src: String) -> Result<Summary, String> {
    import(&store, &src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_a_real_backup() {
        let Ok(src) = std::env::var("OFFY_BACKUP") else {
            return;
        };
        let root = std::env::temp_dir().join(format!("offy-test-{}", std::process::id()));
        let store = Store::new(root.join("a")).unwrap();
        let first = import(&store, &src).unwrap();
        let songs = first.songs_added;
        assert!(songs > 0);
        assert_eq!(import(&store, &src).unwrap().songs_skipped, songs);
        for entry in fs::read_dir(store.library()).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "mus") {
                let data = fs::read(path).unwrap();
                let mus = Mus::parse(&data).unwrap();
                let again = Mus::parse(&mus.encode().unwrap()).unwrap();
                assert_eq!(mus.audio, again.audio);
                assert!(rodio::Decoder::new(std::io::Cursor::new(mus.audio)).is_ok());
            }
        }
        let out = root.join("out.zip");
        assert_eq!(export(&store, out.to_str().unwrap()).unwrap(), songs);
        fs::remove_dir_all(root).unwrap();
    }
}
