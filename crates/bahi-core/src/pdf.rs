//! Read a PDF into text rows that the bank parsers accept.

use pdf_oxide::PdfDocument;

#[derive(Debug, PartialEq, Eq)]
pub enum PdfError {
    /// The file has a password and none was given.
    NeedsPassword,
    /// The password given does not open the file.
    WrongPassword,
    Other(String),
}

/// Open the PDF and return its text, one line per visual row. Spans in a row are separated
/// by three spaces when the gap is wide. The caller must not store the password.
pub fn to_text(path: &str, password: Option<&str>) -> Result<String, PdfError> {
    let other = |e: pdf_oxide::error::Error| PdfError::Other(e.to_string());
    let doc = PdfDocument::open(path).map_err(other)?;
    match (doc.page_count(), password) {
        (Ok(_), _) => {}
        (Err(pdf_oxide::error::Error::EncryptedPdf), None) => return Err(PdfError::NeedsPassword),
        (Err(pdf_oxide::error::Error::EncryptedPdf), Some(p)) => {
            if !doc.authenticate(p.as_bytes()).map_err(other)? {
                return Err(PdfError::WrongPassword);
            }
        }
        (Err(e), _) => return Err(other(e)),
    }
    let mut out = String::new();
    for page in 0..doc.page_count().map_err(other)? {
        let mut spans = doc.extract_spans(page).map_err(other)?;
        let cy = |s: &pdf_oxide::layout::TextSpan| s.bbox.y + s.bbox.height / 2.0;
        // PDF y grows upward, so sort high to low to read top to bottom.
        spans.sort_by(|a, b| cy(b).total_cmp(&cy(a)));
        let mut rows: Vec<Vec<_>> = Vec::new();
        let mut row_y = f32::NAN;
        for s in spans {
            if row_y.is_nan() || (cy(&s) - row_y).abs() > 2.0 {
                rows.push(Vec::new());
                row_y = cy(&s);
            }
            rows.last_mut().unwrap().push(s);
        }
        for mut row in rows {
            row.sort_by(|a, b| a.bbox.x.total_cmp(&b.bbox.x));
            let mut end = f32::NAN;
            for s in &row {
                if !end.is_nan() {
                    out.push_str(if s.bbox.x - end > 3.0 { "   " } else { " " });
                }
                out.push_str(s.text.trim());
                end = s.bbox.x + s.bbox.width;
            }
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_other_error() {
        assert!(matches!(
            to_text("/no/such.pdf", None),
            Err(PdfError::Other(_))
        ));
    }

    /// Run: BAHI_PDF=<encrypted pdf> BAHI_PW=<password> cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_encrypted_pdf() {
        let (f, pw) = (
            std::env::var("BAHI_PDF").unwrap(),
            std::env::var("BAHI_PW").unwrap(),
        );
        assert_eq!(to_text(&f, None), Err(PdfError::NeedsPassword));
        assert_eq!(to_text(&f, Some("wrong")), Err(PdfError::WrongPassword));
        let s = crate::hdfc::parse(&to_text(&f, Some(&pw)).unwrap()).unwrap();
        eprintln!("{} rows", s.txns.len());
    }
}
