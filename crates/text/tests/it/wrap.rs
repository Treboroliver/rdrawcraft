//! Wrapping. Every character advances 0.1 inch, spaces included, blocks
//! are 1.2 inches wide with margins 0.1, so the usable width `A` is 1.0.

use rdrawcraft_fonts::synth::SynthFont;
use rdrawcraft_fonts::{Face, FontDb, FontStyle, MatchKind, ShapeParams};
use rdrawcraft_text::{BlockFormat, CharFormat, Laid, ParaFormat, lay_out};

use crate::{cf, close, db, em_db, glyph_count, lay_text, left, line_text, pt, run};

fn tenth() -> CharFormat {
    CharFormat { size: 0.1, ..cf("Em", 0.0) }
}

fn block() -> BlockFormat {
    BlockFormat { left_margin: 0.1, right_margin: 0.1, vertical_align: 0, height: Some(1.0), ..BlockFormat::default() }
}

fn wrap(text: &str) -> Laid {
    lay_text(&em_db(), text, &tenth(), &left(), &block(), Some(1.2))
}

fn texts(text: &str, laid: &Laid) -> Vec<String> {
    laid.lines.iter().map(|l| line_text(text, l)).collect()
}

#[test]
fn wrap_text_wraps_to_the_usable_width_not_the_blocks() {
    let t = "aaaa bbbb cc";
    let laid = wrap(t);
    assert_eq!(laid.lines.len(), 2);
    close(laid.lines[0].width, 0.9);
    assert_eq!(line_text(t, &laid.lines[0]).trim_end(), "aaaa bbbb");
    assert_eq!(line_text(t, &laid.lines[1]), "cc");
    // The same text in the whole 1.2 would fit on one line.
    assert_eq!(lay_text(&em_db(), t, &tenth(), &left(), &BlockFormat::default(), Some(1.2)).lines.len(), 1);
}

#[test]
fn wrap_trailing_spaces_stay_on_the_line_and_do_not_count() {
    let t = "aaaaaaaaaa bbb";
    let laid = wrap(t);
    assert_eq!(laid.lines.len(), 2, "{:?}", texts(t, &laid));
    close(laid.lines[0].width, 1.0);
    assert_eq!(line_text(t, &laid.lines[0]), "aaaaaaaaaa ", "the space stays at the line's end");
    assert_eq!(line_text(t, &laid.lines[1]), "bbb");
    // Counting the space would overflow at 1.1 and break inside the word: no glyph of the space, nor a split word.
    assert_eq!(glyph_count(&laid.lines[0]), 10, "the trailing space is not laid out");
}

/// `text` wrapped in [`block`]'s margins of 0.1 with a usable width `A` of `a`: the block is `a` plus both margins wide.
fn wrap_at(text: &str, a: f64) -> Laid {
    lay_text(&em_db(), text, &tenth(), &left(), &block(), Some(a + 0.2))
}

#[test]
fn wrap_a_line_that_fits_without_its_trailing_space_keeps_its_last_word() {
    // `aaaa bbbb` is 0.9 wide, and 1.0 with the space after it. Every usable width from 0.9 holds it, with the space
    // left at the line's end; below 0.9 only `aaaa` fits. A break that counted the space would move `bbbb` down a word early at every
    // width from 0.9 up to 1.0. At 1.2 the whole text fits.
    let t = "aaaa bbbb cc";
    let cases: [(f64, &[&str], &[f64]); 7] = [
        (0.89, &["aaaa ", "bbbb cc"], &[0.4, 0.7]),
        (0.9, &["aaaa bbbb ", "cc"], &[0.9, 0.2]),
        (0.901, &["aaaa bbbb ", "cc"], &[0.9, 0.2]),
        (0.95, &["aaaa bbbb ", "cc"], &[0.9, 0.2]),
        (0.999, &["aaaa bbbb ", "cc"], &[0.9, 0.2]),
        (1.001, &["aaaa bbbb ", "cc"], &[0.9, 0.2]),
        (1.2, &["aaaa bbbb cc"], &[1.2]),
    ];
    for (a, lines, widths) in cases {
        let laid = wrap_at(t, a);
        assert_eq!(texts(t, &laid), lines.to_vec(), "usable width {a}");
        for (line, w) in laid.lines.iter().zip(widths) {
            // The width leaves the trailing space out, and a left-aligned line starts at the left margin.
            close(line.width, *w);
            close(line.x, 0.1);
        }
        assert!(!laid.overflow, "usable width {a}: no line runs past the margin");
    }
    // Spaces at the break all stay on the line that ends there, none counted, and the next line starts with its word.
    let t = "aaaa bbbb   cc";
    let laid = wrap_at(t, 0.95);
    assert_eq!(texts(t, &laid), vec!["aaaa bbbb   ".to_owned(), "cc".to_owned()]);
    close(laid.lines[0].width, 0.9);
}

