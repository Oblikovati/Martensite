//! `TopoDS_Iterator`: the direct sub-shapes of a shape.
use super::tshape::TShape;
use super::{Shape, ShapeView};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::{self, Orientation};
use martensite_tkmath::toploc::Location;

/// Iterates on the direct sub-shapes of a shape, composing each with the orientation
/// and the location of the shape when asked.
///
/// ```
/// use martensite_tkbrep::topods::{Builder, Compound, ShapeIterator, Wire};
/// let (mut compound, mut wire) = (Compound::default(), Wire::default());
/// Builder.make_compound(&mut compound);
/// Builder.make_wire(&mut wire);
/// Builder.add(&mut compound, &wire).unwrap();
/// let mut iterator = ShapeIterator::new(&compound, true, true);
/// assert!(iterator.more() && iterator.value().unwrap().is_same(&wire));
/// iterator.next();
/// assert!(!iterator.more());
/// ```
#[derive(Clone)]
pub struct ShapeIterator {
    shape: Shape,
    tshape: Handle<dyn TShape>,
    index: usize,
    orientation: Orientation,
    location: Location,
}

impl Default for ShapeIterator {
    /// `TopoDS_Iterator()`: an empty iterator, FORWARD, at the identity.
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            tshape: Handle::default(),
            index: 0,
            orientation: Orientation::Forward,
            location: Location::default(),
        }
    }
}

impl ShapeIterator {
    /// `TopoDS_Iterator(S, cumOri, cumLoc)`; `ShapeIterator::new(&shape, true, true)`.
    pub fn new(shape: &ShapeView<'_>, cum_ori: bool, cum_loc: bool) -> Self {
        let mut iterator = Self::default();
        iterator.initialize(shape, cum_ori, cum_loc);
        iterator
    }

    /// `Initialize(S, cumOri, cumLoc)`: restarts on the sub-shapes of `shape`, taking its
    /// location (`cum_loc`) and orientation (`cum_ori`) as the cumulated ones;
    /// `iterator.initialize(&shape, true, true)`.
    pub fn initialize(&mut self, shape: &ShapeView<'_>, cum_ori: bool, cum_loc: bool) {
        self.location = if cum_loc {
            shape.location().clone()
        } else {
            Location::default()
        };
        self.orientation = if cum_ori {
            shape.orientation()
        } else {
            Orientation::Forward
        };
        self.tshape = shape.tshape().clone();
        self.index = 0;
        let first_child = self.tshape.get().and_then(|t| {
            let base = t.tshape_base();
            (base.child_count() > 0).then(|| base.child(0)).flatten()
        });
        if let Some(child) = first_child {
            self.compose_current_shape(child);
        }
    }

    /// `More()`: true while a sub-shape remains; `iterator.more()`.
    #[inline]
    pub fn more(&self) -> bool {
        self.tshape
            .get()
            .is_some_and(|tshape| self.index < tshape.tshape_base().child_count())
    }

    /// `Next()`: moves to the next sub-shape; past the end it does nothing, as the
    /// native list iterator; `iterator.next()`.
    #[inline]
    pub fn next(&mut self) {
        let Some(tshape) = self.tshape.get() else {
            return;
        };
        let base = tshape.tshape_base();
        let count = base.child_count();
        if self.index >= count {
            return;
        }
        let next_index = self.index + 1;
        let next_child = if next_index < count {
            base.child(next_index)
        } else {
            None
        };
        self.index = next_index;
        if let Some(child) = next_child {
            self.compose_current_shape(child);
        }
    }

    /// `Value()`: the current composed sub-shape; Standard_NoSuchObject when there is
    /// none; `iterator.value()?`.
    #[inline]
    pub fn value(&self) -> Result<&Shape, Failure> {
        if !self.more() {
            return Err(Failure::with_type(
                "Standard_NoSuchObject",
                &format!(
                    "TopoDS_Iterator::Value: no sub-shape at position {}",
                    self.index
                ),
                "",
            ));
        }
        Ok(&self.shape)
    }

    /// Borrow actual inline current storage even after reset; `iterator.reference_shape()`.
    #[inline]
    pub fn reference_shape(&self) -> &Shape {
        // Native const references access myShape directly, not Value's More precondition.
        &self.shape
    }

    /// `updateCurrentShape`: the child composed with the cumulated orientation and moved
    /// by the cumulated location.
    #[inline]
    fn compose_current_shape(&mut self, child: Shape) {
        self.shape = child;
        if self.orientation != Orientation::Forward {
            let orientation = top_abs::compose(self.orientation, self.shape.orientation());
            self.shape.set_orientation(orientation);
        }
        if self.location.is_identity() {
            return;
        }
        // `Move(myLocation)`: the product only adds the powers of datums that both
        // locations already carry (a negative power exists only for a datum that was
        // inverted once), so it builds no item that could fail.
        if let Ok(location) = self.location.multiplied(self.shape.location()) {
            let _ = self.shape.set_location(&location, false);
        }
    }
}

/// The native `begin()`/`end()` range: yields each composed sub-shape.
impl Iterator for ShapeIterator {
    type Item = Shape;
    #[inline]
    fn next(&mut self) -> Option<Shape> {
        if !self.more() {
            return None;
        }
        let current = self.shape.clone();
        ShapeIterator::next(self);
        Some(current)
    }
}
