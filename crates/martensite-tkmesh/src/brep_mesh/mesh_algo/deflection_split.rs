//! Split triangles whose geometric error requires additional surface samples.
use super::base::BaseMeshAlgoData;
use super::delaunay_insertion::DelaunayInsertionHooks;
use super::surface_eval::FastSurfaceEval;
use crate::brep_mesh::{
    BRepMeshDelaun, BRepMeshOrientedEdge, BRepMeshTriangle, DegreeOfFreedom, GeomTool,
    RangeSplitter,
};
use martensite_tkernel::ncollection::{List, Map, PackedMap};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkgeombase::geom_lib::norm_estim;
use martensite_tkmath::gp::{Direction3, Point2, Point3, Vector2, Vector3, Xy, Xyz};

/// `TriangleNodeInfo`: a node of the examined triangle.
#[derive(Clone, Copy, Default)]
struct TriangleNodeInfo {
    point_2d: Xy,
    point: Xyz,
    is_frontier_link: bool,
}

/// The deviation measure of a candidate point.
enum Deviation {
    /// `NormalDeviation`: distance to the triangle plane through `point`.
    Normal { point: Point3, normal: Vector3 },
    /// `LineDeviation`: deflection from the segment between two nodes.
    Line { first: Point3, last: Point3 },
}

impl Deviation {
    #[inline]
    fn normal(origin: Xyz, normal: Vector3) -> Self {
        Self::Normal {
            point: Point3::from(origin),
            normal,
        }
    }

    #[inline]
    fn line(first: Xyz, last: Xyz) -> Self {
        Self::Line {
            first: Point3::from(first),
            last: Point3::from(last),
        }
    }

    fn square_deviation(&self, point: Point3) -> Result<f64, Failure> {
        match self {
            Deviation::Normal {
                point: reference,
                normal,
            } => {
                let deflection = normal.dot(Vector3::between(*reference, point)).abs();
                Ok(deflection * deflection)
            }
            Deviation::Line { first, last } => {
                GeomTool::square_deflection_of_segment(*first, *last, point)
            }
        }
    }
}

/// The state of the deflection control kept across and within its passes.
pub(super) struct DeflectionPass {
    pub(super) max_sq_deflection: f64,
    sq_min_size: f64,
    pub(super) all_degenerated: bool,
    couples: Map<BRepMeshOrientedEdge>,
    pub(super) control_nodes: List<Point2>,
    circle_hits: Vec<i32>,
}

impl DeflectionPass {
    pub(super) fn new(sq_min_size: f64, couples: Map<BRepMeshOrientedEdge>) -> Self {
        Self {
            max_sq_deflection: -1.0,
            sq_min_size,
            all_degenerated: false,
            couples,
            control_nodes: crate::brep_mesh::range_splitter::new_surface_nodes(),
            circle_hits: Vec::new(),
        }
    }

    /// The reset at the start of a pass; false when the domain has no triangle.
    pub(super) fn start(&mut self, data: &BaseMeshAlgoData) -> bool {
        self.max_sq_deflection = -1.0;
        self.all_degenerated = true;
        self.control_nodes = crate::brep_mesh::range_splitter::new_surface_nodes();
        data.get_structure().elements_of_domain_extent() >= 1
    }

