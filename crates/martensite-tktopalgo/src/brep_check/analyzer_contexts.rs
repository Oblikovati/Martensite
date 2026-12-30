//! `BRepCheck_ParallelAnalyzer`: the checks of each shape of the analyzer in its
//! context. A failure of a check is caught and recorded as `CheckFail`, as the native
//! `catch (Standard_Failure)` blocks do; a missing checker leaves the analysis.
use super::analyzer::CheckerMap;
use super::cylindrical_curve_bounds::CylindricalCurveBounds;
use super::edge::BRepCheckEdge;
use super::explore::sub_shapes;
use super::face::BRepCheckFace;
use super::result::BRepCheckResult;
use super::status::BRepCheckStatus;
use super::{vertex::BRepCheckVertex, wire::BRepCheckWire};
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::topods::{Edge, Shape};
use martensite_tkbrep::toptools::MapOfShape;
use martensite_tkernel::osd::Parallel;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::predicates::roots::metric_bounds::CertifiedCylindricalTrim;
use std::sync::Mutex;

mod scoped_faces;
pub(super) use scoped_faces::run as check_scoped_faces;

/// One child occurrence already enumerated by this analyzer invocation.
pub(super) struct EnumeratedContext<'a> {
    context: &'a Shape,
    member: &'a Shape,
}

impl EnumeratedContext<'_> {
    pub(super) fn includes(&self, context: &Shape, member: &Shape) -> bool {
        self.context.is_equal(context) && self.member.is_same(member)
    }
}

/// The checker of `shape` in the map (Standard_NoSuchObject when it is missing).
fn checker_of(map: &CheckerMap, shape: &Shape) -> Result<Handle<dyn BRepCheckResult>, Failure> {
    map.find_from_key(shape).cloned()
}

/// `InContext(context)` on the checker of `sub`; a failure marks the context shape's
/// checker and the sub-shape's checker (on both shapes). True when it succeeded.
fn sub_in_context(
    map: &CheckerMap,
    sub: &Shape,
    context: &Shape,
    context_checker: &Handle<dyn BRepCheckResult>,
    curve_bound: Option<&CertifiedCylindricalTrim>,
    pcurves: Option<&mut FacePCurves>,
) -> Result<bool, Failure> {
    let checker = checker_of(map, sub)?;
    let member = EnumeratedContext {
        context,
        member: sub,
    };
    let outcome = check_enumerated(&checker, &member, curve_bound, pcurves);
    if outcome.is_err() {
        mark_failed(context_checker, context);
        if let Some(c) = checker.get() {
            c.set_fail_status(sub);
            c.set_fail_status(context);
        }
    }
    Ok(outcome.is_ok())
}

fn check_enumerated(
    checker: &Handle<dyn BRepCheckResult>,
    member: &EnumeratedContext<'_>,
    curve_bound: Option<&CertifiedCylindricalTrim>,
    pcurves: Option<&mut FacePCurves>,
) -> Result<(), Failure> {
    let Some(fallback) = checker.get() else {
        return Err(super::errors::null_object(
            "BRepCheck_Analyzer: null checker",
        ));
    };
    let parent = member.context;
    let checked = match member.member.shape_type()? {
        ShapeEnum::Edge => checker.downcast_ref::<BRepCheckEdge>().map(|edge| {
            edge.check_in_context_with_pcurves(parent, curve_bound, Some(member), pcurves)
        }),
        ShapeEnum::Vertex => checker
            .downcast_ref::<BRepCheckVertex>()
            .map(|vertex| vertex.check_context(parent, Some(member))),
        ShapeEnum::Wire => checker
            .downcast_ref::<BRepCheckWire>()
            .map(|wire| wire.check_context_with_pcurves(parent, Some(member), pcurves)),
        _ => None,
    };
    checked.unwrap_or_else(|| fallback.in_context(parent))
}

fn mark_failed(checker: &Handle<dyn BRepCheckResult>, shape: &Shape) {
    if let Some(c) = checker.get() {
        c.set_fail_status(shape);
    }
}

/// The distinct (IsSame) sub-shapes of `kind` of `shape`, each in context of `shape`.
fn subs_in_context(
    map: &CheckerMap,
    shape: &Shape,
    kind: ShapeEnum,
    checker: &Handle<dyn BRepCheckResult>,
) -> Result<(), Failure> {
    let mut seen = MapOfShape::default();
    for sub in sub_shapes(shape, kind)? {
        if seen.add(sub.clone()) {
            sub_in_context(map, &sub, shape, checker, None, None)?;
        }
    }
    Ok(())
}

/// An edge: its polygons on triangulations, then its vertices in its context.
fn check_edge(
    map: &CheckerMap,
    shape: &Shape,
    checker: &Handle<dyn BRepCheckResult>,
) -> Result<(), Failure> {
    let polygon = (|| -> Result<(), Failure> {
        let edge_checker = checker.cast::<BRepCheckEdge>();
        let e = edge_checker
            .get()
            .ok_or_else(|| super::errors::null_object("BRepCheck_Analyzer: not an edge checker"))?;
        let status = e.check_polygon_on_triangulation(&Edge::unchecked(shape.clone()))?;
        if status != BRepCheckStatus::NoError {
            e.set_status(status)?;
        }
        Ok(())
    })();
    if polygon.is_err() {
        mark_failed(checker, shape);
    }
    subs_in_context(map, shape, ShapeEnum::Vertex, checker)
}

