//! An automatic style that states an underline with a width or a colour beside it, which no cell reads, is kept with each of its attributes once, so the style written for a shape is XML.
//! A drawing an earlier version kept holds the attribute twice and is written with it once, and a value XML 1.0 cannot hold is still refused. The engine's tests of the same loss are
//! `crates/engine/tests/it/odg_visit_underline.rs`.

use std::sync::Arc;

use rdrawcraft_doc::{Document, RawAttrs, RawElement, RawNode};
use rdrawcraft_odg::{Limits, WriteError, WriteOptions, read, write_with};

use crate::drawing::Drawing;
use crate::visit_styles::{part, source_of, through_codec};

/// The properties of a solid underline with an automatic width and a colour.
const LINE: &str = r##"style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="#c9211e""##;
/// The attributes of [`LINE`], and the paragraph's attribute of the same class (a least line height).
const NAMES: [&str; 4] = ["style:text-underline-style", "style:text-underline-width", "style:text-underline-color", "style:line-height-at-least"];

/// A rectangle with words on the automatic style `grT`, whose paragraph names the automatic style `Plined`, and `auto`, the two styles.
fn lined(auto: &str) -> Drawing {
    let rect = r#"<draw:rect draw:style-name="grT" svg:x="2cm" svg:y="3cm" svg:width="4cm" svg:height="2cm"><text:p text:style-name="Plined">Berth</text:p></draw:rect>"#;
    Drawing::a4().auto(auto).page(rect)
}

fn model(auto: &str) -> Document {
    read(&source_of(&lined(auto)), &Limits::default()).unwrap().0
}

/// The attribute names of each properties element of the kept automatic style `name`.
fn kept(doc: &Document, name: &str) -> Vec<Vec<String>> {
    let odf = &doc.ext.get().expect("the drawing has .odg data").odf;
    let style = odf.styles.iter().find(|s| s.family.starts_with("auto:") && &*s.name == name).unwrap_or_else(|| panic!("no kept style {name}"));
    style
        .element
        .children
        .iter()
        .filter_map(|child| match child {
            RawNode::Element(element) => Some(element.attrs.iter().map(|(key, _)| key.to_owned()).collect()),
            _ => None,
        })
        .collect()
}

/// Each name of [`NAMES`] that a properties element of the style holds, with the times it holds it.
fn times(doc: &Document, name: &str) -> Vec<(&'static str, usize)> {
    let elements = kept(doc, name);
    NAMES
        .iter()
        .filter_map(|wanted| {
            let found = elements.iter().flatten().filter(|held| held.as_str() == *wanted).count();
            (found > 0).then_some((*wanted, found))
        })
        .collect()
}

