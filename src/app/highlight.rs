use crossterm::style::Color;
use std::{ops::Range, path::Path};
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

const CAPTURES: &[&str] = &[
    "comment",
    "string",
    "escape",
    "keyword",
    "conditional",
    "repeat",
    "include",
    "exception",
    "function",
    "type",
    "constructor",
    "number",
    "constant",
    "variable",
    "property",
    "operator",
    "punctuation",
    "attribute",
    "tag",
];

const D_HIGHLIGHTS: &str = r#"
(comment) @comment
(string_literal) @string
(char_literal) @string
[(int_literal) (float_literal)] @number
[(true) (false) (null)] @constant
(type) @type
(function_declaration (identifier) @function)
(class_declaration (identifier) @type)
(struct_declaration (identifier) @type)
[(module) (import) (class) (struct) (if) (else) (return) (while) (for)
 (foreach) (auto) (immutable) (const) (public) (private) (static) (enum)] @keyword
"#;

#[derive(Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub color: Color,
}

fn color(index: usize) -> Color {
    let (r, g, b) = match CAPTURES[index] {
        "comment" => (106, 153, 85),
        "string" => (206, 145, 120),
        "escape" => (215, 186, 125),
        "keyword" | "conditional" | "repeat" | "include" | "exception" => (197, 134, 192),
        "function" => (220, 220, 170),
        "type" | "constructor" => (78, 201, 176),
        "number" | "constant" => (181, 206, 168),
        "variable" | "property" => (156, 220, 254),
        "attribute" | "tag" => (86, 156, 214),
        _ => (212, 212, 212),
    };
    Color::Rgb { r, g, b }
}

pub fn parse(path: Option<&Path>, lines: &[String]) -> Result<Option<Vec<Vec<Span>>>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("");
    let extension = if matches!(filename, "Makefile" | "makefile" | "GNUmakefile")
        || matches!(extension, "mk" | "mak")
    {
        "make"
    } else {
        extension
    };
    let (language, query) = match extension {
        "rs" => (
            tree_sitter_rust::LANGUAGE.into(),
            tree_sitter_rust::HIGHLIGHTS_QUERY.to_owned(),
        ),
        "py" | "pyw" => (
            tree_sitter_python::LANGUAGE.into(),
            tree_sitter_python::HIGHLIGHTS_QUERY.to_owned(),
        ),
        "c" | "h" => (
            tree_sitter_c::LANGUAGE.into(),
            tree_sitter_c::HIGHLIGHT_QUERY.to_owned(),
        ),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => (
            tree_sitter_cpp::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY
            ),
        ),
        "sh" | "bash" => (
            tree_sitter_bash::LANGUAGE.into(),
            tree_sitter_bash::HIGHLIGHT_QUERY.to_owned(),
        ),
        "d" => (tree_sitter_d::LANGUAGE.into(), D_HIGHLIGHTS.to_owned()),
        "make" => (
            tree_sitter_make::LANGUAGE.into(),
            tree_sitter_make::HIGHLIGHTS_QUERY.to_owned(),
        ),
        "js" | "mjs" | "cjs" | "jsx" => (
            tree_sitter_javascript::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            ),
        ),
        "ts" | "mts" | "cts" | "tsx" => (
            if extension == "tsx" {
                tree_sitter_typescript::LANGUAGE_TSX.into()
            } else {
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
            },
            format!(
                "{}\n{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                if extension == "tsx" {
                    tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
                } else {
                    ""
                },
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            ),
        ),
        _ => return Ok(None),
    };
    let mut config = HighlightConfiguration::new(language, extension, &query, "", "")
        .map_err(|error| format!("Cannot initialize {extension} highlighting: {error}"))?;
    config.configure(CAPTURES);
    let source = lines.join("\n");
    let mut highlighter = Highlighter::new();
    let events = highlighter
        .highlight(&config, source.as_bytes(), None, |_| None)
        .map_err(|error| format!("Cannot highlight {extension}: {error}"))?;
    let mut result: Vec<Vec<Span>> = (0..lines.len()).map(|_| Vec::new()).collect();
    let mut stack = Vec::new();
    let mut row = 0;
    let mut column = 0;
    for event in events {
        match event.map_err(|error| format!("Cannot highlight {extension}: {error}"))? {
            HighlightEvent::HighlightStart(highlight) => stack.push(color(highlight.0)),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                for part in source[start..end].split_inclusive('\n') {
                    let length = part.trim_end_matches('\n').len();
                    if length > 0 {
                        result[row].push(Span {
                            range: column..column + length,
                            color: stack.last().copied().unwrap_or(Color::Rgb {
                                r: 212,
                                g: 212,
                                b: 212,
                            }),
                        });
                        column += length;
                    }
                    if part.ends_with('\n') {
                        row += 1;
                        column = 0;
                    }
                }
            }
        }
    }
    Ok(Some(result))
}
