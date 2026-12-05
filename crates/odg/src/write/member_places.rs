//! Stamp the position the native ODF markup actually emitted, after groups, retained transforms and length units have been written.
//! An original package saved without an edit never reaches this pass.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rdrawcraft_doc::Document;

use super::attrs::TagEdit;
use super::scan::{Ask, Fam, PartKind, Scan, Scopes, StyleDef, scan_part_asking};
use super::splice::Splicer;
use super::{Changes, Limits, PartOut, ShapeIndex, Source, WriteError, WriteWork, archive, shapes_by_id, styles};
use crate::ext::member_positions::{ATTR, AXES, Positions, any_formula, controlled};
use crate::index::PageSource;
use crate::read::names::Ns;

/// A writer request names the emitted element as well as the style. A style carrying an ID can have one legitimate owner on each of several pages.
struct Owner {
    source: PageSource,
    ordinal: u32,
    pos: Positions,
}

type Styles = HashMap<Arc<str>, Vec<Owner>>;

fn patches(
    bytes: &[u8],
    flat: bool,
    work: &mut WriteWork,
    limits: &Limits,
    doc: &Document,
    index: &ShapeIndex,
    outs: &[(PartKind, PartOut)],
) -> Result<[Styles; 2], WriteError> {
    let mut styles = [Styles::new(), Styles::new()];
    let mut fresh = HashSet::new();
    for (_, out) in outs {
        work.charge_steps(out.tier2.len())?;
        for (page, ord, carried) in &out.tier2 {
            if any_formula(&carried.cells)
                && let Some(info) = index.page(*page)
            {
                fresh.insert((info.source, *ord));
            }
        }
    }
    let mut selected = fresh.clone();
    work.charge_steps(work.member_group_edits.len())?;
    for (page, group) in std::mem::take(&mut work.member_group_edits) {
        if let Some(info) = index.page(page)
            && let Some(ord) = info.ordinal(group)
        {
            selected.insert((info.source, ord));
        }
    }
    if selected.is_empty() {
        return Ok(styles);
    }
    work.charge_scan(bytes.len(), limits)?;
    work.read_back_bytes = work.read_back_bytes.saturating_add(bytes.len() as u64);
    let share = work.memory_room / 3;
    let read_limits = Limits {
        max_items: limits.max_items.min(usize::try_from(share / super::ITEM_BYTES).unwrap_or(usize::MAX)),
        max_media_bytes: limits.max_media_bytes.min(share),
        max_read_xml_nodes: limits.max_read_xml_nodes.min(usize::try_from(share / crate::index::TREE_NODE_BYTES).unwrap_or(usize::MAX)),
        ..limits.clone()
    };
    let measured = crate::read::member_outputs(bytes, &read_limits, selected).map_err(|e| super::baseline_error(e, &read_limits, limits))?;
    let mut by_page = HashMap::new();
    work.charge_steps(measured.len())?;
    for member in &measured {
        by_page.entry(member.source).or_insert_with(Vec::new).push(member);
    }
    for (at, page) in doc.pages.iter().enumerate() {
        work.charge_steps(1)?;
        let Some(info) = index.page(at) else { continue };
        let Some(members) = by_page.remove(&info.source) else { continue };
        let ordinals = info.ordinal_map();
        work.charge_steps(ordinals.len().saturating_add(members.len().saturating_mul(AXES.len())))?;
        let ids: HashMap<_, _> = ordinals.iter().map(|(id, ord)| (*ord, *id)).collect();
        let owners = shapes_by_id(page, ids.len(), work, limits)?;
        for m in members {
            let Some(owner) = ids.get(&m.ordinal).and_then(|id| owners.get(id)) else { continue };
            let rewritten = fresh.contains(&(m.source, m.ordinal));
            let mut pos = if rewritten { Positions::default() } else { m.written.unwrap_or_default() };
            for ((axis, old), now) in AXES.into_iter().zip(&mut pos.0).zip(m.actual.0) {
                if (rewritten || old.is_some()) && controlled(&owner.sheet.cells, axis) {
                    *old = now;
                }
            }
            if pos.any() && Some(pos) != m.written {
                let slot = usize::from(!flat && m.styles_part);
                if let Some(part) = styles.get_mut(slot) {
                    let owners = part.entry(Arc::clone(&m.style)).or_default();
                    // Most styles have one owner. Only a shared style needs a growing list.
                    let room = if owners.is_empty() { owners.try_reserve_exact(1) } else { owners.try_reserve(1) };
                    room.map_err(|_| super::too_much_memory(limits))?;
                    owners.push(Owner { source: m.source, ordinal: m.ordinal, pos });
                }
            }
        }
    }
    Ok(styles)
}

