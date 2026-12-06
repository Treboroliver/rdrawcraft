//! The door sweep of the draw.io reader: deterministic hostile files in every `cargo test` run, each on a thread of its own with a wall-clock budget.
//!
//! Three seeds are built in code by the testkit's encoder (a plain page, a compressed page and a file of two pages: vertices, an edge with a point, a container and a label of HTML).
//! Every class of the testkit's catalogue that needs no package is applied (see `vsdx`'s `door.rs` for the list): bytes flipped, overwritten, cut and spliced; XML with a flood of
//! attributes, copies, entity references, numbers past every range, text that is no number, loops of `parent`, `source` and `target`, and a chain of cells that are each in the one
//! before. The engine opens draw.io files, so the door is the engine's: a mutant is opened by `file.open`, by what its bytes say, which reads it, works every page out and
//! routes the connectors, and one that gets in has its first page drawn, a shape moved, the saves made and the opens of what they wrote (`rdrawcraft_testkit::door::engine_door`).
//!
//! Before the engine meets a mutant the reader reads it on its own and is held to its own meter, whether it reads or refuses: the work it counted (`ReadWork::total`, the sum of the units
//! each loop charges before it runs) is within `Limits::max_read_work`.
//!
//! `RDRAWCRAFT_DOOR_CASES=5000` looks further; `RDRAWCRAFT_DOOR_CASE=17 RDRAWCRAFT_DOOR_DUMP=1` replays one case and keeps its file. `docs/development.md`, "Hostile-file sweeps".

use std::sync::Arc;

use rdrawcraft_mxfile::{Limits, ReadWork, read_counted};
use rdrawcraft_testkit::door::{Config, Door, engine_door, seeds, sweep};

/// The cases a run makes for the format when the environment says nothing.
const CASES: usize = 300;

/// The reader's own meter on a read of `bytes`: the work it counted is within the limit, whether it read or refused.
fn held_to_its_work(bytes: &[u8]) {
    let limits = Limits::default();
    let mut work = ReadWork::default();
    // The read's result is the engine's to judge below; the meter is what is held here.
    let _ = read_counted(bytes, &limits, &mut work);
    assert!(work.total() <= limits.max_read_work, "{} steps of work against a limit of {}", work.total(), limits.max_read_work);
}

fn door() -> Door {
    let pipeline = |bytes: &[u8], extension: &str, case: usize| {
        held_to_its_work(bytes);
        engine_door(bytes, extension, case)
    };
    Door { name: "mxfile", seeds: seeds::drawio(), pipeline: Arc::new(pipeline) }
}

#[test]
fn mutants_of_the_drawio_seeds_end_as_a_read_or_a_refusal_in_words_and_the_ones_that_get_in_go_through_the_rest_of_the_program() {
    let door = door();
    let report = sweep(&door, &Config::from_env(CASES));
    report.assert_clean();
    report.assert_classes(&door.seeds);
    report.assert_door(25, 6);
}
