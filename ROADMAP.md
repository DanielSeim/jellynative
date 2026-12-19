# JellyNative roadmap

An unofficial native LG webOS client based on Native Jelly and PlxNative, with the familiar Jellyfin TV navigation and a lossless music path. The following gates are sequential; do not mark a gate complete without evidence.

| Milestone | Scope | Exit criteria |
|---|---|---|
| 0.1 | Independent foundation | Unique app, service, DB8 and runtime identities; no upstream telemetry or automatic publishing; clean ARM build; IPK verified and installed on B4 |
| 0.2 | Classic navigation and design | Dark theme, blue focus, horizontal library tabs, sidebar, remote and pointer; no header overlap |
| 0.3 | Home | Per-user libraries, continue watching, recently added, stable focus and paging |
| 0.4 | Video libraries | Movies, shows, seasons, episodes, sorting, filters, search and details |
| 0.5 | Native video HUD | Resume, seek, track selection, subtitles, HDR and Dolby Vision; existing native playback preserved |
| 0.6 | Music catalog | Albums, artists, album artists, tracks, playlists, genres, artwork and pagination |
| 0.7 | Music playback | Audio-only queue, verified lossless FLAC/PCM, shuffle, repeat, fullscreen on session start, background playback and Back navigation |
| 0.8 | Settings and localization | German and English, account settings, accessible focus and recovery |
| 0.9 | Beta | Performance, privacy, compatibility and source distribution audit |
| 1.0 | Stable release | Device acceptance evidence, reproducible source/build instructions and rollback |

## Execution rules

- Keep upstream credits and GPL-3.0-or-later notices; supply corresponding source for redistributed binaries, including bundled components as required.
- Use small pull requests and test existing playback before changing it. Keep main working.
- No server patches, Chromium dependency, mandatory root, or private credentials in the repository.
- No silent lossy conversion of music. Report actual playback mode.
- Match the official Jellyfin Web TV layout, styling and remote flows with native components. Use the JellyNative mark and app identity.
- Benchmark on real hardware. Targets (not measured claims): 60 FPS where feasible, input response below 50 ms, cold start below 5 s.
- Preserve the existing patched web client as a separate fallback during development.

## Status

