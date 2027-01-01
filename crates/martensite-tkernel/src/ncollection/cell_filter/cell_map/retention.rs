//! Removal and inspection: walk one cell's targets newest first, destroy each purged target
//! as it is met, and drop the cell from the map once its list is empty.
use super::{CellIndex, CellMap};
impl<T> CellMap<T> {
    pub(in crate::ncollection::cell_filter) fn try_retain<E>(
        &mut self,
        index: &CellIndex,
        keep: impl FnMut(&T) -> Result<bool, E>,
    ) -> Result<(), E> {
        self.try_retain_index(index.as_slice(), keep)
    }
    /// Rust-only fallible form: a `keep` error stops the walk; purges already made stay made.
    pub(in crate::ncollection::cell_filter) fn try_retain_index<E>(
        &mut self,
        index: &[i32],
        keep: impl FnMut(&T) -> Result<bool, E>,
    ) -> Result<(), E> {
        let Some(slot) = self.lookup_index(index) else {
            return Ok(());
        };
        let cell = self.storage.payload_mut().key_mut(slot);
        let outcome = retain_newest_first(&mut cell.objects, keep);
        if cell.is_vacant() {
            self.remove_slot(slot);
        }
        outcome
    }
}
// The vector holds the list reversed, so its last element is the list head.
fn retain_newest_first<T, E>(
    objects: &mut Vec<T>,
    mut keep: impl FnMut(&T) -> Result<bool, E>,
) -> Result<(), E> {
    let Some(first_dead) = find_first_dead(objects, &mut keep)? else {
        return Ok(());
    };
    let kept_reversed = pop_kept_suffix(objects, first_dead);
    compact_prefix(objects, kept_reversed, keep)
}

fn find_first_dead<T, E>(
    objects: &[T],
    keep: &mut impl FnMut(&T) -> Result<bool, E>,
) -> Result<Option<usize>, E> {
    let mut position = objects.len();
    while position > 0 {
        position -= 1;
        if !keep(&objects[position])? {
            return Ok(Some(position));
        }
    }
    Ok(None)
}

fn pop_kept_suffix<T>(objects: &mut Vec<T>, first_dead: usize) -> Vec<T> {
    let mut kept_reversed = Vec::with_capacity(objects.len().saturating_sub(1));
    while objects.len() > first_dead + 1 {
        push_popped(objects, &mut kept_reversed);
    }
    // Destroy the dead target only after unlinking it from `objects`.
    drop(objects.pop());
    kept_reversed
}

fn compact_prefix<T, E>(
    objects: &mut Vec<T>,
    mut kept_reversed: Vec<T>,
    mut keep: impl FnMut(&T) -> Result<bool, E>,
) -> Result<(), E> {
    while let Some(candidate) = objects.last() {
        match keep(candidate) {
            Ok(true) => push_popped(objects, &mut kept_reversed),
            Ok(false) => drop(objects.pop()),
            Err(error) => return restore_and_fail(objects, kept_reversed, error),
        }
    }
    objects.extend(kept_reversed.into_iter().rev());
    Ok(())
}

fn restore_and_fail<T, E>(objects: &mut Vec<T>, kept_reversed: Vec<T>, error: E) -> Result<(), E> {
    objects.extend(kept_reversed.into_iter().rev());
    Err(error)
}

fn push_popped<T>(objects: &mut Vec<T>, kept_reversed: &mut Vec<T>) {
    if let Some(item) = objects.pop() {
        kept_reversed.push(item);
    }
}
