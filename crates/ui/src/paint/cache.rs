//! Bounded storage for render resources. Reads are O(1), sorting is confined
//! to evictions. Trim in batches to avoid rescanning on every scroll event.
use std::collections::HashMap;

struct Entry<T> {
    item: T,
    bytes: usize,
    last_use: u64,
}

pub struct RenderCache<T> {
    entries: HashMap<u64, Entry<T>>,
    bytes: usize,
    limit: usize,
    max_entries: usize,
    clock: u64,
}

impl<T> RenderCache<T> {
    pub fn new(limit: usize, max_entries: usize) -> Self {
        Self { entries: HashMap::new(), bytes: 0, limit, max_entries, clock: 0 }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    pub fn get(&mut self, key: u64) -> Option<&T> {
        let entry = self.entries.get_mut(&key)?;
        self.clock += 1;
        entry.last_use = self.clock;
        Some(&entry.item)
    }

    pub fn insert(&mut self, key: u64, item: T, bytes: usize) {
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.bytes;
        }
        // A large resource can still be drawn, without evicting the entire working set.
        if bytes > self.limit || self.max_entries == 0 {
            return;
        }
        if self.bytes + bytes > self.limit || self.entries.len() >= self.max_entries {
            let mut order: Vec<_> = self.entries.iter().map(|(&k, v)| (v.last_use, k)).collect();
            order.sort_unstable();
            let target = self.limit - self.limit / 8;
            let count = self.max_entries - self.max_entries / 8;
            for (_, k) in order {
                if self.bytes + bytes <= target.max(bytes) && self.entries.len() < count {
                    break;
                }
                self.bytes -= self.entries.remove(&k).unwrap().bytes;
            }
        }
        self.bytes += bytes;
        self.clock += 1;
        self.entries.insert(key, Entry { item, bytes, last_use: self.clock });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_entries_survive_pressure_and_large_items_bypass_storage() {
        let mut cache = RenderCache::new(12, 3);
        cache.insert(1, "a", 3);
        cache.insert(2, "b", 4);
        cache.insert(3, "c", 3);
        assert_eq!(cache.get(1), Some(&"a"));
        cache.insert(4, "d", 5);
        assert!(cache.get(2).is_none());
        assert_eq!(cache.get(1), Some(&"a"));
        assert_eq!(cache.bytes, 11);
        cache.insert(5, "too big", 13);
        assert!(cache.get(5).is_none());
        assert_eq!(cache.bytes, 11);
        cache.insert(1, "replacement", 1);
        assert_eq!(cache.bytes, 9);
        cache.clear();
        assert_eq!(cache.bytes, 0);
        assert!(cache.get(1).is_none());
    }

    #[test]
    fn entry_limit_also_bounds_zero_weight_misses() {
        let mut cache = RenderCache::new(100, 10);
        for n in 0..1000 {
            cache.insert(n, None::<usize>, 0);
            assert!(cache.entries.len() <= 10);
        }
        assert_eq!(cache.get(999), Some(&None));
        assert!(cache.get(0).is_none());
    }
}
