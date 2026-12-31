//! Eleven-interval golden-section search using cached curve evaluation and local projection.
use super::Context;
use super::distance_local::FaceProjector;
use martensite_tkbrep::topods::Face;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::{
    adaptor3d::Adaptor3dCurve, geom::GeomCurve, geom_adaptor::GeomAdaptorCurve,
};

const GOLDEN: f64 = 0.61803398874989484820458683436564;

pub(super) fn face_distance(
    curve: &Handle<dyn GeomCurve>,
    (first, last): (f64, f64),
    face: &Face,
    context: &Context,
    hints: &[[f64; 2]],
) -> Result<f64, Failure> {
    let curve_adaptor = GeomAdaptorCurve::with_range(curve, first, last)?;
    let mut projector = FaceProjector::new(face, context, (first, last), hints)?;
    max_interval_deviation(&curve_adaptor, (first, last), &mut projector)
}

fn max_interval_deviation(
    curve_adaptor: &GeomAdaptorCurve,
    (first, last): (f64, f64),
    projector: &mut FaceProjector<'_>,
) -> Result<f64, Failure> {
    let step = (last - first) / 11.;
    let epsilon = 1e-4 * step;
    let (mut maximum, mut end) = (0., first);
    loop {
        let start = end;
        end += step;
        if end > last {
            return Ok(maximum);
        }
        let d = interval_distance(curve_adaptor, start, end, projector, epsilon)?;
        maximum = maximum.max(d);
    }
}

struct GoldenInterval {
    lower: f64,
    upper: f64,
    points: [f64; 2],
    distances: [f64; 2],
}

impl GoldenInterval {
    fn new(
        curve: &GeomAdaptorCurve,
        first: f64,
        last: f64,
        projector: &mut FaceProjector<'_>,
    ) -> Result<Self, Failure> {
        let points = [
            last - GOLDEN * (last - first),
            first + GOLDEN * (last - first),
        ];
        let distances = [
            point_distance(curve, points[0], projector)?,
            point_distance(curve, points[1], projector)?,
        ];
        Ok(Self {
            lower: first,
            upper: last,
            points,
            distances,
        })
    }

    fn advance(
        &mut self,
        curve: &GeomAdaptorCurve,
        projector: &mut FaceProjector<'_>,
    ) -> Result<(), Failure> {
        if self.distances[0] > self.distances[1] {
            self.upper = self.points[1];
            self.points[1] = self.points[0];
            self.distances[1] = self.distances[0];
            self.points[0] = self.upper - GOLDEN * (self.upper - self.lower);
            self.distances[0] = point_distance(curve, self.points[0], projector)?;
        } else {
            self.lower = self.points[0];
            self.points[0] = self.points[1];
            self.distances[0] = self.distances[1];
            self.points[1] = self.lower + GOLDEN * (self.upper - self.lower);
            self.distances[1] = point_distance(curve, self.points[1], projector)?;
        }
        Ok(())
    }
}

fn interval_distance(
    curve: &GeomAdaptorCurve,
    first: f64,
    last: f64,
    projector: &mut FaceProjector<'_>,
    epsilon: f64,
) -> Result<f64, Failure> {
    let mut interval = GoldenInterval::new(curve, first, last, projector)?;
    while (interval.points[0] - interval.points[1]).abs() > epsilon {
        interval.advance(curve, projector)?;
    }
    let parameter = 0.5 * (interval.lower + interval.upper);
    let mut maximum = point_distance(curve, parameter, projector)?;
    for distance in interval.distances {
        if distance > maximum {
            maximum = distance;
        }
    }
    Ok(maximum)
}

fn point_distance(
    curve: &GeomAdaptorCurve,
    parameter: f64,
    projector: &mut FaceProjector<'_>,
) -> Result<f64, Failure> {
    projector.point_distance(parameter, curve.value(parameter)?)
}
