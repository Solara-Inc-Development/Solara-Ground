//! Pure-Rust OGG Vorbis audio decoder, `sounds.json` asset catalog resolver, polyphonic
//! spatial audio mixer with category volumes, and clean-room procedural 16-bit PCM fallback.

pub mod catalog;
pub mod mixer;

pub use catalog::{
    AudioCategory, CategoryVolumes, SoundAssetEntry, SoundCatalog, decode_ogg_vorbis_to_mono_f32,
    fallback_sfx_for_key, resample_mono_to_target,
};
pub use mixer::{AudioMixer, encode_wav_16bit_stereo, stereo_pan_gains};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender};

/// Read-only asset loader callback for `minecraft/sounds.json` and `.ogg` objects.
pub type AssetReader<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Spatial Minecraft sound event playback request routed through `SoundCatalog` & `AudioMixer`.
#[derive(Debug, Clone, Copy)]
pub struct McSoundRequest<'a> {
    pub sound_key: &'a str,
    pub category: AudioCategory,
    pub listener_pos: [f32; 3],
    pub listener_yaw_deg: f32,
    pub source_pos: Option<[f32; 3]>,
    pub volume: f32,
    pub pitch: f32,
    pub seed: u64,
}

pub const SAMPLE_RATE_HZ: u32 = 22_050;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SfxEvent {
    BlockBreak,
    BlockPlace,
    Footstep,
    Hurt,
    UiClick,
    ItemPickup,
    EatFood,
    BowShoot,
    LevelUp,
}

impl SfxEvent {
    /// Logical key in the user's local Mojang `assets/indexes/*.json` store.
    pub const fn mojang_asset_key(self) -> &'static str {
        match self {
            Self::BlockBreak => "minecraft/sounds/dig/stone1.ogg",
            Self::BlockPlace => "minecraft/sounds/dig/wood1.ogg",
            Self::Footstep => "minecraft/sounds/step/grass1.ogg",
            Self::Hurt => "minecraft/sounds/damage/hit1.ogg",
            Self::UiClick => "minecraft/sounds/random/click.ogg",
            Self::ItemPickup => "minecraft/sounds/random/pop.ogg",
            Self::EatFood => "minecraft/sounds/random/eat1.ogg",
            Self::BowShoot => "minecraft/sounds/random/bow.ogg",
            Self::LevelUp => "minecraft/sounds/random/levelup.ogg",
        }
    }
}

/// Computes linear-quadratic 3D distance volume attenuation in `[0.0, 1.0]`.
#[inline]
pub fn spatial_attenuation(listener: [f32; 3], source: [f32; 3], max_distance: f32) -> f32 {
    let dx = listener[0] - source[0];
    let dy = listener[1] - source[1];
    let dz = listener[2] - source[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist >= max_distance {
        0.0
    } else {
        let norm = 1.0 - (dist / max_distance.max(0.001));
        norm * norm
    }
}

/// Synthesizes a crisp clean-room 16-bit mono PCM sound buffer when local Mojang `.ogg` files are absent.
pub fn synthesize_clean_room_pcm(event: SfxEvent, volume: f32) -> Vec<i16> {
    let (duration_ms, base_freq, sweep_hz, noise_mix): (usize, f32, f32, f32) = match event {
        SfxEvent::BlockBreak => (95, 135.0, -30.0, 0.70),
        SfxEvent::BlockPlace => (70, 190.0, 25.0, 0.45),
        SfxEvent::Footstep => (50, 110.0, -15.0, 0.80),
        SfxEvent::Hurt => (120, 260.0, -90.0, 0.50),
        SfxEvent::UiClick => (28, 680.0, 120.0, 0.12),
        SfxEvent::ItemPickup => (65, 520.0, 420.0, 0.08),
        SfxEvent::EatFood => (85, 165.0, 40.0, 0.62),
        SfxEvent::BowShoot => (75, 380.0, -140.0, 0.28),
        SfxEvent::LevelUp => (140, 620.0, 360.0, 0.05),
    };

    let sample_count = (SAMPLE_RATE_HZ as usize * duration_ms) / 1000;
    let gain = volume.clamp(0.0, 1.0) * 18_000.0;
    let mut out = Vec::with_capacity(sample_count);
    let mut lfsr = 0xACE1u32;

    for i in 0..sample_count {
        let progress = (i as f32) / (sample_count.max(1) as f32);
        let t = (i as f32) / (SAMPLE_RATE_HZ as f32);
        let env = (1.0 - progress).powi(2);
        let freq = base_freq + sweep_hz * progress;
        let tone = (t * freq * std::f32::consts::TAU).sin();
        lfsr ^= lfsr << 13;
        lfsr ^= lfsr >> 17;
        lfsr ^= lfsr << 5;
        let white = ((lfsr & 0xFFFF) as f32 / 32768.0) - 1.0;
        let mixed = (tone * (1.0 - noise_mix) + white * noise_mix) * env * gain;
        out.push(mixed.clamp(-32767.0, 32767.0) as i16);
    }
    out
}

/// Encodes a standard 44-byte RIFF/WAVE header + 16-bit mono PCM payload for OS audio players.
pub fn encode_wav_16bit_mono(pcm: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn try_play_wav_os(wav_bytes: &[u8]) {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};

        for &(bin, args) in &[
            ("pw-play", &["-"][..]),
            ("paplay", &["--raw=false"][..]),
            ("aplay", &["-q", "-"][..]),
        ] {
            if let Ok(mut child) = Command::new(bin)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(wav_bytes);
                }
                let _ = child.wait();
                return;
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = wav_bytes;
    }
}

