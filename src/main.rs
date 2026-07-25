mod actions;
mod app;
mod cmds;
mod crypto;
mod storage;
mod tabs;
mod ui;
mod ux;
mod views;
mod workspaces;
use crate::app::App;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "xwq", version, about = "eXtreme Workflow Quiet")]
pub struct Cli {
    #[arg(required = false, num_args = 1..)]
    pub files: Vec<PathBuf>,
}
fn main() {
    let cli = Cli::parse();

    let mut app = App::default();
    app.add_workspaces();

    app.add_stdin();

    for path in &cli.files {
        if path.is_file() {
            app.add_file(path);
        }
    }
    let hashes: Vec<String> = app.buffers.keys().cloned().collect();
    if let Some(workspace) = app.workspaces.get_mut(0)
        && let Some(view) = App::find_active_view_mut(&mut workspace.root)
    {
        for hash in &hashes {
            if view.tabs.contains(hash).eq(&false) {
                view.tabs.push(hash.to_string());
            }
        }
    }
    app.make().run();
}
