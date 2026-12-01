use super::*;
use crate::{
    brep_mesh::{GeomTool, IntersectionFlag},
    imesh_data::MEMORY_BLOCK_SIZE_HUGE,
};
use martensite_tkernel::ncollection::BaseAllocator;
use martensite_tkernel::ncollection::{DynamicArray, IncrementalAllocatorObject, TreeSelector};
use martensite_tkmath::{
    bnd::BoundingBox2,
    gp::{Point2, Vector2, Xy, resolution},
};
pub(super) struct SegmentSelector {
    segments: Handle<FaceSegments>,
    current_endpoints: (Point2, Point2),
    self_index: i32,
    bounds: BoundingBox2,
    max_loop_size: f64,
    pub indices: DynamicArray<i32>,
    pub failure: Option<Failure>,
}
impl SegmentSelector {
    pub fn new(tolerance: f64) -> Self {
        let allocator = martensite_tkernel::standard::Handle::new(IncrementalAllocatorObject::new(
            MEMORY_BLOCK_SIZE_HUGE,
        ));
        Self {
            segments: Handle::default(),
            current_endpoints: (Point2::default(), Point2::default()),
            self_index: -1,
            bounds: BoundingBox2::default(),
            max_loop_size: std::f64::consts::PI * tolerance * tolerance,
            indices: DynamicArray::with_allocator(
                256,
                Some(BaseAllocator::from_handle(&allocator)),
            ),
            failure: None,
        }
    }
    pub fn set_segments(&mut self, segments: &Handle<FaceSegments>) {
        self.segments = segments.clone();
    }
    pub fn reset(&mut self, segment: &FaceSegment, self_index: i32) -> Result<(), Failure> {
        self.indices.clear(false);
        self.self_index = self_index;
        let (first, last) = segment.endpoints()?;
        self.current_endpoints = (first, last);
        self.bounds = FaceSegment::bounds_from_endpoints(first, last);
        Ok(())
    }
    fn accepts(&mut self, index: i32) -> Result<bool, Failure> {
        let (start, end) = {
            let segments = self.segments.read();
            segments.value(index).map_err(array_failure)?.endpoints()?
        };
        let (first, last) = self.current_endpoints;
        let Some(intersection) = segment_crossing([first, last, start, end]) else {
            return Ok(false);
        };
        let angle = Vector2::between(first, last).angle(Vector2::between(start, end))?;
        if angle.abs() < 5.0 * std::f64::consts::PI / 180.0 {
            return Ok(false);
        }
        if self.self_index != -1 && self.loop_area(index, intersection)?.abs() < self.max_loop_size
        {
            return Ok(false);
        }
        self.indices.append(index);
        Ok(true)
    }
    fn loop_area(&self, index: i32, intersection: Point2) -> Result<f64, Failure> {
        let mut previous = Xy::default();
        let mut sum = 0.0;
        let segments = self.segments.read();
        for current_index in self.self_index..index {
            let last = segments
                .value(current_index)
                .map_err(array_failure)?
                .second_point()?;
            let current = last.xy() - intersection.xy();
            if current.square_modulus() < resolution() {
                continue;
            }
            if previous.square_modulus() > resolution() {
                sum += previous.crossed(current);
            }
            previous = current;
        }
        Ok(sum / 2.0)
    }
}
impl TreeSelector<i32, BoundingBox2> for SegmentSelector {
    fn reject(&self, bounds: &BoundingBox2) -> bool {
        self.bounds.is_out_box(bounds)
    }
    fn accept(&mut self, index: &i32) -> bool {
        match self.accepts(*index) {
            Ok(accepted) => accepted,
            Err(error) => {
                self.failure = Some(error);
                false
            }
        }
    }
    fn stop(&self) -> bool {
        self.failure.is_some()
    }
}

fn segment_crossing(points: [Point2; 4]) -> Option<Point2> {
    let mut intersection = Point2::default();
    let flag = GeomTool::int_seg_seg(
        points[0].xy(),
        points[1].xy(),
        points[2].xy(),
        points[3].xy(),
        false,
        false,
        &mut intersection,
    );
    (flag == IntersectionFlag::Cross).then_some(intersection)
}
