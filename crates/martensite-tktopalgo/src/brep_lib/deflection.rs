//! `BRepLib::UpdateDeflection`: the deflection of the face triangulations measured
//! against their surfaces.
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Edge, Face, Shape};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::native::std_max;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::elslib;
use martensite_tkmath::geom_abs::SurfaceType;
use martensite_tkmath::gp::{
    Cone3, Cylinder3, Plane3, Point2, Point3, Sphere3, Torus3, Transform3, Xy, Xyz,
};
use martensite_tkmath::poly::{Triangulation, mesh_purpose};
use martensite_tkmath::toploc::Location;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

type LinkSet = HashSet<u64, BuildHasherDefault<FastU64Hasher>>;

#[derive(Default)]
struct FastU64Hasher(u64);

impl Hasher for FastU64Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        let mixed = value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut acc = 0_u64;
        for &byte in bytes {
            acc = acc.wrapping_mul(0x0100_0000_01B3) ^ u64::from(byte);
        }
        self.0 = acc;
    }
}

enum AnalyticSurface {
    Plane(Plane3),
    Cylinder(Cylinder3),
    Cone(Cone3),
    Sphere(Sphere3),
    Torus(Torus3),
    Other,
}

/// `EvalDeflection`: the square distance of a 3d point to the surface point of its UV.
struct EvalDeflection {
    analytic: AnalyticSurface,
    surface: BRepAdaptorSurface,
}

impl EvalDeflection {
    fn new(surface: BRepAdaptorSurface) -> Result<Self, Failure> {
        let analytic = match surface.get_type()? {
            SurfaceType::Plane => AnalyticSurface::Plane(surface.plane()?),
            SurfaceType::Cylinder => AnalyticSurface::Cylinder(surface.cylinder()?),
            SurfaceType::Cone => AnalyticSurface::Cone(surface.cone()?),
            SurfaceType::Sphere => AnalyticSurface::Sphere(surface.sphere()?),
            SurfaceType::Torus => AnalyticSurface::Torus(surface.torus()?),
            _ => AnalyticSurface::Other,
        };
        Ok(Self { analytic, surface })
    }

    #[inline]
    fn surface_point(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        Ok(match &self.analytic {
            AnalyticSurface::Plane(plane) => elslib::value(u, v, plane),
            AnalyticSurface::Cylinder(cylinder) => elslib::value(u, v, cylinder),
            AnalyticSurface::Cone(cone) => elslib::value(u, v, cone),
            AnalyticSurface::Sphere(sphere) => elslib::value(u, v, sphere),
            AnalyticSurface::Torus(torus) => elslib::value(u, v, torus),
            AnalyticSurface::Other => self.surface.d0(u, v)?,
        })
    }

    #[inline]
    fn eval(&self, point2d: Point2, point3d: Point3) -> Result<f64, Failure> {
        let on_surface = self.surface_point(point2d.x(), point2d.y())?;
        Ok((point3d.xyz() - on_surface.xyz()).square_modulus())
    }
}

/// "Collect all nodes of degenerative edges": their elements are skipped because of
/// the distortions of the passage from UV space to 3D.
#[derive(Default)]
struct DegeneratedNodeMask {
    words: Vec<u64>,
    overflow: Vec<i32>,
    has_any: bool,
}

impl DegeneratedNodeMask {
    fn from_face(
        face: &Face,
        triangulation: &Handle<Triangulation>,
        location: &Location,
        nb_nodes: i32,
    ) -> Result<Self, Failure> {
        let mut mask = Self::default();
        let mut explorer = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
        while explorer.more() {
            let edge = Edge::unchecked(explorer.current().clone());
            explorer.next()?;
            if BRepTool::degenerated(&edge)? {
                mask.insert_edge_nodes(&edge, triangulation, location, nb_nodes)?;
            }
        }
        Ok(mask)
    }

    fn insert_edge_nodes(
        &mut self,
        edge: &Edge,
        triangulation: &Handle<Triangulation>,
        location: &Location,
        nb_nodes: i32,
    ) -> Result<(), Failure> {
        let polygon = BRepTool::polygon_on_triangulation(edge, triangulation, location)?;
        let Some(polygon) = polygon.get() else {
            return Ok(());
        };
        if self.words.is_empty() && nb_nodes > 0 {
            self.words.resize((nb_nodes as usize + 64) / 64, 0);
        }
        let array = polygon.nodes();
        for index in array.lower()..=array.upper() {
            self.insert(polygon.node(index)?);
        }
        Ok(())
    }

    fn insert(&mut self, node: i32) {
        self.has_any = true;
        if node > 0 && (node as usize) < self.words.len() * 64 {
            let idx = node as usize;
            self.words[idx >> 6] |= 1_u64 << (idx & 63);
            return;
        }
        self.overflow.push(node);
    }

    #[inline]
    fn contains_any(&self, nodes: [i32; 3]) -> bool {
        if !self.has_any {
            return false;
        }
        self.contains(nodes[0]) || self.contains(nodes[1]) || self.contains(nodes[2])
    }

    #[inline]
    fn contains(&self, node: i32) -> bool {
        if node > 0 && (node as usize) < self.words.len() * 64 {
            let idx = node as usize;
            return ((self.words[idx >> 6] >> (idx & 63)) & 1) != 0;
        }
        self.overflow.contains(&node)
    }
}

