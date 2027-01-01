// SPDX-License-Identifier: GPL-2.0-only
//! Shared exact construction bounds; extraction preserves the proved line expressions.
pub(super) mod convolution;
mod enclosure;
mod rational;
pub(super) mod rounding;
pub(super) use enclosure::{RatioInterval, bernstein_enclosure};
pub(super) use rational::{ExactRatio, iter_gcd_bigint, positive_gcd_bigint};
pub(super) mod world;

pub(super) mod bernstein_bounds;
pub(super) mod bounded_dyadic;
pub(super) mod bounded_failure;
pub(super) mod dyadic_int;

pub(super) mod bernstein_curve;

pub(super) mod planar_hulls;

pub(super) mod circular_constants;
