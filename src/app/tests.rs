use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[test]
fn directory_grid_paginates_distinct_files_and_reports_skips() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = std::env::temp_dir().join(format!(
        "xwq-grid-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&directory).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        fs::write(directory.join(name), "same contents").unwrap();
    }
    fs::write(directory.join(".hidden"), "hidden").unwrap();
    fs::write(directory.join("binary"), [0xff]).unwrap();
    fs::create_dir(directory.join("subdir")).unwrap();

    let mut app = App::default();
    app.add_workspaces();
    app.open_directory(&directory).unwrap();
    assert_eq!(app.workspaces[0].directory_files.as_ref().unwrap().len(), 5);
    assert_eq!(app.buffers.len(), 5);
    assert_eq!(app.workspaces[0].skipped_files, 1);
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    let names: Vec<_> = views
        .iter()
        .map(|view| &app.buffers[view.get_active_tab_hash().unwrap()].original_name)
        .collect();
    assert_eq!(names, ["a.txt", "c.txt", "b.txt", "d.txt"]);
    assert!(views[0].is_active);

    app.change_directory_page(true);
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    assert_eq!(
        app.buffers[views[0].get_active_tab_hash().unwrap()].original_name,
        "e.txt"
    );
    assert!(views[1..].iter().all(|view| view.tabs.is_empty()));
    app.change_directory_page(true);
    assert_eq!(app.workspaces[0].directory_page, 1);
    app.change_directory_page(false);
    assert_eq!(app.workspaces[0].directory_page, 0);

    for name in [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", ".hidden", "binary",
    ] {
        fs::remove_file(directory.join(name)).unwrap();
    }
    fs::remove_dir(directory.join("subdir")).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn empty_directory_still_has_four_panels() {
    let directory = std::env::temp_dir().join(format!("xwq-empty-test-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let mut app = App::default();
    app.add_workspaces();
    app.open_directory(&directory).unwrap();
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    assert_eq!(views.len(), 4);
    assert!(views.iter().all(|view| view.tabs.is_empty()));
    app.change_directory_page(true);
    assert_eq!(app.workspaces[0].directory_page, 0);
    fs::remove_dir(directory).unwrap();
}

#[test]
fn searches_are_scoped_to_pane_and_file_and_only_active_pane_is_highlighted() {
    let mut app = App::default();
    app.add_workspaces();
    let first = app
        .add_buffer(
            "first".into(),
            None,
            "alpha beta".into(),
            SystemTime::UNIX_EPOCH,
        )
        .unwrap();
    let second = app
        .add_buffer(
            "second".into(),
            None,
            "alpha beta".into(),
            SystemTime::UNIX_EPOCH,
        )
        .unwrap();
    app.previous_tab_action();
    app.active_search_mut().unwrap().query = "alpha".into();
    app.search_next();
    app.split_active_view(SplitDirection::Vertical);
    app.cycle_focus();
    assert!(app.active_search_mut().unwrap().query.is_empty());
    app.active_search_mut().unwrap().query = "beta".into();
    app.search_next();
    app.cycle_focus();
    assert_eq!(app.active_search_mut().unwrap().query, "alpha");

    let mut output = Vec::new();
    app.draw_node(
        &app.workspaces[0].root,
        Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 10,
        },
        &mut output,
    )
    .unwrap();
    let rendered = String::from_utf8(output).unwrap();
    assert_eq!(rendered.matches("\x1b[48;2;153;193;241m").count(), 1);
    assert_eq!(rendered.matches("\x1b[48;5;15m").count(), 0);

    app.next_tab_action();
    assert!(app.active_search_mut().unwrap().query.is_empty());
    app.active_search_mut().unwrap().query = "beta".into();
    app.search_next();
    app.previous_tab_action();
    assert_eq!(app.active_search_mut().unwrap().query, "alpha");

    app.invalidate_search_selections(std::slice::from_ref(&first));
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    assert!(views[0].searches[&first].selection.is_none());
    assert!(views[1].searches[&first].selection.is_none());
    assert!(views[0].searches[&second].selection.is_some());
}

fn sample_grid() -> App {
    let mut app = App::default();
    app.add_workspaces();
    let mut files = Vec::new();
    for name in ["alpha", "bravo", "charlie", "delta"] {
        files.push(
            app.add_buffer(
                name.into(),
                None,
                format!("{name}\nsecond line"),
                SystemTime::UNIX_EPOCH,
            )
            .unwrap(),
        );
    }
    app.workspaces[0].directory_files = Some(files);
    app.update_directory_grid();
    app
}

fn pane_names(app: &App) -> Vec<String> {
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    views
        .iter()
        .map(|view| {
            app.buffers[view.get_active_tab_hash().unwrap()]
                .original_name
                .clone()
        })
        .collect()
}

#[test]
fn rotation_moves_entire_views_and_focus_and_is_reversible() {
    let mut app = sample_grid();
    let original = pane_names(&app);
    let view = App::find_active_view_mut(&mut app.workspaces[0].root).unwrap();
    view.scroll_offset = 1;
    view.current_search_mut().unwrap().query = "second".into();
    assert!(app.rotate_grid(true));
    assert_eq!(pane_names(&app), ["charlie", "delta", "alpha", "bravo"]);
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "alpha"
    );
    assert_eq!(view.scroll_offset, 1);
    assert_eq!(view.current_search().unwrap().query, "second");
    assert!(app.rotate_grid(false));
    assert_eq!(pane_names(&app), original);
    for _ in 0..4 {
        assert!(app.rotate_grid(true));
    }
    assert_eq!(pane_names(&app), original);
    app.toggle_layout();
    assert!(app.rotate_grid(true));
    assert!(app.rotate_grid(false));
    assert_eq!(pane_names(&app), original);
    if let SplitNode::Split { left, .. } = &mut app.workspaces[0].root
        && let SplitNode::Split { ratio, .. } = &mut **left
    {
        *ratio = 0.6;
    }
    assert!(!app.rotate_grid(true));
    assert_eq!(pane_names(&app), original);
    app.split_active_view(SplitDirection::Vertical);
    let before = pane_names(&app);
    assert!(!app.rotate_grid(true));
    assert_eq!(pane_names(&app), before);
}

#[test]
fn zen_displays_only_active_view_and_preserves_grid_and_focus_navigation() {
    let mut app = sample_grid();
    let original = pane_names(&app);
    app.active_search_mut().unwrap().query = "alpha".into();
    app.zen_mode = true;
    let area = Rect {
        x: 0,
        y: 0,
        width: 160,
        height: 12,
    };
    let mut output = Vec::new();
    app.draw_workspace(area, &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("alpha"));
    assert!(!text.contains("bravo"));
    assert!(text.contains("\x1b[1;21H"));
    app.move_focus('l');
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "bravo"
    );
    app.move_focus('j');
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "delta"
    );
    app.move_focus('h');
    app.move_focus('k');
    assert_eq!(app.active_search_mut().unwrap().query, "alpha");
    app.zen_mode = false;
    assert_eq!(pane_names(&app), original);
    let mut output = Vec::new();
    app.draw_workspace(area, &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    for name in original {
        assert!(text.contains(&name));
    }
}

