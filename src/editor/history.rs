//! Historial genérico de deshacer/rehacer basado en instantáneas.

/// Pila de deshacer/rehacer sin límite de pasos.
#[derive(Debug, Clone)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> History<T> {
    /// Registra el estado previo a una edición; invalida la pila de rehacer.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        self.redo.clear();
    }

    /// Retrocede un paso. Recibe el estado actual (que pasa a rehacer).
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    /// Avanza un paso. Recibe el estado actual (que pasa a deshacer).
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Estados de deshacer y rehacer, para medir memoria.
    pub fn entries(&self) -> impl Iterator<Item = &T> {
        self.undo.iter().chain(self.redo.iter())
    }

    /// Descarta el paso de deshacer más antiguo.
    pub fn drop_oldest(&mut self) -> bool {
        if self.undo.is_empty() {
            return false;
        }
        self.undo.remove(0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_returns_previous_state() {
        let mut history = History::default();
        history.record(1);
        assert_eq!(history.undo(2), Some(1));
    }

    #[test]
    fn redo_returns_state_that_was_undone() {
        let mut history = History::default();
        history.record(1);
        history.undo(2);
        assert_eq!(history.redo(1), Some(2));
    }

    #[test]
    fn undo_on_empty_history_returns_none() {
        let mut history: History<i32> = History::default();
        assert_eq!(history.undo(0), None);
    }

    #[test]
    fn new_edit_clears_redo_stack() {
        let mut history = History::default();
        history.record(1);
        history.undo(2);
        history.record(1);
        assert!(!history.can_redo());
    }

    #[test]
    fn history_is_unbounded() {
        let mut history = History::default();
        for step in 0..10_000 {
            history.record(step);
        }
        assert_eq!(history.entries().count(), 10_000);
    }

    #[test]
    fn multiple_undo_redo_round_trip() {
        let mut history = History::default();
        history.record("a");
        history.record("b");
        let b = history.undo("c");
        let a = history.undo(b.unwrap_or("?"));
        assert_eq!(a, Some("a"));
        let b_again = history.redo(a.unwrap_or("?"));
        assert_eq!(b_again, Some("b"));
    }

    #[test]
    fn drop_oldest_removes_first_undo_entry() {
        let mut history = History::default();
        history.record(1);
        history.record(2);
        history.drop_oldest();
        assert_eq!(history.undo(3), Some(2));
    }
}
