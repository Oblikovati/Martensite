//! `TheLine` (`TheWLine`) of the ApproxInt templates: the walking line whose points
//! are approximated.
use crate::int_patch::{IntPatchPointLine, IntPatchWLine};
use crate::int_surf::{IntSurfLineOn2S, IntSurfPntOn2S};
use martensite_tkernel::standard::{Failure, Handle, RuntimeTyped, Transient};

/// The calls the ApproxInt templates make on `TheLine`: `NbPnts()`, `Point(i)` and
/// `new TheLine(LineOn2S, false)`. `IntPatch_WLine` implements it for GeomInt, as
/// `BRepApprox_ApproxLine` does for BRepApprox.
///
/// ```
/// use martensite_tkernel::standard::Handle;
/// use martensite_tkgeomalgo::approx_int::ApproxIntLine;
/// use martensite_tkgeomalgo::int_patch::IntPatchWLine;
/// use martensite_tkgeomalgo::int_surf::IntSurfLineOn2S;
/// let line = IntPatchWLine::from_points(&Handle::new(IntSurfLineOn2S::new(None)), false);
/// assert_eq!(ApproxIntLine::nb_pnts(&line)?, 0);
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
pub trait ApproxIntLine: Transient + RuntimeTyped + Sized {
    /// `NbPnts()`.
    fn nb_pnts(&self) -> Result<i32, Failure>;
    /// `Point(Index)`: a copy of the point of range `index`.
    fn point(&self, index: i32) -> Result<IntSurfPntOn2S, Failure>;
    /// `TheLine(Line, Tang)`: the line of the points of `line`.
    fn from_points(line: &Handle<IntSurfLineOn2S>, tang: bool) -> Self;
    /// Optional contiguous slice access under a single lock; returns `Ok(None)` when
    /// the line does not expose a contiguous slice.
    fn with_points_slice<R>(
        &self,
        _visit: impl FnOnce(&[IntSurfPntOn2S]) -> R,
    ) -> Result<Option<R>, Failure> {
        Ok(None)
    }
}

impl ApproxIntLine for IntPatchWLine {
    fn nb_pnts(&self) -> Result<i32, Failure> {
        IntPatchPointLine::nb_pnts(self)
    }
    fn point(&self, index: i32) -> Result<IntSurfPntOn2S, Failure> {
        IntPatchPointLine::point(self, index)
    }
    fn from_points(line: &Handle<IntSurfLineOn2S>, tang: bool) -> Self {
        IntPatchWLine::new_undecided(line, tang)
    }
    fn with_points_slice<R>(
        &self,
        visit: impl FnOnce(&[IntSurfPntOn2S]) -> R,
    ) -> Result<Option<R>, Failure> {
        self.with_contiguous_points("Value", visit)
    }
}
