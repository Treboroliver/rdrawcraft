//! The part of an import reservation left after the live input. The model and the routing snapshots share allocations. The evaluator's existing
//! byte charges share what these versions leave, including when two readers are alive at once. The model is counted at the engine's recalc and route
//! boundaries and before adoption. Inactive reader-index entries keep their existing cache cap. Route, jump and label work vectors and allocator overhead
//! have no separate charge here. These are accounting limits, not a measurement of process memory.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::draw::Problem;
use rdrawcraft_calc::ScratchAllowance;
use rdrawcraft_doc::Document;
use rdrawcraft_sheetxml::model::{Released, grown, held_bytes_of};

/// What the read may give its evaluators while the import is being finished.
#[derive(Debug)]
pub(super) struct Room(Mutex<Live>);

#[derive(Debug)]
struct Live {
    limit: u64,
    current: Document,
    snapshots: Vec<Document>,
    /// A fast upper estimate of the live versions. Only a count of distinct allocations can refuse a charge.
    model: u64,
    exact: bool,
    scratch: u64,
    refused: bool,
    #[cfg(test)]
    measured: Option<Peaks>,
}

/// Optional independent whole-model counts on the small import fixture. The production path uses changed chunks.
#[cfg(test)]
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Peaks {
    pub values: u64,
    pub routing: u64,
    pub routing_scratch: u64,
}

/// A proposed additional hold and what it would leave for all live model versions. Neither an overflowing sum nor a short allowance fits.
fn scratch_room(limit: u64, held: u64, additional: u64) -> Option<(u64, u64)> {
    let scratch = held.checked_add(additional)?;
    Some((scratch, limit.checked_sub(scratch)?))
}

impl Live {
    fn admitted_scratch(&mut self, additional: u64) -> Option<u64> {
        let (scratch, model_limit) = scratch_room(self.limit, self.scratch, additional)?;
        #[cfg(test)]
        if let Some(peaks) = &mut self.measured {
            let exact = held_bytes_of(self.snapshots.iter().chain([&self.current]), u64::MAX);
            assert!(self.model >= exact, "model estimate {} below the distinct live allocations {exact}", self.model);
            if self.snapshots.is_empty() {
                peaks.values = peaks.values.max(exact + scratch);
            } else if exact + scratch > peaks.routing {
                peaks.routing = exact + scratch;
                peaks.routing_scratch = scratch;
            }
        }
        if self.model > model_limit && !self.exact {
            self.model = held_bytes_of(self.snapshots.iter().chain([&self.current]), u64::MAX);
            self.exact = true;
        }
        (self.model <= model_limit).then_some(scratch)
    }

    /// Follow the changed chunks. The fast path never walks the unchanged parts of a large drawing for each page or each route.
    fn observe(&mut self, doc: &Document) {
        let old = std::mem::replace(&mut self.current, doc.clone());
        let added = grown(&old, doc, u64::MAX).bytes;
        let freed = Released::new().release(&old).bytes;
        drop(old);
        self.model = self.model.saturating_sub(freed).saturating_add(added);
        self.exact &= added == 0 && freed == 0;
        if self.admitted_scratch(0).is_none() {
            self.refused = true;
        }
    }
}

impl Room {
    pub(super) fn new(doc: &Document, limit: u64) -> Option<Arc<Self>> {
        let model = held_bytes_of([doc], limit);
        (model <= limit).then(|| {
            Arc::new(Self(Mutex::new(Live {
                limit,
                current: doc.clone(),
                snapshots: Vec::new(),
                model,
                exact: true,
                scratch: 0,
                refused: false,
                #[cfg(test)]
                measured: None,
            })))
        })
    }

    fn lock(&self) -> MutexGuard<'_, Live> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn enter<T>(self: &Arc<Self>, run: impl FnOnce() -> T) -> T {
        struct Restore(Option<Arc<Room>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.with(|slot| *slot.borrow_mut() = self.0.take());
            }
        }
        let _restore = Restore(CURRENT.with(|slot| slot.replace(Some(Arc::clone(self)))));
        rdrawcraft_calc::with_scratch_allowance(self.clone(), run)
    }

    pub(super) fn accepted(&self, doc: &Document) -> bool {
        let mut live = self.lock();
        live.observe(doc);
        !live.refused
    }

    #[cfg(test)]
    pub(super) fn measure(doc: &mut Document, report: &rdrawcraft_mxfile::Report) -> (super::Finished, Peaks) {
        let room = Self::new(doc, u64::MAX).unwrap();
        room.lock().measured = Some(Peaks::default());
        let finished = room.enter(|| super::finish(doc, report));
        assert!(room.accepted(doc));
        let live = room.lock();
        assert_eq!(live.scratch, 0);
        (finished, live.measured.unwrap())
    }
}

