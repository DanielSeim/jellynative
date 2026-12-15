# Foundation audit

Baseline: upstream commit `ffe15d59306b717be3a093b0721fe00d2dab1344`. The architecture and ordered tasks record the original audit. The current evidence appears in [Foundation candidate](#foundation-candidate), [Observed B4 startup](#observed-b4-startup) and the [roadmap](../ROADMAP.md).

## Architecture and reuse

- `rust-modules/base`, `machine`, `platform`, `gfx`, `net`: preserve native infrastructure and module boundaries.
- `rust-modules/src/player` and `app/playback.rs`: preserve video pipeline and session reporting; evaluate a separate audio-only path before implementing music.
- `app/chrome.rs`, `ui/theme.rs`, `ui/widgets.rs`, `screens`: primary UI adaptation seams. Chrome currently groups library destinations by movie/show/other; music requires catalog and route changes, not just another label.
- Existing host tests, simulator CI and synthetic device tests are valuable; do not replace them with screenshots alone.

## Ordered foundation tasks

1. Inventory identity references across package manifests, Makefile, service registration, generated Rust identity tables, DB8 object IDs, secure storage, runtime paths, ports, companion packages and scripts. Use a unique namespace such as `io.github.danielseim.jellynative` and distinct short DB8 IDs (maximum 15 bytes). Do not migrate upstream state.
2. Audit network endpoints, update links, optional root companion and telemetry. Disable external publishing, upstream update downloads and telemetry until reviewed. Do not copy upstream credentials.
3. Adapt packaging and tests together, including localized appinfo files and version handling. Verify that installing the fork cannot overwrite Native Jelly or the official Jellyfin app.
4. Use the existing ARM64 build pipeline and host tests. Upstream documentation requires macOS or ARM64 Linux for its NDK; GitHub workflow uses ubuntu-24.04-arm. The reusable build currently requires production/development telemetry and a Sentry secret, so it needs adaptation rather than invoking it blindly.
5. Produce a non-publishing candidate artifact with hashes, package checks and corresponding source. Run the existing simulator and host checks. Verify on real hardware before any release.
6. Only then change the UI. Prefer native components and semantic theme tokens. Do not alter the decoder for a layout change.

## Privacy and release boundary

The repository README points to JellyNative’s CI candidates. The original Native Jelly README and downloads are maintained upstream. The inherited privacy documentation needs a fork-specific review. No release, nightly publication, Homebrew submission or telemetry setup is authorized by this audit. Preserve upstream license and credits; review fork-specific privacy and third-party notices before distribution. Never commit device addresses, tokens, private logs or local configuration.

## Hardware acceptance (pending)

LG OLED B4: install/launch, sign in, browse, remote focus, Back, search, direct video playback, seek, resume, subtitles, track selection, HDR/Dolby Vision when test media supports them. Compare startup and navigation with existing Native Jelly. Test coexistence and independent data. Record failures and skips explicitly.

Music is a later milestone: verify decoded PCM fidelity, metadata/cover handling, queue, background playback, fullscreen and no lossy fallback. Existing native video support is not proof of lossless music.

## Foundation candidate

- Stable app ID `io.github.danielseim.jellynative`. Debug and nightly append their channel name. The package builder generates each matching LS2 service ID by appending `.storage`; that service owns its private DB8 kind and key operations.
- DB8 objects are `jlynat.stable`, `jlynat.debug`, and `jlynat.night`. No upstream DB8 ID is configured for migration. Account fallback paths, the event log, and remote input use the fork install's paths. The three capture ports are 8930–8932.
- The application has no configured Sentry or analytics destinations. The inherited HBR download from upstream is disabled. Local diagnostic and optional development tooling remain in the source tree. The [publishing workflows](jellynative-implementation.md#github-actions-and-publishing) require repository opt-ins. The [privacy policy](../PRIVACY.md) and the app’s Privacy & data screen describe stored data and the local deletion control. A hosted simulator trace observed only loopback connections while using synthetic media. The TV network audit remains pending.
- The candidate CI job targets ARMv7 using `ubuntu-24.04-arm`. It uses `FLAVOR=stable RELEASE=1`, verifies ELF and package structure, checks the firmware symbol inventory, and uploads an IPK with checksums and corresponding source. A CI artifact is a build candidate. Hardware acceptance remains a separate gate.

## Observed B4 startup

On 14 December 2026 the verified 0.13.0 ARMv7 IPK was installed through the existing root connection on an LG OLED B4 with webOS 10.2.2 and firmware 33.23.10. The Dev Manager listed JellyNative, Native Jelly and Jellyfin separately. The device owner confirmed that JellyNative opened on the TV. Developer Mode installation without root, authentication, account isolation and playback remain unverified. The [foundation pull request](https://github.com/DanielSeim/jellynative/pull/2) records the IPK checksum.
