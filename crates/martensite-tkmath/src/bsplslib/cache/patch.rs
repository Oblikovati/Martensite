//! Unshared, lock-free polynomial cache of one B-spline surface patch (`PatchCache`).
use super::CacheState;
use crate::bsplclib::CacheParams;
use crate::bsplslib::SurfaceD2;
use crate::gp::{Point3, Vector3};
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Failure;

/// Owned, lock-free Taylor coefficients of one surface span patch;
/// `let mut patch = PatchCache::new(3, false, &u, 3, false, &v, None)?;`.
#[derive(Clone)]
pub struct PatchCache {
    state: CacheState,
}

impl PatchCache {
    /// Allocates an unshared surface patch cache for the given degrees and flat knots;
    /// `let cache = PatchCache::new(3, false, &u_flat, 3, false, &v_flat, None)?;`.
    pub fn new(
        degree_u: i32,
        periodic_u: bool,
        flat_knots_u: &Array1<'_, f64>,
        degree_v: i32,
        periodic_v: bool,
        flat_knots_v: &Array1<'_, f64>,
        weights: Option<&Array2<'_, f64>>,
    ) -> Result<Self, Failure> {
        let state = CacheState::new(
            degree_u,
            periodic_u,
            flat_knots_u,
            degree_v,
            periodic_v,
            flat_knots_v,
            weights,
        )?;
        Ok(Self { state })
    }

    /// Tests whether `(u, v)` lies in the currently built span patch;
    /// `let valid = patch.is_cache_valid(0.5, 0.5);`.
    #[inline]
    pub fn is_cache_valid(&self, u: f64, v: f64) -> bool {
        self.state.is_cache_valid(u, v)
    }

    /// Returns the located U span metadata of this patch;
    /// `let start = patch.params_u().span_start;`.
    #[inline]
    pub fn params_u(&self) -> &CacheParams {
        &self.state.params_u
    }

    /// Returns the located V span metadata of this patch;
    /// `let start = patch.params_v().span_start;`.
    #[inline]
    pub fn params_v(&self) -> &CacheParams {
        &self.state.params_v
    }

    /// Recomputes the Taylor coefficients on the span containing `(u, v)`;
    /// `patch.build_cache(0.5, 0.5, &u_flat, &v_flat, &poles, None)?;`.
    pub fn build_cache(
        &mut self,
        u: f64,
        v: f64,
        ku: &Array1<'_, f64>,
        kv: &Array1<'_, f64>,
        poles: &Array2<'_, Point3>,
        weights: Option<&Array2<'_, f64>>,
    ) -> Result<(), Failure> {
        self.state.build_cache(u, v, ku, kv, poles, weights)
    }

    /// Evaluates the patch point at `(u, v)`;
    /// `let point = patch.d0(0.5, 0.5)?;`.
    #[inline]
    pub fn d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        self.state.d0(u, v)
    }

    /// Evaluates the patch point at `[-1, 1]` local span coordinates;
    /// `let point = patch.d0_local(0.0, 0.0)?;`.
    #[inline]
    pub fn d0_local(&self, local_u: f64, local_v: f64) -> Result<Point3, Failure> {
        self.state.d0_local(local_u, local_v)
    }

    /// Evaluates the patch point and first partial derivatives at `(u, v)`;
    /// `let (point, d1u, d1v) = patch.d1(0.5, 0.5)?;`.
    #[inline]
    pub fn d1(&self, u: f64, v: f64) -> Result<(Point3, Vector3, Vector3), Failure> {
        self.state.d1(u, v)
    }

    /// Evaluates the patch point and first derivatives at `[-1, 1]` local coordinates;
    /// `let (point, d1u, d1v) = patch.d1_local(0.0, 0.0)?;`.
    #[inline]
    pub fn d1_local(
        &self,
        local_u: f64,
        local_v: f64,
    ) -> Result<(Point3, Vector3, Vector3), Failure> {
        self.state.d1_local(local_u, local_v)
    }

    /// Evaluates the patch point and derivatives up to second order at `(u, v)`;
    /// `let d2 = patch.d2(0.5, 0.5)?;`.
    #[inline]
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, Failure> {
        self.state.d2(u, v)
    }

    /// Evaluates the patch point and second derivatives at `[-1, 1]` local coordinates;
    /// `let d2 = patch.d2_local(0.0, 0.0)?;`.
    #[inline]
    pub fn d2_local(&self, local_u: f64, local_v: f64) -> Result<SurfaceD2, Failure> {
        self.state.d2_local(local_u, local_v)
    }
}

#[cfg(test)]
mod tests {
    use super::PatchCache;

    fn check_send_sync<T: Send + Sync>() {}

    #[test]
    fn assert_send_sync() {
        check_send_sync::<PatchCache>();
    }
}
