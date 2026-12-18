//! Caché LRU acotada por memoria (suma de pesos) y por número de elementos.

use std::collections::VecDeque;
use std::hash::Hash;

/// Caché pequeña: el orden de uso se guarda en un vector (pocas decenas de elementos como máximo).
pub struct ByteLru<K, V> {
    /// Del menos al más recientemente usado.
    entries: VecDeque<(K, V, usize)>,
    max_bytes: usize,
    max_entries: usize,
    bytes: usize,
}

impl<K: Eq + Hash + Clone, V> ByteLru<K, V> {
    pub fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_bytes,
            max_entries: max_entries.max(1),
            bytes: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn contains(&self, key: &K) -> bool {
        self.entries.iter().any(|(k, _, _)| k == key)
    }

    /// Devuelve el valor y lo marca como el más reciente.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let position = self.entries.iter().position(|(k, _, _)| k == key)?;
        let entry = self.entries.remove(position)?;
        self.entries.push_back(entry);
        self.entries.back().map(|(_, value, _)| value)
    }

    /// Mira sin cambiar el orden de uso.
    #[cfg(test)]
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, value, _)| value)
    }

    /// Inserta (o reemplaza) y expulsa los menos usados hasta respetar los límites.
    /// El elemento recién insertado nunca se expulsa, aunque él solo supere el límite.
    pub fn insert(&mut self, key: K, value: V, weight: usize) {
        self.remove(&key);
        self.entries.push_back((key, value, weight));
        self.bytes += weight;
        while self.entries.len() > 1
            && (self.bytes > self.max_bytes || self.entries.len() > self.max_entries)
        {
            if let Some((_, _, evicted)) = self.entries.pop_front() {
                self.bytes -= evicted;
            }
        }
    }

    pub fn remove(&mut self, key: &K) -> Option<V> {
        let position = self.entries.iter().position(|(k, _, _)| k == key)?;
        let (_, value, weight) = self.entries.remove(position)?;
        self.bytes -= weight;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used_when_over_bytes() {
        let mut cache = ByteLru::new(100, 10);
        cache.insert("a", 1, 60);
        cache.insert("b", 2, 30);
        cache.insert("c", 3, 30);
        assert!(!cache.contains(&"a"));
        assert!(cache.contains(&"b") && cache.contains(&"c"));
    }

    #[test]
    fn get_refreshes_the_recency() {
        let mut cache = ByteLru::new(100, 10);
        cache.insert("a", 1, 40);
        cache.insert("b", 2, 40);
        assert_eq!(cache.get(&"a"), Some(&1));
        cache.insert("c", 3, 40);
        assert!(cache.contains(&"a"));
        assert!(!cache.contains(&"b"));
    }

    #[test]
    fn entry_limit_applies_even_with_free_bytes() {
        let mut cache = ByteLru::new(1_000, 2);
        cache.insert(1, "x", 1);
        cache.insert(2, "y", 1);
        cache.insert(3, "z", 1);
        assert_eq!(cache.len(), 2);
        assert!(!cache.contains(&1));
    }

    #[test]
    fn the_newest_entry_survives_even_if_it_exceeds_the_budget() {
        let mut cache = ByteLru::new(10, 4);
        cache.insert("big", 1, 500);
        assert!(cache.contains(&"big"));
        assert_eq!(cache.bytes(), 500);
    }

    #[test]
    fn replacing_a_key_updates_the_byte_count() {
        let mut cache = ByteLru::new(100, 4);
        cache.insert("a", 1, 40);
        cache.insert("a", 2, 10);
        assert_eq!(cache.bytes(), 10);
        assert_eq!(cache.peek(&"a"), Some(&2));
    }

    #[test]
    fn remove_releases_the_bytes() {
        let mut cache = ByteLru::new(100, 4);
        cache.insert("a", 1, 40);
        assert_eq!(cache.remove(&"a"), Some(1));
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.remove(&"a"), None);
    }
}
