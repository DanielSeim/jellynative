# Replay fixtures

A directory here is one RECORDING (restructure spec §5.3): `manifest.json` (the header) and
`rec-NNNN.jsonl` segments, taken on the simulator against `tests/mock_pms.py` by arming
`nativejelly-rec`. They are regression assertions pinned to the build lineage that recorded them
(§5.5): `tools/nativejelly-rec diff` compares two, `tools/nativejelly-rec check` verifies one against
`ALPHABET.json`, and `tests/test_harness.py` checks their schema and closed vocabulary on every
`make check`. **`make check-replay` builds the macOS simulator and executes every committed
recording in both Targets and Resolve modes.** The same driver (`tests/replay_fixtures.py`) gates
the Linux Simulator CI job under Xvfb in an isolated network namespace and retains each run's logs.
It requires a successful process exit, exactly one clean summary, every difference counter zero,
and frame/grade counts matching the complete committed ledger. Missing manifests or segments,
refused fixtures, timeouts, and incomplete replay all fail; no fixture is quarantined or skipped.
The renderer-backed replay gate is separate from the pure host suite: `make check` tests its
strict result parser, but does not launch the simulator.

Controlled bootstrap accepts **Home**, **Settings**, and the typed synthetic
**12-filmography-detail-return** content domain. `tests/focusfp.sh --rec --only 12` asks the
current simulator for Flow 12's complete typed synthetic initial input before boot, using the
same contract as replay restoration. It remains synthetic: it does not seed an auth file or patch
a recorded identifier.
`tests/controlled_bootstrap.py --sim <built-simulator>` exercises normal Home, recording, fresh
and contrasting-ambient replay with outbound IO denied, malformed-input refusals, and a
supported-effect discriminator. Its private recording must pass `tools/nativejelly-rec check`
before `import`/`rerecord`; a live-mock focus smoke alone is not replay acceptance.

