//! The B-spline surface grid loops (`SurfaceData`, `computeSpanCoeffs`,
//! `evaluateGridCached`, `evaluateGridDirect`), tiled by `(u_span, v_span)` (#741).
use super::spans::{FlatKnotsView, SpanStep, SpanWalker};
use super::surface_grid::grid_array;
use crate::geom::{GeomBSplineSurface, GeomSurface};
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::bsplslib::{PatchCache, SurfaceSpan};
use martensite_tkmath::gp::Point3;

/// Runs whose U x V cell count reaches this go through the cache (`THE_CACHE_THRESHOLD`).
const CACHE_THRESHOLD: i32 = 2;

/// The surface arrays of `extractSurfaceData`, copied once per call.
pub(super) struct SurfaceData {
    pub(super) u_flat: Array1<'static, f64>,
    pub(super) v_flat: Array1<'static, f64>,
    pub(super) poles: Array2<'static, Point3>,
    pub(super) weights: Option<Array2<'static, f64>>,
    pub(super) u_degree: i32,
    pub(super) v_degree: i32,
    u_periodic: bool,
    v_periodic: bool,
    u_rational: bool,
    v_rational: bool,
}

impl SurfaceData {
    /// Reads the flat knots, poles, weights, degrees, periodicity and rationality.
    pub(super) fn read(surface: &GeomBSplineSurface) -> Self {
        Self {
            u_flat: surface.u_knot_sequence(),
            v_flat: surface.v_knot_sequence(),
            poles: surface.poles(),
            weights: surface.weights(),
            u_degree: surface.u_degree(),
            v_degree: surface.v_degree(),
            u_periodic: surface.is_u_periodic(),
            v_periodic: surface.is_v_periodic(),
            u_rational: surface.is_u_rational(),
            v_rational: surface.is_v_rational(),
        }
    }
    fn u_view(&self) -> FlatKnotsView<'_> {
        FlatKnotsView {
            flat_knots: &self.u_flat,
            degree: self.u_degree,
            periodic: self.u_periodic,
        }
    }
    fn v_view(&self) -> FlatKnotsView<'_> {
        FlatKnotsView {
            flat_knots: &self.v_flat,
            degree: self.v_degree,
            periodic: self.v_periodic,
        }
    }
    /// The span of the direct `BSplSLib::D0`..`DN` calls: flat knots, no
    /// multiplicities, the located span indices.
    pub(super) fn span(&self, uv: (f64, f64), spans: (i32, i32)) -> SurfaceSpan<'_, 'static> {
        SurfaceSpan {
            u: uv.0,
            v: uv.1,
            u_index: spans.0,
            v_index: spans.1,
            u_knots: &self.u_flat,
            v_knots: &self.v_flat,
            u_mults: None,
            v_mults: None,
            u_degree: self.u_degree,
            v_degree: self.v_degree,
            u_rat: self.u_rational,
            v_rat: self.v_rational,
            u_per: self.u_periodic,
            v_per: self.v_periodic,
        }
    }
    fn new_patch_cache(&self) -> Result<PatchCache, Failure> {
        let (u, v) = (self.u_view(), self.v_view());
        PatchCache::new(
            u.degree,
            u.periodic,
            u.flat_knots,
            v.degree,
            v.periodic,
            v.flat_knots,
            self.weights.as_ref(),
        )
    }
    fn build_patch(&self, cache: &mut PatchCache, u: f64, v: f64) -> Result<(), Failure> {
        cache.build_cache(
            u,
            v,
            &self.u_flat,
            &self.v_flat,
            &self.poles,
            self.weights.as_ref(),
        )
    }
}

/// One cell handed to the evaluation functors: adjusted parameters and span indices.
#[derive(Clone, Copy)]
pub(super) struct GridCell {
    pub(super) uv: (f64, f64),
    pub(super) spans: (i32, i32),
}

// The run of one direction (`aXSpanSize`, `aXSpanMid`, `aXSpanHalfLen`).
#[derive(Clone, Copy)]
struct DirectionRun {
    size: i32,
    mid: f64,
    half: f64,
}

