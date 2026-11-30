//! Keep caller-owned allocation policies while the default walking path uses contiguous points.
use super::{BaseAllocator, Failure, IntSurfPntOn2S};
use martensite_tkernel::ncollection::Sequence;

pub(super) enum LinePoints {
    Contiguous(Vec<IntSurfPntOn2S>),
    Allocated(Sequence<IntSurfPntOn2S>),
}
impl LinePoints {
    pub(super) fn new(allocator: Option<BaseAllocator>) -> Self {
        match allocator {
            Some(resource) => Self::Allocated(Sequence::with_allocator(resource)),
            None => Self::Contiguous(Vec::new()),
        }
    }
    pub(super) fn len(&self) -> i32 {
        match self {
            Self::Contiguous(points) => legacy_point_count(points.len()),
            Self::Allocated(points) => points.length(),
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Contiguous(points) => points.is_empty(),
            Self::Allocated(points) => points.is_empty(),
        }
    }
    pub(super) fn append(&mut self, point: IntSurfPntOn2S) {
        match self {
            Self::Contiguous(points) => points.push(point),
            Self::Allocated(points) => {
                points.append(point);
            }
        }
    }
    pub(super) fn point(&self, rank: usize) -> Result<IntSurfPntOn2S, Failure> {
        match self {
            Self::Contiguous(points) => Ok(points[rank - 1]),
            Self::Allocated(points) => points.value(rank).copied(),
        }
    }
    #[inline]
    pub(super) fn as_slice(&self) -> Option<&[IntSurfPntOn2S]> {
        match self {
            Self::Contiguous(points) => Some(points.as_slice()),
            Self::Allocated(_) => None,
        }
    }
    pub(super) fn point_mut(&mut self, rank: usize) -> Result<&mut IntSurfPntOn2S, Failure> {
        match self {
            Self::Contiguous(points) => Ok(&mut points[rank - 1]),
            Self::Allocated(points) => points.change_value(rank),
        }
    }
    pub(super) fn reverse(&mut self) {
        match self {
            Self::Contiguous(points) => points.reverse(),
            Self::Allocated(points) => points.reverse(),
        }
    }
    pub(super) fn clear(&mut self) {
        match self {
            Self::Contiguous(points) => points.clear(),
            Self::Allocated(points) => points.clear(None),
        }
    }
    pub(super) fn insert_before(
        &mut self,
        rank: usize,
        point: IntSurfPntOn2S,
    ) -> Result<(), Failure> {
        match self {
            Self::Contiguous(points) => {
                points.insert(rank - 1, point);
                Ok(())
            }
            Self::Allocated(points) => points.insert_before(rank, point).map(|_| ()),
        }
    }
    pub(super) fn remove(&mut self, rank: usize) -> Result<(), Failure> {
        match self {
            Self::Contiguous(points) => {
                points.remove(rank - 1);
                Ok(())
            }
            Self::Allocated(points) => points.remove(rank),
        }
    }
    pub(super) fn split(&mut self, rank: usize) -> Result<Self, Failure> {
        match self {
            Self::Contiguous(points) => Ok(Self::Contiguous(points.split_off(rank - 1))),
            Self::Allocated(points) => {
                let mut tail = Sequence::default();
                points.split(rank, &mut tail)?;
                Ok(Self::Allocated(tail))
            }
        }
    }
    // Dispatch once per traversal; default box rebuilds retain slice iteration.
    pub(super) fn for_each(&self, visit: impl FnMut(&IntSurfPntOn2S)) {
        match self {
            Self::Contiguous(points) => points.iter().for_each(visit),
            Self::Allocated(points) => points.iter().for_each(visit),
        }
    }
}

// Preserve Sequence::length's signed cast even beyond the public rank range (#496).
fn legacy_point_count(count: usize) -> i32 {
    count as i32
}

#[cfg(test)]
mod tests {
    use super::legacy_point_count;

    #[test]
    fn signed_count_matches_sequence_without_allocating_large_lines() {
        assert_eq!(legacy_point_count(0), 0);
        assert_eq!(legacy_point_count(i32::MAX as usize), i32::MAX);
        assert_eq!(legacy_point_count(i32::MAX as usize + 1), i32::MIN);
        assert_eq!(legacy_point_count(usize::MAX), -1);
    }
}