/// Set a new or existing record on the original tag or a copy of that tag.
fn put_record(
    bytes: &[u8],
    props: (usize, usize),
    scope: u32,
    scopes: &mut Scopes,
    splice: &mut Splicer<'_>,
    text: &str,
    work: &mut WriteWork,
) -> Result<(), WriteError> {
    let mut tag = TagEdit::new(bytes, props, scope, work)?;
    if let Some(at) = tag.find(scopes, Ns::Rdrawcraft, ATTR, work) {
        tag.set(splice, at, text)
    } else {
        tag.add(splice, scopes, work, Ns::Rdrawcraft, ATTR, text)
    }
}

/// A byte-preserving copy of this automatic style, changing only its name and position record. It will be inserted beside its original, in the same namespace scope.
fn marked_copy(
    bytes: &[u8],
    def: &StyleDef,
    scopes: &mut Scopes,
    name: &str,
    text: &str,
    limits: &Limits,
    work: &mut WriteWork,
) -> Result<String, WriteError> {
    let source = bytes.get(def.lead..def.end).ok_or(WriteError::Mismatch("a member style outside its part"))?;
    let props = def.props.first().copied().flatten().ok_or(WriteError::Mismatch("a member style without graphic properties"))?;
    let local = |(a, b): (usize, usize)| (a.saturating_sub(def.lead), b.saturating_sub(def.lead));
    let mut copy = Splicer::new(source);
    let (a, b) = local(def.name_value);
    let quote = a.checked_sub(1).and_then(|at| source.get(at)).copied().ok_or(WriteError::Mismatch("a member style name without a quote"))?;
    work.charge_attribute(limits)?;
    copy.replace(a, b, super::splice::escape_value(name, quote));
    work.charge_attribute(limits)?;
    put_record(source, local(props.open), props.scope, scopes, &mut copy, text, work)?;
    String::from_utf8(copy.apply(work, limits)?).map_err(|_| WriteError::Mismatch("a member style that is not text"))
}

/// Point exactly this owner at its private copy. Other pages can use the same ID and the same original style.
fn redirect(
    bytes: &[u8],
    scan: &mut Scan,
    owner: &Owner,
    original: &str,
    name: &str,
    splice: &mut Splicer<'_>,
    work: &mut WriteWork,
) -> Result<(), WriteError> {
    let (PageSource::Page(page) | PageSource::MasterPage(page)) = owner.source;
    let shape = scan.pages.get(page).and_then(|p| p.shape(owner.ordinal)).ok_or(WriteError::Mismatch("a member missing from its output page"))?;
    let tag = TagEdit::new(bytes, shape.open, shape.scope, work)?;
    let at = tag
        .find(&mut scan.scopes, Ns::Draw, "style-name", work)
        .filter(|at| tag.read_text(*at) == original)
        .ok_or(WriteError::Mismatch("a member no longer names the style being copied"))?;
    tag.set(splice, at, name)
}

#[derive(Default)]
struct Copies {
    names: Vec<String>,
    held: u64,
}