impl DirectionRun {
    // `countSpanSize` then `computeSpanCoeffs` for a new span.
    fn enter(
        view: FlatKnotsView<'_>,
        values: &[f64],
        index: usize,
        span: i32,
    ) -> Result<Self, Failure> {
        let size: i32 = view.count_span_size(values, index, span)?;
        let start: f64 = view.knot(span)?;
        let half: f64 = 0.5 * (view.knot(span + 1)? - start);
        Ok(Self {
            size,
            mid: start + half,
            half,
        })
    }
    // The surface cache works on the [-1, 1] local parameter of the span.
    #[inline]
    fn local(&self, adjusted: f64) -> f64 {
        (adjusted - self.mid) / self.half
    }
}

#[derive(Clone, Copy)]
struct SpanRun {
    start: usize,
    end: usize,
    run: DirectionRun,
}

fn walk_direction(
    view: FlatKnotsView<'_>,
    values: &[f64],
) -> Result<(Vec<SpanStep>, Vec<SpanRun>), Failure> {
    let mut walker = SpanWalker::new(view);
    let mut steps = Vec::with_capacity(values.len());
    let mut runs: Vec<SpanRun> = Vec::new();
    for (idx, &val) in values.iter().enumerate() {
        let step = walker.step(val)?;
        if step.changed {
            push_span_run(
                &mut runs,
                idx,
                DirectionRun::enter(view, values, idx, step.span)?,
            );
        }
        steps.push(step);
    }
    if let Some(last) = runs.last_mut() {
        last.end = values.len();
    }
    Ok((steps, runs))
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

/// `evaluateGridCached`: tiled by `(u_run, v_run)` so each patch polynomial is built
/// once per `(u_span, v_span)` tile without per-point locks while preserving 0-ULP parity.
pub(super) fn evaluate_cached<T: Default>(
    data: &SurfaceData,
    uv_params: (&Array1<'_, f64>, &Array1<'_, f64>),
    cache_eval: impl Fn(&PatchCache, f64, f64) -> Result<T, Failure>,
    direct_eval: impl Fn(&SurfaceData, GridCell) -> Result<T, Failure>,
) -> Result<Array2<'static, T>, Failure> {
    let (u_values, v_values) = (uv_params.0.as_slice(), uv_params.1.as_slice());
    let (u_steps, u_runs) = walk_direction(data.u_view(), u_values)?;
    let (v_steps, v_runs) = walk_direction(data.v_view(), v_values)?;
    let mut grid: Array2<'static, T> = grid_array(u_values.len(), v_values.len());
    let ctx = TileContext {
        data,
        u_steps: &u_steps,
        v_steps: &v_steps,
        nv: v_values.len(),
    };
    ctx.fill_all_tiles(
        (&u_runs, &v_runs),
        grid.as_mut_slice(),
        (&cache_eval, &direct_eval),
    )?;
    Ok(grid)
}

struct TileContext<'a> {
    data: &'a SurfaceData,
    u_steps: &'a [SpanStep],
    v_steps: &'a [SpanStep],
    nv: usize,
}

