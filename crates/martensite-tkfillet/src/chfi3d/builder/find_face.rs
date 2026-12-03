//! The face closing a corner and the faces and edges around a vertex.
use super::ChFi3dBuilder;
use crate::chfi_ds::{CommonPoint, lock};
use crate::chfi3d::{index_of_surf_data, surf_data_at};
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Edge, Face, Shape, Vertex};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::ncollection::List;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::math::FunctionSample;

/// The sub-shapes of a type of a shape.
fn sub_shapes(s: &Shape, kind: ShapeEnum) -> Result<IndexedMapOfShape, Failure> {
    let mut m = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(s, kind, &mut m)?;
    Ok(m)
}

/// `cherche_face(map, E, F1, F2, F3, F)`: `f` set to the face of the list other than
/// the three containing the edge. As natively, `f` keeps its value when there is none,
/// the failure (StandardConstructionError) coming only when it is still null.
pub(super) fn cherche_face(
    map: &List<Shape>,
    e: &Edge,
    (f1, f2, f3): (&Face, &Face, &Face),
    f: &mut Face,
) -> Result<(), Failure> {
    for s in map.iter() {
        let fcur = topods::face(s)?;
        if fcur.is_same(f1) || fcur.is_same(f2) || fcur.is_same(f3) {
            continue;
        }
        if contain_e(&fcur, e)? {
            *f = fcur;
            return Ok(());
        }
    }
    if !f.is_null() {
        return Ok(());
    }
    Err(Failure::with_message(
        "Standard_ConstructionError",
        "Failed to find face.",
    ))
}

/// `cherche_edge1(F1, F2, Edge)`: the first edge common to the two faces
/// (StandardConstructionError when none).
pub(super) fn cherche_edge1(f1: &Face, f2: &Face) -> Result<Edge, Failure> {
    let (m1, m2) = (
        sub_shapes(f1.as_ref(), ShapeEnum::Edge)?,
        sub_shapes(f2.as_ref(), ShapeEnum::Edge)?,
    );
    for i in 1..=m1.extent() {
        let e1 = m1.find_key(i)?;
        for j in 1..=m2.extent() {
            if m2.find_key(j)?.is_same(e1) {
                return topods::edge(e1);
            }
        }
    }
    Err(Failure::with_message(
        "Standard_ConstructionError",
        "Failed to find edge.",
    ))
}

/// `containV(F1, V)`: the face has the vertex.
pub(super) fn contain_v(f1: &Face, v: &Vertex) -> Result<bool, Failure> {
    let m = sub_shapes(f1.as_ref(), ShapeEnum::Vertex)?;
    Ok((1..=m.extent()).any(|i| m.find_key(i).is_ok_and(|s| s.is_same(v.as_ref()))))
}

/// `containE(F1, E)`: the face has the edge.
pub(super) fn contain_e(f1: &Face, e: &Edge) -> Result<bool, Failure> {
    let m = sub_shapes(f1.as_ref(), ShapeEnum::Edge)?;
    Ok((1..=m.extent()).any(|i| m.find_key(i).is_ok_and(|s| s.is_same(e.as_ref()))))
}

