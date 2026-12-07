//! Pure-Rust OGG Vorbis decoding, Mojang `sounds.json` catalog resolution, and category volume mixer settings.

use crate::{SAMPLE_RATE_HZ, SfxEvent};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum AudioCategory {
    Master = 0,
    Music = 1,
    Records = 2,
    Weather = 3,
    Blocks = 4,
    Hostile = 5,
    Neutral = 6,
    Players = 7,
    Ambient = 8,
    Voice = 9,
    Ui = 10,
}

impl AudioCategory {
    pub const fn from_protocol_ordinal(ord: i32) -> Self {
        match ord {
            0 => Self::Master,
            1 => Self::Music,
            2 => Self::Records,
            3 => Self::Weather,
            4 => Self::Blocks,
            5 => Self::Hostile,
            6 => Self::Neutral,
            7 => Self::Players,
            8 => Self::Ambient,
            9 => Self::Voice,
            10 => Self::Ui,
            _ => Self::Master,
        }
    }
}

/// Per-category linear volume sliders in `[0.0, 1.0]`.
#[derive(Debug, Clone)]
pub struct CategoryVolumes {
    levels: [f32; 11],
}

impl Default for CategoryVolumes {
    fn default() -> Self {
        let mut levels = [1.0; 11];
        levels[AudioCategory::Music as usize] = 0.65;
        levels[AudioCategory::Ambient as usize] = 0.85;
        Self { levels }
    }
}

impl CategoryVolumes {
    pub fn get(&self, category: AudioCategory) -> f32 {
        self.levels[category as usize]
    }

    pub fn set(&mut self, category: AudioCategory, value: f32) {
        self.levels[category as usize] = value.clamp(0.0, 1.0);
    }

