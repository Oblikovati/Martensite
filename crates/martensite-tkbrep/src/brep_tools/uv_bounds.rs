//! The UV bounds of a face, a wire on a face or an edge on a face.
#[path = "uv_bounds_planar.rs"]
mod uv_bounds_planar;
use super::uv_periodicity::{Axis, EdgeBox, is_bspline_periodic};
use crate::brep::BRepTool;
use crate::brep::errors::null_object;
use crate::brep::tool::plane_of;
use crate::topexp::Explorer;
use crate::topods::{self, Wire};
use crate::topods::{EdgeView, FaceView};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomRectangularTrimmedSurface, GeomSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkgeombase::bnd_lib::Add2dCurve;
use martensite_tkmath::bnd::BoundingBox2;
use martensite_tkmath::toploc::Location;

/// UV bounds in the `UVBounds` output order `(UMin, UMax, VMin, VMax)`.
pub type UVBounds = (f64, f64, f64, f64);

/// The `(UMin, UMax, VMin, VMax)` of a box, all zero for a void box.
fn bounds_of(bounds: &BoundingBox2) -> Result<UVBounds, Failure> {
    if bounds.is_void() {
        return Ok((0.0, 0.0, 0.0, 0.0));
    }
    let [umin, vmin, umax, vmax] = bounds.get()?;
    Ok((umin, umax, vmin, vmax))
}

/// `BRepTools::UVBounds(F, UMin, UMax, VMin, VMax)`: the bounds of `AddUVBounds(F)`,
/// all zero when it adds nothing; `let (umin, umax, vmin, vmax) = uv_bounds(&face)?;`.
pub fn uv_bounds(face: &FaceView<'_>) -> Result<UVBounds, Failure> {
    let mut bounds = BoundingBox2::default();
    add_uv_bounds(face, &mut bounds)?;
    bounds_of(&bounds)
}

/// Computes `UVBounds(F)` when `(surface, location)` of `face` have already been fetched.
pub(crate) fn uv_bounds_on_surface(
    face: &FaceView<'_>,
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
) -> Result<UVBounds, Failure> {
    let mut bounds = BoundingBox2::default();
    add_uv_bounds_on_surface(face, surface, location, &mut bounds)?;
    bounds_of(&bounds)
}

/// `BRepTools::UVBounds(F, W, ...)`: the bounds of the edges of `wire` on `face`;
/// `uv_bounds_of_wire(&face, &wire)?`.
pub fn uv_bounds_of_wire(face: &FaceView<'_>, wire: &Wire) -> Result<UVBounds, Failure> {
    let mut bounds = BoundingBox2::default();
    add_uv_bounds_of_wire(face, wire, &mut bounds)?;
    bounds_of(&bounds)
}

/// `BRepTools::UVBounds(F, E, ...)`: the bounds of the p-curve of `edge` on `face`;
/// `uv_bounds_of_edge(&face, &edge)?`.
pub fn uv_bounds_of_edge(face: &FaceView<'_>, edge: &EdgeView<'_>) -> Result<UVBounds, Failure> {
    let mut bounds = BoundingBox2::default();
    add_uv_bounds_of_edge(face, edge, &mut bounds)?;
    bounds_of(&bounds)
}

/// Precomputed per-face clamping metadata reused across all edges of a face or wire.
struct SurfaceClampContext {
    surface_bounds: (f64, f64, f64, f64),
    basis: Handle<dyn GeomSurface>,
    u_periodic: bool,
    v_periodic: bool,
}

impl SurfaceClampContext {
    fn from_surface(surface: &Handle<dyn GeomSurface>) -> Result<Self, Failure> {
        let Some(stored) = surface.get() else {
            return Err(null_object(
                "BRepTools::AddUVBounds: the face has no surface (a null dereference natively)",
            ));
        };
        let surface_bounds = stored.bounds();
        let basis = trimmed_basis(surface);
        let Some(basis_ref) = basis.get() else {
            return Err(null_object("BRepTools::AddUVBounds: null basis surface"));
        };
        let u_periodic = Axis::U.is_periodic(basis_ref);
        let v_periodic = Axis::V.is_periodic(basis_ref);
        Ok(Self {
            surface_bounds,
            basis,
            u_periodic,
            v_periodic,
        })
    }

    fn clamp(&self, mut edge_box: EdgeBox) -> Result<EdgeBox, Failure> {
        if !self.u_periodic
            && !is_bspline_periodic(&self.basis, Axis::U, self.surface_bounds, &edge_box)?
        {
            edge_box.clamp(Axis::U, self.surface_bounds);
        }
        if !self.v_periodic
            && !is_bspline_periodic(&self.basis, Axis::V, self.surface_bounds, &edge_box)?
        {
            edge_box.clamp(Axis::V, self.surface_bounds);
        }
        Ok(edge_box)
    }
}

/// `BRepTools::AddUVBounds(F, B)`: adds the bounds of the edges of the FORWARD face, or
/// the natural bounds of its surface when the edges add nothing (nothing when the
/// face has no surface); `add_uv_bounds(&face, &mut bounds)?`.
pub fn add_uv_bounds(face: &FaceView<'_>, bounds: &mut BoundingBox2) -> Result<(), Failure> {
    let (surface, location) = BRepTool::surface_with_location(face)?;
    add_uv_bounds_on_surface(face, &surface, &location, bounds)
}