/// Whether the edge status in the face forbids the wire checks.
fn blocks_wire_status(status: BRepCheckStatus) -> bool {
    matches!(
        status,
        BRepCheckStatus::NoCurveOnSurface
            | BRepCheckStatus::InvalidCurveOnSurface
            | BRepCheckStatus::InvalidRange
            | BRepCheckStatus::InvalidCurveOnClosedSurface
    )
}

fn context_status_any(
    map: &CheckerMap,
    sub: &Shape,
    shape: &Shape,
    predicate: impl Fn(BRepCheckStatus) -> bool,
) -> Result<bool, Failure> {
    let checker = checker_of(map, sub)?;
    let Some(c) = checker.get() else {
        return Ok(false);
    };
    Ok(c.result_base().context_status_any(shape, predicate))
}

/// A face: its vertices, edges and wires in its context, then the orientation of its
/// wires when no edge or wire check failed there, else `UnorientableShape`.
fn check_face(
    map: &CheckerMap,
    shape: &Shape,
    checker: &Handle<dyn BRepCheckResult>,
    bounds: Option<&CylindricalCurveBounds>,
) -> Result<(), Failure> {
    subs_in_context(map, shape, ShapeEnum::Vertex, checker)?;
    let mut face_pcurves = FacePCurves::for_shape(shape)?;
    let mut perform_wire = true;
    let mut seen = MapOfShape::default();
    for sub in sub_shapes(shape, ShapeEnum::Edge)? {
        if !seen.add(sub.clone()) {
            continue;
        }
        let bound = bounds.and_then(|bounds| bounds.find(&sub, shape));
        let checked = sub_in_context(map, &sub, shape, checker, bound, face_pcurves.as_mut())?;
        if checked && perform_wire && context_status_any(map, &sub, shape, blocks_wire_status)? {
            perform_wire = false;
        }
    }
    let mut orient_wires = perform_wire;
    let wires = sub_shapes(shape, ShapeEnum::Wire)?;
    for wire in &wires {
        let checked = sub_in_context(map, wire, shape, checker, None, face_pcurves.as_mut())?;
        if checked
            && orient_wires
            && context_status_any(map, wire, shape, |s| s != BRepCheckStatus::NoError)?
        {
            orient_wires = false;
        }
    }
    if face_orientation(checker, perform_wire && orient_wires, face_pcurves.as_mut()).is_err() {
        mark_failed(checker, shape);
        for wire in &wires {
            let wire_checker = checker_of(map, wire)?;
            if let Some(c) = wire_checker.get() {
                c.set_fail_status(wire);
                c.set_fail_status(shape);
                mark_failed(checker, wire);
            }
        }
    }
    Ok(())
}

/// The face's `OrientationOfWires(true)`, or `SetUnorientable()`.
fn face_orientation(
    checker: &Handle<dyn BRepCheckResult>,
    orient: bool,
    pcurves: Option<&mut FacePCurves>,
) -> Result<(), Failure> {
    let face_checker = checker.cast::<BRepCheckFace>();
    let f = face_checker
        .get()
        .ok_or_else(|| super::errors::null_object("BRepCheck_Analyzer: not a face checker"))?;
    if orient {
        f.orientation_of_wires_with_pcurves(true, pcurves)?;
        return Ok(());
    }
    f.set_unorientable()
}

/// The checks of one shape by its type (vertices, wires, shells and compounds have none).
fn check_shape(
    map: &CheckerMap,
    shape: &Shape,
    bounds: Option<&CylindricalCurveBounds>,
) -> Result<(), Failure> {
    let checker = checker_of(map, shape)?;
    match shape.shape_type()? {
        ShapeEnum::Edge => check_edge(map, shape, &checker),
        ShapeEnum::Face => check_face(map, shape, &checker, bounds),
        ShapeEnum::Solid => {
            for sub in sub_shapes(shape, ShapeEnum::Shell)? {
                sub_in_context(map, &sub, shape, &checker, None, None)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `OSD_Parallel::For` over the tasks: in order without the parallel flag, else on the
/// default pool; the first failure outside the catch blocks is returned.
pub(super) fn check_in_contexts(
    arrays: &[Vec<Shape>],
    map: &CheckerMap,
    parallel: bool,
    bounds: Option<&CylindricalCurveBounds>,
) -> Result<(), Failure> {
    let failure: Mutex<Option<Failure>> = Mutex::new(None);
    let task = |index: i32| {
        for shape in &arrays[index as usize] {
            if let Err(error) = check_shape(map, shape, bounds) {
                failure
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_or_insert(error);
                return;
            }
        }
    };
    if parallel {
        Parallel::for_range(0, arrays.len() as i32, task, false)?;
    } else {
        for index in 0..arrays.len() as i32 {
            task(index);
            if failure.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                break;
            }
        }
    }
    match failure.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