impl TileContext<'_> {
    fn fill_all_tiles<T>(
        &self,
        (u_runs, v_runs): (&[SpanRun], &[SpanRun]),
        cells: &mut [T],
        evals: (
            &impl Fn(&PatchCache, f64, f64) -> Result<T, Failure>,
            &impl Fn(&SurfaceData, GridCell) -> Result<T, Failure>,
        ),
    ) -> Result<(), Failure> {
        let mut cache: PatchCache = self.data.new_patch_cache()?;
        for &u_run in u_runs {
            for &v_run in v_runs {
                self.fill_tile((u_run, v_run), cells, &mut cache, evals)?;
            }
        }
        Ok(())
    }

    fn fill_tile<T>(
        &self,
        (u_run, v_run): (SpanRun, SpanRun),
        cells: &mut [T],
        cache: &mut PatchCache,
        (cache_eval, direct_eval): (
            &impl Fn(&PatchCache, f64, f64) -> Result<T, Failure>,
            &impl Fn(&SurfaceData, GridCell) -> Result<T, Failure>,
        ),
    ) -> Result<(), Failure> {
        if u_run.run.size * v_run.run.size >= CACHE_THRESHOLD {
            return self.fill_cached_tile((u_run, v_run), cells, cache, cache_eval);
        }
        self.fill_direct_tile((u_run, v_run), cells, direct_eval)
    }

    fn fill_cached_tile<T>(
        &self,
        (u_run, v_run): (SpanRun, SpanRun),
        cells: &mut [T],
        cache: &mut PatchCache,
        cache_eval: &impl Fn(&PatchCache, f64, f64) -> Result<T, Failure>,
    ) -> Result<(), Failure> {
        let v_first = self.v_steps[v_run.start].adjusted;
        self.data
            .build_patch(cache, self.u_steps[u_run.start].adjusted, v_first)?;
        for ui in u_run.start..u_run.end {
            let u_adj = self.u_steps[ui].adjusted;
            if ui > u_run.start && !cache.is_cache_valid(u_adj, v_first) {
                self.data.build_patch(cache, u_adj, v_first)?;
            }
            let row = &mut cells[ui * self.nv..(ui + 1) * self.nv];
            fill_cached_row(
                row,
                (v_run, self.v_steps),
                cache,
                u_run.run.local(u_adj),
                cache_eval,
            )?;
        }
        Ok(())
    }

    fn fill_direct_tile<T>(
        &self,
        (u_run, v_run): (SpanRun, SpanRun),
        cells: &mut [T],
        direct_eval: &impl Fn(&SurfaceData, GridCell) -> Result<T, Failure>,
    ) -> Result<(), Failure> {
        for ui in u_run.start..u_run.end {
            let u_step = self.u_steps[ui];
            let row = &mut cells[ui * self.nv..(ui + 1) * self.nv];
            for vi in v_run.start..v_run.end {
                let v_step = self.v_steps[vi];
                let cell = GridCell {
                    uv: (u_step.adjusted, v_step.adjusted),
                    spans: (u_step.span, v_step.span),
                };
                row[vi] = direct_eval(self.data, cell)?;
            }
        }
        Ok(())
    }
}

fn fill_cached_row<T>(
    row: &mut [T],
    (v_run, v_steps): (SpanRun, &[SpanStep]),
    cache: &PatchCache,
    lu: f64,
    cache_eval: &impl Fn(&PatchCache, f64, f64) -> Result<T, Failure>,
) -> Result<(), Failure> {
    for vi in v_run.start..v_run.end {
        let lv = v_run.run.local(v_steps[vi].adjusted);
        row[vi] = cache_eval(cache, lu, lv)?;
    }
    Ok(())
}

/// `evaluateGridDirect`: every cell through the direct call, with the same span
/// location as the cached loop.
pub(super) fn evaluate_direct<T: Default>(
    data: &SurfaceData,
    uv_params: (&Array1<'_, f64>, &Array1<'_, f64>),
    eval: impl Fn(&SurfaceData, GridCell) -> Result<T, Failure>,
) -> Result<Array2<'static, T>, Failure> {
    let (u_values, v_values) = (uv_params.0.as_slice(), uv_params.1.as_slice());
    let mut grid: Array2<'static, T> = grid_array(u_values.len(), v_values.len());
    let mut u_walker = SpanWalker::new(data.u_view());
    for (row, &u) in grid.as_mut_slice().chunks_mut(v_values.len()).zip(u_values) {
        let u_step: SpanStep = u_walker.step(u)?;
        let mut v_walker = SpanWalker::new(data.v_view());
        for (slot, &v) in row.iter_mut().zip(v_values) {
            let v_step: SpanStep = v_walker.step(v)?;
            let cell = GridCell {
                uv: (u_step.adjusted, v_step.adjusted),
                spans: (u_step.span, v_step.span),
            };
            *slot = eval(data, cell)?;
        }
    }
    Ok(grid)
}
