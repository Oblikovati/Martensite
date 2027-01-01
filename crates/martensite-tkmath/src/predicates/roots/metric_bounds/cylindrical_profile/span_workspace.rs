// SPDX-License-Identifier: GPL-2.0-only
//! Operation-local workspace sharing captured curve, trigonometric, and residual bounds.
use super::super::cylindrical_storage::{
    self, CertifiedCylindricalStorage, CylindricalStorageError, CylindricalStorageFailure,
    CylindricalStorageQuery,
};
use super::span_cache::{ResidualInput, SpanCache};
use super::*;
use num_bigint::Sign;

/// Operation-local workspace for cylindrical span storage, profile, and cap-trim proofs.
/// Reuses identical or reversed enclosures at matching precision while preserving independent receipts.
/// Example: `let proof = workspace.certify_profile(query, || false)?;`.
#[derive(Default)]
pub struct CylindricalSpanWorkspace {
    cache: SpanCache,
}

impl CylindricalSpanWorkspace {
    /// Certify two stored depth rails, reusing captured curves and squared terms across spans.
    /// Example: `let storage = workspace.certify_storage(query, || false)?;`.
    pub fn certify_storage(
        &mut self,
        query: CylindricalStorageQuery<'_>,
        mut cancelled: impl FnMut() -> bool + Send,
    ) -> Result<CertifiedCylindricalStorage, CylindricalStorageError> {
        self.execute_storage(query, &mut cancelled)
            .map_err(|cause| CylindricalStorageError {
                requested_options: query.options,
                requested_limits: query.limits,
                cause,
            })
    }

    /// Certify a cylindrical profile against an authored or cap-chart source curve.
    /// Example: `let profile = workspace.certify_profile(query, || false)?;`.
    pub fn certify_profile(
        &mut self,
        query: CylindricalProfileQuery<'_>,
        mut cancelled: impl FnMut() -> bool + Send,
    ) -> Result<CertifiedCylindricalProfile, CylindricalProfileError> {
        self.execute_profile(query, &mut cancelled)
            .map_err(|cause| CylindricalProfileError {
                requested_options: query.options,
                requested_spatial_limit: query.spatial_limit,
                cause,
            })
    }

    /// Certify a full-domain `[0, 1]` cylindrical cap trim trace.
    /// Example: `let trim = workspace.certify_trim(query, || false)?;`.
    pub fn certify_trim(
        &mut self,
        query: CylindricalTrimQuery<'_>,
        mut cancelled: impl FnMut() -> bool + Send,
    ) -> Result<CertifiedCylindricalTrim, CylindricalTrimError> {
        self.execute_trim(query, &mut cancelled)
            .map_err(|cause| CylindricalTrimError {
                radius: query.radius,
                requested_spatial_limit: query.spatial_limit,
                requested_options: query.options,
                cause,
            })
    }

    fn execute_storage(
        &mut self,
        query: CylindricalStorageQuery<'_>,
        cancelled: &mut (dyn FnMut() -> bool + Send),
    ) -> Result<CertifiedCylindricalStorage, CylindricalStorageFailure> {
        cylindrical_storage::admission::admit(&query)?;
        let mut arithmetic = Arithmetic::new(
            cylindrical_storage::arithmetic_policy(query.options),
            cancelled,
        );
        let bounds = self.storage_bounds(query, &mut arithmetic)?;
        cylindrical_storage::admission::accept(bounds, query.limits)?;
        Ok(CertifiedCylindricalStorage::assemble(
            query,
            bounds,
            arithmetic.operations(),
        ))
    }

