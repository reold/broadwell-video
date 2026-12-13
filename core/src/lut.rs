//! 33³ look-up tables, baked from the same grade maths the shader runs.
//!
//! The shader samples a table instead of evaluating the grade per pixel once a
//! look is active. Two kinds share one path: the built-in presets, baked here
//! from `looks.rs`, and the eight CC0 `.cube` files in `assets/luts/`, parsed
//! and resampled to the same 33³ cube at startup. 33 is the lattice the CC0
//! files use, so a vendored look is copied rather than resampled; a larger
//! table was measured to make every 1080p export frame slower on HasVK.
//!
//! The table is uploaded as a 3D texture by `gpu::Pipelines::ensure_lut` and
//! sampled by `grade.wgsl`, `grade_y.wgsl` and `grade_uv.wgsl` from the same
//! WGSL function, so the export matches the preview. Binding 0 of the texture
//! is red, which is the order the table is stored in.

use crate::looks::Look;
use crate::state::GradeParams;

/// Edge length of the cube. 33 is the vendored pack's own lattice: 143 KiB as
/// RGBA8. 64³ (1 MiB) was measured at 63 fps against 87 fps for 33³ in the
/// `editor_export` harness, so the extra resolution was not worth the frame time.
pub const SIZE: usize = 33;

/// RGBA8 texels, indexed `(b * SIZE + g) * SIZE + r` — the x-fastest order a
/// 3D texture upload wants.
pub type Table = Vec<u8>;

/// The grade maths, in the order the shader applies it: exposure, contrast
/// around mid grey, saturation toward luma, gamma. Input and output are 0..1.
pub fn grade(params: &GradeParams, rgb: [f32; 3]) -> [f32; 3] {
    let exposure = 2f32.powf(params.exposure);
    let mut c = [rgb[0] * exposure, rgb[1] * exposure, rgb[2] * exposure];
    for v in &mut c {
        *v = (*v - 0.5) * params.contrast + 0.5;
    }
    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    for v in &mut c {
        *v = luma + (*v - luma) * params.saturation;
    }
    let inv_gamma = 1.0 / params.gamma;
    [
        c[0].max(0.0).powf(inv_gamma).min(1.0),
        c[1].max(0.0).powf(inv_gamma).min(1.0),
        c[2].max(0.0).powf(inv_gamma).min(1.0),
    ]
}

