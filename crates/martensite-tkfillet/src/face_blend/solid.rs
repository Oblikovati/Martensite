//! The face-face blend put into a solid (#698): the corner region between the blend
//! and the corner of the two faces (`region`) is fused with the solid (ball outside) or
//! cut from it (ball inside), any closed-groove cavity sealed shut by the corner region
//! is stripped so the groove is filled solid, and the result is validated for topology,
//! geometry consistency, and self-intersection.
use super::region;
use super::{FaceBlend, FaceBlendOptions, FacePair};
use martensite_tkbo::brep_algo_api::{BRepAlgoAPICheck, BRepAlgoAPICut, BRepAlgoAPIFuse};
use martensite_tkbrep::brep_tools::{BRepToolsReShape, History, ReShape};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Face, Shape, ShapeIterator, Shell, Solid};
use martensite_tkbrep::toptools::MapOfShape;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeShape;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_class3d::BRepClass3d;

/// Where the rolling ball is with respect to the material of the solid.
///
/// ```
/// use martensite_tkfillet::face_blend::BallSide;
/// assert_eq!(BallSide::default(), BallSide::Outside);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BallSide {
    /// On the side of the outer normals: the blend adds material between the faces.
    #[default]
    Outside,
    /// On the side of the inner normals: the blend removes material between the faces.
    Inside,
}

/// Adds all surviving images of `face` under `history` into `map`.
fn record_face_images(face: Shape, history: &History, map: &mut MapOfShape) -> Result<(), Failure> {
    if history.is_removed(&face)? {
        return Ok(());
    }
    let modified = history.modified(&face)?;
    if modified.is_empty() {
        map.add(face);
        return Ok(());
    }
    for m in modified {
        map.add(m);
    }
    Ok(())
}

/// Collects every result face produced from `region` by the boolean `history`.
fn region_result_faces(region: &Shape, history: &History) -> Result<MapOfShape, Failure> {
    let mut map = MapOfShape::default();
    let mut ex = Explorer::new(region, ShapeEnum::Face, ShapeEnum::Shape)?;
    while ex.more() {
        let face = ex.current().clone();
        ex.next()?;
        record_face_images(face, history, &mut map)?;
    }
    Ok(map)
}

/// Direct child shells of `solid` in iterator order.
fn solid_shells(solid: &Solid) -> Result<Vec<Shell>, Failure> {
    let mut shells = Vec::new();
    let mut it = ShapeIterator::new(solid, true, true);
    while it.more() {
        let child: &Shape = it.value()?;
        if child.shape_type()? == ShapeEnum::Shell {
            shells.push(topods::shell(child)?);
        }
        it.next();
    }
    Ok(shells)
}

/// Whether `shell` contains at least one face in `region_faces`.
fn shell_touches_region(shell: &Shell, region_faces: &MapOfShape) -> Result<bool, Failure> {
    let mut ex = Explorer::new(shell, ShapeEnum::Face, ShapeEnum::Shape)?;
    while ex.more() {
        if region_faces.contains(ex.current()) {
            return Ok(true);
        }
        ex.next()?;
    }
    Ok(false)
}

/// Appends every non-outer shell of `solid` that was sealed shut by a face of `region`.
fn collect_trapped_in_solid(
    solid: &Solid,
    region_faces: &MapOfShape,
    trapped: &mut Vec<Shell>,
) -> Result<(), Failure> {
    let shells = solid_shells(solid)?;
    if shells.len() <= 1 {
        return Ok(());
    }
    let outer = BRepClass3d::outer_shell(solid)?;
    if outer.is_null() {
        return Ok(());
    }
    for shell in shells {
        if !shell.is_same(&outer) && shell_touches_region(&shell, region_faces)? {
            trapped.push(shell);
        }
    }
    Ok(())
}

/// Finds every internal void shell sealed by `region` across all solids in `shape`.
fn trapped_void_shells(shape: &Shape, region_faces: &MapOfShape) -> Result<Vec<Shell>, Failure> {
    let mut trapped = Vec::new();
    let mut ex = Explorer::new(shape, ShapeEnum::Solid, ShapeEnum::Shape)?;
    while ex.more() {
        let solid = topods::solid(ex.current())?;
        ex.next()?;
        collect_trapped_in_solid(&solid, region_faces, &mut trapped)?;
    }
    Ok(trapped)
}

