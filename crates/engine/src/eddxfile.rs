//! Opening `.eddx` files: `file.open` reads a file by its bytes, after the `.rdrawcraft`, `.odg` and `.drawio` readers
//! and before the VSDX reader (`cmd/file.rs`), with the reader of the `rdrawcraft-eddx` crate.

use std::path::Path;
use std::sync::Arc;

use rdrawcraft_eddx::{EddxError, ErrorKind, Limits, Read};

use crate::error::{OpenProblem, Result, cannot_open};
use crate::memory::Reservation;
use crate::{Session, shown};

const NAME_ENDS: [&str; 2] = [".eddx", ".edx"];
const NAME_CHARS: usize = 128;

pub(crate) enum Outcome {
    Done(Done),
    NotMine(Vec<u8>),
}

pub(crate) struct Done {
    pub form: &'static str,
    pub pages: usize,
    pub bytes: usize,
}

pub(crate) fn open(s: &mut Session, cmd: &str, path: &str, bytes: Vec<u8>, reservation: &Reservation) -> Result<Outcome> {
    let size = bytes.len();
    let limits = limits_of(reservation, size);
    let read = match rdrawcraft_eddx::read(&bytes, &limits) {
        Ok(read) => read,
        Err(e) if e.kind == ErrorKind::NotMine => return Ok(Outcome::NotMine(bytes)),
        Err(e) => return Err(cannot_open(cmd, problem(&e), e.words)),
    };
    drop(bytes);
    let Read { mut doc, pages, kind } = read;
    let page_ids: Vec<u32> = doc.pages.iter().map(|p| p.id).collect();
    let budget = rdrawcraft_calc::Budget::default();
    for id in page_ids {
        let _ = rdrawcraft_calc::commit_in(&mut doc, &budget, crate::measure::eval_options(), rdrawcraft_calc::Scope::Page(id));
    }
    let file_name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let stem = stem_of(file_name);
    if !stem.is_empty() {
        doc.title = Arc::from(shown(stem, NAME_CHARS));
    }
    s.replace_document(cmd, doc)?;
    let form = match kind {
        rdrawcraft_eddx::Kind::Package => "package",
        rdrawcraft_eddx::Kind::PlainXml => "plain",
    };
    Ok(Outcome::Done(Done { form, pages, bytes: size }))
}

/// Reads an `.eddx` file without a session, for CLI `export` / `convert`.
pub fn read_unattended(bytes: &[u8]) -> std::result::Result<Option<rdrawcraft_doc::Document>, String> {
    if rdrawcraft_eddx::sniff(bytes).is_none() {
        return Ok(None);
    }
    match rdrawcraft_eddx::read(bytes, &Limits::default()) {
        Ok(read) => Ok(Some(read.doc)),
        Err(e) if e.kind == ErrorKind::NotMine => Ok(None),
        Err(e) => Err(e.words),
    }
}

fn stem_of(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    NAME_ENDS
        .iter()
        .find(|end| lower.ends_with(*end))
        .and_then(|end| name.get(..name.len().saturating_sub(end.len())))
        .unwrap_or(name)
}

fn limits_of(reservation: &Reservation, file_bytes: usize) -> Limits {
    let room = reservation.bytes().saturating_sub(u64::try_from(file_bytes).unwrap_or(u64::MAX));
    let cap = usize::try_from(room).unwrap_or(usize::MAX).min(Limits::default().max_model_bytes);
    Limits { max_model_bytes: cap, ..Limits::default() }
}

fn problem(e: &EddxError) -> OpenProblem {
    match e.kind {
        ErrorKind::NotMine => OpenProblem::NotAPackage,
        ErrorKind::Damaged => OpenProblem::Damaged,
        ErrorKind::TooBig => OpenProblem::TooBig,
    }
}
