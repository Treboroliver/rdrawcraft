//! The finish of an import (the design's 5.2 and 5.3): what the engine does to a drawing the reader made before it becomes the session's, so that it is a drawing the
//! engine edits like one made in RDrawCraft and every cell holds what the evaluator gives.
//!
//! * **Every page is worked out once**, every formula cell of it, as `calc::commit_in` does (the reader writes the formulas and the values it can compute; `TEXTWIDTH(TheText)` is one it
//!   cannot, and is worked out here). The pages share one budget of the evaluator's steps, an edit's ([`Budget::DEFAULT_STEPS`]), which a drawing past it leaves with the values the reader
//!   gave on the pages it did not reach, counted ([`Finished::values_left`]) and said on the card (`drawio_values_not_worked_out`).
//! * **The right-angle connectors the reader lists** (`Report::to_route`: no waypoints, both ends placed) **are routed**, page by page, as `connector.reset` routes a connector: the ends
//!   placed where the engine's rule puts them, the route makes (the router `plan_route` is the one the engine has, and a better one reaches the import the day it is behind
//!   it), and **the cells that read the new routes worked out again** (a label tied to a route by `POINTALONGPATH`, a text that shows a length): they are worked out in the routing's own
//!   finish (`draw::settle`), where every edit that routes needs it, and not here. A connector's own label is put at its anchor along the new route, as the file puts it, and not on the middle
//!   leg. At most [`MAX_ROUTED_PER_EDIT`] connectors are routed for the whole open, **in the order of the file**: the rest keep the route the reader gave them, and the card says how many.
//!
//! **What it costs**: the evaluator's steps (bounded by the budget above, each page's commit charged as it is made) and the routing's (the same budget, as an edit's routing takes it), and
//! one pass over `to_route` that groups it by page, whose length the reader's memory budget bounds. A page whose routing the engine refuses is left as the reader made it, its connectors
//! counted as not routed.

use std::collections::HashMap;

use rdrawcraft_calc::{Budget, Scope, commit_in};
use rdrawcraft_doc::Document;
use rdrawcraft_mxfile::Report;

use crate::calc_index::{InUse, KeptIndex};
use crate::draw::{self, LabelAnchor, MAX_ROUTED_PER_EDIT};

/// What the finish did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Finished {
    /// The connectors that were routed.
    pub routed: u64,
    /// The connectors the reader listed that were not: past the most one open routes, on a page the engine would not route, or for which the router made no route. They keep the reader's.
    pub left_unrouted: u64,
    /// The pages whose values were not all worked out, because the budget of the evaluator's steps was spent: they hold the values the reader gave.
    pub values_left: u32,
    /// The steps of the evaluator the finish took, the recalculation of every page and the routing's.
    pub steps: u64,
}

/// [`finish_within`] with an edit's budget of steps.
pub fn finish(doc: &mut Document, report: &Report) -> Finished {
    finish_within(doc, report, Budget::DEFAULT_STEPS)
}

/// Finishes the drawing `doc` the reader made, which `report` describes, within `steps` of the evaluator (see the module documentation). Never refuses: a page it cannot finish is left as
/// the reader made it, and the answer says so.
pub fn finish_within(doc: &mut Document, report: &Report, steps: u64) -> Finished {
    let mut left = steps;
    let pages: Vec<u32> = doc.pages.iter().map(|page| page.id).collect();
    let mut values_left: u32 = 0;
    let mut spent = false;
    for id in &pages {
        if spent {
            values_left = values_left.saturating_add(1);
            continue;
        }
        let budget = Budget { steps: left, bytes: Budget::DEFAULT_BYTES };
        let done = commit_in(doc, &budget, crate::measure::eval_options(), Scope::Page(*id));
        left = left.saturating_sub(done.stats.steps);
        if super::room::observe(doc).is_err() {
            spent = true;
            break;
        }
        if done.budget_exhausted || done.memory_exhausted {
            spent = true;
            values_left = values_left.saturating_add(1);
        }
    }
    let routed = if spent { 0 } else { route(doc, report, &pages, &mut left) };
    let listed = u64::try_from(report.to_route.len()).unwrap_or(u64::MAX);
    Finished { routed, left_unrouted: listed.saturating_sub(routed), values_left, steps: steps.saturating_sub(left) }
}

/// Routes the connectors of `report.to_route`, a page at a time, at most [`MAX_ROUTED_PER_EDIT`] in all, taking the steps of the routing off `steps`. → how many were routed.
pub(super) fn route(doc: &mut Document, report: &Report, pages: &[u32], steps: &mut u64) -> u64 {
    // Share the cross-page reader index across routing commits. Rebuilding it for each page would repeatedly scan the whole drawing.
    let kept = KeptIndex::default();
    let _index = InUse::enter(&kept);
    let mut tries = MAX_ROUTED_PER_EDIT;
    let mut routed: u64 = 0;
    let mut rest = report.to_route.as_slice();
    // The reader lists them in the order of the file, a page after another: a run of one page is routed together, and a list that was not in that order is only routed in more runs.
    while let Some(first) = rest.first() {
        let run = rest.iter().take_while(|next| next.page == first.page).count().max(1);
        let (group, after) = rest.split_at(run.min(rest.len()));
        rest = after;
        let Some(page) = usize::try_from(first.page).ok().and_then(|at| pages.get(at)) else { continue };
        let take = group.len().min(tries);
        if take == 0 {
            break;
        }
        let tried = group.get(..take).unwrap_or(group);
        let forced: Vec<u32> = tried.iter().map(|next| next.id).collect();
        let anchors: HashMap<u32, LabelAnchor> =
            tried.iter().filter_map(|next| next.label.as_ref().map(|a| (next.id, LabelAnchor { t: a.t, d: a.d, offset: a.offset }))).collect();
        tries = tries.saturating_sub(take);
        // A page the engine will not route is as it was (`route_imported`): its connectors are counted as not routed.
        if let Ok(done) = draw::route_imported(doc, *page, &forced, &anchors, steps) {
            routed = routed.saturating_add(u64::try_from(done.routed).unwrap_or(u64::MAX));
        }
        if super::room::observe(doc).is_err() {
            break;
        }
    }
    routed
}