#[test]
fn tree_sitter_highlights_supported_languages_and_preserves_utf8() {
    for (name, source) in [
        ("test.rs", "fn main() { let café = \"salut\"; }"),
        ("test.py", "def hello():\n    return \"salut\""),
        ("test.c", "int main() { return 42; }"),
        ("test.cpp", "class Hello { public: int value; };"),
        ("test.sh", "echo \"salut\""),
        ("test.d", "module test;\nvoid main() { int value = 42; }"),
        ("Makefile", "CC = gcc\nall:\n\t$(CC) main.c"),
        ("makefile", "all:\n\techo hello"),
        ("GNUmakefile", "all:\n\techo hello"),
        ("rules.mk", "CC = gcc\nall:\n\t$(CC) main.c"),
        ("test.js", "function hello() { return \"salut\"; }"),
        ("test.jsx", "const element = <div>hello</div>;"),
        (
            "test.ts",
            "function hello(value: number): string { return \"salut\"; }",
        ),
        ("test.tsx", "const element = <div>hello</div>;"),
    ] {
        let lines: Vec<String> = source.lines().map(str::to_string).collect();
        let highlights = highlight::parse(Some(Path::new(name)), &lines)
            .unwrap()
            .unwrap();
        assert_eq!(highlights.len(), lines.len(), "{name}");
        assert!(
            highlights.iter().flatten().any(|span| span.color
                != Color::Rgb {
                    r: 212,
                    g: 212,
                    b: 212
                }),
            "{name}"
        );
        for (line, spans) in lines.iter().zip(highlights) {
            for span in spans {
                assert!(
                    line.is_char_boundary(span.range.start)
                        && line.is_char_boundary(span.range.end),
                    "{name}"
                );
            }
        }
    }
    assert!(
        highlight::parse(Some(Path::new("notes.txt")), &["text".into()])
            .unwrap()
            .is_none()
    );
}

