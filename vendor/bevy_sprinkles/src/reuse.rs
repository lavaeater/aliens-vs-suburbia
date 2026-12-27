//! Keep only bindings used by the last frame. Keys identify GPU objects, not
//! asset handles, so hot reload and buffer growth invalidate stale bindings.
use bevy::render::render_resource::BindGroup;
use std::collections::HashMap;
use std::hash::Hash;

pub(crate) struct Bindings<K, V = BindGroup> {
    previous: HashMap<K, V>,
    current: HashMap<K, V>,
}

impl<K, V> Default for Bindings<K, V> {
    fn default() -> Self {
        Self {
            previous: HashMap::new(),
            current: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Copy, V: Clone> Bindings<K, V> {
    pub fn get(&mut self, key: K, create: impl FnOnce() -> V) -> V {
        self.current
            .entry(key)
            .or_insert_with(|| self.previous.remove(&key).unwrap_or_else(create))
            .clone()
    }
    pub fn finish(&mut self) {
        self.previous.clear();
        std::mem::swap(&mut self.previous, &mut self.current);
    }
}

#[test]
fn reuse_live_bindings_and_retire_disappeared_or_replaced_buffers() {
    let mut cache = Bindings::default();
    assert_eq!(cache.get((1, 2), || 10), 10);
    cache.finish();
    assert_eq!(cache.get((1, 2), || 20), 10);
    assert_eq!(cache.get((1, 3), || 30), 30);
    cache.finish();
    cache.finish();
    assert_eq!(cache.get((1, 2), || 40), 40);
}