#[test]
fn the_reader_keeps_each_attribute_of_an_automatic_style_once() {
    let graphic = format!(
        r#"<style:style style:name="grT" style:family="graphic"><style:paragraph-properties style:line-height-at-least="0.6cm"/><style:text-properties {LINE}/></style:style>"#
    );
    let paragraph = format!(r#"<style:style style:name="Plined" style:family="paragraph"><style:text-properties {LINE}/></style:style>"#);
    let doc = model(&format!("{graphic}{paragraph}"));
    let once: Vec<(&str, usize)> = NAMES.iter().map(|n| (*n, 1)).collect();
    assert_eq!(times(&doc, "grT"), once, "graphic: {:?}", kept(&doc, "grT"));
    // A paragraph style keeps no attribute a cell reads (the solid style): the width and the colour alone.
    assert_eq!(times(&doc, "Plined"), once.get(1..3).unwrap(), "paragraph: {:?}", kept(&doc, "Plined"));
}

/// Two properties elements of one name that state one attribute come to one element, which holds it once: the first value.
#[test]
fn an_attribute_that_two_properties_elements_state_is_kept_once() {
    let twice = format!(
        r##"<style:style style:name="grT" style:family="graphic"><style:text-properties {LINE}/><style:text-properties style:text-underline-color="#000000"/></style:style><style:style style:name="Plined" style:family="paragraph"/>"##
    );
    let doc = model(&twice);
    assert_eq!(times(&doc, "grT"), NAMES.get(..3).unwrap().iter().map(|n| (*n, 1)).collect::<Vec<_>>(), "{:?}", kept(&doc, "grT"));
    let written = write_with(&through_codec(&doc), None, &WriteOptions::default()).unwrap_or_else(|e| panic!("refused: {e}"));
    let content = part(&written.bytes, "content.xml");
    assert!(
        content.contains(r##"style:text-underline-color="#c9211e""##) && !content.contains(r##"style:text-underline-color="#000000""##),
        "{content}"
    );
}

/// The kept style `grT` of `doc` with the text properties' attributes replaced by `change` of them.
fn restated(doc: &mut Document, change: impl Fn(Vec<(String, String)>) -> Vec<(String, String)>) {
    let odf = &mut doc.ext.make_mut().odf;
    let style = odf.styles.iter_mut().find(|s| s.family.as_ref() == "auto:graphic" && s.name.as_ref() == "grT").expect("the kept style");
    let element = Arc::make_mut(&mut style.element);
    let properties: Vec<&mut RawElement> = element
        .children
        .iter_mut()
        .filter_map(|child| match child {
            RawNode::Element(e) if &*e.name == "style:text-properties" => Some(e),
            _ => None,
        })
        .collect();
    assert_eq!(properties.len(), 1, "one text properties element");
    for e in properties {
        let pairs = change(e.attrs.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect());
        e.attrs = RawAttrs::from_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }
}

fn graphic_only() -> Document {
    model(&format!(
        r#"<style:style style:name="grT" style:family="graphic"><style:text-properties {LINE}/></style:style><style:style style:name="Plined" style:family="paragraph"/>"#
    ))
}

/// A drawing an earlier version saved holds the width and the colour twice in the style it kept: it is written, with each once.
#[test]
fn a_kept_style_that_an_earlier_version_filled_twice_is_written_with_each_attribute_once() {
    let mut doc = graphic_only();
    restated(&mut doc, |mut pairs| {
        let again: Vec<(String, String)> = pairs.iter().filter(|(k, _)| k.ends_with("-width") || k.ends_with("-color")).cloned().collect();
        assert_eq!(again.len(), 2);
        pairs.extend(again);
        pairs
    });
    let written = write_with(&through_codec(&doc), None, &WriteOptions::default()).unwrap_or_else(|e| panic!("refused: {e}"));
    let content = part(&written.bytes, "content.xml");
    for name in NAMES.iter().take(3) {
        assert_eq!(content.matches(&format!("{name}=")).count(), 1, "{name}: {content}");
    }
}

/// A value XML 1.0 cannot hold in an attribute of a kept style is refused in words, once or twice stated, and nothing is written.
#[test]
fn a_kept_style_value_xml_cannot_hold_is_still_refused() {
    for repeated in [false, true] {
        let mut doc = graphic_only();
        restated(&mut doc, |pairs| {
            let mut pairs: Vec<(String, String)> =
                pairs.into_iter().map(|(k, v)| if k.ends_with("-color") { (k, "a\u{1}b".to_owned()) } else { (k, v) }).collect();
            if repeated {
                let again = pairs.iter().filter(|(k, _)| k.ends_with("-color")).cloned().collect::<Vec<_>>();
                pairs.extend(again);
            }
            pairs
        });
        match write_with(&doc, None, &WriteOptions::default()) {
            Err(WriteError::Unsupported(words)) => assert!(words.contains("XML 1.0 does not allow"), "{words}"),
            Err(other) => panic!("refused, but not in words: {other}"),
            Ok(written) => panic!("written ({} bytes), where it must be refused", written.bytes.len()),
        }
    }
}
