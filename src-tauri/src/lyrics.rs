use std::{collections::HashSet, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{
    commands::Settings,
    mus::MusLyrics,
    store::{err, write_atomic, Store},
};

#[derive(Default)]
pub struct Lyrics {
    cancelled: Mutex<HashSet<String>>,
}

#[derive(Serialize)]
pub struct Cue {
    start_ms: u64,
    end_ms: u64,
    text: String,
}

#[derive(Serialize)]
pub struct Captions {
    source: &'static str,
    cues: Vec<Cue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_secs: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
}

fn timestamp(value: &str) -> Option<i64> {
    let (minutes, seconds) = value.split_once(':')?;
    let seconds: f64 = seconds.parse().ok()?;
    let minutes: i64 = minutes.parse().ok()?;
    (seconds.is_finite() && (0.0..60.0).contains(&seconds) && (0..1000).contains(&minutes))
        .then(|| minutes * 60_000 + (seconds * 1000.0).round() as i64)
}

pub fn parse_lrc(lrc: &str, duration_secs: u64) -> Vec<Cue> {
    let offset: i64 = lrc
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("[offset:")?
                .strip_suffix(']')?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(0);
    let mut lines = Vec::new();
    for line in lrc.lines().take(5000) {
        let mut rest = line.trim_start_matches('\u{feff}').trim();
        let mut times = Vec::new();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match timestamp(tag) {
                Some(time) => times.push(time),
                None => break,
            }
            rest = tail.trim_start();
        }
        for time in times.into_iter().take(32) {
            lines.push(((time - offset).max(0) as u64, rest.to_string()));
        }
    }
    lines.sort_by_key(|(time, _)| *time);
    let end = (duration_secs * 1000).max(lines.last().map_or(0, |l| l.0 + 5000));
    let ends: Vec<u64> = lines.iter().skip(1).map(|l| l.0).chain([end]).collect();
    lines
        .into_iter()
        .zip(ends)
        .filter(|((_, text), _)| !text.is_empty())
        .map(|((start_ms, text), end_ms)| Cue {
            start_ms,
            end_ms,
            text,
        })
        .collect()
}

async fn search(title: &str, artist: &str, duration: u64) -> Result<Option<(String, f64)>, String> {
    let url = reqwest::Url::parse_with_params(
        "https://lrclib.net/api/search",
        &[("track_name", title), ("artist_name", artist)],
    )
    .map_err(err)?;
    let response = reqwest::Client::builder()
        .user_agent("Offy/0.2.2")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(err)?
        .get(url)
        .send()
        .await
        .map_err(|_| "Could not reach LRCLIB. Check your connection and try again.")?;
    if !response.status().is_success() {
        return Err(format!("LRCLIB lookup failed (HTTP {})", response.status()));
    }
    let results: Vec<Found> = response
        .json()
        .await
        .map_err(|_| "LRCLIB did not return valid search results.")?;
    Ok(results.into_iter().find_map(|found| {
        let length = found.duration?;
        let matches = found.track_name.eq_ignore_ascii_case(title)
            && found.artist_name.eq_ignore_ascii_case(artist)
            && (length - duration as f64).abs() <= 3.0;
        found
            .synced_lyrics
            .filter(|l| matches && !l.is_empty())
            .map(|l| (l, length))
    }))
}

#[allow(non_snake_case)]
#[tauri::command]
pub async fn lookup_track_lyrics(
    store: State<'_, Store>,
    state: State<'_, Lyrics>,
    path: String,
    requestId: serde_json::Value,
) -> Result<Captions, String> {
    let missing = Captions {
        source: "missing",
        cues: Vec::new(),
        duration_secs: None,
    };
    let mus = store.read_mus(&path)?;
    let duration = mus.meta.duration_secs;
    if let Some(saved) = &mus.meta.lyrics {
        return Ok(Captions {
            source: if saved.lrclib_duration_secs.is_some() {
                "lrclib"
            } else {
                "file"
            },
            cues: parse_lrc(&saved.lrc, duration),
            duration_secs: saved.lrclib_duration_secs,
        });
    }
    let settings: Settings = store.load("settings.json");
    if !settings.captions_enabled {
        return Ok(missing);
    }
    let found = search(&mus.meta.title, &mus.meta.artist, duration).await?;
    if state
        .cancelled
        .lock()
        .map_err(err)?
        .remove(&requestId.to_string())
    {
        return Err("Lyrics request cancelled.".into());
    }
    let Some((lrc, length)) = found else {
        return Ok(missing);
    };
    let cues = parse_lrc(&lrc, duration);
    let mut fresh = store.read_mus(&path)?;
    if fresh.meta.lyrics.is_none() {
        fresh.meta.lyrics = Some(MusLyrics {
            lrc,
            lrclib_duration_secs: Some(length),
        });
        write_atomic(&store.track_path(&path)?, &fresh.encode()?)?;
    }
    Ok(Captions {
        source: "lrclib",
        cues,
        duration_secs: Some(length),
    })
}

#[allow(non_snake_case)]
#[tauri::command]
pub fn cancel_lyrics_request(
    state: State<Lyrics>,
    requestId: serde_json::Value,
) -> Result<(), String> {
    state
        .cancelled
        .lock()
        .map_err(err)?
        .insert(requestId.to_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timed_lines() {
        let cues = parse_lrc(
            "[ti:x]\n[00:01.50] a\n[00:03.00]\n[00:04.00][00:06.00]b",
            10,
        );
        let got: Vec<_> = cues.iter().map(|c| (c.start_ms, c.end_ms)).collect();
        assert_eq!(got, [(1500, 3000), (4000, 6000), (6000, 11000)]);
    }
}
