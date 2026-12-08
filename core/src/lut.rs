//! 64³ look-up tables, baked from the same grade maths the shader runs.
//!
//! The shader samples a table instead of evaluating the grade per pixel once a
//! look is active. The tables are generated, not shipped: no image asset, no
//! licence, and a look is still one entry in `Look::ALL`.
//!
//! Not wired to the GPU yet. The next step binds a table as a 3D texture in
//! `gpu.rs`, samples it in `grade.wgsl` *and* `grade_y`/`grade_uv` (so export
//! matches the preview), and lets the grade carry a look index and strength.

use crate::looks::Look;
use crate::state::GradeParams;

/// Edge length of the cube. 64 is the usual 3D-LUT size: 1 MiB as RGBA8.
pub const SIZE: usize = 64;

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

/// Bake one look into a 64³ RGBA8 cube.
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
        assert_eq!(SIZE * SIZE * SIZE * 4, 1024 * 1024);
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
    fn looks_bake_to_different_tables() {
        let original = bake(Look::Original);
        for look in Look::ALL {
            if look != Look::Original {
                assert_ne!(bake(look), original, "{} bakes like Original", look.name());
            }
        }
    }
}