The hash includes `AppFrameV4{route,overlay,focus,tree,session,consent,initial}`: the press machine, the route/overlay words and the
focus fingerprint from phase 2, plus — since phase 5b — `tree`, which is `Dispatcher::state_hash`
(every live container instance's `LogicalState`, the tree's shape and surface phases, saved entry
arguments and return memory even after eviction, the engine's focus and the queue depth), plus
the Session owner's cached logical digest and the typed initial-input digest. Recording and
replay use the same frame-tail composition. Private initialization and complete effect payloads
can contain credentials; only their digests enter shareable probes. Synthetic construction,
not alphabet membership alone, establishes fixture provenance.

Controlled replay supplies Home/Browse results through the production dispatcher and supplies
Flow 12 Detail/Person results at their original store consumers. It binds the recorded Client
explicitly and denies resource execution and data transport. Account, playback, and every other
unlisted domain remain unsupported and fail closed before IO. Product replay has two explicit
modes: Targets substitutes each recorded Focus/Hit resolution before dependent effects, while
Resolve runs the current engine/map and grades every resolution pointwise before continuing.

Person's provider requests use the captured authority throughout controlled recording and replay.
Ambient session-cache recovery cannot retire those requests or introduce unrecorded retries.

The TV's startup WILL/DID foreground notifications are recorded and replayed through the
navigation owner. Recorded notifications cannot restore native playback, change network grants,
or authorize drawing into a physically backgrounded window. During replay the real compositor
still owns window activation, while live keys and FIFO commands cannot join the recorded input
stream. A real background/quit event interrupts replay; recorded background lifecycle remains
unsupported.

Page-capture GPU readiness is also a recorded input, sampled before dispatch. Replay supplies
that observation to the ordinary motion and presentation gates, then computes and grades the
final present decision. Faster GPU completion cannot introduce extra presents or advance a held
transition early. Missing, duplicate, late or unconsumed readiness fails closed; the independent
physical window gate still blocks drawing while backgrounded. Recordings predating this input
are refused at the product shape boundary and must be recorded afresh.

The same pre-dispatch record carries **text readiness** (`CaptureReadinessV2`, the capture row's
`text` field): whether recorded text is still warming. A presented surface stays held at appear 0
while it is (`text::surface_text_pending`, bounded by `SURFACE_TEXT_HOLD_MAX_MS`), and the queue
drains under a wall-clock budget, so a slower CPU held the panel shut for more frames and turned
it `Open` later. Before it was recorded, Flow 12's Filmography modal opened on frame 78 instead of
the recorded 76 on GitHub's macOS runners and on a Mac's efficiency cores (`taskpolicy -c
background`), with every named difference counter at zero and only `diverged=2`. Replay now
supplies the recorded answer; the live queue still drains, which changes only what is drawn.

The admission contract also records each synchronous worker-spawn answer with its full request
identity and frame ordering. A refused attempt stays refused during replay, including its normal
retry/backoff; it is not turned into an admitted worker or an asynchronous failure. Natural
recording reads/mints inputs without saving or migrating credentials until validated capture
and recorder attachment. Writer write/rotation/final-flush failures fail application success.
The reader budgets decoded allocations as well as source bytes; the 64 MiB source cap alone is
not a memory bound. Confirmed local erasure retires this App's writer before sweeping its owned
recording/init/control namespace, never the arbitrary target named by `nativejelly-recplay`.

Historically, the phase-11 driver still fetched live but constrained the frame a result was
observed on (`rust-modules/machine/src/landgate.rs`, spec §3.3 step 3). Every landing
SITE — Home's hubs and each legacy pump's mailbox take — consumes its mailbox through a schedule
of `(frame, arrivals)` pairs per store, taken from the recording's `land` records: an arrival
that is early WAITS for its frame, the frame a landing is due polls for a bounded moment, and one
that is late, unrecorded (`extra`) or never produced (`missing`) is reported and rides the
verdict as `land_diffs`.

The **anchors** include `1-boot-home-chip-grid`, `6-settings-family` (Privacy toggle and Legal
document navigation), and `12-filmography-detail-return` (the owned Filmography surface, a
library-matched credit opened in Detail, and both BACK steps). Phase 7 rerecorded the existing anchors
after an observed loader refusal and added the content-return anchor. **Phase 11 rerecorded all
three onto schema 2**, which carries the landing schedule above. **The product Resolve milestone
rerecorded them onto schema 3**, adding a typed, bit-exact Width/Cap/Line measurement table, one
final `fo` after all drains in each product frame, and ordered `rs` Focus/Hit observations.
A key missing from that table refuses the replay, with one exception: the text-prewarm walks
(`rec::speculative`), which lay out a page no frame is drawing yet so its glyphs are resident.
Their answers are recorded like any other. A key an older recording lacks inside such a walk
answers 0.0, and state, presents, effects and Focus/Hit are still graded on every frame. The
held-page walk measures Flow 12's focused cast caption, which that anchor never drew, because the
Person page is pushed before Detail's replacement capture.

**Card-settling migration (27 October 2026):** Library's single index-based shrink spring is
replaced by a counted sequence of identity-keyed released springs. The screen shape inventory
changes from `0xc8e2ec7cbaec7537` to `0x25225533d7b73f9f`; product `state_fp` changes from
`4072208413546603830` to `2275743306554654546` within schema 3. All three prior anchors were
observed refused and captured afresh through the typed synthetic initializer and mock server,
then replaced using `tools/nativejelly-rec rerecord`, preserving their anchor flags. No state
hashes or manifests were hand-migrated. Home uses the ordinary Xvfb capture; Settings and Flow 12
use the existing Linux host software pacing (`WSL_DISTRO_NAME=synthetic-recording`,
`SDL_VIDEODRIVER=x11`) to hold recording at 60 Hz. Unpaced captures of those longer flows exceeded
the reader's decoded-data budget and were discarded; its limits are unchanged.

**Earlier migration:** Home, Settings, and Flow 12 Filmography anchors are accepted
controlled-replay coverage. Flow 12 has typed initial state, exact synchronous admissions,
recorded content results, and denied resource execution. This bounded support does not imply
all-domain acceptance. Editing manifest fingerprints or state hashes is never a replacement for
rerecording. The D1 results below describe that earlier build, not current all-domain acceptance.

**Historical Phase 12 (D1) rerecorded all three again**, and it is the cleanest example of what `rerecord` is
for: `enum Route` was folded into `AppArg`, so `ARG_SHAPE` lost its nested `Legacy:Route{…}` and
gained the seven page names flat — `state_fp` moved from `0x2ee80fef41949b4b` to
`0x489bbd488180e355` — while `LogicalState::write` still emits exactly the bytes it did before, so
NO recorded frame hash changed. The committed artifacts could not be loaded at all
(`replay: REFUSED — state shape 0x2ee80fef41949b4b recorded, 0x489bbd488180e355 here`, all three),
which is the machine-checkable condition `rerecord` verifies for itself; nothing was accepted,
because nothing could be compared. All three anchors were subsequently re-recorded against the current state shape
`10372147871357755035` (`0x8ff14588f61a5e9b`). The plaintext-consent initial
fields moved the declared census to `ControlledHomeInitV5` / `SessionInitV4`; all three
anchors were freshly recorded after the old inputs were observed being refused. The library-type
and compact-row change in #258 subsequently moved the screen census; all three anchors were
recorded again on that combined shape and replayed in both modes with every difference counter
at zero. The `CaptureReadinessV1` input subsequently moved the product wire shape; all three
anchors were freshly recorded again, and both modes graded every frame with every difference
counter at zero. `CaptureReadinessV2` (text readiness, above) moved it again, and all three
anchors were recorded afresh after the old ones were observed being refused. The controlled
effect encoder now covers preview
start/stop/transport/seek, item-menu requests, and every content-panel payload with exhaustive
matches. Replay regenerates those typed requests and compares their complete JSON payloads;
it does not decode recorded effects into executable requests. Full playback remains outside
this controlled domain. Flow 12 also waits for the initial Home root to mount before opening
Detail, so a cold renderer taking longer than the 500 ms scenario delay cannot discard the
Detail request. Fixture 12's quarantine is removed. Clean replay summaries require
`input_diffs=0 effect_diffs=0 focus_diffs=0 hit_diffs=0` as well as zero state, presentation,
result, and landing diffs.

Flow 12's own history is worth keeping, because it is what the schedule was built for. Its phase-7
recording was taken while `nativejelly-detail` loaded the page with a BLOCKING fetch on the SDL
thread; phase 11 made that boot arm asynchronous, so the recording no longer described the build
and the replay diverged on frames 31 and 32 — both recorded `0xd9d6d1334cf4d698`, both replayed
`0xbb2179d70158cf9b` — before re-converging. A recording taken under the async arm could not be
committed in its place: the landing then arrived ~5 ms after boot, the frame it landed on differed
between the recording and every replay, and 927 of 928 frames diverged (three runs of three). The
anchor could not be rebaselined and a stable re-recording needed the gate first. Controlled Flow
12 capture records the typed offline policy and failed provider replies without a WAN call;
replay supplies those replies and admissions with the mock off and resource execution denied. The
trigger remains part of the synthetic initial contract, not a dependency on a timely external 401.

Take the census from this directory's listing. An anchor refuses `--rebaseline` (below); when a
change instead bumps the recorded state SHAPE (`schema` or `state_fp` — 5b's `tree:u64` term did
exactly this), the old fixture cannot even be LOADED, so `tools/nativejelly-rec rerecord <dir> <name>`
is the verb: it verifies the shape actually moved and replaces the fixture, anchor flag preserved.

**Nothing here may carry a household byte.** The mock server's names are `s[0-9a-f]{8}`; every
other string a recording holds is a protocol constant named in `ALPHABET.json`. A recording taken
against a REAL server lives in `nativejelly-recordings/` (gitignored, refused by the outbound guard) and
never comes here. A fixture whose `manifest.json` carries `"anchor": true` refuses `--rebaseline`
(a behaviour-change replacement, evidenced by a divergence record); `rerecord`, above, is the
shape-bump escape an anchor does not refuse.

The playback-settings change (#217) adds the two Settings page arguments and their logical
state to the screen census. The prior anchors were observed being refused, then all three were
freshly recorded against shape `13142456728797643905` and passed Targets and Resolve with zero
difference counters. Account/preference I/O remains outside the controlled replay domain: typed
preference effects are rejected by the bridge before capture, worker admission, or persistence.

Localization adds the captured language preference to the controlled initial input
(`ControlledHomeInitV6` / `SessionInitV5`); controlled System resolves to en-US with a 24-hour
clock whatever the host's `LANG`. The #217 anchors were observed being refused on that shape, then
all three were freshly recorded against shape `14389175148146224086` and passed Targets and
Resolve with zero difference counters. The recorded text differs where the change meant it to:
Settings gains the Language destination, the Filmography count is measured as it wraps, and
Detail's release date is the locale's short numeric date (`3/14/2011`, no longer `14 Mar 2011`).

The collection page (#205) adds `AppArg`'s Collection argument, its page memory and the
Collection screen's logical state to the screen census. The prior anchors were observed being
refused (`replay: REFUSED — invalid or incompatible recording`, all three, both modes), then all
three were re-recorded with `tools/nativejelly-rec rerecord` against shape `7683106202277674285`
and passed Targets and Resolve with zero difference counters.

The Library's Collections type (#205) moves both halves of the census: `PmsMovie` gains
`child_count` (the hubs record and initial state), and the Library's TYPE transaction and layout
change shape (`LibraryType{code:u32}`, `LibraryLayout{…empty:bool…}`). The prior anchors were
observed being refused (`replay: REFUSED — invalid or incompatible recording`, all three, both
modes), then all three were re-recorded with `tools/nativejelly-rec rerecord` against shape
`5354288741423994209` and passed Targets and Resolve with zero difference counters.

The linked collection shelves on Home and the Library (#205) give a Library section-hub shelf an
optional heading group, which moves the screen census. The prior anchors were observed being
refused (`replay: REFUSED — invalid or incompatible recording`, all three, both modes), then all
three were re-recorded with `tools/nativejelly-rec rerecord` against shape `2955617958233795258`
and passed Targets and Resolve with zero difference counters.

The detail page's collection shelf (#205) adds an eighth Detail section slot
(`SectionId::Collections`), its remembered column and the `CollectionMember` identity to the page
memory, which moves the screen census again. The anchors recorded against `2955617958233795258`
were observed being refused (`replay: REFUSED — invalid or incompatible recording`, all three,
both modes), then all three were re-recorded with `tools/nativejelly-rec rerecord` against shape
`12050413345652660670` and passed Targets and Resolve with zero difference counters.

Merging the collections work into the localization branch combines both census moves: the
captured language preference with the collection page, the Library's Collections type, linked
shelf headings and the detail collection shelf. The anchors recorded against
`12050413345652660670` were observed being refused (`replay: REFUSED — invalid or incompatible
recording`, all three, both modes), then all three were re-recorded with `tools/nativejelly-rec
rerecord` against shape `12097267434420408384` and passed Targets and Resolve with zero difference
counters. The closed alphabet gains the Settings root's shortened crash-report sub-line
("Your crash report identifier and how to have reports deleted."), which the fit-to-slot
translation pass introduced and the Settings recording now measures.

The linked heading's member count (#205) gives a Home shelf and a hub row the hub's `totalSize`,
carried by both the hubs record (`HubsResultV1`'s shelves) and the hubs initial state
(`HubsInitialV1`'s hub rows), so the recorded Home result is no longer byte-identical. Before the
two shape descriptors named the new field, the anchors loaded and diverged on that result
(`result_diffs=1 effect_diffs=1`, all three, both modes). Once they did, the anchors recorded
against `12097267434420408384` were observed being refused (`replay: REFUSED — invalid or
incompatible recording`, all three, both modes), then all three were re-recorded with
`tools/nativejelly-rec rerecord` against shape `10638452537178981056` and passed Targets and Resolve
with zero difference counters.

The UI fixes batch changed recorded behaviour without moving the shape, so neither verb applied:
an input `FocusMoved` now rides the immediate lane ahead of the frame's Tick (all three anchors:
the same effects reordered, and Home's state from its first key press on), and the About card
now measures its MORE mark at caption size to fade the synopsis under it (Flow 12 refused with
`replay measurement table miss`). Each divergence was attributed by replaying with that change
alone switched off (SAME, every counter zero). The owner approved re-anchoring on 2026-09-29: all
three were recorded afresh on shape `10638452537178981056`, imported with `tools/nativejelly-rec
import`, marked anchor again, and passed Targets and Resolve with zero difference counters. The
alphabet gains the mock's audio-enhancement codecs (`aac`, `hevc`) and the client-localized hub
titles (`Recently Added Movies`, `Recently Added TV`).

The navigation-frame-drops change (PR #312) also moved recorded behaviour without moving the
shape: `6-settings-family` and `12-filmography-detail-return` diverged at frames 77 and 76
respectively (all counters otherwise zero), while `1-boot-home-chip-grid` stayed SAME. Both
anchors present a held modal/panel, and the divergence was attributed by replaying with each of
the commit's two behaviour changes switched off individually. Gating focus stops to the visible
walk alone (`DrawFrame::records_stops`) left the divergence unchanged; disabling it instead made
`12-filmography-detail-return` diverge on a second frame, ruling it out. Reverting the held
surface's text-recording path — `PopoverMotion::tick` no longer extending its hold while
`nj_gfx::text::prewarm_pending()` is true, and the surface loop drawing every surface with
`Painter::root()` again — reproduced SAME with every counter at zero on both anchors. That is the
cause: the new hold extension changes how many frames a held Settings/Filmography surface stays at
appear 0 before ramping, which moves `PopoverMotion`'s own state on exactly the frame the anchor
recorded a modal opening. The owner approved re-anchoring on 2026-09-30 ("rerecord"): both were
recorded afresh on the unchanged shape `10638452537178981056` (schema 3) — old fixture removed,
`tools/nativejelly-rec import`, `anchor: true` restored by hand in each manifest.json, since an
anchor whose shape has not moved refuses both `rerecord` (shape unchanged) and `rebaseline`
(anchors always refuse it) — and passed Targets and Resolve with zero difference counters. The
closed alphabet did not move.

The Settings root reorder (Libraries, Playback, System, Unencrypted connections, Privacy, About)
moved recorded behaviour without moving the shape: the signed-out root is now Playback, Language,
Privacy, Legal, About, so `6-settings-family`'s scripted keys (`tests/focusfp.sh` flow 6) start
with two DOWNs to reach Privacy, and the new "About" section header entered the measurement
table (`ABOUT` joined the closed alphabet's literals). The anchor was recorded afresh on the
unchanged shape (`tools/nativejelly-rec import`, `anchor: true` restored by hand). Two of the four
fresh recordings diverged on replay by one to three frames at a timing-dependent frame; the one
committed replayed SAME in Targets and Resolve on three consecutive runs.

The *Back on Home* row (issue #29) moved recorded behaviour without moving the shape: the signed-out
root is now Playback, Language, Back on Home, Privacy, Legal, About, so flow 6 starts with three DOWNs
to reach Privacy, and the row's two strings entered the measurement table and the closed alphabet.
The old recording was observed being REFUSED (`replay measurement table miss`, both modes, macOS
Simulator CI), and the anchor was recorded afresh (`tools/nativejelly-rec import`, `anchor: true`
restored by hand). The other two anchors stayed SAME untouched.

The Settings-form keyed focus (`docs/settings-form.md` PR 2) changed the recorded STATE shape of
the Settings root on purpose: focus elements, the surface's `remembered` seats and `RootState.sel`
are now each row's `RowKey` (Playback 1, Language 4, Privacy 7, Legal 8, About 9) instead of its
table index, so the old `6-settings-family` recording was REFUSED at its first focus resolution
("impossible focus resolution"). The (schema, state_fp) shape itself did not move. The anchor was
recorded afresh (`tools/nativejelly-rec import`, `anchor: true` restored by hand); the first
recording replayed SAME in Targets and Resolve on three consecutive runs. The other two anchors
stayed SAME untouched.

The Settings form migration's third step (one navigation path; the picker is a stack page) moved
the screen census (`SCREEN_SHAPES_PIN`): the anchors recorded against `10638452537178981056` were
observed being refused (`replay: REFUSED — invalid or incompatible recording`, all three, both
modes), then all three were re-recorded with `tools/nativejelly-rec rerecord` against shape
`9770156787996859790` and passed Targets and Resolve with zero difference counters. The first
`12-filmography-detail-return` recording diverged on two frames in Targets mode on one of three
consecutive replays (the timing-sensitive held-surface frames noted above), so a second recording
was taken and committed; it replayed SAME in both modes on four consecutive runs.

The player sub-menus' second step (PR 2, rebuilt on #339's `TrackRow` forms: the Subtitles tab's page
stack) moved the screen census (`SCREEN_SHAPES_PIN`) on purpose: the player overlay's state shape now
carries the track menu's page path and each stacked page's return id. The anchors recorded against
`299197959872315368` were observed being refused (`replay: REFUSED — invalid or incompatible
recording`, all three), then all three were re-recorded with `tools/nativejelly-rec rerecord` against
shape `13647275923436478101` (`0xbd64dd25602c1e95`) and replayed SAME in both modes
(`tests/replay_fixtures.py`, three consecutive runs, and `tests/focusfp.sh --replay`/`--targets`/
`--resolve`) with zero difference counters. None of the three drives the player, so the recorded
frames differ only in the shape they carry.

The player sub-menus' fifth step (PR 5: More's Quality row becomes a page on the shared `PageStack`)
moved the screen census (`SCREEN_SHAPES_PIN`, `10952571532616655710` -> `8098562808894689397`) on
purpose: the player overlay's replay canon now carries More's page path, and the shape string gained
`|More:{depth,pages,key}`. The anchors recorded against shape `13647275923436478101` were observed
being refused (`replay: REFUSED — invalid or incompatible recording`, all three, both modes), then
all three were re-recorded with `tools/nativejelly-rec rerecord` against shape
`10119451143357529556` and replayed SAME in both modes (`tests/replay_fixtures.py`, three
consecutive runs) with zero difference counters. None of the three drives the player.

The Native Jelly rebrand (`a07eaeb`) edited the three anchors IN PLACE — its rename turned the
recorded dev-trigger names `plxnative-*` into `nativejelly-*` inside each manifest's hashed initial
input without re-recording, so `Initial::decode` refused every one (`initial hash mismatch`, the
host test `committed_replay_initials_remain_canonical_and_hash_bound`). The state shape had also
moved since (`10119451143357529556` -> `4072208413546603830`). They were observed being refused
(`replay: REFUSED — invalid or incompatible recording`, all three, both modes), then all three were
re-recorded with `tools/nativejelly-rec rerecord` against shape `4072208413546603830` and replayed
SAME in both modes (`tests/replay_fixtures.py`) with zero difference counters. These were recorded
and replayed on the Linux simulator (`--features hostsim`, Xvfb). The Linux Simulator CI job now
runs the same replay gate. The alphabet's six `PlxNative` interface literals were renamed to the
catalogue's current `Native Jelly` wording, and `Audio & Subtitles` and `Version`
(`browse.detail.tracks`, `browse.detail.version`) were added, all source-backed in `locales/en`.

**Continue Watching caption port (28 October 2026):** Home's anchor gains one Width entry
for the new `S2 · E2 · 32 min left` caption. Its bits came from the production TtfMeasure
in a fresh seed-1 controlled-Home recording; all nine shared measurements agreed bit for bit.
The entry sits beside the old caption's measurement at frame 492. All 10,364 original records
remain byte-for-byte unchanged when that one new line is removed: no manifest, state hash,
input, effect, result, landing, present, focus or hit expectation was rebaselined. The alphabet
adds this exact formatter output with its source, rather than a general metadata pattern.

The custom playlist page and its app route changed the capture fingerprint from
`14910502619651615639` to `1925559991872603357`. All three anchors were re-recorded
against the seed-1 mock server in the Linux simulator. The Home, Settings and Filmography
flows contain 48, 123 and 223 frames respectively.

The subtitle picker now records its language navigation, active media source and download
progress. Its capture fingerprint is `8056876293957506481`. All three anchors were re-recorded
against the seed-1 mock server in the Linux simulator. The Home, Settings and Filmography
flows contain 40, 83 and 183 frames respectively.

The Live TV routes and Others library tab moved the product state shape after the
subtitle picker recordings. The old anchors were rejected before the first frame
on macOS and Linux. All three anchors were recorded again against the seed-1
loopback mock in the Linux simulator with `tests/focusfp.sh --rec --only 1,6,12`
and imported with `tools/nativejelly-rec rerecord`. Their new fingerprint is
`5200941760072369630`. The synthetic input and the anchor flags are preserved.

The navigation sidebar adds a modal and a focus stop to the shared tab strip.
Its state shape moves the replay fingerprint to `7456800538087943052`.
All three anchors were rerecorded on the GitHub-hosted Linux simulator
against the seed-1 loopback mock. The anchor flags are preserved.

Home hub results now carry the keys of unanswered Jellyfin libraries, with their positions
among freshly projected shelves. The product replay fingerprint moves from
`7456800538087943052` to `4960967995982893606`. All three anchors were rerecorded on the GitHub-hosted
Linux simulator against the seed-1 loopback mock. The anchor flags are preserved.

The paginated Recently Added view adds a library-scoped route to the shared grid. The product
replay fingerprint moves from `4960967995982893606` to `1797776135968542303`. All three anchors were
rerecorded on the GitHub-hosted Linux simulator against the seed-1 loopback mock. The anchor
flags are preserved.

The viewer-bound Favorites grid changes the screen census from `333636627717740405` to
`12810588950232647188`. The three synthetic routes never open the Favorites grid. Their
manifest fingerprints were updated without editing recorded frames.

Music's Favorites and cross-library artist albums change the fingerprint from `12810588950232647188` to `17777924202264787397`.
The three synthetic routes never open Music. Their recorded frames are unchanged.

The Music queue viewport changes the fingerprint to `17075009591909690054`. The three committed
replays do not enter Music. Their recorded frames are unchanged.

Music category browsing now records independent artist queries, filter responses and result totals.
The state fingerprint changes from 2384383990139574171 to 15698341900403258232.
The old three anchors were refused before playback. All three were recorded again with
tests/focusfp.sh --rec --only 1,6,12 against the synthetic loopback server and imported with
tools/nativejelly-rec rerecord. Their original anchor flags are preserved.

Artist view selection changes the screen state fingerprint from 15698341900403258232
to 684367136285797783. All three synthetic anchors were freshly captured on the
Linux simulator against the loopback mock and imported with the rerecord command.
The original anchor flags and route inputs are preserved.

The native album detail records parent metadata and changes the combined state fingerprint from
14729001276682316769 to 5325085403643223929. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50580472296](https://github.com/DanielSeim/jellynative/actions/runs/50580472296)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Album favorite requests record pending and failed states and change the combined fingerprint from
5325085403643223929 to 9435174558238733198. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50580475376](https://github.com/DanielSeim/jellynative/actions/runs/50580475376)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Album context menu state and artist identity change the combined fingerprint from
9435174558238733198 to 14404778054474651139. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50582573526](https://github.com/DanielSeim/jellynative/actions/runs/50582573526)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Shared audio playlist detail metadata changes the combined fingerprint from
14404778054474651139 to 12612165622054445319. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50583379076](https://github.com/DanielSeim/jellynative/actions/runs/50583379076)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Artist parent metadata and scoped artist song queues change the combined fingerprint from
12612165622054445319 to 1998668290581173018. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50584285367](https://github.com/DanielSeim/jellynative/actions/runs/50584285367)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

The account-bound audio playlist editor and its permissions change the combined fingerprint from
1998668290581173018 to 4983150332197297464. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50585312722](https://github.com/DanielSeim/jellynative/actions/runs/50585312722)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Fullscreen music favorite request state changes the combined fingerprint from
4983150332197297464 to 11935458271263801217. The three controlled anchors were recorded against
the synthetic loopback fixture in [run 50587158004](https://github.com/DanielSeim/jellynative/actions/runs/50587158004)
and imported with tools/nativejelly-rec rerecord, preserving their anchor flags.

Native original audio seeking updates the controlled playback shape fingerprint
from 11935458271263801217 to 2071298535695320965. All three anchors were rerecorded in
[run 50587388975](https://github.com/DanielSeim/jellynative/actions/runs/50587388975).

The Save Queue audio playlist editor updates the controlled playback shape fingerprint
from 2071298535695320965 to 8542363366579195862. All three anchors were rerecorded in
[run 50587831364](https://github.com/DanielSeim/jellynative/actions/runs/50587831364).

The synchronized music lyrics page updates the controlled playback shape fingerprint
from 8542363366579195862 to 5580801077360325925. All three anchors were rerecorded in
[run 50589324873](https://github.com/DanielSeim/jellynative/actions/runs/50589324873).

The native current-song queue action sheet updates the controlled playback shape fingerprint
from 5580801077360325925 to 9721581174999781586. All three anchors were rerecorded in
[run 50594463686](https://github.com/DanielSeim/jellynative/actions/runs/50594463686).

Native television movie details and separate audio and subtitle selection update the controlled
playback shape fingerprint from 9721581174999781586 to 61650820324954022. All three anchors were
rerecorded in [run 50602770480](https://github.com/DanielSeim/jellynative/actions/runs/50602770480).

The native SyncPlay group menu changes the controlled playback shape fingerprint from
61650820324954022 to 1578686315741654484. The three synthetic anchor recordings were refreshed
in isolated Linux run 50611220966 and each passed the recording vocabulary check. The separate
stock-server two-client proof 50607428243 exercised actual native group video transport.

The native television video library and conditional group header change the controlled playback
shape fingerprint from 1578686315741654484 to 11060579178370460282. All three anchors were
recorded in isolated Linux run 50615221754 and passed the recording vocabulary check.
Stock-server native proof runs 50613456103 and 50614207769 verified the library navigation,
favorite and genre shelves, detail return focus and the two-movie Play All queue.

The native account preferences route changes the combined fingerprint from 11060579178370460282
to 9287417221233885986. The three synthetic anchors passed the recording vocabulary check in
isolated Linux run 50616060994.

The signed-in global television search route changes the combined fingerprint from
9287417221233885986 to 15403182982808973387. The synthetic anchor recordings passed the
recording vocabulary check in isolated Linux run 50618209044.

Native television preference forms and fullscreen selectors change the combined fingerprint
from 15403182982808973387 to 7863759208581470338. All three anchors passed the recording
vocabulary check in isolated Linux run 50622099160.

Typed music rows on the native Home screen change the combined fingerprint from
7863759208581470338 to 15354474847458097335. All three anchors passed the recording vocabulary
check in isolated Linux run 50624052350.

The native Home hide-played account field changes the combined fingerprint from
15354474847458097335 to 12643740338463240041. All three anchors passed the recording vocabulary
check in isolated Linux run 50630535107.

Native context menu actions and captured shelf queues change the combined fingerprint from
12643740338463240041 to 12080901931341899645. All three anchors passed the recording vocabulary
check in isolated Linux run 50633186349.

The native media information document and captured source argument change the combined fingerprint
from 12080901931341899645 to 160805441695250565. All three anchors passed the recording vocabulary
check in isolated Linux run 50635320514.

Native account library visibility changes the combined fingerprint from 160805441695250565
to 13349102053197979252. All three anchors passed the recording vocabulary check in isolated
Linux run 50638390337.

The stock Home orientation selector changes the combined fingerprint from 13349102053197979252
to 14374979188382548788. All three anchors passed the recording vocabulary check in isolated
Linux run 50639938374.

Native movie, music and series library default screen settings change the combined fingerprint
from 14374979188382548788 to 2516038138140077804. All three anchors passed the recording vocabulary
check in isolated Linux run 50640774687.

Native stock library ordering and folder grouping controls change the combined fingerprint
from 2516038138140077804 to 11641462333085609407. All three anchors passed the recording vocabulary
check in isolated Linux run 50642612838.

Native music collection context menus change the combined fingerprint from 11641462333085609407
to 182215818693570207. All three anchors passed the recording vocabulary check in isolated
Linux run 50644996974.

Native song context menus, ordered suffix playback and album parent lookup change the combined
fingerprint from 182215818693570207 to 15526730758815666528. All three anchors passed the
recording vocabulary check in isolated Linux run 50646511302.

Native directional playback skip preferences change the combined fingerprint from
15526730758815666528 to 241883561353303030. All three anchors passed the recording vocabulary
check in isolated Linux run 50649541481.

Native private-playlist collection menus and playlist refresh state change the combined fingerprint
from 241883561353303030 to 13151798172463104637. All three anchors passed the recording vocabulary
check in isolated Linux run 50653768175.

Native playlist track occurrence menus change the combined fingerprint from
13151798172463104637 to 1384473762275326234. All three anchors passed the recording vocabulary
check in isolated Linux run 50655138043.

The native display-language selector changes the combined fingerprint from
1384473762275326234 to 7464892119806180459. All three isolated Linux recordings completed in run
50656454519. The vocabulary check passed after admitting the exact static JellyNative language
help string in the fixture alphabet.

The native date and time locale selector changes the combined fingerprint from
7464892119806180459 to 12831060400944211175. All three anchors passed the recording vocabulary
check in isolated Linux run 50658722392.

The active Home and Favorites Player shortcut return memory changes the combined fingerprint
from 12831060400944211175 to 9350964152391730667. All three anchors passed the recording vocabulary
check in isolated Linux run 50661401615.

The native network video quality selectors change the combined fingerprint from
9350964152391730667 to 17797518982230670416. All three anchors passed the recording vocabulary
check in isolated Linux run 50662366528.

Native active video, Search and account Player headers change the combined fingerprint from
17797518982230670416 to 12529665339908469143. All three anchors passed the recording vocabulary
check in isolated Linux run 50663260371.

The stock video library sort query and seeded order change the combined fingerprint from
12529665339908469143 to 697718937443658805. All three anchors passed the recording vocabulary
check in isolated Linux run 50665504795.

The stock video filter choices, server facets and expanded-state shape change the combined
fingerprint from 697718937443658805 to 15206897064313507748. All three anchors passed the recording vocabulary
check in isolated Linux run 50667499619.

Six native video view modes and retained account preference replies change the combined
fingerprint from 15206897064313507748 to 3886812222116614340. All three anchors passed
the recording vocabulary check in isolated Linux run 50672121153.

Native media segment settings and target choices change the combined fingerprint from
3886812222116614340 to 9124984378831319735. All three anchors passed the recording vocabulary
check in isolated Linux run 50675394663.

The independent maximum video resolution and supported-resolution switch change the combined
fingerprint from 9124984378831319735 to 15472582936921835145. All three anchors passed the recording vocabulary
check in isolated Linux run 50679970481.

Native preferred video/audio transcoding codecs and independent passthrough controls change the combined
fingerprint from 15472582936921835145 to 12235495017722954782. All three anchors passed the recording vocabulary
check in isolated Linux run 50681454920.

The stock global Search entry from music libraries retires the duplicate scoped music search state.
The combined fingerprint changes from 12235495017722954782 to 3197670036731293563. All three
anchors passed the recording vocabulary check in isolated Linux run 50698122887.


### Live TV channel and programme detail state

The native Live TV page now retains its channel identity, selected programme with guide clock origin, detail focus restoration and scroll position. Its screen shape changes from 594499478549241405 to 18164666601189561179 and the combined fingerprint changes from 3197670036731293563 to 1086703935678711849. The three controlled synthetic input recordings were recaptured and validated in [50710515284](https://github.com/DanielSeim/jellynative/actions/runs/50710515284).


### Stock Live TV Programs state

The Live TV page now retains six actual recommendation shelves, expanded category pages and their selection, failure and paging state. The screen shape changes from 18164666601189561179 to 11873541984663007689 and the combined fingerprint changes from 1086703935678711849 to 11523092968681536455. All three controlled synthetic input recordings were recaptured and validated in [50718094107](https://github.com/DanielSeim/jellynative/actions/runs/50718094107).

The native programme DVR recording state changes the screen shape to 14177970063410797758 and combined fingerprint to 5606951816049657104. All three anchors passed in [50718911028](https://github.com/DanielSeim/jellynative/actions/runs/50718911028).

The stock channel filter and captured account state change the screen shape to 14699157487913473332 and combined fingerprint to 880497225262932878. All three anchors passed in [50720692703](https://github.com/DanielSeim/jellynative/actions/runs/50720692703).

The native DVR catalogue and staged editor change the screen shape to 2881726844861335027 and combined fingerprint to 5828399855221974773. All three anchors passed in [50725030864](https://github.com/DanielSeim/jellynative/actions/runs/50725030864).

The multi-day Guide records signed selected-day schedule state. The screen shape changes to 12555713296170518000 and combined fingerprint to 13440946465870247086. All three anchors were recaptured and validated in [50729884761](https://github.com/DanielSeim/jellynative/actions/runs/50729884761).

The stock Guide settings, signed channel order and programme indicators change the screen shape to 12207884703566911952 and combined fingerprint to 14050336234567200706. All three anchors were recaptured and validated in [50733696096](https://github.com/DanielSeim/jellynative/actions/runs/50733696096).

The full signed channel schedule and nested programme channel link change the screen shape to 7503392161635201478 and combined fingerprint to 7376481716744324064. All three anchors were recaptured and validated in [50736266928](https://github.com/DanielSeim/jellynative/actions/runs/50736266928).

The stock programme category sort, artwork and settings editor state changes the screen shape to 6519736208844063766 and combined fingerprint to 9716907029269224212. All three anchors were recaptured and validated in [50740325630](https://github.com/DanielSeim/jellynative/actions/runs/50740325630).

The stock DVR choice cursor and numeric input state changes the screen shape to 12297459402404101415 and combined fingerprint to 11351059723897962889. All three anchors were recaptured and validated in [50743230121](https://github.com/DanielSeim/jellynative/actions/runs/50743230121).

The signed Live TV channel menu role changes the screen shape to 4100074450211838997 and combined fingerprint to 15407994117925030639. All three anchors were recaptured and validated in [50744862197](https://github.com/DanielSeim/jellynative/actions/runs/50744862197).

The signed video deletion confirmation state changes the screen shape to 2357376686865127721 and combined fingerprint to 6337229359030291931. All three anchors were recaptured and validated in [50748668499](https://github.com/DanielSeim/jellynative/actions/runs/50748668499).

The subtitle form draft and its scoped picker change the screen shape to 15793153552355551082 and combined fingerprint to 9973909380328276912. All three anchors were recaptured and validated in [50753494519](https://github.com/DanielSeim/jellynative/actions/runs/50753494519).

The subtitle burn choices and signed transcoding permission change the screen shape to 8378484391605795315 and combined fingerprint to 17265915091322106905. The three anchors were recaptured and validated in [50757120149](https://github.com/DanielSeim/jellynative/actions/runs/50757120149).

The six text sizes and the staged weight and color add the screen shape 11603982756449181767 and combined fingerprint 11105151516726726697. The three anchors were recaptured and validated in [50759989902](https://github.com/DanielSeim/jellynative/actions/runs/50759989902).

The stock subtitle line slider and preview change the screen shape to 7779845003883875534 and combined fingerprint to 18108163691554206432. All three anchors were recaptured and validated in [50763060918](https://github.com/DanielSeim/jellynative/actions/runs/50763060918).

The stock subtitle styling mode and shadow options change the screen shape to 5416722291504704470 and combined fingerprint to 2821717254331084828. The three anchors were recaptured and validated in [50766428819](https://github.com/DanielSeim/jellynative/actions/runs/50766428819).

The stock subtitle font choices change the screen shape to 11511821155399080580 and combined fingerprint to 1909283651786986098. The three anchors were recaptured and validated in [50769200578](https://github.com/DanielSeim/jellynative/actions/runs/50769200578).

The generic scoped account draft picker changes the screen shape to 15672874742789662071 and combined fingerprint to 11847858965942249689. The three anchors were recaptured and validated in [50774265766](https://github.com/DanielSeim/jellynative/actions/runs/50774265766).

The stock library page size and native movie and series page navigation change the screen shape to 15473900073404420267 and combined fingerprint to 15877224396428172909. The three anchors were recaptured and validated in [50778982350](https://github.com/DanielSeim/jellynative/actions/runs/50778982350).

The stock music page window changes the screen shape to 548916080270458374 and combined fingerprint to 14448539281921407456. The three anchors were recaptured and validated in [50781818720](https://github.com/DanielSeim/jellynative/actions/runs/50781818720).

The Live TV channel page window changes the screen shape to 3737694917391118152 and combined fingerprint to 15360915311525226534. The three anchors were recaptured and validated in [50785557554](https://github.com/DanielSeim/jellynative/actions/runs/50785557554).

The native screensaver Display preferences change the screen shape to 17150488508355562185 and combined fingerprint to 9419653192016300043. The three anchors were recaptured and validated in [50790010702](https://github.com/DanielSeim/jellynative/actions/runs/50790010702).

The stock artwork fade and BlurHash settings change the screen shape to 9572548136799909344 and combined fingerprint to 7144147976947489190. The three anchors were recaptured and validated in [50794499813](https://github.com/DanielSeim/jellynative/actions/runs/50794499813).

The six stock display themes add the account draft choice and change the screen shape to 1725779712774694488 and combined fingerprint to 9481962224384313294. The three anchors were recaptured and validated in [50799446364](https://github.com/DanielSeim/jellynative/actions/runs/50799446364).

The staged Home account form changes the screen shape to 2306017971078321144 and combined fingerprint to 17612764575454403250. The three anchors were recaptured and validated in [50803791539](https://github.com/DanielSeim/jellynative/actions/runs/50803791539).

The staged Playback form changes the screen shape to 9136411521685206279 and combined fingerprint to 1089648766332469693. The three anchors were recaptured and validated in [50806933830](https://github.com/DanielSeim/jellynative/actions/runs/50806933830).

The optional Home Active Recordings shelf adds the recording progress field to the app wire shape (413682278932682195) and changes the combined fingerprint to 1260323230838531295. The three anchors were recaptured and validated in [50814155198](https://github.com/DanielSeim/jellynative/actions/runs/50814155198).

The stock detail theme songs and videos add two signed Display preferences, changing the screen shape to 2108271791031203052 and the combined fingerprint to 15140666204078015716. The three anchors were recaptured and validated in [50822951881](https://github.com/DanielSeim/jellynative/actions/runs/50822951881).

The native administrator metadata refresh argument and owned fullscreen form extend the screen census. Hosted controlled capture [50903177686](https://github.com/DanielSeim/jellynative/actions/runs/50903177686) recorded all three synthetic anchors at state fingerprint `5894710956807234931`. The Filmography fixture surfaced three existing, explicitly generated stream display titles from `tests/mock_pms.py::_media`; only those literals were added to the closed alphabet. Each anchor passed the recording vocabulary check, and the payload audit found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The administrator subtitle editor extends the screen census. Hosted controlled capture [50909437005](https://github.com/DanielSeim/jellynative/actions/runs/50909437005) recorded all three synthetic anchors at state fingerprint `10287148346300801869`. Every anchor passed the recording vocabulary check, and the payload audit found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The administrator metadata editor extends the screen census. Hosted controlled capture [50917080268](https://github.com/DanielSeim/jellynative/actions/runs/50917080268) recorded all three synthetic anchors at state fingerprint `2708743083443340655`. Each passed the recording vocabulary check, and the audit of 23,345 JSON records found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The administrator artwork editor extends the screen census. Hosted controlled capture [50921401203](https://github.com/DanielSeim/jellynative/actions/runs/50921401203) recorded all three synthetic anchors at state fingerprint `2293419000300396881`. Each passed the recording vocabulary check, and the audit of 22,848 JSON records found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The administrator Identify dialog extends the screen census. Hosted controlled capture [50923820866](https://github.com/DanielSeim/jellynative/actions/runs/50923820866) recorded all three synthetic anchors at state fingerprint `9175974330781280597`. Each passed the recording vocabulary check, and the audit of 23,856 JSON records found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The nested administrator editor extends the screen state. Hosted controlled capture [50927206875](https://github.com/DanielSeim/jellynative/actions/runs/50927206875) recorded all three synthetic anchors at state fingerprint `17910470302405442096`. Each passed the recording vocabulary check, and the audit of 22,184 JSON records found no new credential-like values relative to the preceding synthetic anchors and no private LAN addresses.

The native server selection and login state now include the manual address view, discovery results, paging and scan status. The previous synthetic anchors were refused by the Linux replay gate, then freshly captured in [hosted controlled capture 51140620721](https://github.com/DanielSeim/jellynative/actions/runs/51140620721) at state fingerprint `5081194942789153022`. All three passed the recording vocabulary check, and the audit of 22,635 JSON records found no new credential-like values relative to the prior synthetic fixtures.
