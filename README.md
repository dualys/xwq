# xwq

> **xwq: No `more` settling for `less`.**

`xwq` is a keyboard-oriented terminal pager written in Rust. It displays UTF-8
text files and piped output with syntax highlighting, regular-expression search
and configurable split panes. A directory can be opened as a paged 2 × 2 grid.

Rust, D, Python, C, C++, Bash/Shell, JavaScript, TypeScript, JSON, YAML, TOML
and Makefiles use Tree-sitter with a VS Code Dark+-inspired palette. This includes
JSX, TSX, `.yaml` and `.yml`;
`.h` files are treated as C. Makefile names include `Makefile`, `makefile`,
`GNUmakefile`, `.mk` and `.mak` files. Other file types retain the existing Nord
highlighting. Tree-sitter highlighting is computed when files are loaded or
reloaded, and stored in memory.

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
press `Alt+w`, then `Tab`, then `Alt+w` or `Esc` to return to normal navigation.
Changing pages restores the 2 × 2 layout and resets pane positions.

Press `f` to search loaded file names from the whole directory, regardless of
the current page. The search is a case-insensitive substring match: type a
name, use `Up` / `Down` to choose a result, and press `Enter` to focus it.
`Esc` cancels. Selecting a file on another page rebuilds the grid and resets
pane positions and searches, just like changing pages. On the current page,
existing panes are preserved; if the file is no longer visible in a pane, it is
opened as a tab in the active pane.

Only non-hidden regular files immediately inside the directory are included;
subdirectories and symbolic links are not followed. Unreadable files, invalid
UTF-8 and files containing NUL bytes are skipped, with a count in the status bar
and details on standard error. A directory must be the only path argument and
cannot be combined with non-empty piped input at startup. All included files
are loaded into memory, including those on later pages.

### Directory workspaces

Press `d`, type a directory path and press `Enter` to open it in a new
workspace. `Esc` cancels. Absolute paths and `~/` paths are supported;
relative paths are resolved from the current workspace's directory, or from
the process working directory when it has no directory. An error leaves the
prompt and current workspace open.

Use `Alt+Left` / `Alt+Right` (or `Alt+,` / `Alt+.`) to move between workspaces;
keys `1` to `9` also select the first nine directly. The top-right indicator
shows the workspace and directory page. Each workspace keeps its own grid,
active pane, page, scroll positions, searches and diff state while it is in the
background. Zen and line-number settings are shared. Workspaces are kept in
memory only and are not restored after quitting.

## Keys

### Normal mode

| Key | Action |
| --- | --- |
| `j` / `Down`, `k` / `Up` | Scroll down / up |
| `Tab` / `Right`, `Shift+Tab` / `Left` | Next / previous file tab in the active pane |
| `/` | Enter a case-sensitive regular-expression search |
| `n` / `N` | Next / previous occurrence, wrapping around |
| `f` | Find a file by name in the open directory |
| `Alt+n` | Show / hide line numbers |
| `d` | Open another directory in a new workspace |
| `Alt+Left` / `Alt+Right` | Previous / next workspace |
| `Alt+,` / `Alt+.` | Alternative previous / next workspace |
| `1`–`9` | Select one of the first nine workspaces |
| `Alt+w` | Enter or leave pane-management mode |
| `Alt+r` / `Alt+Shift+r` | Rotate a 2 × 2 grid clockwise / counterclockwise |
| `Alt+z` | Toggle zen mode |
| `Alt+h` / `Alt+j` / `Alt+k` / `Alt+l` | In zen mode, focus the pane left / down / up / right |
| `PageDown` / `PageUp` | Next / previous grid page, or workspace outside directory mode |
| `>` / `<` | Increase / decrease the active split ratio |
| `Ctrl+r` | Toggle rotated scroll directions for the active pane |
| `Alt+d` | Toggle diff mode for the first two panes |
| `y` | Copy the active file content to the clipboard, if available |
| `F2` | Toggle file names / buffer identifiers in tabs |
| `q` | Quit |

In rotated scrolling mode, `j` / `k` scroll horizontally and `h` / `l` or
`Shift+Left` / `Shift+Right` scroll vertically.

Rotation moves entire panes, including their tabs, scroll positions and
searches; focus follows the selected pane. It requires a 2 × 2 layout with
aligned splits and shows a message if the layout is incompatible.

Zen mode shows the focused pane centered (up to 120 columns wide) without
removing the others. Directional shortcuts select another pane in the underlying
layout. Press `Alt+z` again to restore the layout and its pane states. Normal
pane-management commands remain available, including explicitly closing a pane.
Some terminals may reserve or intercept Alt shortcuts.

Line numbers are hidden by default and apply to all panes. In diff mode,
numbers refer to the original file on each side; alignment gaps are unnumbered.
The status bar shows the current mode (`NORMAL`, `PANES`, `SEARCH`, `FILES`, or
`DIRECTORY`) and indicates when zen or diff mode is active.

### Pane-management mode

After `Alt+w`, the following commands remain active until `Alt+w` or `Esc` is
pressed. If search input is active, `Alt+w` leaves input while keeping the query.

| Key | Action |
| --- | --- |
| `v` / `h` | Split the active pane vertically / horizontally |
| `Tab` | Cycle pane focus |
| `q` | Close the active pane |
| `r` | Toggle split directions |
| `Alt+w` / `Esc` | Return to normal mode |

### Search

Type `/`, enter a regular expression and press `Enter` to select the first
match at or after the current line. Invalid expressions are shown in the status
bar and can be edited before pressing `Enter`. `Esc` leaves search input,
keeping the entered expression.

The status bar counts all matches in the active file, including multiple
matches on one line. The selected match is blue; other visible matches are
white. Search and highlighting apply only to the active pane and its current
file. Each pane remembers its own search separately for each file; a new split
starts without a search. Changing directory pages resets pane searches along with
the layout. Search is line-based and case-sensitive. To use a case-insensitive
expression, prefix it with `(?i)`, for example `(?i)forest`.

## License

AGPL-3.0-or-later. See [LICENSE](LICENSE).
