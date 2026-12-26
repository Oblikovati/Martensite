//! The guideline of a fillet with its radius: constant per edge or a law of evolution.
mod law;
mod radius;

use super::spine::{SpineData, SpineObject};
use super::{ElSpine, errors::domain_error};
use martensite_tkernel::impl_transient;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkmath::gp::Xy;
use std::ops::{Deref, DerefMut};

/// A fillet guideline (`ChFiDSFilSpine`): a curve guideline with the radius given as
/// `(abscissa, radius)` pairs sorted by abscissa, and one radius law per elementary spine.
///
/// It dereferences to its [`SpineData`] guideline, shared by the spine family.
///
/// ```
/// use martensite_tkfillet::chfi_ds::FilSpine;
/// use martensite_tkmath::gp::Xy;
/// let mut spine = FilSpine::new();
/// spine.set_radius_at(Xy::new(0.0, 2.0), 0)?;
/// spine.set_radius_at(Xy::new(1.0, 2.0), 0)?;
/// assert!(spine.is_constant());
/// assert_eq!(spine.radius()?, 2.0);
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
pub struct FilSpine {
    spine: SpineData,
    par_and_rad: Vec<Xy>,
    laws: Vec<Handle<dyn LawFunction>>,
    /// Spine-wide caller-supplied radius law (`set_radius_law(law, 0)`).
    spine_law: Option<Handle<dyn LawFunction>>,
    /// Per-edge caller-supplied radius laws keyed by 1-based edge index.
    edge_laws: Vec<(i32, Handle<dyn LawFunction>)>,
}
impl_transient!(FilSpine, "ChFiDSFilSpine", dyn SpineObject, interfaces: [dyn SpineObject]);

impl Default for FilSpine {
    fn default() -> Self {
        Self::with_tolerance(martensite_tkernel::precision::confusion())
    }
}

impl FilSpine {
    /// `ChFiDSFilSpine()`: an empty fillet guideline; `FilSpine::new()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `ChFiDSFilSpine(Tol)`: an empty fillet guideline of tolerance `tolerance`;
    /// `FilSpine::with_tolerance(1e-4)`.
    pub fn with_tolerance(tolerance: f64) -> Self {
        Self::from_spine(SpineData::with_tolerance(tolerance))
    }

    fn from_spine(spine: SpineData) -> Self {
        Self {
            spine,
            par_and_rad: Vec::new(),
            laws: Vec::new(),
            spine_law: None,
            edge_laws: Vec::new(),
        }
    }

    /// The `(abscissa, radius)` pairs, sorted by abscissa (the native private `parandrad`);
    /// `spine.par_and_rad().len()`.
    pub fn par_and_rad(&self) -> &[Xy] {
        &self.par_and_rad
    }

    /// The radius laws, one per elementary spine; `spine.laws().len()`.
    pub fn laws(&self) -> &[Handle<dyn LawFunction>] {
        &self.laws
    }

    /// The spine-wide caller-supplied law, if any.
    pub(super) fn spine_law(&self) -> Option<&Handle<dyn LawFunction>> {
        self.spine_law.as_ref()
    }

    /// The caller-supplied law for the 1-based edge `index`, if any.
    pub(super) fn edge_law(&self, index: i32) -> Option<&Handle<dyn LawFunction>> {
        self.edge_laws
            .iter()
            .find(|(edge_index, _)| *edge_index == index)
            .map(|(_, law)| law)
    }

    /// Whether any per-edge caller-supplied law is stored.
    pub(super) fn has_edge_laws(&self) -> bool {
        !self.edge_laws.is_empty()
    }

    /// The `Reset(false)` completion: the pairs are extended to the unextended bounds
    /// `[0, L]` of the guideline (never into `extent_one_corner` extensions), and a
    /// periodic guideline ends with the start radius.
    fn complete_par_and_rad(&mut self) -> Result<(), Failure> {
        if self.spine_law.is_some() || (self.par_and_rad.is_empty() && !self.edge_laws.is_empty()) {
            return Ok(());
        }
        let (start, end) = self.unextended_bounds()?;
        let (Some(&first), Some(&last)) = (self.par_and_rad.first(), self.par_and_rad.last())
        else {
            return Err(Failure::with_message(
                "Standard_NoSuchObject",
                "ChFiDSFilSpine::Reset: no radius is set; expected at least one radius",
            ));
        };
        if first.x() - start > martensite_tkmath::gp::resolution() {
            self.par_and_rad.insert(0, Xy::new(start, first.y()));
        }
        if end - last.x() > martensite_tkmath::gp::resolution() {
            self.par_and_rad.push(Xy::new(end, last.y()));
        }
        if self.spine.is_periodic() {
            let first_radius = self.par_and_rad[0].y();
            let tail = self.par_and_rad.len() - 1;
            self.par_and_rad[tail].set_y(first_radius);
        }
        Ok(())
    }

    /// Unextended parameter span `[0, last_parameter_of(nb_edges)]`, clamped so spine
    /// extensions outside `[0, L]` never inject bogus knots into `par_and_rad`.
    fn unextended_bounds(&self) -> Result<(f64, f64), Failure> {
        let nb_edges = self.spine.nb_edges();
        if nb_edges <= 0 {
            return Ok((self.spine.first_parameter(), self.spine.last_parameter()?));
        }
        let natural_end = self.spine.last_parameter_of(nb_edges)?;
        let start = self.spine.first_parameter().max(0.0);
        let end = self.spine.last_parameter()?.min(natural_end);
        Ok((start, end))
    }
}

impl SpineObject for FilSpine {
    fn spine(&self) -> &SpineData {
        &self.spine
    }
    fn spine_mut(&mut self) -> &mut SpineData {
        &mut self.spine
    }
    /// `Reset(AllData)`: the base reset and the laws cleared; the radii are cleared with
    /// `all_data`, else completed to the bounds of the guideline (StandardNoSuchObject
    /// when no radius is set).
    fn reset(&mut self, all_data: bool) -> Result<(), Failure> {
        self.spine.reset_guideline(all_data)?;
        self.laws.clear();
        if all_data {
            self.par_and_rad.clear();
            self.spine_law = None;
            self.edge_laws.clear();
            return Ok(());
        }
        self.complete_par_and_rad()
    }
    /// `AppendElSpine(Els)`: the base append, then the law of the new elementary spine.
    fn append_el_spine(&mut self, el_spine: &Handle<ElSpine>) -> Result<(), Failure> {
        self.spine.push_el_spine(el_spine);
        self.append_law(el_spine)
    }
    fn as_fil_spine(&self) -> Option<&FilSpine> {
        Some(self)
    }
    fn as_fil_spine_mut(&mut self) -> Option<&mut FilSpine> {
        Some(self)
    }
}

impl Deref for FilSpine {
    type Target = SpineData;
    fn deref(&self) -> &SpineData {
        &self.spine
    }
}

impl DerefMut for FilSpine {
    fn deref_mut(&mut self) -> &mut SpineData {
        &mut self.spine
    }
}

/// StandardDomainError for a radius query on a non-constant span.
fn not_constant(what: &str) -> Failure {
    domain_error(what)
}

#[cfg(test)]
#[path = "fil_spine_tests.rs"]
mod tests;
