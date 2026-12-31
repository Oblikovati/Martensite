use super::*;
use martensite_tkernel::standard::Handle;
use martensite_tkg3d::geom::{GeomPlane, GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkgeomalgo::geom2d_int::Geom2dCurveTool;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{Plane3, Transform3};
use martensite_tkmath::toploc::Location;

pub(super) struct SurfaceEval {
    pub(super) surface: Handle<dyn GeomSurface>,
    pub(super) location: Location,
    pub(super) plane: Option<Plane3>,
    transform: Option<Transform3>,
}

impl SurfaceEval {
    pub(super) fn for_face(face: &Face) -> Result<Self, Failure> {
        let (surface, location) = BRepTool::surface_with_location(face)?;
        let plane = extract_plane(&surface);
        let transform = (!location.is_identity()).then(|| location.transformation());
        Ok(Self {
            surface,
            location,
            plane,
            transform,
        })
    }

    #[inline]
    pub(super) fn point_at(&self, uv: Point2) -> Result<Point3, Failure> {
        let mut pt = match self.plane {
            Some(ref pln) => elslib::value(uv.x(), uv.y(), pln),
            None => self
                .surface
                .get()
                .ok_or_else(|| Failure::with_message("Standard_NullObject", "No surface"))?
                .value(uv.x(), uv.y())?,
        };
        if let Some(ref trsf) = self.transform {
            pt.transform(*trsf);
        }
        Ok(pt)
    }
}

fn extract_plane(surface: &Handle<dyn GeomSurface>) -> Option<Plane3> {
    if let Some(trimmed) = surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        return trimmed
            .basis_surface()
            .downcast_ref::<GeomPlane>()
            .map(GeomPlane::pln);
    }
    surface.downcast_ref::<GeomPlane>().map(GeomPlane::pln)
}

#[derive(Clone, Copy)]
pub(super) enum EdgeParameters {
    Three([f64; 3]),
    Linear {
        first: f64,
        last: f64,
        step: f64,
        len: usize,
    },
    Two([f64; 2]),
}

impl EdgeParameters {
    #[inline]
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Three(_) => 3,
            Self::Linear { len, .. } => *len,
            Self::Two(_) => 2,
        }
    }

    #[inline]
    pub(super) fn at(&self, index: usize) -> f64 {
        match *self {
            Self::Three(vals) => vals[index],
            Self::Two(vals) => vals[index],
            Self::Linear {
                first,
                last,
                step,
                len,
            } => {
                if index == 0 {
                    first
                } else if index + 1 == len {
                    last
                } else {
                    first + (index as f64) * step
                }
            }
        }
    }

    #[inline]
    pub(super) fn first(&self) -> f64 {
        self.at(0)
    }

    #[inline]
    pub(super) fn last(&self) -> f64 {
        self.at(self.len() - 1)
    }
}

pub(super) struct EdgeSampling {
    pub(super) curve: BRepAdaptorCurve2d,
    pub(super) degenerated: bool,
    pub(super) parameters: EdgeParameters,
}

impl EdgeSampling {
    pub(super) fn new(
        edge: &Edge,
        face: &Face,
        eval: &SurfaceEval,
    ) -> Result<Option<Self>, Failure> {
        let found = BRepTool::curve_on_surface(edge, &eval.surface, &eval.location)?;
        if found.pcurve.is_null() {
            return Ok(None);
        }
        let curve = BRepAdaptorCurve2d::from_edge_pcurve(edge, face, found.clone())?;
        let mut degenerated = vertex_degenerate(edge, face)?;
        if !degenerated {
            degenerated = curve_degenerate(&curve, eval, found.first, found.last)?;
        }
        BRepTool::edge_tolerance(edge)?;
        let parameters = oriented_parameters(edge, &curve, found.first, found.last)?;
        Ok(Some(Self {
            curve,
            degenerated,
            parameters,
        }))
    }

    pub(super) fn is_repeated(
        &self,
        eval: &SurfaceEval,
        index: usize,
        p: Point3,
        previous: Option<Point3>,
    ) -> Result<bool, Failure> {
        if self.degenerated || index == 0 {
            return Ok(false);
        }
        let Some(previous) = previous else {
            return Ok(false);
        };
        if p.square_distance(&previous) >= precision::square_confusion() {
            return Ok(false);
        }
        let mid_u = 0.5 * (self.parameters.at(index) + self.parameters.at(index - 1));
        let middle = eval.point_at(self.curve.value(mid_u)?)?;
        Ok(p.square_distance(&middle) < precision::square_confusion())
    }
}

fn edge_parameters(first: f64, last: f64, mut count: i32) -> EdgeParameters {
    if count == 2 {
        return EdgeParameters::Three([first, first + 0.0025 * (last - first), last]);
    }
    if count > 2 {
        count *= 4;
        let step = (last - first) / f64::from(count - 1);
        return EdgeParameters::Linear {
            first,
            last,
            step,
            len: count as usize,
        };
    }
    EdgeParameters::Two([first, last])
}

fn vertex_degenerate(edge: &Edge, face: &Face) -> Result<bool, Failure> {
    let (first, last) = topexp::vertices(edge, false);
    if !first.is_null() {
        BRepTool::vertex_tolerance(&first)?;
    }
    if !last.is_null() {
        BRepTool::vertex_tolerance(&last)?;
    }
    Ok(BRepTool::degenerated(edge)?
        || BRepTool::is_closed_on_face(edge, face)?
        || first.is_null()
        || last.is_null())
}

fn curve_degenerate(
    curve: &BRepAdaptorCurve2d,
    eval: &SurfaceEval,
    first: f64,
    last: f64,
) -> Result<bool, Failure> {
    let middle = eval.point_at(curve.value(0.5 * (first + last))?)?;
    let span = last - first;
    let tolerance = 0.25 * precision::confusion() * precision::confusion();
    for i in 0..=10 {
        let pt = eval.point_at(curve.value(first + f64::from(i) * span / 10.)?)?;
        if middle.square_distance(&pt) > tolerance {
            return Ok(false);
        }
    }
    Ok(true)
}

fn oriented_parameters(
    edge: &Edge,
    curve: &BRepAdaptorCurve2d,
    first: f64,
    last: f64,
) -> Result<EdgeParameters, Failure> {
    let count = Geom2dCurveTool::nb_samples(curve)?;
    let (first, last) = if edge.orientation() == Orientation::Forward {
        (first, last)
    } else {
        (last, first)
    };
    Ok(edge_parameters(first, last, count))
}
