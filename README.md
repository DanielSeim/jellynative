# JellyNative

[Deutsch](README.de.md) | English

<img src="assets/jellynative-mark.png" width="104" alt="JellyNative jellyfish logo">

JellyNative is an independent, unofficial Jellyfin client for LG webOS. It builds on Native Jelly’s
Rust application, GPU-rendered interface and native hardware video pipeline. The [roadmap](ROADMAP.md)
tracks the Jellyfin-style navigation, music library, lossless playback and English and German localization.

The central development goal is a seamless transition from the official Jellyfin TV client to
JellyNative. Its familiar look and feel, screen layouts, menu structure and navigation flows are
the design reference, so existing Jellyfin users can find their way around from the first launch.
JellyNative follows the official client's interface conventions rather than those of other custom clients.

## Install JellyNative

Download the IPK and its SHA-256 checksum from the [latest public release](https://github.com/DanielSeim/jellynative/releases/latest).
Follow the [installation guide](docs/jellynative-install.md), including verified B4 results and
compatibility limits. The release has its own app and service identity; original FLAC uses native
PCM without a lossy audio substitute.

## Screenshots

These screenshots were captured on a physical LG OLED B4 running JellyNative 1.0 release candidates, with an isolated Jellyfin library of generated test media.

### Home

![Home with movie and music libraries and recently added albums](docs/jellynative-screenshots/home.jpg)

### Music library and navigation

![Music library with a horizontally scrolling single-row tab bar and Genres in focus](docs/jellynative-screenshots/music-library.jpg)

### Fullscreen music player

![Fullscreen music player with cover artwork, playback controls and the track queue](docs/jellynative-screenshots/music-player.jpg)

### Video player

![Native video player showing a test film, seek bar and playback controls](docs/jellynative-screenshots/video-zoom.jpg)

### Jellyfin sign-in

JellyNative 1.1.0's server entry and sign-in on the physical B4, with a disposable local Jellyfin fixture and German localization.

![Manual server entry with the standard-port hint](docs/jellynative-screenshots/login-server.jpg)

![Centered Jellyfin-style sign-in for the isolated fixture](docs/jellynative-screenshots/login-fixture.jpg)

## Development candidates

Open the [CI workflow for `main`](https://github.com/DanielSeim/jellynative/actions/workflows/ci.yml?query=branch%3Amain)
and select a successful run with a green **ARMv7 candidate, package and corresponding source** job.
Download the `jellynative-candidate-<commit>` artifact. It contains the `.ipk`, corresponding source
archive, source manifest and `SHA256SUMS`. From the extracted directory, check the hashes before
using the package.

```sh
sha256sum -c SHA256SUMS
```

The candidate uses its own app ID, `io.github.danielseim.jellynative`. The project has observed
startup on an LG OLED B4 alongside Native Jelly and Jellyfin through an existing root connection.
The [installation guide](docs/jellynative-install.md#observed-b4-results) records actual B4
startup, native video and original FLAC playback. Standard Developer Mode installation without root
and rollback remain unverified.
See the [installation and verification guide](docs/jellynative-install.md) for the candidate workflow.
The [implementation plan](docs/jellynative-implementation.md) tracks acceptance work for version 1.0.

## Development and credits

- [Build environment and tools](docs/building.md)
- [JellyNative roadmap](ROADMAP.md)
- [JellyNative development and review](https://github.com/DanielSeim/jellynative/pulls)
- [Credits](docs/credits.md), [GPL-3.0-or-later license](LICENSE) and [third-party notices](THIRD-PARTY-NOTICES.md)

JellyNative builds on [Native Jelly](https://github.com/sostk/native-jelly) by sostk and
[PlxNative](https://github.com/GLinnik21/plx-native) by Gleb Linnik. Their repositories carry their
own release downloads, compatibility reports and support information.