    /// Every domain triangle in packed-map order through `splitTriangleGeometry`.
    pub(super) fn split_domain<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
    ) -> Result<(), Failure> {
        let eval = FastSurfaceEval::from_face(algo.base_data().get_dface())?;
        let structure = algo.base_data().get_structure().clone();
        for triangle_id in structure.elements_of_domain().iter() {
            let triangle = structure.get_element(triangle_id)?;
            self.split_triangle_geometry(algo, mesher, &eval, &triangle)?;
        }
        Ok(())
    }

    /// `splitTriangleGeometry`: the center against the triangle plane, then the links.
    fn split_triangle_geometry<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        eval: &FastSurfaceEval,
        triangle: &BRepMeshTriangle,
    ) -> Result<(), Failure> {
        if triangle.movability() == DegreeOfFreedom::Deleted {
            return Ok(());
        }
        let nodes = algo.base_data().get_structure().element_nodes(triangle)?;
        let info = triangle_info(algo, triangle, &nodes)?;
        let Some(normal) = triangle_normal(&info)? else {
            return Ok(());
        };
        self.all_degenerated = false;
        let center = (info[0].point_2d + info[1].point_2d + info[2].point_2d) / 3.0;
        self.use_point(
            algo,
            mesher,
            eval,
            center,
            &Deviation::normal(info[0].point, normal),
        )?;
        self.split_links(algo, mesher, eval, &info, &nodes)
    }

    /// `splitLinks`: the middle of each non-frontier link not yet examined, kept when
    /// it deviates and passes the minimal size and angular checks.
    fn split_links<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        eval: &FastSurfaceEval,
        info: &[TriangleNodeInfo; 3],
        nodes: &[i32; 3],
    ) -> Result<(), Failure> {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let couple = BRepMeshOrientedEdge::new(nodes[i].min(nodes[j]), nodes[i].max(nodes[j]));
            if !info[i].is_frontier_link && self.couples.add(couple) {
                self.split_single_link(algo, mesher, eval, &info[i], &info[j])?;
            }
        }
        Ok(())
    }

    fn split_single_link<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        eval: &FastSurfaceEval,
        first: &TriangleNodeInfo,
        second: &TriangleNodeInfo,
    ) -> Result<(), Failure> {
        let middle = (first.point_2d + second.point_2d) / 2.0;
        let seg = Deviation::line(first.point, second.point);
        let skip = self.use_point(algo, mesher, eval, middle, &seg)?
            || reject_split_for_min_size(eval, self.sq_min_size, first, second, middle)?
            || link_ends_within_angle(algo, first, second)?;
        if !skip {
            self.control_nodes.append(Point2::from(middle));
        }
        Ok(())
    }

    /// `usePoint`: the point is queued when its deviation fails the deflection check.
    fn use_point<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        eval: &FastSurfaceEval,
        point_2d: Xy,
        deviation: &Deviation,
    ) -> Result<bool, Failure> {
        let point = eval.d0(point_2d.x(), point_2d.y())?;
        let sq_deviation = deviation.square_deviation(point)?;
        if self.check_deflection(algo, mesher, point_2d, point, sq_deviation)? {
            return Ok(false);
        }
        self.control_nodes.append(Point2::from(point_2d));
        Ok(true)
    }

    /// `checkDeflectionOfPointAndUpdateCache`: records the largest deviation; true when
    /// it is below the face deflection or the point is too close to existing nodes.
    fn check_deflection<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        point_2d: Xy,
        point: Point3,
        sq_deflection: f64,
    ) -> Result<bool, Failure> {
        if sq_deflection > self.max_sq_deflection {
            self.max_sq_deflection = sq_deflection;
        }
        let deflection = algo.base_data().get_dface().get_deflection();
        if sq_deflection < deflection * deflection {
            return Ok(true);
        }
        self.reject_by_min_size(algo, mesher, point_2d, point)
    }

    /// `rejectByMinSize`: whether a node of a triangle whose circumcircle contains the
    /// point lies within MinSize of it.
    fn reject_by_min_size<A: DelaunayInsertionHooks + ?Sized>(
        &mut self,
        algo: &A,
        mesher: &mut BRepMeshDelaun,
        point_2d: Xy,
        point: Point3,
    ) -> Result<bool, Failure> {
        let splitter = algo.insertion().get_range_splitter().range_state();
        let scaled = splitter.scale(Point2::from(point_2d), true).xy();
        self.circle_hits.clear();
        mesher
            .circles_mut()
            .select_into(scaled, &mut self.circle_hits)?;
        let sq_min = self.sq_min_size;
        any_circle_node_within_min_size(algo.base_data(), &self.circle_hits, point, sq_min)
    }
}

