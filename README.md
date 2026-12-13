# Broadwell Video

A hardware-accelerated video editor built around one specific machine: an Intel
HD Graphics 5500 (Broadwell GT2, Gen8, 24 EU, 15 W) driving a 1366×768 laptop
panel on CachyOS with KWin on Wayland.

![GPU](https://img.shields.io/badge/GPU-HD%20Graphics%205500-2b6cb0)
![Vulkan](https://img.shields.io/badge/Vulkan-HasVK%201.3-6b46c1)
![VA-API](https://img.shields.io/badge/VA--API-iHD-2f855a)
![UI](https://img.shields.io/badge/UI-Svelte%205%20%2B%20wgpu-d53f3f)


Svelte 5 front end, Rust back end, Tauri v2 IPC, and a native wgpu surface
composited as a Wayland *subsurface* inside the Tauri window — one window, zero
copy, no X11.

![The editor playing 1080p H.264 in a 1440x600 preview pane, with the timeline below](docs/editor-v1.png)

The screenshot is the real thing: 1080p H.264 at source frame rate in the top
pane, Blender-styled timeline in the bottom 300 px, play/pause/seek/scrub over
Tauri IPC. The black bars either side of the video are the letterbox working —
16:9 video in a 2.4:1 pane.

![The editor in use: clips on the timeline, the playhead moving, the grade and transform panels, and an export running to completion](docs/editor-demo.gif)

Forty-eight seconds of it being used, from
[docs/editor-demo.gif](docs/editor-demo.gif) — scrubbing, cutting clips, dragging
and trimming them on the timeline, grading, moving and resizing the picture with
the handles over the preview, undo, and an export that ends with its frame count
verified against the file.

**Where to read next:** [AGENTS.md](AGENTS.md) for how to work in the repo,
[docs/drivers.md](docs/drivers.md) for the VA-API and Vulkan driver story,
[docs/architecture.md](docs/architecture.md) for how this compares with the
industry's editorial model.

## Quick start

### What you need

Arch / CachyOS:

```fish
sudo pacman -S --needed base-devel rustup bun ffmpeg mesa vulkan-intel \
    intel-media-driver libva-intel-driver \
    webkit2gtk-4.1 gtk3 libsoup3
```

- **`intel-media-driver` is the one that matters.** It provides **iHD**, which
  this project decodes and encodes with. `libva-intel-driver` (i965) is optional
  and only useful for reproducing the old, broken numbers — see
  [docs/drivers.md](docs/drivers.md).
- `ffmpeg` must ship the `libavcodec`/`libavformat`/`libavutil` pkg-config files
  (Arch's does). The Rust build links them through `ffmpeg-sys-next`.
- Rust 1.97+ (edition 2024) and Bun. `rustup default stable` is enough.
- A **Wayland** session. The preview is a `wl_subsurface`; there is no X11 path.
- Your user must be able to open `/dev/dri/renderD128` (the `render`/`video`
  groups).

### Build and run

```fish
git clone https://github.com/reold/broadwell-video
cd broadwell-video/editor
bun install
bun run tauri dev
```

`tauri` is a dev dependency, not a global command — run it through Bun from
`editor/`. The first build takes about **6 minutes** on this laptop and leaves
roughly **5 GB** in `target/` **at the repository root** (the Cargo workspace's
target, not `editor/src-tauri/target`).

For a self-contained binary (frontend embedded, no dev server):

```fish
cd editor
./node_modules/.bin/tauri build --debug --no-bundle
HWA_VIDEO=~/Downloads/jellyfish-15-mbps-hd-h264.mkv ../target/debug/hwa-editor
```

Do **not** run a plain `cargo build -p hwa-editor` binary on its own. A debug
`cargo` build is a **dev-mode** binary: it loads the UI from
`http://localhost:1420`, so without `bun run dev` you get the video subsurface,
no HTML controls, and `connection refused` in the top-left.

A release build (much snappier at runtime; `lto = true` makes it a long build):

```fish
cd editor
./node_modules/.bin/tauri build --no-bundle
```

`HWA_VIDEO` picks the clip; it defaults to
`~/Downloads/jellyfish-15-mbps-hd-h264.mkv`.

### What a healthy start looks like

```
wgpu on subsurface: 1440x600 Rgb10a2Unorm @ Vulkan
VA-API driver: iHD (overriding i965)
Video: 1920x1080 @ 29.97 fps, duration 30030 ms
[22:37:04] loop 29.9/s | iter 33.46 ms | render 10.44 = chase 0.3 + map 2.6 + rest 0.0 + present 7.4 | ... | pos 00:00:05:25 / 00:00:30:00 | playing true | cache h60 m0 sz5
```

`Gtk-Message: Failed to load module "appmenu-gtk-module"` is harmless and
appears on stock KWin.

### Before you believe a change

```fish
./scripts/verify.sh          # tests, type checks, debug builds
./scripts/verify.sh --full   # also the release-only export harness
```

## What works

| | |
|---|---|
| 1080p H.264 playback at source frame rate | works |
| Aspect-correct letterbox, including non-square pixels | works |
| Play / pause / seek / scrub at display rate | works |
| Timeline clips: split at playhead, trim, delete | works |
| Grade effect chain and transform (scale / position / rotation) | works |
| Filter looks: nine presets and eight CC0 3D LUTs, with a strength | works |
| Undo / redo (gesture-based grouping) | works |
| Hardware `h264_vaapi` export, in-process, frame-count verified | works — the default |
| Audio | not started |
| Transitions, multi-track, compositing | not started |
| Effects beyond Grade | not started — the chain has one variant |

### Bucket list

Procedural, Motion Canvas-style clips (code that computes values from time,
animated layouts, image animations) are not part of this MVP. Two decisions keep
the door open: a clip's source should be an enum (`MediaFile | Generated`) rather
than "clip = video file", and effect parameters should be evaluated as functions
of timeline time rather than constants. Rendering is the easy part on this
hardware — procedural scenes involve no video decode at all.

## The machine

Every design decision below follows from these constraints. None of them are
negotiable on this hardware.

| | |
|---|---|
| iGPU | Intel HD Graphics 5500 (Broadwell GT2, Gen8, 24 EU, 900 MHz, 15 W PL1) |
| Memory | 12 GiB DDR3L-1600, asymmetric 8 GiB (2R) + 4 GiB (1R), ~15 GB/s effective |
| Display | 1366×768 laptop panel, 60 Hz, Wayland + KWin |
| Vulkan | API 1.3 via **HasVK** (Mesa's trimmed Gen7/8 driver), not ANV — ANV exposes no BDW device in Mesa 26.3 |
| Missing | no bindless descriptor indexing, one queue family only, no ASTC HDR |
| Present | `VK_KHR_timeline_semaphore`, `sync2`, `buffer_device_address`, `external_memory_dma_buf`, `image_drm_format_modifier`, `shaderFloat16`, `shaderInt16`, `sampler_ycbcr_conversion` |
| VA-API | **iHD** (`intel-media-driver`) for H.264 decode + encode; i965 is installed but broken here |
| Broken | the old i965 VPP block corrupted 1080p60 incompressible content; this pipeline bypasses VPP by importing NV12 as two planes |

iHD is the driver, not i965. The app forces it at startup because the ambient
environment says otherwise. Details, evidence and the teardown quirk:
[docs/drivers.md](docs/drivers.md).

## Architecture

For how this compares with what Apple's media stack and the editorial industry's
standard timeline model actually do — and what that says about where this code
should go next — see [`docs/architecture.md`](docs/architecture.md).

```mermaid
flowchart LR
  A[H.264 file] --> B[iHD VA-API decode<br/>NV12 surface]
  B --> C[av_hwframe_map<br/>DRM_PRIME: Y R8, UV GR88]
  C --> D[grafting DMABUF import<br/>wgpu R8Unorm + Rg8Unorm]
  D --> E[grade.wgsl<br/>BT.709 YUV to RGB, grade]
  E --> F[blit.wgsl<br/>letterbox]
  F --> G[wl_subsurface<br/>present]
  subgraph zero copy [no CPU copy]
    B --> C --> D
  end
```

### The Wayland subsurface is the centrepiece

The wgpu surface is a `wl_subsurface` of GTK's top-level `wl_surface`, created
from the same `wl_display` GDK is already using (`Backend::from_foreign_display`
— no second connection). It is placed **below** the parent so the webview draws
on top, given an **empty input region** so every click and drag reaches the
webview, and set to **desync** so its commits do not wait on the parent.

Tauri's `build_as_child` needs an X11 window handle and does not work on
Wayland, and a second top-level window is not the same thing. This is how
Firefox, Chrome and Slint do it. See
`editor/src-tauri/src/wayland_subsurface.rs`.

### Scrubbing

The event loop runs at the video's frame rate during playback, but switches to
display rate while a seek is outstanding or was serviced in the last 400 ms —
pacing a scrub to 29.97 fps caps updates at 30/s, which is what made dragging
feel like single-digit refresh. Pace selection is `wants_display_rate()` in
`core/src/renderer.rs`, unit tested including the case that matters most: a
landed chase must hand pacing back to the video, or the rest of the window
would fast-forward the film.

Inside a frame, the seek and the decode share a 6 ms budget and whatever the
decoder has reached is presented, so a drag never blocks until a seek lands on
its exact frame. The image trails the pointer slightly and catches up over the
next iteration or two. The stats line reports `presents/s`, `seeks/s` and
`chase ms` (how far the displayed frame is from the playhead) so this is
measurable rather than a matter of opinion.

## Export

The Export button hands the render loop to an in-process VA-API encoder: each
iteration decodes a frame, grades it through the packed export shaders
(`grade_y.wgsl`, `grade_uv.wgsl` write 4 Y samples and 2 UV pairs per `R32Uint`
texel, so the readback is a `memcpy` per plane), and copies the result into the
encoder's own surface through a staging buffer on the GPU. The picture never
reaches the CPU.

```mermaid
flowchart LR
  R[renderer frame] --> P[grade_y / grade_uv<br/>packed R32Uint planes]
  P --> H[GPU staging copy]
  H --> V[VA-API surface pool]
  V --> E[h264 encoder]
  E --> M[libavformat muxer]
  M --> C[ffprobe frame count]
```

The encoder is opened with libavcodec, takes a surface from its own pool per
frame, and is muxed with libavformat. Pipeline depth is **one picture** on
purpose: depth above one makes the driver drop pictures (and the GOPs that
reference them), and the imports of the encoder's surfaces are cached per
surface rather than made per frame.

Every export is **verified rather than assumed**: `ffprobe -count_frames`
counts what is actually in the file before the export is called done, and a
short count is reported as a failure naming the cause. iHD aborts during
teardown after the muxer has finished, so a complete file with a non-zero exit
is success with a note — the file, not the exit status, is the source of truth.
See [docs/drivers.md](docs/drivers.md).

The output path defaults to `<clip>-export.mp4` beside the source, so the button
works without typing anything and cannot overwrite the original. The preview
pane holds its last frame while an export runs; export takes priority over
preview pacing, and back-pressure comes from the encoder rather than a sleep.

The separate `hwa-preview` binary keeps the old **subprocess** export path
(child `ffmpeg`, packed NV12 down a pipe), so the old numbers stay reproducible:

| variable | default | why |
|---|---|---|
| `HWA_EXPORT_ENCODER` | `vaapi` | hardware encode through the child |
| `HWA_EXPORT_VAAPI_DRIVER` | `iHD` | i965 is archived and loses frames |
| `HWA_EXPORT_X264_PRESET` | `ultrafast` | fallback encoder; 52 fps, 90 MB vs `veryfast`'s 21.9 fps, 55 MB |
| `HWA_EXPORT_GOP` | `30` | with `-bf 0` a drop costs up to one GOP; measured, 186 pictures lost at `-g 30` against 45 at `-g 15` |

## Measured performance

```mermaid
xychart-beta
  title "Export throughput (fps, in-process VA-API)"
  x-axis ["720p30", "1080p30"]
  y-axis "fps" 0 --> 210
  bar [197, 91]
```

```mermaid
pie title Frame budget at 1080p (ms)
  "Blit + present" : 6.0
  "Import + acquire" : 2.8
  "Grade" : 0.5
  "Decode" : 0.4
```

1080p H.264 on this machine:

| Stage | Cost |
|---|---|
| VA-API decode | 0.2–0.4 ms |
| Import + acquire barrier (cache hit) | 2.0–2.8 ms |
| Grade compute | ~0.5 ms |
| Blit + present to subsurface | ~6 ms |
| **Total per frame** | **~9.4 ms** |

Export throughput, in-process `h264_vaapi` (CQP 22, no B-frames, GOP 60), over
900 frames:

| Content | Rate |
|---|---|
| 1080p30 real content | 72.8 fps measured over 900 frames; later runs of the same harness reached ~91 fps |
| 720p30 | 120–126 fps measured earlier; **196.9 fps** in a fresh harness run (debug build, transcoded content, 900/900 frames verified) |

The old subprocess path measured 45.1 fps at 1080p30; the in-process encoder
removed the pipe and the readback (45.1 → 72.8 fps). Pipeline depth and
per-surface import caching are what keep it complete as well as fast.

Effect budget, measured by chaining no-op compute passes:

| Chained passes | Pipeline |
|---|---|
| 0 | 167 fps |
| 1 | 112 fps |
| 2 | 101 fps |
| 4 | 86 fps |
| 8 | 54 fps |

A LUT look costs about **1.6 ms per 1080p export frame**, because it is one
extra filtered texture fetch per pixel: 113.8 fps without a look against 97.1
with "Silver Rain", measured over 150 frames with `editor_export`, mean RGB
checked as well as the frame count. The table is 33³ (143 KiB); at 64³ it cost
7 ms per frame for the same picture.

Marginal cost is ~1.5 ms per chained full-frame pass. Point operations (colour
grade, contrast, curves, LUT, vignette, grain, chroma key) fuse into
`grade.wgsl` for roughly +0.05 ms each; only spatial effects (blur, sharpen,
warp) need their own passes.

## Environment variables

| variable | default | what it does |
|---|---|---|
| `HWA_VIDEO` | `~/Downloads/jellyfish-15-mbps-hd-h264.mkv` | clip opened at startup |
| `HWA_VAAPI_DRIVER` | `iHD` | VA-API driver the whole process uses; `inherit` keeps the ambient setting, `i965` reproduces the old bug |
| `HWA_TEST_VIDEO` | — | clip for `core/tests/export_throughput` |
| `HWA_TEST_CLIPS` | — | timeline spec for `preview/src/bin/editor_export`, e.g. `"0-5000,10000-15000"` |
| `HWA_TEST_SCALE` | — | preview scale for `editor_export` |
| `HWA_TEST_GRADE_AT` | — | apply grade at a timeline position in `editor_export` |
| `HWA_TEST_LUT` | — | apply a named look in `editor_export`, e.g. `"Coastal Mist"` |
| `HWA_TEST_EXPOSURE` | — | exposure override for `editor_export` (`1.0` brightens) |
| `HWA_TEST_UNDO` | — | undo scenario for `editor_export`, e.g. `delete:1` |
| `HWA_ALLOW_NO_GPU` | — | tests acknowledge a machine with no Vulkan adapter |

`HWA_EXPORT_*` is read by the `hwa-preview` subprocess exporter only; the
editor's in-process encoder is not configurable that way.

## Troubleshooting

**`error: Script not found "tauri"`.** The Tauri CLI is a dev dependency.
Run `bun run tauri dev` from `editor/`, not `tauri dev` or `bun tauri`.

**No window, or a window with no video.** This is a Wayland application; check
`echo $XDG_SESSION_TYPE` says `wayland`. On X11 the subsurface path does not
exist.

**`VA-API driver: iHD` is missing, or `vaInitialize` fails.** Install
`intel-media-driver`. If you set `HWA_VAAPI_DRIVER`, unset it. `vainfo` with
`LIBVA_DRIVER_NAME=iHD` should list `VAProfileH264High: VAEntrypointEncSlice`.

**Permission denied opening `/dev/dri/renderD128`.** Add your user to the
`render` and `video` groups and log back in.

**An export reports a short frame count.** Do not change the pipeline depth.
Check the driver first (`HWA_VAAPI_DRIVER=iHD`), then whether the file plays.
The exporter verifies with `ffprobe -count_frames`, so a short count is real.

**The build runs out of disk.** `target/` is ~5 GB debug at the repo root.
`cargo clean` and rebuild if needed — a clean debug build is ~6 minutes here,
a release build with LTO is much longer.

**Black window, no controls, `connection refused` top-left.** You are running a
dev-mode `cargo build` binary without the Vite server. Build with
`./node_modules/.bin/tauri build --debug --no-bundle`, or start `bun run dev`
first.

**`Gtk-Message: Failed to load module "appmenu-gtk-module"`.** Harmless.

## Tests

```fish
cargo test -p hwa-core                      # everything, needs /dev/dri for 5 of them
HWA_ALLOW_NO_GPU=1 cargo test -p hwa-core   # acknowledge a machine with no GPU
bun run --cwd editor check                  # svelte-check
./scripts/verify.sh                         # all of the above, one verdict
```

The GPU tests deliberately **fail** rather than skip silently when no Vulkan
adapter is present, because a skipped test and a passing test look identical in
the summary. `HWA_ALLOW_NO_GPU=1` is the explicit opt-out.

- `core/tests/letterbox.rs` — renders through the real pipeline into an
  offscreen target and asserts the exact bar geometry: letterbox, pillarbox,
  exact match, 1080p in the 1440×600 pane (video at columns 187–1252), and
  anamorphic 720×480 with SAR 32:27 producing identical geometry to 1080p.
- `core/tests/aspect.rs` — the sample-aspect-ratio maths, including the NTSC and
  PAL widescreen cases and the fallback when a stream declares no SAR.
- `core/tests/shader_validation.rs` — every WGSL file parsed and validated with
  the same naga front end `wgpu` uses.
- `core/tests/lut_gpu.rs` — with a LUT look on the clip, the preview shows what
  the CPU's `lut::sample` says the table holds, and the export reconstructs to
  the same colour as the preview. Both checked for all eight tables.
- `core/tests/export_throughput.rs` — the ignored harness above; reports fps and
  verifies the frames in the file.
- `core/src/renderer.rs` — loop pacing rules, including the playback
  fast-forward guard.

## Layout

```
core/                       hwa-core: the shared pipeline
  src/renderer.rs             decode → import → grade → blit, loop pacing
  src/gpu.rs                  pipelines, bind group layouts, letterbox uniform
  src/ffmpeg.rs               decode handles, seeking, SAR, display aspect
  src/encoder.rs              in-process VA-API encoder + muxer
  src/export.rs               the subprocess (hwa-preview) export path
  src/*.wgsl                  grade, packed export planes, letterbox blit
preview/                    hwa-preview: standalone winit + wgpu player and exporter
  src/bin/editor_export.rs    timeline/undo/grade reproducer for bugs
editor/                     hwa-editor: the Tauri app
  src/routes/+page.svelte     the whole UI
  src-tauri/src/lib.rs        commands, render loop, timing
  src-tauri/src/wayland_subsurface.rs
vendor/grafting/            patched grafting 0.6.0
docs/                       architecture, drivers, screenshots
archive/wgpu-probe/         dead prototype, do not build
scripts/verify.sh           one command, one verdict
```

## The vendored `grafting` patch

`vendor/grafting/` is a copy of `grafting` 0.6.0 with three changes in
`src/vulkan_dmabuf.rs`, all required to import NV12 planes directly:

1. `map_format` accepts `R8Unorm` and `Rg8Unorm`.
2. `map_drm_format` accepts `DRM_FORMAT_R8` (`0x20203852`) and `DRM_FORMAT_GR88`
   (`0x38385247`).
3. `acquire_from_foreign_queue` uses a fence instead of `vkQueueWaitIdle`. The
   queue-wide idle blocked on the compositor's in-flight submissions and cost
   about 1 ms of latency per frame.

`[patch.crates-io]` is declared at the **workspace root** on purpose: Cargo
ignores `[patch]` in dependencies, which is why this is a workspace at all.

## IPC surface

Commands: `get_state`, `toggle_play`, `set_paused`, `seek_to`, `log_msg`,
`greet`, `default_export_path`, `start_export`, `cancel_export`,
`split_at_playhead`, `trim_clip`, `set_effect`, `set_transform`, `undo`, `redo`.
Events: `playhead_update` carrying `{playing, position_ms, duration_ms, fps}`,
and `export_progress` carrying `{stage, frames_done, frames_total, fps, output,
error}`. Shared state is `Arc<Mutex<EditorState>>`, registered with Tauri via
`.manage()`.

## Gotchas worth knowing

- `scale_vaapi` corrupted 1080p60 incompressible content on i965; the pipeline
  bypasses VPP entirely and imports NV12 as two planes. This is historical — the
  pipeline no longer routes through VPP on any driver.
- `av_seek_frame(BACKWARD)` lands on the previous keyframe, so frames are
  pruned forward until `PTS >= target`.
- `av_hwframe_map` must run on every frame even on a texture-cache hit: it is
  what triggers the foreign-queue acquire barrier. The imported textures are
  cached on the `fstat` identity of the underlying GEM object; decoded
  `AVFrame`s are never held, or the VA-API pool starves.
- `R8Unorm`/`Rg8Unorm` are not safe as *storage* textures on HasVK. The export
  path packs Y and UV into `R32Uint` so readback is a `memcpy`.
- wgpu 30 renames that are easy to trip over: `PollType::Wait` instead of
  `Maintain::Wait`, `queue.present(texture)`, `CurrentSurfaceTexture` instead of
  `SurfaceError`, `color_space` on `SurfaceConfiguration`,
  `apply_limit_buckets` on `RequestAdapterOptions`.

## License

MPL-2.0. See [LICENSE](LICENSE).

## Acknowledgements

[grafting](https://github.com/merely-made/wgpu-graft) for Vulkan↔wgpu dmabuf
interop, [wgpu](https://wgpu.rs), FFmpeg, and the Blender dark palette the UI
borrows its colours from.
