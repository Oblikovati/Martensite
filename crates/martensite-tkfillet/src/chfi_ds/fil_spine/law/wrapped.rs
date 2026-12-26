//! Wrapping and reparameterizing caller-supplied radius laws onto spine intervals, with
//! `LawConstant` extensions outside the law's bounds.
use super::pieces::{LawHandle, constant};
use crate::chfi_ds::errors::domain_error;
use martensite_tkernel::impl_transient;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::arrays::{at, put};
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkmath::geom_abs::Shape;

/// Linearly maps parameter `x` in `[target_first, target_last]` onto `[src_first, src_last]`
/// so per-edge laws authored in `[0, 1]` or `[0, L_edge]` evaluate cleanly at spine abscissae.
struct MappedLaw {
    inner: LawHandle,
    target_first: f64,
    target_last: f64,
    src_first: f64,
    src_last: f64,
}
impl_transient!(MappedLaw, "ChFiDSMappedLaw", dyn LawFunction, interfaces: [dyn LawFunction]);

impl MappedLaw {
    fn scale(&self) -> f64 {
        (self.src_last - self.src_first) / (self.target_last - self.target_first)
    }

    fn to_src(&self, x: f64) -> f64 {
        self.src_first + (x - self.target_first) * self.scale()
    }

    fn to_target(&self, u: f64) -> f64 {
        self.target_first + (u - self.src_first) / self.scale()
    }
}

fn live_law(law: &LawHandle) -> Result<&dyn LawFunction, Failure> {
    law.get()
        .ok_or_else(|| domain_error("ChFiDSFilSpine::ComputeLaw: null radius law"))
}

impl LawFunction for MappedLaw {
    fn continuity(&self) -> Result<Shape, Failure> {
        live_law(&self.inner)?.continuity()
    }

    fn nb_intervals(&self, s: Shape) -> Result<i32, Failure> {
        live_law(&self.inner)?.nb_intervals(s)
    }

    fn intervals(&self, t: &mut Array1<'_, f64>, s: Shape) -> Result<(), Failure> {
        live_law(&self.inner)?.intervals(t, s)?;
        for i in t.lower()..=t.upper() {
            let u = at(t, i)?;
            put(t, i, self.to_target(u))?;
        }
        Ok(())
    }

    fn value(&self, x: f64) -> Result<f64, Failure> {
        live_law(&self.inner)?.value(self.to_src(x))
    }

    fn d1(&self, x: f64) -> Result<(f64, f64), Failure> {
        let (val, d1) = live_law(&self.inner)?.d1(self.to_src(x))?;
        Ok((val, d1 * self.scale()))
    }

    fn d2(&self, x: f64) -> Result<(f64, f64, f64), Failure> {
        let (val, d1, d2) = live_law(&self.inner)?.d2(self.to_src(x))?;
        let s = self.scale();
        Ok((val, d1 * s, d2 * s * s))
    }

    fn trim(
        &self,
        p_first: f64,
        p_last: f64,
        tol: f64,
    ) -> Result<Handle<dyn LawFunction>, Failure> {
        let (u_first, u_last) = (self.to_src(p_first), self.to_src(p_last));
        let trimmed = live_law(&self.inner)?.trim(u_first, u_last, tol * self.scale().abs())?;
        Ok(Handle::new(MappedLaw {
            inner: trimmed,
            target_first: p_first,
            target_last: p_last,
            src_first: u_first,
            src_last: u_last,
        })
        .into_upcast())
    }

    fn bounds(&self) -> Result<(f64, f64), Failure> {
        Ok((self.target_first, self.target_last))
    }
}

/// Resolves a law's parametric bounds, triggering first evaluation on an uninitialized
/// `LawComposite` whose bounds are still `(-1e100, 1e100)`.
pub(super) fn resolved_bounds(law: &dyn LawFunction, probe: f64) -> Result<(f64, f64), Failure> {
    let (mut lf, mut ll) = law.bounds()?;
    if lf <= -1.0e99 && ll >= 1.0e99 {
        let _ = law.value(probe);
        (lf, ll) = law.bounds()?;
    }
    Ok((lf, ll))
}

/// Appends `law` to `out` over `[span_start, span_end]`, clamping any extension outside
/// `law`'s own bounds with `LawConstant` pieces. Returns `(start_val, end_val)`.
pub(super) fn push_wrapped_law(
    out: &mut Vec<LawHandle>,
    law: &LawHandle,
    (span_start, span_end): (f64, f64),
    tol3d: f64,
) -> Result<(f64, f64), Failure> {
    let live = live_law(law)?;
    let (lf, ll) = resolved_bounds(live, span_start)?;
    let start_val = live.value(lf)?;
    let end_val = live.value(ll)?;
    if ll - lf <= tol3d {
        out.push(constant(start_val, span_start, span_end));
        return Ok((start_val, end_val));
    }
    if span_start < lf - tol3d {
        out.push(constant(start_val, span_start, lf));
    }
    out.push(law.clone());
    if span_end > ll + tol3d {
        out.push(constant(end_val, ll, span_end));
    }
    Ok((start_val, end_val))
}

/// Adapts a per-edge law to target spine abscissa `[edge_first, edge_last]` when the law
/// was authored in normalized `[0, 1]`, edge-local `[0, edge_len]`, or unshifted periodic
/// edge bounds `[raw_first, raw_last]`.
pub(super) fn adapt_edge_law(
    law: &LawHandle,
    (edge_first, edge_last): (f64, f64),
    (raw_first, raw_last): (f64, f64),
    tol3d: f64,
) -> Result<LawHandle, Failure> {
    let live = live_law(law)?;
    let (lf, ll) = resolved_bounds(live, edge_first)?;
    if ll - lf <= tol3d || ((lf - edge_first).abs() <= tol3d && (ll - edge_last).abs() <= tol3d) {
        return Ok(law.clone());
    }
    let edge_len = edge_last - edge_first;
    let is_unit = lf.abs() <= tol3d && (ll - 1.0).abs() <= tol3d;
    let is_local = lf.abs() <= tol3d && (ll - edge_len).abs() <= tol3d;
    let is_shifted = (lf - raw_first).abs() <= tol3d && (ll - raw_last).abs() <= tol3d;
    if edge_len > tol3d && (is_unit || is_local || is_shifted) {
        return Ok(Handle::new(MappedLaw {
            inner: law.clone(),
            target_first: edge_first,
            target_last: edge_last,
            src_first: lf,
            src_last: ll,
        })
        .into_upcast());
    }
    Ok(law.clone())
}
