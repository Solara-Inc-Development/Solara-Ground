# SECURITY.md — Solara-Ground Security Architecture & Policy

`Solara-Ground` is engineered to protect player credentials, isolate untrusted server packets and resource files, and uphold official Minecraft account security.

---

## 1. Core Security Architecture

### 1.1 Credential Hygiene & Online-Mode Integrity
- `SessionConfig` redacts `--access-token` in `Debug` formatting and never writes session tokens to stdout, log files, or error traces.
- Default/production builds strictly require official online-mode authentication (`RSA` public-key exchange -> HTTPS `sessionserver.mojang.com/session/minecraft/join` via `rustls-tls` -> `AES-128-CFB8` stream encryption) and never expose offline/ownership-bypass flags.

### 1.2 Zero-Panic Untrusted Server Packet & Asset Parsing
- Because any remote multiplayer server must be treated as untrusted, `ground-protocol` and `ground-world` validate `VarInt` lengths, zlib decompression sizes, item data component counts (`damage`, `custom_name`, `enchantments`, `repair_cost`, `stored_enchantments`), entity metadata serializer bounds, palette indices, chunk section counts, and `16x16` PNG dimensions using typed `Result` errors without panicking on malformed bytes.
- Audio, particle, UI tooltip, and chunk-meshing workers enforce bounded channel/particle/vertex/inline-buffer caps so malicious server packet bursts cannot exhaust client memory.

### 1.3 Clean-Room Asset Isolation & Skin URL Allowlist
- `LocalMojangAssets` reads textures and `.ogg` audio strictly read-only from the user-designated local official `--assets-dir` path without executing external code from asset packs.
- Remote player skin and cape URLs decoded from `PLAYER_INFO_UPDATE` base64 `textures` properties undergo strict URL validation (`validate_mojang_texture_url`), allowing only `/texture/` paths on `textures.minecraft.net` (upgrading `http://textures.minecraft.net/...` to `https`), rejecting userinfo, custom ports, private IPs, and third-party hosts, and capping decoded PNG sizes (`<= 512 KiB`).

---

## 2. Reporting a Vulnerability

Please report security vulnerabilities privately via GitHub Security Advisories on `https://github.com/Solara-Inc-Development/Solara-Ground` rather than posting live exploit details in public issues.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