/// `IsShrink(PC, Pf, Pl, Param, isU, tol)`: the pcurve stays on the iso `param` (of U or
/// V) between `pf` and `pl` (a line, or a spline sampled at 10 points).
pub(super) fn is_shrink(
    pc: &Geom2dAdaptorCurve,
    (pf, pl): (f64, f64),
    param: f64,
    is_u: bool,
    tol: f64,
) -> Result<bool, Failure> {
    let coord = |p: martensite_tkmath::gp::Point2| if is_u { p.x() } else { p.y() };
    match pc.get_type()? {
        CurveType::Line => Ok((coord(pc.value(pf)?) - param).abs() <= tol
            && (coord(pc.value(pl)?) - param).abs() <= tol),
        CurveType::BezierCurve | CurveType::BSplineCurve => {
            let sample = FunctionSample::new(pf, pl, 10);
            for i in 1..=sample.number_of_points() {
                if (coord(pc.value(sample.parameter(i))?) - param).abs() > tol {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

impl ChFi3dBuilder {
    /// `FindFace(V, P1, P2, Fv, Favoid)`: a face other than `favoid` containing the arcs of
    /// the two common points (`fv` left at the last face examined).
    pub(crate) fn find_face_avoid(
        &self,
        _v: &Vertex,
        (p1, p2): (&CommonPoint, &CommonPoint),
        fv: &mut Face,
        favoid: &Face,
    ) -> Result<bool, Failure> {
        if !(p1.is_on_arc() && p2.is_on_arc()) {
            return Ok(false);
        }
        let l1 = self.my_ef_map.find_from_key(p1.arc()?.as_ref())?;
        let l2 = self.my_ef_map.find_from_key(p2.arc()?.as_ref())?;
        for s in l1.iter() {
            *fv = topods::face(s)?;
            if !fv.is_same(favoid) && l2.iter().any(|f| f.is_same(fv.as_ref())) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Fallback for `FindFace` on keep-edge (`SurfRst`) corners where one side rides an
    /// obstacle edge (`c1` or `c2`). Never returns a face containing `arcspine`.
    pub(super) fn find_face_surf_rst(
        &self,
        v: &Vertex,
        arcspine: &Edge,
        (p1, p2): (&CommonPoint, &CommonPoint),
        obs_edges: (Option<Edge>, Option<Edge>),
        fv: &mut Face,
        favoid: &Face,
    ) -> Result<bool, Failure> {
        let vf = self.my_vf_map.find_from_key(v.as_ref())?;
        for allow_obs_face in [false, true] {
            for (obs_edge, p_obs) in [(obs_edges.1.as_ref(), p2), (obs_edges.0.as_ref(), p1)] {
                let Some(edge) = obs_edge else {
                    continue;
                };
                let obs_faces = self.my_ef_map.find_from_key(edge.as_ref())?;
                let v_obs = if p_obs.is_vertex() {
                    p_obs.vertex()?.clone()
                } else {
                    let (v1, v2) = topexp::vertices(edge, false);
                    let pt = p_obs.point();
                    let d1 = martensite_tkbrep::brep::BRepTool::pnt(&v1)?.square_distance(&pt);
                    let d2 = martensite_tkbrep::brep::BRepTool::pnt(&v2)?.square_distance(&pt);
                    if d1 <= d2 { v1 } else { v2 }
                };
                for s in vf.iter() {
                    *fv = topods::face(s)?;
                    if contain_e(fv, arcspine)? {
                        continue;
                    }
                    if !allow_obs_face
                        && (fv.is_same(favoid) || obs_faces.iter().any(|f| f.is_same(fv.as_ref())))
                    {
                        continue;
                    }
                    if contain_v(fv, &v_obs)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// `FindFace(V, P1, P2, Fv)`: a face containing the arcs of the two common points.
    pub(crate) fn find_face(
        &self,
        v: &Vertex,
        p: (&CommonPoint, &CommonPoint),
        fv: &mut Face,
    ) -> Result<bool, Failure> {
        self.find_face_avoid(v, p, fv, &Face::default())
    }

    /// The first and second edges at the vertex lying on the face.
    pub(super) fn edges_on_face(&self, vtx: &Vertex, fv: &Face) -> Result<(Edge, Edge), Failure> {
        let list = self.my_ve_map.find_from_key(vtx.as_ref())?;
        let mut arc1 = Edge::default();
        for s in list.iter() {
            arc1 = topods::edge(s)?;
            if contain_e(fv, &arc1)? {
                break;
            }
        }
        let mut arc2 = Edge::default();
        for s in list.iter() {
            arc2 = topods::edge(s)?;
            if contain_e(fv, &arc2)? && !arc2.is_same(&arc1) {
                break;
            }
        }
        Ok((arc1, arc2))
    }

    /// `MoreSurfdata(Index)`: the corner of one contour at the vertex has a second surface
    /// data meeting the first one on the edges of the face closing it.
    pub(crate) fn more_surfdata(&self, index: i32) -> Result<bool, Failure> {
        let stripe = self
            .my_vdata_map
            .find_from_index(index)?
            .first()
            .cloned()
            .ok_or_else(|| Failure::new("MoreSurfdata"))?;
        let vtx = self.my_vdata_map.find_key(index)?;
        let (num, sens) = index_of_surf_data(&vtx, &stripe)?;
        let isfirst = sens == 1;
        let fd = surf_data_at(&stripe, num)?;
        let (cv1, cv2) = {
            let g = lock(&fd);
            (g.vertex(isfirst, 1).clone(), g.vertex(isfirst, 2).clone())
        };
        let nbsurf = lock(&stripe)
            .set_of_surf_data()
            .map_or(0, |s| lock(s).len() as i32);
        let mut fv = Face::default();
        let inters = self.find_face(&vtx, (&cv1, &cv2), &mut fv)?;
        let num2 = if sens == 1 { 2 } else { nbsurf - 1 };
        if nbsurf == 1 || !inters {
            return Ok(false);
        }
        let (arc1, arc2) = self.edges_on_face(&vtx, &fv)?;
        let fd1 = surf_data_at(&stripe, num2)?;
        let (cv3, cv4) = {
            let g = lock(&fd1);
            (g.vertex(isfirst, 1).clone(), g.vertex(isfirst, 2).clone())
        };
        let mut oksurf = false;
        if cv3.is_on_arc() {
            if cv3.arc()?.is_same(&arc1) {
                oksurf |= cv1.point().distance(&cv3.point()) < 1.0e-4;
            } else if cv3.arc()?.is_same(&arc2) {
                oksurf |= cv2.point().distance(&cv3.point()) < 1.0e-4;
            }
        }
        if cv4.is_on_arc()
            && (cv1.point().distance(&cv4.point()) < 1.0e-4
                || (cv4.arc()?.is_same(&arc2) && cv2.point().distance(&cv4.point()) < 1.0e-4))
        {
            oksurf = true;
        }
        Ok(oksurf)
    }
}
