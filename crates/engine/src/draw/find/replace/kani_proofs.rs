//! Small real part lists admitted by Find/Replace before copying and markup descent.
use std::borrow::Cow;
use std::mem::ManuallyDrop;

use rdrawcraft_doc::{RawAttrs, RawElement};

use super::*;

// These witnesses inspect refusal and the remaining charge. Formatting the human-readable
// diagnostic does not feed back into either. The actual debit, iterator and rewrite still run.
fn diagnostic(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

fn element(children: Vec<RawNode>) -> RawNode {
    RawNode::Element(RawElement { name: Arc::from("e"), attrs: RawAttrs::new(), children })
}

fn text_source(parts: &[TextPart], inherited: bool) -> Source<'_> {
    Source { kind: Kind::Text, row: None, text: Cow::Borrowed("a"), how: How::Text { fields: Vec::new() }, parts, inherited }
}

#[kani::proof]
#[kani::stub(std::fmt::format, diagnostic)]
#[kani::unwind(6)]
fn copy_charge_pays_sibling_slices_before_visiting_them() {
    // Both siblings must be admitted before either can be visited.
    let leaf = || RawNode::Comment(Arc::from("x"));
    let root = element(vec![leaf(), leaf()]);
    let parts = ManuallyDrop::new([TextPart::Chars(Arc::from("a")), TextPart::Raw(root)]);
    let slice = std::mem::size_of_val(&*parts) as u64;
    let node = size_of::<RawNode>() as u64;
    let fits = slice + 3 * node;
    let available: u64 = kani::any();
    kani::assume(available <= fits + 1);
    let mut room = available;
    // These are the three paid iterators that charge_copy opens, in order.
    // Only consuming an iterator increments the observation of this tiny tree.
    let mut observed = 0;
    let result = (|| -> Result<(), Problem> {
        let mut items = charged_items(&mut room, &*parts)?;
        assert!(matches!(items.next(), Some(TextPart::Chars(_))));
        let Some(TextPart::Raw(root)) = items.next() else { panic!("expected a raw root") };
        let mut roots = charged_items(&mut room, std::slice::from_ref(root))?;
        let Some(RawNode::Element(root)) = roots.next() else { panic!("expected an element") };
        observed += 1;
        for child in charged_items(&mut room, &root.children)? {
            assert!(matches!(child, RawNode::Comment(_)));
            observed += 1;
        }
        Ok(())
    })();
    let (paid, visits) = if available < slice {
        (0, 0)
    } else if available < slice + node {
        (slice, 0)
    } else if available < fits {
        (slice + node, 1)
    } else {
        (fits, 3)
    };
    assert_eq!(result.is_ok(), available >= fits);
    assert_eq!(room, available - paid);
    assert_eq!(observed, visits);
    kani::cover!((available == slice - 1) & (visits == 0), "whole part list one byte short");
    kani::cover!((available == slice + node - 1) & (visits == 0), "unpaid root not visited");
    kani::cover!((available == slice + 3 * node - 1) & (visits == 1), "second sibling not paid, neither child visited");
    kani::cover!((available == fits) & (visits == 3), "exact fit visits every node");
}

// plan_place returns this exact one-match slice at exact fit. Exercise the real
// transformation separately, so the planner's error paths do not expand its clone paths.
fn check_rewrite(src: &Source<'_>, matches: &[(usize, usize)]) {
    let copy = ManuallyDrop::new(rewrite_parts(src.parts, matches, "b"));
    let text = match copy.as_slice() {
        [TextPart::Chars(s), TextPart::Cp(1)] if !src.inherited => s,
        [TextPart::Pp(1), TextPart::Chars(s), TextPart::Tp(1)] if src.inherited => s,
        _ => panic!("the admitted copy must retain its markers and run"),
    };
    assert!(matches!(text.as_bytes(), [b'b']));
}

#[kani::proof]
#[kani::unwind(4)]
fn copy_charge_rewrites_the_admitted_owned_and_inherited_matches() {
    let owned = ManuallyDrop::new([TextPart::Chars(Arc::from("a")), TextPart::Cp(1)]);
    let master = ManuallyDrop::new([TextPart::Pp(1), TextPart::Chars(Arc::from("a")), TextPart::Tp(1)]);
    check_rewrite(&text_source(&*owned, false), &[(0, 1)]);
    check_rewrite(&text_source(&*master, true), &[(0, 1)]);
}

