//! Flat bounded 2D cell array for `BRepMeshCircleTool` with an oversized tier for large circles.
use martensite_tkernel::{ncollection::CellAction, standard::Failure};
use martensite_tkmath::gp::Xy;

const MAX_DENSE_CELLS: usize = 270_400;
const MAX_AXIS_SPAN: i64 = 4_096;
const OVERSIZED_CELL_THRESHOLD: usize = 16;

type CellEntry = (u64, i32);

#[derive(Clone, Copy)]
struct OversizedEntry {
    seq: u64,
    id: i32,
    x_range: [u16; 2],
    y_range: [u16; 2],
    min: Xy,
    max: Xy,
}

impl OversizedEntry {
    #[inline]
    fn contains_cell(&self, ix: usize, iy: usize) -> bool {
        let (ux, uy) = (ix as u16, iy as u16);
        ux >= self.x_range[0]
            && ux <= self.x_range[1]
            && uy >= self.y_range[0]
            && uy <= self.y_range[1]
    }
}

#[derive(Default)]
pub(super) struct DenseCircleGrid {
    active: bool,
    populated: bool,
    seq: u64,
    cell_x: f64,
    cell_y: f64,
    base_x: i32,
    base_y: i32,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<CellEntry>>,
    oversized: Vec<OversizedEntry>,
    scratch_cell: Vec<CellEntry>,
    scratch_over: Vec<OversizedEntry>,
}

impl DenseCircleGrid {
    #[inline]
    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub(super) fn is_populated(&self) -> bool {
        self.populated
    }

    pub(super) fn clear_active_cells(&mut self) {
        let count = self.nx.saturating_mul(self.ny).min(self.cells.len());
        for cell in &mut self.cells[..count] {
            cell.clear();
        }
        self.oversized.clear();
        self.seq = 0;
        self.populated = false;
    }

    pub(super) fn deactivate(&mut self) {
        self.clear_active_cells();
        self.active = false;
        self.nx = 0;
        self.ny = 0;
    }

    pub(super) fn configure(&mut self, min: Xy, max: Xy, cell_x: f64, cell_y: f64) -> bool {
        self.clear_active_cells();
        let Some((bx, by, nx, ny)) = compute_grid_bounds(min, max, cell_x, cell_y) else {
            self.deactivate();
            return false;
        };
        let total = nx * ny;
        if self.cells.len() < total {
            self.cells.resize_with(total, Vec::new);
        }
        self.active = true;
        (self.cell_x, self.cell_y) = (cell_x, cell_y);
        (self.base_x, self.base_y, self.nx, self.ny) = (bx, by, nx, ny);
        true
    }

    pub(super) fn covers_bounds(&self, min: Xy, max: Xy) -> bool {
        if !self.active {
            return false;
        }
        let Some((bx, by, nx, ny)) = compute_grid_bounds(min, max, self.cell_x, self.cell_y) else {
            return false;
        };
        let end_x = i64::from(self.base_x) + self.nx as i64;
        let end_y = i64::from(self.base_y) + self.ny as i64;
        bx >= self.base_x
            && by >= self.base_y
            && i64::from(bx) + nx as i64 <= end_x
            && i64::from(by) + ny as i64 <= end_y
    }

    pub(super) fn drain_to(&mut self, mut emit: impl FnMut(Xy, Xy, i32)) {
        let (nx, ny) = (self.nx, self.ny);
        for iy in 0..ny {
            let cy = (f64::from(self.base_y + iy as i32) + 0.5) * self.cell_y;
            self.drain_row(iy, nx, cy, &mut emit);
        }
        for entry in self.oversized.drain(..) {
            emit(entry.min, entry.max, entry.id);
        }
        self.deactivate();
    }

    fn drain_row(&mut self, iy: usize, nx: usize, cy: f64, emit: &mut impl FnMut(Xy, Xy, i32)) {
        let row = iy * nx;
        for ix in 0..nx {
            let cx = (f64::from(self.base_x + ix as i32) + 0.5) * self.cell_x;
            let center = Xy::new(cx, cy);
            for (_, id) in self.cells[row + ix].drain(..) {
                emit(center, center, id);
            }
        }
    }

    #[inline]
    pub(super) fn add_range(&mut self, index: i32, min: Xy, max: Xy) {
        let Some(([x0, x1], [y0, y1])) = self.clipped_index_range(min, max) else {
            return;
        };
        self.populated = true;
        self.seq += 1;
        let seq = self.seq;
        if (x1 - x0 + 1) * (y1 - y0 + 1) > OVERSIZED_CELL_THRESHOLD {
            self.push_oversized(seq, index, [x0, x1], [y0, y1], (min, max));
            return;
        }
        self.push_fine_cells((seq, index), [x0, x1], [y0, y1]);
    }