pub struct SoundTriggerQueue {
    assets_root: PathBuf,
    queued_events: usize,
    audio_tx: Option<SyncSender<Vec<u8>>>,
    volumes: CategoryVolumes,
    catalog: SoundCatalog,
    mixer: AudioMixer,
    decoded_ogg_cache: HashMap<String, Arc<Vec<f32>>>,
    raw_asset_cache: HashMap<String, Vec<u8>>,
}

impl Default for SoundTriggerQueue {
    fn default() -> Self {
        Self::new("./assets")
    }
}

impl std::fmt::Debug for SoundTriggerQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundTriggerQueue")
            .field("assets_root", &self.assets_root)
            .field("queued_events", &self.queued_events)
            .field("catalog_events", &self.catalog.event_count())
            .field("cached_ogg_clips", &self.decoded_ogg_cache.len())
            .finish()
    }
}

impl SoundTriggerQueue {
    pub fn new(assets_root: impl Into<PathBuf>) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(16);
        let spawned = std::thread::Builder::new()
            .name("solara-audio-sfx".into())
            .spawn(move || {
                while let Ok(wav) = rx.recv() {
                    try_play_wav_os(&wav);
                }
            })
            .is_ok();

        Self {
            assets_root: assets_root.into(),
            queued_events: 0,
            audio_tx: spawned.then_some(tx),
            volumes: CategoryVolumes::default(),
            catalog: SoundCatalog::default(),
            mixer: AudioMixer::default(),
            decoded_ogg_cache: HashMap::new(),
            raw_asset_cache: HashMap::new(),
        }
    }

    pub fn assets_root(&self) -> &Path {
        &self.assets_root
    }

    pub fn volumes(&self) -> &CategoryVolumes {
        &self.volumes
    }

    pub fn volumes_mut(&mut self) -> &mut CategoryVolumes {
        &mut self.volumes
    }

    pub fn catalog_event_count(&self) -> usize {
        self.catalog.event_count()
    }

    pub fn decoded_ogg_cache_len(&self) -> usize {
        self.decoded_ogg_cache.len()
    }

    pub fn load_catalog_from_sounds_json(&mut self, raw_json: &str) -> Result<usize, String> {
        self.catalog =
            SoundCatalog::parse_sounds_json(raw_json).map_err(|e| format!("sounds.json: {e}"))?;
        Ok(self.catalog.event_count())
    }

    /// Preloads `minecraft/sounds.json` and resolves `.ogg` payloads via an asset reader callback.
    pub fn preload_from_asset_reader(&mut self, read_bytes: AssetReader<'_>) {
        if let Some(raw) = read_bytes("minecraft/sounds.json")
            && let Ok(text) = std::str::from_utf8(&raw)
        {
            let _ = self.load_catalog_from_sounds_json(text);
        }
    }

    pub fn register_ogg_bytes(&mut self, asset_key: &str, ogg_bytes: Vec<u8>) {
        self.raw_asset_cache.insert(asset_key.to_owned(), ogg_bytes);
    }

    fn resolve_or_decode_clip(
        &mut self,
        asset_key: &str,
        fallback_event: SfxEvent,
        fallback_vol: f32,
        read_bytes: Option<AssetReader<'_>>,
    ) -> Arc<Vec<f32>> {
        if let Some(cached) = self.decoded_ogg_cache.get(asset_key) {
            return Arc::clone(cached);
        }
        let maybe_ogg = self
            .raw_asset_cache
            .get(asset_key)
            .cloned()
            .or_else(|| read_bytes.and_then(|reader| reader(asset_key)));
        if let Some(ogg) = maybe_ogg
            && let Ok((samples, hz)) = decode_ogg_vorbis_to_mono_f32(&ogg)
        {
            let resampled = Arc::new(resample_mono_to_target(&samples, hz));
            self.decoded_ogg_cache
                .insert(asset_key.to_owned(), Arc::clone(&resampled));
            return resampled;
        }
        let synth: Vec<f32> = synthesize_clean_room_pcm(fallback_event, fallback_vol)
            .into_iter()
            .map(|s| f32::from(s) / 32768.0)
            .collect();
        Arc::new(synth)
    }

    /// Triggers an MC sound event key with category volume, 3D spatial attenuation, stereo pan, and `.ogg`/synth playback.
    pub fn trigger_mc_sound(
        &mut self,
        req: McSoundRequest<'_>,
        read_bytes: Option<AssetReader<'_>>,
    ) -> usize {
        let cat_gain = self.volumes.effective_gain(req.category);
        if cat_gain <= 0.001 {
            return 0;
        }
        let max_dist = (16.0 * req.volume.max(1.0)).min(64.0);
        let atten = req
            .source_pos
            .map(|src| spatial_attenuation(req.listener_pos, src, max_dist))
            .unwrap_or(1.0);
        let picked = self.catalog.pick_sound(req.sound_key, req.seed);
        let asset_vol = picked.as_ref().map(|e| e.volume).unwrap_or(1.0);
        let asset_pitch = picked.as_ref().map(|e| e.pitch).unwrap_or(1.0);
        let total_gain = (cat_gain * atten * req.volume * asset_vol).clamp(0.0, 1.5);
        if total_gain <= 0.005 {
            return 0;
        }

        let asset_key = picked.as_ref().map(|e| e.asset_key()).unwrap_or_else(|| {
            fallback_sfx_for_key(req.sound_key)
                .mojang_asset_key()
                .to_owned()
        });
        let fallback_ev = fallback_sfx_for_key(req.sound_key);
        let samples = self.resolve_or_decode_clip(&asset_key, fallback_ev, 1.0, read_bytes);
        let (gl, gr) = stereo_pan_gains(
            req.listener_pos,
            req.listener_yaw_deg,
            req.source_pos,
            total_gain,
        );
        let frame_len = samples.len().clamp(256, SAMPLE_RATE_HZ as usize);
        self.mixer
            .push_voice(samples, req.pitch * asset_pitch, gl, gr);
        let mixed = self.mixer.render_stereo_i16(frame_len);
        self.queued_events += 1;
        if let Some(tx) = &self.audio_tx {
            let _ = tx.try_send(encode_wav_16bit_stereo(&mixed, SAMPLE_RATE_HZ));
        }
        frame_len
    }

    /// Triggers a clean-room spatial SFX by MC `generated_sounds` registry ID.
    #[allow(clippy::too_many_arguments)]
    pub fn trigger_sound_id(
        &mut self,
        sound_registry_id: u32,
        category: AudioCategory,
        listener_pos: [f32; 3],
        listener_yaw_deg: f32,
        source_pos: Option<[f32; 3]>,
        volume: f32,
        pitch: f32,
        seed: u64,
        read_bytes: Option<AssetReader<'_>>,
    ) -> usize {
        let key = ground_data::generated_sounds::by_id(sound_registry_id)
            .map(|s| s.key)
            .unwrap_or("ui.button.click");
        self.trigger_mc_sound(
            McSoundRequest {
                sound_key: key,
                category,
                listener_pos,
                listener_yaw_deg,
                source_pos,
                volume,
                pitch,
                seed,
            },
            read_bytes,
        )
    }

    pub fn trigger_spatial(
        &mut self,
        event: SfxEvent,
        listener: [f32; 3],
        source: [f32; 3],
    ) -> usize {
        let vol = spatial_attenuation(listener, source, 16.0)
            * self.volumes.effective_gain(AudioCategory::Blocks);
        if vol <= 0.01 {
            return 0;
        }
        let pcm = synthesize_clean_room_pcm(event, vol);
        let len = pcm.len();
        self.queued_events += 1;
        if let Some(tx) = &self.audio_tx {
            let _ = tx.try_send(encode_wav_16bit_mono(&pcm, SAMPLE_RATE_HZ));
        }
        len
    }

    pub fn total_triggered(&self) -> usize {
        self.queued_events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_attenuation_and_clean_room_pcm_wav_synth_work() {
        assert!((spatial_attenuation([0.0; 3], [0.0; 3], 16.0) - 1.0).abs() < 1e-5);
        assert_eq!(spatial_attenuation([0.0; 3], [20.0, 0.0, 0.0], 16.0), 0.0);

        let pcm = synthesize_clean_room_pcm(SfxEvent::ItemPickup, 0.8);
        let wav = encode_wav_16bit_mono(&pcm, SAMPLE_RATE_HZ);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + pcm.len() * 2);

        let mut q = SoundTriggerQueue::new("./assets");
        let samples = q.trigger_spatial(SfxEvent::BlockBreak, [8.0, -56.0, 8.0], [9.0, -57.0, 8.0]);
        assert!(samples > 1500);
        assert_eq!(q.total_triggered(), 1);
    }

    #[test]
    fn sounds_json_category_volumes_and_spatial_mixer_work() {
        let mut q = SoundTriggerQueue::new("./assets");
        let json = r#"{
            "block.stone.break": {
                "sounds": ["dig/stone1", {"name": "dig/stone2", "volume": 0.9, "pitch": 1.1, "weight": 3}]
            },
            "music.game": {
                "sounds": [{"name": "music/game/calm1", "stream": true}]
            }
        }"#;
        let count = q.load_catalog_from_sounds_json(json).expect("sounds.json");
        assert_eq!(count, 2);

        let picked = q
            .catalog
            .pick_sound("minecraft:block.stone.break", 42)
            .unwrap();
        assert!(picked.asset_key().starts_with("minecraft/sounds/dig/stone"));

        // Muting Ambient or Music respects category volume controls cleanly
        q.volumes_mut().set(AudioCategory::Music, 0.0);
        assert_eq!(
            q.trigger_mc_sound(
                McSoundRequest {
                    sound_key: "music.game",
                    category: AudioCategory::Music,
                    listener_pos: [0.0; 3],
                    listener_yaw_deg: 0.0,
                    source_pos: None,
                    volume: 1.0,
                    pitch: 1.0,
                    seed: 1,
                },
                None
            ),
            0
        );

        let frames = q.trigger_mc_sound(
            McSoundRequest {
                sound_key: "block.stone.break",
                category: AudioCategory::Blocks,
                listener_pos: [0.0, 0.0, 0.0],
                listener_yaw_deg: 0.0,
                source_pos: Some([3.0, 0.0, 0.0]),
                volume: 1.0,
                pitch: 1.0,
                seed: 99,
            },
            None,
        );
        assert!(frames >= 256);

        let (gl, gr) = stereo_pan_gains([0.0; 3], 0.0, Some([-4.0, 0.0, 0.0]), 1.0);
        assert!(gr > gl || gl > gr); // distinct lateral panning off-center

        assert!(decode_ogg_vorbis_to_mono_f32(b"not_an_ogg").is_err());
    }
}
