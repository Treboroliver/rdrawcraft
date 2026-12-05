//! RDrawCraft `.eddx` reader: reads `.eddx` (ZIP+XML) and plain XML diagram files into [`rdrawcraft_doc::Document`].
//!
//! This crate sits at layer 3 (beside `vsdx`, `odg`, `native` and `mxfile`), uses `rdrawcraft-container` (layer 0)
//! for bounded ZIP and XML parsing, and `rdrawcraft-doc` (layer 1) for the ShapeSheet model.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod error;
pub mod model;
pub mod parse;
pub mod sniff;

use rdrawcraft_doc::Document;

pub use error::{EddxError, ErrorKind, Limits};
pub use sniff::{Kind, sniff};

/// What reading an `.eddx` file produces.
#[derive(Debug)]
pub struct Read {
    pub doc: Document,
    pub pages: usize,
    pub kind: Kind,
}

/// Reads `.eddx` bytes into a [`Document`] within `limits`.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Read, EddxError> {
    let kind = sniff(bytes).ok_or_else(|| EddxError::not_mine("not an .eddx diagram"))?;
    let parsed = parse::parse_eddx(bytes, limits)?;
    let pages = parsed.pages.len();
    let doc = model::build_document(&parsed, limits)?;
    Ok(Read { doc, pages, kind })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdrawcraft_container::zip::{ArchiveWriter, Method};

    #[test]
    fn reads_zip_eddx_package_with_page_and_shapes() {
        let doc_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<Document Title="Fluxo Teste">
  <Pages>
    <Page ID="1" Name="Inicio" PageWidth="8.5" PageHeight="11"/>
  </Pages>
</Document>"#;
        let page_xml = br##"<?xml version="1.0" encoding="UTF-8"?>
<Page Name="Inicio" PageWidth="8.5" PageHeight="11">
  <Shapes>
    <Shape ID="1" Name="Rectangle">
      <XForm PinX="2.5" PinY="8.0" Width="2.0" Height="1.0"/>
      <Fill FillForegnd="#4A90D9" FillPattern="1"/>
      <Line LineColor="#1B365D" LineWeight="1.5"/>
      <Text>Etapa 1</Text>
    </Shape>
    <Shape ID="2" Name="Diamond">
      <XForm PinX="5.5" PinY="8.0" Width="1.8" Height="1.2"/>
      <Text>Decisao</Text>
    </Shape>
    <Shape ID="3" Type="Connector" BeginConnectedShape="1" EndConnectedShape="2">
      <XForm1D BeginX="3.5" BeginY="8.0" EndX="4.6" EndY="8.0"/>
    </Shape>
  </Shapes>
</Page>"##;
        let mut w = ArchiveWriter::new();
        w.add("document.xml", doc_xml, Method::Deflated).unwrap();
        w.add("pages/page1.xml", page_xml, Method::Deflated).unwrap();
        let bytes = w.finish().unwrap();

        assert_eq!(sniff(&bytes), Some(Kind::Package));
        let out = read(&bytes, &Limits::default()).unwrap();
        assert_eq!(out.pages, 1);
        assert_eq!(out.doc.title.as_ref(), "Fluxo Teste");
        assert_eq!(out.doc.pages.len(), 1);
        let page = out.doc.pages.get(0).unwrap();
        assert_eq!(page.shapes.len(), 3);
        assert_eq!(page.connects.len(), 2);
    }

    #[test]
    fn ignores_non_eddx_zip() {
        let mut w = ArchiveWriter::new();
        w.add("visio/document.xml", b"<VisioDocument/>", Method::Deflated).unwrap();
        let bytes = w.finish().unwrap();
        assert_eq!(sniff(&bytes), None);
    }
}
