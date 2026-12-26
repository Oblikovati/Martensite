// SPDX-License-Identifier: GPL-2.0-only
//! The named declines and the checked result of a guided loft (#616, #697).
use martensite_tkbrep::topods::Solid;

/// Why a section cannot take part in a guided loft.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileDefect {
    /// The wire does not close: `gap` between its last and first points.
    Open {
        /// Distance between the walk end and start.
        gap: f64,
    },
    /// The wire encloses no more area than the square of the tolerance.
    Degenerate,
    /// The wire is not planar: `deviation` of its farthest point from its plane.
    NonPlanar {
        /// Largest distance from the best plane.
        deviation: f64,
    },
    /// The section plane contains the loft direction, so its walk direction is not
    /// defined: `cosine` between the section normal and the loft direction.
    EdgeOnToLoft {
        /// Cosine of the angle between the normal and the loft direction.
        cosine: f64,
    },
}

/// Named decline when a guided loft input violates geometric or topological invariants.
#[derive(Clone, Debug, PartialEq)]
pub enum GuidedLoftDecline {
    /// Fewer than 2 sections were provided.
    TooFewProfiles {
        /// Number of sections given.
        count: usize,
    },
    /// No guide rails were provided.
    MissingGuideRails,
    /// A tolerance is not finite and positive.
    InvalidTolerance {
        /// The offending value.
        value: f64,
    },
    /// A section cannot be lofted.
    IncompatibleProfile {
        /// Name of the offending station.
        station: String,
        /// What is wrong with it.
        defect: ProfileDefect,
    },
    /// A guide rail does not meet a section within the tolerance.
    RailStationMismatch {
        /// Name of the offending guide rail.
        rail: String,
        /// Name of the station where the gap occurred.
        station: String,
        /// Minimum distance between the rail and the section.
        gap: f64,
    },
    /// A guide rail meets a section at more than one place.
    AmbiguousRailContact {
        /// Name of the offending guide rail.
        rail: String,
        /// Name of the station.
        station: String,
        /// Largest distance between two contact points.
        spread: f64,
    },
    /// The rails meet a section in another cyclic order than the first section, or two
    /// rails meet a section at the same point.
    RailOrderMismatch {
        /// Name of the offending guide rail.
        rail: String,
        /// Name of the station.
        station: String,
    },
    /// A rail does not meet the sections in their order along the rail.
    RailDirectionMismatch {
        /// Name of the offending guide rail.
        rail: String,
        /// Name of the first station met out of order.
        station: String,
    },
    /// A rail point lies at the centre of an intermediate ring, where the ring scale is
    /// not defined.
    DegenerateRailAnchor {
        /// Name of the offending guide rail.
        rail: String,
        /// Name of the station that starts the span.
        station: String,
        /// Distance between the rail anchor and the ring centre.
        radius: f64,
    },
    /// The built surface stays farther from a rail than the rail tolerance at the
    /// finest ring density.
    RailDeviationExceeded {
        /// Name of the offending guide rail.
        rail: String,
        /// Measured largest rail-to-surface distance.
        distance: f64,
        /// The requested bound.
        tolerance: f64,
    },
    /// The lofted solid failed BRepCheck validity.
    InvalidSolid,
}

/// The measured largest distance between one rail and the loft surface.
///
/// This is a sampled estimate: the rail is sampled between consecutive rings and each
/// sample is projected on the lateral faces; `samples` tells how many were taken.
#[derive(Clone, Debug, PartialEq)]
pub struct RailDistance {
    /// Rail name.
    pub rail: String,
    /// Largest sampled rail-to-surface distance.
    pub distance: f64,
    /// Number of rail samples.
    pub samples: usize,
}

/// Detached, validated solid produced by a guided loft.
#[derive(Clone, Debug)]
pub struct GuidedLoftResult {
    pub(super) solid: Solid,
    pub(super) station_names: Vec<String>,
    pub(super) rail_names: Vec<String>,
    pub(super) volume: f64,
    pub(super) is_valid: bool,
    pub(super) rail_distances: Vec<RailDistance>,
    pub(super) rings_per_span: usize,
}

impl GuidedLoftResult {
    /// Detached solid resulting from the guided loft; `result.solid()`.
    pub fn solid(&self) -> &Solid {
        &self.solid
    }
    /// Ordered profile station names; `result.station_names()`.
    pub fn station_names(&self) -> &[String] {
        &self.station_names
    }
    /// Guide rail names in input order; `result.rail_names()`.
    pub fn rail_names(&self) -> &[String] {
        &self.rail_names
    }
    /// Solid volume from `BRepGProp::volume_properties`; `result.volume()`.
    pub fn volume(&self) -> f64 {
        self.volume
    }
    /// Whether `BRepCheckAnalyzer` certified the solid valid; `result.is_valid()`.
    pub fn is_valid(&self) -> bool {
        self.is_valid
    }
    /// Measured rail-to-surface distance per rail, in input order; `result.rail_distances()`.
    pub fn rail_distances(&self) -> &[RailDistance] {
        &self.rail_distances
    }
    /// Rings skinned per span between two sections; `result.rings_per_span()`.
    pub fn rings_per_span(&self) -> usize {
        self.rings_per_span
    }
}
