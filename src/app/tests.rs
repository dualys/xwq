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
