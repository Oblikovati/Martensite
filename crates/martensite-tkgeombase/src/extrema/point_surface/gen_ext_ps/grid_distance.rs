//! Edge and cell ridge projection helpers for `GenExtPS::build_grid` (#741).
use super::param_grid::ParamGrid;
use crate::extrema::ElementType;
use crate::extrema::pon::POnSurfParams;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom_adaptor::DirectSurfaceEval;
use martensite_tkmath::gp::{Point3, Xyz};

/// Precomputed static 3D chord vector and squared length between adjacent grid nodes.
#[derive(Clone, Copy, Default)]
pub(super) struct ChordMetric {
    pub(super) delta: Xyz,
    pub(super) sqr_dist01: f64,
}

impl ChordMetric {
    #[inline]
    pub(super) fn between(param0: &POnSurfParams, param1: &POnSurfParams) -> Self {
        Self {
            delta: param1.value().xyz() - param0.value().xyz(),
            sqr_dist01: param0.value().square_distance(param1.value()),
        }
    }
}

/// Read-only query context for one `GenExtPS::minimum_grid` pass.
pub(super) struct GridDistance<'a> {
    pub(super) surface: &'a dyn Adaptor3dSurface,
    pub(super) direct: Option<&'a DirectSurfaceEval>,
    pub(super) point: Point3,
    pub(super) diff_tol: f64,
}

/// Precomputes all static U-iso and V-iso chord vectors and squared lengths on `points`.
pub(super) fn build_grid_chords(
    points: &ParamGrid,
    (us, vs): (i32, i32),
    u_chords: &mut Vec<ChordMetric>,
    v_chords: &mut Vec<ChordMetric>,
) -> Result<(), Failure> {
    if us < 2 || vs < 2 {
        return Ok(());
    }
    let (us_len, vs_len) = (us as usize, vs as usize);
    u_chords.reserve((us_len - 1) * vs_len);
    v_chords.reserve(us_len * (vs_len - 1));
    for no_u in 1..=us {
        append_row_chords(points, (no_u, us, vs_len), u_chords, v_chords)?;
    }
    Ok(())
}

fn append_row_chords(
    points: &ParamGrid,
    (no_u, us, vs_len): (i32, i32, usize),
    u_chords: &mut Vec<ChordMetric>,
    v_chords: &mut Vec<ChordMetric>,
) -> Result<(), Failure> {
    let nodes = points.row(no_u)?;
    if no_u < us {
        push_u_chords(u_chords, nodes, points.row(no_u + 1)?, vs_len);
    }
    for col in 1..vs_len {
        v_chords.push(ChordMetric::between(&nodes[col], &nodes[col + 1]));
    }
    Ok(())
}

fn push_u_chords(
    u_chords: &mut Vec<ChordMetric>,
    nodes: &[POnSurfParams],
    following: &[POnSurfParams],
    vs_len: usize,
) {
    for col in 1..=vs_len {
        u_chords.push(ChordMetric::between(&nodes[col], &following[col]));
    }
}

/// Slices one U-iso edge row and its precomputed chord slice (`empty` on the last U row).
pub(super) fn u_edge_row_slices<'a>(
    u_grid: &'a mut ParamGrid,
    u_chords: &'a [ChordMetric],
    (no_u, us, vs_len): (i32, i32, usize),
) -> Result<(&'a mut [POnSurfParams], &'a [ChordMetric]), Failure> {
    if no_u >= us {
        return Ok((&mut [], &[]));
    }
    let start = (no_u as usize - 1) * vs_len;
    Ok((u_grid.row_mut(no_u)?, &u_chords[start..start + vs_len]))
}

/// Evaluates all interior cells along one face row from borrowed edge rows.
pub(super) fn compute_face_row(
    distance: &GridDistance<'_>,
    no_u: i32,
    (u_edges, v_edges, next_v_edges): (&[POnSurfParams], &[POnSurfParams], &[POnSurfParams]),
    interior_faces: &mut [POnSurfParams],
) -> Result<(), Failure> {
    for (col, face) in interior_faces.iter_mut().enumerate() {
        let edges = [
            &u_edges[col],
            &u_edges[col + 1],
            &v_edges[col],
            &next_v_edges[col],
        ];
        *face = distance.face_point([no_u, col as i32 + 1], edges)?;
    }
    Ok(())
}

/// Evaluates all U-iso and V-iso edges along one grid row using precomputed chord metrics.
pub(super) fn compute_edge_row(
    distance: &GridDistance<'_>,
    (nodes, following): (&[POnSurfParams], &[POnSurfParams]),
    (u_chords, v_chords): (&[ChordMetric], &[ChordMetric]),
    (u_edges, v_edges): (&mut [POnSurfParams], &mut [POnSurfParams]),
) -> Result<(), Failure> {
    let mut u_it = u_edges.iter_mut().zip(u_chords);
    let mut v_it = v_edges.iter_mut().zip(v_chords);
    for (col, node) in nodes[1..nodes.len() - 1].iter().enumerate() {
        if let Some((edge, &chord)) = u_it.next() {
            let pair = (node, &following[col + 1]);
            *edge = distance.compute_edge_parameters_with_chord(true, pair, chord)?;
        }
        if let Some((edge, &chord)) = v_it.next() {
            let pair = (node, &nodes[col + 2]);
            *edge = distance.compute_edge_parameters_with_chord(false, pair, chord)?;
        }
    }
    Ok(())
}

