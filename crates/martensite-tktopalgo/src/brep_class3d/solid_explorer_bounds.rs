//! Certified infinite-surface ray pre-rejection and lazy boundary UB-tree helpers for
//! `BRepClass3d_SolidExplorer` (#730).
use crate::brep_bnd_lib::BRepBndLib;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::ncollection::{UBTree, UBTreeFiller};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{
    GeomCylindricalSurface, GeomPlane, GeomRectangularTrimmedSurface, GeomSurface,
};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::bnd::BoundingBox3;
use martensite_tkmath::gp::{Cylinder3, Line3, Plane3, Xyz};

const CERTIFIED_RAY_MARGIN: f64 = 1.0e-5;

#[derive(Default)]
pub(super) struct BoundaryTree {
    pub(super) tree: UBTree<i32, BoundingBox3>,
    pub(super) map_ev: IndexedMapOfShape,
}

pub(super) fn build_boundary_tree(shape: &Shape) -> Result<BoundaryTree, Failure> {
    let mut map_ev = IndexedMapOfShape::default();
    let boundary = |o: Orientation| o != Orientation::Internal && o != Orientation::External;
    for face in Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape)? {
        if !boundary(face.orientation()) {
            continue;
        }
        for edge in Explorer::new(&face, ShapeEnum::Edge, ShapeEnum::Shape)? {
            if boundary(edge.orientation()) && !BRepTool::degenerated(&topods::edge(&edge)?)? {
                topexp::map_shapes(&edge, &mut map_ev, true, true);
            }
        }
    }
    let mut tree = UBTree::default();
    {
        let mut filler = UBTreeFiller::new(&mut tree, None, true);
        for i in 1..=map_ev.extent() {
            let mut bounds = BoundingBox3::default();
            BRepBndLib::add(map_ev.find_key(i)?, &mut bounds, true)?;
            filler.add(i as i32, bounds);
        }
        filler.fill();
    }
    Ok(BoundaryTree { tree, map_ev })
}

#[derive(Clone, Copy)]
pub(super) enum ElementaryBound {
    Plane(Plane3),
    Cylinder(Cylinder3),
    General,
}

impl ElementaryBound {
    pub(super) fn of(face: &Face) -> Self {
        let Ok((surface, location)) = BRepTool::surface_with_location(face) else {
            return Self::General;
        };
        if surface.is_null() {
            return Self::General;
        }
        let basis = unwrap_trimmed_basis(&surface);
        let trsf = location.transformation();
        if trsf.scale_factor() == 0.0 {
            return Self::General;
        }
        if let Some(plane) = basis.downcast_ref::<GeomPlane>() {
            let mut pln = plane.pln();
            if !location.is_identity() {
                pln.transform(trsf);
            }
            return Self::Plane(pln);
        }
        if let Some(cyl) = basis.downcast_ref::<GeomCylindricalSurface>() {
            let Ok(mut c) = cyl.cylinder() else {
                return Self::General;
            };
            if !location.is_identity() {
                c.transform(trsf);
            }
            return Self::Cylinder(c);
        }
        Self::General
    }

    /// True when `line` on `(-inf, max_w]` is certified to have zero non-parallel
    /// intersection points with the face's carrier surface.
    pub(super) fn line_definitely_misses(&self, line: &Line3, max_w: f64) -> bool {
        match self {
            Self::Plane(plane) => line_misses_plane(line, plane, max_w),
            Self::Cylinder(cyl) => line_misses_cylinder(line, cyl, max_w),
            Self::General => false,
        }
    }
}

fn unwrap_trimmed_basis(surface: &Handle<dyn GeomSurface>) -> Handle<dyn GeomSurface> {
    if let Some(trimmed) = surface.downcast_ref::<GeomRectangularTrimmedSurface>() {
        return trimmed.basis_surface();
    }
    surface.clone()
}

fn line_misses_plane(line: &Line3, plane: &Plane3, max_w: f64) -> bool {
    let normal = Xyz::from(plane.axis().direction());
    let dir = Xyz::from(line.direction());
    let denom = dir.dot(normal);
    let num = (plane.location().xyz() - line.location().xyz()).dot(normal);
    if denom.abs() <= 1.0e-11 {
        return num.abs() > CERTIFIED_RAY_MARGIN;
    }
    if max_w < 1.0e100 {
        let w = num / denom;
        return w > max_w + CERTIFIED_RAY_MARGIN;
    }
    false
}

fn line_misses_cylinder(line: &Line3, cyl: &Cylinder3, max_w: f64) -> bool {
    let axis_dir = Xyz::from(cyl.axis().direction());
    let delta = line.location().xyz() - cyl.location().xyz();
    let dir = Xyz::from(line.direction());
    let dp = delta - axis_dir * delta.dot(axis_dir);
    let vp = dir - axis_dir * dir.dot(axis_dir);
    let r_pad = cyl.radius() + CERTIFIED_RAY_MARGIN;
    let a = vp.square_modulus();
    if a <= 1.0e-20 {
        return dp.square_modulus() > r_pad * r_pad;
    }
    let half_b = dp.dot(vp);
    let c = dp.square_modulus() - r_pad * r_pad;
    let disc = half_b * half_b - a * c;
    if disc < 0.0 {
        return true;
    }
    if max_w < 1.0e100 {
        let w_min = (-half_b - disc.sqrt()) / a;
        return w_min > max_w + CERTIFIED_RAY_MARGIN;
    }
    false
}
