# How to work in this repository

These are not style preferences. Each one is here because ignoring it cost real
time in this project, and most of the cost was mine.

## Start here

Reading this after a gap? `docs/context.md` has the state and the next step.

Two commands cover the loop:

```fish
./scripts/verify.sh                  # tests, type checks, debug builds (one verdict)
cd editor && bun run tauri dev       # the editor, with the Vite dev server
```

A self-contained binary with the frontend embedded (no Vite server):

```fish
cd editor && ./node_modules/.bin/tauri build --debug --no-bundle
HWA_VIDEO=/path/to/clip.mp4 ./target/debug/hwa-editor
```

A plain `cargo build -p hwa-editor` is a **dev-mode** binary: it loads the UI
from `http://localhost:1420`, so on its own it shows the video subsurface, no
controls, and `connection refused`.

- `tauri` is a dev dependency: `bun run tauri dev` from `editor/`, never a bare
  `tauri` (that is `error: Script not found "tauri"`).
- A clean debug build is ~6 minutes on this laptop and leaves ~5 GB in
  `target/` **at the repository root** (the workspace's target, not
  `editor/src-tauri/target`).
- The app is Wayland-only (the preview is a `wl_subsurface`). Do not "fix" a
  headless failure by adding an X11 path.

## The machine you are on

Read [docs/drivers.md](docs/drivers.md) before touching decode, encode or
driver selection. The two facts that get rediscovered the hard way:

- **VA-API is iHD** (`intel-media-driver`), not i965. `/etc/environment` pins
  `LIBVA_DRIVER_NAME=i965`; `core/src/lib.rs` overrides it to iHD at startup and
  prints `VA-API driver: iHD (overriding i965)`. i965 drops frames and aborts
  in `i965_MapBuffer2`. `HWA_VAAPI_DRIVER` changes the choice; `inherit` keeps
  the ambient one (only for reproducing the old numbers).
- **Vulkan is HasVK**, not ANV. Mesa 26.3's ANV exposes no Broadwell device
  here. Do not force `VK_ICD_FILENAMES`.
- iHD aborts during teardown *after* the muxer has finished. A complete file
  with a non-zero exit is expected; the frame count, not the exit status, is
  the verdict.

## Reproduce before you repair

Write the failing case first, as something runnable, and watch it fail.

The export walked the wrong clips for four attempts. Four theories, four fixes,
none of them the bug. What ended it was `HWA_TEST_CLIPS="10000-15000,0-5000"`
exporting 152 frames where the ordered version exported 301 — a two-line
reproducer that took minutes and made the cause obvious. Reasoning about a bug
you have not reproduced is guessing with extra steps.

`preview/src/bin/editor_export.rs` exists for this. It drives the real renderer,
takes a timeline specification on an environment variable, and measures
(`HWA_TEST_CLIPS`, `HWA_TEST_SCALE`, `HWA_TEST_GRADE_AT`, `HWA_TEST_EXPOSURE`,
`HWA_TEST_UNDO`). Every bug of consequence in this project was found or
confirmed through it.

## Prove the fix ran, do not report that it did

Checking is not optional and it is not a summary. Run it.

- `./scripts/verify.sh` — tests, type checks, builds. One command, one verdict.
- A test that passes is not a feature that works. `svelte-check` proves a file
  compiles, not that it does what was intended: a `return` in the middle of an
  `onMount` skipped every startup call, left the timeline empty and the output
  path blank, and passed every check in the repository.
- After editing a file, confirm the edit is *in* the file. An anchored
  replacement that asserts and then fails to write looks exactly like success
  when its output is skimmed. It has happened twice here, and one of those fixes
  was reported in a commit message while the code still had the bug.

Prefer the file-editing tool to chained shell heredocs for exactly this reason.

## Measure, and pair the number with a content check

A frame count that looks perfect hid 600 of 900 frames being blank for an entire
session. The count was never the problem; nobody had looked at the pixels.

Every performance number in the README is paired with a second, independent
check. Keep that up. `mean luma` catches a grade that is not applied; the frame
count does not.

## When a fix is a guess, say so

The scrub crash was a guess about a stale frame. The guard was correct and the
guess was wrong, and the difference was only visible because the reproducer was
still failing afterwards. Being wrong is cheap. Being wrong and *reported as
fixed* is what costs a user a session.

## Where things are

| path | what lives there |
|---|---|
| `core/src/renderer.rs` | decode → import → grade → blit, loop pacing, scrub budget |
| `core/src/gpu.rs` | pipelines, bind group layouts, letterbox uniform |
| `core/src/ffmpeg.rs` | decode handles, seeking, SAR, display aspect |
| `core/src/encoder.rs` | in-process VA-API encoder and muxer |
| `core/src/export.rs` | the subprocess exporter kept by `hwa-preview` |
| `core/src/state.rs` | clips, effect chain, edits/inverses, undo, export state |
| `core/src/*.wgsl` | grade, packed export planes, letterbox blit |
| `editor/src/routes/+page.svelte` | the whole UI |
| `editor/src-tauri/src/lib.rs` | commands, render loop, timing, VA-API selection |
| `editor/src-tauri/src/wayland_subsurface.rs` | the preview surface |
| `preview/src/bin/editor_export.rs` | the reproducer/measurement harness |
| `vendor/grafting/` | patched grafting 0.6.0 (NV12 plane import) |
| `docs/drivers.md` | iHD vs i965, HasVK vs ANV, the evidence |
| `docs/architecture.md` | how this compares with the industry's model |

## Docs are part of the contract

If you change a driver default, an environment variable, a build command or the
export path, change the README and `docs/drivers.md` in the same commit. The last
time the driver story was left half-updated, the README simultaneously said
"i965 is a hard requirement" and "the encoder works through iHD", and the build
instructions installed only the driver the app does not use.

## What this repository will not do

- No emoji or symbol glyphs in the UI. Icons are 16x16 paths in `currentColor`,
  because a font glyph is an emoji on one system and a missing box on another.
- No browser furniture: no OS scrollbars, no focus ring on pointer focus, no
  text caret over things that are not text, no context menu.
- Nothing claims to work without a measurement or a test behind it.
