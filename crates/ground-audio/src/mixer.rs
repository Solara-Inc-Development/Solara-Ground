//! Polyphonic spatial software audio mixer with stereo panning and 16-bit WAV encoding.

use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct ActiveVoice {
    pub samples: Arc<Vec<f32>>,
    pub cursor: f32,
    pub pitch_step: f32,
    pub gain_left: f32,
    pub gain_right: f32,
}

/// Computes stereo left/right linear gains from listener yaw & 3D vector to source.
pub fn stereo_pan_gains(
    listener_pos: [f32; 3],
    listener_yaw_deg: f32,
    source_pos: Option<[f32; 3]>,
    base_gain: f32,
) -> (f32, f32) {
    let gain = base_gain.clamp(0.0, 1.5);
    let Some(src) = source_pos else {
        return (gain, gain);
    };
    let dx = src[0] - listener_pos[0];
    let dz = src[2] - listener_pos[2];
    let dist_xz = (dx * dx + dz * dz).sqrt();
    if dist_xz < 0.05 {
        return (gain, gain);
    }
    let yaw = listener_yaw_deg.to_radians();
    // Right-hand vector in Minecraft world coordinates for yaw (0 deg = +Z)
    let right_x = -yaw.cos();
    let right_z = -yaw.sin();
    let pan = ((dx * right_x + dz * right_z) / dist_xz).clamp(-1.0, 1.0);
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    (gain * angle.cos(), gain * angle.sin())
}

/// Software multi-voice mixer supporting pitch scaling and spatial stereo panning.
#[derive(Debug, Default)]
pub struct AudioMixer {
    voices: Vec<ActiveVoice>,
}

impl AudioMixer {
    pub const MAX_VOICES: usize = 32;

    pub fn push_voice(
        &mut self,
        samples: Arc<Vec<f32>>,
        pitch: f32,
        gain_left: f32,
        gain_right: f32,
    ) {
        if samples.is_empty() || (gain_left <= 0.001 && gain_right <= 0.001) {
            return;
        }
        if self.voices.len() >= Self::MAX_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(ActiveVoice {
            samples,
            cursor: 0.0,
            pitch_step: pitch.clamp(0.25, 4.0),
            gain_left,
            gain_right,
        });
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Renders `frame_count` interleaved `[L, R, L, R, ...]` 16-bit PCM samples and retires finished voices.
    pub fn render_stereo_i16(&mut self, frame_count: usize) -> Vec<i16> {
        let mut out = vec![0i16; frame_count * 2];
        for frame in 0..frame_count {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for voice in &mut self.voices {
                let idx = voice.cursor as usize;
                if idx < voice.samples.len() {
                    let s0 = voice.samples[idx];
                    let s1 = voice.samples[(idx + 1).min(voice.samples.len() - 1)];
                    let frac = voice.cursor - (idx as f32);
                    let sample = s0 + (s1 - s0) * frac;
                    l += sample * voice.gain_left;
                    r += sample * voice.gain_right;
                    voice.cursor += voice.pitch_step;
                }
            }
            out[frame * 2] = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
            out[frame * 2 + 1] = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.voices
            .retain(|v| (v.cursor as usize) < v.samples.len());
        out
    }
}

/// Encodes interleaved stereo `[L, R, ...]` 16-bit PCM frames as a standard 44-byte RIFF/WAVE payload.
pub fn encode_wav_16bit_stereo(interleaved_lr: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (interleaved_lr.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 4;
    let mut out = Vec::with_capacity(44 + interleaved_lr.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // Stereo
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in interleaved_lr {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
