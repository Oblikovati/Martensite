//! `ChoixUV`: among the edges leaving a vertex on a face, the one the wire goes on
//! with (the smallest turning angle in 2d on a FORWARD face, the largest otherwise).
use super::wire_closed::{is_distance_in_2d_tolerance, is_distance_in_3d_tolerance};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorSurface};
use martensite_tkbrep::topods::{Edge, Face, Shape, Vertex};
use martensite_tkernel::ncollection::List;
use martensite_tkernel::standard::real::{real_first, real_last};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::Geom2dCurve;
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::gp::{self, Point2, Vector2};
use std::f64::consts::PI;

/// `CurveDirForParameter`: the point and the first non-null derivative (up to the
/// 100th) of the curve at `parameter`.
fn curve_dir_for_parameter(
    curve: &Geom2dAdaptorCurve,
    parameter: f64,
) -> Result<(Point2, Vector2), Failure> {
    let tol: f64 = gp::resolution();
    let (point, mut direction) = curve.d1(parameter)?;
    if direction.magnitude() <= tol {
        for order in 2..=100 {
            direction = curve.dn(parameter, order)?;
            if direction.magnitude() > tol {
                break;
            }
        }
    }
    Ok((point, direction))
}

/// The pcurve of `edge` on `face` with its range.
fn pcurve_of(
    edge: &Edge,
    face: &Face,
    pcurves: Option<&mut FacePCurves>,
) -> Result<(Handle<dyn Geom2dCurve>, f64, f64), Failure> {
    let found = FacePCurves::resolve(pcurves, edge, face)?;
    Ok((found.pcurve, found.first, found.last))
}

/// The reference of the choice: the pivot point and direction on `edge`.
struct Pivot {
    orientation: Orientation,
    parameter: f64,
    point: Point2,
    direction: Vector2,
}

/// The running choice and the last candidate point and parameter (read again after
/// the loop, as natively, even when they belong to a skipped edge).
struct Choice {
    index_min: usize,
    min_angle: f64,
    max_angle: f64,
    last_point: Point2,
    last_parameter: f64,
}

impl Choice {
    fn new() -> Self {
        Self {
            index_min: 0,
            min_angle: real_last(),
            max_angle: real_first(),
            last_point: Point2::new(0.0, 0.0),
            last_parameter: 0.0,
        }
    }

    /// Takes the candidate `index` with `angle` on a face of `orientation`.
    fn take(&mut self, index: usize, angle: f64, orientation: Orientation) {
        if orientation == Orientation::Forward {
            if angle < self.min_angle {
                self.index_min = index;
                self.min_angle = angle;
            }
        } else if angle > self.max_angle {
            self.index_min = index;
            self.max_angle = angle;
        }
    }
}

fn with_surface<'a>(
    face: &Face,
    pcurves: Option<&'a mut FacePCurves>,
    owned: &'a mut Option<BRepAdaptorSurface>,
) -> Result<&'a BRepAdaptorSurface, Failure> {
    if let Some(cache) = pcurves {
        return cache.unrestricted_surface(face);
    }
    match owned {
        Some(surface) => Ok(surface),
        None => Ok(owned.insert(BRepAdaptorSurface::with_face(face, false)?)),
    }
}

fn build_pivot(
    vertex: &Vertex,
    edge: &Edge,
    c2d: &Handle<dyn Geom2dCurve>,
    (first, last): (f64, f64),
) -> Result<Pivot, Failure> {
    let orientation = vertex.orientation();
    let parameter = if orientation == edge.orientation() {
        first
    } else {
        last
    };
    let (point, mut direction) =
        curve_dir_for_parameter(&Geom2dAdaptorCurve::with_curve(c2d)?, parameter)?;
    if orientation != edge.orientation() {
        direction = direction.reversed();
    }
    Ok(Pivot {
        orientation,
        parameter,
        point,
        direction,
    })
}

