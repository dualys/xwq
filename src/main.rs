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
use chrono::Utc;
use clap::Parser;
use crossterm::terminal::size;
use std::fs::{File, metadata, read_to_string};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(name = "xwq", version, about = "eXtreme Workflow Quiet")]
pub struct Cli {
    #[arg(required = false, num_args = 1..)]
    pub targets: Vec<String>,
    #[arg(long, short = 'e')]
    pub export: bool,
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
    let mut all: String = String::new();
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
        let header = "-".repeat(size().expect("failed to get terminal size").0 as usize);
        for target in &cli.targets {
            if is_url(target) {
                app.add_url(target)?;
            } else {
                let path = PathBuf::from(target);
                if path.is_dir() {
                    continue;
                }
                app.add_file(&path)?;
                if cli.export {
                    let f = read_to_string(path.as_path().to_path_buf()).expect("");
                    let metadata = metadata(&path).expect("msg");

                    all.push_str(
                        format!(
                            "\n{header}\nfilename: {}\n    lines: {}\n    created: {}\n    last modified: {}\n    Permissions: {}\n{header}\n{f}\n",
                            path.display(),
                            f.lines().count(),
                            ago::ago_small(metadata.created().expect("msg").elapsed().expect("msg").as_secs()),
                            ago::ago_small(metadata.modified().expect("msg").elapsed().expect("msg").as_secs()),
                            metadata.permissions().mode(),
                        )
                        .as_str(),
                    );
                }
            }
        }
    }
    if cli.export {
        let date = Utc::now();
        let filename = format!("xwq_{}.txt", date.timestamp());
        let mut f = File::create(filename.as_str()).expect("");
        f.write_all(&all.as_bytes())
            .expect("failed to write to file");
        f.sync_all().expect("failed to sync file");
        eprintln!("Exported to {filename} successfully");
    }
    Ok(app.make().run())
}
