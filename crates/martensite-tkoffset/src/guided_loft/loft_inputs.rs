// SPDX-License-Identifier: GPL-2.0-only
//! The sections, guide rails and tolerances of a guided loft (#616, #697).
use martensite_tkbrep::topods::{Edge, Wire};
use martensite_tkernel::ncollection::{Array1, HArray1};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::GeomCurve;
use martensite_tkgeomalgo::geom_api::Interpolate;
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPIMakeEdge, BRepBuilderAPIMakePolygon};

/// One named closed planar section of a guided loft: a wire of lines and curves.
#[derive(Clone, Debug)]
pub struct LoftSectionStation {
    name: String,
    wire: Wire,
}

impl LoftSectionStation {
    /// The section `wire` under `name`; the wire must be closed and planar.
    ///
    /// ```
    /// use martensite_tkmath::gp::{Axis2, Circle3, Direction3, Point3};
    /// use martensite_tkoffset::guided_loft::LoftSectionStation;
    /// use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeWire};
    /// let axis = Axis2::new(Point3::new(0.0, 0.0, 0.0), Direction3::new(0.0, 0.0, 1.0)?)?;
    /// let edge = BRepBuilderAPIMakeEdge::from_circ(Circle3::new(axis, 1.0)?)?.edge()?;
    /// let wire = BRepBuilderAPIMakeWire::from_edge(&edge)?.wire()?;
    /// assert_eq!(LoftSectionStation::new("base", wire).name(), "base");
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn new(name: impl Into<String>, wire: Wire) -> Self {
        Self {
            name: name.into(),
            wire,
        }
    }

    /// The closed polygon through `corners` under `name`, one line per side.
    ///
    /// ```
    /// use martensite_tkmath::gp::Point3;
    /// use martensite_tkoffset::guided_loft::LoftSectionStation;
    /// let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)].map(|(x, y)| Point3::new(x, y, 0.0));
    /// let triangle = LoftSectionStation::polygon("tri", &corners)?;
    /// assert_eq!(triangle.name(), "tri");
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn polygon(name: impl Into<String>, corners: &[Point3]) -> Result<Self, Failure> {
        let mut polygon = BRepBuilderAPIMakePolygon::new();
        for corner in corners {
            polygon.add_point(*corner)?;
        }
        polygon.close()?;
        Ok(Self::new(name, polygon.wire()?))
    }

    /// Station name for provenance tracking; `station.name()`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The section wire; `station.wire()`.
    pub fn wire(&self) -> &Wire {
        &self.wire
    }
}

/// One named guide rail: a curve that the loft surface must pass through. It meets
/// every section once, in the same order along the rail as the sections.
#[derive(Clone, Debug)]
pub struct LoftGuideRail {
    name: String,
    edge: Edge,
}

impl LoftGuideRail {
    /// The rail curve of `edge` under `name`; any bounded 3D curve.
    ///
    /// ```
    /// use martensite_tkmath::gp::Point3;
    /// use martensite_tkoffset::guided_loft::LoftGuideRail;
    /// use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeEdge;
    /// let edge = BRepBuilderAPIMakeEdge::from_points(Point3::new(1.0, 1.0, 0.0), Point3::new(2.0, 2.0, 4.0))?.edge()?;
    /// assert_eq!(LoftGuideRail::new("taper", edge).name(), "taper");
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn new(name: impl Into<String>, edge: Edge) -> Self {
        Self {
            name: name.into(),
            edge,
        }
    }

    /// The rail through `points` in order: the cubic B-spline that interpolates them.
    ///
    /// ```
    /// use martensite_tkmath::gp::Point3;
    /// use martensite_tkoffset::guided_loft::LoftGuideRail;
    /// let points = [(1.0, 0.0), (3.0, 2.0), (1.0, 4.0)].map(|(x, z)| Point3::new(x, x, z));
    /// assert_eq!(LoftGuideRail::through_points("bulge", &points)?.name(), "bulge");
    /// # Ok::<(), martensite_tkernel::standard::Failure>(())
    /// ```
    pub fn through_points(name: impl Into<String>, points: &[Point3]) -> Result<Self, Failure> {
        let mut interpolate = Interpolate::new(&owned_points(points)?, false, f64::EPSILON)?;
        interpolate.perform()?;
        let curve: Handle<dyn GeomCurve> = interpolate.curve()?.cast();
        Ok(Self::new(
            name,
            BRepBuilderAPIMakeEdge::from_curve(&curve)?.edge()?,
        ))
    }

    /// Rail name for provenance tracking; `rail.name()`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The rail edge; `rail.edge()`.
    pub fn edge(&self) -> &Edge {
        &self.edge
    }
}

/// The 1-based handle array of `points`, as the interpolators take them.
pub(super) fn owned_points(points: &[Point3]) -> Result<Handle<HArray1<Point3>>, Failure> {
    owned_values(points)
}

/// The 1-based handle array of `values`.
pub(super) fn owned_values<T: Clone + Default + Send + Sync + 'static>(
    values: &[T],
) -> Result<Handle<HArray1<T>>, Failure> {
    let upper = i32::try_from(values.len()).map_err(|_| array_failure(values.len()))?;
    let mut array: Array1<'static, T> =
        Array1::with_bounds(1, upper).map_err(|_| array_failure(values.len()))?;
    for (index, value) in (1..=upper).zip(values) {
        array[index] = value.clone();
    }
    Ok(Handle::new(HArray1::from_owned(array)))
}

/// The failure of an array that cannot hold `count` values (1..=count, count >= 1).
fn array_failure(count: usize) -> Failure {
    Failure::with_message(
        "Standard_RangeError",
        &format!("guided loft: cannot build an array of {count} values; expected 1..=i32::MAX"),
    )
}

/// The tolerances of a guided loft.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuidedLoftOptions {
    tolerance: f64,
    rail_tolerance: f64,
}

impl GuidedLoftOptions {
    /// `tolerance` bounds the gap between a rail and each section and is the skinning
    /// precision; `rail_tolerance` bounds the measured distance between each rail and the
    /// built surface. Both must be finite and positive, or the loft declines.
    ///
    /// ```
    /// use martensite_tkoffset::guided_loft::GuidedLoftOptions;
    /// let options = GuidedLoftOptions::new(1e-6, 1e-3);
    /// assert_eq!(options.rail_tolerance(), 1e-3);
    /// ```
    pub fn new(tolerance: f64, rail_tolerance: f64) -> Self {
        Self {
            tolerance,
            rail_tolerance,
        }
    }

    /// Rail-to-section gap bound and skinning precision; `options.tolerance()`.
    pub fn tolerance(&self) -> f64 {
        self.tolerance
    }

    /// Rail-to-surface distance bound; `options.rail_tolerance()`.
    pub fn rail_tolerance(&self) -> f64 {
        self.rail_tolerance
    }
}