/// Records removal of every sub-shape of `kind` inside `shell` absent from `surviving`.
fn record_dropped_of_kind(
    shell: &Shell,
    kind: ShapeEnum,
    surviving: &MapOfShape,
    removal: &History,
) -> Result<(), Failure> {
    let mut ex = Explorer::new(shell, kind, ShapeEnum::Shape)?;
    while ex.more() {
        let sub = ex.current().clone();
        ex.next()?;
        if !surviving.contains(&sub) {
            removal.remove(&sub)?;
        }
    }
    Ok(())
}

/// Builds the removal history for all sub-shapes strictly inside `dropped`.
fn dropped_shell_history(dropped: &[Shell], surviving: &MapOfShape) -> Result<History, Failure> {
    let removal = History::new();
    for shell in dropped {
        record_dropped_of_kind(shell, ShapeEnum::Face, surviving, &removal)?;
        record_dropped_of_kind(shell, ShapeEnum::Edge, surviving, &removal)?;
        record_dropped_of_kind(shell, ShapeEnum::Vertex, surviving, &removal)?;
    }
    Ok(removal)
}

/// Removes `trapped` shells from `shape` and merges their removal into `hist`.
fn apply_void_removals(shape: &Shape, trapped: &[Shell], hist: &History) -> Result<Shape, Failure> {
    let reshape = BRepToolsReShape::new();
    for shell in trapped {
        reshape.remove(shell)?;
    }
    let cleaned = reshape.apply(shape, ShapeEnum::Shell)?;
    let mut surviving = MapOfShape::default();
    topexp::map_shapes_into_map(&cleaned, &mut surviving, true, true);
    hist.merge_handle(&reshape.history()?)?;
    hist.merge(&dropped_shell_history(trapped, &surviving)?)?;
    Ok(cleaned)
}

/// Strips internal void shells newly sealed by `region` during `BallSide::Outside` fuse,
/// leaving any pre-existing cavities in the input solid intact, and composes `history`.
fn strip_trapped_voids(
    shape: Shape,
    region: &Shape,
    history: &Handle<History>,
) -> Result<Shape, Failure> {
    let Some(hist) = history.get() else {
        return Ok(shape);
    };
    let region_faces = region_result_faces(region, hist)?;
    let trapped = trapped_void_shells(&shape, &region_faces)?;
    if trapped.is_empty() {
        return Ok(shape);
    }
    apply_void_removals(&shape, &trapped, hist)
}

/// Runs the fuse (`BallSide::Outside`) or cut (`BallSide::Inside`) with `region`.
fn run_boolean(
    shape: &Shape,
    region: &Shape,
    side: BallSide,
) -> Result<(bool, Shape, Handle<History>), Failure> {
    match side {
        BallSide::Outside => {
            let op = BRepAlgoAPIFuse::from_shapes(shape, region)?;
            let history = op
                .history()
                .cloned()
                .unwrap_or_else(|| Handle::new(History::new()));
            Ok((op.is_done(), op.shape().to_shape(), history))
        }
        BallSide::Inside => {
            let op = BRepAlgoAPICut::from_shapes(shape, region)?;
            let history = op
                .history()
                .cloned()
                .unwrap_or_else(|| Handle::new(History::new()));
            Ok((op.is_done(), op.shape().to_shape(), history))
        }
    }
}

/// The solid with the corner region added (ball outside) or removed (ball inside) and
/// its operation history; Standard_Failure when the boolean fails.
pub(super) fn combined(
    shape: &Shape,
    region: &Shape,
    side: BallSide,
) -> Result<(Shape, Handle<History>), Failure> {
    let (done, result, history) = run_boolean(shape, region, side)?;
    if !done {
        return Err(Failure::with_message(
            "Standard_Failure",
            &format!(
                "face blend: the {side:?} boolean with the corner region failed, expected a done boolean"
            ),
        ));
    }
    let cleaned = if side == BallSide::Outside {
        strip_trapped_voids(result, region, &history)?
    } else {
        result
    };
    Ok((cleaned, history))
}

/// Checks `result` for self-interferences via `BRepAlgoAPICheck`.
fn check_self_intersection(result: &Shape, radius: f64) -> Result<(), Failure> {
    let check = BRepAlgoAPICheck::from_shape(result, false, true)?;
    if check.is_valid() {
        return Ok(());
    }
    let statuses: Vec<_> = check.result().iter().map(|r| r.check_status()).collect();
    Err(Failure::with_message(
        "Standard_Failure",
        &format!(
            "face blend of radius = {radius}: self-intersection check reported {statuses:?}, expected a self-intersection-free solid"
        ),
    ))
}

