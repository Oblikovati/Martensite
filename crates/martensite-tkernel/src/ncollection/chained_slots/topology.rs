//! Head insertion, removal and destruction keep the chain and destructor order.
use super::ChainedSlots;
use crate::ncollection::map_payload::construct_value_then_key;

impl<K, V> ChainedSlots<K, V> {
    /// Constructs the value, then the key, and prepends the entry to `bucket`; returns its slot.
    /// A constructor panic leaves the map unchanged. The caller prepared a table.
    #[inline]
    pub(in crate::ncollection) fn insert(
        &mut self,
        bucket: usize,
        construct_key: impl FnOnce() -> K,
        construct_value: impl FnOnce() -> V,
    ) -> usize {
        let (value, key) = construct_value_then_key(construct_value, construct_key);
        self.payload.push(key, value);
        self.chains.push_front(bucket)
    }
    /// Unlinks `target` and returns its pair for the caller to drop afterwards, so a panicking
    /// destructor finds the map already consistent.
    pub(in crate::ncollection) fn remove(&mut self, target: usize) -> (K, V) {
        self.chains.unlink(target);
        self.chains.swap_remove(target);
        self.payload.swap_remove(target)
    }
    /// Empties the map in bucket/chain order; `release` frees the table.
    pub(in crate::ncollection) fn clear(&mut self, release: bool) {
        if self.payload.len() == 0 {
            self.chains.reset(release);
            return;
        }
        if !std::mem::needs_drop::<K>() && !std::mem::needs_drop::<V>() {
            self.chains.reset(release);
            if release {
                self.payload = Default::default();
            } else {
                self.payload.clear();
            }
            return;
        }
        if self.chains.walks_slots() {
            let payload = std::mem::take(&mut self.payload);
            self.chains.reset(release);
            payload.drop_in_slot_order();
            return;
        }
        let order = self.chains.order();
        let payload = std::mem::take(&mut self.payload);
        self.chains.reset(release);
        payload.drop_in_order(order);
    }
}
