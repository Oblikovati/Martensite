//! `BRepCheck_Face::ClassifyWires` (one wire must hold all the others) and
//! `OrientationOfWires` (the outer wire forward, the holes reversed).
#[path = "face_classify_fast.rs"]
mod fast;
#[path = "face_classify_linear.rs"]
mod linear;

use super::errors::no_such_object;
use super::explore::sub_shapes;
use super::face::BRepCheckFace;
use super::status::BRepCheckStatus;
use super::wire_closed::record;
use crate::brep_top_adaptor::{BRepTopAdaptorFClass2d, FacePCurves};
use fast::{isolated_planar_circle_hole, wire_sample_point};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{Edge, Face, Shape, ShapeIterator, Wire, face};
use martensite_tkernel::ncollection::List;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum, State};
use martensite_tkgeombase::bnd_lib::Add2dCurve;
use martensite_tkmath::bnd::BoundingBox2;
use martensite_tkmath::gp::{Point2, Vector2};

/// `ComputeWireUVBounds`: the 2d box of a closed wire whose pcurves are finite and
/// within their curve bounds (`IsInside()` uses the original edge ranges, so a clamped
/// box cannot safely reject the wire); `None` otherwise or for an open box.
fn compute_wire_uv_bounds(
    face: &Face,
    wire: &Shape,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<Option<BoundingBox2>, Failure> {
    if !BRepTool::is_closed(wire)? {
        return Ok(None);
    }
    let mut bounds = BoundingBox2::default();
    let adaptor = Geom2dAdaptorCurve::default();
    for shape in sub_shapes(wire, ShapeEnum::Edge)? {
        let found = FacePCurves::resolve(pcurves.as_deref_mut(), &Edge::unchecked(shape), face)?;
        if found.pcurve.is_null() {
            return Ok(None);
        }
        adaptor.load(&found.pcurve)?;
        let (first, last) = (found.first, found.last);
        if precision::is_infinite(first)
            || precision::is_infinite(last)
            || first < adaptor.first_parameter()?
            || last > adaptor.last_parameter()?
        {
            return Ok(None);
        }
        Add2dCurve::add_adaptor_range(
            &adaptor,
            first,
            last,
            precision::p_confusion(),
            &mut bounds,
        )?;
    }
    if bounds.is_void()
        || bounds.is_open_xmin()
        || bounds.is_open_xmax()
        || bounds.is_open_ymin()
        || bounds.is_open_ymax()
    {
        return Ok(None);
    }
    Ok(Some(bounds))
}

/// Classifies `wire`'s precomputed sample point against `classifier`: OUT for a hole, IN
/// otherwise.
fn is_sample_inside(
    sample: Option<Point2>,
    hole: bool,
    classifier: &BRepTopAdaptorFClass2d,
) -> Result<bool, Failure> {
    let Some(point) = sample else {
        return Ok(false);
    };
    let state = classifier.perform(point, false)?;
    Ok(if hole {
        state == State::Out
    } else {
        state == State::In
    })
}

/// The parameter of the point `IsInside` classifies, `None` when the edge is skipped.
fn sample_parameter(edge: &Edge, (first, last): (f64, f64)) -> Result<Option<f64>, Failure> {
    let first_infinite = precision::is_negative_infinite(first);
    let last_infinite = precision::is_positive_infinite(last);
    if first_infinite && last_infinite {
        return Ok(Some(0.0));
    }
    if first_infinite {
        return Ok(Some(last - 1.0));
    }
    if last_infinite {
        return Ok(Some(first + 1.0));
    }
    let parameter: f64 = (first + last) * 0.5;
    if (parameter - first).abs() < precision::p_confusion() {
        return Ok(None);
    }
    let (curve, first3d, last3d) = BRepTool::curve(edge)?;
    let Some(c) = curve.get() else {
        return Ok(None);
    };
    let start = c.d0(first)?;
    let middle = c.d0((first3d + last3d) / 2.0)?;
    if start.distance(&middle) < precision::confusion() {
        return Ok(None);
    }
    Ok(Some(parameter))
}

/// `CheckThin(w, f)`: a wire of two edges between the same two vertices whose pcurves
/// run in opposite directions (or whose orientations differ) is a thin face, allowed to
/// define a hole as the exterior wire.
fn check_thin(
    wire: &Shape,
    face: &Face,
    mut pcurves: Option<&mut FacePCurves>,
) -> Result<bool, Failure> {
    let edges = sub_shapes(wire, ShapeEnum::Edge)?;
    if edges.len() != 2 {
        return Ok(false);
    }
    let (e1, e2) = (
        Edge::unchecked(edges[0].clone()),
        Edge::unchecked(edges[1].clone()),
    );
    let (v1, v2) = topexp::vertices(&e1, false);
    let (v3, v4) = topexp::vertices(&e2, false);
    if v1.is_null() || v2.is_null() || v3.is_null() || v4.is_null() {
        return Ok(false);
    }
    if v1.is_same(&v2) || v3.is_same(&v4) {
        return Ok(false);
    }
    let first_shared = v1.is_same(&v3) || v1.is_same(&v4);
    let last_shared = v2.is_same(&v3) || v2.is_same(&v4);
    if !first_shared || !last_shared {
        return Ok(false);
    }
    let pc1 = FacePCurves::resolve(pcurves.as_deref_mut(), &e1, face)?;
    let pc2 = FacePCurves::resolve(pcurves, &e2, face)?;
    let (Some(c1), Some(c2)) = (pc1.pcurve.get(), pc2.pcurve.get()) else {
        return Ok(false);
    };
    let (d1, d2) = (
        (pc1.last - pc1.first).abs() / 100.0,
        (pc2.last - pc2.first).abs() / 100.0,
    );
    let (m1, m2) = ((pc1.last + pc1.first) * 0.5, (pc2.last + pc2.first) * 0.5);
    let vc1 = Vector2::between(c1.value(m1 - d1)?, c1.value(m1 + d1)?);
    let vc2 = Vector2::between(c2.value(m2 - d2)?, c2.value(m2 + d2)?);
    Ok(vc1.dot(vc2) < 0.0 || e1.orientation() != e2.orientation())
}

struct WireClassifyCache {
    boxes: Vec<Option<BoundingBox2>>,
    samples: Vec<Option<Point2>>,
}

impl BRepCheckFace {
    /// `ClassifyWires(Update)`: after `IntersectWires`, each wire is classified with an
    /// FClass2d of a face bounded by it alone (a wire whose infinite point is not OUT
    /// bounds a hole and is recorded reversed); one wire must hold all the others, or
    /// none may hold any (`InvalidImbricationOfWires`); `checker.classify_wires(false)?`.
    pub fn classify_wires(&self, update: bool) -> Result<BRepCheckStatus, Failure> {
        self.classify_wires_with_pcurves(update, None)
    }

    pub(super) fn classify_wires_with_pcurves(
        &self,
        update: bool,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let list = self.own_list()?;
        let (done, result) = {
            let fields = self.fields.read();
            (fields.imbdone, fields.imbres)
        };
        if done {
            record(&list, update, result);
            return Ok(result);
        }
        self.fields.write().imbdone = true;
        let status = self.intersect_wires_with_pcurves(false, pcurves.as_deref_mut())?;
        self.fields.write().imbres = status;
        if status != BRepCheckStatus::NoError {
            record(&list, update, status);
            return Ok(status);
        }
        let status = self.compute_classify_wires(pcurves)?;
        self.fields.write().imbres = status;
        record(&list, update, status);
        Ok(status)
    }

    fn compute_classify_wires(
        &self,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let nb_wire = self.fields.read().map_imb.extent();
        if nb_wire < 1 {
            return Ok(BRepCheckStatus::NoError);
        }
        let forward = face(&self.face().oriented(Orientation::Forward))?;
        let wires = sub_shapes(&forward, ShapeEnum::Wire)?;
        if nb_wire == 1 && wires.len() == 1 {
            self.nest_single_wire(&forward, &wires[0], pcurves)?;
            return self.check_nesting(nb_wire);
        }
        let mut boxes = Vec::with_capacity(wires.len());
        let mut samples = Vec::with_capacity(wires.len());
        for wire in &wires {
            boxes.push(compute_wire_uv_bounds(
                &forward,
                wire,
                pcurves.as_deref_mut(),
            )?);
            samples.push(wire_sample_point(
                wire,
                &forward,
                pcurves.as_deref_mut(),
                sample_parameter,
            )?);
        }
        let cache = WireClassifyCache { boxes, samples };
        for index in 0..wires.len() {
            self.nest_in(&forward, index, &wires, &cache, pcurves.as_deref_mut())?;
        }
        self.check_nesting(nb_wire)
    }

    fn nest_single_wire(
        &self,
        forward: &Face,
        wire1: &Shape,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<(), Failure> {
        if let Some(is_hole) =
            linear::try_single_linear_wire_is_hole(forward, wire1, pcurves.as_deref_mut())?
        {
            if is_hole {
                self.record_hole_wire(wire1);
            }
            return Ok(());
        }
        let classifier = self.single_wire_classifier(forward, wire1, pcurves)?;
        if classifier.perform_infinite_point()? != State::Out {
            self.record_hole_wire(wire1);
        }
        Ok(())
    }

    fn single_wire_classifier(
        &self,
        forward: &Face,
        wire1: &Shape,
        pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepTopAdaptorFClass2d, Failure> {
        if has_single_direct_wire_child(forward, wire1) {
            return BRepTopAdaptorFClass2d::with_pcurves(
                forward,
                precision::p_confusion(),
                pcurves,
            );
        }
        let mut new_face = face(&self.face().empty_copied()?)?;
        new_face.set_orientation(Orientation::Forward);
        BRepBuilder::default().add(&mut new_face, wire1)?;
        BRepTopAdaptorFClass2d::with_pcurves(&new_face, precision::p_confusion(), pcurves)
    }

    fn record_hole_wire(&self, wire1: &Shape) {
        let mut fields = self.fields.write();
        fields.map_imb.unbind(wire1);
        fields.map_imb.bind(wire1.reversed(), List::default());
    }

    /// The wires inside `wires[index]`, recorded under it (reversed first when it is a hole).
    fn nest_in(
        &self,
        forward: &Face,
        index: usize,
        wires: &[Shape],
        cache: &WireClassifyCache,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<(), Failure> {
        let wire1 = &wires[index];
        if let Some(hole) = isolated_planar_circle_hole(
            forward,
            wires,
            index,
            cache.boxes[index].is_some(),
            &cache.samples,
            pcurves.as_deref_mut(),
        )? {
            if hole {
                self.record_hole_wire(wire1);
            }
            return Ok(());
        }
        let mut new_face = face(&self.face().empty_copied()?)?;
        new_face.set_orientation(Orientation::Forward);
        BRepBuilder::default().add(&mut new_face, wire1)?;
        let classifier =
            BRepTopAdaptorFClass2d::with_pcurves(&new_face, precision::p_confusion(), pcurves)?;
        let hole: bool = classifier.perform_infinite_point()? != State::Out;
        if hole {
            self.record_hole_wire(wire1);
        }
        let box1 = cache.boxes[index].as_ref();
        for (j, wire2) in wires.iter().enumerate() {
            if j == index || wire2.is_same(wire1) || cache.samples[j].is_none() {
                continue;
            }
            if let (Some(b1), Some(b2)) = (box1, cache.boxes[j].as_ref())
                && b1.is_out_box(b2)
            {
                continue;
            }
            if is_sample_inside(cache.samples[j], hole, &classifier)? {
                self.fields
                    .write()
                    .map_imb
                    .change_find(wire1)?
                    .append(wire2.clone());
            }
        }
        Ok(())
    }

    /// One wire holds the others (all of them), or none holds any.
    fn check_nesting(&self, nb_wire: usize) -> Result<BRepCheckStatus, Failure> {
        let fields = self.fields.read();
        let mut outer: Option<&List<Shape>> = None;
        for (_, inside) in fields.map_imb.items() {
            if inside.is_empty() {
                continue;
            }
            if outer.is_some() {
                return Ok(BRepCheckStatus::InvalidImbricationOfWires);
            }
            outer = Some(inside);
        }
        if outer.is_some_and(|inside| inside.extent() != nb_wire as i32 - 1) {
            return Ok(BRepCheckStatus::InvalidImbricationOfWires);
        }
        Ok(BRepCheckStatus::NoError)
    }

    /// `OrientationOfWires(Update)`: after `ClassifyWires`, the outer wire must keep its
    /// orientation (unless it is a thin face) and the holes must be reversed; a finite
    /// face needs an outer wire; `checker.orientation_of_wires(false)?`.
    pub fn orientation_of_wires(&self, update: bool) -> Result<BRepCheckStatus, Failure> {
        self.orientation_of_wires_with_pcurves(update, None)
    }

    pub(super) fn orientation_of_wires_with_pcurves(
        &self,
        update: bool,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<BRepCheckStatus, Failure> {
        let list = self.own_list()?;
        let infinite: bool = self.face().infinite()?;
        let (done, result) = {
            let fields = self.fields.read();
            (fields.oridone, fields.orires)
        };
        if done {
            record(&list, update, result);
            return Ok(result);
        }
        self.fields.write().oridone = true;
        let status = self.classify_wires_with_pcurves(false, pcurves.as_deref_mut())?;
        self.fields.write().orires = status;
        if status != BRepCheckStatus::NoError {
            record(&list, update, status);
            return Ok(status);
        }
        match self.compute_orientation_of_wires(infinite, pcurves)? {
            Some(status) => {
                self.fields.write().orires = status;
                record(&list, update, status);
                Ok(status)
            }
            None => Ok(BRepCheckStatus::NoError),
        }
    }

    /// The outer wire: the only wire of a finite face, else the wire holding others.
    fn outer_wire(&self, infinite: bool) -> Option<Wire> {
        let fields = self.fields.read();
        let nb_wire = fields.map_imb.extent();
        let mut outer = None;
        for (key, inside) in fields.map_imb.items() {
            if nb_wire == 1 {
                if !infinite {
                    outer = Some(Wire::unchecked(key.clone()));
                }
                break;
            }
            if !inside.is_empty() {
                outer = Some(Wire::unchecked(key.clone()));
            }
        }
        outer
    }

    /// The orientation checks; `None` for a thin exterior wire (left as is).
    fn compute_orientation_of_wires(
        &self,
        infinite: bool,
        mut pcurves: Option<&mut FacePCurves>,
    ) -> Result<Option<BRepCheckStatus>, Failure> {
        let nb_wire = self.fields.read().map_imb.extent();
        let outer = self.outer_wire(infinite);
        if outer.is_none() && !infinite {
            let status = if nb_wire > 0 {
                BRepCheckStatus::InvalidImbricationOfWires
            } else {
                BRepCheckStatus::NoError
            };
            return Ok(Some(status));
        }
        let forward = self.face().oriented(Orientation::Forward);
        for wire in sub_shapes(&forward, ShapeEnum::Wire)? {
            if let Some(ext) = outer.as_ref().filter(|ext| wire.is_same(ext)) {
                if wire.orientation() == ext.orientation() {
                    continue;
                }
                if check_thin(&wire, &face(&forward)?, pcurves.as_deref_mut())? {
                    return Ok(None);
                }
                return Ok(Some(BRepCheckStatus::BadOrientationOfSubshape));
            }
            let stored = self.stored_orientation(&wire)?;
            if stored == wire.orientation() {
                return Ok(Some(BRepCheckStatus::BadOrientationOfSubshape));
            }
        }
        Ok(Some(BRepCheckStatus::NoError))
    }

    /// The orientation of the key of `myMapImb` same as `wire` in O(1).
    fn stored_orientation(&self, wire: &Shape) -> Result<Orientation, Failure> {
        let fields = self.fields.read();
        fields
            .map_imb
            .contained(wire)
            .map(|(key, _)| key.orientation())
            .ok_or_else(|| {
                no_such_object("BRepCheck_Face::OrientationOfWires: wire not in the map")
            })
    }
}

fn has_single_direct_wire_child(forward: &Face, wire1: &Shape) -> bool {
    let mut iter = ShapeIterator::new(forward, true, true);
    let Ok(first) = iter.value() else {
        return false;
    };
    let matches = first.is_same(wire1);
    iter.next();
    matches && !iter.more()
}
