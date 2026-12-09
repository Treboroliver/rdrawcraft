//! Protection (M-PROTECT): of the behaviour keys (S-R21) five have a place in the model. `movable=0` gives `LockMoveX` and `LockMoveY` 1,
//! `resizable=0` `LockWidth` and `LockHeight`, `rotatable=0` `LockRotate`, `deletable=0` `LockDelete`, `editable=0` `LockTextEdit`, and `locked=1` gives all of them and `LockSelect`.
//! The others (`cloneable`, `bendable`, `foldable`, `connectable` and the rest) are lost. A lock is written only when it is on, so a shape that is free has no protection cell.

use rdrawcraft_doc::Sheet;

use super::kit::{plain, put};
use crate::style::{Key, Style};

/// The lock cells a style asks for, as the names of the cells.
pub(super) fn locks(style: &Style) -> Vec<&'static str> {
    let locked = style.flag(Key::Locked);
    let mut out = Vec::new();
    let on = |key: Key| locked || !style.flag(key);
    if on(Key::Movable) {
        out.extend(["LockMoveX", "LockMoveY"]);
    }
    if on(Key::Resizable) {
        out.extend(["LockWidth", "LockHeight"]);
    }
    if on(Key::Rotatable) {
        out.push("LockRotate");
    }
    if on(Key::Deletable) {
        out.push("LockDelete");
    }
    if on(Key::Editable) {
        out.push("LockTextEdit");
    }
    if locked {
        out.push("LockSelect");
    }
    out
}

/// Writes the lock cells of a shape.
pub(super) fn write(sheet: &mut Sheet, style: &Style) {
    for name in locks(style) {
        put(&mut sheet.cells, name, plain(1.0));
    }
}

#[cfg(test)]
mod tests {
    use crate::Reading;
    use crate::style::{CellKind, StyleCache};

    use super::*;

    fn locks_of(text: &str) -> Vec<&'static str> {
        let limits = crate::Limits::default();
        let mut reading = Reading::new(&limits);
        StyleCache::new().resolve(Some(text), CellKind::Shape, &mut reading).map(|s| locks(&s)).unwrap_or_default()
    }

    #[test]
    fn each_key_has_its_locks_and_a_free_shape_has_none() {
        assert!(locks_of("").is_empty());
        assert_eq!(locks_of("movable=0"), ["LockMoveX", "LockMoveY"]);
        assert_eq!(locks_of("resizable=0;rotatable=0"), ["LockWidth", "LockHeight", "LockRotate"]);
        assert_eq!(locks_of("locked=1").len(), 8);
        assert!(locks_of("cloneable=0;bendable=0").is_empty());
        assert!(locks_of("locked=0").is_empty());
    }
}