#[kani::proof]
#[kani::stub(std::fmt::format, diagnostic)]
#[kani::unwind(4)]
fn copy_charge_actual_walk_refuses_the_first_unpaid_child_list() {
    let root = element(vec![RawNode::Comment(Arc::from("a")), RawNode::Comment(Arc::from("b"))]);
    let parts = ManuallyDrop::new([TextPart::NativeRaw(Box::new(root))]);
    let children = 2 * size_of::<RawNode>() as u64;
    let mut room = std::mem::size_of_val(&*parts) as u64 + size_of::<RawNode>() as u64 + children - 1;
    MARKUP_VISITS.set(0);
    assert!(charge_copy(&mut room, &*parts).is_err());
    assert_eq!(room, children - 1);
    assert_eq!(MARKUP_VISITS.get(), 1);
}

#[kani::proof]
#[kani::unwind(5)]
fn copy_charge_field_only_place_leaves_zero_room_untouched() {
    let parts = [TextPart::Fld { ix: 0, text: Arc::from("a") }];
    let mut src = text_source(&parts, kani::any());
    src.how = How::Text { fields: vec![(0, 1)] };
    let mut room = 0;
    MARKUP_VISITS.set(0);
    let (apply, left, _) = plan_place(&src, vec![(0, 1)], "b", &mut room).unwrap();
    assert!(apply.is_empty() && matches!(left.as_slice(), [(0, 1, Why::InField)]));
    assert_eq!(room, 0);
    assert_eq!(MARKUP_VISITS.get(), 0);
    kani::cover!(src.inherited, "an inherited field");
    kani::cover!(!src.inherited, "an owned field");
}

/// Compose the actual plan charge and paid iterators in their production order.
/// Both fixtures contain a matching character run and a boxed leaf without children.
fn admit_leaf_place(src: &Source<'_>, room: &mut u64) -> Result<(), Problem> {
    charge_bytes(room, bound_of(src, 1, "b"))?;
    let mut parts = charged_items(room, src.parts)?;
    let leaf = match (parts.next(), parts.next()) {
        (Some(TextPart::Chars(_)), Some(TextPart::NativeRaw(node))) if !src.inherited => node,
        (Some(TextPart::OdfRaw(node)), Some(TextPart::Chars(_))) if src.inherited => node,
        _ => panic!("unexpected fixture"),
    };
    let mut roots = charged_items(room, std::slice::from_ref(leaf.as_ref()))?;
    assert!(matches!(roots.next(), Some(RawNode::Text(_) | RawNode::Comment(_))));
    Ok(())
}

#[kani::proof]
#[kani::stub(std::fmt::format, diagnostic)]
#[kani::unwind(4)]
fn copy_charge_two_leaf_places_share_their_actual_allowance() {
    let owned = ManuallyDrop::new([TextPart::Chars(Arc::from("a")), TextPart::NativeRaw(Box::new(RawNode::Comment(Arc::from("x"))))]);
    let inherited = ManuallyDrop::new([TextPart::OdfRaw(Box::new(RawNode::Text(Arc::from("y")))), TextPart::Chars(Arc::from("a"))]);
    let first = text_source(&*owned, false);
    let second = text_source(&*inherited, true);
    let node = size_of::<RawNode>() as u64;
    let cost = |src: &Source<'_>| 2 + PLACE_BYTES + MATCH_BYTES + std::mem::size_of_val(src.parts) as u64 + node;
    let short: bool = kani::any();
    let mut room = cost(&first) + cost(&second) - u64::from(short);
    assert!(admit_leaf_place(&first, &mut room).is_ok());
    assert_eq!(room, cost(&second) - u64::from(short));
    let accepted = admit_leaf_place(&second, &mut room).is_ok();
    assert_eq!(accepted, !short);
    assert_eq!(room, if short { node - 1 } else { 0 });
    kani::cover!(accepted, "both places admitted at exact fit");
    kani::cover!(!accepted, "second boxed root one byte short");
}