impl GridDistance<'_> {
    #[inline]
    fn eval_d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        match self.direct {
            Some(direct) => direct.d0(u, v),
            None => self.surface.value(u, v),
        }
    }

    /// `ComputeEdgeParameters`: nearest point on grid chord `param0`-`param1`.
    pub(super) fn compute_edge_parameters(
        &self,
        is_u_edge: bool,
        (param0, param1): (&POnSurfParams, &POnSurfParams),
    ) -> Result<POnSurfParams, Failure> {
        let chord = ChordMetric::between(param0, param1);
        self.compute_edge_parameters_with_chord(is_u_edge, (param0, param1), chord)
    }

    /// `ComputeEdgeParameters` using a precomputed grid chord metric.
    #[inline]
    pub(super) fn compute_edge_parameters_with_chord(
        &self,
        is_u_edge: bool,
        (param0, param1): (&POnSurfParams, &POnSurfParams),
        chord: ChordMetric,
    ) -> Result<POnSurfParams, Failure> {
        if chord.sqr_dist01 <= self.diff_tol {
            return Ok(*param0);
        }
        let diff_dist: f64 = (param0.get_sqr_distance() - param1.get_sqr_distance()).abs();
        if diff_dist >= chord.sqr_dist01 - self.diff_tol {
            return Ok(nearer_end(param0, param1));
        }
        self.project_interior_edge(is_u_edge, (param0, param1), chord)
    }

    fn project_interior_edge(
        &self,
        is_u_edge: bool,
        (param0, param1): (&POnSurfParams, &POnSurfParams),
        chord: ChordMetric,
    ) -> Result<POnSurfParams, Failure> {
        let ratio = (self.point.xyz() - param0.value().xyz()).dot(chord.delta) / chord.sqr_dist01;
        let (u_par, v_par) = interpolate_edge_uv(is_u_edge, param0, param1, ratio);
        let mut grid_param = POnSurfParams::new(u_par, v_par, self.eval_d0(u_par, v_par)?);
        let (index_u, index_v) = param0.get_indices();
        grid_param.set_element_type(edge_element_type(is_u_edge));
        grid_param.set_sqr_distance(self.point.square_distance(grid_param.value()));
        grid_param.set_indices(index_u, index_v);
        Ok(grid_param)
    }

    /// Nearest point of cell `(no_u, no_v)` from its 4 borrowed bounding grid edges.
    #[inline]
    pub(super) fn face_point(
        &self,
        [no_u, no_v]: [i32; 2],
        [ue0, ue1, ve0, ve1]: [&POnSurfParams; 4],
    ) -> Result<POnSurfParams, Failure> {
        if self.is_outside(ue0, ue1) || self.is_outside(ve0, ve1) {
            let best_u = nearer_cell_ref(ue0, ue1);
            let best_v = nearer_cell_ref(ve0, ve1);
            return Ok(*nearer_cell_ref(best_u, best_v));
        }
        let u_par: f64 = 0.5 * (ue0.parameter().0 + ue1.parameter().0);
        let v_par: f64 = 0.5 * (ve0.parameter().1 + ve1.parameter().1);
        let mut param = POnSurfParams::new(u_par, v_par, self.eval_d0(u_par, v_par)?);
        param.set_element_type(ElementType::Face);
        param.set_sqr_distance(self.point.square_distance(param.value()));
        param.set_indices(no_u, no_v);
        Ok(param)
    }

    #[inline]
    fn is_outside(&self, e0: &POnSurfParams, e1: &POnSurfParams) -> bool {
        let sqr_dist01: f64 = e0.value().square_distance(e1.value());
        (e0.get_sqr_distance() - e1.get_sqr_distance()).abs() >= sqr_dist01 - self.diff_tol
    }
}

#[inline]
fn nearer_end(param0: &POnSurfParams, param1: &POnSurfParams) -> POnSurfParams {
    if param0.get_sqr_distance() > param1.get_sqr_distance() {
        *param1
    } else {
        *param0
    }
}

#[inline]
fn nearer_cell_ref<'a>(a: &'a POnSurfParams, b: &'a POnSurfParams) -> &'a POnSurfParams {
    if a.get_sqr_distance() < b.get_sqr_distance() {
        a
    } else {
        b
    }
}

#[inline]
fn interpolate_edge_uv(
    is_u_edge: bool,
    param0: &POnSurfParams,
    param1: &POnSurfParams,
    ratio: f64,
) -> (f64, f64) {
    let ((u0, v0), (u1, v1)) = (param0.parameter(), param1.parameter());
    if is_u_edge {
        (u0 + ratio * (u1 - u0), v0)
    } else {
        (u0, v0 + ratio * (v1 - v0))
    }
}

#[inline]
fn edge_element_type(is_u_edge: bool) -> ElementType {
    if is_u_edge {
        ElementType::UIsoEdge
    } else {
        ElementType::VIsoEdge
    }
}
