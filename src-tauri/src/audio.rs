use std::{
    io::Cursor,
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use rodio::{Decoder, OutputStream, Sink, Source};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::{
    commands::Settings,
    store::{err, Store},
};

type Reply = Sender<Result<(), String>>;

enum Message {
    Load {
        data: Vec<u8>,
        path: Option<String>,
        resume_at: f64,
        play: bool,
        reply: Reply,
    },
    Play,
    Pause,
    Stop,
    Seek(f64),
    Volume(f32),
}

#[derive(Serialize, Clone, Default)]
pub struct Status {
    playing: bool,
    position_secs: f64,
    start_secs: f64,
    loaded: bool,
    ended: bool,
    local_path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Checkpoint {
    path: String,
    position_secs: f64,
    start_secs: f64,
}

pub struct Player {
    sender: Sender<Message>,
    status: std::sync::Arc<std::sync::Mutex<Status>>,
}

struct Current {
    data: Vec<u8>,
    path: Option<String>,
    sink: Sink,
}

fn balance_gain(data: &[u8]) -> f32 {
    let Ok(decoder) = Decoder::new(Cursor::new(data.to_vec())) else {
        return 1.0;
    };
    let (sum, count) = decoder
        .convert_samples::<f32>()
        .step_by(16)
        .fold((0.0_f64, 0_u64), |(sum, count), s| {
            (sum + f64::from(s * s), count + 1)
        });
    if count == 0 || sum == 0.0 {
        return 1.0;
    }
    (0.16 / (sum / count as f64).sqrt() as f32).clamp(0.3, 1.5)
}

fn build_sink(
    stream: &rodio::OutputStreamHandle,
    data: &[u8],
    gain: f32,
    volume: f32,
) -> Result<Sink, String> {
    let sink = Sink::try_new(stream).map_err(err)?;
    sink.pause();
    sink.set_volume(volume);
    let source = Decoder::new(Cursor::new(data.to_vec())).map_err(err)?;
    sink.append(source.amplify(gain));
    Ok(sink)
}

fn run(
    app: AppHandle,
    store: Store,
    receiver: Receiver<Message>,
    shared: std::sync::Arc<std::sync::Mutex<Status>>,
) {
    let mut output: Option<(OutputStream, rodio::OutputStreamHandle)> = None;
    let mut current: Option<Current> = None;
    let mut volume = 0.7;
    let mut gain = 1.0;
    let mut saved = Instant::now();
    loop {
        let message = receiver.recv_timeout(Duration::from_millis(250));
        let changed = message.is_ok();
        match message {
            Ok(Message::Load {
                data,
                path,
                resume_at,
                play,
                reply,
            }) => {
                current = None;
                let settings: Settings = store.load("settings.json");
                gain = if settings.volume_balancing {
                    balance_gain(&data)
                } else {
                    1.0
                };
                let result = (|| {
                    if output.is_none() {
                        output = Some(OutputStream::try_default().map_err(err)?);
                    }
                    let handle = &output.as_ref().ok_or("No audio output.")?.1;
                    let sink = build_sink(handle, &data, gain, volume)?;
                    if resume_at > 0.0 {
                        sink.try_seek(Duration::from_secs_f64(resume_at))
                            .map_err(err)?;
                    }
                    if play {
                        sink.play();
                    }
                    current = Some(Current { data, path, sink });
                    Ok(())
                })();
                let _ = reply.send(result);
            }
            Ok(Message::Play) => {
                if let Some(c) = &current {
                    c.sink.play();
                }
            }
            Ok(Message::Pause) => {
                if let Some(c) = &current {
                    c.sink.pause();
                }
            }
            Ok(Message::Stop) => current = None,
            Ok(Message::Seek(secs)) => {
                if let (Some(c), Some((_, handle))) = (&mut current, &output) {
                    if c.sink.empty() {
                        if let Ok(sink) = build_sink(handle, &c.data, gain, volume) {
                            sink.play();
                            c.sink = sink;
                        }
                    }
                    if let Err(error) = c.sink.try_seek(Duration::from_secs_f64(secs)) {
                        eprintln!("seek failed: {error}");
                    }
                }
            }
            Ok(Message::Volume(value)) => {
                volume = value;
                if let Some(c) = &current {
                    c.sink.set_volume(volume);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let status = match &current {
            Some(c) => {
                let ended = c.sink.empty();
                Status {
                    playing: !ended && !c.sink.is_paused(),
                    position_secs: c.sink.get_pos().as_secs_f64(),
                    start_secs: 0.0,
                    loaded: true,
                    ended,
                    local_path: c.path.clone(),
                }
            }
            None => Status::default(),
        };
        if let Ok(mut shared) = shared.lock() {
            *shared = status.clone();
        }
        if status.playing || status.ended || changed {
            let _ = app.emit("player-status", &status);
        }
        if let Some(path) = &status.local_path {
            if !status.ended && (changed || saved.elapsed() > Duration::from_secs(3)) {
                saved = Instant::now();
                let checkpoint = Checkpoint {
                    path: path.clone(),
                    position_secs: status.position_secs,
                    start_secs: 0.0,
                };
                if let Err(error) = store.save("playback.json", &Some(checkpoint)) {
                    eprintln!("checkpoint failed: {error}");
                }
            }
        }
    }
}

impl Player {
    pub fn spawn(app: AppHandle, store: Store) -> Self {
        let (sender, receiver) = channel();
        let status = std::sync::Arc::new(std::sync::Mutex::new(Status::default()));
        let shared = status.clone();
        thread::spawn(move || run(app, store, receiver, shared));
        Self { sender, status }
    }

    fn send(&self, message: Message) -> Result<(), String> {
        self.sender.send(message).map_err(err)
    }

    fn load(
        &self,
        data: Vec<u8>,
        path: Option<String>,
        resume_at: f64,
        play: bool,
    ) -> Result<(), String> {
        let (reply, result) = channel();
        self.send(Message::Load {
            data,
            path,
            resume_at,
            play,
            reply,
        })?;
        result.recv().map_err(err)?
    }
}

#[allow(non_snake_case)]
#[tauri::command(async)]
pub fn load_track(
    store: State<Store>,
    player: State<Player>,
    path: String,
    resumeAt: Option<f64>,
) -> Result<(), String> {
    let audio = store.read_mus(&path)?.audio;
    let resume = resumeAt.filter(|v| v.is_finite() && *v >= 0.0);
    player.load(audio, Some(path), resume.unwrap_or(0.0), resume.is_none())
}

#[tauri::command]
pub async fn load_stream(player: State<'_, Player>, url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only HTTPS streams are supported.".into());
    }
    let data = crate::jamendo::fetch(&url, 40 * 1024 * 1024).await?;
    player.load(data, None, 0.0, true)
}

#[tauri::command]
pub fn player_play(player: State<Player>) -> Result<(), String> {
    player.send(Message::Play)
}

#[tauri::command]
pub fn player_pause(player: State<Player>) -> Result<(), String> {
    player.send(Message::Pause)
}

#[tauri::command]
pub fn player_stop(store: State<Store>, player: State<Player>) -> Result<(), String> {
    player.send(Message::Stop)?;
    store.save("playback.json", &None::<Checkpoint>)
}

#[tauri::command]
pub fn player_seek(player: State<Player>, secs: f64) -> Result<(), String> {
    if !secs.is_finite() || secs < 0.0 {
        return Err("Invalid position.".into());
    }
    player.send(Message::Seek(secs))
}

#[tauri::command]
pub fn player_volume(player: State<Player>, volume: f32) -> Result<(), String> {
    player.send(Message::Volume(volume.clamp(0.0, 1.0)))
}

#[tauri::command]
pub fn active_playback(player: State<Player>) -> Result<Status, String> {
    Ok(player.status.lock().map_err(err)?.clone())
}

#[tauri::command]
pub fn get_playback_checkpoint(store: State<Store>) -> Option<Checkpoint> {
    store.load("playback.json")
}
