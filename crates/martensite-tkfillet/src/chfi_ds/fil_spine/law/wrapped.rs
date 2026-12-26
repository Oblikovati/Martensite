//! Wrapping and reparameterizing caller-supplied radius laws onto spine intervals, with
//! `LawConstant` extensions outside the law's bounds.
use super::pieces::{LawHandle, constant};
use crate::chfi_ds::errors::domain_error;
use martensite_tkernel::impl_transient;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::arrays::{at, put};
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkmath::geom_abs::Shape;

/// An ordered parameter interval `[first, last]`.
#[derive(Clone, Copy, Debug)]
pub(super) struct ParamSpan {
    pub first: f64,
    pub last: f64,
}

impl ParamSpan {
    pub(super) fn length(self) -> f64 {
        self.last - self.first
    }
}

/// Linearly maps parameter `x` in `target` onto `src` so per-edge laws authored in
/// `[0, 1]` or `[0, L_edge]` evaluate cleanly at spine abscissae.
struct MappedLaw {
    inner: LawHandle,
    target: ParamSpan,
    src: ParamSpan,
}
impl_transient!(MappedLaw, "ChFiDSMappedLaw", dyn LawFunction, interfaces: [dyn LawFunction]);

impl MappedLaw {
    fn scale(&self) -> f64 {
        self.src.length() / self.target.length()
    }

    fn to_src(&self, x: f64) -> f64 {
        self.src.first + (x - self.target.first) * self.scale()
    }

    fn to_target(&self, u: f64) -> f64 {
        self.target.first + (u - self.src.first) / self.scale()
    }
}

fn live_law(law: &LawHandle) -> Result<&dyn LawFunction, Failure> {
    law.get().ok_or_else(|| {
        domain_error(
            "ChFiDSFilSpine::ComputeLaw: null radius law handle; expected a non-null LawFunction",
        )
    })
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
        let src = ParamSpan {
            first: self.to_src(p_first),
            last: self.to_src(p_last),
        };
        let trimmed = live_law(&self.inner)?.trim(src.first, src.last, tol * self.scale().abs())?;
        Ok(Handle::new(MappedLaw {
            inner: trimmed,
            target: ParamSpan {
                first: p_first,
                last: p_last,
            },
            src,
        })
        .into_upcast())
    }

    fn bounds(&self) -> Result<(f64, f64), Failure> {
        Ok((self.target.first, self.target.last))
    }
}

/// Resolves a law's parametric bounds, triggering first evaluation on an uninitialized
/// `LawComposite` whose bounds are still `(-1e100, 1e100)` and propagating any error.
pub(super) fn resolved_bounds(law: &dyn LawFunction, probe: f64) -> Result<ParamSpan, Failure> {
    let (mut first, mut last) = law.bounds()?;
    if first <= -1.0e99 && last >= 1.0e99 {
        law.value(probe)?;
        (first, last) = law.bounds()?;
    }
    if !first.is_finite() || !last.is_finite() || last < first {
        return Err(domain_error(&format!(
            "ChFiDSFilSpine: invalid radius law bounds [{first}, {last}]; expected finite bounds with first <= last"
        )));
    }
    Ok(ParamSpan { first, last })
}

/// Appends `law` to `out` over `span`, clamping any extension outside `law`'s own bounds
/// with `LawConstant` pieces. Returns `(start_val, end_val)`.
pub(super) fn push_wrapped_law(
    out: &mut Vec<LawHandle>,
    law: &LawHandle,
    span: ParamSpan,
    tol3d: f64,
) -> Result<(f64, f64), Failure> {
    let live = live_law(law)?;
    let bounds = resolved_bounds(live, span.first)?;
    let start_val = live.value(bounds.first)?;
    let end_val = live.value(bounds.last)?;
    if bounds.length() <= precision::p_confusion() {
        out.push(constant(start_val, span.first, span.last));
        return Ok((start_val, end_val));
    }
    if span.first < bounds.first - tol3d {
        out.push(constant(start_val, span.first, bounds.first));
    }
    out.push(law.clone());
    if span.last > bounds.last + tol3d {
        out.push(constant(end_val, bounds.last, span.last));
    }
    Ok((start_val, end_val))
}

/// Adapts a per-edge law to target spine abscissa `edge` when the law was authored in
/// normalized `[0, 1]`, edge-local `[0, edge.length()]`, or unshifted periodic bounds `raw`.
pub(super) fn adapt_edge_law(
    law: &LawHandle,
    edge: ParamSpan,
    raw: ParamSpan,
    tol3d: f64,
) -> Result<LawHandle, Failure> {
    let live = live_law(law)?;
    let bounds = resolved_bounds(live, edge.first)?;
    let p_tol = precision::p_confusion();
    let aligned =
        (bounds.first - edge.first).abs() <= tol3d && (bounds.last - edge.last).abs() <= tol3d;
    if bounds.length() <= p_tol || aligned {
        return Ok(law.clone());
    }
    let edge_len = edge.length();
    let is_unit = bounds.first.abs() <= p_tol && (bounds.last - 1.0).abs() <= p_tol;
    let is_local = bounds.first.abs() <= tol3d && (bounds.last - edge_len).abs() <= tol3d;
    let is_shifted =
        (bounds.first - raw.first).abs() <= tol3d && (bounds.last - raw.last).abs() <= tol3d;
    if edge_len > tol3d && (is_unit || is_local || is_shifted) {
        return Ok(Handle::new(MappedLaw {
            inner: law.clone(),
            target: edge,
            src: bounds,
        })
        .into_upcast());
    }
    Ok(law.clone())
}
