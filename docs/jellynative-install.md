# Install and verify JellyNative

Use the [JellyNative release page](https://github.com/DanielSeim/jellynative/releases/latest)
for the current public version. The [device records below](#observed-b4-results) document
physical B4 operation, firmware compatibility, original audio and native video.
Standard Developer Mode installation without root and rollback remain deferred and unverified.

## Public release

Download the ARM IPK and `ipk.sha256` from the same GitHub release. Compare the package
digest before installing.

~~~sh
sha256sum -c ipk.sha256
~~~

On Windows, use `Get-FileHash -Algorithm SHA256 <package.ipk>` and compare the reported
digest with the release checksum. The release includes the matching corresponding source
archive, source manifest, FFmpeg source and build script. The release workflow promotes the
exact physically accepted package; the independently rebuilt native executable may differ
byte-for-byte as recorded in the technical audit.

## Connecting to a Jellyfin server

At sign-in, JellyNative automatically searches the local network for Jellyfin servers using the native UDP discovery protocol on port 7359. Select an available server or choose Add server to enter its address manually. The Find servers control repeats discovery, and the server list can be paged when more results are available. An empty result does not prevent manual sign-in. Discovery is limited to the local network. See [Jellyfin networking](https://jellyfin.org/docs/general/post-install/networking/).

An IP address without a port uses Jellyfin's standard HTTP port 8096, while an explicitly supplied port replaces that default. An explicit HTTPS IP address without a port uses Jellyfin's HTTPS port 8920. Hostnames and reverse-proxy URLs retain their supported scheme and mount-path handling. Plaintext consent and server identity verification still apply before credentials are sent.

## Development candidates

1. Open a successful [CI run on main](https://github.com/DanielSeim/jellynative/actions/workflows/ci.yml?query=branch%3Amain)
   and confirm the **ARMv7 candidate, package and corresponding source** job succeeded.
2. Download and extract its **jellynative-candidate** artifact. Keep the IPK, SHA256SUMS,
   source archive and source manifest together.
3. Check every checksum from the extracted directory. The package filename starts with
   **io.github.danielseim.jellynative_**.

~~~sh
sha256sum -c SHA256SUMS
~~~

On macOS, use `shasum -a 256 -c SHA256SUMS`. On Windows, run Get-FileHash with the SHA256
algorithm for each file and compare the results with the corresponding lines in SHA256SUMS.
The dedicated [1.0 acceptance build](https://github.com/DanielSeim/jellynative/actions/runs/49558607547)
ships the package checksum as `ipk.sha256`. For that archive, run `sha256sum -c ipk.sha256`
beside the extracted IPK or compare its SHA-256 with the checksum in that run.
Keep the source archive and manifest from that same artifact. A source archive from
another candidate version does not document the installed package. The 1.0 acceptance
run checks the downloaded package and source together, reconstructs the source in
isolation, and rehearses promotion without publishing. Its artifact is scheduled to
expire on 15 March 2027. Preserve the verified bundle while acceptance is in progress.
The [checksum job](https://github.com/DanielSeim/jellynative/actions/runs/49558607547#summary)
records the source archive SHA-256 `f2c9c41fe288305177e2caf9d618abe5f14eb7c18c743f6c878e52a40eda9f59`.
The offline rebuild produced an IPK with a different digest. Use the original IPK from
the acceptance run for device testing and promotion.
The build workflow records both digests and changed package entries in `source-rebuild.json`
when it compares a new offline rebuild with its original IPK. New source bundles record
the original compiler's symbol setting and the release commit abbreviation used in
JellyNative’s About screen. The offline rebuild uses the recorded symbol setting.

## Standard Developer Mode

1. Put the TV and computer on the same local network. Install LG's Developer Mode app on the TV.
   Enable Developer Mode and turn on its Key Server after the TV restarts.
2. Add the TV as a Developer Mode device in webOS Dev Manager. Use the TV address and the
   case-sensitive passphrase displayed on the TV. With LG's CLI, use the **prisoner** account on
   port **9922** and retrieve the key with `ares-novacom --device my-tv --getkey`.
3. Use Dev Manager to install the verified IPK. For the CLI, replace **my-tv** and
   **package.ipk** with the device profile and local filename.

~~~sh
ares-install --device my-tv 'package.ipk'
ares-install --device my-tv --list
ares-launch --device my-tv io.github.danielseim.jellynative
~~~

Open the **JellyNative** tile and enter your Jellyfin server address. The app supports password
sign-in and Quick Connect when enabled on the server. To retain the current sign-in while adding another server, open the account settings, choose Add user and then Change server on the username form. If the server lists users, choose Other user first. The new server has its own encryption decision and sign-in; Back returns to the kept account. Use the full HTTPS address for a server
reached over the internet. Developer Mode sessions expire. Renew the session with LG's Developer
Mode app before expiry to keep testing sideloaded apps.

[LG Developer Mode guide](https://webostv.developer.lge.com/develop/getting-started/developer-mode-app)
and [LG CLI guide](https://webostv.developer.lge.com/develop/tools/cli-dev-guide#ares-install)

## App details in webOS Dev Manager

The Installed list reads the app's name, icon and version from the television. In
[Dev Manager 1.99.21](https://github.com/webosbrew/dev-manager-desktop/blob/v1.99.21/src/app/apps/installed/installed.component.html),
it opens a details page when it also finds an entry for the same app ID in the
[webOS Homebrew repository](https://github.com/webosbrew/dev-manager-desktop/blob/v1.99.21/src/app/core/services/apps-repo.service.ts).

On 20 December 2026 the public catalog still returned HTTP 404 for
`io.github.danielseim.jellynative` and HTTP 200 for `org.jellyfin.webos`.
The locally installed JellyNative candidate therefore appears in the Installed
list without the catalog detail page. Using root or Developer Mode changes how
the app is installed. The detail page uses the same catalog lookup in either case.

A stable JellyNative catalog listing requires a published release with an
accessible IPK manifest and a submission approved by the
[webOS Homebrew catalog maintainers](https://repo.webosbrew.org/submit).
Submit the stable app ID, JellyNative icon, description and release manifest URL
following those instructions after device acceptance. Then confirm the catalog
endpoint returns HTTP 200 and opens the correct JellyNative details page from
the Installed list in Dev Manager. The [prepared listing](webosbrew-package.yml) uses
JellyNative's own app ID, icons and release manifest. The external catalog review is still
pending. The [current repository submission rules](https://github.com/webosbrew/apps-repo#submit-your-application)
require honest disclosure of AI-assisted development and meaningful human development, testing
and review before submission. The project maintainer must review the prepared submission and
disclose the AI-assisted work; the independent catalog maintainers decide whether to accept it.

## Verify or return to an earlier build

- Record the GitHub run, app ID, package checksum, TV model and webOS firmware when reporting a result.
- For a startup check, close JellyNative and reopen it from the TV launcher. A playback check
  also needs a known original video or FLAC stream and a record of what played.
- Keep the last working package and its checksum. If an update fails, verify that earlier package
  before attempting to reinstall it. Downgrade and reinstall behavior on an unrooted B4 still
  needs an acceptance test.
- Settings → Privacy & data → Delete all local data removes the app's local sign-ins and data.
  Use it before uninstalling if you intend to erase that data. Keep the prior IPK and check
  the target app ID before removing an installation.

## Device acceptance for 1.0

Record each check as pass, fail or skipped for the same IPK checksum. Use a disposable
Jellyfin account on an unmodified server and media with known encoding properties.

| Check | Evidence to record |
|---|---|
| Install and coexistence | Developer Mode installation without root, launch and relaunch from the TV launcher, separate JellyNative, Native Jelly and Jellyfin app IDs, and independent sign-ins and data. |
| Navigation and settings | Finish sign-in, Home, library paging, search, details and language selection using the D-pad and Back. Repeat focus and dismissal checks with the Magic Remote pointer. Include login recovery and both languages. |
| Native video | Play known H.264 and HEVC originals. Check seek, pause, resume, audio and subtitle switching, and Back. Record the negotiated playback mode and observed SDR, HDR10 and Dolby Vision output with compatible fixtures. |
| Lossless music | Play original mono and stereo FLAC, including 16-bit 44.1 kHz and 24-bit 96 kHz. Record the SDL output parameters and verify the downstream format separately where measurable. Check fullscreen, queue transitions, media keys, background playback and Stop. |
| Performance and privacy | Record cold launch, input latency and frame pacing on the TV with firmware, media and test conditions. Capture destinations during sign-in, browsing and playback, and check that they match the configured server and its media resources. |
| Rollback | Reinstall a verified earlier JellyNative IPK using Developer Mode. Record whether uninstalling is required, what happens to local sign-in and settings, and whether the earlier build launches. |

### Observed B4 results

### Final 1.0.0 acceptance (RC21, 22 December 2026)

[JellyNative 1.0.0](https://github.com/DanielSeim/jellynative/releases/tag/v1.0.0) was published
on 22 December 2026 as the latest stable release. The [publication workflow](https://github.com/DanielSeim/jellynative/actions/runs/51058954255)
promoted the exact original RC21 IPK and matching source. Its public-download verification
reported seven passes and zero failures, and completed the [release audit](release-audits/v1.0.0.md).

The [accepted production package](https://github.com/DanielSeim/jellynative/actions/runs/51049147973/artifacts/17544400473)
was built from exact source `b2cef8f90372a44e0249ee60ce936ee3754dc0d0`. It was
installed on the LG OLED B4 (webOS 10.2.2) over the existing root connection on 22 December 2026.
The local and on-TV IPK checksums matched; both installed executables matched their
extracted entries and the running executable was independently checked as jailed UID 5489.

| Artifact | SHA-256 |
|---|---|
| ARM IPK (25,206,412 bytes) | `76fd1df9876da2db94db8f1dbd0219582a7f410bc95dc8f14c3903b0f4c1988f` |
| Corresponding source (101,368,801 bytes) | `96afb3df7c14f7e7287c328526de634ead0d417a98ecde2c40d9d1e205d1b164` |
| Running `nativejelly` | `d73167c1d3a7ae927445daa508a6217afc297d54bd33341b6fc88b61cb5a6250` |
| `nativejelly-storage` | `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73` |

The isolated offline corresponding-source reconstruction passed. The generated rebuilt
IPK SHA-256 was `6d12f57e0bff64e202b0fa1be532e86d322091a563d1192a757cb8f8a3561195`;
the only changed entry was the main native executable. This is reconstruction evidence,
not a bit-for-bit reproducible build. The release promotes the original accepted IPK.

The B4 navigated the isolated account using remote key codes, with German localization and
the single-row seven-tab music header. Navigating right reached Genres with the complete
focused label visible and navigating left returned to Albums. The user-facing profile,
search and group controls retained their reserved space.

| Device check on exact RC21 | Result |
|---|---|
| Original H.264 and paused track switch | DirectPlay, no transcode; English to German stream 2, paused server position 8.083s, presented timestamp 8.000s before and 7.833s after. Native log confirmed paused-frame restoration. |
| 4K HDR10 HEVC | DirectPlay, no transcode, position 12.666s observed; connected MAIN VDEC 3840×2160, 23.976 fps, `hdrType=HDR10` with PQ/BT.2020 metadata. |
| 4K Dolby Vision profile 8.1 HEVC | DirectPlay, no transcode, position 14.374s observed; connected MAIN VDEC 3840×2160, 24 fps, `hdrType=DolbyVision`. |
| Native playback speed at 1.5x | Native seek at 12s, continuous correct advancement through the displayed paused timestamp 79.167s. Typical clock samples 1436–1541 permille; Pause and resume succeeded. |
| Native 4x and recovery | Native seek at 108s, advancing clock approximately 3937–4000 permille until firmware stalled at 149s. Continuous monitor restored 100%, native Seek(150000) returned 1 and normal advancing video was observed at 152–169s (approximately 1000 permille). DirectPlay remained active. |
| Original 24-bit / 96 kHz stereo FLAC | Automatic fullscreen music player, paused position 8.832s, DirectPlay, no transcode. Native process input accepted `s32le 2ch 96000Hz`. |
| Original 16-bit / 44.1 kHz mono FLAC | Remote Next selected the second track, paused position 8.846s, DirectPlay, no transcode. Native process input accepted `s16le 1ch 44100Hz`. |
| Sign-out | Stopped the fixture queue, confirmed the fixture viewer identity in account settings, signed out and returned to server setup. Separate production app remains installed. |

The B4 audio mixer output `pcm_output` reported `s16le 2ch 48000Hz` for both
original FLAC inputs. The input evidence verifies original lossless decoding and
app-to-mixer delivery, while external bit-perfect output remains unverified. Continuous
high trick-play rate operation is firmware-dependent and can fall back to normal speed,
as reproduced above. Audio pitch and sound at high rates remain unverified.

The [exact source CI](https://github.com/DanielSeim/jellynative/actions/runs/51049146902)
passed all host checks, the production ARM size and ABI/package checks, with
`test result: ok. 5741 passed; 0 failed; 44 ignored` for the default app crate and
all six layer and workspace suites green. The [official Jellyfin 10.11.11 contract](https://github.com/DanielSeim/jellynative/actions/runs/51049153177),
[Linux simulator and Windows launcher](https://github.com/DanielSeim/jellynative/actions/runs/51049159369),
and [isolated reconstruction and promotion rehearsal](https://github.com/DanielSeim/jellynative/actions/runs/51049147973)
passed. No macOS replay was required. The exact candidate size, release source and
native acceptance identify the artifact that can be promoted.

The earlier device records below establish native aspect geometry, cold boot/present
pacing and bounded passive network observations. Rootless installation and rollback
are explicitly deferred. Physical Magic Remote pointer interaction, input-to-photon
latency, broader firmware and external audio-output tests remain open. No result from
a simulator or earlier candidate is attributed to the exact RC21 hardware run.

### JellyNative 1.0.1 executable upgrade (22 December 2026)

The exact [maintenance release candidate](https://github.com/DanielSeim/jellynative/actions/runs/51083460771) from commit `287f83d8eba1bfcd4860bf96036af8d16ede8f58` was installed over the stable 1.0.0 app on the LG OLED B4 (webOS 10.2.2) through the existing root connection. The IPK SHA-256 was `03a4085963c28770bf5b42f9802fc8ed76db96e4a363288abb8bfc64c6cec732`. The installer replaced both executable filenames and the app and service descriptors, and neither former filename remained installed. The app ID and LS2 service ID remained `io.github.danielseim.jellynative` and `io.github.danielseim.jellynative.storage`.

| Installed executable and cold-started process | SHA-256 |
|---|---|
| `jellynative` | `b369e01a1a6caa81622c2ad7bbf4e92e37924c9d08afb5ceb36d6282fc7f2c62` |
| `jellynative-storage` | `86d5ce7a780dccee73db584cbd045df2b47aeeb07e9651fc3fceae86c8355ff8` |

Both running processes matched their package entries byte-for-byte, with UID 5489 inside the app jail. The cold launch reached Jellyfin sign-in, and the private storage service activated and responded. The previously signed-out test installation logged a rejected canonical session write (`InvalidSchema`) during boot. The diagnostic confirms communication with the helper, but successful authenticated state persistence was not re-tested in this upgrade. No household account or playback record was used. Full physical playback acceptance for 1.0.0 is documented above, and rootless installation and rollback remain deferred.

The exact source [host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/51083446824) and [Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/51083457887) passed. The corresponding source rebuilt independently, the promotion rehearsal passed, and the firmware database check reported `All OK` for both renamed executables against all nine tested inventories. The executable-name firmware check grades startup imports, not playback. See the [1.0.1 technical audit](https://github.com/DanielSeim/jellynative/blob/release/v1.0/docs/release-audits/v1.0.1.md).

### JellyNative 1.0.2 account persistence (22 December 2026)

On the LG OLED B4 (webOS 10.2.2), the signed-out 1.0.1 package reproduced `session: storage helper rejected commit code=Invalid` and `InvalidSchema` on a cold launch. Quick Connect to an isolated local Jellyfin protocol fixture succeeded, but the client logged that the canonical session record did not take the sign-in and wrote a 1,561-byte Jellyfin fallback file. A cold app restart restored that mock account from the fallback. The mock verified the fixture access token on `/Users/Me`. The fixture user was then signed out through the real native profile settings.

The corrected [1.0.2 production candidate](https://github.com/DanielSeim/jellynative/actions/runs/51092543091), source commit `d4dacd04a1efe5c350f0a56c249346fdfef3f236`, was installed over the signed-out 1.0.1 package using the root SSH installation path. The exact candidate SHA-256 was `b859a88153f59fab34499cbef5661359fd0621038915b0ab34b4bd7fab149848`.

| Physical verification | Result |
|---|---|
| Installed and running native application hash | `64986e704a1d8ce22404cf071ed81c97e394ade5ac3f56a274478e7e4e941150` — matched, UID 5489 |
| Installed and executing private storage helper hash | `bd8e2a156984623ff2c41616e255eca1526097c83d8ee595776d956a2b8f6b5c` — matched, UID 5489 |
| First cold boot after upgrade from signed-out 1.0.1 | Reached native sign-in without the previously reproduced Invalid or InvalidSchema diagnostics. |
| Quick Connect to the isolated fixture | The mock account authenticated, Home loaded and all known Jellyfin fallback paths were absent after the save. |
| Cold app restart | The stored sign-in opened Home automatically. Successful token-validated `/Users/Me` requests increased from six to ten, rejected requests stayed at zero, and successful authentication exchanges stayed at one. No fallback file was recreated and no manual authentication occurred. The account name in the native profile matched the fixture. |
| Sign-out and subsequent cold app restart | The current fixture account was signed out through the native Settings menu. The restarted app reached sign-in with no fresh authenticated request, no fallback account file and no InvalidSchema diagnostic. |

The defect was an inconsistency in the canonical-state validator. A strict Keymanager replacement required persisting an encrypted pending candidate first, but the validator rejected every pending candidate while the previous account status was Cleared. The fix allows only the already validated candidate transition and retains the existing authenticated readback, exact-revision compare-and-swap and cancellation logic. The first-stage record still exposes no active account data. Two dedicated tests reproduced the error before the correction and passed afterward. The isolated native storage suite passed all 111 tests.

The exact-source [host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/51092535314), [Linux simulator and Windows launcher](https://github.com/DanielSeim/jellynative/actions/runs/51092535100), [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/51092540554), and [corresponding-source reconstruction and candidate promotion rehearsal](https://github.com/DanielSeim/jellynative/actions/runs/51092543091) passed. The [technical audit](https://github.com/DanielSeim/jellynative/blob/release/v1.0/docs/release-audits/v1.0.2.md) records the generated release evidence. No household account, actual credential or playback record was used. The mock was shut down and the panel returned to Screen Off. A full power cycle of the TV, rootless installation, rollback, and additional firmware tests remain unverified.

### JellyNative 1.1.1 launcher handoff (1 January 2027)

On the LG OLED B4 (webOS 10.2.2), the exact [1.1.1 production candidate](https://github.com/DanielSeim/jellynative/actions/runs/53125105640) was installed over 1.1.0 through the root SSH installation route. The IPK SHA-256 was `b8a4103a92760ed31c66817a92a979173b2e0d1dac5987ad0904e4100440537b`. The installed and executing app matched the package binary and ran jailed as UID 5489.

Luma was in the foreground before JellyNative launched. From the signed-in root, a Back event sent through the root test connection logged the normal exit, the JellyNative process ended, and webOS reported Luma (`com.ecklf.luma`) in the foreground again. The test did not change the stored Back setting or launcher configuration. See the [1.1.1 release audit](https://github.com/DanielSeim/jellynative/blob/release/v1.1/docs/release-audits/v1.1.1.md).

### JellyNative 1.1.0 sign-in and detail loading (22 December 2026)

The exact [1.1.0 production candidate](https://github.com/DanielSeim/jellynative/actions/runs/51145863213), source commit `a64a36dc66048bba398b9a5c5bbc11902eda5171`, was installed over 1.0.2 on the LG OLED B4 (webOS 10.2.2) using the existing root SSH installation route. Its IPK SHA-256 was `168c085e2bed0e92a77f885581d40fb2b57f67d350a165e1cac12536a29df988`. Both installed executables matched their packaged entries. The running app matched the main executable SHA-256 `8d551292f499fcbaf2c735cf4d8faf13b118b4430b34c07804403a429df5906f` and ran jailed as UID 5489.

| Device check | Physical observation |
|---|---|
| Upgrade and start | 1.1.0 launched and restored the existing authenticated account. |
| Automatic server discovery | An isolated test server recorded the native UDP query and response. Its announcement appeared in the German server-selection screen alongside the recent server. |
| Explicit port | Selecting the discovery announcement reached the fixture on port 18196 and displayed the normal encryption-consent page. |
| Default port | Entering the bare loopback IPv4 address through the native webOS keyboard reached the fixture on port 8096, confirmed by its HTTP request log. |
| Authentication | Quick Connect authenticated the disposable account, and the fixture independently verified its access token on multiple identity requests. |
| Visual user selection | Adding a user from the fixture fetched the public user list and rendered the profile picker. The longer German captions for the other-user action and existing-profile status were ellipsized. |
| Movie detail | Opening the generated movie with a deliberately delayed metadata response showed the German loading message, followed by the Jellyfin-style detail view. |
| Series detail | The generated series showed the same loading message and then the Jellyfin-style series detail view. Captures of both transitions showed no legacy detail page. |
| Cleanup | The fixture account was signed out, its server stopped and the original account restored. The app closed and the panel returned to Screen Off. |

Device navigation used D-pad key events through the root SSH test route. Movie and series checks used synthetic metadata and the isolated fixture only. Playback was not started during this targeted release acceptance, and the earlier physical playback evidence remains recorded separately. Rootless installation, rollback, physical pointer, power-cycle and broader firmware tests remain outstanding.

The [release preparation PR](https://github.com/DanielSeim/jellynative/pull/250) passed host, ARM package, Jellyfin contract, simulator, replay, lossless audio and remote-navigation gates. The exact candidate passed independent corresponding-source reconstruction and its promotion rehearsal. The [release workflow](https://github.com/DanielSeim/jellynative/actions/runs/51153456270) promoted the physically accepted IPK, and the public asset SHA-256 matches the installed candidate. See the [release audit](https://github.com/DanielSeim/jellynative/blob/main/docs/release-audits/v1.1.0.md).

### Initial B4 installation (15 December 2026)

On 15 December 2026 the Dev Manager installed the
[1.0.0 candidate](https://github.com/DanielSeim/jellynative/actions/runs/49558607547/artifacts/16890190621)
from commit `f26996835bd988153ed8f329d7e9836e0d4a2f1a` over the existing root connection on an
LG OLED B4. The verified IPK SHA-256 was
`7c44659282fb3d1f9c65bceba7790042442f2eadb260322b41d5ad7dc6780d27`. The app list showed
JellyNative 1.0.0, Native Jelly and Jellyfin as separate entries.

The device owner confirmed that JellyNative opened and a film started playing. A separate
read-only SSH check reported webOS version `10.2.2` from `/etc/os-release` and JellyNative
version `1.0.0` from its installed manifest. The SHA-256 digests of the installed executables
matched the corresponding entries extracted from the verified IPK:

| Executable | SHA-256 |
|---|---|
| `nativejelly` | `008a4d539eb2463ff65cef3f71b172877eb9f7335ed35c8f44ecfbad08843773` |
| `nativejelly-storage` | `3f6d23b4b57bdbe1524b22db73090f2a4675cc57980c18320179a277815f6eb5` |

The film's source codecs, negotiated playback mode, video output mode and playback duration
remain unrecorded. The root SSH check verifies the identity of the installed executables.
Developer Mode installation without root, rollback and the other device acceptance checks
remain open.

### Candidate with the JellyNative logo

The [branded 1.0.0 artifact](https://github.com/DanielSeim/jellynative/actions/runs/49648011400/artifacts/16930074358) was built from
`2b16c94cec085d67bd248128c06bd923a4d3caf6`. The [hosted verification](https://github.com/DanielSeim/jellynative/actions/runs/49648011400) checked
the ARM IPK and its corresponding source, rebuilt the source offline and rehearsed release
promotion. The original IPK has SHA-256
`a6e34add7a0dac836edc1eb30b1dfbaa1a690416576862591dd103f9cfc3bdf9`.
The rebuilt IPK has a different checksum. The comparison reports only the main
JellyNative executable as changed. Use the original IPK from the artifact.

The B4 results above apply to the earlier candidate IPK. Use the branded candidate's checksum
for its separate device acceptance and release promotion.

### RC16 native rate-discontinuity probe

The [RC16 ARM and host CI](https://github.com/DanielSeim/jellynative/actions/runs/51032420049) built source `a54e33b632faa3f79cba99a8807e280205768027`. The B4 installed the checksum-matched IPK `4a92c09f46d9a86b3e410b50b3dc0713879404dce52d7de6ea177e0c28dece0b`; the running binary SHA-256 `09c222ff8ead04661b0f8dc52d5254f62b991e2abb0e72e57ab038e301bab957` matched and ran as UID 5489.

The corrected rate handoff pauses and seeks the native pipeline, applies the firmware rate to the new segment before feeding the landed keyframe, then primes and plays. The B4 physically advanced through the generated direct-play H.264/AAC film at each stock speed from 0.5x through 4x. Examples of steady one-second native clock samples were 492–500 pm at 0.5x, 738–749 pm at 0.75x, 1230–1289 pm at 1.25x, 1435–1583 pm at 1.5x, 1681–1791 pm at 1.75x, 1875–2125 pm at 2x, 2497–2535 pm at 2.5x, 2967–3041 pm at 3x, and 3937–4000 pm at 4x. Here 1000 pm is normal content time advancement. At 3.5x the position callbacks were less frequent, with a measured average of 3404 pm across seven positive samples. Returning to 1x through native Seek restored normal clock advancement.

At 1.5x an explicit pause was observed both physically and as DirectPlay on the server. After resuming for fifteen seconds, the displayed timestamp advanced from 163.333 to 186.875 seconds. A late in-place seek at 1.5x and another at 3x needed an ordinary full reload; both restored advancing normal-speed playback. The release preserves that fail-safe reset, adds a bounded position-clock validation and gives local feedback on resets. Rate controls require seekable direct video on firmware supporting the native Seek and optional rate interface. They are unavailable for live or transcoded streams, during Pause, or in a synchronized group. The seek can land at an earlier keyframe. Physical audio pitch and sound at the high trick-play rates and the full range of other firmware/codecs remain unverified.

### RC15 native playback-rate experiment

The exact [RC15 experiment](https://github.com/DanielSeim/jellynative/actions/runs/51027453162) from commit `b2abed638eae690d0a9908e57dfa6ed49d89dfbe` had IPK SHA-256 `ec510081dc8dbc21feb544e204c42860303b1a000f250800a1e8995c472271cc`. The installed package, running app SHA-256 `51184cddbf2eb6207d0883e503204d64cc319e4f5de99626065fb3e557fac078`, and isolated storage helper matched. The process ran as UID 5489. The [exact CI](https://github.com/DanielSeim/jellynative/actions/runs/51027453418), [official server contract](https://github.com/DanielSeim/jellynative/actions/runs/51027459204) and [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/51027464021) passed.

**Rate experiment:** The actual B4 Starfish `SetPlayRate` returned success for 150%, but the H.264 presentation clock stalled at 32.792 seconds and the displayed frame remained at 32.708 seconds. Native heartbeat samples reported zero video ticks and playback progress for over 38 seconds. A paused native seek recovered the picture at 62.458 seconds, but after resume the presentation clock advanced at about 1x (`play=983–1025pm` per heartbeat), independently of the 1.5x selection. The initial approach is unsuitable for release.

**Original audio regression:** The same installed candidate automatically opened the fullscreen player for the generated 24-bit / 96 kHz stereo FLAC. The server reported DirectPlay, no transcode, paused at 8.618 seconds, and the process's actual PulseAudio input was `s32le 2ch 96000Hz`. The native Next control opened the 16-bit / 44.1 kHz mono FLAC; the server again reported DirectPlay, no transcode, paused at 8.777 seconds, and the process's input was `s16le 1ch 44100Hz`. The active system sink used `s16le 2ch 48000Hz`. These measurements separate original media and native decoded PCM from downstream television output conversion.

### Release candidate RC14

The B4 installed and started the exact [RC14 package](https://github.com/DanielSeim/jellynative/actions/runs/51023069074) from commit `c50a7b1f967342c47aa52eba2d8b9b68047f78d2`, SHA-256 `5694a30f3beb5dcb80c0a0dc0417642f0b7c08aa0f683d7b33a4a2bdc8522575`. Installed and running executable SHA-256 `dd7f2e79b7be8e1e83ef8215a5bfe995905c9383612d43e278c23e36adb559db` and storage helper SHA-256 `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73` matched; the process ran as jailed UID 5489. [Exact host/ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/51023136502), [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/51023141972), [simulator](https://github.com/DanielSeim/jellynative/actions/runs/51023148179), offline source reconstruction and candidate promotion rehearsal passed.

| Generated source | Actual native output on B4 |
| --- | --- |
| 640×480, 4:3 Auto | 720×540 picture on the 960×540 display capture with 120-pixel side bars. |
| 4:3 Zoom | Native request cropped source (0,60,640,360) to the full 1920×1080 display. The capture showed all horizontal content, removed the upper/lower source borders and retained frame 7.750 s while paused. |
| 4:3 Stretch | Native request used all 640×480 source pixels and full display with no side bars. The red/blue borders reappeared. Returning to Auto restored the original pillarbox. |
| Paused seek with Zoom | Thirty-second forward seek preserved Zoom, showed frame 37.542 s and reported native pause at 37.792 s. |
| 720×300, 2.4:1 Auto | New logical playback returned to Auto, with full-width picture and top/bottom bars. |
| 2.4:1 Zoom and Stretch | Zoom requested source (93,0,533,300), visibly removed the left/right source borders and filled the display. Stretch used all 720×300 source pixels and restored all four borders with no black bars. The paused frame remained 8.000 s. The server independently reported DirectPlay at 8.166 s, paused, no transcode. |

Every explicit crop call returned native success (1). The optional API leaves the older ACB path and normal exported-window placement available. Physical tests on other firmware and anamorphic display sources remain pending; the latter has a coded-raster regression test.

Three fresh RC14 processes reached their first Home presentation heartbeat 3.050, 2.470 and 2.480 seconds after the launch request (on-device monotonic uptime, including SAM and log polling, with existing signed-in fixture and warm OS caches). During the paused playback, ten production heartbeat samples showed 60 or 61 UI presents per second and zero reported dropped presents. These are native presentation counters, separate from the decoded video frame rate. Input-to-photon timing remains unmeasured.

During the RC14 Home/library/detail, 25-second direct video playback, return Home and synthetic sign-out flow, 420 passive process-socket snapshots over 193.83 seconds collected 111 established TCP endpoint records. All matched the configured LAN Jellyfin server; no other destination was observed. A subsequent 300 snapshots over 136.81 seconds during successful native Quick Connect sign-in recorded no persistent process-owned transport socket. The sign-in was independently authorized by the isolated official server and Home loaded afterward. These periodic observations cannot exclude connections shorter than the sampling interval, and are not a packet capture.


### Release candidate RC13

On 2026-12-22 the B4 (webOS 10.2.2) installed the exact [candidate package](https://github.com/DanielSeim/jellynative/actions/runs/51017970965) from source commit `45d792816786b8f1e021ab0b4c7a8f95c013c2ec`. The IPK SHA-256 was `97c56b74a2e058988ab1415b4e0bd97866d843367b3f3c6bf6cce4c9550e07eb`. The installed executable and the running process matched `99598f2af09f96508ed78fb0f8ed355f67204788c460c7588f142c2b5fc3296c`, running as UID 5489, and the isolated storage helper matched `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73`. The existing synthetic sign-in survived. The [exact CI](https://github.com/DanielSeim/jellynative/actions/runs/51017970071), [Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/51017975550), [simulator](https://github.com/DanielSeim/jellynative/actions/runs/51017981371) and package/promotion rehearsal passed. The offline source reconstruction passed its build, but the rebuilt native executable differed byte-for-byte.

The synthetic dual-audio 640×360 H.264 film had keyframes 10.416667 seconds apart. RC12 reproduced the defect with the displayed frame switching from about 7.917 seconds to 0.167 seconds. RC13 switched from German AAC to English AAC while paused, with the player logging `seek: paused frame restored ns=7791666666` and the official Jellyfin server reporting a paused DirectPlay session at 7.791 seconds. The visible frame changed from 7.792 to 7.583 seconds, within about 0.21 seconds of the original displayed frame. The first-keyframe regression is corrected on this fixture. Frame-exact recovery across arbitrary sources and longer GOPs remains unverified.

### Release candidate RC12

The [RC12 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/51008102749/artifacts/17527230405) was built from exact source `01092e36bb4c79aa4d38f8955d4d14843a4ee2d7`, whose parent tree matches main after [PR 230](https://github.com/DanielSeim/jellynative/pull/230). The IPK is 25,189,704 bytes and corresponding source archive 101,265,930 bytes. Independently verified SHA-256 digests:

- IPK: `4980e6fb5bdb3f40fd19777cdb84f93c6251768d6526d13b70dbba90d265f0b4`
- Corresponding source: `98b77c141f448e158de5fdad0acbe96d0877e9437bdc0b3ea45a5d277fdb8740`
- Source snapshot: `7132322d09a559920416c28b6f343b546a46cfbc927420609737f64c65b595f2`

[Host and ARM checks](https://github.com/DanielSeim/jellynative/actions/runs/51008101455), [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/51008106386), [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/51008111924), release packaging, isolated source reconstruction and promotion rehearsal passed. macOS was skipped. The rebuilt IPK SHA-256 is `db67a12384c8ffa28b98a9932b7afdf7e6d9f993f4d6bac927ab9a70dd9303ac`. The package manifest declares `rootRequired: false`.

On 2026-12-22, the B4 root profile installed the exact IPK; the on-device package hash, installed native executable SHA-256 `0f23eccb64c4e5f9f3b6ddc6530d95091f77ff2e202c1c9df7436e98c80a8c46` and storage helper SHA-256 `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73` matched. The actual running executable also matched and ran as jailed UID 5489.

| Physical check | RC12 observation |
| --- | --- |
| Recovery after cleared generic session | The RC10 synthetic sign-in had a valid stored token (independent HTTP 200 on the same TV) while the app library requests returned 401, and its canonical generic session lacked an installation ID. RC12 loaded the same stored user's full Home and catalogue after installation. |
| Account isolation | A second synthetic ordinary user signed in through Quick Connect and reached its own Home. Signing out once immediately opened the user picker with the first user still available. Closing and relaunching the app retained that inactive user; selecting it opened Home without re-entering credentials. After the subsequent playback tests, signing out the final synthetic user returned to server sign-in with its recent server. |
| Single-row remote navigation | The recovered music library scrolled its seven German categories horizontally through Genres while all displayed labels remained complete and the utility icons stayed visible. The RC10 record below includes the active-Player variant. |
| Original H.264 and paused track switch | The dual-audio synthetic film reached visible frame 7.792 s with the English external subtitle on the exported native video plane (`SMP loadCompleted`, 640x360). Switching English AAC mono to German AAC mono while paused restored a visible paused frame at 0.083 s without pressing Play. The server reported DirectPlay, no transcoding and a paused position of 0.291 s. Long-GOP position accuracy remains open. |
| Original FLAC | The 24-bit / 96 kHz stereo synthetic track automatically opened the fullscreen music player. The server reported DirectPlay, no transcoding and Pause at 5.354 s. The actual native process's PulseAudio input was `s32le 2ch 96000Hz`; the system output sink was `s16le 2ch 48000Hz`. This verifies the original format to the mixer and identifies downstream system conversion. |
| Sampled network destinations | 281 samples over 35 seconds covering synthetic H.264 playback start and Pause found one unique TCP destination, the configured fixture server. No unexpected destination appeared in that sample. This is a process-socket sample, not a complete traffic or DNS trace. |

The intermediate [RC11 artifact](https://github.com/DanielSeim/jellynative/actions/runs/51004915001/artifacts/17524692716) (source `e8a8c4e4887a9fae3d9dd7230058231a829af2d1`) passed host/ARM, official server, Linux/Windows simulator, package, offline rebuild and promotion checks. Its IPK SHA-256 is `ff1b9354d9b473500e9ef79efa208da8b91d946dc5aaf9f752cbdc72f8e65781` and corresponding archive SHA-256 is `113e2a62862766f3c6d757f227a6d4e33f47ecf1d3546bb2d660f5c41a46a6f4`. RC11 was not physically installed; RC12 includes its sign-out and inactive-roster correction.

Rootless Developer Mode installation and rollback are deferred at the maintainer's direction and remain unverified, as the available B4 has only a root profile. Native aspect selection, playback speed, precise arbitrary-GOP seek, physical Magic Remote pointer, comprehensive visual/performance and traffic acceptance, native local image/subtitle upload, other administrator media types, and stable publication and subsequent catalog review remain open.

### Release candidate RC10

The [RC10 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50995947346/artifacts/17520484263) was built from exact source `9f8b1e0b4b2c3201f67c4ec8aecc7071b1d03668`. The IPK is 25,211,502 bytes and corresponding source archive 101,263,924 bytes. Independently verified SHA-256 digests:

- IPK: `2ac90d0e9b61ace0fb2ba5e253b977f8ae5e2240fda3e67427ad658ec81c03db`
- Corresponding source: `8d65e3a82057c9a4f6129916bf00bcfb3baef956a580030d712a249e56b4835f`
- Source snapshot: `f0407fba7edfdd8d9f5c67030447f45b260fbee31b10589da25418b85045e17b`

[Host and ARM checks](https://github.com/DanielSeim/jellynative/actions/runs/50995947364), [official server contract](https://github.com/DanielSeim/jellynative/actions/runs/50995952716), [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/50995957437), stable packaging, isolated offline reconstruction and promotion rehearsal passed. macOS was skipped. The reconstructed package differed only in its main executable (SHA-256 of reconstructed IPK `d7634fe49f316db05790c54c2b5a4242ffe7441de02dd682eeda1963568952a2`).

On 2026-12-22, installation using the B4 root profile verified the original IPK digest on the television. The running native executable matched SHA-256 `6e6e1aa5a3781bcf33433731031ecd5dea22a0cbed495e2b47a9764c6f3b3a3d`, the storage helper matched `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73`, and the app ran jailed as UID 5489. The original account remained in the chooser; device tests used a separate synthetic account and unmodified Jellyfin 10.11.11.

| Physical check | RC10 observation |
| --- | --- |
| Single-row library navigation | German music header initially showed Alben, Vorschläge, Albuminterpreten and Interpreten with right chevron. Directional input reached Wiedergabelisten, Titel and Genres, with complete labels and a left chevron. Selecting Titel opened the first 60 of 63 synthetic tracks. Six left inputs returned focus to Alben. No wrapping or clipped visible tab labels was observed. After original FLAC playback started in fullscreen and was paused, Back returned to the library with the additional Player shortcut. Six right inputs again reached Genres, with complete labels and all four utility icons visible; reopening Player and pressing Stop removed that shortcut. |
| Paused audio track change | H.264 synthetic fixture paused at visible frame 7.833 s, German AAC mono selected. Choosing English AAC mono restored a visible paused frame at 0.333 s without pressing Play. The server reported DirectPlay, no transcoding, paused at 0.291 s. This verifies recovery from black buffering; precise long-GOP position restoration remains open. A later sign-out of the synthetic account left the old settings page visible; repeating confirmation before restart cleared the local sign-in and the previously retained profile was no longer offered. RC12 corrects and physically rechecks both the sign-out landing and the subsequent sign-in. |

The initial-seek mailbox race correction merged after this candidate and has separate green host, ARM and Linux/Windows simulator evidence in [PR 227](https://github.com/DanielSeim/jellynative/pull/227). It is not part of this installed IPK. Developer Mode installation and rollback without root remain pending. Pointer interaction, native speed and aspect controls, precise arbitrary-GOP seek, complete performance and traffic acceptance and subsequent stable publication remain open.

### Release candidate RC9

The [RC9 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50984658571/artifacts/17515739408) was built from exact source `23f7b9eebe33311da1fde3f6c6ea9b0bac30efde`. The IPK is 25,223,880 bytes and corresponding source archive 101,260,446 bytes. Independently verified SHA-256 digests:

```
43c631227e90213d851faf920556a49e72b146eab8a0c7e481a6551ec6134be8  io.github.danielseim.jellynative_1.0.0_arm.ipk
1446a9bf0b534d1f037dce5cdff749125fd92abea91d2c4af7123a482403c911  nativejelly-source-1.0.0.tar.gz
```

[Host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/50984657510), [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/50984661395), [Linux and Windows simulator](https://github.com/DanielSeim/jellynative/actions/runs/50984664921) and [package, source reconstruction and promotion rehearsal](https://github.com/DanielSeim/jellynative/actions/runs/50984658571) passed, with macOS skipped. The source snapshot is `9132e154ffdbb269956483a2ae40f25b2ac48e04412106f10948fb1672c6a076`. The isolated offline rebuild passed with a different main executable digest, and unchanged package-entry metadata. The manifest declares `rootRequired: false`.

On 2026-12-22 the same original IPK was installed via the OLED B4 root profile on webOS 10.2.2, after verifying the package on the television. The running executable matched `aa99ee500541b39cc51c382eab2c1105258872ddb13ac1bbd51742d8c51e6716`, the storage helper matched `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73`, and the app ran jailed as UID 5489.

An isolated Jellyfin 10.11.11 server and ordinary disposable user were used for all playback. The hardware D-pad opened Add user, Change server, the native webOS keyboard, HTTP consent and Quick Connect. The server independently confirmed the native 1.0.0 session. The existing user remained in the roster. All playback requests below used the generated fixture library.

| Physical check | RC9 observation |
|---|---|
| H.264 SDR | Original 640 x 480 AAC film, server DirectPlay, no transcoding. Starfish reported loadCompleted and exported-window placement success. Pause at 22.624 s, rewind to server position 10.666 s, actual burned-in frame timestamp 10.708 s, resume and Back. The 960 x 540 capture had picture bounds x=120 through 839, matching Auto in the official webOS app 1.2.6. |
| HEVC HDR10 | Original 3840 x 2160 HEVC/E-AC3, DirectPlay, advancing position 8.124 s. Native VDEC connected to MAIN at 3840 x 2160 and 23.976 fps. Device videooutput getStatus reported hdrType HDR10, primaries 9, transfer 16 and mastering metadata. |
| HEVC Dolby Vision | Original 3840 x 2160 Profile 8.1 HEVC/E-AC3, DirectPlay, advancing position 7.999 s. Starfish declared profile 8 and reported DolbyVision. Device videooutput getStatus separately reported native VDEC to MAIN at 3840 x 2160 and 24 fps with hdrType DolbyVision. These are firmware-reported modes, without an external panel color measurement. |
| Subtitles and audio | The generated German and English external SRT captions were physically captured on the original H.264 video after remote selection. Switching the paused English AAC track to German selected the new stream and restored moving video after Play, but the timeline restarted near the earlier keyframe (about 1.4 s after resuming from 8.3 s). The paused native reload showed persistent buffering until Play. This is a remaining playback regression. |
| Original FLAC stereo | The 24-bit / 96 kHz two-channel source played in the automatic fullscreen music player. The server reported DirectPlay, no transcoding, and pause at 5.216 s. PulseAudio reported a nativejelly sink input of s32le, 2ch, 96000 Hz. |
| Original FLAC mono | Remote Next opened the 16-bit / 44.1 kHz mono source. DirectPlay, no transcoding, pause at 2.345 s, PulseAudio nativejelly input s16le, 1ch, 44100 Hz. The Player header shortcut resumed the track; Back retained playback and natural transition to the third original track. Stop removed the active session and the header shortcut. |
| Audio output | Native PCM reached the B4 system mixer at the original rate and channel count for both FLAC files. The active pcm_output sink was s16le, 2ch, 48000 Hz for both. The television mixer changes the downstream format; external bit-perfect output is not established. |
| Present pacing | Eight running SDR heartbeat samples showed loop=60, fps=60 or 61, dropped=0. Paused samples also showed 60 or 61 fps. These are UI present counters, separate from the decoded video's frame rate. Cold launch and input-to-photon timing remain unmeasured. |

Developer Mode installation and rollback without root remain pending. Magic Remote pointer, full single-server pixel comparison, external bit-perfect audio output, arbitrary-GOP seek and paused audio reload recovery, playback speed, aspect ratio selection, device traffic and the additional settings/administrator checks remain open. Stable publication and subsequent catalog review remain pending.

### Release candidate RC7

The [RC7 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50934409215/artifacts/17495443587) was built from exact source `face9a21954b3107ce0a4a7751bd89d1a8a831fd`. Its ARMv7 IPK is 25,223,728 bytes and the corresponding source archive is 101,258,653 bytes. Independently verified SHA-256 digests are:

```
fa00b966dbe29cfff843d250b60208da8d419b109a6cb8f1351a4f10ce086c42  io.github.danielseim.jellynative_1.0.0_arm.ipk
5ab8ae9d95646d81a1113a5f67a3270b75430bb3465677eb24245305e7afcc60  nativejelly-source-1.0.0.tar.gz
```

- [Exact host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/50934408589) passed (5,724 default and 5,854 host-simulator unit tests, zero failed and 44 ignored in each suite).
- The [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/50934412460) and [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/50934416706) passed from the same commit, with the optional macOS job skipped.
- [Package and source verification](https://github.com/DanielSeim/jellynative/actions/runs/50934409215) passed stable package validation, firmware compatibility, the candidate checksum gate, isolated offline source reconstruction and release promotion rehearsal. The source snapshot SHA-256 is `ab2c558ea7e57d3b5b554605197f502f3c8c23c4496c9cf187bdf3f7ea33d9f5`. The rebuilt IPK SHA-256 is `33bb2dd4aa1d3a1c7e20de3a175e83d6269c2397be736d13188b7aa7b7966207`. The offline rebuild succeeded and differed only in the main native executable, with unchanged package-entry metadata. Use the original IPK digest above for acceptance.

RC7 also includes native signed administrator refresh, external subtitle editing, metadata editing, artwork editing, movie Identify, and the stock nested More menu. The [final signed native proof](https://github.com/DanielSeim/jellynative/actions/runs/50932248624) verified staged draft preservation, reload after actual backdrop deletion, ordinary-viewer exclusion and exact confirmed media deletion (HTTP 204). The manifest declares `rootRequired: false`. On 2026-12-22 the B4 became reachable through its existing root SSH profile. A first SSH transfer was interrupted; the retry used a temporary LAN HTTP endpoint and verified the original package digest on the television before installation. The installed and running native executable SHA-256 was `6e30978ce0f340a1e3bb1b6dd843602a2cad602880fc26bf17375c189c27f5df`, and the separately installed storage helper matched `00b77de6c1225db0664e2b2f52ddd15005e7db078e8913101ab64286b1126e73`. The app ran in its own jail as UID 5489, started with `features=release`, and exposed no runtime FIFO. The German Home loaded the existing sign-in and the webOS network input service moved focus through Home, opened account settings and Add user, then returned without changing the existing account. The separate official Jellyfin app ID remained present. No playback of the existing account was initiated. Rootless Developer Mode installation, physical video-plane and HDR/Dolby Vision, original FLAC hardware output, Magic Remote pointer, full pixel comparison, rollback and performance remain pending. Native stock playback speed, aspect ratio and precise arbitrary-GOP seek require further hardware validation. Local image/subtitle upload, other media-type administrator forms and live provider matches are also open. Stable publication and the Homebrew catalog detail-page check await acceptance.

### Release candidate RC6

The [RC6 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50895897801/artifacts/17479402169) was built from exact source `617ccce5c9b66a18a52d2222148dafb36cf220f6`. Its ARMv7 IPK is 24,976,930 bytes and the corresponding source archive is 101,188,258 bytes. Independently verified SHA-256 digests are:

```
c18198acea28c397a3b4358a3d3c89616d5ca46be7c5e28657c0784d68171aeb  io.github.danielseim.jellynative_1.0.0_arm.ipk
6ec95968b47123abde419019bfa88dd267590819d710c062ee34bf1710a9f54f  nativejelly-source-1.0.0.tar.gz
```

- [Exact host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/50895895906) passed (5,713 default and 5,843 host-simulator unit tests, zero failed and 44 ignored in each suite).
- The [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/50895900402) and [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/50895904589) passed from the same commit, with the optional macOS job skipped.
- [Package and source verification](https://github.com/DanielSeim/jellynative/actions/runs/50895897801) passed stable package validation, firmware compatibility, the candidate checksum gate, isolated offline source reconstruction and release promotion rehearsal. The source snapshot SHA-256 is `0a527792f3019c98683593c8f491f9573b8bd7a07bfa2c75778962f758a49617`. The rebuilt IPK SHA-256 is `5e15ce1c1046a73cd2134b3ff5f0eb6314389c036168f104dbc5fe0bcf368bc2`. The offline rebuild succeeded and differed only in the main native executable, with unchanged package-entry metadata. Use the original IPK digest above for acceptance.

RC6 adds the native stock video and music control geometry, signed queue reporting and group controls, combined embedded/external text subtitles, chapter navigation, native repeat and selected series suffix, typography and Active Recordings. Its manifest declares `rootRequired: false`. On 2026-12-21 the B4 SSH port was unreachable and no device installation or playback was initiated. Rootless installation, physical video-plane and HDR/Dolby Vision, original FLAC hardware output, remote and pixel comparison, rollback and performance remain pending. Stable publication and the Homebrew catalog detail-page check await acceptance of this exact IPK.

### Release candidate RC5

The [RC5 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50813894358/artifacts/17444931730) was built from exact source `c3c4990edbe3abd37d1a951bc9d0ae09985e45c3`. Its ARMv7 IPK is 24,422,860 bytes and the corresponding source archive is 100,713,785 bytes. Independently verified SHA-256 digests are:

```
66588cdce084af8fcc2e74bdd7c989ac845d9aa89854efd1ec02a3a9a2b393e4  io.github.danielseim.jellynative_1.0.0_arm.ipk
9db2c6eee3e11cbb30bb1871471ffa18f0b59d36a2be9f182e1890096d509b02  nativejelly-source-1.0.0.tar.gz
```

- [Exact host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/50813892597) passed (5,690 default and 5,820 host-simulator unit tests, zero failed and 44 ignored in each suite).
- The [official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/50813903302), [Linux simulator build and launch](https://github.com/DanielSeim/jellynative/actions/runs/50813897869/job/156818794343) and [Windows launcher syntax](https://github.com/DanielSeim/jellynative/actions/runs/50813897869/job/156818793929) passed. The optional macOS job remained cancelled, so the aggregate simulator workflow records a failure despite both requested checks passing.
- [Package and source verification](https://github.com/DanielSeim/jellynative/actions/runs/50813894358) passed the firmware compatibility checks, candidate checksum validation, isolated offline reconstruction and release promotion rehearsal. The source snapshot SHA-256 is `dd801407d5f917e38b3cdc7402ffe5fd4745ed37a3e249f751a6875c7bed5131`. The rebuilt IPK SHA-256 is `aea127c036c1269475fc1f82644d033a77f785ef4b38646855b67cc0f5d2bb69`. Only the main native executable differs inside the package and its metadata is unchanged. The original verified checksum above identifies the artifact intended for acceptance.

RC5 includes the stock subtitle appearance and preview, paged movie, television, music and Live TV catalogues, signed screensaver and artwork settings, all six stock display themes, staged Home and Playback preferences and the My Media safeguard. The manifest declares `rootRequired: false`. Exact-package physical B4 and rootless installation, physical video and original FLAC playback, remote, rollback and performance remain pending. Stable publication and the Homebrew catalog detail-page check remain conditional on that acceptance.

### Release candidate RC4

The [RC4 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50752149282/artifacts/17417382126) was built from exact source `f6efbb5245325b19a81ed7f6ab8da6dd2a42e8de`. Its ARMv7 IPK is 23,280,890 bytes with SHA-256

```
cc352c879c2bd9981942d580e2c279ca2f41355213827bedbcf4cd7330e1e9e2  io.github.danielseim.jellynative_1.0.0_arm.ipk
b4e224bfded7385e952f947c13903a2efe2f9bf1338f492cf031ec21ddac38f9  nativejelly-source-1.0.0.tar.gz
```

- [Exact host and ARM CI](https://github.com/DanielSeim/jellynative/actions/runs/50752886382) passed (5,671 default and 5,801 host-simulator unit tests; zero failed and 43 ignored in each suite).
- [Official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/runs/50752890420) and [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/50752152330) passed against that source. macOS replay was excluded.
- [Package and source verification](https://github.com/DanielSeim/jellynative/actions/runs/50752149282) passed the firmware compatibility gates, the manifest hash check, isolated offline reconstruction and promotion rehearsal. The rebuilt IPK hash is `da0024ad1f75769fefa8205d755b85cc6a1e1dc06e343bc76cb747b96898282c`. The rebuild was not bit-identical; only the native executable differs inside the package. Verify and use the original IPK digest for acceptance.

RC4 includes the stock Live TV navigation, programme and channel detail, guide, recording management and settings, completed recording playback, and permission-gated media deletion that followed RC3. The candidate release notes' earlier DVR wording predates these proofs. Remaining administrative and appearance parity work is tracked in the roadmap. Physical acceptance of this exact IPK, including rootless installation, physical playback, FLAC, remote, rollback and performance, remains pending. Stable publication and the Homebrew catalog detail-page check remain conditional on that acceptance.

### Release candidate RC3

The [RC3 stable-flavor artifact](https://github.com/DanielSeim/jellynative/actions/runs/50703826365/artifacts/17398660109) was built from exact source `bd15cc93d90efd6cc523882ca29983180f5c61cf`. Its ARMv7 IPK is 23,002,668 bytes with SHA-256
`e5db7af567092ae1279f3235f4436712aa389507c6fea7fa410c2ae71ffa0c3c`.

The corresponding source archive is 99,603,725 bytes with SHA-256
`65060d83f4821acd92bacc5d21247ede284f05020635f0ad1263b1de86372b3b`.
The source snapshot SHA-256 is `af6ef857f75e91dabd53311f54a8b9d9b1df9951f38cc25fe260eeefd8adbecc`. Its separate offline reconstruction record reports PASS and a different rebuilt IPK SHA-256, with only the main native executable changed. Use the original IPK from the artifact.

- [Exact-source CI](https://github.com/DanielSeim/jellynative/actions/runs/50703794109) passed the ARM package, release-feature checks, host gates, 5,665 default-feature tests and 5,795 hostsim tests (43 ignored in each suite).
- [Official Jellyfin server contract](https://github.com/DanielSeim/jellynative/actions/runs/50703796639) passed all 13 live tests on Jellyfin 10.11.11.
- [Linux and Windows simulator checks](https://github.com/DanielSeim/jellynative/actions/runs/50703843959) passed against the exact RC3 source, including the Linux product recordings and Windows launcher syntax. macOS replay was excluded.
- [Package and source verification](https://github.com/DanielSeim/jellynative/actions/runs/50703826365) checked the original stable-flavor IPK, matching source, firmware compatibility, isolated offline reconstruction and promotion rehearsal.

RC3 is a pre-publication candidate. The earlier B4 result applies only to its earlier package digest. Record all physical checks for the RC3 digest, including Developer Mode installation without root, HDR10 and Dolby Vision, original FLAC, remote navigation, performance, privacy and rollback. Homebrew catalog submission and the Dev Manager detail-page check remain conditional on stable publication.

### Prepare a disposable Jellyfin library

Download the [verified Jellyfin test library](https://github.com/DanielSeim/jellynative/actions/runs/49563425629/artifacts/16893141867)
and check its files using `sha256sum -c SHA256SUMS`. Add its `movies`, `shows` and `music`
directories to movie, series and music libraries on a disposable Jellyfin instance. Limit the
test account to those libraries. The artifact contains synthetic media and local metadata.
To generate the same fixture layout locally, run the following command from the repository root
with Python 3.11 or later, `ffmpeg` and `ffprobe` available. The destination must be a new directory.
Run the checksum check from inside it before adding the libraries to Jellyfin.

~~~sh
python3 tests/stock_jellyfin_fixture.py --media-only ./jellynative-test-media
cd jellynative-test-media
sha256sum -c SHA256SUMS
~~~

The command generates files for import without starting a server. The [Official Jellyfin contract](https://github.com/DanielSeim/jellynative/actions/workflows/stock-jellyfin-contract.yml)
can also publish the fixture files when **Keep the synthetic files for device acceptance** is enabled.

- **Fixture Aurora** has two identifiable AAC tones and English and German subtitle sidecars.
  Check audio selection, both subtitle languages, pause, seek and resume in the native player.
- **Fixture Song 01** is stereo FLAC at 24-bit / 96 kHz. **Fixture Song 02** is mono FLAC at
  16-bit / 44.1 kHz. The CI contract verifies both complete original files and a ranged request
  against the generated bytes. Use the album to check the second page and queue order. Select
  tracks 02 and 01 in that order if testing the same playlist order as the server contract.
- Download the [verified HDR10 and Dolby Vision 8.1 clips](https://github.com/DanielSeim/jellynative/actions/runs/49565182085/artifacts/16890664836)
  and check them against the included checksums. Import them into the disposable movie library.
  Record what the TV displays in addition to the client’s playback mode. To regenerate the clips,
  select `pipe_hevc_eac3_4k_hdr10` and `pipe_hevc_eac3_4k_dovi_p8` from the pipeline tier of the
  [media fixture generator](../tests/fixtures/README.md).

When the candidate passes device acceptance, retain the successful CI run ID and installed IPK
SHA-256. Tag the exact candidate source commit. Dispatch the release workflow with the existing
tag as `rebuild_tag` and supply `candidate_run_id` and `candidate_ipk_sha256`. The promotion path
copies the accepted IPK and corresponding source from the candidate run and verifies both
before publishing. It checks the source archive commit against the tag and checks the package
digest against the recorded hardware evidence. The workflow requires these promotion inputs for
every publication of `v1.0.0`, including a repeat publication after a failed run.

Record candidate acceptance results in the pull request that tracks the release evidence. Use
disposable accounts or synthetic media. Keep tokens, passwords and private server addresses out of
screenshots and logs.
