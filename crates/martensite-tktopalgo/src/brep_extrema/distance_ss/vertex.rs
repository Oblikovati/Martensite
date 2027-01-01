//! The distance overloads of `BRepExtrema_DistanceSS` with a vertex.
use super::SearchState;
use super::helpers::{is_on_boundary, tri_solution};
use crate::brep_extrema::dist_shape_shape::{PreparedEdgePool, PreparedSlot};
use crate::brep_extrema::solution_elem::{in_face, on_edge, on_vertex};
use crate::brep_extrema::{BRepExtremaExtPC, BRepExtremaExtPF, BRepExtremaSolutionElem};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topods::{Edge, Face, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Point3;

type Solutions = Vec<BRepExtremaSolutionElem>;

impl SearchState {
    /// `Perform(S1, S2, ...)` for two vertices: their distance when accepted.
    pub(super) fn vertex_vertex(
        &mut self,
        s1: &Vertex,
        s2: &Vertex,
        seq1: &mut Solutions,
        seq2: &mut Solutions,
    ) -> Result<(), Failure> {
        let p1: Point3 = BRepTool::pnt(s1)?;
        let p2: Point3 = BRepTool::pnt(s2)?;
        let dst: f64 = p1.distance(&p2);
        if self.accepts(dst) {
            let pair = (on_vertex(dst, p1, s1), on_vertex(dst, p2, s2));
            self.push_pair(dst, pair, (seq1, seq2));
        }
        Ok(())
    }

    /// `Perform(theS1, theS2, ...)` for a vertex and an edge, reusing `PreparedEdgePool` when present.
    pub(super) fn vertex_edge(
        &mut self,
        s1: &Vertex,
        s2: &Edge,
        slot: Option<PreparedSlot<'_>>,
        seq1: &mut Solutions,
        seq2: &mut Solutions,
    ) -> Result<(), Failure> {
        if let Some(PreparedSlot::Edge(prepared, index)) = slot
            && let Some(pool) = prepared.edge_pool(index, s2)?
        {
            return self.vertex_edge_pooled(s1, s2, pool, (seq1, seq2));
        }
        if BRepTool::degenerated(s2)? {
            return Ok(());
        }
        let ext = BRepExtremaExtPC::with_vertex_edge(s1, s2)?;
        self.collect_vertex_edge(s1, s2, &ext, None, (seq1, seq2))
    }

    fn vertex_edge_pooled(
        &mut self,
        s1: &Vertex,
        s2: &Edge,
        pool: &PreparedEdgePool,
        seqs: (&mut Solutions, &mut Solutions),
    ) -> Result<(), Failure> {
        if pool.is_degenerated() {
            return Ok(());
        }
        pool.with_extrema(s2, |ext| {
            ext.perform(s1)?;
            self.collect_vertex_edge(s1, s2, ext, Some(pool), seqs)
        })
    }

    fn collect_vertex_edge(
        &mut self,
        s1: &Vertex,
        s2: &Edge,
        ext: &BRepExtremaExtPC,
        pool: Option<&PreparedEdgePool>,
        (seq1, seq2): (&mut Solutions, &mut Solutions),
    ) -> Result<(), Failure> {
        let nb_extrema: i32 = if ext.is_done() { ext.nb_ext()? } else { 0 };
        let Some((dst_min, indices)) =
            self.nearest_extrema(nb_extrema, |i| ext.square_distance(i))?
        else {
            return Ok(());
        };
        let p1: Point3 = BRepTool::pnt(s1)?;
        for i in indices {
            self.try_push_edge_ext((s1, p1), (s2, pool), ext, (dst_min, i), (seq1, seq2))?;
        }
        Ok(())
    }

    fn try_push_edge_ext(
        &mut self,
        (s1, p1): (&Vertex, Point3),
        (s2, pool): (&Edge, Option<&PreparedEdgePool>),
        ext: &BRepExtremaExtPC,
        (dst_min, i): (f64, i32),
        (seq1, seq2): (&mut Solutions, &mut Solutions),
    ) -> Result<(), Failure> {
        let pt: Point3 = ext.point(i)?;
        if !tri_solution(seq2, &pt) {
            return Ok(());
        }
        let t: f64 = ext.parameter(i)?;
        if !edge_point_on_boundary(s2, pool, &pt, t)? {
            self.push_pair(
                dst_min,
                (on_vertex(dst_min, p1, s1), on_edge(dst_min, pt, s2, t)),
                (seq1, seq2),
            );
        }
        Ok(())
    }

    /// `Perform(theS1, theS2, ...)` for a vertex and a face, reusing `PreparedFacePool` when present.
    pub(super) fn vertex_face(
        &mut self,
        s1: &Vertex,
        s2: &Face,
        slot: Option<PreparedSlot<'_>>,
        seq1: &mut Solutions,
        seq2: &mut Solutions,
    ) -> Result<(), Failure> {
        if let Some(PreparedSlot::Face(prepared, index)) = slot
            && let Some(pool) = prepared.face_pool(index)
        {
            return pool.with_extrema(s2, (self.flag, self.algo), |ext| {
                ext.perform(s1, s2)?;
                self.collect_vertex_face(s1, s2, ext, (seq1, seq2))
            });
        }
        let ext = BRepExtremaExtPF::with_vertex_face(s1, s2, self.flag, self.algo)?;
        self.collect_vertex_face(s1, s2, &ext, (seq1, seq2))
    }

    fn collect_vertex_face(
        &mut self,
        s1: &Vertex,
        s2: &Face,
        ext: &BRepExtremaExtPF,
        (seq1, seq2): (&mut Solutions, &mut Solutions),
    ) -> Result<(), Failure> {
        let nb_extrema: i32 = if ext.is_done() { ext.nb_ext() } else { 0 };
        let Some((dst_min, indices)) =
            self.nearest_extrema(nb_extrema, |i| ext.square_distance(i))?
        else {
            return Ok(());
        };
        let p1: Point3 = BRepTool::pnt(s1)?;
        for i in indices {
            self.try_push_face_ext((s1, p1), s2, ext, (dst_min, i), (seq1, seq2))?;
        }
        Ok(())
    }

    fn try_push_face_ext(
        &mut self,
        (s1, p1): (&Vertex, Point3),
        s2: &Face,
        ext: &BRepExtremaExtPF,
        (dst_min, i): (f64, i32),
        (seq1, seq2): (&mut Solutions, &mut Solutions),
    ) -> Result<(), Failure> {
        let pt: Point3 = ext.point(i)?;
        if tri_solution(seq2, &pt) && ext.is_strictly_in(i)? {
            let uv = ext.parameter(i)?;
            self.push_pair(
                dst_min,
                (on_vertex(dst_min, p1, s1), in_face(dst_min, pt, s2, uv)),
                (seq1, seq2),
            );
        }
        Ok(())
    }
}

fn edge_point_on_boundary(
    edge: &Edge,
    pool: Option<&PreparedEdgePool>,
    sol: &Point3,
    param: f64,
) -> Result<bool, Failure> {
    let p_tol = precision::p_confusion();
    match pool {
        Some(cached) => Ok(cached.is_on_boundary(sol, param, p_tol)),
        None => is_on_boundary(edge, sol, param, p_tol),
    }
}
