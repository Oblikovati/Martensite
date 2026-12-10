use super::*;

fn ref_sample_ggx_vndf(v: [f32; 3], alpha: f32, u: [f32; 2]) -> [f32; 3] {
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
    let r = u[0].clamp(0.0, 0.999_999).sqrt();
    let (sin_phi, cos_phi) = martensite_cmath::sincos(f64::from(2.0 * PI * u[1]));
    let t_1 = r * cos_phi as f32;
    let s = 0.5 * (1.0 + vh[2]);
    let t_2 = (1.0 - s) * (1.0 - t_1 * t_1).max(0.0).sqrt() + s * (r * sin_phi as f32);
    let nh_z = (1.0 - t_1 * t_1 - t_2 * t_2).max(0.0).sqrt();
    let nh = [
        t_1 * t1[0] + t_2 * t2[0] + nh_z * vh[0],
        t_1 * t1[1] + t_2 * t2[1] + nh_z * vh[1],
        t_1 * t1[2] + t_2 * t2[2] + nh_z * vh[2],
    ];
    normalize3([alpha * nh[0], alpha * nh[1], nh[2].max(0.0)])
}

fn ref_ggx_lut() -> Vec<u8> {
    let n = GGX_LUT_SIZE as usize;
    let samples = 128u32;
    let mut e_grid = vec![0.0f32; n * n];
    let mut e_avg = vec![0.0f32; n];
    for y in 0..n {
        let roughness = (y as f32 + 0.5) / n as f32;
        let alpha = (roughness * roughness).max(0.002);
        let mut avg_acc = 0.0f32;
        for x in 0..n {
            let cos_v = ((x as f32 + 0.5) / n as f32).clamp(1e-3, 1.0);
            let v = [(1.0 - cos_v * cos_v).max(0.0).sqrt(), 0.0, cos_v];
            let mut sum = 0.0f32;
            for i in 0..samples {
                let h = ref_sample_ggx_vndf(v, alpha, hammersley(i, samples));
                let vh = (v[0] * h[0] + v[1] * h[1] + v[2] * h[2]).max(0.0);
                let l_z = 2.0 * vh * h[2] - v[2];
                if l_z > 0.0 {
                    sum += ggx_g1(l_z, alpha);
                }
            }
            let e = (sum / samples as f32).clamp(0.01, 1.0);
            e_grid[y * n + x] = e;
            avg_acc += 2.0 * e * cos_v / n as f32;
        }
        e_avg[y] = avg_acc.clamp(0.01, 1.0);
    }
    encode_ggx_bytes(&e_grid, &e_avg, n)
}

fn ref_dielectric_lut() -> Vec<u8> {
    let n = DIELECTRIC_LUT_SIZE as usize;
    let samples = 64u32;
    let mut bytes = Vec::with_capacity(n * n * n * 4);
    for z in 0..n {
        let ior = dielectric_lut_z_to_ior((z as f32 + 0.5) / n as f32);
        for y in 0..n {
            let roughness = (y as f32 + 0.5) / n as f32;
            let alpha = (roughness * roughness).max(0.002);
            for x in 0..n {
                let cos_v = ((x as f32 + 0.5) / n as f32).clamp(1e-3, 1.0);
                let v = [(1.0 - cos_v * cos_v).max(0.0).sqrt(), 0.0, cos_v];
                let mut acc = [0.0f32; 2];
                for i in 0..samples {
                    let h = ref_sample_ggx_vndf(v, alpha, hammersley(i, samples));
                    accumulate_dielectric_sample(&mut acc, v, h, ior, alpha);
                }
                let r_ss = (acc[0] / samples as f32).clamp(0.0, 1.0);
                let t_ss = (acc[1] / samples as f32).clamp(0.0, 1.0);
                let missing = (1.0 - r_ss - t_ss).max(0.0);
                let denom = (r_ss + t_ss).max(1e-5);
                push_f16(
                    &mut bytes,
                    (r_ss + missing * (r_ss / denom)).clamp(0.0, 1.0),
                );
                push_f16(
                    &mut bytes,
                    (t_ss + missing * (t_ss / denom)).clamp(0.0, 1.0),
                );
            }
        }
    }
    bytes
}

fn ref_sheen_lut() -> Vec<u8> {
    let n = SHEEN_LUT_SIZE as usize;
    let samples = 128u32;
    let mut bytes = Vec::with_capacity(n * n * 2);
    for y in 0..n {
        let r = ((y as f32 + 0.5) / n as f32).clamp(0.05, 1.0);
        for x in 0..n {
            let cos_v = ((x as f32 + 0.5) / n as f32).clamp(0.01, 1.0);
            let v = [(1.0 - cos_v * cos_v).max(0.0).sqrt(), 0.0, cos_v];
            let lambda_v = charlie_lambda(cos_v, r);
            let mut sum = 0.0f32;
            for i in 0..samples {
                let u = hammersley(i, samples);
                let cos_l = u[0].clamp(1e-4, 1.0);
                let sin_l = (1.0 - cos_l * cos_l).max(0.0).sqrt();
                let (sin_phi, cos_phi) = martensite_cmath::sincos(f64::from(2.0 * PI * u[1]));
                let l = [sin_l * cos_phi as f32, sin_l * sin_phi as f32, cos_l];
                let h = normalize3([v[0] + l[0], v[1] + l[1], v[2] + l[2]]);
                let d = charlie_d(h[2].max(0.0), r);
                let lambda_l = charlie_lambda(cos_l, r);
                let vis =
                    1.0 / (4.0 * (cos_l + cos_v - cos_l * cos_v) * (1.0 + lambda_v + lambda_l));
                sum += (d * vis * cos_l * 2.0 * PI).min(1.0);
            }
            push_f16(&mut bytes, (sum / samples as f32).clamp(0.0, 1.0));
        }
    }
    bytes
}

#[test]
fn luts_have_exact_byte_sizes_and_ior_mapping_round_trips() {
    let luts = cached_openpbr_luts();
    assert_eq!(
        luts.ggx_rg16f.len(),
        (GGX_LUT_SIZE * GGX_LUT_SIZE * 4) as usize
    );
    assert_eq!(
        luts.dielectric_rg16f.len(),
        (DIELECTRIC_LUT_SIZE * DIELECTRIC_LUT_SIZE * DIELECTRIC_LUT_SIZE * 4) as usize
    );
    assert_eq!(
        luts.sheen_r16f.len(),
        (SHEEN_LUT_SIZE * SHEEN_LUT_SIZE * 2) as usize
    );
    assert_eq!(
        luts.thin_film_rgba16f.len(),
        (THIN_FILM_LUT_SIZE * 8) as usize
    );
    for ior in [0.5, 0.75, 1.0, 1.33, 1.5, 2.42] {
        let z = dielectric_ior_to_lut_z(ior);
        let back = dielectric_lut_z_to_ior(z);
        assert!((back - ior).abs() < 1e-4, "ior={ior} z={z} back={back}");
    }
}

#[test]
fn hoisted_luts_match_unhoisted_reference_bit_for_bit() {
    let luts = cached_openpbr_luts();
    assert_eq!(luts.ggx_rg16f, ref_ggx_lut(), "ggx LUT bit mismatch");
    assert_eq!(
        luts.dielectric_rg16f,
        ref_dielectric_lut(),
        "dielectric LUT bit mismatch"
    );
    assert_eq!(luts.sheen_r16f, ref_sheen_lut(), "sheen LUT bit mismatch");
}
