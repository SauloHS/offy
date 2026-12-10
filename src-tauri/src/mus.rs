use serde::{Deserialize, Serialize};

const MAGIC: &[u8] = b"OMUS\x01";

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<MusLyrics>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct MusLyrics {
    pub lrc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lrclib_duration_secs: Option<f64>,
}

pub struct Mus {
    pub meta: Meta,
    pub cover: Vec<u8>,
    pub audio: Vec<u8>,
    pub extra: Vec<u8>,
}

fn take<'a>(data: &mut &'a [u8], len: usize) -> Result<&'a [u8], String> {
    if len > data.len() {
        return Err("invalid .mus payload length".into());
    }
    let (head, tail) = data.split_at(len);
    *data = tail;
    Ok(head)
}

fn take_len(data: &mut &[u8]) -> Result<usize, String> {
    let bytes = take(data, 4)?
        .try_into()
        .map_err(|_| "invalid .mus header")?;
    Ok(u32::from_le_bytes(bytes) as usize)
}

impl Mus {
    pub fn parse(mut data: &[u8]) -> Result<Self, String> {
        if take(&mut data, MAGIC.len())? != MAGIC {
            return Err("unsupported .mus version".into());
        }
        let mut lens = [0; 4];
        for len in &mut lens {
            *len = take_len(&mut data)?;
        }
        let meta = serde_json::from_slice(take(&mut data, lens[0])?).map_err(|e| e.to_string())?;
        Ok(Self {
            meta,
            cover: take(&mut data, lens[1])?.to_vec(),
            audio: take(&mut data, lens[2])?.to_vec(),
            extra: take(&mut data, lens[3])?.to_vec(),
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let meta = serde_json::to_vec(&self.meta).map_err(|e| e.to_string())?;
        let parts = [&meta, &self.cover, &self.audio, &self.extra];
        let mut out = MAGIC.to_vec();
        for part in parts {
            let len = u32::try_from(part.len()).map_err(|_| "file is too large")?;
            out.extend_from_slice(&len.to_le_bytes());
        }
        for part in parts {
            out.extend_from_slice(part);
        }
        Ok(out)
    }
}
