# xwq

> **xwq: No `more` settling for `less`.**

`xwq` is a high-performance, keyboard-centric terminal pager written in Rust. Born from the "Mushin" philosophy (no mind, frictionless flow), it is designed to be completely non-blocking, fast, and visually elegant. 

Whether you are reading massive log files, navigating source code, or reading encrypted buffers, `xwq` delivers syntax highlighting and seamless navigation right in your terminal.

## Features

* **Syntax Highlighting Out of the Box:** Ships with the beautiful `Nord` color scheme by default.
* **Frictionless Navigation:** Vim-like keybindings engineered for speed and fluidity.
* **Non-Blocking UI:** Runs rendering and processing on asynchronous background threads.
* **Secure by Design:** Built-in cryptographic buffer handling (via the `crypto` module).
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
| `Shift Tab` | previous file |
| `Left` | focus on the current left file |
| `Right` | focus on the current right file |
| `tab` | change focus |
| `ctrl w` | split management |
| `v` | vertical split |
| `h` | horizontal split |
| `/` | find occurences |
| `Enter` | Submit  |
| `Esc` | Escape mode |
| `q` | quit pager |
| `scroll down` | scroll down |
| `scroll up` | scroll up |
| `y` | yank file content |
| `>` | ajust ration +0.05 |
| `<` | ajust ration -0.05 |
| `F2` | change filename |
