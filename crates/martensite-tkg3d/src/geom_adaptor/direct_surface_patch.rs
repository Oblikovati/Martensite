//! Prebuilt unshared polynomial patches for `DirectSurfaceEval` Bezier and B-spline surfaces (#741).
use super::surface_span::{Snapped, if_uv_bound};
use super::surface_state::{BSplineData, BezierData};
use crate::geom::{GeomBSplineSurface, GeomSurface, GeomSurfaceD1, GeomSurfaceD2};
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkmath::bsplclib::{CacheParams, flat_bezier_knots};
use martensite_tkmath::bsplslib::PatchCache;
use martensite_tkmath::gp::Point3;

const MAX_SURFACE_SNAPSHOT_SPANS: usize = 256;

/// Lock-free prebuilt span patches and boundary surface handle for a non-periodic B-spline.
#[derive(Clone)]
pub(super) struct DirectBSplineSurface {
    pub(super) surface: Handle<GeomBSplineSurface>,
    pub(super) revision: u64,
    pub(super) u_degree: i32,
    pub(super) v_degree: i32,
    pub(super) u_flat: Array1<'static, f64>,
    pub(super) v_flat: Array1<'static, f64>,
    u_spans: Vec<CacheParams>,
    v_spans: Vec<CacheParams>,
    patches: Vec<PatchCache>,
}

type SurfaceCacheInputs<'a> = (
    &'a Array1<'a, f64>,
    &'a Array1<'a, f64>,
    &'a Array2<'a, Point3>,
    Option<&'a Array2<'a, f64>>,
);

/// Builds the single `[0, 1] x [0, 1]` patch cache of a `GeomBezierSurface`.
pub(super) fn build_bezier_patch(bezier: &BezierData) -> Option<Box<PatchCache>> {
    let surface = &bezier.surface;
    let (deg_u, deg_v) = (surface.u_degree(), surface.v_degree());
    let (flat_u, flat_v) = (bezier_flat_knots(deg_u)?, bezier_flat_knots(deg_v)?);
    let (poles, weights) = (surface.poles(), surface.weights());
    let mut patch = PatchCache::new(
        deg_u,
        surface.is_u_periodic(),
        &flat_u,
        deg_v,
        surface.is_v_periodic(),
        &flat_v,
        weights.as_ref(),
    )
    .ok()?;
    patch
        .build_cache(0.5, 0.5, &flat_u, &flat_v, &poles, weights.as_ref())
        .ok()?;
    Some(Box::new(patch))
}

fn bezier_flat_knots(degree: i32) -> Option<Array1<'static, f64>> {
    let knots = flat_bezier_knots(degree).ok()?;
    let count = 2 * (degree.max(0) as usize + 1);
    let mut array = Array1::with_bounds(1, count as i32).ok()?;
    array.as_mut_slice().copy_from_slice(knots.get(..count)?);
    Some(array)
}

/// Builds all `(u_span, v_span)` Taylor patches of a non-periodic `GeomBSplineSurface`.
pub(super) fn build_bspline_patches(bspline: &BSplineData) -> Option<Box<DirectBSplineSurface>> {
    bspline
        .surface
        .with_cache_build_inputs(|meta, flat_u, flat_v, poles, weights| {
            build_bspline_from_inputs(bspline, meta, (flat_u, flat_v, poles, weights))
        })
}

fn build_bspline_from_inputs(
    bspline: &BSplineData,
    ((u_deg, u_per), (v_deg, v_per)): ((i32, bool), (i32, bool)),
    inputs: SurfaceCacheInputs<'_>,
) -> Option<Box<DirectBSplineSurface>> {
    if u_per || v_per {
        return None;
    }
    let (u_mids, v_mids) = span_midpoint_pair(u_deg, inputs.0, v_deg, inputs.1)?;
    let template =
        PatchCache::new(u_deg, false, inputs.0, v_deg, false, inputs.1, inputs.3).ok()?;
    let patches = fill_patch_grid(&template, &u_mids, &v_mids, inputs)?;
    let flats = (clone_flat_knots(inputs.0)?, clone_flat_knots(inputs.1)?);
    let built = assemble_bspline(
        bspline,
        (u_deg, v_deg),
        flats,
        ((u_mids.len(), v_mids.len()), patches),
    );
    Some(Box::new(built))
}

fn span_midpoint_pair(
    u_deg: i32,
    flat_u: &Array1<'_, f64>,
    v_deg: i32,
    flat_v: &Array1<'_, f64>,
) -> Option<(Vec<f64>, Vec<f64>)> {
    let (u_mids, v_mids) = (
        non_empty_span_midpoints(u_deg, flat_u)?,
        non_empty_span_midpoints(v_deg, flat_v)?,
    );
    (u_mids.len().saturating_mul(v_mids.len()) <= MAX_SURFACE_SNAPSHOT_SPANS)
        .then_some((u_mids, v_mids))
}