    fn storage_bounds(
        &mut self,
        query: CylindricalStorageQuery<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Result<[f64; 5], CylindricalStorageFailure> {
        let bits = query.options.fractional_bits;
        let (c0, w0) = self
            .cache
            .capture_curve(bits, query.curves[0], arithmetic)?;
        let (c1, w1) = self
            .cache
            .capture_curve(bits, query.curves[1], arithmetic)?;
        let radii = [
            arithmetic.scalar(query.radii[0])?,
            arithmetic.scalar(query.radii[1])?,
        ];
        let r0 = self.storage_radial(bits, query.curves[0], (&c0, &w0), &radii[0], arithmetic)?;
        let r1 = self.storage_radial(bits, query.curves[1], (&c1, &w1), &radii[1], arithmetic)?;
        let curves = [c0, c1];
        let weights = [w0, w1];
        cylindrical_storage::proof::finish_bounds(
            &curves,
            r0,
            r1,
            query.radii,
            &radii,
            &weights,
            arithmetic,
        )
    }

    fn storage_radial(
        &mut self,
        bits: u16,
        source: super::super::MetricBezier<'_, 3>,
        (stored, weight_min): (&[Vec<Interval>; 4], &Interval),
        radius: &Interval,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Result<f64, CylindricalStorageFailure> {
        let xy_sq = self
            .cache
            .storage_xy_squared(bits, source, stored, arithmetic)?;
        let r_sq = arithmetic.multiply(radius, radius)?;
        let ww = self
            .cache
            .weight_squared(bits, source, &stored[3], arithmetic)?;
        cylindrical_storage::proof::radial_tail(&xy_sq, &ww, radius, &r_sq, weight_min, arithmetic)
    }

    fn execute_trim(
        &mut self,
        query: CylindricalTrimQuery<'_>,
        cancelled: &mut (dyn FnMut() -> bool + Send),
    ) -> Checked<CertifiedCylindricalTrim> {
        trim::admit_full(query)?;
        let mut arithmetic = Arithmetic::new(profile_policy(query.options), cancelled);
        let bounds = self.trim_bounds(query, &mut arithmetic)?;
        accept_position(bounds[2], query.spatial_limit)?;
        Ok(CertifiedCylindricalTrim::assemble_full(
            query,
            bounds,
            arithmetic.operations(),
        ))
    }

    fn trim_bounds(
        &mut self,
        query: CylindricalTrimQuery<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[f64; 3]> {
        let bits = query.options.fractional_bits;
        let [angles, height] = self.cache.capture_uv(bits, query.pcurve, arithmetic)?;
        let (stored, weight) = self.cache.capture_curve(bits, query.curve, arithmetic)?;
        let trig = self.cache.enclose_trig(bits, &angles, arithmetic)?;
        let radius = arithmetic.scalar(query.radius)?;
        let ctx = ResidualInput {
            bits,
            curve: query.curve,
            stored: &stored,
            weight: &weight,
        };
        let xy = self.cache.xy_residual(
            ctx,
            (query.radius.to_bits(), &radius),
            &angles,
            &trig,
            arithmetic,
        )?;
        let ctx = ResidualInput {
            bits,
            curve: query.curve,
            stored: &stored,
            weight: &weight,
        };
        let h = self.cache.height_residual(ctx, &height, arithmetic)?;
        let total = arithmetic.add(&xy, &h)?;
        Ok([
            arithmetic.upper_f64(xy.upper)?,
            arithmetic.upper_f64(h.upper)?,
            arithmetic.upper_f64(total.upper)?,
        ])
    }

    fn execute_profile(
        &mut self,
        query: CylindricalProfileQuery<'_>,
        cancelled: &mut (dyn FnMut() -> bool + Send),
    ) -> Checked<CertifiedCylindricalProfile> {
        admission::admit(&query)?;
        let mut arithmetic = Arithmetic::new(profile_policy(query.options), cancelled);
        let bounds = self.profile_bounds(query, &mut arithmetic)?;
        accept_position(bounds[2], query.spatial_limit)?;
        Ok(CertifiedCylindricalProfile::assemble(
            query,
            bounds,
            arithmetic.operations(),
        ))
    }

    fn profile_bounds(
        &mut self,
        query: CylindricalProfileQuery<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[f64; 6]> {
        let bits = query.options.fractional_bits;
        let authored = self.cache.capture_authored(bits, query, arithmetic)?;
        let (stored, weight) = self.cache.capture_curve(bits, query.stored, arithmetic)?;
        let trig = self.cache.enclose_trig(bits, &authored[0], arithmetic)?;
        let ctx = ResidualInput {
            bits,
            curve: query.stored,
            stored: &stored,
            weight: &weight,
        };
        let pos = self.profile_position(query, &authored, &trig, ctx, arithmetic)?;
        let ctx = ResidualInput {
            bits,
            curve: query.stored,
            stored: &stored,
            weight: &weight,
        };
        let der = self.profile_derivatives(query, &authored, ctx, arithmetic)?;
        Ok([pos[0], pos[1], pos[2], der[0], der[1], der[2]])
    }

    fn profile_position(
        &mut self,
        query: CylindricalProfileQuery<'_>,
        authored: &[Vec<Interval>; 2],
        trig: &[Vec<Interval>; 2],
        ctx: ResidualInput<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[f64; 3]> {
        let radius = arithmetic.scalar(query.stored_radius)?;
        let residual = self.cache.xy_residual(
            ResidualInput { ..ctx },
            (query.stored_radius.to_bits(), &radius),
            &authored[0],
            trig,
            arithmetic,
        )?;
        let angular = angular_chord(&radius, &residual, query.stored_radius, arithmetic)?;
        let height = self.cache.height_residual(ctx, &authored[1], arithmetic)?;
        proof::report_bounds(query.support_radius, angular, height, arithmetic)
    }

    fn profile_derivatives(
        &mut self,
        query: CylindricalProfileQuery<'_>,
        authored: &[Vec<Interval>; 2],
        ctx: ResidualInput<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<[f64; 3]> {
        let angular = self.angular_derivative_bound(&authored[0], &ctx, arithmetic)?;
        let height = self.height_derivative_bound(&authored[1], &ctx, arithmetic)?;
        let angular = arithmetic.scalar(angular)?;
        let height = arithmetic.scalar(height)?;
        proof::report_bounds(query.support_radius, angular, height, arithmetic)
    }

    fn angular_derivative_bound(
        &mut self,
        authored_angles: &[Interval],
        ctx: &ResidualInput<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<f64> {
        let (norm, norm_lower) = self
            .cache
            .profile_norm(ctx.bits, ctx.curve, ctx.stored, arithmetic)?;
        let theta = self
            .cache
            .theta_numerator(ctx.bits, ctx.curve, ctx.stored, arithmetic)?;
        let theta_res = proof::derivative_residual(&theta, &norm, authored_angles, arithmetic)?;
        Ok(arithmetic.upper_quotient(&theta_res.upper, &norm_lower)?)
    }

    fn height_derivative_bound(
        &mut self,
        authored_height: &[Interval],
        ctx: &ResidualInput<'_>,
        arithmetic: &mut Arithmetic<'_>,
    ) -> Checked<f64> {
        let ww = self
            .cache
            .weight_squared(ctx.bits, ctx.curve, &ctx.stored[3], arithmetic)?;
        let z = self
            .cache
            .z_numerator(ctx.bits, ctx.curve, ctx.stored, arithmetic)?;
        let z_res = proof::derivative_residual(&z, &ww, authored_height, arithmetic)?;
        let weight_sq = arithmetic.multiply(ctx.weight, ctx.weight)?;
        Ok(arithmetic.upper_quotient(&z_res.upper, &weight_sq.lower)?)
    }
}

fn profile_policy(options: CylindricalProfileOptions) -> ArithmeticPolicy {
    ArithmeticPolicy {
        fractional_bits: options.fractional_bits,
        max_operations: options.max_operations,
    }
}

fn angular_chord(
    radius: &Interval,
    residual: &Interval,
    stored_radius: f64,
    arithmetic: &mut Arithmetic<'_>,
) -> Checked<Interval> {
    let gap = arithmetic.subtract(radius, residual)?;
    if gap.lower.sign() != Sign::Plus {
        return Err(CylindricalProfileFailure::DirectionUnresolved {
            residual: arithmetic.upper_f64(residual.upper.clone())?,
            radius: stored_radius,
        });
    }
    Ok(arithmetic.divide(residual, &gap)?)
}

const _: fn() = || {
    fn require_send_sync<T: Send + Sync>() {}
    require_send_sync::<CylindricalSpanWorkspace>();
};

#[cfg(test)]
#[path = "span_workspace_tests.rs"]
mod tests;
