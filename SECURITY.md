# SECURITY.md — Solara-Ground Security Architecture & Policy

`Solara-Ground` is engineered to protect player credentials, isolate untrusted server packets and resource files, and uphold official Minecraft account security.

---

## 1. Core Security Architecture

### 1.1 Credential Hygiene & Online-Mode Integrity
- `SessionConfig` redacts `--access-token` in `Debug` formatting and never writes session tokens to stdout, log files, or error traces.
- Default/production builds strictly require official online-mode authentication (`RSA` public-key exchange -> HTTPS `sessionserver.mojang.com/session/minecraft/join` via `rustls-tls` -> `AES-128-CFB8` stream encryption) and never expose offline/ownership-bypass flags.

### 1.2 Zero-Panic Untrusted Server Packet & Asset Parsing
- Because any remote multiplayer server must be treated as untrusted, `ground-protocol` and `ground-world` validate `VarInt` lengths, zlib decompression sizes, palette indices, chunk section counts, and `16x16` PNG dimensions using typed `Result` errors without panicking on malformed bytes.
- Audio and chunk-meshing workers enforce bounded channel/particle/vertex caps so malicious server packet bursts cannot exhaust client memory.

### 1.3 Clean-Room Asset Isolation
- `LocalMojangAssets` reads textures strictly read-only from the user-designated local official `--assets-dir` path without executing external code from asset packs.

---

## 2. Reporting a Vulnerability

Please report security vulnerabilities privately via GitHub Security Advisories on `https://github.com/Solara-Inc-Development/Solara-Ground` rather than posting live exploit details in public issues.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