    #[inline]
    pub fn effective_gain(&self, category: AudioCategory) -> f32 {
        let master = self.levels[AudioCategory::Master as usize];
        if category == AudioCategory::Master {
            master
        } else {
            (master * self.levels[category as usize]).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RawSoundEntry {
    Simple(String),
    Detailed {
        name: String,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default = "default_one")]
        pitch: f32,
        #[serde(default = "default_weight")]
        weight: u32,
        #[serde(default)]
        stream: bool,
        #[serde(rename = "type", default)]
        kind: Option<String>,
    },
}

const fn default_one() -> f32 {
    1.0
}

const fn default_weight() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
struct RawSoundEventDef {
    #[serde(default)]
    sounds: Vec<RawSoundEntry>,
}

/// Single resolved `.ogg` asset variation inside a `sounds.json` event.
#[derive(Debug, Clone)]
pub struct SoundAssetEntry {
    pub sound_path: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub stream: bool,
    pub is_nested_event: bool,
}

impl SoundAssetEntry {
    /// Converts `"dig/stone1"` or `"minecraft:dig/stone1"` into the local Mojang asset index key.
    pub fn asset_key(&self) -> String {
        let bare = self
            .sound_path
            .strip_prefix("minecraft:")
            .unwrap_or(&self.sound_path);
        format!("minecraft/sounds/{bare}.ogg")
    }
}

/// Parsed `minecraft/sounds.json` registry mapping event keys (`"block.stone.break"`) to asset candidates.
#[derive(Debug, Clone, Default)]
pub struct SoundCatalog {
    events: HashMap<String, Vec<SoundAssetEntry>>,
}

impl SoundCatalog {
    /// Parses a Mojang `sounds.json` payload (never panicking on malformed entries).
    pub fn parse_sounds_json(raw_json: &str) -> Result<Self, serde_json::Error> {
        let parsed: HashMap<String, RawSoundEventDef> = serde_json::from_str(raw_json)?;
        let mut events = HashMap::with_capacity(parsed.len());
        for (key, def) in parsed {
            let norm_key = key.strip_prefix("minecraft:").unwrap_or(&key).to_owned();
            let list = def
                .sounds
                .into_iter()
                .map(|item| match item {
                    RawSoundEntry::Simple(name) => SoundAssetEntry {
                        sound_path: name,
                        volume: 1.0,
                        pitch: 1.0,
                        weight: 1,
                        stream: false,
                        is_nested_event: false,
                    },
                    RawSoundEntry::Detailed {
                        name,
                        volume,
                        pitch,
                        weight,
                        stream,
                        kind,
                    } => SoundAssetEntry {
                        sound_path: name,
                        volume: volume.clamp(0.0, 4.0),
                        pitch: pitch.clamp(0.25, 4.0),
                        weight: weight.max(1),
                        stream,
                        is_nested_event: kind.as_deref() == Some("event"),
                    },
                })
                .collect();
            events.insert(norm_key, list);
        }
        Ok(Self { events })
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Selects a weighted sound entry for `event_key` using `seed`, following up to 4 nested `"type": "event"` links.
    pub fn pick_sound(&self, event_key: &str, seed: u64) -> Option<SoundAssetEntry> {
        let mut current = event_key.strip_prefix("minecraft:").unwrap_or(event_key);
        let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
        for _ in 0..4 {
            let entries = self.events.get(current)?;
            let total_w: u64 = entries.iter().map(|e| u64::from(e.weight.max(1))).sum();
            if total_w == 0 {
                return None;
            }
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let mut roll = state % total_w;
            let mut picked = &entries[0];
            for entry in entries {
                let w = u64::from(entry.weight.max(1));
                if roll < w {
                    picked = entry;
                    break;
                }
                roll -= w;
            }
            if !picked.is_nested_event {
                return Some(picked.clone());
            }
            current = picked
                .sound_path
                .strip_prefix("minecraft:")
                .unwrap_or(&picked.sound_path);
        }
        None
    }
}

/// Decodes a pure-Rust OGG Vorbis stream into normalized mono `[-1.0, 1.0]` `f32` samples and source sample rate.
pub fn decode_ogg_vorbis_to_mono_f32(ogg_bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(ogg_bytes))
        .map_err(|e| format!("invalid OGG Vorbis stream: {e}"))?;
    let sample_rate = reader.ident_hdr.audio_sample_rate.max(1);
    let channels = usize::from(reader.ident_hdr.audio_channels.max(1));
    let mut mono = Vec::new();
    while let Some(pcm) = reader
        .read_dec_packet_itl()
        .map_err(|e| format!("Vorbis decode error: {e}"))?
    {
        for frame in pcm.chunks(channels) {
            let sum: f32 = frame.iter().map(|&s| f32::from(s) / 32768.0).sum();
            mono.push(sum / (frame.len() as f32));
        }
    }
    Ok((mono, sample_rate))
}

/// Linearly resamples mono `f32` audio from `src_hz` to `SAMPLE_RATE_HZ` when rates differ.
pub fn resample_mono_to_target(samples: &[f32], src_hz: u32) -> Vec<f32> {
    if samples.is_empty() || src_hz == 0 || src_hz == SAMPLE_RATE_HZ {
        return samples.to_vec();
    }
    let ratio = (SAMPLE_RATE_HZ as f64) / (src_hz as f64);
    let out_len = ((samples.len() as f64) * ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = (i as f64) / ratio;
        let idx = (src_pos.floor() as usize).min(samples.len() - 1);
        let next = (idx + 1).min(samples.len() - 1);
        let frac = (src_pos - (idx as f64)) as f32;
        out.push(samples[idx] + (samples[next] - samples[idx]) * frac);
    }
    out
}

/// Maps any MC sound event key (`"block.chest.open"`, `"entity.player.hurt"`, etc.) to a clean-room synth fallback.
pub fn fallback_sfx_for_key(sound_key: &str) -> SfxEvent {
    let k = sound_key.strip_prefix("minecraft:").unwrap_or(sound_key);
    if k.contains(".break") || k.ends_with(".destroy") {
        SfxEvent::BlockBreak
    } else if k.contains(".place") || k.contains(".open") || k.contains(".close") {
        SfxEvent::BlockPlace
    } else if k.contains(".step") || k.contains(".fall") {
        SfxEvent::Footstep
    } else if k.contains(".hurt") || k.contains(".death") {
        SfxEvent::Hurt
    } else if k.contains(".eat") || k.contains(".drink") {
        SfxEvent::EatFood
    } else if k.contains("arrow.shoot") || k.contains("bow") {
        SfxEvent::BowShoot
    } else if k.contains("levelup") {
        SfxEvent::LevelUp
    } else if k.contains("pickup") || k.contains("bucket") || k.contains("item.") {
        SfxEvent::ItemPickup
    } else {
        SfxEvent::UiClick
    }
}
