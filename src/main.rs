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
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(name = "xwq", version, about = "eXtreme Workflow Quiet")]
pub struct Cli {
    #[arg(required = false, num_args = 1..)]
    pub files: Vec<PathBuf>,
}
fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("xwq: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let cli = Cli::parse();

    let mut app = App::default();
    app.add_workspaces();

    app.add_stdin()?;

    if cli.files.len() == 1 && cli.files[0].is_dir() {
        if !app.buffers.is_empty() {
            return Err("A directory cannot be combined with piped input".into());
        }
        app.open_directory(&cli.files[0])?;
    } else {
        for path in &cli.files {
            if path.is_dir() {
                return Err("A directory must be the only path argument".into());
            }
            app.add_file(path)?;
        }
    }
    Ok(app.make().run())
}
