# LUT work: handoff

**Status: verified on the target machine.** `./scripts/verify.sh` passes (core
tests, `svelte-check`, debug builds), including the four GPU tests in
`core/tests/lut_gpu.rs`. Real clips were exported with and without a look and
the pixels were checked, not just the frame counts.

What was broken when this branch arrived, and how it was fixed:

- `looks.rs` preset initialisers lacked the new `lut` / `lut_strength` fields,
  so `hwa-core` did not compile. They now use `..GradeParams::default()`.
- `lut.rs`'s out-of-range test shadowed the `table` function with its binding.
- `core/tests/lut_gpu.rs` gave the half-size UV source plane the full-width row
  stride, so the test's own texture upload failed validation.
- The same test compared a look-less picture against `GradeParams::default()`,
  which is the "Original" preset and is not neutral. It now uses identity
  sliders.
- **The table was resampled to 64³ (1 MiB).** That cost real export time on
  HasVK (about 7 ms per 1080p frame): a 1080p export ran at 63 fps with a look
  against 113 fps without one,
  and the cost followed the texture's size, not its dimensionality (a 2D atlas
  of the same table measured the same, so it was reverted; a 33³ table runs at
  ~97 fps). The table is now 33³, the vendored pack's own lattice, so a cube is
  copied rather than resampled. Measured with `editor_export`, 1080p30,
  150 frames, same clip: no look 113.8 fps, "Original" 116.4, "Silver Rain"
  97.1, "Midnight City" 97.5, "Coastal Mist" 96.8; every file held 150 frames
  with no blank chroma, and mean RGB shifted per look (no look 94/93/81,
  Midnight City 80/110/81, Coastal Mist 106/104/98).

## What the change does

A look can now be one of the eight CC0 `.cube` tables in `assets/luts/`, sampled
on the GPU, in addition to the nine slider presets that already existed.

- `core/src/lut.rs`
  - `PACK`: the eight files, name and slug, compiled into the binary with
    `include_str!`. No data directory beside the binary.
  - `table(index)`: index 0 is a 2³ identity cube (32 bytes; trilinear
    interpolation of a linear map is exact), `1..=8` is that file resampled to
    33³. A parse error falls back to identity and prints, so a bad asset cannot
    kill the render loop.
  - `table_for_look(look)`: presets are baked from the grade maths, LUT looks are
    parsed from their file.
- `core/src/looks.rs`
  - `Look` gains eight variants and `lut_index()`. `PRESETS` (9) and `LUTS` (8)
    are the two menu groups; `ALL` is 17.
  - A LUT look's `params()` sets the four sliders to **identity** and names the
    table. The table is the whole look, so grading first would change what its
    author meant. Strength defaults to 1.
- `core/src/state.rs`
  - `GradeParams` gains `lut: u8` (0 = none) and `lut_strength: f32` (default
    1.0, also on deserialize, so an older frontend cannot silently disable a
    look).
- `core/src/gpu.rs`
  - The uniform is three `vec4<f32>` (48 bytes) now: sliders, placement, then
    `lut_index`, `lut_strength`, two pads. `grade_uniform_values()` builds it for
    both the render loop and the tests.
  - Bindings 4 and 5 of every grade layout are a `texture_3d<f32>` and a
    filtering sampler.
  - `Pipelines::ensure_lut(index)` uploads a table only when the index changes.
- `core/src/grade.wgsl`, `grade_y.wgsl`, `grade_uv.wgsl`
  - One `looked()` function in all three, applied after the sliders, so the
    preview and the export sample the same table. Skipped entirely when
    `lut_index < 0.5` or strength is 0, so an ungraded frame pays nothing.
- `core/src/renderer.rs`
  - `apply_grade_for_source` is `&mut self` and calls `ensure_lut`.
  - The export path now applies the grade **before** building its bind groups,
    because the look decides which table they point at.
- `preview/src/app.rs` — the three bind groups gained the new entries. The two
  NV12 preview bind groups were also missing binding 3 entirely; fixed.
- `editor/src/routes/+page.svelte` — the Look menu has two groups, Presets and
  LUT pack, and a Look strength slider appears when a LUT is active.
- `preview/src/bin/editor_export.rs` — `HWA_TEST_LUT="Coastal Mist"` applies a
  look so it can be measured.

## Run this first

```fish
./scripts/verify.sh
```

If that is too much at once:

```fish
cargo check -p hwa-core --tests
cargo test -p hwa-core
bun run --cwd editor check
```

All four pass on the target machine.

`core/tests/lut_gpu.rs` is new and needs `/dev/dri` (or `HWA_ALLOW_NO_GPU=1` to
skip, which proves nothing). It asserts, for all eight tables and three colours:

1. the preview output equals `lut::sample` of the CPU table, within 2/255;
2. the export, unpacked the way a decoder would, equals the preview within
   3/255;
3. no look is a no-op, full strength changes the picture, half strength lands
   between them;
4. a LUT look survives JSON and one undo step.

Point 2 is the one that matters most: preview and export drift is the bug class
this pipeline exists to prevent.

## The compile errors that were real

1. The missing `lut` / `lut_strength` fields in `looks.rs` (fixed above).
2. The shadowed `table` binding in `lut.rs`'s test.
3. The GPU test's row stride, and its neutral-grade assumption.

The rest of the guesses in the original note (the `vec3<f32>` conversion, the
48-byte uniform, `&mut self`, wgpu 30 names, `serde_json`) were all correct as
written.

## Measure it, do not just look at it

After the build is clean, on a real clip:

```fish
HWA_TEST_LUT="Coastal Mist" HWA_TEST_VIDEO=/path/to/clip.mp4 \
  cargo test -p hwa-core --test export_throughput -- --ignored --nocapture
```

and the reproducer:

```fish
HWA_TEST_LUT="Midnight City" HWA_TEST_CLIPS="0-5000" \
  cargo run -p hwa-preview --bin editor_export
```

Compare `mean luma` between a run with a look and a run without. The frame count
alone will not tell you whether the table was sampled.

## Not done

- No keyframes or timing on the look; it is one constant per clip.
- The Look strength slider has no reset button, unlike the grade sliders.
- LUT looks do not appear as a distinct effect node in the chain; they are Grade
  with a table, which is what keeps undo and the export unchanged.
- `docs/context.md`, `README.md` and this note describe the change. If a driver,
  build or export detail changes while fixing it, update all three.