fn quantize(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// One vendored `.cube` look. `name` is what the Look menu shows, `slug` is the
/// file it came from, and `cube` is the file itself, compiled into the binary so
/// a built editor needs no data directory beside it.
pub struct LutEntry {
    pub name: &'static str,
    pub slug: &'static str,
    pub cube: &'static str,
}

/// The vendored pack, in menu order. `Look` carries the same order: entry `i`
/// here is look index `i + 1` on the grade, and index 0 is "none".
pub const PACK: [LutEntry; 8] = [
    LutEntry {
        name: "Coastal Mist",
        slug: "coastal-mist",
        cube: include_str!("../../assets/luts/coastal-mist.cube"),
    },
    LutEntry {
        name: "Ember Portrait",
        slug: "ember-portrait",
        cube: include_str!("../../assets/luts/ember-portrait.cube"),
    },
    LutEntry {
        name: "Golden Hour Glow",
        slug: "golden-hour-glow",
        cube: include_str!("../../assets/luts/golden-hour-glow.cube"),
    },
    LutEntry {
        name: "Ink Stone",
        slug: "ink-stone",
        cube: include_str!("../../assets/luts/ink-stone.cube"),
    },
    LutEntry {
        name: "Midnight City",
        slug: "midnight-city",
        cube: include_str!("../../assets/luts/midnight-city.cube"),
    },
    LutEntry {
        name: "Rose Fade",
        slug: "rose-fade",
        cube: include_str!("../../assets/luts/rose-fade.cube"),
    },
    LutEntry {
        name: "Sage Garden",
        slug: "sage-garden",
        cube: include_str!("../../assets/luts/sage-garden.cube"),
    },
    LutEntry {
        name: "Silver Rain",
        slug: "silver-rain",
        cube: include_str!("../../assets/luts/silver-rain.cube"),
    },
];

/// The table for a look index: 0 is a 2-cube identity, `1..=PACK.len()` is that
/// vendored file resampled to [`SIZE`].
///
/// A parse failure falls back to identity with a message rather than ending the
/// render loop. The asset tests parse every file, so a broken one fails the
/// build's verdict, not the user's session.
pub fn table(index: u8) -> (u32, Table) {
    if index == 0 {
        return (2, identity_cube());
    }
    let Some(entry) = PACK.get(index as usize - 1) else {
        eprintln!("lut: no look {index}; using identity");
        return (2, identity_cube());
    };
    match parse_cube(entry.cube) {
        Ok(table) => (SIZE as u32, table),
        Err(e) => {
            eprintln!("lut: {}: {e}; using identity", entry.name);
            (2, identity_cube())
        }
    }
}

/// The table a look renders through, whichever kind it is. Presets are baked
/// from the grade maths, the vendored pack is parsed from its `.cube`.
pub fn table_for_look(look: Look) -> (u32, Table) {
    match look.lut_index() {
        0 => (SIZE as u32, bake(look)),
        index => table(index),
    }
}

/// Identity as a 2³ cube. Trilinear interpolation reproduces a linear function
/// exactly, so two samples per axis is enough for "no look" and it costs 32
/// bytes instead of a megabyte.
fn identity_cube() -> Table {
    let mut t = Vec::with_capacity(2 * 2 * 2 * 4);
    for b in 0..2u8 {
        for g in 0..2u8 {
            for r in 0..2u8 {
                t.extend_from_slice(&[r * 255, g * 255, b * 255, 255]);
            }
        }
    }
    t
}

/// Bake one look into a 33³ RGBA8 cube.
pub fn bake(look: Look) -> Table {
    let params = look.params();
    let mut table = vec![0u8; SIZE * SIZE * SIZE * 4];
    let mut i = 0;
    for b in 0..SIZE {
        for g in 0..SIZE {
            for r in 0..SIZE {
                let rgb = [
                    r as f32 / (SIZE - 1) as f32,
                    g as f32 / (SIZE - 1) as f32,
                    b as f32 / (SIZE - 1) as f32,
                ];
                let out = grade(&params, rgb);
                table[i] = quantize(out[0]);
                table[i + 1] = quantize(out[1]);
                table[i + 2] = quantize(out[2]);
                table[i + 3] = 255;
                i += 4;
            }
        }
    }
    table
}

/// Trilinear read, for tests and for checking a baked table against `grade`.
pub fn sample(table: &[u8], rgb: [f32; 3]) -> [u8; 4] {
    let pos = |v: f32| v.clamp(0.0, 1.0) * (SIZE - 1) as f32;
    let (r, g, b) = (pos(rgb[0]), pos(rgb[1]), pos(rgb[2]));
    let (r0, g0, b0) = (r.floor() as usize, g.floor() as usize, b.floor() as usize);
    let (r1, g1, b1) = ((r0 + 1).min(SIZE - 1), (g0 + 1).min(SIZE - 1), (b0 + 1).min(SIZE - 1));
    let (fr, fg, fb) = (r - r0 as f32, g - g0 as f32, b - b0 as f32);
    let texel = |ri: usize, gi: usize, bi: usize| {
        let i = ((bi * SIZE + gi) * SIZE + ri) * 4;
        [table[i] as f32, table[i + 1] as f32, table[i + 2] as f32, table[i + 3] as f32]
    };
    let mut out = [0.0f32; 4];
    for (ri, wr) in [(r0, 1.0 - fr), (r1, fr)] {
        for (gi, wg) in [(g0, 1.0 - fg), (g1, fg)] {
            for (bi, wb) in [(b0, 1.0 - fb), (b1, fb)] {
                let t = texel(ri, gi, bi);
                let w = wr * wg * wb;
                for k in 0..4 {
                    out[k] += t[k] * w;
                }
            }
        }
    }
    [out[0] as u8, out[1] as u8, out[2] as u8, out[3] as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_a_full_cube() {
        assert_eq!(bake(Look::Original).len(), SIZE * SIZE * SIZE * 4);
        assert_eq!(SIZE, 33, "the vendored pack's own lattice");
    }

    #[test]
    fn baked_lattice_matches_the_grade() {
        let table = bake(Look::Cinema);
        for rgb in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.25, 0.5, 0.75], [1.0, 0.0, 0.0]] {
            let want = grade(&Look::Cinema.params(), rgb);
            let got = sample(&table, rgb);
            for k in 0..3 {
                let expect = quantize(want[k]);
                assert!(
                    (got[k] as i16 - expect as i16).abs() <= 2,
                    "channel {k} at {rgb:?}: {} vs {}",
                    got[k],
                    expect
                );
            }
        }
    }

    #[test]
    fn every_look_has_its_own_table() {
        // Presets are baked from the grade maths, the vendored pack is parsed
        // from its `.cube`; both have to end up as distinct numeric tables.
        let (size, original) = table_for_look(Look::Original);
        assert_eq!(size, SIZE as u32);
        for look in Look::ALL {
            if look != Look::Original {
                let (got_size, table) = table_for_look(look);
                assert_eq!(got_size, SIZE as u32, "{} size", look.name());
                assert_ne!(table, original, "{} is the unedited picture", look.name());
            }
        }
        for (i, a) in Look::LUTS.iter().enumerate() {
            for b in &Look::LUTS[i + 1..] {
                assert_ne!(
                    table_for_look(*a).1,
                    table_for_look(*b).1,
                    "{} and {} are the same table",
                    a.name(),
                    b.name()
                );
            }
        }
    }

    #[test]
    fn no_look_is_a_2_cube_identity() {
        let (size, table) = table(0);
        assert_eq!(size, 2);
        assert_eq!(table.len(), 32);
        // The corner at (1, 1, 1) is white and the corner at (0, 0, 0) is black.
        assert_eq!(&table[0..4], &[0, 0, 0, 255]);
        assert_eq!(&table[4..8], &[255, 0, 0, 255]);
        assert_eq!(&table[28..32], &[255, 255, 255, 255]);
    }

    #[test]
    fn an_out_of_range_index_falls_back_to_identity() {
        let (size, identity) = table(200);
        assert_eq!(size, 2);
        assert_eq!(identity, table(0).1);
    }
}