/// Ubuntu Light, the bundled face, as the layout finds it: the same on every machine. The name is the family the face gives itself, which
/// the layout finds as that face and not as a stand-in for it.
fn ubuntu_light() -> (FontDb, Face, String) {
    let db = FontDb::bundled();
    let face = db.pick("Ubuntu Light", FontStyle::default());
    let name = face.family().to_owned();
    let found = db.resolve(&name, FontStyle::default());
    assert_eq!(found.kind, MatchKind::Named, "{name} is a face of that name");
    assert_eq!(found.face.id(), face.id(), "{name} is the bundled Ubuntu Light");
    (db, face, name)
}

/// The sum of the shaper's nominal advances of `text` in font units.
fn units(face: &Face, text: &str) -> i64 {
    face.shape(text, &ShapeParams::default()).iter().map(|g| i64::from(g.x_advance)).sum()
}

#[test]
fn wrap_in_a_real_face_breaks_where_its_shaped_advances_say_between_the_two_candidate_breaks() {
    // In a face whose advances are not all one: the bundled Ubuntu Light at 12 pt, margins of 4 pt.
    let (db, face, name) = ubuntu_light();
    let t = "Order received and payment";
    // The advances the shaper gives, recorded: 1,000 units to the em, and a line's width the sum of its words' and spaces' (no kerning).
    let upem = face.units_per_em();
    assert_eq!(upem, 1000.0);
    let words = ["Order", " ", "received", "and", "payment"].map(|w| units(&face, w));
    assert_eq!(words, [2653, 228, 3778, 1661, 3933], "Ubuntu Light's advances");
    assert_eq!(units(&face, t), 2653 + 228 + 3778 + 228 + 1661 + 228 + 3933);
    assert_eq!(units(&face, "Order received"), 6659);
    // At 12 pt, a sixth of an inch to the em: the first line is 6,659 units, 1.109833 inch, and the space after it 0.038 inch.
    let size = pt(12.0);
    let inch = |u: i64| u as f64 / upem * size;
    let first = inch(6659);
    let space = inch(228);
    close(first, 1.109_833_3);
    close(space, 0.038);
    let one = inch(2653);
    let rest = inch(1661 + 228 + 3933);
    let c = cf(&name, 12.0);
    let block = BlockFormat { left_margin: pt(4.0), right_margin: pt(4.0), vertical_align: 0, height: Some(1.0), ..BlockFormat::default() };
    let lay = |a: f64| lay_text(&db, t, &c, &left(), &block, Some(a + pt(8.0)));
    // Just below the first line's width only `Order` fits; from it up past the trailing space `Order received` does, its space hanging.
    for (a, lines, widths) in [
        (first - 1e-4, vec!["Order ", "received and "], vec![one, inch(3778 + 228 + 1661)]),
        (first + 1e-4, vec!["Order received ", "and payment"], vec![first, rest]),
        (first + space / 2.0, vec!["Order received ", "and payment"], vec![first, rest]),
        (first + space - 1e-4, vec!["Order received ", "and payment"], vec![first, rest]),
        (first + space + 1e-4, vec!["Order received ", "and payment"], vec![first, rest]),
    ] {
        let laid = lay(a);
        let got = texts(t, &laid);
        assert_eq!(
            got.iter().take(lines.len()).map(String::as_str).collect::<Vec<_>>(),
            lines,
            "usable width {a} (first line {first}, space {space})"
        );
        for (line, w) in laid.lines.iter().zip(&widths) {
            close(line.width, *w);
            close(line.x, pt(4.0));
        }
    }
}

#[test]
fn wrap_a_word_wider_than_the_line_breaks_inside_itself() {
    let t = "a".repeat(15);
    let laid = wrap(&t);
    assert_eq!(texts(&t, &laid).iter().map(String::len).collect::<Vec<_>>(), vec![10, 5]);
    assert!(laid.lines.iter().all(|l| l.width <= 1.0 + 1e-9), "no line is allowed to overflow to 1.5");
}

#[test]
fn wrap_a_forced_break_is_not_a_paragraph_end() {
    let db = em_db();
    let c = tenth();
    let p = ParaFormat { halign: 0, sp_before: pt(6.0), ..ParaFormat::default() };
    let t = "aa\u{2028}bb\ncc";
    let laid = lay_text(&db, t, &c, &p, &block(), Some(1.2));
    assert_eq!(laid.lines.len(), 3, "{:?}", texts(t, &laid));
    let l = 0.12;
    // 6 pt only above `cc`, and not above the first paragraph's first line nor above `bb` (the same paragraph).
    close(laid.lines[0].baseline - laid.lines[1].baseline, l);
    close(laid.lines[1].baseline - laid.lines[2].baseline, l + pt(6.0));
    assert_eq!(laid.lines[0].paragraph, laid.lines[1].paragraph);
    assert_ne!(laid.lines[1].paragraph, laid.lines[2].paragraph);
    // The mark is never drawn: two letters on each of the first two lines.
    assert_eq!(glyph_count(&laid.lines[0]), 2);
}