#[test]
fn data_formats_highlight_keys_values_and_utf8() {
    let property = Color::Rgb {
        r: 156,
        g: 220,
        b: 254,
    };
    let string = Color::Rgb {
        r: 206,
        g: 145,
        b: 120,
    };
    let literal = Color::Rgb {
        r: 181,
        g: 206,
        b: 168,
    };
    for (name, source) in [
        (
            "data.json",
            r#"{"name": "café", "enabled": true, "count": 42}"#,
        ),
        ("data.yaml", "name: \"café\"\nenabled: true\ncount: 42"),
        ("data.yml", "name: \"café\"\nenabled: true\ncount: 42"),
        ("data.toml", "name = \"café\"\nenabled = true\ncount = 42"),
    ] {
        let lines: Vec<String> = source.lines().map(str::to_string).collect();
        let spans = highlight::parse(Some(Path::new(name)), &lines)
            .unwrap()
            .unwrap();
        assert_eq!(spans.len(), lines.len(), "{name}");
        for (token, expected) in [
            ("name", property),
            ("café", string),
            ("true", literal),
            ("42", literal),
        ] {
            let row = lines.iter().position(|line| line.contains(token)).unwrap();
            let start = lines[row].find(token).unwrap();
            let span = spans[row]
                .iter()
                .find(|span| span.range.contains(&start))
                .unwrap();
            assert_eq!(span.color, expected, "{name}: {token}");
        }
        for (line, spans) in lines.iter().zip(spans) {
            for span in spans {
                assert!(line.is_char_boundary(span.range.start), "{name}");
                assert!(line.is_char_boundary(span.range.end), "{name}");
            }
        }
    }
}

#[test]
fn code_search_overlay_retains_syntax_and_horizontal_utf8_slicing() {
    let mut app = App::default();
    app.add_workspaces();
    app.add_buffer(
        "test.rs".into(),
        Some(PathBuf::from("test.rs")),
        "fn café() { let n = 42; }".into(),
        SystemTime::UNIX_EPOCH,
    )
    .unwrap();
    app.active_search_mut().unwrap().query = "café".into();
    app.search_next();
    let view = App::find_active_view_mut(&mut app.workspaces[0].root).unwrap();
    view.scroll_x = 1;
    let mut output = Vec::new();
    app.draw_workspace(
        Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 6,
        },
        &mut output,
    )
    .unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("café"));
    assert!(text.contains("\x1b[48;2;153;193;241m"));
    assert!(text.contains("\x1b[38;2;197;134;192m"));
}