The [foundation](https://github.com/DanielSeim/jellynative/pull/2) and the [publishing controls](https://github.com/DanielSeim/jellynative/pull/3) passed hosted CI and landed on `main`. The verified ARM candidate installed alongside Native Jelly and Jellyfin on an LG OLED B4 and opened on that device through the existing root connection. Installation via Developer Mode without root remains an acceptance test.

Phase 0.2 is in progress. Signed-in Jellyfin Home and Favorites use the TV-style header with two central tabs, the JellyNative mark, search, profile and local time. Wide tab layouts reserve space for the expanded profile chip. Music library tabs share the TV focus palette and show the signed-in profile and local time. Their search button opens a TV-style view with cover rows for playlists, artists, albums and songs from the active library. Search uses the library's cover metadata to size each row. The navigation sidebar shares the tab strip’s destinations and restores focus to its menu button when dismissed. The remaining acceptance work covers the full set of television remote and pointer interactions.

Phase 0.3 is in progress. The Favorites tab reads the current Jellyfin account's favorite videos, collections, artists, albums, songs and audio playlists as separate shelves. Groups beyond the 20-item preview offer a paginated All view. A failed favorite group leaves the other account-bound shelves available. Favorites use the reference TV poster spacing, captions and Dark artwork fallbacks. Home opens directly on the My Media shortcuts below the header for the viewer's video and music libraries and Playlists. Library cards use the official TV fallback colors and media symbols when a picture is unavailable. It shows Continue Watching and Next Up as separate landscape rows with permanent captions. It keeps the last successful shelves for Jellyfin libraries that fail to answer a refresh and retries those partial results with backoff. When the server or credentials change, Home clears the retired session’s shelves and discards any outstanding responses from that session. Linked Recently Added headings page through the exact library and restore focus on Back. The Linux simulator exercised that route with 75 titles across two pages. On-device Home checks are pending.

Phase 0.4 is in progress. A failed view lookup keeps the library query retryable. When a combined search result is capped, the client can query the underfilled media groups separately. A hosted test against the official Jellyfin 10.11.11 container covered movie sorting and filters, series and episodes, artwork, search, watch reports and playback decisions. Remote navigation and physical video output are still pending. [Official server contract](https://github.com/DanielSeim/jellynative/actions/runs/49546049183)

Phase 0.5 has a hosted video baseline for live demuxing, subtitle decoding, late audio and audio conversion with the bundled FFmpeg libraries. The B4 owner confirmed that a film started in the 1.0.0 candidate. The playback mode and video output mode remain unrecorded. Resume, seeking, track changes, subtitles, HDR and Dolby Vision still need controlled device checks. [Bundled video tests](https://github.com/DanielSeim/jellynative/actions/runs/49548106637) [Linux pointer and pause-restoration gate](https://github.com/DanielSeim/jellynative/pull/29)

Phase 0.6 is in progress. The native Music tab discovers the signed-in user's music libraries. A music library opens directly on Albums. Horizontal tabs switch between albums, suggestions, album artists, artists, audio playlists, songs and genres, keeping the library in one Back-stack entry. Albums, album artists, artists, playlists and genres use native cover grids with permanent captions. Remote and pointer activation open the same album. Pagination remains available below the grid. The Albums toolbar offers server-side ordering, library-scoped filters for favorites, genres, parental ratings, tags and years, and A–Z selection. Artists and Album Artists each have independent filters, result counts and A–Z navigation. Artist view selection remains open. Suggestions shows recently added music, recently played tracks and frequently played tracks for the signed-in user and library. A history card starts a Jellyfin Instant Mix. Successful audio stop reports refresh both playback history shelves and preserve focus on the same song if it is still listed. Random ordering and remaining toolbar actions are open. Song details show album, artist, duration and disc and track numbers when supplied. The stock server fixture covers a 63-track album across the 60-item page boundary and verifies playlist order, artist and genre filtering and artwork. [Stock music fixture](https://github.com/DanielSeim/jellynative/actions/runs/49547975437)

Phase 0.7 is in progress. Original mono and stereo FLAC, ALAC, integer PCM, MP3, AAC, Vorbis and Opus can open the fullscreen music player. The audio session stays active when the viewer goes Back. Audio playback reports start, progress and stop to the signed-in Jellyfin server without blocking PCM output. The client preserves lossless integer samples and stops if the native output negotiates a different sample format, rate or channel count. Queues follow the selected song’s album, playlist or library order, with manual navigation, appended songs, shuffle and repeat. Starting from a favorite song uses the stock Jellyfin Instant Mix. The fullscreen player shows the ordered queue with a direct route to each track. The [Linux simulator CI](https://github.com/DanielSeim/jellynative/actions/workflows/simulators.yml) exercises the remote controls, paged queue and return to the fullscreen player with synthetic FLAC. The B4 remote and physical audio output still require device acceptance.

Phase 0.8 is in progress. German and English use the same complete catalog and native UI. The language can follow the television or be saved for the next launch. The hosted simulator captured the German fullscreen music player. The device pass through sign-in, errors and settings is pending.

Phase 0.9 has a successful stable-flavour ARM package and offline rebuild from the corresponding source archive for commit `03c9a1b5`. The rehearsal confirmed that the archive rebuilds in isolation offline. A hosted simulator browse and playback trace recorded 30 connections, all to loopback fixtures. TV performance, firmware behavior and the device traffic audit remain pending. [Simulator trace](https://github.com/DanielSeim/jellynative/actions/runs/49546041112) [Source rebuild rehearsal](https://github.com/DanielSeim/jellynative/actions/runs/49552032368)

Phase 1.0 requires acceptance of the same stable candidate on hardware before publication. The [1.0.0 candidate branch](https://github.com/DanielSeim/jellynative/tree/candidate/v1.0.0) is built and packaged separately from release publication. The [exact candidate's hosted build](https://github.com/DanielSeim/jellynative/actions/runs/49558607547) passed ARM and package checks, isolated source reconstruction and a publication rehearsal using the downloaded bundle. The [candidate install guide](docs/jellynative-install.md#observed-b4-results) records the successful B4 installation over root, app launch and film start and links to the verified synthetic media for the remaining playback checks. Developer Mode installation without root, rollback and the remaining verified device checks are still required.

The [branded 1.0.0 candidate](https://github.com/DanielSeim/jellynative/actions/runs/49648011400) includes the JellyNative jellyfish in the launcher and on startup. It passed the ARM package, matching source and promotion rehearsal checks. Its [device acceptance](docs/jellynative-install.md#candidate-with-the-jellynative-logo) remains open.

See the [foundation audit](docs/jellynative-foundation.md) for verification status and the [implementation plan](docs/jellynative-implementation.md) for the work packages and acceptance tests.