#[test]
fn a_forced_break_takes_no_first_line_indent() {
    // Only the first line of the paragraph is indented.
    let db = em_db();
    let p = ParaFormat { halign: 0, ind_first: 0.25, ..ParaFormat::default() };
    let laid = lay_text(&db, "one\u{2028}two\n", &tenth(), &p, &block(), Some(2.0));
    assert_eq!(laid.lines.len(), 2);
    close(laid.lines[0].x - laid.lines[1].x, 0.25);
}

#[test]
fn a_width_that_is_zero_or_negative_puts_one_cluster_on_each_line_and_draws_all_of_it() {
    // Never fail, and never loop for ever.
    for width in [0.0, -1.0, 0.05, -1e9] {
        let t = "abcde";
        let laid = lay_text(&em_db(), t, &tenth(), &left(), &BlockFormat::default(), Some(width));
        assert_eq!(laid.lines.len(), 5, "width {width}");
        assert_eq!(laid.lines.iter().map(glyph_count).sum::<usize>(), 5);
    }
}

#[test]
fn a_width_that_is_not_a_number_is_no_wrapping() {
    for width in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let laid = lay_text(&em_db(), "aaaa bbbb cccc", &tenth(), &left(), &BlockFormat::default(), Some(width));
        assert_eq!(laid.lines.len(), 1, "width {width}");
    }
    assert_eq!(lay_text(&em_db(), "aaaa bbbb cccc", &tenth(), &left(), &BlockFormat::default(), None).lines.len(), 1);
}

#[test]
fn measure_a_width_is_the_sum_of_nominal_advances_and_never_kerned() {
    // A face whose A advances 0.6 em and whose pair AV kerns -0.1 em, V 0.6: at 10 pt `AV` is 12 pt, not 11.
    let mut font = SynthFont::new("Kerning").ascii(500).advance('A', 600).advance('V', 600);
    font.kern = vec![('A', 'V', -100)];
    let laid = lay_text(&db(&[font]), "AV", &cf("Kerning", 10.0), &left(), &BlockFormat::default(), None);
    close(laid.size.width, pt(12.0));
    close(laid.lines[0].width, pt(12.0));
}

#[test]
fn two_runs_in_one_word_do_not_break_between_them() {
    // A format change inside a word is not a break opportunity: Arabic joining and every word depend on it.
    let db = em_db();
    let c = tenth();
    let bold = CharFormat { style: 1, ..c.clone() };
    let runs = [run("aaaa", &c, &left()), run("bbbbbb", &bold, &left()), run(" cc", &c, &left())];
    let laid = lay_out(&runs, &block(), Some(1.2), &db);
    assert_eq!(laid.lines.len(), 2);
    assert_eq!(laid.lines[1].chars, 11..13, "only cc moved down; the word aaaabbbbbb stayed whole");
}

#[test]
fn a_no_break_space_does_not_break_and_a_zero_width_space_may() {
    // Eleven characters, 1.1 inches, with a no-break space in the middle: the space is no place to break, so the line is cut inside a
    // word at the tenth character, and not after the sixth.
    let t = "aaaaaa\u{00A0}bbbb";
    let laid = wrap(t);
    assert_eq!(laid.lines.len(), 2);
    assert_eq!(laid.lines[0].chars, 0..10);
    let t = "aaaaaa\u{200B}bbbbbb";
    let laid = wrap(t);
    assert_eq!(texts(t, &laid), vec!["aaaaaa\u{200B}".to_owned(), "bbbbbb".to_owned()]);
}

#[test]
fn a_soft_hyphen_shows_a_hyphen_only_when_the_line_breaks_there() {
    let t = "aaaaaa\u{00AD}bbbbbb";
    let laid = lay_text(&em_db(), t, &tenth(), &left(), &block(), Some(1.2));
    assert_eq!(laid.lines.len(), 2);
    // Six letters and the hyphen drawn after them.
    assert_eq!(glyph_count(&laid.lines[0]), 7);
    close(laid.lines[0].width, 0.7);
    // No break needed: nothing is drawn for it.
    let short = lay_text(&em_db(), "aa\u{00AD}bb", &tenth(), &left(), &block(), Some(1.2));
    assert_eq!(short.lines.len(), 1);
    assert_eq!(glyph_count(&short.lines[0]), 4);
    close(short.lines[0].width, 0.4);
}
