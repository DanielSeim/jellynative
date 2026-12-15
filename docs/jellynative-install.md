# Install and verify a JellyNative candidate

JellyNative development candidates are available through GitHub Actions. The
[foundation audit](jellynative-foundation.md#observed-b4-startup) records the LG OLED B4
startup observed through an existing root connection. Standard Developer Mode installation,
physical remote operation and hardware playback remain part of the 1.0 acceptance work.

## Download and verify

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
sign-in and Quick Connect when enabled on the server. Use the full HTTPS address for a server
reached over the internet. Developer Mode sessions expire. Renew the session with LG's Developer
Mode app before expiry to keep testing sideloaded apps.

[LG Developer Mode guide](https://webostv.developer.lge.com/develop/getting-started/developer-mode-app)
and [LG CLI guide](https://webostv.developer.lge.com/develop/tools/cli-dev-guide#ares-install)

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

When the candidate passes device acceptance, retain the successful CI run ID and installed IPK
SHA-256. Tag the exact candidate source commit. Dispatch the release workflow with the existing
tag as `rebuild_tag` and supply `candidate_run_id` and `candidate_ipk_sha256`. The promotion path
copies the accepted IPK and corresponding source from the candidate run and verifies both
before publishing. It checks the source archive commit against the tag and checks the package
digest against the recorded hardware evidence.

Record candidate acceptance results in the pull request that tracks the release evidence. Use
disposable accounts or synthetic media. Keep tokens, passwords and private server addresses out of
screenshots and logs.
