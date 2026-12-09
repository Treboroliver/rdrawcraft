//! Sniffing `.eddx` (ZIP+XML) and plain XML diagram files by their bytes.

use rdrawcraft_container::{Limits, Work, zip::Archive};

/// How an `.eddx` file is packaged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Standard `.eddx` ZIP package (`document.xml` and/or `pages/page*.xml`).
    Package,
    /// Uncompressed XML diagram (`<Document` / `<Edraw` root).
    PlainXml,
}

const SNIFF_LIMIT: usize = 64 * 1024;

/// Returns `Some(Kind)` if `bytes` looks like an `.eddx` diagram file (and not VSDX or ODG).
pub fn sniff(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let limits = Limits::default();
        let Ok(archive) = Archive::read(bytes, &limits) else {
            return None;
        };
        let mut has_eddx_doc = false;
        let mut has_eddx_pages = false;
        let mut has_visio_or_odf = false;
        for entry in archive.entries() {
            let lower = entry.name.to_ascii_lowercase();
            if lower == "visio/document.xml" || lower == "mimetype" || lower == "content.xml" {
                has_visio_or_odf = true;
                break;
            }
            if lower == "document.xml" {
                has_eddx_doc = true;
            } else if (lower.starts_with("pages/") || lower.starts_with("page")) && lower.ends_with(".xml") {
                has_eddx_pages = true;
            }
        }
        if !has_visio_or_odf && (has_eddx_doc || has_eddx_pages) {
            return Some(Kind::Package);
        }
        return None;
    }

    // Plain XML variant (e.g. legacy `.edx` or unpacked `<Document>`).
    let head_len = bytes.len().min(SNIFF_LIMIT);
    let head = bytes.get(..head_len)?;
    let text = std::str::from_utf8(head).ok()?;
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let after_decl = if let Some(rest) = trimmed.strip_prefix("<?xml") {
        let end = rest.find("?>")?;
        rest.get(end + 2..)?.trim_start()
    } else {
        trimmed
    };
    if after_decl.starts_with("<Document") || after_decl.starts_with("<Edraw") {
        let mut work = Work::default();
        let _ = &mut work;
        return Some(Kind::PlainXml);
    }
    None
}
