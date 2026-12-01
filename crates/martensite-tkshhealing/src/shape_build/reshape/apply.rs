//! The recursive `Apply` of a ShapeBuild re-shaper.
use super::ShapeBuildReShape;
use crate::shape_build::ShapeBuildEdge;
use crate::shape_extend::{ShapeExtend, ShapeExtendStatus};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::brep_tools::{ReShape, ReplacementKind};
use martensite_tkbrep::topods::{Edge, Shape, ShapeIterator};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};

fn bits(status: ShapeExtendStatus) -> i32 {
    ShapeExtend::encode_status(status)
}

/// `applyImpl(theShape, theUntil, theInFlight)`: `in_flight` holds the TShapes being
/// processed up the call stack, which breaks a replacement by a compound that contains
/// the shape (cyclic containment, distinct from cycles in the replacement map).
pub(super) fn apply_impl(
    reshape: &ShapeBuildReShape,
    shape: &Shape,
    until: ShapeEnum,
    in_flight: &mut Vec<usize>,
    status: &mut i32,
) -> Result<Shape, Failure> {
    *status = bits(ShapeExtendStatus::Ok);
    if shape.is_null() {
        return Ok(shape.clone());
    }
    // Apply direct replacement
    let replaced = reshape.value(shape)?;
    if replaced.is_null() {
        *status = bits(ShapeExtendStatus::Done2);
        return Ok(replaced);
    }
    let address = shape.tshape_address();
    if in_flight.contains(&address) {
        return Ok(replaced);
    }
    if is_replaced(reshape, &replaced, shape) {
        in_flight.push(address);
        let result = apply_impl(reshape, &replaced, until, in_flight, status);
        in_flight.pop();
        let result = result?;
        *status |= bits(ShapeExtendStatus::Done1);
        return Ok(result);
    }
    let kind = shape.shape_type()?;
    if kind >= until {
        return Ok(replaced); // stop criterion
    }
    if kind == ShapeEnum::Vertex || kind == ShapeEnum::Shape {
        return Ok(shape.clone());
    }
    rebuild(reshape, shape, kind, until, in_flight, status)
}

/// Whether the direct replacement is another shape: another TShape with the location
/// mode (IsPartner), another shape (IsSame) without it.
fn is_replaced(reshape: &ShapeBuildReShape, replaced: &Shape, shape: &Shape) -> bool {
    if reshape.mode_consider_location() {
        return !replaced.is_partner(shape);
    }
    !replaced.is_same(shape)
}

/// The rebuilt shape and the local status of the sub-shape loop.
struct Rebuilt {
    result: Option<Shape>,
    unchanged_count: usize,
    modified: bool,
    status: i32,
}

impl Rebuilt {
    fn ensure_result(&mut self, shape: &Shape) -> Result<(), Failure> {
        if self.result.is_none() {
            let mut copy = shape.empty_copied()?;
            copy.set_orientation(Orientation::Forward);
            if self.unchanged_count > 0 {
                let builder = BRepBuilder::default();
                for prev in ShapeIterator::new(shape, false, true).take(self.unchanged_count) {
                    builder.add(&mut copy, &prev)?;
                }
            }
            self.result = Some(copy);
        }
        Ok(())
    }
}

/// The second half of `applyImpl`: an empty copy of the shape (FORWARD, to protect
/// INTERNAL and EXTERNAL shapes) filled with the applied sub-shapes; the shape itself
/// when nothing changed, else the copy, recorded as the replacement of the shape.
fn rebuild(
    reshape: &ShapeBuildReShape,
    shape: &Shape,
    kind: ShapeEnum,
    until: ShapeEnum,
    in_flight: &mut Vec<usize>,
    status_out: &mut i32,
) -> Result<Shape, Failure> {
    let orientation = shape.orientation();
    let address = shape.tshape_address();
    in_flight.push(address);
    let rebuilt = rebuild_children(reshape, shape, kind, until, in_flight, status_out);
    in_flight.pop();
    let mut rebuilt = rebuilt?;
    if !rebuilt.modified {
        return Ok(shape.clone());
    }
    rebuilt.ensure_result(shape)?;
    let mut result = rebuilt.result.take().expect("initialized");
    let status = rebuilt.status;
    // Restore range on edge broken by EmptyCopied()
    if kind == ShapeEnum::Edge {
        ShapeBuildEdge.copy_ranges(
            &Edge::unchecked(result.clone()),
            &Edge::unchecked(shape.clone()),
            0.0,
            1.0,
        )?;
    } else if kind == ShapeEnum::Wire || kind == ShapeEnum::Shell {
        result.set_closed(BRepTool::is_closed(&result)?)?;
    }
    result.set_orientation(orientation);
    *status_out = status;
    let replacement = if result.is_null() {
        ReplacementKind::Remove
    } else {
        ReplacementKind::Modify
    };
    reshape.replace_with_kind(shape, &result, replacement)?;
    Ok(result)
}

/// The loop over the sub-shapes (iterated without their cumulated orientation).
fn rebuild_children(
    reshape: &ShapeBuildReShape,
    shape: &Shape,
    kind: ShapeEnum,
    until: ShapeEnum,
    in_flight: &mut Vec<usize>,
    child_status: &mut i32,
) -> Result<Rebuilt, Failure> {
    let mut rebuilt = Rebuilt {
        result: None,
        unchanged_count: 0,
        modified: false,
        status: *child_status,
    };
    let mut it = ShapeIterator::new(shape, false, true);
    while it.more() {
        let sub = it.value()?.clone();
        it.next();
        let applied = apply_impl(reshape, &sub, until, in_flight, child_status)?;
        add_applied(*child_status, shape, &mut rebuilt, kind, &sub, &applied)?;
    }
    Ok(rebuilt)
}

/// One sub-shape of the loop: the flags, then the applied shape added as is (in a
/// compound, or when of the same type), or its items of the sub-shape's type.
fn add_applied(
    child_status: i32,
    parent: &Shape,
    rebuilt: &mut Rebuilt,
    kind: ShapeEnum,
    sub: &Shape,
    applied: &Shape,
) -> Result<(), Failure> {
    if applied.is_not_equal(sub) {
        if ShapeExtend::decode_status(child_status, ShapeExtendStatus::Done4) {
            rebuilt.status |= bits(ShapeExtendStatus::Done4);
        }
        rebuilt.modified = true;
    }
    if applied.is_null() {
        rebuilt.status |= bits(ShapeExtendStatus::Done4);
        return Ok(());
    }
    rebuilt.status |= bits(ShapeExtendStatus::Done3);
    if !rebuilt.modified {
        rebuilt.unchanged_count += 1;
        return Ok(());
    }
    rebuilt.ensure_result(parent)?;
    let builder = BRepBuilder::default();
    let sub_kind = sub.shape_type()?;
    if kind == ShapeEnum::Compound || applied.shape_type()? == sub_kind {
        // Fix for SAMTECH bug OCC322 about absence internal vertices after sewing
        return builder.add(rebuilt.result.as_mut().expect("initialized"), applied);
    }
    let mut nb_items = 0;
    let mut items = ShapeIterator::new(applied, true, true);
    while items.more() {
        let item = items.value()?.clone();
        items.next();
        nb_items += 1;
        if item.shape_type()? == sub_kind {
            builder.add(rebuilt.result.as_mut().expect("initialized"), &item)?;
        } else {
            rebuilt.status |= bits(ShapeExtendStatus::Fail1);
        }
    }
    if nb_items == 0 {
        rebuilt.status |= bits(ShapeExtendStatus::Fail1);
    }
    Ok(())
}
