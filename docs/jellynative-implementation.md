# JellyNative implementation plan

The [roadmap](../ROADMAP.md) defines the order of the release gates. Each work package should have a focused branch, a pull request, and evidence linked to the commit that was tested.

| Phase | Work packages | Acceptance evidence |
|---|---|---|
| 0.1 | Generate the app and service identities, isolate DB8 and runtime files, review outbound endpoints, prepare fork-specific privacy and install documentation, and build a candidate with corresponding source. | Host checks, ELF and package checks, candidate checksum, installation and account isolation on the B4 alongside Native Jelly and the Jellyfin web app. |
| 0.2 | Design dark chrome, focused library tabs, a sidebar and pointer behavior using the shared theme and focus engine. Define Back and focus restoration before wiring destinations. | Layout captures at 1080p and with long labels, deterministic remote and pointer tests, and an on-device check for focus and overlap. |
| 0.3 | Adapt the Jellyfin views, resume and latest item queries to the Home store. Bind pagination and in-flight work to the selected server and user. | Synthetic server tests for empty libraries, user switches and paging. Capture and exercise Home with multiple library types on the B4. |
| 0.4 | Complete library routes, movie and show detail navigation, seasons, episodes, filters, sorting and search. Preserve selection when returning from detail or playback. | REST contract tests with pagination, stable focus at list boundaries, and end-to-end trials with an unmodified Jellyfin server. |
| 0.5 | Adapt the native HUD and remote shortcuts. Keep the existing playback setup, decoding and session-reporting interfaces. | A known video baseline and device tests for resume, seek, track selection, subtitles, HDR and Dolby Vision where fixtures and output support them. |
| 0.6 | Add music views and typed Jellyfin queries for albums, artists, album artists, tracks, playlists and genres. Share artwork, pagination and loading behavior with the rest of the catalog. | API fixture tests for page boundaries, empty and missing metadata, album artist grouping and mixed search results. |
| 0.7 | Establish an audio-only output path first. Then add queue operations, shuffle, repeat, fullscreen on session start and background playback with Back navigation. | PCM reference comparison for FLAC, explicit playback mode in the UI, source-format coverage, and hardware checks for remote controls, interruption and queue transitions. |
| 0.8 | Complete the German locale and English coverage. Review account, playback and accessibility settings and their recovery flows. | Locale key and interpolation checks, screenshots of both languages and a remote-only pass through sign-in, errors and settings. |
| 0.9 | Run performance, privacy, compatibility and source distribution audits on the beta commit. | Device measurements with media and firmware recorded, an observed outbound-traffic audit, artifact inventory and an isolated rebuild of the source archive. |
| 1.0 | Prepare a stable release and rollback instructions after device acceptance, then submit the Homebrew catalog listing. | Commit, IPK and source hashes, linked gate results, tested installation and rollback, a published list of hardware limitations, and an independently identifiable Dev Manager details page. |

## Official Jellyfin TV reference

