//! Mojang `textures` profile property decoder, strict `textures.minecraft.net` URL validator,
//! `64x64` skin / `64x32` cape PNG decoder, and clean-room procedural default character skins.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use ground_protocol::packets::ProfileProperty;
use serde::Deserialize;
use std::io::Cursor;
use uuid::Uuid;

pub const SKIN_WIDTH: usize = 64;
pub const SKIN_HEIGHT: usize = 64;
pub const SKIN_RGBA_BYTES: usize = SKIN_WIDTH * SKIN_HEIGHT * 4;

pub const CAPE_WIDTH: usize = 64;
pub const CAPE_HEIGHT: usize = 32;
pub const CAPE_RGBA_BYTES: usize = CAPE_WIDTH * CAPE_HEIGHT * 4;

pub const MAX_TEXTURE_PNG_BYTES: usize = 512 * 1024;
pub const MAX_PROFILE_JSON_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkinModel {
    #[default]
    Classic,
    Slim,
}

impl SkinModel {
    #[inline]
    pub const fn arm_width_px(self) -> f32 {
        match self {
            Self::Classic => 4.0,
            Self::Slim => 3.0,
        }
    }

    /// Matches vanilla Java's UUID bit-parity fallback (`hashCode & 1 == 1` -> Alex/Slim).
    pub fn default_for_uuid(uuid: Uuid) -> Self {
        let bytes = uuid.as_bytes();
        let hi = i64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);
        let lo = i64::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ]);
        let hilo = hi ^ lo;
        let hash = ((hilo >> 32) ^ hilo) as i32;
        if (hash & 1) != 0 {
            Self::Slim
        } else {
            Self::Classic
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProfileTextures {
    pub skin_url: Option<String>,
    pub skin_model: SkinModel,
    pub cape_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DecodedPlayerSkin {
    pub model: SkinModel,
    pub skin_rgba_64x64: Vec<u8>,
    pub cape_rgba_64x32: Option<Vec<u8>>,
}

#[derive(Debug, Deserialize)]
struct TexturesPayloadJson {
    textures: Option<TexturesMapJson>,
}

#[derive(Debug, Deserialize)]
struct TexturesMapJson {
    #[serde(rename = "SKIN")]
    skin: Option<TextureEntryJson>,
    #[serde(rename = "CAPE")]
    cape: Option<TextureEntryJson>,
}

#[derive(Debug, Deserialize)]
struct TextureEntryJson {
    url: String,
    metadata: Option<TextureMetadataJson>,
}

#[derive(Debug, Deserialize)]
struct TextureMetadataJson {
    model: Option<String>,
}

/// Validates and upgrades official Mojang CDN URLs (`http(s)://textures.minecraft.net/...` -> `https://textures.minecraft.net/...`).
/// Rejects every other host, IP literal, userinfo credential, or custom port.
pub fn validate_mojang_texture_url(raw_url: &str) -> Result<String, String> {
    let mut url =
        reqwest::Url::parse(raw_url.trim()).map_err(|e| format!("invalid texture URL: {e}"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("texture URL must not contain userinfo".into());
    }
    if url.port().is_some() {
        return Err("texture URL must not specify an explicit port".into());
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            url.set_scheme("https")
                .map_err(|()| "failed upgrading texture URL scheme to https".to_owned())?;
        }
        other => return Err(format!("disallowed texture URL scheme `{other}`")),
    }
    if url.host_str() != Some("textures.minecraft.net") {
        return Err(format!(
            "disallowed texture host `{:?}` (must be textures.minecraft.net)",
            url.host_str()
        ));
    }
    if !url.path().starts_with("/texture/") {
        return Err("Mojang texture path must start with `/texture/`".into());
    }
    Ok(url.into())
}

/// Decodes Mojang's base64 `"textures"` `ProfileProperty` JSON safely without panicking.
pub fn decode_profile_textures(
    properties: &[ProfileProperty],
    fallback_uuid: Uuid,
) -> Option<ResolvedProfileTextures> {
    let prop = properties.iter().find(|p| p.name == "textures")?;
    if prop.value.len() > (MAX_PROFILE_JSON_BYTES * 4) / 3 + 16 {
        return None;
    }
    let decoded = STANDARD
        .decode(prop.value.trim())
        .or_else(|_| STANDARD_NO_PAD.decode(prop.value.trim()))
        .ok()?;
    if decoded.len() > MAX_PROFILE_JSON_BYTES {
        return None;
    }
    let parsed: TexturesPayloadJson = serde_json::from_slice(&decoded).ok()?;
    let map = parsed.textures?;

    let mut skin_url = None;
    let mut skin_model = SkinModel::default_for_uuid(fallback_uuid);
    if let Some(skin) = map.skin {
        if let Ok(valid) = validate_mojang_texture_url(&skin.url) {
            skin_url = Some(valid);
        }
        skin_model = match skin.metadata.as_ref().and_then(|m| m.model.as_deref()) {
            Some("slim") => SkinModel::Slim,
            Some("classic") | Some("default") => SkinModel::Classic,
            _ if skin_url.is_some() => SkinModel::Classic,
            _ => skin_model,
        };
    }

    let cape_url = map
        .cape
        .and_then(|c| validate_mojang_texture_url(&c.url).ok());

    Some(ResolvedProfileTextures {
        skin_url,
        skin_model,
        cape_url,
    })
}

fn decode_png_rgba_raw(png_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if png_bytes.len() > MAX_TEXTURE_PNG_BYTES {
        return Err("texture PNG exceeds maximum 512 KiB limit".into());
    }
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("invalid PNG header: {e}"))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return Err(format!("unsupported texture PNG dimensions {w}x{h}"));
    }
    let buf_size = reader.output_buffer_size();
    if buf_size > 2 * 1024 * 1024 {
        return Err("decoded PNG buffer too large".into());
    }
    let mut raw = vec![0u8; buf_size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|e| format!("failed decoding PNG frame: {e}"))?;
    let data = &raw[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for rgb in data.as_chunks::<3>().0 {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for ga in data.as_chunks::<2>().0 {
                out.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for &g in data {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        other => return Err(format!("unsupported PNG color type {other:?}")),
    };
    Ok((w, h, rgba))
}

#[inline]
fn blit_rect(
    dst: &mut [u8],
    dst_w: usize,
    src: &[u8],
    src_w: usize,
    src_rect: (usize, usize, usize, usize),
    dst_xy: (usize, usize),
) {
    let (src_x, src_y, w, h) = src_rect;
    let (dst_x, dst_y) = dst_xy;
    for row in 0..h {
        for col in 0..w {
            let si = ((src_y + row) * src_w + (src_x + col)) * 4;
            let di = ((dst_y + row) * dst_w + (dst_x + col)) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
}

fn resample_rgba_nearest(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    let mut out = vec![0u8; dst_w * dst_h * 4];
    for y in 0..dst_h {
        let sy = (y * (src_h as usize)) / dst_h;
        for x in 0..dst_w {
            let sx = (x * (src_w as usize)) / dst_w;
            let si = (sy * (src_w as usize) + sx) * 4;
            let di = (y * dst_w + x) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

/// Decodes a Mojang skin PNG into canonical `64x64` RGBA (mirroring legacy `64x32` limbs cleanly).
pub fn decode_skin_rgba_64x64(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = decode_png_rgba_raw(png_bytes)?;
    if w == 64 && h == 64 {
        return Ok(rgba);
    }
    if w == 64 && h == 32 {
        let mut upgraded = vec![0u8; SKIN_RGBA_BYTES];
        blit_rect(&mut upgraded, 64, &rgba, 64, (0, 0, 64, 32), (0, 0));
        // Mirror legacy right leg (0,16..16,32) to left leg (16,48) and right arm (40,16..56,32) to left arm (32,48)
        blit_rect(&mut upgraded, 64, &rgba, 64, (0, 16, 16, 16), (16, 48));
        blit_rect(&mut upgraded, 64, &rgba, 64, (40, 16, 16, 16), (32, 48));
        return Ok(upgraded);
    }
    if w == h && w >= 64 {
        return Ok(resample_rgba_nearest(&rgba, w, h, SKIN_WIDTH, SKIN_HEIGHT));
    }
    Err(format!("unsupported skin texture dimensions {w}x{h}"))
}

/// Decodes a Mojang cape PNG into canonical `64x32` RGBA bytes.
pub fn decode_cape_rgba_64x32(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = decode_png_rgba_raw(png_bytes)?;
    if w == 64 && h == 32 {
        return Ok(rgba);
    }
    if w >= 64 && h * 2 == w {
        return Ok(resample_rgba_nearest(&rgba, w, h, CAPE_WIDTH, CAPE_HEIGHT));
    }
    Err(format!("unsupported cape texture dimensions {w}x{h}"))
}

/// Fetches a Mojang CDN PNG texture from `https://textures.minecraft.net/texture/...` with size & type checks.
pub async fn fetch_validated_texture_png(
    client: &reqwest::Client,
    raw_url: &str,
) -> Result<Vec<u8>, String> {
    let validated = validate_mojang_texture_url(raw_url)?;
    let resp = client
        .get(&validated)
        .send()
        .await
        .map_err(|e| format!("texture HTTP request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("texture HTTP status {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("failed reading texture response: {e}"))?;
    if bytes.len() > MAX_TEXTURE_PNG_BYTES {
        return Err("remote texture exceeds 512 KiB limit".into());
    }
    Ok(bytes.to_vec())
}

fn fill_uv_box(
    rgba: &mut [u8],
    u0: usize,
    v0: usize,
    w: usize,
    h: usize,
    d: usize,
    color: [u8; 4],
) {
    // Standard MC skin UV box spans [u0 .. u0 + 2*d + 2*w] x [v0 .. v0 + d + h]
    let total_w = (2 * d + 2 * w).min(SKIN_WIDTH.saturating_sub(u0));
    let total_h = (d + h).min(SKIN_HEIGHT.saturating_sub(v0));
    for y in v0..v0 + total_h {
        for x in u0..u0 + total_w {
            let idx = (y * SKIN_WIDTH + x) * 4;
            let shade = if ((x + y) & 1) == 0 { 4i16 } else { -4i16 };
            rgba[idx] = (i16::from(color[0]) + shade).clamp(0, 255) as u8;
            rgba[idx + 1] = (i16::from(color[1]) + shade).clamp(0, 255) as u8;
            rgba[idx + 2] = (i16::from(color[2]) + shade).clamp(0, 255) as u8;
            rgba[idx + 3] = color[3];
        }
    }
}

#[inline]
fn set_px(rgba: &mut [u8], x: usize, y: usize, color: [u8; 4]) {
    if x < SKIN_WIDTH && y < SKIN_HEIGHT {
        let idx = (y * SKIN_WIDTH + x) * 4;
        rgba[idx..idx + 4].copy_from_slice(&color);
    }
}

/// Generates a clean-room `64x64` UV-mapped pixel-art character texture seeded deterministically by UUID.
pub fn procedural_default_skin_64x64(uuid: Uuid, model: SkinModel) -> Vec<u8> {
    let mut rgba = vec![0u8; SKIN_RGBA_BYTES];
    let h = (uuid.as_u128() ^ 0xA5A5_5A5A_1234_5678) as u64;
    let shirt_palette: [[u8; 4]; 6] = [
        [46, 174, 186, 255],
        [58, 152, 92, 255],
        [192, 76, 68, 255],
        [208, 148, 46, 255],
        [114, 92, 186, 255],
        [72, 128, 198, 255],
    ];
    let shirt = shirt_palette[(h as usize) % shirt_palette.len()];
    let skin = match (h >> 4) % 3 {
        0 => [232, 188, 152, 255],
        1 => [212, 162, 126, 255],
        _ => [168, 118, 86, 255],
    };
    let hair = match (h >> 8) % 3 {
        0 => [74, 52, 36, 255],
        1 => [178, 92, 42, 255],
        _ => [42, 44, 52, 255],
    };
    let pants = [52, 68, 118, 255];

    // Head base (0, 0, 8, 8, 8) + hair crown + eyes on front face (8..16, 8..16)
    fill_uv_box(&mut rgba, 0, 0, 8, 8, 8, skin);
    for x in 0..32 {
        for y in 0..8 {
            set_px(&mut rgba, x, y, hair);
        }
    }
    for x in 8..16 {
        set_px(&mut rgba, x, 8, hair);
        set_px(&mut rgba, x, 9, hair);
    }
    // Eyes
    set_px(&mut rgba, 9, 12, [245, 248, 255, 255]);
    set_px(&mut rgba, 10, 12, [44, 96, 178, 255]);
    set_px(&mut rgba, 13, 12, [44, 96, 178, 255]);
    set_px(&mut rgba, 14, 12, [245, 248, 255, 255]);
    // Mouth
    for x in 11..13 {
        set_px(&mut rgba, x, 14, [138, 88, 72, 255]);
    }

    // Torso (16, 16, 8, 12, 4)
    fill_uv_box(&mut rgba, 16, 16, 8, 12, 4, shirt);
    // Right leg (0, 16, 4, 12, 4) & Left leg (16, 48, 4, 12, 4)
    fill_uv_box(&mut rgba, 0, 16, 4, 12, 4, pants);
    fill_uv_box(&mut rgba, 16, 48, 4, 12, 4, pants);
    // Arms: classic 4px vs slim 3px
    let arm_w = match model {
        SkinModel::Classic => 4,
        SkinModel::Slim => 3,
    };
    fill_uv_box(&mut rgba, 40, 16, arm_w, 12, 4, skin);
    fill_uv_box(&mut rgba, 32, 48, arm_w, 12, 4, skin);
    // Shirt sleeves on upper 4 rows of arms
    for y in 20..24 {
        for x in 40..(40 + 8 + arm_w * 2) {
            set_px(&mut rgba, x, y, shirt);
        }
    }
    for y in 52..56 {
        for x in 32..(32 + 8 + arm_w * 2) {
            set_px(&mut rgba, x, y, shirt);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_test_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
        }
        out
    }

    #[test]
    fn validates_mojang_texture_urls_strictly_and_parses_base64_profile() {
        assert_eq!(
            validate_mojang_texture_url("http://textures.minecraft.net/texture/abc123").unwrap(),
            "https://textures.minecraft.net/texture/abc123"
        );
        assert_eq!(
            validate_mojang_texture_url("https://textures.minecraft.net/texture/def456").unwrap(),
            "https://textures.minecraft.net/texture/def456"
        );
        assert!(validate_mojang_texture_url("https://evil.example.com/texture/x").is_err());
        assert!(validate_mojang_texture_url("https://127.0.0.1/texture/x").is_err());
        assert!(validate_mojang_texture_url("ftp://textures.minecraft.net/texture/x").is_err());

        let json = r#"{
            "textures": {
                "SKIN": {
                    "url": "http://textures.minecraft.net/texture/skin999",
                    "metadata": { "model": "slim" }
                },
                "CAPE": {
                    "url": "https://textures.minecraft.net/texture/cape888"
                }
            }
        }"#;
        let b64 = STANDARD.encode(json.as_bytes());
        let resolved = decode_profile_textures(
            &[ProfileProperty {
                name: "textures".into(),
                value: b64,
                signature: Some("sig".into()),
            }],
            Uuid::new_v4(),
        )
        .expect("textures decoded");

        assert_eq!(
            resolved.skin_url.as_deref(),
            Some("https://textures.minecraft.net/texture/skin999")
        );
        assert_eq!(resolved.skin_model, SkinModel::Slim);
        assert_eq!(
            resolved.cape_url.as_deref(),
            Some("https://textures.minecraft.net/texture/cape888")
        );
    }

    #[test]
    fn upgrades_legacy_64x32_skin_and_builds_procedural_64x64_and_cape() {
        let mut legacy = vec![120u8; 64 * 32 * 4];
        // Stamp distinctive red pixel in right leg UV (0, 16) and blue in right arm (40, 16)
        let r_idx = (16 * 64) * 4;
        legacy[r_idx..r_idx + 4].copy_from_slice(&[255, 0, 0, 255]);
        let a_idx = (16 * 64 + 40) * 4;
        legacy[a_idx..a_idx + 4].copy_from_slice(&[0, 0, 255, 255]);

        let png_bytes = encode_test_png(64, 32, &legacy);
        let upgraded = decode_skin_rgba_64x64(&png_bytes).unwrap();
        assert_eq!(upgraded.len(), SKIN_RGBA_BYTES);
        // Mirrored onto left leg (16, 48) and left arm (32, 48)
        let l_idx = (48 * 64 + 16) * 4;
        assert_eq!(&upgraded[l_idx..l_idx + 4], &[255, 0, 0, 255]);
        let la_idx = (48 * 64 + 32) * 4;
        assert_eq!(&upgraded[la_idx..la_idx + 4], &[0, 0, 255, 255]);

        let cape_png = encode_test_png(64, 32, &vec![200u8; CAPE_RGBA_BYTES]);
        assert_eq!(
            decode_cape_rgba_64x32(&cape_png).unwrap().len(),
            CAPE_RGBA_BYTES
        );

        let def_skin = procedural_default_skin_64x64(Uuid::new_v4(), SkinModel::Classic);
        assert_eq!(def_skin.len(), SKIN_RGBA_BYTES);
    }
}
