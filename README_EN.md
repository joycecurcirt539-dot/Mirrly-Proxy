<div align="center">

<img src="docs/assets/logo.png" alt="Mirrly Proxy Logo" width="180" />

# Mirrly Proxy for Windows

**Desktop Telegram proxy client and WARP MASQUE gateway powered by `mirrlyengine` (Rust) with MTProto, SOCKS5, Cloudflare Worker WSS, Flowseal Anycast CDN, and Cloudflare WARP MASQUE tunnel**

<br/>

**[ Русский ](README.md)** &nbsp;|&nbsp; **[ English ](README_EN.md)**

<br/>

[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-1E293B?logo=windows&logoColor=00ADEF)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases)
[![Rust](https://img.shields.io/badge/Rust-mirrlyengine-1E293B?logo=rust&logoColor=DEA584)](Cargo.toml)
[![Tauri](https://img.shields.io/badge/Tauri_v2-WebView2-1E293B?logo=tauri&logoColor=24C8DB)](crates/mirrly-desktop/tauri.conf.json)
[![Cloudflare](https://img.shields.io/badge/Cloudflare-Workers_%26_WARP-1E293B?logo=cloudflare&logoColor=F38020)](assets/worker.js)
<br/>
[![Release](https://img.shields.io/badge/Release-v2.1.4-1E293B?logo=github&logoColor=00E676)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/joycecurcirt539-dot/Mirrly-Proxy/total?color=1E293B&logo=github&logoColor=0088CC)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases)
[![Stars](https://img.shields.io/github/stars/joycecurcirt539-dot/Mirrly-Proxy?color=1E293B&logo=github&logoColor=F5A623)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/stargazers)
[![Language](https://img.shields.io/badge/UI-RU_%7C_EN_%7C_FA_RTL-1E293B)](#3-user-interface)
[![Telegram](https://img.shields.io/badge/Telegram-@WhyOKyHb-1E293B?logo=telegram&logoColor=26A5E4)](https://t.me/WhyOKyHb)
[![License](https://img.shields.io/badge/License-MIT-1E293B)](LICENSE)

<br/>

<img src="docs/assets/release_v2_1_4_collage.png" alt="Mirrly Proxy Desktop Preview" width="920" />

</div>

---

## 1. Overview

**Mirrly Proxy** is a native Windows (x64) desktop gateway combining local Telegram proxying (`MTProto` on `127.0.0.1:10443` and `SOCKS5` on `127.0.0.1:10888`) with an optional system-wide Cloudflare WARP MASQUE (`HTTP/3` / `HTTP/2`) VPN tunnel inside a compact WebView2 MirrlyUI interface.

When proxying Telegram Desktop, Kotatogram, AyuGram, or Unigram, Mirrly Proxy routes only Telegram connections over Cloudflare Worker WebSockets (`WSS`) or Flowseal Anycast (`CDN`) without creating a system VPN interface. When full-device routing is needed, the `VPN` mode drives an isolated Windows service (`mirrly-vpn-service.exe`) with Wintun `0.14.1`.

---

## 2. Features

* **Local Telegram Proxy Modes**
  * `MTProto` (`127.0.0.1:10443`): Fake-TLS (`ee` secrets with custom SNI domain) and `dd` transport obfuscation across `DC1–DC5`.
  * `SOCKS5` (`127.0.0.1:10888`): RFC-compliant TCP relay with optional DPAPI-protected credentials and IPv4/IPv6 loopback binding.
* **Dual Uplink Routing**
  * `Flowseal Anycast CDN`: Automatic Edge IP probing and warm pool rotation.
  * `Cloudflare Worker WSS`: Built-in Cloudflare OAuth and API token onboarding with one-click deployment of [`assets/worker.js`](assets/worker.js).
* **WARP MASQUE VPN (`HTTP/3` & `HTTP/2`)**
  * Custom MASQUE stack (`crates/usque-*`, BoringSSL, quiche) running via Wintun with WARP+ license binding and DPAPI secret storage.
* **Network Diagnostics & SQI Monitoring**
  * Real-time **SQI (`%`)** liquid quality indicator on the home telemetry card and dual hero orbs on the Diagnostics screen (`Chats & Media`, `Edge Pool`) reporting RTT, jitter, packet delivery rate, and Telegram service readiness.
  * Automatic Unigram Microsoft Store AppContainer Loopback inspection and one-click exemption (`crates/mirrly-uwp`).
* **Automation, Tray, Localization & Updater**
  * Custom borderless MirrlyUI system tray popup (`LMB` quick status/route widget + `RMB` dark context menu) with monitor work-area positioning and zero-idle WebView2 lifecycle.
  * DPI Auto-Pilot presets, countdown sleep timer with quick extensions, weekly schedule rules, RU/EN/FA (`RTL`) UI, release updater with `SHA-256` verification, and Cyber Snake (`20x30`).

---

## 3. User Interface

| Home & Live Telemetry | Uplink Switcher | Network Diagnostics | Cyber Snake |
| :---: | :---: | :---: | :---: |
| <img src="docs/assets/screen-home.png" alt="Home Screen" width="210" /> | <img src="docs/assets/screen-uplink.png" alt="Uplink Switcher" width="210" /> | <img src="docs/assets/screen-diagnostics.png" alt="Diagnostics" width="210" /> | <img src="docs/assets/screen-snake.png" alt="Cyber Snake" width="210" /> |

---

## 4. Installation: Installer vs Portable

Both packages are published in [GitHub Releases](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases):

| Edition | Artifact | Behavior & Storage |
| :--- | :--- | :--- |
| **Windows Installer** | `MirrlyProxy-Setup.exe` | Native Direct2D installer embedding `mirrly-proxy.exe`, `mirrly-vpn-service.exe`, `wintun.dll`, and manifest-validated `mirrly-proxy-uninstall.exe`. Data is stored in `%APPDATA%\MirrlyProxy`. |
| **Portable Archive** | `MirrlyProxy-v2.1.4-Portable.zip` | Extract anywhere and run `mirrly-proxy.exe`. While `portable.flag` sits next to the executable, config, DPAPI secrets, caches, and logs stay inside `.\data`. Remove `portable.flag` to use `%APPDATA%\MirrlyProxy`. |

Verify the `SHA-256` checksum of downloaded artifacts against the release notes (`Get-FileHash -Algorithm SHA256 MirrlyProxy-Setup.exe`).

---

## 5. Building from Source

**Prerequisites:**
* Windows 10/11 (x64) with Visual Studio Build Tools 2022 (`MSVC v143` + Windows SDK), `CMake`, and `NASM` (required by `boring-sys`).
* Rust toolchain (`1.97.1+`, `edition 2024`) and Node.js `20+`.
* Sibling `mirrlyengine` checkout at `../mirrlyengine` (referenced in [`Cargo.toml`](Cargo.toml)).

```powershell
npm --prefix ui ci
.\build_windows.ps1 test -p mirrly-desktop -p mirrly-snake -p mirrly-masque -p mirrly-uwp
.\build_release.ps1
```

`.\build_release.ps1` outputs `dist\MirrlyProxy-Setup.exe` and `dist\MirrlyProxy-v2.1.4-Portable.zip` alongside their `SHA-256` digests.

---

## 6. Security & License

* Sensitive credentials (SOCKS5 password, WARP identity secrets, Cloudflare tokens) are encrypted locally with Windows DPAPI.
* Zero telemetry or third-party analytics endpoints.
* Official builds are distributed strictly via `github.com/joycecurcirt539-dot/Mirrly-Proxy` and [@WhyOKyHb](https://t.me/WhyOKyHb).
* Licensed under [MIT](LICENSE). Third-party attributions are listed in [NOTICE.md](NOTICE.md).