    #[inline]
    fn push_oversized(
        &mut self,
        seq: u64,
        id: i32,
        [x0, x1]: [usize; 2],
        [y0, y1]: [usize; 2],
        (min, max): (Xy, Xy),
    ) {
        self.oversized.push(OversizedEntry {
            seq,
            id,
            x_range: [x0 as u16, x1 as u16],
            y_range: [y0 as u16, y1 as u16],
            min,
            max,
        });
    }

    #[inline]
    fn push_fine_cells(&mut self, entry: CellEntry, [x0, x1]: [usize; 2], [y0, y1]: [usize; 2]) {
        let nx = self.nx;
        for iy in y0..=y1 {
            let row = iy * nx;
            for ix in x0..=x1 {
                self.cells[row + ix].push(entry);
            }
        }
    }

    #[inline]
    pub(super) fn inspect_cell(
        &mut self,
        point: Xy,
        mut inspect: impl FnMut(i32, bool) -> Result<CellAction, Failure>,
    ) -> Result<(), Failure> {
        let Some((ix, iy, slot)) = self.point_coords(point) else {
            return Ok(());
        };
        if self.oversized.is_empty() {
            return retain_cell_newest_first(&mut self.cells[slot], &mut self.scratch_cell, |id| {
                Ok(inspect(id, true)? == CellAction::Keep)
            });
        }
        merge_inspect_newest_first(
            (&mut self.cells[slot], &mut self.scratch_cell),
            (&mut self.oversized, &mut self.scratch_over),
            (ix, iy),
            &mut inspect,
        )
    }

    #[inline]
    fn point_coords(&self, point: Xy) -> Option<(usize, usize, usize)> {
        let ix = axis_offset(point.x(), self.cell_x, self.base_x)?;
        let iy = axis_offset(point.y(), self.cell_y, self.base_y)?;
        if ix < 0 || ix >= self.nx as i64 || iy < 0 || iy >= self.ny as i64 {
            return None;
        }
        let (ux, uy) = (ix as usize, iy as usize);
        Some((ux, uy, uy * self.nx + ux))
    }

    #[inline]
    fn clipped_index_range(&self, min: Xy, max: Xy) -> Option<([usize; 2], [usize; 2])> {
        if min.x() > max.x() || min.y() > max.y() {
            return None;
        }
        let x_range = clip_axis(min.x(), max.x(), self.cell_x, self.base_x, self.nx)?;
        let y_range = clip_axis(min.y(), max.y(), self.cell_y, self.base_y, self.ny)?;
        Some((x_range, y_range))
    }
}

#[inline]
fn clip_axis(min_v: f64, max_v: f64, step: f64, base: i32, len: usize) -> Option<[usize; 2]> {
    let lo = axis_offset(min_v, step, base)?;
    let hi = axis_offset(max_v, step, base)?;
    if lo > hi || hi < 0 || lo >= len as i64 {
        return None;
    }
    Some([lo.max(0) as usize, hi.min(len as i64 - 1) as usize])
}

#[inline]
fn axis_offset(coord: f64, step: f64, base: i32) -> Option<i64> {
    let idx = (coord / step).floor();
    if !idx.is_finite() || idx < f64::from(i32::MIN / 2) || idx > f64::from(i32::MAX / 2) {
        return None;
    }
    Some((idx as i64) - i64::from(base))
}

type GridBounds = (i32, i32, usize, usize);

fn compute_grid_bounds(min: Xy, max: Xy, cell_x: f64, cell_y: f64) -> Option<GridBounds> {
    if !(cell_x > 0.0 && cell_y > 0.0 && min.x() <= max.x() && min.y() <= max.y()) {
        return None;
    }
    let (bx, nx) = axis_bounds(min.x(), max.x(), cell_x)?;
    let (by, ny) = axis_bounds(min.y(), max.y(), cell_y)?;
    (nx.saturating_mul(ny) <= MAX_DENSE_CELLS).then_some((bx, by, nx, ny))
}

fn axis_bounds(min_v: f64, max_v: f64, step: f64) -> Option<(i32, usize)> {
    let lo = (min_v / step).floor();
    let hi = (max_v / step).floor();
    let limit = f64::from(i32::MAX / 2);
    if !lo.is_finite() || !hi.is_finite() || lo < -limit || hi > limit {
        return None;
    }
    let span = (hi as i64) - (lo as i64) + 1;
    (1..=MAX_AXIS_SPAN)
        .contains(&span)
        .then_some((lo as i32, span as usize))
}

