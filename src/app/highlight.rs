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
    "boolean",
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

pub fn parse_ansi(raw_line: &str) -> (String, Vec<Span>) {
    let default_color = Color::Rgb {
        r: 212,
        g: 212,
        b: 212,
    };
    let mut clean = String::with_capacity(raw_line.len());
    let mut spans: Vec<Span> = Vec::new();
    let mut current_color = default_color;
    let mut chars = raw_line.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next(); // consomme '['
            let mut params = String::new();
            while let Some(&c) = chars.peek() {
                chars.next();
                if c.is_ascii_alphabetic() {
                    if c == 'm' {
                        current_color = apply_sgr(&params, current_color, default_color);
                    }
                    break;
                }
                params.push(c);
            }
        } else {
            let start = clean.len();
            clean.push(ch);
            let end = clean.len();
            if let Some(last) = spans.last_mut()
                && last.color == current_color
                && last.range.end == start
            {
                last.range.end = end;
            } else {
                spans.push(Span {
                    range: start..end,
                    color: current_color,
                });
            }
        }
    }

    (clean, spans)
}

fn apply_sgr(params: &str, current: Color, default_color: Color) -> Color {
    if params.is_empty() {
        return default_color;
    }
    let codes: Vec<u8> = params
        .split(';')
        .filter_map(|p| p.parse::<u8>().ok())
        .collect();
    let mut color = current;
    let mut i = 0;
    while i < codes.len() {
        match codes[i] {
            0 | 39 => color = default_color,
            30 => color = Color::Black,
            31 | 91 => color = Color::Red,
            32 | 92 => color = Color::Green,
            33 | 93 => color = Color::Yellow,
            34 | 94 => color = Color::Blue,
            35 | 95 => color = Color::Magenta,
            36 | 96 => color = Color::Cyan,
            37 | 97 => color = Color::White,
            90 => color = Color::DarkGrey,
            38 if codes.get(i + 1) == Some(&5) => {
                if let Some(&idx) = codes.get(i + 2) {
                    color = Color::AnsiValue(idx);
                    i += 2;
                }
            }
            38 if codes.get(i + 1) == Some(&2) => {
                if let (Some(&r), Some(&g), Some(&b)) =
                    (codes.get(i + 2), codes.get(i + 3), codes.get(i + 4))
                {
                    color = Color::Rgb { r, g, b };
                    i += 4;
                }
            }
            _ => {}
        }
        i += 1;
    }
    color
}

fn color(index: usize) -> Color {
    let (r, g, b) = match CAPTURES[index] {
        "comment" => (106, 153, 85),
        "string" => (206, 145, 120),
        "escape" => (215, 186, 125),
        "keyword" | "conditional" | "repeat" | "include" | "exception" => (197, 134, 192),
        "function" => (220, 220, 170),
        "type" | "constructor" => (78, 201, 176),
        "number" | "constant" | "boolean" => (181, 206, 168),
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
        "json" => (
            tree_sitter_json::LANGUAGE.into(),
            format!(
                "{}\n(pair key: (string) @property)",
                tree_sitter_json::HIGHLIGHTS_QUERY
            ),
        ),
        "yaml" | "yml" => (
            tree_sitter_yaml::LANGUAGE.into(),
            tree_sitter_yaml::HIGHLIGHTS_QUERY.to_owned(),
        ),
        "toml" => (
            tree_sitter_toml_ng::LANGUAGE.into(),
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY.to_owned(),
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
        .highlight(&config, source.as_bytes(), None, None, |_| None)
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
