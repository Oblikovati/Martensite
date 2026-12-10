//! Precomputed OpenPBR Surface v1.1 multi-scattering and spectral lookup tables (pure safe Rust,
//! deterministic, IEEE-754 half-float `R16*` output for guaranteed linear filtering on all
//! Vulkan 1.3 and WebGPU Core devices).
use crate::openpbr_math::{f0_from_ior, fresnel_dielectric_cos};
use std::f32::consts::PI;
use std::sync::OnceLock;

/// Dimensions of the GGX multi-scatter directional & hemispherical albedo LUT (`RG16F`).
pub const GGX_LUT_SIZE: u32 = 64;
/// Dimensions of the 3D dielectric reflectance/transmittance LUT (`RG16F`, `cos_v × roughness × ior`).
pub const DIELECTRIC_LUT_SIZE: u32 = 32;
/// Dimensions of the Charlie microfiber sheen directional albedo LUT (`R16F`, `cos_v × roughness`).
pub const SHEEN_LUT_SIZE: u32 = 32;
/// Width of the 1D CIE XYZ Airy thin-film Fourier sensitivity LUT (`RGBA16F`).
pub const THIN_FILM_LUT_SIZE: u32 = 64;

/// Cached precomputed half-float LUT payloads ready for staging upload.
pub struct OpenPbrLutTables {
    /// `64×64` `R16G16_SFLOAT`: `R = E(cos_v, roughness)`, `G = E_avg(roughness)`.
    pub ggx_rg16f: Vec<u8>,
    /// `32×32×32` `R16G16_SFLOAT`: `R = R_ms`, `G = T_ms` across `(cos_v, roughness, ior_u)`.
    pub dielectric_rg16f: Vec<u8>,
    /// `32×32` `R16_SFLOAT`: Charlie microfiber sheen directional albedo `E_sheen(cos_v, r)`.
    pub sheen_r16f: Vec<u8>,
    /// `64×1` `R16G16B16A16_SFLOAT`: CIE XYZ Fourier sensitivity `S(opd)` for Airy interference.
    pub thin_film_rgba16f: Vec<u8>,
}

#[derive(Clone, Copy)]
struct VndfDiskSample {
    t_1: f32,
    t_2_disk: f32,
    t_2_semi: f32,
}

#[derive(Clone, Copy)]
struct VndfBasis {
    vh: [f32; 3],
    t1: [f32; 3],
    t2: [f32; 3],
    s: f32,
}

#[derive(Clone, Copy)]
struct SheenDirectionSample {
    l: [f32; 3],
    cos_l: f32,
}

/// Process-wide cached LUT tables; example: `let luts = cached_openpbr_luts();`.
pub fn cached_openpbr_luts() -> &'static OpenPbrLutTables {
    static TABLES: OnceLock<OpenPbrLutTables> = OnceLock::new();
    TABLES.get_or_init(|| OpenPbrLutTables {
        ggx_rg16f: build_ggx_multiscatter_lut(),
        dielectric_rg16f: build_dielectric_lut(),
        sheen_r16f: build_sheen_lut(),
        thin_film_rgba16f: build_thin_film_sensitivity_lut(),
    })
}

fn radical_inverse_vdc(mut bits: u32) -> f32 {
    bits = bits.reverse_bits();
    (bits as f64 * 2.328_306_436_538_696_3e-10) as f32
}

fn hammersley(i: u32, n: u32) -> [f32; 2] {
    let frac = i as f32 / n as f32;
    [frac, radical_inverse_vdc(i)]
}

fn precompute_vndf_disk(samples: u32) -> Vec<VndfDiskSample> {
    (0..samples)
        .map(|i| {
            let u = hammersley(i, samples);
            let r = u[0].clamp(0.0, 0.999_999).sqrt();
            let (sin_phi, cos_phi) = martensite_cmath::sincos(f64::from(2.0 * PI * u[1]));
            let t_1 = r * cos_phi as f32;
            let t_2_disk = r * sin_phi as f32;
            let t_2_semi = (1.0 - t_1 * t_1).max(0.0).sqrt();
            VndfDiskSample {
                t_1,
                t_2_disk,
                t_2_semi,
            }
        })
        .collect()
}

