# JellyNative

<img src="assets/jellynative-mark.png" width="104" alt="JellyNative jellyfish logo">

JellyNative is an independent, unofficial Jellyfin client for LG webOS. It builds on Native Jelly’s
Rust application, GPU-rendered interface and native hardware video pipeline. The [roadmap](ROADMAP.md)
tracks the Jellyfin-style navigation, music library, lossless playback and English and German localization.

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
The [foundation audit](docs/jellynative-foundation.md#observed-b4-startup) records the firmware and
the remaining checks, including standard Developer Mode installation without root and playback.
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
