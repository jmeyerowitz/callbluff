pub mod extract;
pub mod js_ts;
pub mod python;

use crate::model::Language;
use extract::FileSemantics;
use std::path::Path;
use tree_sitter::Parser;

pub fn detect_language(path: &str) -> Language {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    match ext.as_deref() {
        Some("ts") | Some("mts") | Some("cts") => Language::TypeScript,
        Some("tsx") => Language::Tsx,
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => Language::JavaScript,
        Some("py") => Language::Python,
        _ => Language::Other,
    }
}

pub fn is_test_file(path: &str) -> bool {
    let norm = path.replace('\\', "/").to_ascii_lowercase();
    let filename = Path::new(&norm)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("");

    filename.contains(".test.")
        || filename.contains(".spec.")
        || filename.starts_with("test_")
        || filename.ends_with("_test.py")
        || norm.contains("/__tests__/")
        || norm.starts_with("__tests__/")
        || norm.contains("/tests/")
        || norm.starts_with("tests/")
        || norm.contains("/test/")
        || norm.starts_with("test/")
}

pub fn parse_file(lang: Language, source: &str, is_test: bool) -> Option<FileSemantics> {
    let mut parser = Parser::new();
    let ts_lang: tree_sitter::Language = match lang {
        Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Language::Python => tree_sitter_python::LANGUAGE.into(),
        Language::Other => return None,
    };

    parser.set_language(&ts_lang).ok()?;
    let tree = parser.parse(source, None)?;

    Some(match lang {
        Language::TypeScript | Language::Tsx | Language::JavaScript => {
            js_ts::extract(&tree, source, is_test)
        }
        Language::Python => python::extract(&tree, source, is_test),
        Language::Other => unreachable!(),
    })
}