fn any_circle_node_within_min_size(
    data: &BaseMeshAlgoData,
    circle_hits: &[i32],
    point: Point3,
    sq_min_size: f64,
) -> Result<bool, Failure> {
    let mut used = PackedMap::<i32>::default();
    for &triangle_id in circle_hits {
        if triangle_has_near_node(data, triangle_id, point, sq_min_size, &mut used)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn triangle_has_near_node(
    data: &BaseMeshAlgoData,
    triangle_id: i32,
    point: Point3,
    sq_min_size: f64,
    used: &mut PackedMap<i32>,
) -> Result<bool, Failure> {
    let structure = data.get_structure();
    let triangle = structure.get_element(triangle_id)?;
    for node in structure.element_nodes(&triangle)? {
        if used.add(node) && point.square_distance(&node_point(data, node)?) < sq_min_size {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `getTriangleInfo`: the surface parameters, 3d point and frontier flag of each node.
fn triangle_info<A: DelaunayInsertionHooks + ?Sized>(
    algo: &A,
    triangle: &BRepMeshTriangle,
    nodes: &[i32; 3],
) -> Result<[TriangleNodeInfo; 3], Failure> {
    let data = algo.base_data();
    let structure = data.get_structure();
    let splitter = algo.insertion().get_range_splitter().range_state();
    let vertices = structure.get_nodes_3(*nodes)?;
    let movs = structure.link_movabilities_3(triangle.edges)?;
    let mut info = [TriangleNodeInfo::default(); 3];
    for i in 0..3 {
        let p2d = splitter
            .scale(Point2::from(*vertices[i].coord()), false)
            .xy();
        let p3d = mapped_node_xyz(data.get_nodes_map(), nodes[i], vertices[i].location_3d())?;
        info[i] = build_node_info(p2d, p3d, movs[i]);
    }
    Ok(info)
}

#[inline]
fn build_node_info(point_2d: Xy, point: Xyz, mov: DegreeOfFreedom) -> TriangleNodeInfo {
    TriangleNodeInfo {
        point_2d,
        point,
        is_frontier_link: mov == DegreeOfFreedom::Frontier,
    }
}

fn mapped_node_xyz(nodes_map: &[Point3], node: i32, location: i32) -> Result<Xyz, Failure> {
    usize::try_from(location)
        .ok()
        .and_then(|index| nodes_map.get(index))
        .map(Point3::xyz)
        .ok_or_else(|| {
            Failure::new(&format!(
                "BRepMesh_Deflection: missing 3d node for index {node} (location {location})"
            ))
        })
}

/// The 3d point of a structure node (`myNodesMap->Value(Location3d)`).
fn node_point(data: &BaseMeshAlgoData, node: i32) -> Result<Point3, Failure> {
    let location = data.get_structure().get_node(node)?.location_3d();
    usize::try_from(location)
        .ok()
        .and_then(|index| data.get_nodes_map().get(index).copied())
        .ok_or_else(|| {
            Failure::with_message(
                "Standard_OutOfRange",
                &format!("DeflectionControl: Location3d {location} of node {node}; expected an index below {}", data.get_nodes_map().len()),
            )
        })
}

/// `computeTriangleGeometry`: the unit normal of a non-degenerate triangle (3d links
/// longer than 1e-6, parametric area above 1e-9, normal above gp::Resolution()).
fn triangle_normal(info: &[TriangleNodeInfo; 3]) -> Result<Option<Vector3>, Failure> {
    let Some(links) = non_degenerate_3d_links(info) else {
        return Ok(None);
    };
    let link_1 = Vector2::from(info[1].point_2d - info[0].point_2d);
    let link_2 = Vector2::from(info[2].point_2d - info[1].point_2d);
    if link_1.crossed(link_2).abs().partial_cmp(&1.0e-9) != Some(std::cmp::Ordering::Greater) {
        return Ok(None);
    }
    let normal = links[0].crossed(links[1]);
    let res = martensite_tkmath::gp::resolution();
    if normal.square_magnitude().partial_cmp(&res) != Some(std::cmp::Ordering::Greater) {
        return Ok(None);
    }
    Ok(Some(normal.normalized()?))
}

fn non_degenerate_3d_links(info: &[TriangleNodeInfo; 3]) -> Option<[Vector3; 3]> {
    let mut links = [Vector3::default(); 3];
    for i in 0..3 {
        links[i] = Vector3::from(info[(i + 1) % 3].point - info[i].point);
        if links[i].square_magnitude() < 1.0e-12 {
            return None;
        }
    }
    Some(links)
}

/// `rejectSplitLinksForMinSize`: a half link shorter than MinSize.
fn reject_split_for_min_size(
    eval: &FastSurfaceEval,
    sq_min_size: f64,
    first: &TriangleNodeInfo,
    second: &TriangleNodeInfo,
    middle: Xy,
) -> Result<bool, Failure> {
    let point = eval.d0(middle.x(), middle.y())?.xyz();
    Ok((first.point - point).square_modulus() < sq_min_size
        || (second.point - point).square_modulus() < sq_min_size)
}

/// `checkLinkEndsForAngularDeviation`: true (keep the link) unless both end normals
/// exist and differ by more than AngleInterior.
fn link_ends_within_angle<A: DelaunayInsertionHooks + ?Sized>(
    algo: &A,
    first: &TriangleNodeInfo,
    second: &TriangleNodeInfo,
) -> Result<bool, Failure> {
    let dface_surface = algo.base_data().get_dface().get_surface();
    let surface = dface_surface.transformed_surface().geom_surface_original();
    let (mut n1, mut n2) = (Direction3::default(), Direction3::default());
    let tol = precision::confusion();
    let ok1 = norm_estim(&surface, Point2::from(first.point_2d), tol, &mut n1)? == 0;
    let ok2 = ok1 && norm_estim(&surface, Point2::from(second.point_2d), tol, &mut n2)? == 0;
    Ok(!(ok2 && n1.angle(&n2) > algo.base_data().get_parameters().angle_interior))
}