#[test]
fn reload_updates_cached_highlights_and_invalidates_search_selection() {
    let path = std::env::temp_dir().join(format!("xwq-reload-{}.rs", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.write_all(b"fn old() {}\n").unwrap();
    drop(file);
    let mut app = App::default();
    app.add_workspaces();
    let hash = app.add_file(&path).unwrap();
    app.active_search_mut().unwrap().query = "old".into();
    app.search_next();
    assert!(app.active_search_mut().unwrap().selection.is_some());
    fs::write(&path, "// comment\nfn new() {}\n").unwrap();
    app.buffers.get_mut(&hash).unwrap().last_modified = SystemTime::UNIX_EPOCH;
    assert!(app.refresh_buffers());
    let buffer = &app.buffers[&hash];
    assert_eq!(buffer.lines[0], "// comment");
    assert_eq!(
        buffer.highlights.as_ref().unwrap()[0][0].color,
        Color::Rgb {
            r: 106,
            g: 153,
            b: 85
        }
    );
    assert!(app.active_search_mut().unwrap().selection.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn directory_search_finds_across_pages_and_preserves_existing_panes() {
    let mut app = sample_grid();
    let fifth = app
        .add_buffer(
            "Éclair.txt".into(),
            None,
            "hello".into(),
            SystemTime::UNIX_EPOCH,
        )
        .unwrap();
    app.workspaces[0]
        .directory_files
        .as_mut()
        .unwrap()
        .push(fifth);
    app.update_directory_grid();
    assert_eq!(app.matching_directory_files("ÉCL"), [4]);
    assert!(app.matching_directory_files("missing").is_empty());
    app.active_search_mut().unwrap().query = "remember".into();
    app.rotate_grid(true);
    app.open_directory_match(0);
    assert_eq!(app.active_search_mut().unwrap().query, "remember");
    app.open_directory_match(4);
    assert_eq!(app.workspaces[0].directory_page, 1);
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "Éclair.txt"
    );
    app.open_directory_match(0);
    app.close_active_view();
    let mut before = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut before);
    let count = before.len();
    app.open_directory_match(0);
    let mut after = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut after);
    assert_eq!(after.len(), count);
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "alpha"
    );
}

#[test]
fn line_numbers_follow_scrolling_and_diff_alignment() {
    let mut app = App::default();
    app.add_workspaces();
    let lines = (1..=12)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.add_buffer("lines".into(), None, lines, SystemTime::UNIX_EPOCH)
        .unwrap();
    App::find_active_view_mut(&mut app.workspaces[0].root)
        .unwrap()
        .scroll_offset = 10;
    app.show_line_numbers = true;
    let mut output = Vec::new();
    app.draw_workspace(
        Rect {
            x: 0,
            y: 0,
            width: 40,
            height: 4,
        },
        &mut output,
    )
    .unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("11 "));
    assert!(text.contains("12 "));

    let mut app = App::default();
    app.add_workspaces();
    app.add_buffer(
        "left".into(),
        None,
        "first\nold\nlast".into(),
        SystemTime::UNIX_EPOCH,
    )
    .unwrap();
    app.add_buffer(
        "right".into(),
        None,
        "first\nnew\nlast".into(),
        SystemTime::UNIX_EPOCH,
    )
    .unwrap();
    app.previous_tab_action();
    app.split_active_view(SplitDirection::Vertical);
    app.cycle_focus();
    app.next_tab_action();
    app.workspaces[0].is_diff_mode = true;
    app.show_line_numbers = true;
    let mut views = Vec::new();
    App::collect_views(&app.workspaces[0].root, &mut views);
    let strip = Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap();
    for (view, expected) in [(views[0], "old"), (views[1], "new")] {
        let mut output = Vec::new();
        app.draw_node(
            &SplitNode::Leaf(view.clone()),
            Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 8,
            },
            &mut output,
        )
        .unwrap();
        let rendered = String::from_utf8(output).unwrap();
        let text = strip.replace_all(&rendered, "");
        assert!(text.contains("1 first"), "{text}");
        assert!(text.contains(&format!("2 {expected}")), "{text}");
        assert!(text.contains("3 last"), "{text}");
    }
}

#[test]
fn file_search_popup_shows_results_and_empty_state() {
    let mut app = sample_grid();
    app.file_search = Some(FileSearch {
        query: "BR".into(),
        selected: 0,
    });
    let area = Rect {
        x: 0,
        y: 0,
        width: 60,
        height: 8,
    };
    let mut output = Vec::new();
    app.draw_file_search(area, &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.contains("Find file: BR"));
    assert!(text.contains("> bravo"));
    assert!(!text.contains("alpha"));
    app.file_search.as_mut().unwrap().query = "unknown".into();
    let mut output = Vec::new();
    app.draw_file_search(area, &mut output).unwrap();
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("No matching files")
    );
}

