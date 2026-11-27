# xwq

> **xwq: No `more` settling for `less`.**

`xwq` is a keyboard-oriented terminal pager written in Rust. It displays UTF-8
text files and piped output with Nord syntax highlighting, regular-expression
search and configurable split panes. A directory can be opened as a paged
2 × 2 grid.

Files and piped input are loaded into memory, and rendering and searching run
synchronously. Large inputs can therefore use substantial memory or be slow.
The BLAKE3 hashes used to identify buffers are not encryption.

## Installation

With Rust and Cargo installed, run from the project directory:

```bash
cargo install --path . --locked
```

Add `--offline` if the locked dependencies are already cached. Cargo installs
the executable, but not its manual page. To install the manual for your user:

```bash
install -Dm644 man/xwq.1 "$HOME/.cargo/share/man/man1/xwq.1"
```

Then run `man xwq`. This location is normally discovered when
`$HOME/.cargo/bin` is on `PATH`. If your system does not search it, use:

```bash
MANPATH="$HOME/.cargo/share/man:" man xwq
```

Alternatively, read the source manual directly with `man -l man/xwq.1`.
These commands require a `man` implementation; installing the page does not
install the `man` program.

## Usage

```bash
xwq README.md                         # one file
xwq src/main.rs Cargo.toml README.md  # multiple file tabs
xwq src                               # directory grid
printf 'first\nsecond\n' | xwq        # piped input
xwq --help
```

Files and piped input must be UTF-8 and must not contain NUL bytes. An
unreadable or invalid explicit file or input produces an error. File changes are
reloaded when detected. Input from a pipe is read completely before the pager
opens; it is not a live stream.

### Directory grid

`xwq DIRECTORY` displays up to four files per page in a 2 × 2 grid, ordered by
file name. `PageDown` and `PageUp` change pages. To move focus between panes,
press `Ctrl+w`, then `Tab`, then `Esc` to return to normal navigation.
Changing pages restores the 2 × 2 layout and resets pane positions.

Only non-hidden regular files immediately inside the directory are included;
subdirectories and symbolic links are not followed. Unreadable files, invalid
UTF-8 and files containing NUL bytes are skipped, with a count in the status bar
and details on standard error. A directory must be the only path argument and
cannot be combined with non-empty piped input. All included files are loaded
into memory, including those on later pages.

## Keys

### Normal mode

| Key | Action |
| --- | --- |
| `j` / `Down`, `k` / `Up` | Scroll down / up |
| `Tab` / `Right`, `Shift+Tab` / `Left` | Next / previous file tab in the active pane |
| `/` | Enter a case-sensitive regular-expression search |
| `n` / `N` | Next / previous occurrence, wrapping around |
| `Ctrl+w` | Enter pane-management mode |
| `PageDown` / `PageUp` | Next / previous grid page, or workspace outside directory mode |
| `>` / `<` | Increase / decrease the active split ratio |
| `Ctrl+r` | Toggle rotated scroll directions for the active pane |
| `d` | Toggle diff mode for the first two panes |
| `y` | Copy the active file content to the clipboard, if available |
| `F2` | Toggle file names / buffer identifiers in tabs |
| `q` | Quit |

In rotated scrolling mode, `j` / `k` scroll horizontally and `h` / `l` or
`Shift+Left` / `Shift+Right` scroll vertically.

### Pane-management mode

After `Ctrl+w`, the following commands remain active until `Esc` is pressed:

| Key | Action |
| --- | --- |
| `v` / `h` | Split the active pane vertically / horizontally |
| `Tab` | Cycle pane focus |
| `q` | Close the active pane |
| `r` | Toggle split directions |
| `Esc` | Return to normal mode |

### Search

Type `/`, enter a regular expression and press `Enter` to select the first
match at or after the current line. Invalid expressions are shown in the status
bar and can be edited before pressing `Enter`. `Esc` leaves search input,
keeping the entered expression.

The status bar counts all matches in the active file, including multiple
matches on one line. The selected match is blue; other visible matches are
white. Search is line-based and case-sensitive. To use a case-insensitive
expression, prefix it with `(?i)`, for example `(?i)forest`.

## License

AGPL-3.0-or-later. See [LICENSE](LICENSE).
