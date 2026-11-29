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
    pub targets: Vec<String>,
}

fn is_url(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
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

    if cli.targets.len() == 1 && !is_url(&cli.targets[0]) && PathBuf::from(&cli.targets[0]).is_dir()
    {
        if !app.buffers.is_empty() {
            return Err("A directory cannot be combined with piped input".into());
        }
        app.open_directory(&PathBuf::from(&cli.targets[0]))?;
    } else {
        for target in &cli.targets {
            if is_url(target) {
                app.add_url(target)?;
            } else {
                let path = PathBuf::from(target);
                if path.is_dir() {
                    continue;
                }
                app.add_file(&path)?;
            }
        }
    }
    Ok(app.make().run())
}