impl ScratchAllowance for Room {
    fn try_hold(&self, bytes: u64) -> bool {
        let mut live = self.lock();
        if let Some(next) = live.admitted_scratch(bytes) {
            live.scratch = next;
            true
        } else {
            live.refused = true;
            false
        }
    }

    fn release(&self, bytes: u64) {
        let mut live = self.lock();
        live.scratch = live.scratch.saturating_sub(bytes);
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Room>>> = const { RefCell::new(None) };
}

/// A model change precedes another evaluation. Outside an import this does no accounting.
pub(crate) fn observe(doc: &Document) -> Result<(), Problem> {
    CURRENT.with_borrow(|room| {
        if let Some(room) = room {
            let mut live = room.lock();
            live.observe(doc);
            if live.refused {
                return Err(Problem::failed("there is not enough memory to finish the drawing"));
            }
        }
        Ok(())
    })
}

/// The route keeps this prior version alive until its guard is dropped. Register its allocations once even when nested routes share them.
pub(crate) struct Snapshot(Arc<Room>);

pub(crate) fn snapshot(doc: &Document) -> Option<Snapshot> {
    CURRENT.with_borrow(|room| {
        let room = room.as_ref()?;
        let mut live = room.lock();
        let added = grown(&live.current, doc, u64::MAX).bytes;
        live.model = live.model.saturating_add(added);
        live.exact &= added == 0;
        live.snapshots.push(doc.clone());
        if live.admitted_scratch(0).is_none() {
            live.refused = true;
        }
        Some(Snapshot(Arc::clone(room)))
    })
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let mut live = self.0.lock();
        if let Some(doc) = live.snapshots.pop() {
            live.model = live.model.saturating_sub(Released::new().release(&doc).bytes);
            // The routing function may still own a reference to this version as the guard is dropped.
            live.exact = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdrawcraft_doc::Shape;

    #[test]
    fn a_scratch_claim_never_wraps_or_exceeds_the_import_allowance() {
        assert_eq!(scratch_room(0, 0, 0), Some((0, 0)));
        assert_eq!(scratch_room(9, 5, 4), Some((9, 0)));
        assert_eq!(scratch_room(8, 5, 4), None);
        assert_eq!(scratch_room(u64::MAX, u64::MAX - 1, 1), Some((u64::MAX, 0)));
        assert_eq!(scratch_room(u64::MAX, u64::MAX, 1), None);
    }

    #[test]
    fn a_route_snapshot_pays_only_for_allocations_distinct_from_the_current_model() {
        let original = Document::new_blank();
        let mut changed = original.clone();
        crate::draw::page_mut(&mut changed, 1).unwrap().push_shape(Arc::new(Shape::new(3)));
        let both = held_bytes_of([&original, &changed], u64::MAX);
        let only_changed = held_bytes_of([&changed], u64::MAX);
        assert!(both > only_changed);
        let room = Room::new(&original, both + 8).unwrap();
        room.enter(|| {
            let before = snapshot(&original);
            let nested = snapshot(&original);
            observe(&changed).unwrap();
            assert!(room.try_hold(8));
            assert!(!room.try_hold(1));
            drop(nested);
            assert!(!room.try_hold(1), "the original version is still in use");
            drop(before);
            assert!(room.try_hold(both - only_changed), "the old version's allocations are available");
            assert!(!room.try_hold(1));
            room.release(8 + both - only_changed);
            assert!(room.try_hold(1), "a failed charge consumed nothing");
            room.release(1);
        });
        assert!(!room.accepted(&changed), "a hard shortfall refuses this import even after its transient scratch is released");
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::scratch_room;

    /// Only the arithmetic used before model accounting in Live::admitted_scratch.
    #[kani::proof]
    fn import_scratch_room_requires_the_combined_hold_to_fit() {
        let (limit, held, additional): (u64, u64, u64) = kani::any();
        let combined = u128::from(held) + u128::from(additional);
        let max = u128::from(limit);
        let result = scratch_room(limit, held, additional);
        if combined <= max {
            let (scratch, remaining) = result.unwrap();
            assert_eq!(u128::from(scratch), combined);
            assert_eq!(u128::from(remaining), max - combined);
        } else {
            assert!(result.is_none());
        }
        kani::cover!((limit == 0) & (combined == 0), "zero limit and zero holds");
        kani::cover!((held > 0) & (additional > 0) & (combined == max), "nonempty exact fit");
        kani::cover!((combined == max + 1) & (combined <= u128::from(u64::MAX)), "one byte short without overflow");
        kani::cover!((limit == u64::MAX) & (combined > max), "overflow even at the maximum limit");
        kani::cover!((held > limit) & (additional == 0), "previous hold already over limit");
        kani::cover!((additional > 0) & (combined < max), "positive headroom");
    }
}