fn retain_cell_newest_first(
    objects: &mut Vec<CellEntry>,
    kept_rev: &mut Vec<CellEntry>,
    mut keep: impl FnMut(i32) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    let Some(first_dead) = find_first_dead(objects, &mut keep)? else {
        return Ok(());
    };
    pop_cell_kept_suffix(objects, kept_rev, first_dead);
    compact_cell_prefix(objects, kept_rev, keep)
}

fn find_first_dead(
    objects: &[CellEntry],
    keep: &mut impl FnMut(i32) -> Result<bool, Failure>,
) -> Result<Option<usize>, Failure> {
    let mut pos = objects.len();
    while pos > 0 {
        pos -= 1;
        if !keep(objects[pos].1)? {
            return Ok(Some(pos));
        }
    }
    Ok(None)
}

fn pop_cell_kept_suffix(objects: &mut Vec<CellEntry>, kept_rev: &mut Vec<CellEntry>, dead: usize) {
    kept_rev.clear();
    while objects.len() > dead + 1 {
        kept_rev.extend(objects.pop());
    }
    let _ = objects.pop();
}

fn compact_cell_prefix(
    objects: &mut Vec<CellEntry>,
    kept_rev: &mut Vec<CellEntry>,
    mut keep: impl FnMut(i32) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    while let Some(&candidate) = objects.last() {
        match keep(candidate.1) {
            Ok(true) => kept_rev.extend(objects.pop()),
            Ok(false) => drop(objects.pop()),
            Err(error) => {
                objects.extend(kept_rev.drain(..).rev());
                return Err(error);
            }
        }
    }
    objects.extend(kept_rev.drain(..).rev());
    Ok(())
}

fn merge_inspect_newest_first(
    (cell, kept_cell): (&mut Vec<CellEntry>, &mut Vec<CellEntry>),
    (over, kept_over): (&mut Vec<OversizedEntry>, &mut Vec<OversizedEntry>),
    coords: (usize, usize),
    inspect: &mut impl FnMut(i32, bool) -> Result<CellAction, Failure>,
) -> Result<(), Failure> {
    kept_cell.clear();
    kept_over.clear();
    while !cell.is_empty() || !over.is_empty() {
        if let Err(err) = step_merge((cell, kept_cell), (over, kept_over), coords, inspect) {
            restore_merged((cell, kept_cell), (over, kept_over));
            return Err(err);
        }
    }
    restore_merged((cell, kept_cell), (over, kept_over));
    Ok(())
}

#[inline]
fn step_merge(
    (cell, kept_cell): (&mut Vec<CellEntry>, &mut Vec<CellEntry>),
    (over, kept_over): (&mut Vec<OversizedEntry>, &mut Vec<OversizedEntry>),
    (ix, iy): (usize, usize),
    inspect: &mut impl FnMut(i32, bool) -> Result<CellAction, Failure>,
) -> Result<(), Failure> {
    if cell_is_newer(cell.last(), over.last()) {
        let Some(entry) = cell.pop() else {
            return Ok(());
        };
        return keep_or_restore(entry, cell, kept_cell, inspect(entry.1, true));
    }
    let Some(entry) = over.pop() else {
        return Ok(());
    };
    let outcome = inspect(entry.id, entry.contains_cell(ix, iy));
    keep_or_restore(entry, over, kept_over, outcome)
}

#[inline]
fn cell_is_newer(cell: Option<&CellEntry>, over: Option<&OversizedEntry>) -> bool {
    match (cell, over) {
        (Some(c), Some(o)) => c.0 > o.seq,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

#[inline]
fn keep_or_restore<T: Copy>(
    entry: T,
    source: &mut Vec<T>,
    kept_rev: &mut Vec<T>,
    outcome: Result<CellAction, Failure>,
) -> Result<(), Failure> {
    match outcome {
        Ok(CellAction::Keep) => kept_rev.push(entry),
        Ok(CellAction::Purge) => {}
        Err(error) => {
            source.push(entry);
            return Err(error);
        }
    }
    Ok(())
}

#[inline]
fn restore_merged(
    (cell, kept_cell): (&mut Vec<CellEntry>, &mut Vec<CellEntry>),
    (over, kept_over): (&mut Vec<OversizedEntry>, &mut Vec<OversizedEntry>),
) {
    cell.extend(kept_cell.drain(..).rev());
    over.extend(kept_over.drain(..).rev());
}
