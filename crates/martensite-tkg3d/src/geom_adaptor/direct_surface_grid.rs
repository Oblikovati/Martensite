//! 0-ULP D0 grid evaluation on prebuilt `DirectSurfaceEval` Bezier and B-spline patches (#741).
use super::{DirectBSplineSurface, DirectSurfaceKind};
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::arrays::at;
use martensite_tkmath::bsplclib;
use martensite_tkmath::bsplslib::PatchCache;
use martensite_tkmath::gp::{Point3, Transform3};

const CACHE_THRESHOLD: i32 = 2;
const BEZIER_ISOLINE_THRESHOLD: usize = 8;

#[derive(Clone, Copy)]
struct SpanStep {
    adjusted: f64,
    span: i32,
}

#[derive(Clone, Copy)]
struct DirectionRun {
    size: i32,
    mid: f64,
    half: f64,
}

impl DirectionRun {
    #[inline]
    fn local(self, adjusted: f64) -> f64 {
        (adjusted - self.mid) / self.half
    }
}

#[derive(Clone, Copy)]
struct SpanRun {
    start: usize,
    end: usize,
    run: DirectionRun,
}

struct DirectionWalk {
    steps: Vec<SpanStep>,
    runs: Vec<SpanRun>,
}

pub(super) fn try_evaluate_grid(
    kind: &DirectSurfaceKind,
    trsf: Option<Transform3>,
    u_params: &[f64],
    v_params: &[f64],
) -> Result<Option<Array2<'static, Point3>>, Failure> {
    if u_params.is_empty() || v_params.is_empty() {
        return Ok(None);
    }
    match kind {
        DirectSurfaceKind::BSpline(bspline) => {
            evaluate_bspline_grid(bspline, trsf, u_params, v_params)
        }
        DirectSurfaceKind::Bezier(patch) if !is_bezier_isoline(u_params, v_params) => {
            evaluate_bezier_grid(patch, trsf, u_params, v_params).map(Some)
        }
        _ => Ok(None),
    }
}

#[inline]
fn is_bezier_isoline(u_params: &[f64], v_params: &[f64]) -> bool {
    v_params.len() == 1 && u_params.len() >= BEZIER_ISOLINE_THRESHOLD
}

fn grid_array(nb_u: usize, nb_v: usize) -> Array2<'static, Point3> {
    let mut grid = Array2::with_size(nb_u, nb_v);
    grid.update_lower_row(1);
    grid.update_lower_col(1);
    grid
}

#[inline]
fn maybe_transform(point: Point3, trsf: Option<Transform3>) -> Point3 {
    match trsf {
        Some(t) => point.transformed(t),
        None => point,
    }
}

fn evaluate_bezier_grid(
    patch: &PatchCache,
    trsf: Option<Transform3>,
    u_params: &[f64],
    v_params: &[f64],
) -> Result<Array2<'static, Point3>, Failure> {
    let mut grid = grid_array(u_params.len(), v_params.len());
    let rows = grid.as_mut_slice().chunks_mut(v_params.len());
    for (row, &u) in rows.zip(u_params) {
        for (slot, &v) in row.iter_mut().zip(v_params) {
            *slot = maybe_transform(patch.d0(u, v)?, trsf);
        }
    }
    Ok(grid)
}

fn evaluate_bspline_grid(
    bspline: &DirectBSplineSurface,
    trsf: Option<Transform3>,
    u_params: &[f64],
    v_params: &[f64],
) -> Result<Option<Array2<'static, Point3>>, Failure> {
    let u_walk = walk_non_periodic(bspline.u_degree, &bspline.u_flat, u_params)?;
    let v_walk = walk_non_periodic(bspline.v_degree, &bspline.v_flat, v_params)?;
    if !all_tiles_cached(&u_walk.runs, &v_walk.runs) {
        return Ok(None);
    }
    let mut grid = grid_array(u_params.len(), v_params.len());
    let ok = fill_bspline_tiles(
        bspline,
        trsf,
        (&u_walk, &v_walk),
        v_params.len(),
        grid.as_mut_slice(),
    )?;
    Ok(ok.then_some(grid))
}

fn all_tiles_cached(u_runs: &[SpanRun], v_runs: &[SpanRun]) -> bool {
    u_runs.iter().all(|u| {
        v_runs
            .iter()
            .all(|v| u.run.size * v.run.size >= CACHE_THRESHOLD)
    })
}

