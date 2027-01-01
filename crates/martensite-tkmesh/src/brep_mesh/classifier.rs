// Registered wires define the parametric region accepted for a face.

//! Classify parametric face points against the registered wire boundaries.
use martensite_tkernel::impl_transient;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, SharedState, StandardTransient};
use martensite_tkg3d::top_abs::State;
use martensite_tkmath::cslib::{Class2d, Class2dResult};
use martensite_tkmath::gp::{Point2, Vector2};
use std::f64::consts::PI;
use std::sync::RwLockReadGuard;

struct PendingWire {
    points: Vec<Point2>,
    tol_uv: (f64, f64),
    range_u: (f64, f64),
    range_v: (f64, f64),
}

/// The registered wires: one CSLib classifier each and whether its accumulated turning
/// angle is not negative (an outer, counter-clockwise wire).
#[derive(Default)]
struct ClassifierWires {
    tab_class: Vec<Class2d>,
    tab_orient: Vec<bool>,
    pending: Vec<PendingWire>,
}

pub(crate) struct BatchWireClassifier<'a> {
    wires: RwLockReadGuard<'a, ClassifierWires>,
}

impl BatchWireClassifier<'_> {
    #[inline]
    pub(crate) fn perform(&self, point: Point2) -> State {
        classify_wires(&self.wires, point)
    }
}

/// `BRepMeshClassifier`: a point is IN when no registered wire rejects it; a point ON
/// a wire counts as OUT.
///
/// ```
/// use martensite_tkg3d::top_abs::State;
/// use martensite_tkmath::gp::Point2;
/// use martensite_tkmesh::brep_mesh::BRepMeshClassifier;
/// let square = [Point2::new(0.0, 0.0), Point2::new(1.0, 0.0), Point2::new(1.0, 1.0), Point2::new(0.0, 1.0)];
/// let classifier = BRepMeshClassifier::new();
/// classifier.register_wire(&square, (1e-7, 1e-7), (0.0, 1.0), (0.0, 1.0))?;
/// assert_eq!(classifier.perform(Point2::new(0.5, 0.5)), State::In);
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
#[derive(Default)]
pub struct BRepMeshClassifier {
    wires: SharedState<ClassifierWires>,
}
impl_transient!(BRepMeshClassifier, "BRepMesh_Classifier", StandardTransient);

impl BRepMeshClassifier {
    /// Create a classifier without registered wires; `BRepMeshClassifier::new()`.
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clear(&self) {
        let mut wires = self.wires.write();
        wires.tab_class.clear();
        wires.tab_orient.clear();
        wires.pending.clear();
    }

    fn flush_pending_slow(&self) {
        let mut wires = self.wires.write();
        for item in std::mem::take(&mut wires.pending) {
            append_pending_wire(&mut wires, item);
        }
    }