/// `BRepLib::UpdateDeflection(S)`: for every face with a surface and a triangulation
/// with UV nodes, sets the deflection of the triangulation to the largest distance of
/// the centroids of its triangles and of the middles of its inner links to the surface,
/// skipping the triangles on the nodes of degenerated edges;
/// `brep_lib::update_deflection(&shape)?`.
pub fn update_deflection(shape: &Shape) -> Result<(), Failure> {
    let mut explorer = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape)?;
    while explorer.more() {
        let face = Face::unchecked(explorer.current().clone());
        explorer.next()?;
        update_face_deflection(&face)?;
    }
    Ok(())
}

fn update_face_deflection(face: &Face) -> Result<(), Failure> {
    if BRepTool::surface(face)?.is_null() {
        return Ok(());
    }
    let (triangulation, location) = BRepTool::triangulation(face, mesh_purpose::NONE)?;
    let Some(mesh) = triangulation.get() else {
        return Ok(());
    };
    if !mesh.has_uv_nodes() {
        return Ok(());
    }
    let degenerated =
        DegeneratedNodeMask::from_face(face, &triangulation, &location, mesh.nb_nodes())?;
    let tool = EvalDeflection::new(BRepAdaptorSurface::with_face(face, false)?)?;
    let sq_deflection = mesh_deflection(mesh, &tool, &degenerated, &location)?;
    mesh.set_deflection(sq_deflection.sqrt());
    Ok(())
}

/// The point of coordinates `xyz`.
#[inline]
fn point_of(xyz: Xyz) -> Point3 {
    Point3::new(xyz.x(), xyz.y(), xyz.z())
}

#[inline]
fn packed_link_key(first: i32, second: i32) -> u64 {
    let (lo, hi) = if first < second {
        (first as u32, second as u32)
    } else {
        (second as u32, first as u32)
    };
    (u64::from(lo) << 32) | u64::from(hi)
}

/// The largest square deviation of the triangle centroids and of the middles of the
/// links met twice (inner links; the boundary ones are distorted).
fn mesh_deflection(
    mesh: &Triangulation,
    tool: &EvalDeflection,
    degenerated: &DegeneratedNodeMask,
    location: &Location,
) -> Result<f64, Failure> {
    let nb_triangles = mesh.nb_triangles();
    let mut links = new_link_set(nb_triangles);
    let trsf = (!location.is_identity()).then(|| location.transformation());
    let mut sq_deflection = 0.0;
    for tri_index in 1..=nb_triangles {
        let (n0, n1, n2) = mesh.triangle(tri_index)?.get();
        if !degenerated.contains_any([n0, n1, n2]) {
            let tri_sq = triangle_deflection(mesh, tool, [n0, n1, n2], trsf, &mut links)?;
            sq_deflection = std_max(sq_deflection, tri_sq);
        }
    }
    Ok(sq_deflection)
}

fn new_link_set(nb_triangles: i32) -> LinkSet {
    let capacity = (nb_triangles.max(0) as usize).saturating_mul(2);
    LinkSet::with_capacity_and_hasher(capacity, BuildHasherDefault::default())
}

#[inline]
fn triangle_points_3d(
    mesh: &Triangulation,
    nodes: [i32; 3],
    trsf: Option<Transform3>,
) -> Result<[Point3; 3], Failure> {
    let raw = [
        mesh.node(nodes[0])?,
        mesh.node(nodes[1])?,
        mesh.node(nodes[2])?,
    ];
    let Some(trsf) = trsf else {
        return Ok(raw);
    };
    Ok([
        raw[0].transformed(trsf),
        raw[1].transformed(trsf),
        raw[2].transformed(trsf),
    ])
}

#[inline]
fn triangle_deflection(
    mesh: &Triangulation,
    tool: &EvalDeflection,
    nodes: [i32; 3],
    trsf: Option<Transform3>,
    links: &mut LinkSet,
) -> Result<f64, Failure> {
    let p3d = triangle_points_3d(mesh, nodes, trsf)?;
    let p2d = [
        mesh.uv_node(nodes[0])?,
        mesh.uv_node(nodes[1])?,
        mesh.uv_node(nodes[2])?,
    ];
    let mid3d = point_of((p3d[0].xyz() + p3d[1].xyz() + p3d[2].xyz()) / 3.0);
    let mid2d = Point2::from((p2d[0].xy() + p2d[1].xy() + p2d[2].xy()) / 3.0);
    let centroid_sq = tool.eval(mid2d, mid3d)?;
    let links_sq = inner_links_deflection(tool, nodes, &p3d, &p2d, links)?;
    Ok(std_max(centroid_sq, links_sq))
}

#[inline]
fn inner_links_deflection(
    tool: &EvalDeflection,
    nodes: [i32; 3],
    p3d: &[Point3; 3],
    p2d: &[Point2; 3],
    links: &mut LinkSet,
) -> Result<f64, Failure> {
    let mut sq_deflection = 0.0;
    for i in 0..3 {
        let j = (i + 1) % 3;
        if links.insert(packed_link_key(nodes[i], nodes[j])) {
            continue;
        }
        let mid3d_l: Xyz = (p3d[i].xyz() + p3d[j].xyz()) / 2.0;
        let mid2d_l: Xy = (p2d[i].xy() + p2d[j].xy()) / 2.0;
        let dev = tool.eval(Point2::from(mid2d_l), point_of(mid3d_l))?;
        sq_deflection = std_max(sq_deflection, dev);
    }
    Ok(sq_deflection)
}
