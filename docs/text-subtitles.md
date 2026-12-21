# Shared text subtitles

Embedded SRT/SubRip, WebVTT and mov_text, and external SRT/WebVTT, now use the same
`player::text_ass` converter and pinned libass worker as authored ASS/SSA. Basic italics,
bold, underline, SRT colours, line breaks and alignment survive conversion; WebVTT
entities are decoded, metadata blocks are skipped, and `line:0` places a sign at the top.
Other WebVTT positioning and CSS are not implemented. Authored ASS/SSA remains intact.

Track and forced-caption selection share the same delivery path. The viewer can withdraw supported soft formats or request burning during video conversion through the native Subtitles form. An external
Jellyfin subtitle is downloaded once; server-burned selections suppress every client
subtitle path. External scripts survive backward seeks and Off/On. Embedded tracks
retain a bounded read-ahead/history window and raw packet identities across seeks and
same-media demux reopens. Late producers cannot publish into a different media generation.

For each vertical alignment class, the newest active cue wins. A longer older cue resumes
when its shorter replacement expires; top signs and bottom dialogue can coexist. External
timestamps are quantized down to libass centiseconds, at most 9.999 ms early.

The six stock text sizes, normal/bold weight, ten stock text colors and native position update the synthesized headers. The default is normal white text. Authored inline SRT styling can still override the default for individual spans; authored ASS/SSA and bitmap subtitles retain their own styling. Tone and timing offset retain their existing controls. The stock form now stages a 33-position line slider (-16 to 16, default -3) and renders the selected native font in both the gradient sample and the non-modal full-screen preview. Focusing the slider temporarily shows the preview, and the Preview checkbox pins it over the form while remote navigation and Save remain available. Samples use a separate bounded ASS worker and never replace the active playback renderer. Negative lines anchor default dialogue to the bottom; nonnegative lines anchor it to the top with 1.35 text-height spacing. The legacy Low/Middle/High control remains available in the player and choosing a rung supersedes an exact line. Explicit authored top and middle cues retain their placement. The stock Auto, Custom and Native styling modes and five shadow choices are staged with the text appearance. Auto and Custom use the selected native text style; Native uses the default text style during playback while retaining the saved selections. The synthesized libass outlines and shadows approximate the stock CSS effects, with authored ASS/SSA and bitmaps unchanged. The seven stock font categories select Inter or a pinned, unmodified portable equivalent (Courier Prime, PT Serif, IBM Plex Mono, Kaushan Script, Comic Neue, Alegreya Sans SC). Only the selected extra family is loaded by the text-origin renderer, with existing per-script fallbacks. Kaushan Script has one regular face; native synthetic bold is available. Authored font selection stays independent. Embedded restyles share event/font allocations. Conversion and expanded-view payload copies
run without holding the source-store lock; publication rechecks the media generation and
keeps the latest header if a style pick changes during the build. Large external scripts are
rejoined on a worker; the old look remains until the new revision publishes. Text captions
use the UI canvas while authored ASS uses the video viewport. With the transport open,
bottom text moves up; top/middle cues stay. A compositor region merging top and bottom
content conservatively stays still. Native parsing, font loading and rasterization stay off
the UI thread, and unchanged native regions retain their texture uploads.

Charset order is BOM (including UTF-16), valid UTF-8, then pure-Rust `chardetng` and
`encoding_rs`. BOM decisions persist across embedded packets. Other embedded decisions
settle after 160 non-ASCII bytes; language tags supply hints, while unqualified Chinese
leaves GBK versus Big5 to the bytes. Whole sidecars are detected in one pass. Detection is
probabilistic, especially for short untagged cues; it is not a promise to identify every file.

Bounds remain explicit: external downloads are 4 MiB, synthesized scripts fit the native
8 MiB / 20,000-event limits, and one embedded packet is at most 256 KiB. Embedded raw text
and its expanded ASS view share the per-track budget derived from a 16 MiB global event
allowance; each holds at most half its share, with at most 512 raw cues per text track.
Under expansion pressure, the view favours the subtitle clock before distant cues. Fonts,
image subtitles and native pixel caches retain their existing separate bounds. Oversized
external conversions show the existing subtitle failure notice.

Adapted from upstream [charset detection #708](https://github.com/GLinnik21/plx-native/pull/708)
and [shared sidecars #734](https://github.com/GLinnik21/plx-native/pull/734), with the text
converter from the related libass series. This port retains the existing longer-cue resume
semantics and native size limits; it does not import upstream's long-script windowing.