fn vndf_basis(v: [f32; 3], alpha: f32) -> VndfBasis {
    let vh = normalize3([alpha * v[0], alpha * v[1], v[2].max(1e-5)]);
    let lensq = vh[0] * vh[0] + vh[1] * vh[1];
    let t1 = if lensq > 1e-12 {
        let inv = lensq.sqrt().recip();
        [-vh[1] * inv, vh[0] * inv, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let t2 = [
        vh[1] * t1[2] - vh[2] * t1[1],
        vh[2] * t1[0] - vh[0] * t1[2],
        vh[0] * t1[1] - vh[1] * t1[0],
    ];
    let s = 0.5 * (1.0 + vh[2]);
    VndfBasis { vh, t1, t2, s }
}

/// Sample GGX VNDF half-vector in tangent space (`N = (0, 0, 1)`), Heitz (2018) (#675).
fn sample_ggx_vndf_fast(basis: &VndfBasis, alpha: f32, disk: VndfDiskSample) -> [f32; 3] {
    let t_2 = (1.0 - basis.s) * disk.t_2_semi + basis.s * disk.t_2_disk;
    let nh_z = (1.0 - disk.t_1 * disk.t_1 - t_2 * t_2).max(0.0).sqrt();
    let nh = [
        disk.t_1 * basis.t1[0] + t_2 * basis.t2[0] + nh_z * basis.vh[0],
        disk.t_1 * basis.t1[1] + t_2 * basis.t2[1] + nh_z * basis.vh[1],
        disk.t_1 * basis.t1[2] + t_2 * basis.t2[2] + nh_z * basis.vh[2],
    ];
    normalize3([alpha * nh[0], alpha * nh[1], nh[2].max(0.0)])
}

fn ggx_g1(cos_theta: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let c2 = cos_theta * cos_theta;
    2.0 * cos_theta / (cos_theta + (a2 + (1.0 - a2) * c2).max(1e-8).sqrt())
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-12 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Generates the `64×64` GGX directional albedo `E(cos_v, r)` and average albedo `E_avg(r)`.
fn build_ggx_multiscatter_lut() -> Vec<u8> {
    let n = GGX_LUT_SIZE as usize;
    let disk = precompute_vndf_disk(128);
    let mut e_grid = vec![0.0f32; n * n];
    let mut e_avg = vec![0.0f32; n];
    for y in 0..n {
        let roughness = (y as f32 + 0.5) / n as f32;
        let alpha = (roughness * roughness).max(0.002);
        e_avg[y] = integrate_ggx_row(&mut e_grid[y * n..(y + 1) * n], n, alpha, &disk);
    }
    encode_ggx_bytes(&e_grid, &e_avg, n)
}

fn integrate_ggx_row(row: &mut [f32], n: usize, alpha: f32, disk: &[VndfDiskSample]) -> f32 {
    let mut avg_acc = 0.0f32;
    for (x, slot) in row.iter_mut().enumerate() {
        let cos_v = ((x as f32 + 0.5) / n as f32).clamp(1e-3, 1.0);
        let e = integrate_ggx_cell(cos_v, alpha, disk);
        *slot = e;
        avg_acc += 2.0 * e * cos_v / n as f32;
    }
    avg_acc.clamp(0.01, 1.0)
}

fn integrate_ggx_cell(cos_v: f32, alpha: f32, disk: &[VndfDiskSample]) -> f32 {
    let sin_v = (1.0 - cos_v * cos_v).max(0.0).sqrt();
    let v = [sin_v, 0.0, cos_v];
    let basis = vndf_basis(v, alpha);
    let mut sum = 0.0f32;
    for &sample in disk {
        let h = sample_ggx_vndf_fast(&basis, alpha, sample);
        let vh = (v[0] * h[0] + v[1] * h[1] + v[2] * h[2]).max(0.0);
        let l_z = 2.0 * vh * h[2] - v[2];
        if l_z > 0.0 {
            // VNDF weight = G2 / G1_v; separable Smith reduces to G1(l_z).
            sum += ggx_g1(l_z, alpha);
        }
    }
    (sum / disk.len() as f32).clamp(0.01, 1.0)
}

fn encode_ggx_bytes(e_grid: &[f32], e_avg: &[f32], n: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(n * n * 4);
    for (y, &avg) in e_avg.iter().enumerate() {
        for x in 0..n {
            push_f16(&mut bytes, e_grid[y * n + x]);
            push_f16(&mut bytes, avg);
        }
    }
    bytes
}

/// Maps normalized 3D LUT `z` coordinate in `[0, 1]` to refractive index `eta`;
/// example: `let eta = dielectric_lut_z_to_ior(0.75);`.
pub fn dielectric_lut_z_to_ior(z: f32) -> f32 {
    if z < 0.5 {
        // Internal (`eta < 1`): z in [0, 0.5) maps sqrt(F0) from 0.99 down to 0.
        let s = 1.0 - z * 2.0;
        let ior = (1.0 + s * 0.85) / (1.0 - s * 0.85).max(1e-3);
        1.0 / ior
    } else {
        // External (`eta >= 1`): z in [0.5, 1] maps sqrt(F0) from 0 to 0.85 (ior up to ~12.3).
        let s = (z - 0.5) * 2.0;
        (1.0 + s * 0.85) / (1.0 - s * 0.85).max(1e-3)
    }
}

/// Inverse mapping of [`dielectric_lut_z_to_ior`]: maps `ior` to 3D texture coordinate `z in [0, 1]`;
/// example: `let z = dielectric_ior_to_lut_z(1.5);`.
pub fn dielectric_ior_to_lut_z(ior: f32) -> f32 {
    let eff = if ior < 1.0 { 1.0 / ior.max(1e-4) } else { ior };
    let s = f0_from_ior(eff).sqrt().clamp(0.0, 0.85) / 0.85;
    if ior < 1.0 {
        0.5 * (1.0 - s)
    } else {
        0.5 * (1.0 + s)
    }
}

/// Generates the `32×32×32` multi-scatter dielectric LUT `(R, T)` (`R16G16_SFLOAT`).
fn build_dielectric_lut() -> Vec<u8> {
    let n = DIELECTRIC_LUT_SIZE as usize;
    let disk = precompute_vndf_disk(64);
    let mut bytes = Vec::with_capacity(n * n * n * 4);
    for z in 0..n {
        let ior = dielectric_lut_z_to_ior((z as f32 + 0.5) / n as f32);
        for y in 0..n {
            let roughness = (y as f32 + 0.5) / n as f32;
            let alpha = (roughness * roughness).max(0.002);
            append_dielectric_row(&mut bytes, n, ior, alpha, &disk);
        }
    }
    bytes
}

fn append_dielectric_row(
    bytes: &mut Vec<u8>,
    n: usize,
    ior: f32,
    alpha: f32,
    disk: &[VndfDiskSample],
) {
    for x in 0..n {
        let cos_v = ((x as f32 + 0.5) / n as f32).clamp(1e-3, 1.0);
        let [r_ms, t_ms] = integrate_dielectric_cell(cos_v, ior, alpha, disk);
        push_f16(bytes, r_ms);
        push_f16(bytes, t_ms);
    }
}

fn integrate_dielectric_cell(
    cos_v: f32,
    ior: f32,
    alpha: f32,
    disk: &[VndfDiskSample],
) -> [f32; 2] {
    let sin_v = (1.0 - cos_v * cos_v).max(0.0).sqrt();
    let v = [sin_v, 0.0, cos_v];
    let basis = vndf_basis(v, alpha);
    let mut acc = [0.0f32; 2];
    for &sample in disk {
        let h = sample_ggx_vndf_fast(&basis, alpha, sample);
        accumulate_dielectric_sample(&mut acc, v, h, ior, alpha);
    }
    let inv_n = 1.0 / disk.len() as f32;
    let r_ss = (acc[0] * inv_n).clamp(0.0, 1.0);
    let t_ss = (acc[1] * inv_n).clamp(0.0, 1.0);
    // Multi-scattering energy compensation restores missing energy proportionally to R vs T.
    let missing = (1.0 - r_ss - t_ss).max(0.0);
    let denom = (r_ss + t_ss).max(1e-5);
    [
        (r_ss + missing * (r_ss / denom)).clamp(0.0, 1.0),
        (t_ss + missing * (t_ss / denom)).clamp(0.0, 1.0),
    ]
}

fn accumulate_dielectric_sample(
    acc: &mut [f32; 2],
    v: [f32; 3],
    h: [f32; 3],
    ior: f32,
    alpha: f32,
) {
    let vh = (v[0] * h[0] + v[1] * h[1] + v[2] * h[2]).max(1e-5);
    let f = fresnel_dielectric_cos(vh, ior);
    let l_z = 2.0 * vh * h[2] - v[2];
    if l_z > 0.0 {
        acc[0] += f * ggx_g1(l_z, alpha);
    }
    let eta_inv = 1.0 / ior;
    let k = 1.0 - eta_inv * eta_inv * (1.0 - vh * vh);
    if k > 0.0 {
        let t_z = (eta_inv * vh - k.sqrt()) * h[2] - eta_inv * v[2];
        if t_z < 0.0 {
            acc[1] += (1.0 - f) * ggx_g1(-t_z, alpha);
        }
    }
}

/// Charlie microfiber NDF `D(sin_theta, alpha)` (Estevez & Kulla 2017).
fn charlie_d(cos_h: f32, roughness: f32) -> f32 {
    let alpha = (roughness * roughness).max(0.01);
    let inv_r = 1.0 / alpha;
    let sin2 = (1.0 - cos_h * cos_h).max(0.0);
    (2.0 + inv_r) * martensite_cmath::powf(sin2, 0.5 * inv_r) / (2.0 * PI)
}

fn charlie_l(x: f32, r: f32) -> f32 {
    let r = (1.0 - r) * (1.0 - r);
    let a = 25.3245 + (21.5473 - 25.3245) * r;
    let b = 3.32435 + (3.82987 - 3.32435) * r;
    let c = 0.16801 + (0.19823 - 0.16801) * r;
    let d = -1.27393 + (-1.97760 - -1.27393) * r;
    let e = -4.85967 + (-4.32054 - -4.85967) * r;
    a / (1.0 + b * martensite_cmath::powf(x.max(1e-4), c)) + d * x + e
}

fn charlie_lambda(cos_theta: f32, r: f32) -> f32 {
    if cos_theta < 0.5 {
        martensite_cmath::exp(f64::from(charlie_l(cos_theta, r))) as f32
    } else {
        martensite_cmath::exp(f64::from(
            2.0 * charlie_l(0.5, r) - charlie_l(1.0 - cos_theta, r),
        )) as f32
    }
}

fn precompute_sheen_samples(samples: u32) -> Vec<SheenDirectionSample> {
    (0..samples)
        .map(|i| {
            let u = hammersley(i, samples);
            let cos_l = u[0].clamp(1e-4, 1.0);
            let sin_l = (1.0 - cos_l * cos_l).max(0.0).sqrt();
            let (sin_phi, cos_phi) = martensite_cmath::sincos(f64::from(2.0 * PI * u[1]));
            let l = [sin_l * cos_phi as f32, sin_l * sin_phi as f32, cos_l];
            SheenDirectionSample { l, cos_l }
        })
        .collect()
}

/// Generates the `32×32` Charlie microfiber sheen directional albedo LUT (`R16_SFLOAT`).
fn build_sheen_lut() -> Vec<u8> {
    let n = SHEEN_LUT_SIZE as usize;
    let dirs = precompute_sheen_samples(128);
    let mut bytes = Vec::with_capacity(n * n * 2);
    for y in 0..n {
        let r = ((y as f32 + 0.5) / n as f32).clamp(0.05, 1.0);
        let lambda_ls: Vec<f32> = dirs.iter().map(|s| charlie_lambda(s.cos_l, r)).collect();
        for x in 0..n {
            let cos_v = ((x as f32 + 0.5) / n as f32).clamp(0.01, 1.0);
            push_f16(
                &mut bytes,
                integrate_sheen_cell(cos_v, r, &dirs, &lambda_ls),
            );
        }
    }
    bytes
}

fn integrate_sheen_cell(
    cos_v: f32,
    r: f32,
    dirs: &[SheenDirectionSample],
    lambda_ls: &[f32],
) -> f32 {
    let sin_v = (1.0 - cos_v * cos_v).max(0.0).sqrt();
    let v = [sin_v, 0.0, cos_v];
    let lambda_v = charlie_lambda(cos_v, r);
    let mut sum = 0.0f32;
    for (sample, &lambda_l) in dirs.iter().zip(lambda_ls) {
        let h = normalize3([v[0] + sample.l[0], v[1] + sample.l[1], v[2] + sample.l[2]]);
        let d = charlie_d(h[2].max(0.0), r);
        let denom =
            4.0 * (sample.cos_l + cos_v - sample.cos_l * cos_v) * (1.0 + lambda_v + lambda_l);
        let brdf = d * (1.0 / denom);
        sum += (brdf * sample.cos_l * 2.0 * PI).min(1.0);
    }
    (sum / dirs.len() as f32).clamp(0.0, 1.0)
}

fn cie_gauss(x: f32, mu: f32, s1: f32, s2: f32) -> f32 {
    let s = if x < mu { s1 } else { s2 };
    let t = (x - mu) * s;
    martensite_cmath::exp(f64::from(-0.5 * t * t)) as f32
}

/// Analytic Gaussian CIE 1931 2-degree color matching fit (Wyman et al. 2013).
fn cie_xyz(wl: f32) -> [f32; 3] {
    let x = 1.056 * cie_gauss(wl, 599.8, 0.0264, 0.0323)
        + 0.362 * cie_gauss(wl, 442.0, 0.0624, 0.0374)
        - 0.065 * cie_gauss(wl, 501.1, 0.0490, 0.0382);
    let y =
        0.821 * cie_gauss(wl, 568.8, 0.0213, 0.0247) + 0.286 * cie_gauss(wl, 530.9, 0.0613, 0.0322);
    let z =
        1.217 * cie_gauss(wl, 437.0, 0.0845, 0.0278) + 0.681 * cie_gauss(wl, 459.0, 0.0385, 0.0725);
    [x, y, z]
}

/// Generates the `64×1` spectral Airy thin-film Fourier sensitivity LUT (`RGBA16F`).
fn build_thin_film_sensitivity_lut() -> Vec<u8> {
    let n = THIN_FILM_LUT_SIZE as usize;
    let steps = 80usize;
    let spectra: Vec<(f32, [f32; 3])> = (0..steps)
        .map(|s| {
            let wl = 380.0 + (s as f32 + 0.5) * (400.0 / steps as f32);
            (wl, cie_xyz(wl))
        })
        .collect();
    let mut norm_xyz = [0.0f32; 3];
    for &(_, xyz) in &spectra {
        norm_xyz = [
            norm_xyz[0] + xyz[0],
            norm_xyz[1] + xyz[1],
            norm_xyz[2] + xyz[2],
        ];
    }
    let mut bytes = Vec::with_capacity(n * 8);
    for i in 0..n {
        let opd = (i as f32 / (n - 1) as f32) * 3200.0;
        append_thin_film_texel(&mut bytes, opd, &spectra, norm_xyz);
    }
    bytes
}

fn append_thin_film_texel(
    bytes: &mut Vec<u8>,
    opd: f32,
    spectra: &[(f32, [f32; 3])],
    norm_xyz: [f32; 3],
) {
    let mut c_xyz = [0.0f32; 3];
    for &(wl, xyz) in spectra {
        let cos_p = martensite_cmath::cos(f64::from(2.0 * PI * opd / wl)) as f32;
        c_xyz = [
            c_xyz[0] + xyz[0] * cos_p,
            c_xyz[1] + xyz[1] * cos_p,
            c_xyz[2] + xyz[2] * cos_p,
        ];
    }
    let xyz = [
        c_xyz[0] / norm_xyz[0],
        c_xyz[1] / norm_xyz[1],
        c_xyz[2] / norm_xyz[2],
    ];
    let r = 3.240_454_2 * xyz[0] - 1.537_138_5 * xyz[1] - 0.498_531_4 * xyz[2];
    let g = -0.969_266 * xyz[0] + 1.876_010_8 * xyz[1] + 0.041_556 * xyz[2];
    let b = 0.055_643_4 * xyz[0] - 0.204_025_9 * xyz[1] + 1.057_225_2 * xyz[2];
    for channel in [r, g, b, (r.abs() + g.abs() + b.abs()) / 3.0] {
        push_f16(bytes, channel);
    }
}

/// Converts a finite `f32` to IEEE-754 binary16 bits (`u16`);
/// example: `assert_eq!(f32_to_f16_bits(1.0), 0x3C00);`.
pub fn f32_to_f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32 - 127;
    let mant = bits & 0x007f_ffff;
    if exp > 15 {
        return sign | 0x7bff;
    }
    if exp < -14 {
        let shift = (-14 - exp) as u32;
        if shift > 10 {
            return sign;
        }
        let sub = (0x0080_0000u32 | mant) >> (shift + 13);
        return sign | sub as u16;
    }
    sign | (((exp + 15) as u16) << 10) | ((mant >> 13) as u16)
}

fn push_f16(out: &mut Vec<u8>, value: f32) {
    let bytes = f32_to_f16_bits(value).to_le_bytes();
    out.extend_from_slice(&bytes);
}

#[cfg(test)]
#[path = "openpbr_luts_tests.rs"]
mod tests;