/// Validates topology/geometry consistency (`BRepCheckAnalyzer`) and self-intersection
/// (`BRepAlgoAPICheck`) in order.
fn validate_blended_solid(result: &Shape, radius: f64) -> Result<(), Failure> {
    if !BRepCheckAnalyzer::new(result, true, false, false)?.is_valid()? {
        return Err(Failure::with_message(
            "Standard_Failure",
            &format!(
                "face blend of radius = {radius}: the result fails BRepCheck, expected a valid solid"
            ),
        ));
    }
    check_self_intersection(result, radius)
}

/// Builds the closed corner region for `blend` on `faces`, applies it to `solid`, and
/// validates the resulting solid (#699).
pub(crate) fn apply_region(
    solid: &Shape,
    blend: &FaceBlend,
    faces: [&Face; 2],
    radius: f64,
    side: BallSide,
    tol: f64,
) -> Result<Shape, Failure> {
    let pair = FacePair::new(faces)?;
    let reg = region::corner_region(blend, &pair, tol)?;
    let (result, _history) = combined(solid, &reg, side)?;
    validate_blended_solid(&result, radius)?;
    Ok(result)
}

/// `BRepFilletAPIMakeFaceBlend`: the solid `shape` with a face-face blend of radius
/// `radius` between its faces `face1` and `face2`, which share no edge, of any surface
/// types whose surfaces meet in a corner beside the blend.
///
/// ```ignore
/// use martensite_tkfillet::brep_fillet_api::{BRepFilletAPIMakeFaceBlend, FaceBlendOptions};
/// let made = BRepFilletAPIMakeFaceBlend::new(&solid, &floor, &wall, 2.0, FaceBlendOptions::default())?;
/// let result = made.shape();
/// let trimmed_floor = made.modified(&floor)?;
/// ```
pub struct BRepFilletAPIMakeFaceBlend {
    blend: FaceBlend,
    shape: Shape,
    history: Handle<History>,
}

impl BRepFilletAPIMakeFaceBlend {
    /// Builds the blended solid; returns a decline named `FACE_BLEND_DECLINE` when no
    /// geometric solution exists, or `Standard_Failure` when validation fails.
    ///
    /// ```ignore
    /// let made = BRepFilletAPIMakeFaceBlend::new(&solid, &floor, &wall, 2.0, FaceBlendOptions::default())?;
    /// assert!(!made.shape().is_null());
    /// ```
    pub fn new(
        shape: &Shape,
        face1: &Face,
        face2: &Face,
        radius: f64,
        options: FaceBlendOptions,
    ) -> Result<Self, Failure> {
        let (tol3d, side) = (options.tol3d, options.side);
        let blend = FaceBlend::compute(face1, face2, radius, options)?;
        let tol = blend.tolerance.max(tol3d);
        let pair = FacePair::new([face1, face2])?;
        let region = region::corner_region(&blend, &pair, tol)?;
        let (result, history) = combined(shape, &region, side)?;
        validate_blended_solid(&result, radius)?;
        Ok(Self {
            blend,
            shape: result,
            history,
        })
    }

    /// The blended solid; `let result = made.shape();`.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// The computed blend surface and contact curves; `let tol = made.blend().tolerance();`.
    pub fn blend(&self) -> &FaceBlend {
        &self.blend
    }

    /// The sub-shapes in the result that `shape` was modified into;
    /// `let parts = made.modified(&floor)?;`.
    pub fn modified(&self, shape: &Shape) -> Result<Vec<Shape>, Failure> {
        match self.history.get() {
            Some(history) => history.modified(shape),
            None => Ok(Vec::new()),
        }
    }

    /// The sub-shapes in the result generated from `shape`;
    /// `let created = made.generated(&edge)?;`.
    pub fn generated(&self, shape: &Shape) -> Result<Vec<Shape>, Failure> {
        match self.history.get() {
            Some(history) => history.generated(shape),
            None => Ok(Vec::new()),
        }
    }

    /// Whether `shape` was removed from the result; `let gone = made.is_deleted(&groove_face)?;`.
    pub fn is_deleted(&self, shape: &Shape) -> Result<bool, Failure> {
        match self.history.get() {
            Some(history) => history.is_removed(shape),
            None => Ok(false),
        }
    }
}