/// Only a style whose every reference wants the same change can be updated in place. Otherwise keep the original for its other owners and point the
/// changed members at copies. Each distinct record reuses one copy. The style book counts references and allocates names by the same rules as a restyle.
fn stamp_part(
    source: &mut Source<'_, '_>,
    kind: PartKind,
    styles: &Styles,
    added: &mut Copies,
    work: &mut WriteWork,
    limits: &Limits,
) -> Result<Option<Vec<u8>>, WriteError> {
    let flat = source.is_flat();
    let (others, mut commons) = super::other_names(source, kind, limits, work)?;
    let name = if kind == PartKind::Content { "content.xml" } else { "styles.xml" };
    let bytes = source.part(name, work)?.ok_or(WriteError::Mismatch("a member style's part is absent"))?;
    let mut scan = scan_part_asking(&bytes, kind, &Ask { styles: true, ..Ask::default() }, limits, work)?;
    commons.extend(scan.common_styles.iter().map(|d| d.name.clone()));
    let defs = std::mem::take(&mut scan.defs);
    let mut book = styles::StyleBook::build(&bytes, defs, None, (&others, &commons), limits, work)?;
    book.names.avoid(&added.names);
    let mut duplicates = HashSet::new();
    let mut seen = HashSet::new();
    work.charge_steps(book.defs.len().saturating_mul(2))?;
    for def in &book.defs {
        if def.family == Fam::Graphic && styles.contains_key(def.name.as_str()) && !seen.insert(def.name.as_str()) {
            duplicates.insert(def.name.as_str());
        }
    }
    let mut masters = None;
    let mut splice = Splicer::new(&bytes);
    for (i, def) in book.defs.iter().enumerate() {
        let Some(owners) = styles.get(def.name.as_str()) else { continue };
        let Some(first) = owners.first() else { continue };
        if def.family != Fam::Graphic || duplicates.contains(def.name.as_str()) {
            continue;
        }
        let Some(props) = def.props.first().copied().flatten() else { continue };
        work.charge_steps(owners.len())?;
        // The original stays in use. If all references are being rewritten it serves the first cohort; otherwise it keeps its previous data.
        let all = usize::try_from(book.live_refs(i)).ok() == Some(owners.len());
        if all {
            work.charge_attribute(limits)?;
            put_record(&bytes, props.open, props.scope, &mut scan.scopes, &mut splice, &first.pos.text(), work)?;
        }
        let mut copies = HashMap::new();
        let mut items = None;
        for owner in owners {
            if all && owner.pos == first.pos {
                continue;
            }
            let text = owner.pos.text();
            let new = match copies.entry(text) {
                std::collections::hash_map::Entry::Occupied(old) => old.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let count = match items {
                        Some(n) => n,
                        None => {
                            let n = styles::items_in_style(&bytes, def, limits, work)?;
                            items = Some(n);
                            n
                        }
                    };
                    // The new attribute may also need a namespace declaration.
                    work.charge_tree_items(count.saturating_add(2), limits)?;
                    let name = book.names.next(Fam::Graphic);
                    let source_len = def.end.saturating_sub(def.lead) as u64;
                    let what = "memory for copies of shared member styles";
                    work.hold(source_len, what)?;
                    let copy = marked_copy(&bytes, def, &mut scan.scopes, &name, slot.key(), limits, work)?;
                    // The retained style, the growing part and the assembled package live beside the ordinary scratch for one part.
                    let held = source_len.max(copy.capacity() as u64).saturating_add((copy.len() as u64).saturating_mul(4));
                    work.hold(held - source_len, what)?;
                    added.held = added.held.saturating_add(held);
                    work.charge_style_copy(copy.len(), limits)?;
                    splice.insert(def.end, copy);
                    added.names.push(name.clone());
                    slot.insert(name)
                }
            };
            let owner_scan = if flat && matches!(owner.source, PageSource::MasterPage(_)) {
                if masters.is_none() {
                    masters = Some(scan_part_asking(&bytes, PartKind::Styles, &Ask::default(), limits, work)?);
                }
                masters.as_mut().ok_or(WriteError::Mismatch("a flat master page was not scanned"))?
            } else {
                &mut scan
            };
            work.charge_attribute(limits)?;
            redirect(&bytes, owner_scan, owner, &def.name, new, &mut splice, work)?;
        }
    }
    splice.apply_if_changed(work, limits)
}

