# VA-API drivers on this machine

> **TL;DR:** this project encodes and decodes with **iHD** (`intel-media-driver`).
> The **i965** driver (`libva-intel-driver`) is installed on this box and is
> *broken* for this workload — it drops frames and once aborted mid-encode. The
> app forces `LIBVA_DRIVER_NAME=iHD` at startup to escape the ambient `i965`
> setting. Nothing in this repository should recommend i965.

## The two drivers

| | package | state here | what it does for us |
|---|---|---|---|
| **iHD** | `intel-media-driver` | works | H.264 decode **and** encode, complete output |
| i965 | `libva-intel-driver` | installed, broken | loses pictures, aborts in `i965_MapBuffer2` |

Both are installed on this machine. Only iHD is used.

## Why the app forces iHD

`/etc/environment` on this box sets:

```
LIBVA_DRIVER_NAME=i965
```

so every process — including this editor — inherits the archived driver unless
it says otherwise. `core/src/lib.rs` (`select_vaapi_driver`) therefore sets
`LIBVA_DRIVER_NAME=iHD` before any VA-API device exists and prints:

```
VA-API driver: iHD (overriding i965)
```

It is called from the thread that constructs the renderer, before the first
libva call, so no other libva call can race it. `HWA_VAAPI_DRIVER` chooses a
different value; `HWA_VAAPI_DRIVER=inherit` leaves the environment alone (do
this only to reproduce the old i965 numbers).

The user-level `~/.config/environment.d/99-vaapi.conf` also sets iHD, which is
consistent with the app. `/etc/environment` is root-owned; if you want to fix it
globally, `sudo sed -i 's/i965/iHD/' /etc/environment` (the app does not need
it — it overrides either way).

## The evidence

Same 1080p30 Jellyfish clip, 899 frames, same silicon:

| encoder / driver | fps | written → decodable |
|---|---|---|
| `h264_vaapi` via **i965** | 26.8 | 899 → **817** |
| `h264_vaapi` via **iHD** | **45.1** | 899 → **899** |
| libx264 `ultrafast` | 52.0 | 899 → **899** |

Isolation test — 899 synthetic **black** frames piped straight into ffmpeg, with
no decoder, no grade, no readback and nothing of this project in the path:

```
i965: 899 written → 898 packets → 840 decodable
iHD:  899 written → 899 packets → 899 decodable   (3 runs, 3 clean)
```

i965 dropped input frames and once aborted on:

```
i965_drv_video.c:3433: i965_MapBuffer2:
Assertion `coded_buffer_segment->base.buf' failed.
```

leaving an mp4 with no moov atom. iHD does the same work on the same silicon
without losing a frame.

## iHD's teardown abort (known, worked around)

iHD aborts during teardown (`free(): invalid pointer`) **after** the muxer has
finished, so a complete file arrives with a non-zero exit status. Exports
therefore treat the file as the source of truth, not the exit status: the frame
count is verified with `ffprobe -count_frames` and a clean count is reported as
success with a note. Do not "fix" this by ignoring the file check.

## Hard scrubbing can fail one surface sync (handled)

Dragging the playhead hard enough makes iHD fail `vaSyncSurface` for one frame:

```
[AVHWFramesContext @ ...] Failed to sync surface 0x2: 1 (operation failed).
av_hwframe_map failed (-5); skipping the frame and clearing the import cache.
```

It is reproduced by `editor_export <clip> scrub 12` (1–3 times per 12 s of hard
scrubbing, ~410 frames presented, 0 errors). Mapping the same frame again fails
with the same `-5`, so the surface really is unusable, not merely late — the
renderer skips that frame, clears the import cache and carries on. This is not
a seek bug and not something to make fatal: a fatal return here once stopped
the picture for good while the frontend kept taking pointer events.

## Broadwell has no low-power encoder

Intel's platform table lists BDW as **`D/Es`** for AVC — decode plus
PAK+shader encoding, never `E` (VDENC/HuC). Broadwell genuinely has no
low-power fixed-function encoder, so the encoder shares its 24 EUs with compute
work. It also says BDW encoding exists only in the **Full-Feature** build,
which is what Arch ships as `intel-media-driver`; the Free-Kernel build exposes
decode only. A claim that iHD supports AVC encode only from Broxton onwards is
**wrong**, and it is what once made the hardware look finished.

## Throughput is not correctness

`proc 3.5 + rb 6.5 + pipe 2.6` was a true measurement of throughput on a
stream that was quietly losing 27 % of its pictures. **A throughput number and a
correctness number are different claims, and the i965 encoder only ever
satisfied the first.** Pair them in the same run, and when a component is
written off as "the hardware", check which driver is actually loaded.

## Vulkan is HasVK, not ANV

Mesa 26.3's ANV ICD (`/usr/share/vulkan/icd.d/intel_icd.json`) exposes **no
Broadwell device** on this machine; `vulkaninfo` with
`VK_ICD_FILENAMES=…/intel_icd.json` fails with "Failed to detect any valid
GPUs". The device comes from **HasVK** (`intel_hasvk_icd.json`, API 1.3.363).
That is why the README's device table says HasVK. Do not force ANV.

## Checklist when a VA-API problem appears

1. `LIBVA_DRIVER_NAME=iHD vainfo` — confirm `H264High` has
   `VAEntrypointEncSlice`; `LIBVA_DRIVER_NAME=i965 vainfo` for comparison.
2. Confirm the app printed `VA-API driver: iHD` at startup.
3. Export and check the frame count in the log/files; a non-zero exit with a
   complete file is the known teardown abort, a short file is a real bug.
4. If you changed `HWA_VAAPI_DRIVER`, unset it and retry before blaming code.
