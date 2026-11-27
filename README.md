# xwq

> **xwq: No `more` settling for `less`.**

`xwq` is a keyboard-centric terminal pager written in Rust. Born from the
"Mushin" philosophy (no mind, frictionless flow), it aims to make terminal
reading comfortable.

It provides syntax highlighting and navigation for text files and command
output. Files and piped input are currently loaded into memory, and rendering
and searching run synchronously, so very large inputs may be slow.

## Features

* **Syntax Highlighting Out of the Box:** Ships with the beautiful `Nord` color scheme by default.
* **Frictionless Navigation:** Vim-like keybindings engineered for speed and fluidity.
* **Search:** Regular expressions, a match counter, and per-occurrence navigation with wraparound.
* **Directory Grid:** Open a directory as a paged 2 × 2 grid of text files.
* **Content Hashing:** Uses BLAKE3 to identify file buffers; it does not encrypt them.
* **Cross-Platform:** Robust support for Unix-like systems (Linux, FreeBSD).

## Installation

Ensure you have Rust and Cargo installed, then run:

```bash
cargo install xwq
```

## Usage

### Read a specific file

```bash
xwq src/main.rs
```

### Read files lists

```bash
xwq src/main.rs Cargo.toml README.md
```

### Open a directory as a grid

```bash
xwq src
```

Four files are shown per page, ordered by file name. `PageDown` and `PageUp`
change pages. To move focus between panels, press `Ctrl+w`, then `Tab`, then
`Esc` to return to normal navigation. Changing pages restores the 2 × 2 layout
and resets panel positions.

Only non-hidden regular files directly in the directory are included;
subdirectories and symbolic links are not followed. Unreadable files, invalid
UTF-8 and files containing NUL bytes are skipped, with a count in the status bar
and details on standard error. A directory cannot be combined with other paths
or piped input. All included files are currently loaded into memory, including
those on later pages.

### Pipe output from another command

```bash
cat /var/log/syslog | xwq
```

# View your dwx configuration

```bash
xwq ~/.config/dwx/config.toml
```

## Keybindings

`xwq` relies on intuitive, muscle-memory friendly bindings:

| Key | Action |
| --- | --- |
| `ctrl r` | change scroll direction |
| `d` | diff mode |
| `Down` | Go down |
| `j` | Go down |
| `k` | Go up |
| `Up` | Go up |
| `Tab` | next file |
| `Ctrl w Tab` | change split |
| `Ctrl w q` | close split |
| `PageDown` / `PageUp` | next / previous directory page (otherwise change workspace) |
| `Shift Tab` | previous file |
| `Left` | focus on the current left file |
| `Right` | focus on the current right file |
| `tab` | change focus |
| `ctrl w` | split management |
| `v` | vertical split |
| `h` | horizontal split |
| `/` | Enter a case-sensitive regular expression |
| `Enter` | Select the first match at or after the current line |
| `n` / `N` | Next / previous occurrence, wrapping at the end / beginning |
| `Esc` | Escape mode |
| `q` | quit pager |
| `scroll down` | scroll down |
| `scroll up` | scroll up |
| `y` | yank file content |
| `>` | ajust ration +0.05 |
| `<` | ajust ration -0.05 |
| `F2` | change filename |

Search counts all matches in the active file, including multiple matches on one
line. Invalid expressions are shown in the status bar and can be edited before
pressing Enter. The selected match is highlighted in blue; other visible matches
are highlighted in white. The status bar uses a dark, GNOME-inspired palette,
while syntax highlighting continues to use Nord.