pub(super) fn stamp(
    bytes: &[u8],
    flat: bool,
    doc: &Document,
    index: &ShapeIndex,
    outs: &[(PartKind, PartOut)],
    limits: &Limits,
    work: &mut WriteWork,
) -> Result<Option<Vec<u8>>, WriteError> {
    if !work.member_positions {
        return Ok(None);
    }
    let mut package = if flat { None } else { Some(crate::package::open(bytes, limits, &mut work.package).map_err(WriteError::Original)?) };
    let beside = package.as_ref().map_or_else(|| super::Beside::flat(bytes, index, 0), |opened| super::Beside::of(bytes, opened, index, 0));
    // Parts, the second archive, and transient lookup tables live beside the output being measured.
    // Each shape can have a measured output, an owner entry, a private style list and the two ID lookups.
    let per_shape = crate::read::cost::slot(size_of::<crate::read::MemberOutput>() + size_of::<Owner>() + size_of::<(Arc<str>, Vec<Owner>)>() + 128);
    let extra =
        beside.file.saturating_mul(2).saturating_add(beside.part.saturating_mul(5)).saturating_add(beside.shapes.saturating_mul(per_shape as u64));
    work.hold(extra, "memory for measuring group member positions")?;
    let [content, styles] = patches(bytes, flat, work, limits, doc, index, outs)?;
    let mut added = Copies::default();
    let result = match package.as_mut() {
        None if content.is_empty() => None,
        None => stamp_part(&mut Source::Flat(bytes), PartKind::Content, &content, &mut added, work, limits)?,
        Some(opened) => {
            let mut changes = Changes::default();
            for (kind, name, marks) in [(PartKind::Content, "content.xml", content), (PartKind::Styles, "styles.xml", styles)] {
                if marks.is_empty() {
                    continue;
                }
                if let Some(stamped) = stamp_part(&mut Source::Package(opened), kind, &marks, &mut added, work, limits)? {
                    changes.replace.insert(name.to_owned(), stamped);
                }
            }
            if changes.replace.is_empty() { None } else { Some(archive::assemble(opened, &changes, limits, work)?) }
        }
    };
    work.release(extra.saturating_add(added.held));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::splice::REFUSE_NEXT_EDIT;

    /// The member position pass sees the newly emitted markup before the file is committed. An unedited marker requires no splice.
    #[test]
    fn a_refused_first_member_position_edit_is_reported_and_can_be_retried() {
        let original = concat!(
            r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
            r#"xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" "#,
            r#"xmlns:dcx="urn:app.rdrawcraft:extension" xmlns:q="urn:example:kept" office:mimetype="application/vnd.oasis.opendocument.graphics" office:version="1.3">"#,
            r#"<office:automatic-styles><style:style style:name="pos" style:family="graphic"><style:graphic-properties q:keep="untouched" dcx:version="1" dcx:id="7" "#,
            r#"dcx:cells="&lt;Sheet>&lt;Cell N=&quot;PinX&quot; F=&quot;Width*2&quot; V=&quot;2&quot; U=&quot;IN&quot;/>&lt;/Sheet>" dcx:member-positions="1 2 - - - - -"/></style:style></office:automatic-styles>"#,
            r#"<office:body><office:drawing><draw:page draw:name="Page1"><draw:g><draw:rect svg:x="1in" svg:y="1in" svg:width="1in" svg:height="1in"/>"#,
            r#"<draw:rect draw:style-name="pos" svg:x="2.5in" svg:y="1in" svg:width="1in" svg:height="1in"/></draw:g></draw:page></office:drawing></office:body></office:document>"#
        );
        let limits = Limits::default();
        let (doc, read) = crate::read(original.as_bytes(), &limits).unwrap();
        let group = doc.pages.get(0).unwrap().shapes.get(0).unwrap();
        let measure = |xml: &str| {
            let mut work = WriteWork { member_positions: true, ..WriteWork::default() };
            work.member_group_edits.insert((0, group.id));
            stamp(xml.as_bytes(), true, &doc, &read.index, &[], &limits, &mut work)
        };

        // Moving only the group's left edge changes the other member's relative X from 2 to 1.5 inches.
        let changed = original.replace(r#"svg:x="1in""#, r#"svg:x="1.5in""#);
        REFUSE_NEXT_EDIT.set(true);
        assert!(measure(original).unwrap().is_none());
        assert!(REFUSE_NEXT_EDIT.get(), "the unchanged drawing requested no edit");
        let refused = measure(&changed);
        assert!(!REFUSE_NEXT_EDIT.replace(false), "the changed drawing attempted the edit");
        assert!(matches!(refused, Err(WriteError::Limit { what: "memory for the edits to a part", max: 0 })), "{refused:?}");

        let expected = changed.replace("1 2 - - - - -", "1 1.5e0 - - - - -");
        assert_eq!(measure(&changed).unwrap().unwrap(), expected.as_bytes());
        assert!(measure(&expected).unwrap().is_none());
    }
}