#[test]
fn directory_workspaces_preserve_grids_and_failed_open_keeps_current_space() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "xwq-spaces-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        fs::write(first.join(name), "one\ntwo\n").unwrap();
    }
    fs::write(second.join("other.txt"), "another\n").unwrap();
    let mut app = App::default();
    app.add_workspaces();
    app.open_directory(&first).unwrap();
    app.change_directory_page(true);
    let view = App::find_active_view_mut(&mut app.workspaces[0].root).unwrap();
    view.scroll_offset = 1;
    view.current_search_mut().unwrap().query = "two".into();
    app.workspaces[0].is_diff_mode = true;

    app.open_new_directory("../second").unwrap();
    assert_eq!(app.workspaces.len(), 2);
    assert_eq!(app.active_workspace, 1);
    assert_eq!(app.workspaces[1].directory_page, 0);
    assert!(!app.workspaces[1].is_diff_mode);
    assert_eq!(app.matching_directory_files("other"), [0]);
    assert!(app.open_new_directory("../missing").is_err());
    assert_eq!(app.active_workspace, 1);
    assert_eq!(app.workspaces.len(), 2);
    assert_eq!(app.matching_directory_files("other"), [0]);

    app.previous_workspace();
    assert_eq!(app.active_workspace, 0);
    assert_eq!(app.workspaces[0].directory_page, 1);
    assert!(app.workspaces[0].is_diff_mode);
    let view = App::find_active_view(&app.workspaces[0].root).unwrap();
    assert_eq!(view.scroll_offset, 1);
    assert_eq!(view.current_search().unwrap().query, "two");
    assert_eq!(
        app.buffers[view.get_active_tab_hash().unwrap()].original_name,
        "e.txt"
    );
    let count = app.buffers.len();
    app.open_new_directory(".").unwrap();
    assert_eq!(app.buffers.len(), count);
    assert_eq!(app.workspaces.len(), 3);
    assert_eq!(app.matching_directory_files("e.txt"), [4]);

    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        fs::remove_file(first.join(name)).unwrap();
    }
    fs::remove_file(second.join("other.txt")).unwrap();
    fs::remove_dir(first).unwrap();
    fs::remove_dir(second).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn d_and_make_highlighting_covers_syntax_and_utf8() {
    let lines = ["module demo;", "// café", "int main() { return 42; }"].map(str::to_string);
    let spans = highlight::parse(Some(Path::new("demo.d")), &lines)
        .unwrap()
        .unwrap();
    let color_at = |row: usize, token: &str| {
        let start = lines[row].find(token).unwrap();
        spans[row]
            .iter()
            .find(|span| span.range.contains(&start))
            .unwrap()
            .color
    };
    assert_eq!(
        color_at(0, "module"),
        Color::Rgb {
            r: 197,
            g: 134,
            b: 192
        }
    );
    assert_eq!(
        color_at(1, "café"),
        Color::Rgb {
            r: 106,
            g: 153,
            b: 85
        }
    );
    assert_eq!(
        color_at(2, "main"),
        Color::Rgb {
            r: 220,
            g: 220,
            b: 170
        }
    );
    assert_eq!(
        color_at(2, "42"),
        Color::Rgb {
            r: 181,
            g: 206,
            b: 168
        }
    );

    let make = [
        "# build",
        "CC = gcc",
        "ifeq ($(CC),gcc)",
        "all:",
        "\t$(CC) main.c",
        "endif",
    ]
    .map(str::to_string);
    let spans = highlight::parse(Some(Path::new("Makefile")), &make)
        .unwrap()
        .unwrap();
    assert_eq!(
        spans[0][0].color,
        Color::Rgb {
            r: 106,
            g: 153,
            b: 85
        }
    );
    assert!(spans[1].iter().any(|span| span.color
        != Color::Rgb {
            r: 212,
            g: 212,
            b: 212
        }));
    assert_eq!(
        spans[2][0].color,
        Color::Rgb {
            r: 197,
            g: 134,
            b: 192
        }
    );
}
