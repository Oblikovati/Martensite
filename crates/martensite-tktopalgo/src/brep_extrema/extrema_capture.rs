//! Indexed sequence reads of the `BRepExtrema` classes.
use martensite_tkernel::standard::Failure;

/// `NCollection_Sequence::Value(N)`: the item `N` (from 1) or Standard_OutOfRange, the
/// check of the native sequence; `sequence_value("mySqDist", &values, 1)?`.
pub(crate) fn sequence_value<T: Clone>(name: &str, values: &[T], n: i32) -> Result<T, Failure> {
    let item: Option<&T> = usize::try_from(n - 1).ok().and_then(|i| values.get(i));
    item.cloned().ok_or_else(|| {
        Failure::out_of_range(&format!(
            "NCollection_Sequence::Value ({name}): index {n} outside [1, {}]",
            values.len()
        ))
    })
}
