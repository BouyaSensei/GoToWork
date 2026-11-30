/// Reading a CV document from disk.
///
/// `.txt` / `.md` are read as-is. `.docx` is a zip: `word/document.xml` carries
/// the text, so paragraph markers become newlines, tab markers become spaces,
/// and the markup is dropped. `.pdf` is read with `pdf-extract` (the text
/// layer). No AI is involved: extraction is deterministic, and the result is
/// what the CV parser, the ATS engine and the slop detector work on.
use std::io::Read;

/// The text of a CV file; the extension decides the reader.
pub fn read_document_text(path: &str) -> Result<String, String> {
    let lower = path.to_lowercase();
    if lower.ends_with(".txt") || lower.ends_with(".md") {
        std::fs::read_to_string(path).map_err(|e| format!("Lecture du fichier impossible : {e}"))
    } else if lower.ends_with(".docx") {
        read_docx(path)
    } else if lower.ends_with(".pdf") {
        let bytes = std::fs::read(path).map_err(|e| format!("Lecture du fichier impossible : {e}"))?;
        pdf_extract::extract_text_from_mem(&bytes).map_err(|e| format!("Extraction PDF impossible : {e}"))
    } else {
        let ext = path.rsplit('.').next().unwrap_or("");
        Err(format!("Type de fichier non supporté « .{ext} » (attendu .pdf, .docx, .txt, .md)"))
    }
}

fn read_docx(path: &str) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Lecture du fichier impossible : {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Archive .docx illisible : {e}"))?;
    let mut idx = None;
    for i in 0..archive.len() {
        let name = archive.by_index(i).map(|e| e.name().to_string()).unwrap_or_default();
        if name == "word/document.xml" {
            idx = Some(i);
            break;
        }
    }
    let idx = idx.ok_or("Archive .docx sans document.xml")?;
    let mut entry = archive.by_index(idx).map_err(|e| format!("Archive .docx illisible : {e}"))?;
    let mut xml = String::new();
    entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    Ok(docx_xml_to_text(&xml))
}

/// Turn `word/document.xml` into text: paragraph boundaries and explicit breaks
/// are lines, tabs are spaces, entities are decoded, the rest of the markup is
/// dropped. Line structure is what the section splitter needs.
pub fn docx_xml_to_text(xml: &str) -> String {
    let chars: Vec<char> = xml.chars().collect();
    let mut text = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '>' {
                j += 1;
            }
            let tag: String = chars[i + 1..j.min(chars.len())].iter().collect();
            let name = tag
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '.'))
                .next()
                .unwrap_or("");
            if name == "w:p" {
                text.push('\n');
            } else if name == "w:br" || name == "w:cr" {
                text.push('\n');
            } else if name == "w:tab" {
                text.push(' ');
            }
            i = j + 1;
            continue;
        }
        let mut run = String::new();
        while i < chars.len() && chars[i] != '<' {
            run.push(chars[i]);
            i += 1;
        }
        text.push_str(&decode_xml_entities(&run));
    }
    text
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#10;", "\n")
        .replace("&#13;", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A .docx paragraph structure becomes lines of text: the parser needs the
    /// line structure to find sections.
    #[test]
    fn docx_paragraphs_become_lines() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Axel Pierre</w:t></w:r></w:p><w:p><w:r><w:t>Experience</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Frontend Developer </w:t><w:t>at Acme</w:t></w:r></w:p></w:body></w:document>"#;
        let text = docx_xml_to_text(xml);
        assert!(text.contains("Axel Pierre"), "{text}");
        assert!(text.contains("Experience"), "{text}");
        assert!(text.contains("Frontend Developer at Acme"), "{text}");
    }

    /// Entities are decoded: a French accented CV is read as text, not as markup.
    #[test]
    fn entities_are_decoded() {
        let xml = "<w:p><w:r><w:t>Développeur &amp; Chef d&apos;équipe — Paris</w:t></w:r></w:p>";
        let text = docx_xml_to_text(xml);
        assert!(text.contains("Développeur & Chef d'équipe — Paris"), "{text}");
    }

    /// An unsupported extension is a clear error, not a crash.
    #[test]
    fn an_unsupported_extension_is_a_clear_error() {
        let err = read_document_text("cv.rtf").unwrap_err();
        assert!(err.contains("non supporté"), "{err}");
    }
}
