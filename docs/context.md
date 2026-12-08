# Handoff context

State at commit `70e2972` (2026-12-08). Read this first after a gap.

## Where things stand

- The editor builds and runs. `cd editor && bun run tauri dev`, or an embedded
  binary with `./node_modules/.bin/tauri build --debug --no-bundle`. A plain
  `cargo build -p hwa-editor` is **dev-mode** (loads `localhost:1420`); alone it
  shows the video subsurface, no controls, and `connection refused`.
- VA-API is **iHD**, not i965, and the app forces it. Vulkan is **HasVK**; ANV
  exposes no Broadwell device. Evidence and env vars: `docs/drivers.md`.
- Export is in-process VA-API, frame-count verified: **196.9 fps at 720p30**
  (debug build, 900/900 frames, content checked); ~73–91 fps at 1080p30.
- Filter looks landed: `core/src/looks.rs` (8 grade presets), `apply_look`
  command, UI under Effects → Grade → Look. Each look is one undo step.

## Next, in order

1. **LUT filters.** Eight CC0 `.cube` looks are vendored in `assets/luts/`
   (`LUT_3D_SIZE 33`, Lightframes free pack, CC0-1.0, see the README there);
   `core/src/lut.rs` parses and resamples them to 64³ and also bakes the
   built-in looks from the grade maths. Tests cover both. Still to do: bind one
   as a 3D texture in `core/src/gpu.rs`, sample it in `grade.wgsl` *and*
   `grade_y/grade_uv` so preview and export match, and carry the look index +
   strength on the grade; then list the pack in the Look menu.
2. **Overlay effect layer.** Own JSON schema: layers with transform/opacity/
   blend-mode keyframes and timing; a multi-layer compositor in the renderer.
3. **Transitions.** Dual-input WGSL passes (crossfade, wipe, slide, zoom).
4. **Audio.** Not started.

## Rules that still apply

- Docs are part of the contract: driver, env, build or export changes update
  `README.md` and `docs/drivers.md` in the same commit.
- `./scripts/verify.sh` is the verdict; pair every throughput number with a
  content check (frame count alone hid 600 blank frames once).
- No `VN` references in code, docs or commit messages.