fn add_uv_bounds_on_surface(
    face: &FaceView<'_>,
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
    bounds: &mut BoundingBox2,
) -> Result<(), Failure> {
    let mut face_box = BoundingBox2::default();
    let plane = plane_of(surface);
    if let Some(plane_ref) = plane.get() {
        uv_bounds_planar::add_planar_face_uv_bounds(
            face,
            surface,
            location,
            plane_ref,
            &mut face_box,
        )?;
    } else {
        add_nonplanar_face_uv_bounds(face, surface, location, &mut face_box)?;
    }
    if face_box.is_void() {
        let Some(surface) = surface.get() else {
            return Ok(());
        };
        let (umin, umax, vmin, vmax) = surface.bounds();
        face_box.update_bounds([umin, vmin], [umax, vmax]);
    }
    bounds.add_box(&face_box);
    Ok(())
}

fn add_nonplanar_face_uv_bounds(
    face: &FaceView<'_>,
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    let forward = topods::face(&face.oriented(Orientation::Forward))?;
    let mut clamp_ctx: Option<SurfaceClampContext> = None;
    let mut explorer = Explorer::new(&forward, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while explorer.more() {
        let edge = topods::edge(explorer.current())?;
        add_uv_bounds_of_edge_on_surface(
            &edge,
            surface,
            location,
            Orientation::Forward,
            &mut clamp_ctx,
            face_box,
        )?;
        explorer.next()?;
    }
    Ok(())
}

/// `BRepTools::AddUVBounds(F, W, B)`: adds the bounds of each edge of `wire` on `face`;
/// `add_uv_bounds_of_wire(&face, &wire, &mut bounds)?`.
pub fn add_uv_bounds_of_wire(
    face: &FaceView<'_>,
    wire: &Wire,
    bounds: &mut BoundingBox2,
) -> Result<(), Failure> {
    let (surface, location) = BRepTool::surface_with_location(face)?;
    let face_ori = face.orientation();
    let mut clamp_ctx: Option<SurfaceClampContext> = None;
    let mut explorer = Explorer::new(wire, ShapeEnum::Edge, ShapeEnum::Shape)?;
    while explorer.more() {
        let edge = topods::edge(explorer.current())?;
        add_uv_bounds_of_edge_on_surface(
            &edge,
            &surface,
            &location,
            face_ori,
            &mut clamp_ctx,
            bounds,
        )?;
        explorer.next()?;
    }
    Ok(())
}

/// `BRepTools::AddUVBounds(F, E, B)`: adds the box of the p-curve of `edge` on `face`,
/// clamped to the surface bounds in each non-periodic direction (a B-spline surface
/// whose points repeat across its bounds counts as periodic). An edge without a
/// p-curve adds nothing; `add_uv_bounds_of_edge(&face, &edge, &mut bounds)?`.
pub fn add_uv_bounds_of_edge(
    face: &FaceView<'_>,
    edge: &EdgeView<'_>,
    bounds: &mut BoundingBox2,
) -> Result<(), Failure> {
    let (surface, location) = BRepTool::surface_with_location(face)?;
    let mut clamp_ctx: Option<SurfaceClampContext> = None;
    add_uv_bounds_of_edge_on_surface(
        edge,
        &surface,
        &location,
        face.orientation(),
        &mut clamp_ctx,
        bounds,
    )
}

fn add_uv_bounds_of_edge_on_surface(
    edge: &EdgeView<'_>,
    surface: &Handle<dyn GeomSurface>,
    location: &Location,
    face_orientation: Orientation,
    clamp_ctx: &mut Option<SurfaceClampContext>,
    bounds: &mut BoundingBox2,
) -> Result<(), Failure> {
    let found = if face_orientation == Orientation::Reversed {
        let mut local = edge.to_edge();
        local.reverse();
        BRepTool::curve_on_surface(&local, surface, location)?
    } else {
        BRepTool::curve_on_surface(edge, surface, location)?
    };
    if found.pcurve.is_null() {
        return Ok(());
    }
    let mut curve_box = BoundingBox2::default();
    Add2dCurve::add_curve_range(&found.pcurve, found.first, found.last, 0.0, &mut curve_box)?;
    let [xmin, ymin, xmax, ymax] = if curve_box.is_void() {
        [0.0; 4]
    } else {
        curve_box.get()?
    };
    let ctx = match clamp_ctx {
        Some(existing) => existing,
        None => clamp_ctx.insert(SurfaceClampContext::from_surface(surface)?),
    };
    let edge_box = ctx.clamp(EdgeBox::new(xmin, ymin, xmax, ymax))?;
    let mut surface_box = BoundingBox2::default();
    surface_box.update_bounds(
        [edge_box.xmin, edge_box.ymin],
        [edge_box.xmax, edge_box.ymax],
    );
    bounds.add_box(&surface_box);
    Ok(())
}

/// The basis surface of a `Geom_RectangularTrimmedSurface`, the surface otherwise.
fn trimmed_basis(surface: &Handle<dyn GeomSurface>) -> Handle<dyn GeomSurface> {
    match surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        Some(trimmed) => trimmed.basis_surface(),
        None => surface.clone(),
    }
}