fn fill_bspline_tiles(
    bspline: &DirectBSplineSurface,
    trsf: Option<Transform3>,
    (u_walk, v_walk): (&DirectionWalk, &DirectionWalk),
    nv: usize,
    cells: &mut [Point3],
) -> Result<bool, Failure> {
    for &u_run in &u_walk.runs {
        if !fill_u_run_tiles(bspline, trsf, (u_walk, v_walk), u_run, nv, cells)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn fill_u_run_tiles(
    bspline: &DirectBSplineSurface,
    trsf: Option<Transform3>,
    walks: (&DirectionWalk, &DirectionWalk),
    u_run: SpanRun,
    nv: usize,
    cells: &mut [Point3],
) -> Result<bool, Failure> {
    for &v_run in &walks.1.runs {
        if !fill_one_tile(bspline, trsf, walks, (u_run, v_run), nv, cells)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn fill_one_tile(
    bspline: &DirectBSplineSurface,
    trsf: Option<Transform3>,
    (u_walk, v_walk): (&DirectionWalk, &DirectionWalk),
    (u_run, v_run): (SpanRun, SpanRun),
    nv: usize,
    cells: &mut [Point3],
) -> Result<bool, Failure> {
    let (u0, v0) = (u_walk.steps[u_run.start], v_walk.steps[v_run.start]);
    let Some(mut patch) = bspline.patch_by_span(u0.span, v0.span) else {
        return Ok(false);
    };
    for ui in u_run.start..u_run.end {
        let u_adj = u_walk.steps[ui].adjusted;
        let Some(next) = refresh_u_patch(bspline, patch, ui > u_run.start, u_adj, v0)? else {
            return Ok(false);
        };
        patch = next;
        let lu = u_run.run.local(u_adj);
        fill_tile_row(
            &mut cells[ui * nv..][..nv],
            (v_run, v_walk),
            (patch, trsf),
            lu,
        )?;
    }
    Ok(true)
}

fn refresh_u_patch<'a>(
    bspline: &'a DirectBSplineSurface,
    current: &'a PatchCache,
    check_validity: bool,
    u_adj: f64,
    v0: SpanStep,
) -> Result<Option<&'a PatchCache>, Failure> {
    if !check_validity || current.is_cache_valid(u_adj, v0.adjusted) {
        return Ok(Some(current));
    }
    let (_, u_span) = locate_span(bspline.u_degree, &bspline.u_flat, u_adj)?;
    Ok(bspline.patch_by_span(u_span, v0.span))
}

fn fill_tile_row(
    row: &mut [Point3],
    (v_run, v_walk): (SpanRun, &DirectionWalk),
    (patch, trsf): (&PatchCache, Option<Transform3>),
    lu: f64,
) -> Result<(), Failure> {
    for vi in v_run.start..v_run.end {
        let lv = v_run.run.local(v_walk.steps[vi].adjusted);
        row[vi] = maybe_transform(patch.d0_local(lu, lv)?, trsf);
    }
    Ok(())
}

fn walk_non_periodic(
    degree: i32,
    flat_knots: &Array1<'_, f64>,
    values: &[f64],
) -> Result<DirectionWalk, Failure> {
    let mut walk = DirectionWalk {
        steps: Vec::with_capacity(values.len()),
        runs: Vec::new(),
    };
    let (mut prev_span, mut span_end) = (-1_i32, 0.0_f64);
    for (idx, &u) in values.iter().enumerate() {
        record_walk_step(
            &mut walk,
            (degree, flat_knots),
            (values, idx, u),
            &mut prev_span,
            &mut span_end,
        )?;
    }
    if let Some(last) = walk.runs.last_mut() {
        last.end = values.len();
    }
    Ok(walk)
}

fn record_walk_step(
    walk: &mut DirectionWalk,
    (degree, flat_knots): (i32, &Array1<'_, f64>),
    (values, idx, u): (&[f64], usize, f64),
    prev_span: &mut i32,
    span_end: &mut f64,
) -> Result<(), Failure> {
    let (step, changed) = step_non_periodic(degree, flat_knots, u, prev_span, span_end)?;
    if changed {
        push_span_run(
            &mut walk.runs,
            idx,
            enter_run(flat_knots, values, idx, step.span)?,
        );
    }
    walk.steps.push(step);
    Ok(())
}

fn step_non_periodic(
    degree: i32,
    flat_knots: &Array1<'_, f64>,
    u: f64,
    prev_span: &mut i32,
    span_end: &mut f64,
) -> Result<(SpanStep, bool), Failure> {
    let (adjusted, span) = if *prev_span >= 0 && u < *span_end {
        (u, *prev_span)
    } else {
        locate_span(degree, flat_knots, u)?
    };
    let changed = span != *prev_span;
    if changed {
        *prev_span = span;
        *span_end = at(flat_knots, span + 1)?;
    }
    Ok((SpanStep { adjusted, span }, changed))
}

fn push_span_run(runs: &mut Vec<SpanRun>, index: usize, run: DirectionRun) {
    if let Some(prev) = runs.last_mut() {
        prev.end = index;
    }
    runs.push(SpanRun {
        start: index,
        end: index,
        run,
    });
}

fn enter_run(
    flat_knots: &Array1<'_, f64>,
    values: &[f64],
    index: usize,
    span: i32,
) -> Result<DirectionRun, Failure> {
    let size = count_below_next_knot(flat_knots, values, index, span)?;
    let start = at(flat_knots, span)?;
    let half = 0.5 * (at(flat_knots, span + 1)? - start);
    Ok(DirectionRun {
        size,
        mid: start + half,
        half,
    })
}

#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn count_below_next_knot(
    flat_knots: &Array1<'_, f64>,
    params: &[f64],
    start: usize,
    target: i32,
) -> Result<i32, Failure> {
    if target + 1 > flat_knots.upper() {
        return Ok(1);
    }
    let next_knot: f64 = at(flat_knots, target + 1)?;
    let run: usize = params[start + 1..]
        .iter()
        .take_while(|&&u| !(u >= next_knot))
        .count();
    Ok(1 + run as i32)
}

fn locate_span(degree: i32, flat_knots: &Array1<'_, f64>, u: f64) -> Result<(f64, i32), Failure> {
    let (mut adjusted, mut span) = (u, 0);
    bsplclib::locate_parameter_for_eval(
        degree,
        flat_knots,
        None,
        u,
        false,
        &mut span,
        &mut adjusted,
    )?;
    Ok((adjusted, span))
}
