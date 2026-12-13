# Handoff context

State at 2026-12-13, after the LUT work was written. Read this first after a
gap, then [lut-handoff.md](lut-handoff.md). That code was **never compiled or
run**: the machine that wrote it had no Rust or FFmpeg toolchain. Run
`./scripts/verify.sh` before trusting any of it.

## Where things stand

- The editor builds and runs. `cd editor && bun run tauri dev`, or an embedded
  binary with `./node_modules/.bin/tauri build --debug --no-bundle`. A plain
  `cargo build -p hwa-editor` is **dev-mode** (loads `localhost:1420`); alone it
  shows the video subsurface, no controls, and `connection refused`.
- VA-API is **iHD**, not i965, and the app forces it. Vulkan is **HasVK**; ANV
  exposes no Broadwell device. Evidence and env vars: `docs/drivers.md`.
- Export is in-process VA-API, frame-count verified: **196.9 fps at 720p30**
  (debug build, 900/900 frames, content checked); ~73–91 fps at 1080p30.
- Filter looks landed: `core/src/looks.rs` (9 grade presets and 8 LUT looks),
  `apply_look` command, UI under Effects → Grade → Look. Each look is one undo
  step.
- LUTs are wired: `core/src/lut.rs` parses the eight CC0 `.cube` files in
  `assets/luts/` (compiled into the binary), `GradeParams.lut` names a table and
  `lut_strength` blends it, `gpu::Pipelines::ensure_lut` uploads it as a 3D
  texture, and `looked()` in all three grade shaders samples it, so the export
  and the preview use the same table. `core/tests/lut_gpu.rs` checks the preview
  against the CPU table, and the export against the preview, for all eight.
- Look strength has a slider that appears when a LUT look is active.

## Next, in order

1. **Overlay effect layer.** Own JSON schema: layers with transform/opacity/
   blend-mode keyframes and timing; a multi-layer compositor in the renderer.
2. **Transitions.** Dual-input WGSL passes (crossfade, wipe, slide, zoom).
3. **Audio.** Not started.

## Rules that still apply

- Docs are part of the contract: driver, env, build or export changes update
  `README.md` and `docs/drivers.md` in the same commit.
- `./scripts/verify.sh` is the verdict; pair every throughput number with a
  content check (frame count alone hid 600 blank frames once).
- No `VN` references in code, docs or commit messages.