The [official webOS client](https://github.com/jellyfin/jellyfin-webos#jellyfin-for-webos)
loads the web interface supplied by the server. Use the default TV layout and dark theme of
[Jellyfin Web 10.11.11](https://github.com/jellyfin/jellyfin-web/tree/v10.11.11) as the
comparison baseline for the JellyNative 1.0 pass. Compare both clients with the same server
fixture, locale, viewport and focused item. The launcher, splash and app identity use JellyNative's
own mark.

| Surface | Compare |
|---|---|
| Sign-in and Home | Layout, typography, section order, card size, focus and scroll position |
| Navigation and libraries | Header, sidebar, tab order, grids, filters, search and focus restoration |
| Item details and playback | Artwork, actions, metadata, video controls and audio track and subtitle menus |
| Music and settings | Music navigation, full-screen player, queue, language and account flows |

The first palette change matches the official [dark theme's flat background](https://github.com/jellyfin/jellyfin-web/blob/v10.11.11/src/themes/dark/theme.scss)
in the shared native page surface and GPU clear. Compare renderer output at 1920 × 1080
and check focus separately for remote navigation and pointer interaction. Finish TV input,
text and video composition verification on hardware.

## Sidebar and focus restoration

The sidebar uses the same destination identities, order, and availability as the full tab strip
on the Library and Search pages. It also exposes those destinations from the two-tab Home header. The shared focus engine registers the opener and the sidebar's rows. When the
sidebar opens, focus goes to the current destination if it is available, or to Home. Back or
a pointer click outside returns to the opener. Choosing a row closes the sidebar and uses
the existing tab router so library state and selected-tab styling stay in sync.

Check opening, moving, dismissing and choosing with both remote input and the pointer. The
1080p captures cover the expanded profile chip, the widest translated labels, and the
scrolling tab track. A separate device pass covers television input and the rendered panel.

## Jellyfin Home header

Signed-in Jellyfin Home and Favorites share an opaque Dark header with the JellyNative mark,
two centered tabs, and a local clock. The menu, Search and profile sit to the right. Library,
playlist, music and Live TV destinations stay accessible from the menu when the server offers
them. The profile menu opens below its button. Down from the active Favorites tab chooses
the first horizontally overlapping card slot, as in the TV reference. Groups that exceed the
preview retain a separate All action. [Reference remote trace](https://github.com/DanielSeim/jellynative/actions/runs/49687774872)
The same header control opens the native group picker after the signed-in viewer policy grants SyncPlay access. For other viewers it opens the native destination picker. The official NativeShell reference and native group proof are recorded below.

## Global television search and account preferences

The signed-in global search uses a captured Jellyfin viewer and query, the measured television
field and suggestion links, and horizontally navigable media groups. Movies, shows, episodes,
people, playlists, artists, albums, songs, videos and collections are the supported groups.
The actual stock server proof [50618632130](https://github.com/DanielSeim/jellynative/actions/runs/50618632130)
verified suggestions, mixed media results, detail focus restoration and advancing native
fullscreen audio. The exact merged ARM and Linux replay gates are
[50621324557](https://github.com/DanielSeim/jellynative/actions/runs/50621324557) and
[50621324611](https://github.com/DanielSeim/jellynative/actions/runs/50621324611).

The native account page follows the stock television Settings, Profile and Quick Connect
layout. Account authorization and password changes retain the captured account; private text
is refused by the controlled recorder and excluded from input diagnostics.
The isolated stock-server proof [50619008258](https://github.com/DanielSeim/jellynative/actions/runs/50619008258)
verified a real Quick Connect request, a disposable password change and the returning account
focus. The exact merged ARM and Linux gates are
[50619987661](https://github.com/DanielSeim/jellynative/actions/runs/50619987661) and
[50619987668](https://github.com/DanielSeim/jellynative/actions/runs/50619987668).

Native Playback, Subtitles and Controls forms expose the supported account and device preferences.
Their full-screen native option lists share the existing durable choice and account transaction
controller. In the 1080p subtitle-mode reference [50620390265](https://github.com/DanielSeim/jellynative/actions/runs/50620390265),
the focused option occupies x814–1106 and y412–488. The corresponding native simulator pixels
in [50621390747](https://github.com/DanielSeim/jellynative/actions/runs/50621390747) occupy
x813–1106 and y412–488. The same proof changed and restored the stock server's default-audio-track
and subtitle-mode preferences. The later stock form reference [50752274249](https://github.com/DanielSeim/jellynative/actions/runs/50752274249) verified explicit Save and discard on leaving, instead of saving each choice immediately. The native form uses the shared native picker and stages the signed language and mode and the supported local caption size and position. Save confirms the signed account update and durably applies both local values together; failures remain retryable without discarding the draft. [Native proof 50754356998](https://github.com/DanielSeim/jellynative/actions/runs/50754356998) exercised all four choices, verified the unchanged signed account before Save, discarded the draft with Back, and restored all four persisted values following a complete simulator restart. The four stock Burn subtitles choices and the conditional PGS and Always burn during transcoding checkboxes were captured in [50754791353](https://github.com/DanielSeim/jellynative/actions/runs/50754791353). The native form stages these install preferences until Save, offers the burn selector for viewers with signed video-transcoding permission, and leaves PGS native rendering enabled by default to retain direct playback. [Native proof 50759087575](https://github.com/DanielSeim/jellynative/actions/runs/50759087575) verified durable policy choices, an advancing server video encode with a burned SRT under All, original direct playback under Auto even with the independent checkbox enabled, and actual width-limited video transcodes with burned and external subtitles when that checkbox was enabled or disabled, respectively. The earlier reference [50757023479](https://github.com/DanielSeim/jellynative/actions/runs/50757023479) exposed a server response offering a separate subtitle despite the checkbox. A bounded second negotiation now requests the required burn. The [stock subtitle appearance reference 50757425309](https://github.com/DanielSeim/jellynative/actions/runs/50757425309) verified six text sizes, two weights and ten colors, among the remaining appearance choices. The native form now exposes these three selectors with the stock labels and relative text sizes. In [native proof 50759535994](https://github.com/DanielSeim/jellynative/actions/runs/50759535994), the generated dark video advanced on its original direct path; the initial white subtitle screenshot had zero yellow pixels, and the saved larger, bold, yellow text rendered 44,795 yellow pixels in the 3840x2160 simulator capture after restart. The signed server reported the actual selected SRT stream; Back discarded the unsaved choices. Authored ASS/SSA and bitmap layout remain native, with the existing brightness control. The same stock reference also measured its exact 33-position vertical slider and full preview. [Native proof 50762395095](https://github.com/DanielSeim/jellynative/actions/runs/50762395095) verified remote and pointer positioning, the lower bound, a full-screen preview, explicit Save and the restored top-anchored native SRT after restart. On the 3840x2160 simulator image, the original-video yellow caption moved from y1890–1957 to y414–482 when saved line 4 replaced default line -3, with more than 12,000 measured yellow pixels in both playback frames. The same reference verified three styling modes and five shadow choices. Native Auto and Custom apply the chosen appearance through the native text renderer; Native restores its defaults for playback while retaining the edited choices. [Native proof 50766574919](https://github.com/DanielSeim/jellynative/actions/runs/50766574919) selected all five shadow styles and measured zero yellow pixels with Native, 12,054 with Custom and no shadow, and 12,780 with Custom and uniform shadow during original direct video playback. Raised, depressed and drop-shadow effects are native approximations of the stock CSS treatment. Seven stock font choices are available through Inter and six unmodified OFL-licensed native equivalents (Courier Prime, PT Serif, IBM Plex Mono, Kaushan Script, Comic Neue and Alegreya Sans SC). The selected text-origin renderer loads only its chosen family with the existing script fallback faces. [Native proof 50767459676](https://github.com/DanielSeim/jellynative/actions/runs/50767459676) measured seven distinct rendered yellow caption regions during advancing original direct video playback, from 8,209 small-caps pixels to 15,531 console pixels. The stock browser fonts and native equivalents have different glyph metrics. [Stock inline reference 50770299961](https://github.com/DanielSeim/jellynative/actions/runs/50770299961) measured the gradient panel at 1458px width and 149.44px default / 245.66px custom height. The native form now renders both samples with the actual selected ASS font and style through an isolated bounded worker. The full overlay appears while the line slider is focused and can be pinned with the Preview checkbox while moving focus or saving. [Native proof 50773855898](https://github.com/DanielSeim/jellynative/actions/runs/50773855898) measured 82,589 inline yellow pixels in the custom Console sample, y1133–1777 for the default bottom line, y1026–1671 for line +4, identical bounds while pinned on Save, and zero yellow pixels after unpinning (3840×2160 simulator). Native preview typography approximates the licensed browser reference; the stock Cast disclaimer is omitted because native playback has no Cast path. Other account-form interactions and physical television verification remain open.

The stock Display form uses the same scoped draft picker as Subtitles. Language, date/time locale, backdrops, Next Up age, rewatching and episode artwork remain staged until Save. The account-local fields are persisted in one roster write with rollback on storage failure; the install language write is separately durable and a failed Save keeps the draft retryable. [Stock reference 50775658232](https://github.com/DanielSeim/jellynative/actions/runs/50775658232) verified draft discard and the actual saved Next Up controls. [Native proof 50775043818](https://github.com/DanielSeim/jellynative/actions/runs/50775043818) rejected age 1001, discarded all six changed values with Back, then saved age 7 and all other selections and confirmed the restored German UI, locale and account-local values after restart. The previously observed individual preference proofs still describe the stored behavior; this form now requires Save to activate the edits. Additional stock Display options remain open.

## My Media library shortcuts

The [Jellyfin TV reference](https://github.com/jellyfin/jellyfin-web/blob/v10.11.11/src/components/homesections/sections/libraryTiles.ts)
places the viewer's libraries first. JellyNative projects the supported video and music views from
`/UserViews` into a row of landscape cards directly below the header. The remote moves between this row and the header with Up and Down. Library names stay visible even when the server
provides no artwork. The native renderer uses the official Dark palette and a media symbol while
artwork is loading or unavailable. Video cards open their exact server and section. Music cards
open that library's categories. A Playlists entry supplied by the server opens that server's
playlists directly. Back returns to the Home card that opened the page.

## Favorites on Home

The Favorites tab requests the viewer's movie, series, season, episode, video, music-video and
collection shelves from Jellyfin using its `IsFavorite` filter. It uses the official TV preview
limit of 20 visible entries per shelf and reads one extra entry to detect overflow. When
a group exceeds that preview, its heading includes a focusable All action. The action opens
the native grid and fetches 60 entries at a time with the same Jellyfin account and media type
filter. Back restores focus to the heading. The grid discards its rows if the server or sign-in
changes. A failed preview request leaves the successful shelves visible. Reopening Favorites
queries every group again. A response for an old sign-in is discarded. Jellyfin Web 10.11.11's TV view rendered 20 cards and no All action when the
synthetic movie group had 75 favorites. JellyNative's heading gives access to the full group.
Favorite video shelves use the reference TV poster dimensions and spacing, 16:9 stills,
compact centered captions and Dark fallback colors. Focus enlarges the card by 7% around
its image and footer. The caption follows the visible poster edge and the heading stays in
place. Drawing and pointer hit-testing use the same focused rectangle. [TV focus reference](https://github.com/DanielSeim/jellynative/actions/runs/49687774872) [Official TV comparison](https://github.com/DanielSeim/jellynative/actions/runs/49682310755)

Favorites shelf titles use regular 30 px text and the Dark theme's measured title color at
1920 × 1080. The linked All action uses the same title styling.
[Jellyfin TV reference](https://github.com/DanielSeim/jellynative/actions/runs/49697912999)

Music favorites show square artwork for artists, albums, songs and audio playlists. At 1080p,
artist and playlist shelves are 422 px apart. Album and song shelves reserve another 25 px for
the second caption. Artists open their albums across the viewer's libraries. Albums and
playlists open their native track lists.
Selecting a favorite song opens the fullscreen player with Jellyfin's Instant Mix in server order.
The player requests each original audio stream after the mix resolves. If the mix is unavailable,
the player shows a retryable queue error and waits for a successful request.
Favorite music lists reuse the same account binding and the paginated music reader.
The fullscreen player's Dark presentation puts artwork, song information and elapsed time in
the measured TV layout. Back and forward jumps default to ten and thirty seconds. Those controls, previous, play or pause, stop, next, favorite, lyrics, shuffle and repeat are grouped
on a horizontal row for remote or pointer input. The Home button returns to the start screen
with the current song playing. Open More and Media Info to read the original audio format and queue position.
The ordered queue sits beneath the player with covers, track names and durations. Down from the
transport goes to the current track on first entry. The queue remembers where the viewer was
browsing. Choosing a row plays that occurrence's original audio.
[Jellyfin TV player reference](https://github.com/DanielSeim/jellynative/actions/runs/49699939275)
[Jellyfin TV favorite queries and song action](https://github.com/jellyfin/jellyfin-web/blob/v10.11.11/src/controllers/favorites.js)

## Continue Watching and Next Up

Jellyfin Home puts resumed videos in Continue Watching and the next episodes in their own
Next Up shelf, after live TV and before Recently Added. It uses separate requests to
`/UserItems/Resume` and `/Shows/NextUp`. The latter excludes resumable episodes and respects
local removals from Home. Both rows use landscape thumbnails and always show a title. Episodes
show the series and episode name, and a resumed film shows its year when supplied. Images follow
the default Jellyfin TV thumbnail preference. Each titled item remains visible when the server
supplies no artwork. A successful empty reply removes the shelf. An unanswered request
keeps that server and user's last shelf while Home retries.

## Recently Added pagination

Home uses Jellyfin’s grouped [Recently Added query](https://github.com/jellyfin/jellyfin/blob/master/Jellyfin.Api/Controllers/UserLibraryController.cs)
for the preview shelves. Their linked headings open a native paginated grid for the same library
and user. The full view reads the [Items API](https://github.com/jellyfin/jellyfin/blob/master/Jellyfin.Api/Controllers/ItemsController.cs)
in newest-first order. Series libraries list newly added episodes in the full grid.

The grid keeps its existing selection and return-state mechanism. Page offsets advance by the
number of items returned by Jellyfin. If a library update shifts an already displayed item into
the next page, its existing card and focus identity are retained. The shortcut leaves the normal
library’s sorting and filters alone. Back restores the heading that opened the grid.

## Music catalog

Music uses the signed-in Jellyfin viewer's [libraries](https://github.com/jellyfin/jellyfin/blob/v10.11.11/Jellyfin.Api/Controllers/UserViewsController.cs)
and [item queries](https://github.com/jellyfin/jellyfin/blob/v10.11.11/Jellyfin.Api/Controllers/ItemsController.cs).
The sidebar's Music entry opens the library picker. Opening a library there or from Home's
My Media row loads its Albums tab directly, following the [Jellyfin TV reference](https://github.com/jellyfin/jellyfin-web/blob/v10.11.11/src/controllers/music/musicrecommended.js).
The horizontal tabs keep the current category outside the Back stack. The library header follows
the Jellyfin TV tab spacing and focus colors and shows the local clock and signed-in profile.
The profile opens the existing account menu. Up from the results returns to the tabs. Down
returns to the results, and Back returns to the library's caller. The music library header follows
the 1080p TV NativeShell reference with a 117px bar, a horizontally clipped tab row that follows
focus, and cyan active and focused tab labels. Its Search action opens the shared signed-account
global Search, including music playlists, artists, albums and songs alongside other server media.
The centered field, native keyboard, result navigation and active Player and SyncPlay controls
share that mounted Search screen. Playlist results retain saved track order, album and artist
results open their native music details, and a song opens the fullscreen player. Back restores
focus to the library Search button. Official NativeShell proof 50697123067 verified that the
music-library Search button opens the common global route and its active Player shortcut.
Native proof 50698119869 verified that route, actual mixed-media results, the retained 63-track
original audio queue through pointer and remote Player activation, Stop fallback and Back
return to the library Search button. The obsolete scoped search screen and duplicate query
worker were removed.
Suggestions loads the library's recently added music and two account-scoped playback history
shelves independently. The recently added shelf groups new tracks by album. The two played
shelves use Jellyfin's playback date and play count, and start an Instant Mix from the
selected song. A failed shelf can be retried while the other rows remain available.
The native audio player updates Jellyfin history through the standard playback session reports.
Reporting begins once the audio device consumes PCM and uses the same server and account
as the static audio stream. Reports identify the track, playback position and direct-play
mode. A separate worker keeps report requests off the audio and rendering threads.
After Jellyfin accepts the stop report, Suggestions refreshes the two history shelves.
An item's focus survives a change in ordering. If a refresh fails, the shelf keeps its
previous cards and offers a retry.
The Albums, Album Artists, Artists, Playlists and Genres tabs offer cover grids with always-visible titles. Album posters and poster cards show the artist, and the album list also shows duration when supplied. Both artist tabs have independent library-scoped filter settings, result counts, and alphabetical rails. The view-style action sheet offers List, Poster and Poster Card and retains the selection independently for Albums and both artist tabs. Albums also offers a seeded random permutation of filtered album pages. The Albums Play All and Shuffle actions fetch the complete original song queue across all pages, independent of the current album filters. A failed queue load shows a retryable error without opening a stream for the library identifier. Album details use account-scoped parent metadata and a native scrolling track list with original track order. Play starts the album queue, OK starts the selected track in that queue, and Right opens the song details. Instant Mix uses the album ID to obtain stock Jellyfin mix results. Album Shuffle loads every track before choosing the first in randomized playback order. Failed deferred playback requests retain a retryable intent. The Favorite action updates the signed-in viewer on Jellyfin, retains the existing marker on failure and permits retry. The album context menu opens the server-published album artist and offers append and play-next actions while a music queue is active. Both queue actions fetch all tracks before mutating the account-bound queue. Audio playlists share account-bound parent metadata and use the measured TV playlist layout with illustrated track rows. Play and row activation preserve playlist order and repeated occurrences. Shuffle and queue additions read the complete audio list. Artist details use the native TV album shelf and the corresponding library-scoped artist or album-artist song query for complete playback, shuffle and queue additions. Instant Mix uses the artist ID. The playlist context menu opens its editor only when Jellyfin reports CanEdit for the signed-in user. Private playlist deletion additionally requires current CanDelete permission for the captured viewer and explicit confirmation. The editor supports rename, move and confirmed removal of the selected occurrence. Song actions open an audio-only editable destination picker, including creation of a private audio playlist. Every operation retains its captured account and checks current edit permission before changing an existing playlist. Administrator-only media management actions are open. The existing per-user sign-in roster stores each library’s query and view preferences locally, including sorting, metadata filters, favorites and alphabetical selection. The settings survive app restart, are scoped to the current account and library, and are removed with the retained account.
The fullscreen music player reads the playing song's favorite state from the active account and applies explicit favorite changes to that song even if the queue advances during a request. Its shared television header opens Home, Search and the account menu and displays local time. The music seek path uses the existing private byte-range transport and bundled demuxer. It flushes decoder state, discards decoded preroll to the selected sample, and reopens the native output with the original integer PCM format. Seek failure is explicit; there is no server conversion. The player can save a completed queue as a new private audio playlist by submitting the complete playback order as captured when the command is selected. Jellyfin 10.11.11 filters identical media IDs when creating or replacing playlists; the server therefore cannot persist every occurrence of a repeated track through these endpoints. The native lyrics page reads the active song's synchronized or untimed lyrics from Jellyfin, follows the playing position, and seeks within the same original audio queue when a timed line is selected. The signed-in account is retained for every lyric read. [Official server fixture proof](https://github.com/DanielSeim/jellynative/actions/runs/50589384334).
The original LG webOS shell uses a larger television type scale than a browser with TV mode selected. The native fullscreen player and lyrics follow its measured layout, including the 121.5px queue rows and 101.25px lyrics rows. The stock shell advertises physical volume control, so the television remote remains the volume control. [Official webOS music reference](https://github.com/DanielSeim/jellynative/actions/runs/50591957519) [Native comparison](https://github.com/DanielSeim/jellynative/actions/runs/50592662400).
The queue action sheet offers Stop playback, Clear queue, Instant Mix, Media Info, View album artist and View lyrics. Clearing keeps the exact current occurrence and the original audio session and cancels pending additions. The menu uses the active account and verifies that the artist lookup still belongs to the currently playing song. The stock administrative media-management actions are open. [Stock Clear Queue behavior](https://github.com/DanielSeim/jellynative/actions/runs/50593640192).
The album grid shares focus and hit geometry across the remote and pointer. It requests artwork
for the visible rows only. The Load more button appends the next page without disturbing album order.
The album toolbar supports the six stable sort orders, both directions, and the A–Z rail.
The filter dialog gets genres, parental ratings, tags and years for the current library and
account from Jellyfin's item filters endpoint. Viewers can combine these values with Favorites
and clear individual selections in the dialog. A query change restarts paging and retires the
previous lookup. Back closes the dialog and restores focus to its toolbar button.
Artist, album artist and genre filters stay scoped to the selected library. Audio playlists can span the viewer's libraries and keep their original
[membership order](https://github.com/jellyfin/jellyfin/blob/v10.11.11/Jellyfin.Api/Controllers/PlaylistsController.cs).
The shared native focus engine handles both remote navigation and pointer selection.

Lists request up to 60 entries at a time. Load more continues from Jellyfin's raw offset so
filtered rows and repeated playlist entries do not shift page boundaries. Requests and
mounted music pages are tied to the active server and credential generation. Track detail
shows metadata and starts the original audio session with its current list as the play queue.

## GitHub Actions and publishing

The host, simulator and ARM candidate workflows can run without repository publishing variables or telemetry credentials. Candidate builds attach their IPK, source archive and checksums to the workflow run.

The inherited publishing workflows use separate repository opt-ins. Unset variables leave publication disabled.

| Repository variable | Effect when set to `true` |
|---|---|
| `JELLYNATIVE_PUBLISH_RELEASES` | Permit a manually dispatched stable release after release checks pass. Tag pushes only check tag and version agreement. |
| `JELLYNATIVE_PUBLISH_NIGHTLIES` | Permit scheduled nightly publishing and manual nightly publishing with dry run explicitly cleared. |
| `JELLYNATIVE_PUBLISH_PAGES` | Permit publishing the site once its fork content and URLs are ready. |
| `JELLYNATIVE_PUBLISH_CI_METRICS` | Permit updates to the public `ci-metrics` data branch. |

Keep the publishing variables unset during foundation verification. Follow the [hardware checklist](#foundation-hardware-checklist) and document acceptance in the pull request before enabling distribution.

## Native playback and music

The existing video engine feeds demuxed access units to Starfish and binds the video plane through ACB. Its compatibility audio paths can encode unsupported audio to AC-3. The music path must enforce its own lossless policy before a request reaches those video fallback paths. Verify sample format and channel layout at the selected audio output, and surface an error if no supported lossless route is available.

The audio-only path reads the original file from Jellyfin's
[static audio endpoint](https://github.com/jellyfin/jellyfin/blob/v10.11.11/Jellyfin.Api/Controllers/AudioController.cs)
through a connection owned by music playback. Bundled FFmpeg decodes original FLAC, ALAC and integer PCM without reducing their precision. It
also decodes original AAC, MP3, Vorbis and Opus to 16-bit PCM at the source rate and channel count.
The standalone music path currently accepts mono or stereo. The native
SDL2 output opens with the source sample rate and channel count and requests signed 16-bit or
32-bit storage. A 24-bit sample keeps its significant bits in the 32-bit representation.
The [SDL2 negotiation flags](https://wiki.libsdl.org/SDL2/SDL_OpenAudioDevice) make a device format
change observable so the app can refuse it before sending PCM. The player's Media Info displays the source
codec, PCM precision and sample rate. An incompatible device or format shows a playback error.
The [FFmpeg Opus decoder](https://raw.githubusercontent.com/FFmpeg/FFmpeg/n9.0.2/configure) uses the bundled libswresample. The app's FLAC path still preserves integer samples directly.

The Songs tab has a full-width artwork list with track title, artist, duration and a result count. Selecting a row starts the library queue directly in the current sort order, using the same genre and other selected facets for all queue pages. Song ordering and filters are retained per account and library, with album/title order as the initial default. Random ordering uses one retained seed to permute the complete filtered library, preserving the same sequence in the playback queue. The library Shuffle action uses the entire library and randomizes the first track as well as the rest of the queue. The music filter dialog uses the measured wide TV panel with section dividers, and the song sort menu uses the reference-size radio controls and focus halo. Right opens the song details and Add to Queue action. Music opens its fullscreen controls when playback starts. Back returns to the library while the
music worker remains active, and Music's Now playing row reopens the controls. The dedicated Play, Pause, Play/Pause and Stop buttons control the fullscreen session. Stop, account changes
and starting video end the music session. The queue reads every page of the original song list. It keeps repeated playlist entries, accepts appended songs, and supports Previous, Next, shuffle and repeat for one song or the whole queue. The Linux simulator CI streams mono and stereo FLAC
over loopback and compares every decoded PCM sample with the source at 16-bit / 44.1 kHz
and 24-bit / 96 kHz. The decoder tests also cover ALAC,
integer PCM, MP3, AAC, Vorbis and Opus fixtures at the original 48 kHz stereo layout.
[Hosted FLAC, ALAC, PCM, MP3, AAC and Vorbis checks](https://github.com/DanielSeim/jellynative/actions/runs/49532607168) and [bundled Opus coverage](https://github.com/DanielSeim/jellynative/actions/runs/49545151323)

The firmware symbol inventory confirms the required SDL2 exports on webOS 4.4.2 through 11.2.0.
Device acceptance still needs to check initialization, the negotiated output format, the TV's
downstream audio processing, remote transport controls, and return from background playback.

## Foundation hardware checklist

1. Install the exact CI candidate via Developer Mode on an unrooted B4. Record the firmware, candidate checksum and app ID.
2. Verify that the existing Native Jelly and Jellyfin installations still launch and retain their settings. JellyNative should display its own sign-in on first launch.
3. Use a disposable Jellyfin account and test server. Sign in, browse, search, use the remote and pointer, and reopen the app to verify that its own credentials persist.
4. Verify direct playback, seek, resume, subtitles, track selection and Back. Test HDR and Dolby Vision with suitable media and record every skipped case.
5. Record an uninstall and reinstall result, an observed outbound-traffic trace, and baseline startup and navigation measurements. Add the build and firmware evidence to the pull request.

### Video television OSD

The full video player's title, local clock, Back and Play/Pause actions and seek rail use the measured 1080p Jellyfin television layout. The seek bar uses the same native transport position and pointer mapping, including paused seek restoration. The existing detail trailer transport retains its geometry. Further video toolbar actions and panel styling remain in progress. [Official TV reference](https://github.com/DanielSeim/jellynative/actions/runs/50589991977).

The stock LG webOS NativeShell 1.2.2 reports physical volume control, uses the larger TV typography, and removes the browser volume control and fullscreen affordance. Native video aligns its title, clock, seek rail and rewind/play/forward, subtitle, audio and settings controls with that reference. Rewind and forward request original native playback seeks by 10 and 30 seconds, preserving paused playback. [Official webOS video reference](https://github.com/DanielSeim/jellynative/actions/runs/50592491602).

### Movie details on LG webOS

The Jellyfin movie detail page uses the pinned official NativeShell reference at 1080p: a 480×720 poster, 48px title, Dark TV background, 96.2px action pitch, and a separate audio and subtitle selector. A native header offers Back, Home, Search and Account, with SyncPlay for viewers whose server policy permits it. The user favorite is read from the signed-in account and updated through an account-bound asynchronous request. Only an acknowledged result changes the heart. The More action sheet offers Media Info, video playlist addition, and the available trailer and synopsis actions. Administrator metadata refresh, subtitle editing, metadata editing and artwork editing are implemented for movie and episode details, with Identify for movies. Other media types and native local image and subtitle upload remain open. The first poster/header candidate was exercised against the stock server in [run 50596367956](https://github.com/DanielSeim/jellynative/actions/runs/50596367956). The official detail and More reference captures are [50592491602](https://github.com/DanielSeim/jellynative/actions/runs/50592491602) and [50597072503](https://github.com/DanielSeim/jellynative/actions/runs/50597072503). The expanded native movie controls passed [50606887691](https://github.com/DanielSeim/jellynative/actions/runs/50606887691), including separate stream selections, favorite confirmation, More and native playback. Physical television acceptance remains pending.


### Series, seasons and episode details on LG webOS

Series and season details use the native 1080p poster and landscape episode-row geometry measured
from the official NativeShell reference. The season entries retain their actual series identity.
The server-supplied Next Up item opens independently, and Back restores the exact episode or
season focus. Series and season Shuffle fetch all eligible episodes with a captured account,
permute once and retain the queue through native playback. The official server proofs cover
[detail navigation and playback](https://github.com/DanielSeim/jellynative/actions/runs/50607012342)
and [automatic advancement through three shuffled episodes](https://github.com/DanielSeim/jellynative/actions/runs/50608019141).
Physical television verification remains pending.

### Television video library

The signed-in movie and series library uses account-bound paged Jellyfin queries and a retained
native television grid. The measured NativeShell reference and native proof are
[50608122732](https://github.com/DanielSeim/jellynative/actions/runs/50608122732),
[50613456103](https://github.com/DanielSeim/jellynative/actions/runs/50613456103) and
[50614207769](https://github.com/DanielSeim/jellynative/actions/runs/50614207769). The proofs
exercised the movie tabs, favorites, genres, retained detail-return focus and a two-movie Play All
queue in server order. The ARM candidate and Linux replay gates for the merged tree are
[50616260756](https://github.com/DanielSeim/jellynative/actions/runs/50616260756) and
[50616260746](https://github.com/DanielSeim/jellynative/actions/runs/50616260746).

### Native group video playback

The group controller uses Jellyfin account-bound REST and socket protocol, with a bounded
native WebSocket transport over firmware libcurl. The network worker owns the connection,
heartbeat and periodic clock calibration. The frame-thread owner pauses after the first native
video frame, reports readiness and applies server-time transport commands and seek corrections.
The group picker follows the measured stock NativeShell selection and member actions. Two
independent native simulator clients in an isolated stock Jellyfin 10.11.11 group confirmed shared
video start, pause, resume and stop in [50607428243](https://github.com/DanielSeim/jellynative/actions/runs/50607428243).
The exact combined implementation passed its hosted integration gates in
[50612341871](https://github.com/DanielSeim/jellynative/actions/runs/50612341871) and
[50612341876](https://github.com/DanielSeim/jellynative/actions/runs/50612341876).
Group music uses the same captured group protocol for original PCM, exact queue occurrences, repeat and shuffle, initial readiness and transport. The two-client stock-server proofs [50608733263](https://github.com/DanielSeim/jellynative/actions/runs/50608733263) and [50613180096](https://github.com/DanielSeim/jellynative/actions/runs/50613180096) verified advancing audio, shared pause/resume/stop, the 63-song queue, repeat, shuffle and a second-song transition. Remaining group settings and physical television synchronization are open.


### Home music shelves

Music library shortcuts and grouped recently added audio items are distinct Jellyfin item types.
The Home shelf preserves original music identities and artwork, opens album and artist detail
routes, and opens an original-audio player for a song. The square album card and vertical shelf
pitch follow the actual LG NativeShell reference [50622006150](https://github.com/DanielSeim/jellynative/actions/runs/50622006150).
The isolated native stock-server proof [50622363561](https://github.com/DanielSeim/jellynative/actions/runs/50622363561)
selected the real album, opened its native track list and restored focus to the album on Back.
Physical television verification remains pending.


### Native TV item actions

Holding a Home card opens the native dark, centered TV action sheet. Actions retain the signed-in
source and the selected shelf occurrence. The ordered movie suffix, album playback, album shuffle
and album artist navigation were exercised against the isolated stock server in
[50634327420](https://github.com/DanielSeim/jellynative/actions/runs/50634327420).
The stock regular-viewer row order was captured independently in
[50632472291](https://github.com/DanielSeim/jellynative/actions/runs/50632472291).
Regular movie cards present Play, Play All from Here when a captured queue is available, and
Media Info. Media Info reads the original source and stream metadata through the captured
sign-in and uses the stock fullscreen technical document with scrolling and Back focus.
The regular viewer reference [50633002973](https://github.com/DanielSeim/jellynative/actions/runs/50633002973)
and native proof [50634770617](https://github.com/DanielSeim/jellynative/actions/runs/50634770617)
exercised the movie and original FLAC audiobook information, stream counts and focus restoration.
Other stock action rows and physical television input verification remain open.

### Continue Listening and original audio startup

Home queries the signed-in Jellyfin resumable audio collection independently of video Continue
Watching. Jellyfin 10.11.11 regular music items clear playback-position ticks on the server;
its AudioBook type retains them. The native audio route accepts either returned audio item
and starts the original stream at the server's saved position. Before opening the output queue,
it establishes the first decoded timestamp and discards decoder preroll to the requested sample.
Unsupported random seeks report an audio error. Native group playback forwards the same position
to the server-owned queue. The original PCM path remains format-preserving.

The disposable stock proof [50624864182](https://github.com/DanielSeim/jellynative/actions/runs/50624864182)
seeded an indexed audiobook at six minutes using stock Jellyfin's default resume thresholds.
The native player opened at 360000 ms, advanced the original audio clock, stopped, and stored a
later position. The automated stock contract now exercises this resumable item type as well.
The final landscape playback capture [50626134080](https://github.com/DanielSeim/jellynative/actions/runs/50626134080) began at 360250 ms. The LG NativeShell reference [50627024490](https://github.com/DanielSeim/jellynative/actions/runs/50627024490) measured the landscape artwork at 393 by 221 pixels and shows the narrator above the title.
On-device audio output and physical television Home acceptance remain pending.


### Native account library visibility

The stock user Home form lists the granted libraries and exposes the eligible recent-media and My
Media visibility controls. The native form reads the current signed-in library views, applies each
individual change to the original account configuration, and preserves unrelated fields. The
stock reference [50637147207](https://github.com/DanielSeim/jellynative/actions/runs/50637147207)
verified the real exclusion field. The native regular-viewer proof [50638040921](https://github.com/DanielSeim/jellynative/actions/runs/50638040921)
saved and restored the music library and private playlist visibility. The isolated stock contract
[50637764614](https://github.com/DanielSeim/jellynative/actions/runs/50637764614) passed 12 tests
including the library read-modify-write. Physical television input remains to be verified.

### Native per-library default screens

The movie, music and series Default Screen pickers expose the stock options for the relevant
library type. Choices belong to the native account and original library GUID. The ordinary Home
library routes read the saved choice and load the corresponding native tab. Isolated native run
[50640085512](https://github.com/DanielSeim/jellynative/actions/runs/50640085512) set movie Genres,
music Songs and series Upcoming, restarted the process, and opened all three selected tabs.
The separate Live TV default screen options and physical television verification remain open.

### Native Home preferences and compact libraries

The stock TV orientation selector has Horizontal and Vertical options. The isolated official LG
NativeShell reference [50637919168](https://github.com/DanielSeim/jellynative/actions/runs/50637919168)
verified both persisted values and measured identical Home layout bounds in Jellyfin 10.11.11.
The native form stores the choice per account and preserves the measured Home layout for either
value. Native proof [50639910938](https://github.com/DanielSeim/jellynative/actions/runs/50639910938)
confirmed selection and persistence across a process restart.

The television Home preference page uses the shared native fullscreen selector for each of ten
shelf slots. The selected order belongs to the viewer in JellyNative's existing private roster.
The Home merge excludes unselected shelf families before allocating the card budget and keeps
stable item identities when a shelf moves. A signed-in television Home stays a flat shelf layout
when My Media is moved or omitted. The isolated stock-server native proof
[50629853504](https://github.com/DanielSeim/jellynative/actions/runs/50629853504) selected Recently
Added before My Media and returned to the native movie shelf.

The small My Media option uses horizontal 323 by 85 pixel library buttons at 350 pixel pitch,
with the measured stock focus scale and 285 pixel shelf spacing. The reference is
[50627024490](https://github.com/DanielSeim/jellynative/actions/runs/50627024490). Native proof
[50629049163](https://github.com/DanielSeim/jellynative/actions/runs/50629049163) selected compact
libraries, opened the actual stock movie library and returned to the focused shortcut.

The separate account HidePlayedInLatest checkbox uses Jellyfin's ordinary configuration API,
with a read-modify-write receipt and Home refresh after a successful change. Home respects the
server's LatestItemsExcludes before making individual latest-library queries and preserves its
prior data if the captured account cannot be confirmed. Native proof
[50629127246](https://github.com/DanielSeim/jellynative/actions/runs/50629127246) changed and restored
the actual stock viewer's checkbox value. The isolated contract also checks actual played-item
visibility and library exclusions. Further Home modes, per-library settings and device checks
remain pending.

### Video audio channel preference

The native maximum allowed audio channel selector follows the stock five choices (Auto, Mono,
Stereo, 5.1 and 7.1). JellyNative retains this preference for the active viewer and bounds the
video audio codec profiles and PlaybackInfo request by the selected limit and the measured
firmware capabilities. Explicit Strict Original and native original music retain their source
behavior. The stock contract [50627308931](https://github.com/DanielSeim/jellynative/actions/runs/50627308931)
verified a stereo fixture requires a mono audio encode under the chosen limit and that explicit
Strict Original keeps the stereo source. Native proof [50628168195](https://github.com/DanielSeim/jellynative/actions/runs/50628168195)
selected and restored Mono and Auto through the television picker. Real decoder and audio output
verification remains pending.

### Native library ordering and folder grouping

The stock Home preferences expose ordered library rows with separate Up and Down buttons and
eligible folder grouping checkboxes. The native form uses the measured regular-viewer TV layout
and updates the captured Jellyfin account configuration, preserving unrelated values and restoring
focus to the selected library or folder after a successful refresh. The official reference
[50640647999](https://github.com/DanielSeim/jellynative/actions/runs/50640647999) reordered two granted
libraries and grouped a folder. The native isolated proof
[50641766988](https://github.com/DanielSeim/jellynative/actions/runs/50641766988) exercised both
operations and restoration with the actual stock account. Physical television input remains open.

### Native television collection context menus

Held album and album-artist library cards open the shared native fullscreen item menu with the
current tab's captured collection source and account binding. The official regular-viewer
references [50642671152](https://github.com/DanielSeim/jellynative/actions/runs/50642671152) and
[50644384115](https://github.com/DanielSeim/jellynative/actions/runs/50644384115) measured idle and
active action lists. The native run [50647534128](https://github.com/DanielSeim/jellynative/actions/runs/50647534128)
opened both menus, returned to the exact card, played and shuffled all 63 original album tracks,
appended and inserted complete album lists while playback continued, and opened the actual album
artist. The refined native idle album button was measured at x782.5–1137.5 and y371–447.5 at the
1080p scale, compared with stock x784–1136 and y371–448. The active button was within one pixel
of stock. Physical television input remains pending.

### Native television song context menus

Held rows in the native song library and album track list retain the current tab, selected track
occurrence, query and captured viewer. The fullscreen action list distinguishes a single original
track from Play all from here. The latter resolves the selected occurrence in the complete ordered
listing and starts its suffix. Active queues support one-track append and Play next using the same
ordered addition owner as complete album lists. Album and album artist links resolve through the
ordinary signed-in Jellyfin metadata API. The native proof
[50647732404](https://github.com/DanielSeim/jellynative/actions/runs/50647732404) verified the
selected original song, a 62-track album suffix, both active queue actions, original source metadata,
song-list suffix playback and both parent destinations. The native active action button was
measured at x776.5–1143.5 and y217–293.5 compared with stock x777–1143 and y217–294. The idle album
track button was within one pixel horizontally and half a pixel vertically. The isolated stock
contract [50645829820](https://github.com/DanielSeim/jellynative/actions/runs/50645829820) verified
ordered album and descending-library suffixes and the parent album identity. Physical television
and on-device output verification remain open.

### Native directional skip lengths

The stock Playback form exposes independent forward and back lengths of 5, 10, 15, 20, 25 and
30 seconds. The official LG NativeShell reference [50649213723](https://github.com/DanielSeim/jellynative/actions/runs/50649213723)
measured 286 by 77 pixel selector rows, the 30 and 10 second defaults and independent stored
values. JellyNative retains both choices in the signed-in viewer's existing private roster. The
new settings apply to original native music seeks and video television transport clicks and short
physical transport presses. The separate general D-pad scrub option retains its existing behavior.
The native proof [50649566868](https://github.com/DanielSeim/jellynative/actions/runs/50649566868)
selected five seconds forward and twenty-five seconds back, verified the choices after restarting,
and exercised both directions on paused original audiobook audio and the native stock video
simulator. Actual television seek and output acceptance remains pending.

### Native television private-playlist context menus

The regular-viewer webOS reference [50650640019](https://github.com/DanielSeim/jellynative/actions/runs/50650640019)
measured the private playlist library context sheet in idle and active playback. JellyNative
reads current item deletion and viewer edit rights before displaying those commands. The native
proof [50653850475](https://github.com/DanielSeim/jellynative/actions/runs/50653850475)
used a disposable regular viewer to play a two-track private playlist, append its complete
original queue during playback, open the editor, cancel deletion, and confirm deletion.
The library refreshed after the server acknowledged removal. The idle Play button measured
x820.5–1099 and y332.5–408, compared with stock x820.8–1099.2 and y332.4–409.3.
The active Play button measured x776.5–1143 and y255.5–331, compared with stock
x777.2–1142.8 and y255.5–332.4. Physical television input remains pending.

### Native television playlist track actions

A held playlist track additionally exposes Remove from playlist, Move to top and Move to bottom
when the signed-in viewer can edit the captured playlist and the corresponding position exists.
The complete visible prefix and unfiltered membership must agree. Each command rechecks the
membership fingerprint and uses the unique server occurrence ID when supplied. For ambiguous
legacy audio occurrences, a positional replacement is refused if the remaining list contains
duplicates that Jellyfin 10.11.11 would discard. Existing video occurrence editing remains
compatible. The stock reference [50650640019](https://github.com/DanielSeim/jellynative/actions/runs/50650640019)
and native proof [50658635717](https://github.com/DanielSeim/jellynative/actions/runs/50658635717)
verified the idle and active action order, removal of the final selected track, movement to both
ends, exact ordered membership, nearest surviving row focus and original audio playback.
The idle button measured x760.5–1159.5 and y217–293, compared with stock x760–1160 and y217–293.9.
The long active menu measured x760.5–1159.5 and y202–278, compared with stock x760–1160
and y201.3–278.2. The device input and on-device rendering check remains open.

### Native television display language

The signed-in Display form uses the native TV option selector with Auto and the five shipped
message languages, in the same relative order as the official webOS selector. The existing
durable installation-wide setting applies on the next launch. A saved change shows a localized
restart notice. The native proof [50655275241](https://github.com/DanielSeim/jellynative/actions/runs/50655275241)
selected German and English, verified the applied language after two independent process
restarts, and restored Auto. The official selector contains additional translations that are
not shipped in the native client. Physical television localization remains pending.

### Native television date and time locale

The account Display form provides the 71 locale choices from the official webOS selector. The
selected date and time format is stored separately for each account and independently of the
installation language. Auto restores the platform default. The native ICU formatter retains
minute precision for the clock, detail end times and guide. The isolated native proof
[50659491637](https://github.com/DanielSeim/jellynative/actions/runs/50659491637) selected German
and US English, checked persistence across restart and restored Auto. Physical television
rendering remains pending.

### Verified native queue persistence

Save Queue submits the complete ordered current playback queue and reads the created private
playlist membership back from Jellyfin. It reports exact membership, omitted duplicate
occurrences, different membership or unavailable verification. A successful creation is not
retried when verification fails. The stock Jellyfin 10.11.11 implementation deduplicates items
when creating a playlist. Isolated native run [50657966735](https://github.com/DanielSeim/jellynative/actions/runs/50657966735)
played an original 63-track album, appended a duplicate, saved the 64-occurrence queue and
verified the actual 63-item private playlist and explicit duplicate-omission notice.

### Native television return to the music player

Music library and parent detail headers expose Player while the current account owns an active
original audio session. The header shares the stock button order with SyncPlay, Search and
Account and reserves the corresponding space in the tab viewport. Selecting Player opens the
existing queue after validating its account binding. Hosted native run
[50657966735](https://github.com/DanielSeim/jellynative/actions/runs/50657966735) reopened the
same original audio queue from album detail and the library header. Physical remote and
on-device rendering remain pending.

### Native television Home and Favorites Player shortcut

The active Player control appears between SyncPlay and Search on both Home and Favorites
when an original audio queue is active. Its independently stable focus key restores the same
control on Back and seats Search when Stop removes the Player control. Stock reference
[50658432242](https://github.com/DanielSeim/jellynative/actions/runs/50658432242) captured the
focused and idle header geometry. The native proof
[50659587304](https://github.com/DanielSeim/jellynative/actions/runs/50659587304) reopened the
same original 63-track queue from both pages, verified remembered focus on Back and adjacent
focus after Stop. Physical television input remains pending.

### Native television video network quality

The Playback form offers all 15 stock Home network and Internet bitrate choices independently.
The existing configured endpoint connection tier selects the applicable account preference. A
fixed choice constrains the static and streaming Jellyfin video negotiation and combines with
any stricter native quality ceiling. Auto introduces no additional fixed cap. Strict Original
video and original native PCM music retain their existing contracts. Isolated native run
[50660520513](https://github.com/DanielSeim/jellynative/actions/runs/50660520513) selected 420 kbps
for Home and 8 Mbps for Internet, verified both across process restart, and observed advancing
video using a stock-server transcode with the local setting. Physical television playback and
remote connection behavior remain pending.

### Active native Player header on video and account routes

The active original music queue is reachable from movie and series libraries, stock video
information pages, global Search and account preferences. The signed-in route and the native
audio owner must agree before the existing player is reopened. Stock NativeShell reference
[50661724631](https://github.com/DanielSeim/jellynative/actions/runs/50661724631) captured the
movie library, movie detail, Search and account Player headers. Native proof
[50663984229](https://github.com/DanielSeim/jellynative/actions/runs/50663984229) exercised all
four routes using both pointer and remote activation, the same advancing 63-track original
queue, exact Player focus on Back and Search focus on Stop. The shared focused native glyph
measured 29 by 43.5 logical pixels against about 28 by 43 on the stock detail. Physical remote
and on-device rendering remain pending.

### Native television video library sorting

Movie and series libraries expose the respective ten and eight stock sort choices, with
independent Ascending and Descending radio controls. The Jellyfin sort fields use the stock
secondary title and year ordering. Random takes one stable full library listing and a captured
seed so the grid, reverse ordering and Play All queue share the same item permutation.
The official NativeShell reference [50664248630](https://github.com/DanielSeim/jellynative/actions/runs/50664248630)
captured both dialogs. Stock server contract [50665209169](https://github.com/DanielSeim/jellynative/actions/runs/50665209169)
exercised every sort option and verified the seeded queue order. Native proof
[50666072451](https://github.com/DanielSeim/jellynative/actions/runs/50666072451) exercised
selection, independent direction, outside dismissal, reference focus, movie reversal and
actual series episode-added ordering. The movie radio ring measured x828–855.5, y263.5–291.5,
compared with stock x828–856, y264–292. The series ring measured x816–843.5, y306.5–334,
compared with stock x816–844, y306–334. Physical television input remains pending.

### Native television video library filters

Movie and series libraries use the stock collapsible Filters, Features, Genres, Ratings, Tags,
Video Types, Years and series Status groups when applicable. Episode-specific choices are
scoped to the episode tab. Dynamic choices come from the signed-in library
`/Items/Filters` endpoint, and the same bound query drives the displayed page and complete
Play All queue. Selected values remain removable if the server facet catalog changes.
The stock server contract [50668553222](https://github.com/DanielSeim/jellynative/actions/runs/50668553222)
exercised actual item filters, resolutions, combined genre/year membership, the filtered queue
and stale-account rejection. Official NativeShell captures
[50665728472](https://github.com/DanielSeim/jellynative/actions/runs/50665728472) and
[50668187735](https://github.com/DanielSeim/jellynative/actions/runs/50668187735) provided the
expanded groups, heading and checked focus geometry. Native proof
[50668588618](https://github.com/DanielSeim/jellynative/actions/runs/50668588618) verified
interactive live filtering, the one matching movie, detail return, removal of both facets and
series status changes. The focused heading measured x698.5–1221, y152.5–264 versus stock
x699–1220, y153–263. The focused unchecked box measured x776–824.5, y382–430.5 versus stock
x776–824, y382–431. The checked box measured x779–821.5, y385–427.5 versus stock x779–821,
y385–428. Physical television input remains pending.

### Native television video library display preferences

The native movie and series tabs expose the six stock view choices in their original order.
The layouts use server-provided Banner or landscape artwork when available, poster or thumbnail
card captions, and compact list metadata with right-aligned rounded runtime and available subtitle tags. Selection and Back
navigation retain the item identity in every view. The complete display query (view, sort,
direction, random seed and filter selection) is stored under the signed-in account, normalized
library ID and tab. A retained serial storage worker commits updates outside the UI thread;
a failed persistence receipt is surfaced while the selected display remains usable.

Official NativeShell reference [50667565844](https://github.com/DanielSeim/jellynative/actions/runs/50667565844)
captured all six movie and series layouts. Native proof [50671653348](https://github.com/DanielSeim/jellynative/actions/runs/50671653348)
exercised every layout, returned from actual item details, combined movie sorting and filtering,
and confirmed independent movie and series state after a full simulator process restart.
Focused native proof [50674297627](https://github.com/DanielSeim/jellynative/actions/runs/50674297627)
confirmed all six return targets again and the movie list's centered title, rounded one-minute
runtime, right-aligned CC tag and count. The other focused card shapes matched the stock outlines
within approximately one logical pixel in the simulator capture.
Stock server contract [50672122666](https://github.com/DanielSeim/jellynative/actions/runs/50672122666)
verified the signed-in metadata, query ordering and subtitle facts. Physical display, rendering and
navigation remain pending on the television.

### Native television media segment actions

The signed-in playback preferences expose the five Jellyfin segment classes in stock order
(Intro, Preview, Recap, Commercial, Outro), each with None, Ask To Skip and Skip.
Intro and Outro default to Ask, while the other classes default to None. Preferences are
captured for the logical playback and stored by the retained account storage worker.
The playback UI preserves the existing Next Episode policy for a final Outro with a queued successor.
Automatic seeks ignore backward entry into a segment and retire a handled marker before
requesting a seek so a preceding decoder keyframe cannot create a skip loop.

Official NativeShell English [50671342975](https://github.com/DanielSeim/jellynative/actions/runs/50671342975)
and German [50675347057](https://github.com/DanielSeim/jellynative/actions/runs/50675347057)
references verified the selectors, defaults and persistence. Native proof
[50678311175](https://github.com/DanielSeim/jellynative/actions/runs/50678311175)
used the pinned, disposable Jellyfin server with an authenticated controlled segment response
because the fixture has no installed segment detection provider. It verified restoration
after process restart, a manual Preview seek and automatic Recap seek to their aligned
video boundaries, and continuous playback through disabled Intro, Commercial and Outro segments.
The selected English row measured x816–1103.5, y566.5–642 against stock x816–1103,
y566–642. The German selector is sized from the measured 560.64-pixel reference.

The long-GOP proof [50677195294](https://github.com/DanielSeim/jellynative/actions/runs/50677195294)
requested the correct 17 s and 28 s destinations but the existing native seek fallback
reopened at earlier decoder keyframes (10.4 s and 20.8 s). The aligned-GOP run verifies
policy dispatch and advancing playback. Arbitrary-GOP landing accuracy and actual LG
hardware behavior remain acceptance items. The RC9 B4 session additionally reproduced an
audio-track reload held at Buffering while the viewer was paused. A user route reload now
arms the same transport-owned paused decode permission and target as a paused seek before
creating its replacement engine. The pause intent survives the reload, synchronous refusal
closes the permission, and the existing presented-frame re-pause closes it after a successful
landing. This addresses the stalled still frame. Precise long-GOP landing remains an independent
device verification item.

### Library header overflow

The movie, series, music and Live TV header shares one measured horizontal category layout.
Short rows keep their normal spacing. Longer rows reduce the padding to preserve complete
localized tab labels first. If the row still exceeds the space available beside Search,
Account, SyncPlay and Player, it shows a contiguous subset of complete tabs and directional
chevrons. The existing remote focus order traverses every tab and brings its full label
into view. A pointer click on a chevron selects the next hidden category. Header tabs stay
on one line, and the same layout supplies the drawing and pointer hit rectangles.

### Independent maximum video resolution

The installation retains Auto, Screen Resolution, 360p, 480p, 720p, 1080p, 4K and 8K
as the eight stock maximum video width choices. The separate Limit supported video
resolution switch defaults to off. The selected width limits every video conversion
profile independently of its bitrate; enabling the switch also applies the width to
advertised source capability and the native direct-play decision. The measured decoder
limits and lower bitrate rungs continue to constrain the attempt. Strict Original keeps
its explicit override, and the original music path remains independent of video encoding.

Screen Resolution uses the existing boot probe's reported physical webOS panel width,
with the reported window width as fallback when the panel API is unavailable. The UI
canvas, drawable and video resolution policy remain separate. The existing firmware
evidence for the panel API is recorded in the [webOS 10 lab report](webos10-lab-report.md).
No new dynamically loaded symbol or firmware ABI was introduced.

Official English [50676321017](https://github.com/DanielSeim/jellynative/actions/runs/50676321017)
and German [50677625841](https://github.com/DanielSeim/jellynative/actions/runs/50677625841)
references established the selector widths (368.52 and 389.5 logical pixels), exact choices
and stock persistence behavior. The native English focused row measured x776–1143.5,
y297–372.5 against stock x776–1143, y297–373.
Native proof [50679411008](https://github.com/DanielSeim/jellynative/actions/runs/50679411008)
verified the 1920px reported simulator window, durable 360p choice and original playback
of a 1280px movie with the supported-resolution switch off. After enabling that switch
and restarting, a stock Jellyfin session reported an actual video conversion at or below
640px and its playback clock advanced. The B4 physical panel, performance and native
decoder behavior remain pending.

### Preferred video and audio conversion codecs

The Advanced Video form retains the stock choices Auto/H264/HEVC/AV1 for video and
Auto/AAC/AC3/ALAC/DTS/FLAC/Opus for audio. Each install preference changes the ordering
of codecs already admitted in a video conversion profile. Unsupported codec choices remain
saved, but the client keeps its capability-derived fallback and never advertises an unsupported
codec. Direct profiles and the native original music decoder are independent of these settings.
The DTS and TrueHD passthrough checkboxes preserve independent effective values, including
when editing an older session in which TrueHD inherited the DTS choice.

Official webOS shell proof [50678712803](https://github.com/DanielSeim/jellynative/actions/runs/50678712803)
verified the exact stock choices and persistence. The native selector highlight bounds in
logical 1920px coordinates were (849,451)–(1071,527) for video and
(851.5,335.5)–(1068.5,411.5) for audio, against stock (849,451)–(1071,528)
and (851,335)–(1069,412). Native proof [50682468501](https://github.com/DanielSeim/jellynative/actions/runs/50682468501)
verified durable HEVC/AAC choices, independently persisted DTS and TrueHD controls across
restart, an unsupported Opus movie audio source negotiated as AAC while copying H264 video,
actual AAC packets reaching the native demuxer and an advancing playback clock. Hardware
passthrough and encoder/decoder behavior on the B4 remain pending.

### Remembered audio and subtitle selections

The account Playback form offers the two independent stock remember-selection checkboxes.
Each updates the signed-in user's existing Jellyfin `UserConfiguration` without changing
unrelated settings. For video starts, a standard read-only PlaybackInfo request retrieves
server-selected effective indices for the selected media source when memory is active or
when the video has sidecar subtitles. Explicit viewer selections (including subtitle Off)
and retries continue to take precedence. An unavailable source/default falls back to native
language and capability selection. The original music path does not use this video rule.

Official Jellyfin server contracts [50681345650](https://github.com/DanielSeim/jellynative/actions/runs/50681345650)
and [50682925568](https://github.com/DanielSeim/jellynative/actions/runs/50682925568) confirmed
that standard playback reports establish the remembered tracks and the read-only request returns
matching defaults. The official webOS UI reference [50684853703](https://github.com/DanielSeim/jellynative/actions/runs/50684853703)
verified independent persisted stock checkboxes, their labels/help, and the 148.47 logical-pixel
row pitch. The native form uses the stock 49px checkbox, white focus outline, aligned help text
and 148.5px pitch; the fixed native header and scroll position still differ from the captured web form.

Native end-to-end proof [50685327041](https://github.com/DanielSeim/jellynative/actions/runs/50685327041)
verified actual advancing playback with remembered German audio and external German subtitles,
independent account checkbox writes, persistence across process restarts, and a return to the
configured English audio and English sidecar when memory was disabled. The physical television
subtitle composition and playback acceptance remain pending.

### Independent next-episode autoplay and next-video overlay

The account Playback page has the stock Play next episode automatically checkbox and
Show next video info during playback checkbox. The first is a standard signed-account
server configuration field. The second is persisted per local signed-in account; an
older installation preference supplies the fallback until edited. Both remain independent.
Each logical video start resolves its account autoplay and captured overlay into the
existing native playback modes, with the result carried through retries. Explicit queues
continue to advance in their authored order.

Official webOS proof [50686132120](https://github.com/DanielSeim/jellynative/actions/runs/50686132120)
verified the independent checkbox values, persistence and 409 logical-pixel distance from
the autoplay row to the overlay row. Native proof [50687123302](https://github.com/DanielSeim/jellynative/actions/runs/50687123302)
used two 96-second fixture episodes. With autoplay disabled the first drained naturally and
returned to its detail page. With autoplay enabled and overlay disabled it reached EOS and
started the actual second episode without an Up Next control. With both enabled the existing
native Up Next control appeared during the tail and started the actual second episode. The
local overlay setting survived a process restart. The subsequent stock overlay refinement
uses the official episode duration and tail windows (30, 35 or 40 seconds, minimum ten
minutes), an eligible final media segment, and a single offer per playback. It presents
a localized remaining-duration dialog with Start Now and Hide. Hide dismisses the dialog
while the current episode continues; Start Now advances the actual queue immediately.
When left alone, the current episode reaches EOS before advancing under autoplay.

Official NativeShell proof [50689136125](https://github.com/DanielSeim/jellynative/actions/runs/50689136125)
used a 660-second episode. Native proof [50691672169](https://github.com/DanielSeim/jellynative/actions/runs/50691672169)
showed the actual 660-second episode continuing after the dialog appeared, verified Hide
with the remote and natural EOS, then verified Start Now advancing before EOS. The dialog
is drawn in the native video HUD independently of its legacy installation countdown.
Hardware video-plane composition and physical remote checks remain pending.

### Episode artwork in Continue Watching and Next Up

The account Display page exposes the stock Use episode images in Next Up and Continue
Watching checkbox. Its default is off. The signed account's durable choice selects either
inherited series thumbnail/backdrop artwork or the episode's own thumbnail, backdrop, or
primary artwork when available. Other shelves retain their existing image ordering. Home
refreshes after a successful storage receipt, and an account change cannot apply the old
account's setting to the new account.

Official NativeShell proof [50692477940](https://github.com/DanielSeim/jellynative/actions/runs/50692477940)
verified the actual series Thumb and episode Primary image URLs on both stock Home sections.
Native proof [50692618573](https://github.com/DanielSeim/jellynative/actions/runs/50692618573)
used the same generated artwork and actual Jellyfin resume and Next Up endpoints. It verified
rendered inherited series images and rendered individual episode images for both episode cards,
and checked that the preference survived a process restart. Physical display acceptance remains pending.

### Optional video detail backdrops

The account Display page includes the stock Backdrops option, disabled by default.
When enabled, movie, series, season and episode details draw the actual item or inherited
series backdrop from the existing native artwork cache beneath the fixed stock layout.
The artwork is dimmed to the reference shell's approximately 14% brightness and the default
flat detail surface remains available while artwork is absent or downloading. The signed
account choice is persisted by the storage worker. The existing native preview video plane
remains independent of this preference.

Official NativeShell proof [50693203008](https://github.com/DanielSeim/jellynative/actions/runs/50693203008)
verified the default dark surface and optional cyan movie and blue series/episode/season
backdrops, measured at RGB (0, 36, 36) and (0, 0, 36) respectively in an unobstructed
part of the frame. Native proof [50695134411](https://github.com/DanielSeim/jellynative/actions/runs/50695134411)
verified the same four detail routes, disabled default, persistence across restart and
rendered colors within seven intensity levels per RGB channel. Physical display
verification and backdrop behavior on other stock library screens remain open.

### Next Up age and rewatch preferences

The account Display page supports the stock maximum age for Next Up (0–1000 days,
default 365) and independent rewatch checkbox (default off). The native numeric field
accepts remote keyboard digits, rejects values outside the range, and confirms on OK.
A successful signed-account storage write refreshes Home. The authenticated Home request
passes the rolling UTC date cutoff and rewatch value to the unmodified Jellyfin
Next Up endpoint; series-specific playback selection and explicit queues are independent.

Official NativeShell proof [50695090373](https://github.com/DanielSeim/jellynative/actions/runs/50695090373)
used four synthetic shows with distinct last-played dates and a rewatchable episode. It verified
the actual official 365-day result, seven-day result and rewatching. Native proof
[50696174292](https://github.com/DanielSeim/jellynative/actions/runs/50696174292)
verified the same actual Home card set at both settings, rejected 1001, applied seven days
through retained native keyboard input, applied rewatching independently and verified both
settings after restarting. The first run exposed that Display text was sent to the legacy
queue, corrected by explicitly routing Display input while keeping account credential
fields private. Physical remote and keyboard checks remain open.


### Native Live TV library and details

The stock server publishes a Live TV UserView when it is available to the signed account. The native My Media shelf retains that actual view and opens Live TV through the server identity captured by the tile. The page uses the shared television header, including the account, clock, Search, SyncPlay and active Player controls. Back restores the originating Home card. Official NativeShell evidence [50707614667](https://github.com/DanielSeim/jellynative/actions/runs/50707614667) recorded the matching user view and card. Native simulator proof [50709136329](https://github.com/DanielSeim/jellynative/actions/runs/50709136329) exercised three real channels, the channel and guide tabs and header navigation.

The Channels page uses six square artwork slots with channel names, current programmes and programme times. Selecting a channel or guide programme opens its detail before requesting playback. A programme retains its guide clock origin, actual server ID, artwork and genres. Channel favourites use the existing signed mutation. Moving through the grid does not open a tuner. The channel and programme detail layouts were measured from official NativeShell [50706619825](https://github.com/DanielSeim/jellynative/actions/runs/50706619825). Native simulator proof [50710515043](https://github.com/DanielSeim/jellynative/actions/runs/50710515043) selected the three real station cards, checked their actual programme identity, explicitly opened a live stream and verified the nested and Home return paths. Its captured date and time discrepancy led to using the same account clock convention as the header and localized weekday/month/day formats.

The native Live TV default Programs tab uses the six stock service categories (On Now, Shows, Movies, Sports, Kids and News), with actual recommendation and programme endpoints, bounded parallel reads and the returned item order. The category headings open the real category-page query with server totals and bounded pages, and returning from a programme restores its shelf or list position. The official NativeShell [50687850198](https://github.com/DanielSeim/jellynative/actions/runs/50687850198) measured the Programs layout. The [category fixture](https://github.com/DanielSeim/jellynative/actions/runs/50715257242) verified nonempty results and expanded lists for all six categories. The native cards use wide artwork except for Movies, preserve series episode captions, and centre short final rows in expanded listings.

Programme details read the current signed account management policy and authoritative programme, single timer and series timer identities. They expose Record, Record series and cancellation only when the signed account can manage Live TV, confirm destructive timer cancellation, and observe server state after every accepted mutation. Official reference [50711037507](https://github.com/DanielSeim/jellynative/actions/runs/50711037507) and native proof [50718544054](https://github.com/DanielSeim/jellynative/actions/runs/50718544054) exercised future single and series recording, captured exact created timer identities and confirmed cancellation on disposable Jellyfin accounts. The native proof additionally exercised retaining a timer after declining cancellation.

The Channels filter uses the stock collapsible Favorites control, including an empty filtered view. The signed route captures the server/account binding when it opens, and channel favourite mutations are serialized per channel. The [stock filter reference](https://github.com/DanielSeim/jellynative/actions/runs/50719059882) and [native proof](https://github.com/DanielSeim/jellynative/actions/runs/50721843433) exercised actual account favourites and returning to the complete channel list.

The stock [DVR reference](https://github.com/DanielSeim/jellynative/actions/runs/50711037507) verified single and series recording actions and cancellation on a disposable account with Live TV management explicitly enabled. The native Recordings, Schedule and Series tabs now read the signed server catalogue and retain exact media, folder, timer and series identities. Timer and series settings are staged until Back, then submitted against the latest signed timer state; this follows the [stock editor reference](https://github.com/DanielSeim/jellynative/actions/runs/50724905414) and the [native staged editor proof](https://github.com/DanielSeim/jellynative/actions/runs/50724879430). The [stock DVR input reference](https://github.com/DanielSeim/jellynative/actions/runs/50742329662) and [native input proof](https://github.com/DanielSeim/jellynative/actions/runs/50742480301) additionally verify the four stock series selectors, including every keep-count choice from zero through fifty, and actual signed updates. Native numeric padding fields reject out-of-range values, allow keyboard cancellation and stage valid values until Back. The simulator verifies these text and remote interactions; the physical webOS keyboard remains to be verified. The [stock recording reference](https://github.com/DanielSeim/jellynative/actions/runs/50723554265) uses actual recorded media bytes from a generated disposable tuner. Its recording-list request did not independently verify the returned status; a subsequent fixture run exposed an InProgress item even with IsInProgress=false. The [native recorded-media proof](https://github.com/DanielSeim/jellynative/actions/runs/50730325729) verifies the exact actual media source, advancing recorded video, expanded list and recording folder. The virtual recording DTO provides a different placeholder source ID; the client reads the authoritative PlaybackInfo source before negotiation. A later [stock completed-recording reference](https://github.com/DanielSeim/jellynative/actions/runs/50745100493) explicitly waited for the generated recording to finish, at which point Jellyfin exposed it as a Movie. The corresponding [native completed-recording proof](https://github.com/DanielSeim/jellynative/actions/runs/50745237350) independently checked the finished status and inactive timer, then verified the actual H.264/AAC recording stream, advancing native video, expanded list and folder navigation. The native movie and episode More menu now offers Delete media when Jellyfin reports the signed item permission. The stock fullscreen warning explicitly names both the file system and library, and Cancel receives default focus. Before any deletion the client re-reads the exact signed item and current permission. One DELETE request is followed by an authoritative read until the server confirms the item is absent, then the native catalog refreshes. The [stock generated-recording deletion proof](https://github.com/DanielSeim/jellynative/actions/runs/50745100493) and [native deletion proof](https://github.com/DanielSeim/jellynative/actions/runs/50748033503) verify that cancellation preserves the actual completed recording, explicit confirmation removes it from the real disposable server, and the native recording list reflects the result.

The Guide uses the signed server date range and on-demand programme pages for selected local calendar days. Native date selection retains the current local hour and the grid links to the actual programme and channel identities. The [stock Guide reference](https://github.com/DanielSeim/jellynative/actions/runs/50725665425) and [native multiday proof](https://github.com/DanielSeim/jellynative/actions/runs/50729513817) exercise actual seven-day programmes, next-day selection, detail and Back. The date strip and timeline geometry were compared with the stock TV screenshots and aligned to the same grid. The Guide settings button now opens the stock fullscreen sort, favourite ordering, programme indicators, colors and category options. The native form stages signed account presentation preferences until Back, while programme categories remain scoped to the open Guide. The [stock settings reference](https://github.com/DanielSeim/jellynative/actions/runs/50729714859) and [native settings proof](https://github.com/DanielSeim/jellynative/actions/runs/50734411896) verified that the actual signed category query can yield an empty lineup, that restoring all categories returns the actual channels, and that color preferences survive a process restart. Captured native future programme cells use the stock news and movie colors. The six Live TV default screens (Programs, Guide, Channels, Recordings, Schedule and Series) are available through the existing native Home account picker. The stock client uses one account-scoped Live TV landing key. The [stock reference](https://github.com/DanielSeim/jellynative/actions/runs/50733824757) and [native proof](https://github.com/DanielSeim/jellynative/actions/runs/50734939317) verified Guide and Schedule navigation and retained the chosen landing after restart. Programme details now include the stock channel-name hyperlink and retain a nested Back origin. The [stock channel-link proof](https://github.com/DanielSeim/jellynative/actions/runs/50735378558) and [native proof](https://github.com/DanielSeim/jellynative/actions/runs/50736990122) verify the original programme identity, actual linked channel, its full signed future programme schedule and restoration of the originating programme and channel focus. Expanded programme categories also have the six stock sort choices, independent direction, six artwork or list modes, title visibility and the stock empty Filter dialog. The [stock category reference](https://github.com/DanielSeim/jellynative/actions/runs/50737054265) and [native category proof](https://github.com/DanielSeim/jellynative/actions/runs/50739207825) verified actual signed ordering, exact item identity, list and image modes, hidden titles, and persistence across a native restart. Channel details now also provide the stock regular-viewer More menu and signed Media Info page. The [stock reference](https://github.com/DanielSeim/jellynative/actions/runs/50743399785) and [native proof](https://github.com/DanielSeim/jellynative/actions/runs/50744173231) verified its single Media Info action, one actual original channel source with zero exposed streams, and return of the native channel detail focus. Administrative channel editing remains separate. Physical native tuner playback and remote focus remain to be verified.

### Native video library page size

The account-local Display draft saves the library page size together with the other supported display preferences. The signed movie and series browser bounds requests to the configured page, preserves absolute positions and provides previous and next controls at the top and bottom. Zero restores progressive unpaginated browsing with bounded requests. Whole-library Play All and Shuffle retain the complete signed selection. Official webOS reference [50776586026](https://github.com/DanielSeim/jellynative/actions/runs/50776586026) exercised the configured limit of one; native proof [50778457280](https://github.com/DanielSeim/jellynative/actions/runs/50778457280) verified rejection of 1001, both actual signed movie identities, previous and next controls, detail return, and the zero setting. Physical focus and visual acceptance remain open.

### Native music library page size

The signed Songs, Albums, Artists and Album Artists tabs share the account-local Display page-size preference. Each explicit page is read in bounded requests and retains absolute item positions. Size zero restores progressive unpaginated browsing. The top and bottom page controls follow the stock television order; whole-library playback and the explicit selected suffix retain their complete signed selection. Official TV reference [50778901165](https://github.com/DanielSeim/jellynative/actions/runs/50778901165) measured the first and second Songs pages. Native original-source proof [50784820960](https://github.com/DanielSeim/jellynative/actions/runs/50784820960) verified the first and second track identities, original 63-track queue at cursor 1 and 2, the explicit 62-track suffix from the second page, and remote and pointer navigation including the third page. Physical rendering and lossless hardware output remain pending.

### Native Live TV Channels page size

The Channels tab uses the account Display limit over the signed lineup. The Guide keeps its full lineup and number entry resolves the exact station across page boundaries. The filter resets the page window and a shortened lineup clamps the current page. The stock upper and lower arrow controls use the measured 75px bounds, and the filter shifts to its stock position when paging. Official TV reference [50782945875](https://github.com/DanielSeim/jellynative/actions/runs/50782945875) exercised actual three channel pages. Native proof [50785490298](https://github.com/DanielSeim/jellynative/actions/runs/50785490298) opened the three exact channel identities, restored navigation with pointer and remote, exercised the empty favourite filter, and restored all three rows with size zero. Physical television focus remains pending.

### Native television screensaver

The account-local Display draft supports None, Backdrop and Logo, idle 5–86,400 seconds (default 180) and backdrop interval 1–3,600 seconds (default 5), matching the stock product. None is the measured stock default. The native app keeps its page stack and consumes the wake gesture through release, resets on window lifecycle transitions and suppresses the saver while video is actively playing. Logo uses the bundled JellyNative emblem with the measured stock 120px slot and dark background, using native arithmetic for periodic movement. Backdrop requests at most 200 random eligible signed items and selects an actual indexed backdrop per item. Native texture caching and centered contain presentation preserve image dimensions; missing artwork falls back to the logo. Official NativeShell [50786545954](https://github.com/DanielSeim/jellynative/actions/runs/50786545954) rendered two 1280×720 color images at the center of the 1920×1080 display. Native [50789097300](https://github.com/DanielSeim/jellynative/actions/runs/50789097300) captured exact matching image bounds at 2× and the same #101010 logo background. Final native [50790741218](https://github.com/DanielSeim/jellynative/actions/runs/50790741218) also verified the actual indexed images, remote dismissal, retained Home focus, active video suppression, mode persistence and disabled mode. Physical paused video-plane composition, remote behavior on device and OLED acceptance remain pending.

### Native artwork fade and BlurHash

The account-local Display draft saves the stock faster-animation and BlurHash switches, both enabled by default. Visible native card textures fade over 100ms or 500ms using the stock CSS ease curve from the first presentation, with bounded cache residency. Exact artwork tag metadata retains the signed BlurHash. A bounded worker evaluates the 20×20 DCT placeholder without decoding on the presentation thread, and the renderer accepts the small RGBA texture under its existing upload budget. A disabled or missing hash uses the existing stock-shaped placeholder. Official reference [50790542769](https://github.com/DanielSeim/jellynative/actions/runs/50790542769) measured both actual fade durations and the real delayed-image canvas. Native [50794338021](https://github.com/DanielSeim/jellynative/actions/runs/50794338021) used a loopback delay proxy against the isolated signed server, compared 36 displayed sample colors with the reference decoder (mean RGB error 0.88), verified the received full poster replaced the placeholder, the disabled fallback and the saved choices. Host tests separately pin the 100ms and 500ms fade endpoints and exact tagged image metadata. Physical television rendering and performance remain pending.

### Native television display themes

The account-local Display draft uses the six named themes from Jellyfin Web v10.11.11, with Dark as the default. Its native palette separates body text, caption, heading, header text, selected tabs, focus and control surfaces. Home, movie and series libraries, music browsing and the signed account pages share the page and header paint. Blue Radiance and Purple Haze embed the unmodified stock 1920×1080 JPEG artwork with the corresponding GPL-2.0-or-later source and license notices. The one in-flight native theme worker decodes only the selected bundled background and admits it to the existing texture cache using its accounted residency budget. The inactive background is released on selection change. WMC draws the original vertical gradient, while Apple TV, Blue Radiance and Purple Haze use their measured horizontal header gradients. The video content surface and active native music player retain their high-contrast playback treatment.

Official NativeShell [50794945248](https://github.com/DanielSeim/jellynative/actions/runs/50794945248) saved and captured six themes on Display, Home, Movies and item details. Native signed proof [50798621373](https://github.com/DanielSeim/jellynative/actions/runs/50798621373) measured the same 24 surfaces, including transparent detail headers. Every sampled matching page-ground and solid or gradient header channel differed by at most one RGB code. It verified that Back discarded an unsaved theme. Final native [50800817355](https://github.com/DanielSeim/jellynative/actions/runs/50800817355) also measured 7,137 dark glyph pixels in the Light movie toolbar and verified that WMC survived a fresh app process. Different text rasterizers, remaining widget geometry and physical OLED output remain to be accepted.

### Native Home preference Save

The Home form owns an account-scoped draft of the ten section assignments, television orientation and per-library default screen. It also previews the signed server account choices for hiding played media, per-library latest and My Media visibility, library reordering and folder groups. Edits update the draft and preserve focus by library identity. Back discards the draft. Save reads the current signed account configuration and rejects a conflicting external edit. A single configuration replacement preserves untouched server fields, then a fresh signed read verifies the receipt. Local choices use one private roster write with rollback on failure. If the server has already accepted the desired state but the local receipt failed, a retry verifies that state instead of repeating the server write. The official webOS [50803348018](https://github.com/DanielSeim/jellynative/actions/runs/50803348018) and native [50804324887](https://github.com/DanielSeim/jellynative/actions/runs/50804324887) demonstrated staged changes, no premature server update, discard on Back and durable restoration. The native proof also restarted and entered the actual movie Genres tab by library identity. The physical television remote and remaining Home sections require acceptance.

### Stock television Home library safeguard

The television Home layout always retains the My Media row when neither library section is configured in the ten choices. It appears before the requested sections and uses the ordinary library cards. [Stock webOS proof](https://github.com/DanielSeim/jellynative/actions/runs/50806687278) and [native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50806809460) verified My Media followed by the configured Recently Added section after Save. This supersedes the earlier first-Recently-Added observation for a layout without a library section.

### Stock Playback form Save

Playback preferences now use one scoped draft for the signed server account, private account-local roster and installation playback policy. Back discards every staged choice. Save verifies the signed server configuration before recording the account-local and installation changes. Each local domain is written durably before live playback policy is published. A retry verifies an already accepted server configuration without sending another replacement. [Stock webOS proof](https://github.com/DanielSeim/jellynative/actions/runs/50805770593) demonstrated the reference Save and discard behavior. [Native proof](https://github.com/DanielSeim/jellynative/actions/runs/50806202606) verified that the server configuration and effective resolution remained unchanged before Save, that Back discarded the draft, and that Save and restart restored all three domains including the effective 640px video limit. Physical playback and television remote acceptance remain pending.

### Stock television Home Active Recordings

The signed Home section selector includes Active Recordings. Only an account that selected the section requests in-progress recordings. The native square card retains a virtual recording ID even without artwork, displays a red recording indicator and uses the scheduled interval for its recording-progress snapshot. A failed request retains the previously answered row; an empty successful answer removes it. Remote activation uses the exact recording identity and the native playback route, with the existing held-item menu. [Stock webOS reference](https://github.com/DanielSeim/jellynative/actions/runs/50809832935) captured a real in-progress recording on this configured shelf. The initial native proof exposed the catalogue placeholder source ID and a `NoCompatibleStream` refusal. The active recording now uses the growing-stream transport policy and the server chooses its authoritative source without the placeholder ID. Channel number controls remain limited to actual tuner channels. [Native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50817191906) verified the saved section after restart, selected the exact real in-progress recording, negotiated actual MPEG-TS remux with H.264 and AAC copied, and advanced the native video to three seconds. Physical playback and television remote acceptance remain pending.

### Stock television typography

The official Jellyfin Web 10.11.11 LG NativeShell in [reference 50810223882](https://github.com/DanielSeim/jellynative/actions/runs/50810223882) requested Arial, Helvetica, sans-serif on Home, Movies, details and Display. Chromium's platform-font inspection identified Liberation Sans, while the only downloaded webfont was Material Icons. [Reference asset proof 50811678017](https://github.com/DanielSeim/jellynative/actions/runs/50811678017) captured the exact unmodified regular and bold files from Ubuntu fonts-liberation 1:2.1.5-3build1. Their SHA-256 values are pinned by the package validator and their SIL OFL 1.1 copyright is included in the notices. Native text uses these fonts for complete strings covered by the existing UI repertoire. The original Inter, Noto CJK and television fallback chain remains available for other text, with the mixed-script baseline aligned to the stock face. Subtitle fonts retain their existing files and renderer. [Native proof 50816433728](https://github.com/DanielSeim/jellynative/actions/runs/50816433728) verified both actual font faces loaded on the signed native simulator and captured Home, Movies, details and Display. Native My Media ink measured 203.5 logical pixels against 207 in the official browser after the section heading changed from 46 to 48 pixels. The single-run same-machine build benchmark observed no-op 0.1s before/after and leaf rebuild 83.0s before versus 84.4s after. Physical LG font rasterization and visual acceptance remain pending.

### Stock account-scoped detail theme media

Display stages Theme Songs and Theme Videos with the other account-local choices and writes them only on Save. Both default to disabled. A signed detail lookup requests inherited theme media from Jellyfin, validates its owner and item identities, and gives theme videos precedence when both types are enabled. Songs use the existing original native music queue without opening the fullscreen player automatically. Entering the Player explicitly adopts that queue. Moving away retires only automatically owned media. The viewer's own music queue, ordinary video playback and group playback retain priority. Theme videos use the native direct-play preview lifecycle, including its admission budget, device breaker and no ordinary watch-state reports. Unsupported video sources remain unavailable instead of starting an ordinary title. The detail chrome stays visible above the preview and Back returns directly to the prior page.

[Official webOS reference](https://github.com/DanielSeim/jellynative/actions/runs/50816440034) verified both saved switches, inherited theme song advancement and video precedence. [Native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50832152401) verified discard before Save, original theme song progress, the exact theme video advancing on the detail page, retirement on Home and the continued native playback of a viewer-created 63-track music queue with both switches enabled. Controlled synthetic replays keep theme media disabled and the three anchors were recaptured. The simulator's video clock sink verifies playback progress and foreground layout. The darkened physical background video plane, inherited parent continuity and the physical audio path still require acceptance.

### Fullscreen video track choices

The [stock LG NativeShell reference](https://github.com/DanielSeim/jellynative/actions/runs/50824619622) and [signed native proof](https://github.com/DanielSeim/jellynative/actions/runs/50837534965) verify the fullscreen Audio and Subtitles sheets. The native root uses the server DisplayTitle in source order, centered 77px rows, the top-left Back arrow, and checked selection. Actual German audio and subtitle choices advance the native video session. The measured stock labels use 27 logical pixels; native uses the hint-safe 28px body rung to pass the ARM fallback font audit. The native primary subtitle sheet also retains Timing, Style and Download subtitles. The secondary selector is available when the primary is an eligible external or embedded text track advertised for server extraction. Exact on-device typography and composition remain open.

### Fullscreen video settings choices

The [stock reference](https://github.com/DanielSeim/jellynative/actions/runs/50824619622) and [native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50837539303) verified the fullscreen settings interaction, Quality selector, actual Subtitle Offset timing handoff and advancing server-transcoded video after lowering quality. Playback Info opens the viewer-facing information overlay. The engineering diagnostics retain their own route. The native Aspect Ratio selector also has the RC14 B4 device evidence described below. Playback Speed is tracked separately. The 2026-12-22 B4 firmware investigation verified ARM EABI5 libplayerAPIs build ID `8f5348883a0f09c030aaa2e55907175fa450b78d` (SHA-256 `61101a4d148ae38187aea6c46b0fe192646d4ec81001ed8829c43ff16598f1b5`). Its exported StarfishMediaAPIs::SetPlayRate accepts JSON with a boolean `audioOutput` and floating-point `playRate`, checks that both values exist and that the rate is in the inclusive range -128 to 128, and dispatches to a virtual playback implementation. The exact SDL2 firmware build ID `1a87b404cf9b9a00460a9fecf1791ad763adabed` exports SDL_webOSExportedSetCropRegion. These static observations do not establish which rates work in BUFFERSTREAM, pitch behavior or actual crop composition.

### Source-relative video bitrate choices

The stock Jellyfin playback quality options are generated from the actual selected source video bitrate and codec: Auto, the lowest fixed limit above the adjusted source and all lower limits, with the upstream HEVC, AV1 and VP9 allowance. All fourteen fixed limits from 120 Mbps to 420 kbps are represented by stable persisted values. Older native quality settings retain their existing resolution and bitrate until the viewer selects a stock limit. The current account network limit still bounds the requested route. [Signed native proof 50839379517](https://github.com/DanielSeim/jellynative/actions/runs/50839379517) verified the same five entries as [stock reference 50824619622](https://github.com/DanielSeim/jellynative/actions/runs/50824619622) and advancing playback with the actual signed server reporting a 420000 bit/s transcode. The television rendering and playback of those exact routes remain pending.

### Stock video Repeat Mode

The [official television reference 50840520244](https://github.com/DanielSeim/jellynative/actions/runs/50840520244) measured the three fullscreen choices Repeat all, Repeat one and None, in that order. The native video queue retains its signed viewer and initial occurrence across automatic handoffs. Repeat One starts the current occurrence from zero after EOS, retires the prior session and retains the selected tracks. Repeat All follows the actual queue order and wraps to the initial occurrence once the queue is exhausted. A new play resets the mode. The server receives the actual mode through native playback reports, and a SyncPlay member sends the group command and displays the returned group mode. [Signed native proof 50844521329](https://github.com/DanielSeim/jellynative/actions/runs/50844521329) verified actual completed-video reports, Repeat One restart, Repeat All advancement and wrap across the two-movie explicit queue, and the fresh-play reset. The server publishes a fresh PlayQueue update without changing the current occurrence identifier on Repeat One. The native group owner now reloads that occurrence, sends a fresh readiness report, rejects stale commands and sends Stop at the final Repeat None EOS. [Two-client signed video proof 50871014491](https://github.com/DanielSeim/jellynative/actions/runs/50871014491) separately verified Repeat One restart, Repeat All advancement and wrap, and both clients leaving the player on the final nonrepeating EOS. Ordinary signed episode playback also retains the selected series suffix. Real television EOS still requires separate acceptance.

### Stock video Playback Info

[Official LG NativeShell reference 50846434561](https://github.com/DanielSeim/jellynative/actions/runs/50846434561) captured the direct and converted information panels at the 40.5 × 108 logical origin, with a translucent dark background and approximately 22px row pitch. The native overlay uses the existing 17px hint-safe font rung, the actual native player name and playback route, the exact signed original source and the actual conversion data only from the matching viewer, device, item, source and playback session. A bounded metadata worker runs only while the panel is open. The ordinary playback path pays no extra requests. The Auto quality readout follows the active direct or converted route. [Signed native proof 50857539654](https://github.com/DanielSeim/jellynative/actions/runs/50857539654) verified ten original-media information rows and five actual server conversion rows, including a signed 420000 bit/s transcode. Native cumulative dropped and corrupted frame counters currently display an explicit unavailable value. Exact physical video-plane composition and counters, and group-specific information, remain pending.

### Stock secondary subtitle playback

[Official LG NativeShell reference 50849886951](https://github.com/DanielSeim/jellynative/actions/runs/50849886951) verified the fullscreen Off and external source-order choices, simultaneous English and German captions stacked at the same edge with about 115.5 logical pixels between their positions, and primary Off retiring both. Native binds its secondary file request to the exact signed viewer, item, source and stream. A second libass renderer is created lazily and independently of the primary renderer. It shares the existing subtitle style and timing settings and shifts its actual caption regions clear of the primary. Selecting primary Off or an ineligible primary retires the secondary selection. [Signed native proof 50857550023](https://github.com/DanielSeim/jellynative/actions/runs/50857550023) verified the genuine simultaneous native raster regions, secondary Off, primary Off and pointer navigation back to the video. Non-ASS/SSA text pairs are implemented for external files and embedded text sources which the server advertises for extraction. Exact subtitle typography, physical video-plane composition and resource measurements on webOS remain open.

### Stock video favorite and end time

The [official television reference 50824619622](https://github.com/DanielSeim/jellynative/actions/runs/50824619622) measured the heart at x1417.8 and the native transport now reuses the loaded signed leaf's favorite state. A pointer hit and remote activation share the existing account-bound acknowledged favorite mutation. No optimistic state is published before its server receipt. The localized estimated end time replaces the legacy Info pill on signed video playback; the stock Playback Info overlay remains in Settings, and chaptered playback uses the dedicated stock chapter controls described below. The caption and heart silhouettes use the licensed Material icons from the pinned upstream assets. [Native signed proof 50858907120](https://github.com/DanielSeim/jellynative/actions/runs/50858907120) verified both favorite mutations for the exact regular fixture viewer and captured the end-time label and red heart. Physical video composition remains pending.

### Stock video chapter controls

[Official LG NativeShell reference 50859838291](https://github.com/DanielSeim/jellynative/actions/runs/50859838291) verified embedded chapter starts at 0, 14 and 28 seconds and actual next/previous navigation to 14, 28, 14 and 0. The left controls move by 98.25 logical pixels when the chapter buttons appear; the native seek rail shows chapter marks and the estimated end time remains visible. Both focus traversal and pointer registration use the drawn control geometry. The signed queue owns exact occurrence indices for manual previous and next, including repeated item ids and chapter-boundary handoffs. [Native signed proof 50864794448](https://github.com/DanielSeim/jellynative/actions/runs/50864794448) verified the four paused positions and both directions across a two-movie queue using the actual server. The acceptance clip uses one-second keyframe spacing. Long-GOP seek accuracy, queue-dependent placement refinements and physical video composition remain separate work.

### Native video-plane controls awaiting device verification

The [pinned webOS firmware symbol inventory](https://github.com/webosbrew/dev-toolbox-cli/releases/tag/v20260731-e1bb0c0) contains `StarfishMediaAPIs::SetPlayRate(char const*)` in all fourteen sampled player libraries. The [webOS userland header](https://www.webosbrew.org/webos-userland/d3/dda/StarfishMediaAPIs_8h_source.html) declares a Boolean result. The inventory also contains `SDL_webOSExportedSetCropRegion` in all seven sampled libraries with the exported-window interface and `AcbAPI_setCustomDisplayWindow` in the five sampled ACB libraries. The existing exported-window placement has successful on-device evidence for the ordinary video geometry. Crop, stretch and rate still need the exact runtime ABI, argument contract, native acceptance, synchronized audio clock and physical composition. The exported-window aspect selector uses the optional SDL crop extension and publishes the selected mode only after native acceptance. Auto fits the display aspect (including pixel aspect ratio), Zoom center-crops coded pixels and Stretch fills the panel. Other firmware retains ordinary placement. The [RC14 B4 device record](jellynative-install.md#release-candidate-rc14) verifies native Auto, Zoom and Stretch on 4:3 and 2.4:1 sources, paused-frame preservation, Zoom across a paused forward seek and reset on fresh playback. Physical composition on other firmware, rate controls and older ACB crop support remain pending. RC15 used the exact B4's accepted native rate verb for 150%, but actual presentation stalled at 32.792 seconds for over 38 seconds. A native seek restored the picture and normal 1x advancement; the initial approach does not satisfy the rate-control contract. See the [RC15 device record](jellynative-install.md#rc15-native-playback-rate-experiment). RC16 moved the rate transition into the existing direct NativeSeek discontinuity, immediately after native Seek and before feeding the landed keyframe. The [RC16 B4 record](jellynative-install.md#rc16-native-rate-discontinuity-probe) verifies actual advancing native position at all stock rates, pause/resume and fallback to normal after a full decoder reload. The rate guard compares the advancing native clock to the requested rate over a bounded uninterrupted interval and requests a normal-speed seek on mismatch. The direct video rate is restored to normal before entering SyncPlay; the user can then select the group again.

### Paired embedded and external text

[Official LG NativeShell reference 50863906553](https://github.com/DanielSeim/jellynative/actions/runs/50863906553) verified that an extracted French embedded text subtitle can be paired with an English external primary and that the same embedded source can be the primary with a German external secondary. Jellyfin 10.11.11 [advertises the extraction capability](https://github.com/jellyfin/jellyfin/blob/v10.11.11/Emby.Server.Implementations/Library/MediaSourceManager.cs#L112-L150) on media streams. The native secondary selector reads that capability, validates both current stream identities and the signed negotiated source, and requests SubRip from the same server. An embedded primary still uses the existing native demuxer and text renderer. [Signed native proof 50866006402](https://github.com/DanielSeim/jellynative/actions/runs/50866006402) verified simultaneous native raster regions with both directions and the embedded French subtitle visible in the captured native composition. Primary Off retires the secondary. Hardware glyph and video-plane composition remain pending.


### Stock queue-dependent video transport and signed session queue reports

The [official LG reference 50866209136](https://github.com/DanielSeim/jellynative/actions/runs/50866209136) measured the left skip-track pair and the right settings-anchor geometry with both track-choice buttons present and with neither present. The native footer uses the exact loaded signed item's audio and subtitle choices and its current queue. A shared rectangle function drives both rendering and hit registration. The skip-track pair remains present at queue boundaries, and the chapter pair uses the same measured pitch when applicable. [Native signed proof 50878600460](https://github.com/DanielSeim/jellynative/actions/runs/50878600460) verified both visible layouts, the exact manual queue transitions and the regular viewer's relocated favorite action.

The playback reporter projects the retained ordered video queue, the selected occurrence and the server's signed item identifiers under the existing timeline generation and stop fence. Explicit queues preserve distinct repeated occurrences, ordinary single plays replace the previous queue, and group playback reports the server's actual occurrence identifiers. [Native signed proof 50878605170](https://github.com/DanielSeim/jellynative/actions/runs/50878605170) read this exact ordered queue from the real Jellyfin session and verified the selected occurrence in both directions and single-item replacement. Starting an ordinary episode now captures the complete signed series suffix through validated `StartItemId` pages and keeps that order across its subsequent transitions. A failed capture uses only the bounded selected-and-following fallback. [Official stock reference 50880859747](https://github.com/DanielSeim/jellynative/actions/runs/50880859747) played episode two and reported exactly episodes two and three, then wrapped to episode two in Repeat All. The [native regression baseline 50889482918](https://github.com/DanielSeim/jellynative/actions/runs/50889482918) reported all three episodes; the [corrected native proof 50890941626](https://github.com/DanielSeim/jellynative/actions/runs/50890941626) verified the exact two-episode suffix, selected occurrence, remote Repeat All selection, natural advance and wrap to episode two with the same signed queue. The ordinary account autoplay setting still governs automatic next-episode handoffs.

### Stock video directional focus and SyncPlay header

The [official LG reference 50876176671](https://github.com/DanielSeim/jellynative/actions/runs/50876176671) measured the directional chain from Play to Fast-forward and Next, Up to the slider and Back, Right to SyncPlay, and Down to the slider. It captured the signed group-selection screen and successful server group creation. The headless reference did not expose the member menu after creation. The native signed footer follows the same directional order with the full set of actual transport controls. The header opens the existing native group picker for the permitted account. [Native signed proof 50876026120](https://github.com/DanielSeim/jellynative/actions/runs/50876026120) verified that full directional chain, actual group creation from paused video, preservation of its two-movie queue and pause, a member menu opened by the pointer and Leave. Physical remote and video-plane acceptance remain pending.

### Original music session reports and stock fullscreen controls

The original audio queue now assigns distinct persistent local occurrence identities. Reordering, appending, inserting and clearing preserve the currently decoded occurrence. Server-supplied group occurrences are projected verbatim. The reporting worker captures the ordered signed queue and actual Repeat, Shuffle and seekability at the start and on changes. Queue data is generated only for a new revision or mode and is marshalled on the existing reporting worker without waiting in PCM output. [Native signed FLAC proof 50878372271](https://github.com/DanielSeim/jellynative/actions/runs/50878372271) read all 63 entries from the actual Jellyfin session, verified both repeat modes, shuffle and pause, then confirmed that Clear queue retained the exact same occurrence.

The [official LG reference 50879040692](https://github.com/DanielSeim/jellynative/actions/runs/50879040692) measured the stock 45.08px regular Material glyphs, 90.16px circular play/pause glyph, 1.3 focus enlargement, 80% white idle ink, the separate Repeat One glyph and the signed group and Player header controls. The native music player uses the measured icon assets and shared focus and pointer geometry. Its own Player shortcut keeps the current page and queue. [Native signed proof 50879902592](https://github.com/DanielSeim/jellynative/actions/runs/50879902592) verified Repeat One, Shuffle, the Player shortcut, group creation during paused original FLAC with all 63 occurrences retained, the group member menu and Leave. The host simulator verifies original audio delivery and native controls. Physical LG text rasterization, audio output, and group timing acceptance remain pending.

### Administrator metadata refresh

The [official stock reference 50898914492](https://github.com/DanielSeim/jellynative/actions/runs/50898914492) measured the fullscreen form, the three stock modes, the conditional image and trickplay replacement controls, and an actual server-accepted file scan. The native form uses the shared TV select and checkbox primitives and binds the menu to the current signed administrator. Submission rechecks the exact viewer policy, server binding and movie or episode identity; it queues a single request to the signed server and reports acceptance only after the actual HTTP response. Scan sends the default metadata and image modes, while the two full modes independently control image and trickplay replacement. Replace All also requests metadata replacement. The [native signed proof 50903181259](https://github.com/DanielSeim/jellynative/actions/runs/50903181259) verified that the ordinary viewer could not reach the action and that the administrator received actual 204 responses for the selected movie with the exact missing-metadata and default-scan parameters. The other stock administration editors and physical television interaction remain pending.

### Administrator subtitle editor

The [official stock reference 50907356132](https://github.com/DanielSeim/jellynative/actions/runs/50907356132) captured the fullscreen subtitle editor, its local subtitle rows and the exact confirmation and successful server deletion of one generated external subtitle. The native editor uses the signed subtitle provider and readback pipeline. Deletion requires current administrator policy, a matching signed item and selected media source, and one unambiguous external subtitle with the exact current index and file path. After a successful server response, the native editor reads the source until the selected path has disappeared and remaps surviving external choices using their sidecar identities. [Native signed proof 50909606421](https://github.com/DanielSeim/jellynative/actions/runs/50909606421) verified the permission-gated menu, cancellation without mutation, an actual 204 for the exact generated external subtitle, preservation of the other sidecar and successful signed subtitle provider search. The native local-device upload action awaits a verified rootless file-provider interface. Physical television rendering and remote acceptance remain pending.

### Administrator metadata editor

The [official stock TV reference](https://github.com/DanielSeim/jellynative/actions/runs/50911627121) captured the fullscreen form, and [the stock signed save](https://github.com/DanielSeim/jellynative/actions/runs/50912232126) verified actual title, overview, tagline and production-year persistence. The native form reads the exact signed movie or episode and administrator editor options. The remote and native keyboard edit a local draft, including dynamic external IDs, genres, people, studios, tags, ratings, dates and provider settings. Save rechecks the signed administrator and item, merges only changed fields against the current metadata DTO, rejects a differing concurrent value, sends one update, and verifies the requested values by reading the actual item again. It reports uncertainty when the server does not confirm the changes. The [native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50921135350) verified ordinary-viewer exclusion, discard without a metadata update, one exact HTTP 204 save and server readback of all four generated changes with unrelated metadata preserved. It also reproduced and corrected the earlier missing remote OK delivery in metadata, refresh and subtitle controls. Physical LG keyboard/rendering acceptance is pending.

The metadata form header offers the six measured stock More actions: Delete media, Edit images, Edit subtitles, Identify, Media Info and Refresh metadata. The existing permission-gated signed actions bind to the exact underlying detail item; the shared deletion confirmation returns to the library after acknowledgment. Cancellation preserves a staged parent draft, while a confirmed nested administrative mutation reloads the editor. [Official stock reference](https://github.com/DanielSeim/jellynative/actions/runs/50924653238) measured the menu and verified draft preservation. [Native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50929251400) demonstrated both draft save after child cancellation and reload after actual backdrop deletion, ordinary-viewer exclusion and exact confirmed media deletion with HTTP 204 and library return.

### Administrator artwork editor

The [official stock TV proof](https://github.com/DanielSeim/jellynative/actions/runs/50917321331) measured the original image cards and action sheet and verified an actual swap and deletion of generated backdrops. The native editor loads the current movie or episode images and provider list after rechecking signed administrator access. Image deletion or backdrop reordering requires the exact current item, image type, index, tag and path, and verifies the resulting ordered tags with a fresh server read. Remote image search uses the signed server provider, type, language and page parameters; selecting a result rechecks the server-provided URL and submits the actual download request. Public HTTPS provider previews use the bounded artwork transport without signed Jellyfin credentials. The [native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50921395624) confirmed that an ordinary viewer cannot open the editor, two exact generated backdrops were reordered and one deleted with the appropriate HTTP 204 responses and server readback, and the real remote-image query returned HTTP 200. The [extended native proof](https://github.com/DanielSeim/jellynative/actions/runs/50924297713) selected a separately generated provider response and verified that the actual official RemoteImages/Download endpoint returned HTTP 204 and that both the surviving and new backdrop appeared on server readback. A live external-provider match and native rootless local file upload remain unverified. Physical display acceptance remains pending.

### Administrator movie identification

The [official stock TV proof](https://github.com/DanielSeim/jellynative/actions/runs/50918997867) measured the Identify form and submitted the exact movie ID with generated name and year to the official server. The native form reads the signed item path and external ID choices, requires a name or provider ID, submits the actual signed search, retains the exact returned result and offers an explicit replace-existing-images choice. Apply rechecks the signed item and administrator and sends the selected unmodified result; readback must confirm the returned provider IDs. The pinned server exposes the Movie remote lookup endpoint but has no corresponding Episode endpoint. [Native signed proof](https://github.com/DanielSeim/jellynative/actions/runs/50923790088) verified ordinary-viewer exclusion and the same genuine server search with zero results. A separate generated provider response exercised native selection and replacement-images disabled, the actual official Apply endpoint returned 204, and the real server readback confirmed the exact generated provider ID. A match from a live external provider was not exercised. Physical keyboard, rendering and remote acceptance remain pending.