/// Parse an Adobe/Resolve `.cube` 3D LUT and resample it to [`SIZE`].
///
/// Only 3D tables are accepted (1D shapers are a different pipeline). Rows are
/// red-fastest, as the format specifies; `DOMAIN_MIN`/`DOMAIN_MAX` are honoured.
pub fn parse_cube(text: &str) -> Result<Table, String> {
    let mut size = 0usize;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut values: Vec<[f32; 3]> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let key = parts.next().ok_or("empty line")?;
        let floats = |parts: &mut std::str::SplitWhitespace<'_>, n: usize| -> Result<Vec<f32>, String> {
            (0..n)
                .map(|_| {
                    parts
                        .next()
                        .ok_or_else(|| format!("short row: {line}"))?
                        .parse::<f32>()
                        .map_err(|_| format!("bad number: {line}"))
                })
                .collect()
        };
        match key {
            "TITLE" => {}
            "LUT_3D_SIZE" => {
                size = parts
                    .next()
                    .ok_or("missing LUT_3D_SIZE")?
                    .parse()
                    .map_err(|_| "bad LUT_3D_SIZE")?;
            }
            "DOMAIN_MIN" => {
                let v = floats(&mut parts, 3)?;
                domain_min = [v[0], v[1], v[2]];
            }
            "DOMAIN_MAX" => {
                let v = floats(&mut parts, 3)?;
                domain_max = [v[0], v[1], v[2]];
            }
            "LUT_1D_SIZE" => return Err("1D LUTs are not supported".into()),
            _ => {
                let r: f32 = key.parse().map_err(|_| format!("bad row: {line}"))?;
                let g: f32 = parts.next().ok_or("short row")?.parse().map_err(|_| format!("bad row: {line}"))?;
                let b: f32 = parts.next().ok_or("short row")?.parse().map_err(|_| format!("bad row: {line}"))?;
                values.push([r, g, b]);
            }
        }
    }
    if size < 2 {
        return Err("LUT_3D_SIZE must be at least 2".into());
    }
    let expected = size * size * size;
    if values.len() != expected {
        return Err(format!("expected {expected} rows, got {}", values.len()));
    }
    let norm = |v: f32, axis: usize| {
        let d = domain_max[axis] - domain_min[axis];
        ((v - domain_min[axis]) / d).clamp(0.0, 1.0)
    };
    let mut table = vec![0u8; SIZE * SIZE * SIZE * 4];
    let mut i = 0;
    for b in 0..SIZE {
        for g in 0..SIZE {
            for r in 0..SIZE {
                let rgb = [
                    r as f32 / (SIZE - 1) as f32,
                    g as f32 / (SIZE - 1) as f32,
                    b as f32 / (SIZE - 1) as f32,
                ];
                let out = sample_grid(&values, size, rgb, &norm);
                table[i] = quantize(out[0]);
                table[i + 1] = quantize(out[1]);
                table[i + 2] = quantize(out[2]);
                table[i + 3] = 255;
                i += 4;
            }
        }
    }
    Ok(table)
}