/// `ChoixUV(theVertex, theEdge, theFace, theLOfShape)`: keeps in `list` the edge the
/// wire goes on with from `vertex` after `edge` on `face`, or empties it; the
/// occurrences of `edge` are removed first.
pub(super) fn choix_uv(
    vertex: &Vertex,
    edge: &Edge,
    face: &Face,
    list: &mut List<Shape>,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<(), Failure> {
    list.retain(|shape| !edge.is_same(shape));
    let tol3d: f64 = BRepTool::vertex_tolerance(vertex)?;
    let mut owned: Option<BRepAdaptorSurface> = None;
    with_surface(face, pcurves.as_deref_mut(), &mut owned)?;
    let (c2d, first, last) = pcurve_of(edge, face, pcurves.as_deref_mut())?;
    if c2d.is_null() {
        return Ok(());
    }
    let pivot = build_pivot(vertex, edge, &c2d, (first, last))?;
    let choice = scan_candidates(
        &pivot,
        (face, tol3d, list),
        &mut owned,
        pcurves.as_deref_mut(),
    )?;
    let kept = choose(
        &pivot,
        &choice,
        (edge, face),
        &mut owned,
        (tol3d, list),
        pcurves,
    )?;
    apply_kept_candidate(list, kept);
    Ok(())
}

fn apply_kept_candidate(list: &mut List<Shape>, kept: Option<usize>) {
    match kept {
        Some(index) => keep_only(list, index),
        None => list.clear(),
    }
}

fn scan_candidates(
    pivot: &Pivot,
    (face, tol3d, list): (&Face, f64, &List<Shape>),
    owned_surface: &mut Option<BRepAdaptorSurface>,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<Choice, Failure> {
    let mut choice = Choice::new();
    for (pos, cand) in list.iter().enumerate() {
        let cache = pcurves.as_deref_mut();
        if let Some(ang) =
            candidate_angle(pivot, cand, face, owned_surface, tol3d, &mut choice, cache)?
        {
            choice.take(pos + 1, ang, face.orientation());
        }
    }
    Ok(choice)
}

/// The turning angle from the pivot direction to `candidate`, `None` when the
/// candidate is skipped (no pcurve, not at the pivot in 2d, null derivatives).
#[allow(clippy::too_many_arguments)]
fn candidate_angle(
    pivot: &Pivot,
    candidate: &Shape,
    face: &Face,
    owned_surface: &mut Option<BRepAdaptorSurface>,
    tol3d: f64,
    choice: &mut Choice,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<Option<f64>, Failure> {
    let edge = Edge::unchecked(candidate.clone());
    let (c2d, first, last) = pcurve_of(&edge, face, pcurves.as_deref_mut())?;
    if c2d.is_null() {
        return Ok(None);
    }
    let adaptor = Geom2dAdaptorCurve::with_curve(&c2d)?;
    let parameter = if pivot.orientation != edge.orientation() {
        first
    } else {
        last
    };
    choice.last_parameter = parameter;
    choice.last_point = adaptor.value(parameter)?;
    let surface = with_surface(face, pcurves, owned_surface)?;
    if !is_distance_in_2d_tolerance(surface, &choice.last_point, &pivot.point, tol3d)? {
        return Ok(None);
    }
    turning_angle_at(pivot, &adaptor, parameter, edge.orientation(), choice)
}

fn turning_angle_at(
    pivot: &Pivot,
    adaptor: &Geom2dAdaptorCurve,
    parameter: f64,
    edge_orientation: Orientation,
    choice: &mut Choice,
) -> Result<Option<f64>, Failure> {
    let (point, mut direction) = curve_dir_for_parameter(adaptor, parameter)?;
    choice.last_point = point;
    if pivot.orientation == edge_orientation {
        direction = direction.reversed();
    }
    let resolution: f64 = gp::resolution();
    if pivot.direction.magnitude() <= resolution || direction.magnitude() <= resolution {
        return Ok(None);
    }
    let mut angle: f64 = -pivot.direction.angle(direction)?;
    if angle < 0.0 {
        angle += 2.0 * PI;
    }
    Ok(Some(angle))
}

/// The kept position: the chosen candidate, else the single candidate when it meets
/// the pivot in 2d and 3d (and neither edge is degenerated), else none.
fn choose(
    pivot: &Pivot,
    choice: &Choice,
    (edge, face): (&Edge, &Face),
    owned_surface: &mut Option<BRepAdaptorSurface>,
    (tol3d, list): (f64, &List<Shape>),
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<Option<usize>, Failure> {
    if choice.index_min != 0 {
        return Ok(Some(choice.index_min));
    }
    let Some(found) = (list.extent() == 1)
        .then(|| list.first())
        .flatten()
        .cloned()
        .map(Edge::unchecked)
    else {
        return Ok(None);
    };
    if found.is_null() || BRepTool::degenerated(edge)? || BRepTool::degenerated(&found)? {
        return Ok(None);
    }
    let surface = with_surface(face, pcurves.as_deref_mut(), owned_surface)?;
    if !is_distance_in_2d_tolerance(surface, &choice.last_point, &pivot.point, tol3d)? {
        return Ok(None);
    }
    let params = (pivot.parameter, choice.last_parameter);
    Ok(meets_in_3d((edge, &found), face, params, tol3d, pcurves)?.then_some(1))
}

fn meets_in_3d(
    (edge, found): (&Edge, &Edge),
    face: &Face,
    (param_edge, param_found): (f64, f64),
    tol3d: f64,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<bool, Failure> {
    let (geom_surface, surface_loc) = match pcurves.as_deref() {
        Some(cache) => (cache.surface().clone(), cache.location().clone()),
        None => BRepTool::surface_with_location(face)?,
    };
    let pc_edge = FacePCurves::resolve(pcurves.as_deref_mut(), edge, face)?;
    let pc_found = FacePCurves::resolve(pcurves, found, face)?;
    let on_edge =
        BRepAdaptorCurve::from_edge_pcurve_on_surface(edge, &pc_edge, &geom_surface, &surface_loc)?
            .value(param_edge)?;
    let on_found = BRepAdaptorCurve::from_edge_pcurve_on_surface(
        found,
        &pc_found,
        &geom_surface,
        &surface_loc,
    )?
    .value(param_found)?;
    Ok(is_distance_in_3d_tolerance(&on_edge, &on_found, tol3d))
}

/// Keeps only the item at 1-based `index` of `list`.
fn keep_only(list: &mut List<Shape>, index: usize) {
    let kept: Vec<Shape> = list.iter().skip(index - 1).take(1).cloned().collect();
    list.clear();
    for shape in kept {
        list.append(shape);
    }
}