fn clone_flat_knots(flat: &Array1<'_, f64>) -> Option<Array1<'static, f64>> {
    let mut out = Array1::with_bounds(flat.lower(), flat.upper()).ok()?;
    out.as_mut_slice().copy_from_slice(flat.as_slice());
    Some(out)
}

fn non_empty_span_midpoints(degree: i32, flat: &Array1<'_, f64>) -> Option<Vec<f64>> {
    let meta = CacheParams::new(degree, false, flat).ok()?;
    let mut mids = Vec::new();
    for idx in meta.span_index_min..=meta.span_index_max {
        let (s0, s1) = (*flat.value(idx).ok()?, *flat.value(idx + 1).ok()?);
        if s1 > s0 {
            mids.push(0.5 * (s0 + s1));
        }
    }
    (!mids.is_empty()).then_some(mids)
}

fn fill_patch_grid(
    template: &PatchCache,
    u_mids: &[f64],
    v_mids: &[f64],
    (flat_u, flat_v, poles, weights): SurfaceCacheInputs<'_>,
) -> Option<Vec<PatchCache>> {
    let mut patches = Vec::with_capacity(u_mids.len() * v_mids.len());
    for &u_mid in u_mids {
        for &v_mid in v_mids {
            let mut patch = template.clone();
            patch
                .build_cache(u_mid, v_mid, flat_u, flat_v, poles, weights)
                .ok()?;
            patches.push(patch);
        }
    }
    Some(patches)
}

fn assemble_bspline(
    bspline: &BSplineData,
    (u_degree, v_degree): (i32, i32),
    (u_flat, v_flat): (Array1<'static, f64>, Array1<'static, f64>),
    ((nu, nv), patches): ((usize, usize), Vec<PatchCache>),
) -> DirectBSplineSurface {
    let u_spans = (0..nu)
        .map(|iu| patches[iu * nv].params_u().clone())
        .collect();
    let v_spans = (0..nv).map(|iv| patches[iv].params_v().clone()).collect();
    DirectBSplineSurface {
        surface: bspline.surface.clone(),
        revision: bspline.surface.modification_revision(),
        u_degree,
        v_degree,
        u_flat,
        v_flat,
        u_spans,
        v_spans,
        patches,
    }
}

impl DirectBSplineSurface {
    #[inline]
    pub(super) fn patch_by_span(&self, u_span: i32, v_span: i32) -> Option<&PatchCache> {
        let iu = self.u_spans.iter().position(|p| p.span_index == u_span)?;
        let iv = self.v_spans.iter().position(|p| p.span_index == v_span)?;
        self.patches.get(iu * self.v_spans.len() + iv)
    }

    #[inline]
    fn patch_at(&self, u: f64, v: f64) -> &PatchCache {
        let iu = select_span_index(&self.u_spans, u);
        let iv = select_span_index(&self.v_spans, v);
        &self.patches[iu * self.v_spans.len() + iv]
    }

    #[inline]
    pub(super) fn d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        self.patch_at(u, v).d0(u, v)
    }

    #[inline]
    pub(super) fn d1(&self, u: f64, v: f64, snapped: Snapped) -> Result<GeomSurfaceD1, Failure> {
        if snapped.on_bound() {
            let (local, knots) = if_uv_bound(&self.surface, snapped)?;
            if local {
                return self.surface.local_d1(snapped.u, snapped.v, knots);
            }
        }
        patch_d1(self.patch_at(u, v), u, v)
    }

    #[inline]
    pub(super) fn d2(&self, u: f64, v: f64, snapped: Snapped) -> Result<GeomSurfaceD2, Failure> {
        if snapped.on_bound() {
            let (local, knots) = if_uv_bound(&self.surface, snapped)?;
            if local {
                return self.surface.local_d2(snapped.u, snapped.v, knots);
            }
        }
        patch_d2(self.patch_at(u, v), u, v)
    }
}

#[inline]
pub(super) fn patch_d1(patch: &PatchCache, u: f64, v: f64) -> Result<GeomSurfaceD1, Failure> {
    let (point, d1u, d1v) = patch.d1(u, v)?;
    Ok(GeomSurfaceD1 { point, d1u, d1v })
}

#[inline]
pub(super) fn patch_d2(patch: &PatchCache, u: f64, v: f64) -> Result<GeomSurfaceD2, Failure> {
    let values = patch.d2(u, v)?;
    Ok(GeomSurfaceD2 {
        point: values.p,
        d1u: values.vu,
        d1v: values.vv,
        d2u: values.vuu,
        d2v: values.vvv,
        d2uv: values.vuv,
    })
}

#[inline]
fn select_span_index(spans: &[CacheParams], param: f64) -> usize {
    let idx = spans
        .partition_point(|p| p.span_start + p.span_length <= param)
        .min(spans.len() - 1);
    if spans[idx].is_cache_valid(param) {
        return idx;
    }
    if idx + 1 < spans.len() && spans[idx + 1].is_cache_valid(param) {
        return idx + 1;
    }
    if idx > 0 && spans[idx - 1].is_cache_valid(param) {
        return idx - 1;
    }
    idx
}