fn sample_grid(
    values: &[[f32; 3]],
    n: usize,
    rgb: [f32; 3],
    norm: &dyn Fn(f32, usize) -> f32,
) -> [f32; 3] {
    let pos = |v: f32| v.clamp(0.0, 1.0) * (n - 1) as f32;
    let (r, g, b) = (pos(rgb[0]), pos(rgb[1]), pos(rgb[2]));
    let (r0, g0, b0) = (r.floor() as usize, g.floor() as usize, b.floor() as usize);
    let (r1, g1, b1) = ((r0 + 1).min(n - 1), (g0 + 1).min(n - 1), (b0 + 1).min(n - 1));
    let (fr, fg, fb) = (r - r0 as f32, g - g0 as f32, b - b0 as f32);
    let at = |ri: usize, gi: usize, bi: usize| {
        let v = values[((bi * n + gi) * n) + ri];
        [norm(v[0], 0), norm(v[1], 1), norm(v[2], 2)]
    };
    let mut out = [0.0f32; 3];
    for (ri, wr) in [(r0, 1.0 - fr), (r1, fr)] {
        for (gi, wg) in [(g0, 1.0 - fg), (g1, fg)] {
            for (bi, wb) in [(b0, 1.0 - fb), (b1, fb)] {
                let t = at(ri, gi, bi);
                let w = wr * wg * wb;
                for k in 0..3 {
                    out[k] += t[k] * w;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod asset_tests {
    use super::*;
    use std::path::Path;

    fn assets() -> Vec<(String, Table)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/luts");
        let mut out = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "cube") {
                let text = std::fs::read_to_string(&path).unwrap();
                let table = parse_cube(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                out.push((path.file_stem().unwrap().to_string_lossy().into_owned(), table));
            }
        }
        out
    }

    #[test]
    fn every_cube_parses_to_a_full_table() {
        let tables = assets();
        assert!(tables.len() >= 8, "expected the vendored pack, found {}", tables.len());
        for (name, table) in &tables {
            assert_eq!(table.len(), SIZE * SIZE * SIZE * 4, "{name}");
            assert!(table.chunks(4).any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0), "{name} is black");
        }
        assert_ne!(tables[0].1, tables[1].1, "two looks are identical");
    }

    #[test]
    fn every_pack_entry_parses_to_a_full_table() {
        for (i, entry) in PACK.iter().enumerate() {
            let (size, table) = table(i as u8 + 1);
            assert_eq!(size, SIZE as u32, "{}", entry.name);
            assert_eq!(table.len(), SIZE * SIZE * SIZE * 4, "{}", entry.name);
            assert!(
                !entry.slug.is_empty() && !entry.name.is_empty(),
                "pack entry {i} has no name"
            );
        }
    }

    #[test]
    fn a_pack_table_matches_its_cube_at_the_nodes() {
        let entry = &PACK[0];
        let (_, table) = table(1);
        let direct = parse_cube(entry.cube).unwrap();
        assert_eq!(table, direct, "a table at the source lattice must round-trip unchanged");
    }

    #[test]
    fn identity_cube_round_trips() {
        let mut text = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    text.push_str(&format!("{} {} {}\n", r, g, b));
                }
            }
        }
        let table = parse_cube(&text).unwrap();
        for rgb in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.5, 0.5, 0.5]] {
            for k in 0..3 {
                let got = sample(&table, rgb)[k] as i16;
                let want = quantize(rgb[k]) as i16;
                assert!((got - want).abs() <= 2, "{rgb:?} channel {k}: {got} vs {want}");
            }
        }
    }
}
