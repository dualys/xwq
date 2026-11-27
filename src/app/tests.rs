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
    assert_eq!(app.directory_files.as_ref().unwrap().len(), 5);
    assert_eq!(app.buffers.len(), 5);
    assert_eq!(app.skipped_files, 1);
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
    assert_eq!(app.directory_page, 1);
    app.change_directory_page(false);
    assert_eq!(app.directory_page, 0);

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
    assert_eq!(app.directory_page, 0);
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
    app.directory_files = Some(files);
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
