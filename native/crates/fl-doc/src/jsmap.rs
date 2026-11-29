//! A map that remembers insertion order the way JavaScript's `Map` does: setting a key that is already there keeps its
//! place, deleting one and setting it again puts it at the end. A plain list, because the registries hold hundreds of
//! entries at most and are written to rarely.

#[derive(Debug, Clone)]
pub struct JsMap<T> {
    items: Vec<(String, T)>,
}

impl<T> Default for JsMap<T> {
    fn default() -> Self {
        JsMap { items: Vec::new() }
    }
}

impl<T> JsMap<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.items.iter().any(|(k, _)| k == key)
    }

    /// Replaces in place when the key is there, else adds at the end.
    pub fn set(&mut self, key: &str, value: T) {
        match self.items.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.items.push((key.to_string(), value)),
        }
    }

    pub fn delete(&mut self, key: &str) -> bool {
        match self.items.iter().position(|(k, _)| k == key) {
            Some(i) => {
                self.items.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|(k, _)| k.as_str())
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.items.iter().map(|(_, v)| v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.items.iter().map(|(k, v)| (k.as_str(), v))
    }
}