    pub(crate) fn with_batch<R>(&self, f: impl FnOnce(&BatchWireClassifier<'_>) -> R) -> R {
        if !self.wires.read().pending.is_empty() {
            self.flush_pending_slow();
        }
        let guard = BatchWireClassifier {
            wires: self.wires.read(),
        };
        f(&guard)
    }

    /// `Perform(thePoint)`: OUT as soon as one wire classifies the point outside (or on
    /// it), IN otherwise; `classifier.perform(point)`.
    pub fn perform(&self, point: Point2) -> State {
        {
            let wires = self.wires.read();
            if wires.pending.is_empty() {
                return classify_wires(&wires, point);
            }
        }
        self.flush_pending_slow();
        classify_wires(&self.wires.read(), point)
    }

    /// `RegisterWire(theWire, theTolUV, theRangeU, theRangeV)`: a wire of fewer than two
    /// points is ignored; otherwise its classifier and orientation are appended;
    /// `classifier.register_wire(&points, (tol_u, tol_v), range_u, range_v)?`.
    pub fn register_wire(
        &self,
        wire: &[Point2],
        tol_uv: (f64, f64),
        range_u: (f64, f64),
        range_v: (f64, f64),
    ) -> Result<(), Failure> {
        if wire.len() < 2 {
            return Ok(());
        }
        self.register_wire_owned(wire.to_vec(), tol_uv, range_u, range_v)
    }

    pub(crate) fn register_wire_owned(
        &self,
        points: Vec<Point2>,
        tol_uv: (f64, f64),
        range_u: (f64, f64),
        range_v: (f64, f64),
    ) -> Result<(), Failure> {
        if points.len() < 2 {
            return Ok(());
        }
        self.wires.write().pending.push(PendingWire {
            points,
            tol_uv,
            range_u,
            range_v,
        });
        Ok(())
    }
}

#[inline]
fn classify_wires(wires: &ClassifierWires, point: Point2) -> State {
    for (class, orient) in wires.tab_class.iter().zip(&wires.tab_orient) {
        let current = class.si_dans(point);
        let is_out = match current {
            Class2dResult::Uncertain => true,
            _ if *orient => current == Class2dResult::Outside,
            _ => current == Class2dResult::Inside,
        };
        if is_out {
            return State::Out;
        }
    }
    State::In
}

fn append_pending_wire(wires: &mut ClassifierWires, item: PendingWire) {
    let Ok((angle, points)) = accumulate_angle(&item.points) else {
        return;
    };
    let class = Class2d::from_array(
        &points,
        item.tol_uv.0,
        item.tol_uv.1,
        item.range_u.0,
        item.range_v.0,
        item.range_u.1,
        item.range_v.1,
    );
    wires.tab_class.push(class);
    wires
        .tab_orient
        .push(angle.partial_cmp(&0.0) != Some(std::cmp::Ordering::Less));
}

/// The native turning-angle loop of RegisterWire: the signed angles between successive
/// non-degenerate, non-collinear segments (wrapping to the first two points), zeroed
/// below Precision::Angular(); also returns the points copied into a 1-based array.
fn accumulate_angle(wire: &[Point2]) -> Result<(f64, Array1<'static, Point2>), Failure> {
    let count = wire.len();
    let mut points: Array1<'static, Point2> =
        Array1::with_bounds(1, count as i32).map_err(|error| {
            Failure::with_message(
                "Standard_RangeError",
                &format!("BRepMesh_Classifier::RegisterWire: {error}; expected {count} points"),
            )
        })?;
    points[1] = wire[0];
    points[2] = wire[1];
    let angle = sum_wire_turns(wire, &mut points)?;
    let clamped = if angle.abs() < precision::angular() {
        0.0
    } else {
        angle
    };
    Ok((clamped, points))
}

fn sum_wire_turns(wire: &[Point2], points: &mut Array1<'static, Point2>) -> Result<f64, Failure> {
    let count = wire.len();
    let (mut p1, mut p2) = (wire[0], wire[1]);
    let mut angle = 0.0;
    for i in 1..=count {
        let ii = i + 2;
        let p3 = if ii > count {
            points[(ii - count) as i32]
        } else {
            points[ii as i32] = wire[ii - 1];
            wire[ii - 1]
        };
        if let Some(turn) = turning_angle(p1, p2, p3)? {
            angle += turn;
            p1 = p2;
        }
        p2 = p3;
    }
    Ok(angle)
}

/// The signed angle from `p1 -> p2` to `p2 -> p3` when both segments are longer than
/// Precision::PConfusion() and neither collinear nor opposite within
/// Precision::Angular().
fn turning_angle(p1: Point2, p2: Point2, p3: Point2) -> Result<Option<f64>, Failure> {
    let (a, b) = (Vector2::between(p1, p2), Vector2::between(p2, p3));
    let sq_confusion = precision::p_confusion() * precision::p_confusion();
    if !(a.square_magnitude() > sq_confusion && b.square_magnitude() > sq_confusion) {
        return Ok(None);
    }
    let current = a.angle(b)?;
    let current_abs = current.abs();
    let tolerance = precision::angular();
    Ok((current_abs > tolerance && (PI - current_abs) > tolerance).then_some(current))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(clockwise: bool) -> Vec<Point2> {
        let mut points = vec![
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(1.0, 1.0),
            Point2::new(0.0, 1.0),
        ];
        if clockwise {
            points.reverse();
        }
        points
    }

    #[test]
    fn outer_wire_keeps_inner_points() {
        let classifier = BRepMeshClassifier::new();
        classifier
            .register_wire(&square(false), (1e-7, 1e-7), (0.0, 1.0), (0.0, 1.0))
            .unwrap();
        assert_eq!(classifier.perform(Point2::new(0.5, 0.5)), State::In);
        assert_eq!(classifier.perform(Point2::new(2.0, 0.5)), State::Out);
        assert_eq!(classifier.perform(Point2::new(1.0, 0.5)), State::Out);
    }

    #[test]
    fn clockwise_wire_is_a_hole() {
        let classifier = BRepMeshClassifier::new();
        classifier
            .register_wire(&square(true), (1e-7, 1e-7), (0.0, 1.0), (0.0, 1.0))
            .unwrap();
        assert_eq!(classifier.perform(Point2::new(0.5, 0.5)), State::Out);
    }

    #[test]
    fn short_wire_is_ignored_and_turn_sum_is_signed() {
        let classifier = BRepMeshClassifier::new();
        classifier
            .register_wire(
                &[Point2::new(0.0, 0.0)],
                (1e-7, 1e-7),
                (0.0, 1.0),
                (0.0, 1.0),
            )
            .unwrap();
        assert_eq!(classifier.perform(Point2::new(5.0, 5.0)), State::In);
        assert!(accumulate_angle(&square(false)).unwrap().0 > 0.0);
        assert!(accumulate_angle(&square(true)).unwrap().0 < 0.0);
    }
}
