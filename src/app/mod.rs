use crate::{app::buffer::Buffer, crypto::hash};
use arboard::Clipboard;
use crossterm::event::poll;
use crossterm::style::SetBackgroundColor;
use crossterm::terminal::LeaveAlternateScreen;
use crossterm::{
    event::{self, KeyCode, KeyModifiers},
    execute, queue,
    style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor},
    terminal::{Clear, ClearType, EnterAlternateScreen, disable_raw_mode, enable_raw_mode, size},
};
use regex::Regex;
use std::io::{BufWriter, Cursor, IsTerminal, stdin};
use std::io::{Write, stdout};
use std::time::{Duration, SystemTime};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
pub mod buffer;
mod highlight;
mod search;
#[cfg(test)]
mod tests;
use search::{Direction, SearchMatch};
use similar::{ChangeTag, TextDiff};
pub type UrlFetchResult = (String, Result<(String, Option<String>), String>);

fn fetch_url_content(url: &str) -> Result<(String, Option<String>), String> {
    let response = reqwest::blocking::Client::builder()
        .user_agent("xwq-pager/1.0")
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?
        .get(url)
        .send()
        .map_err(|e| format!("Cannot fetch {url}: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {} for {url}", status));
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    let raw_text = response
        .text()
        .map_err(|e| format!("Cannot read {url} as UTF-8 text: {e}"))?;

    if raw_text.contains('\0') {
        return Err(format!("Cannot display {url}: contains NUL bytes"));
    }

    if content_type.contains("json")
        || raw_text.trim_start().starts_with('{')
        || raw_text.trim_start().starts_with('[')
    {
        match serde_json::from_str::<serde_json::Value>(&raw_text) {
            Ok(val) => Ok((
                serde_json::to_string_pretty(&val).unwrap_or(raw_text),
                Some("json".to_string()),
            )),
            Err(_) => Ok((raw_text, Some("json".to_string()))),
        }
    } else {
        let clean_path = url.split('?').next().unwrap_or(url);
        let ext = Path::new(clean_path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_string);
        Ok((raw_text, ext))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}
#[derive(Debug, Clone, Default, Copy)]
pub enum SplitDirection {
    #[default]
    Vertical, // Coupe de gauche à droite (côte à côte)
    Horizontal, // Coupe de haut en bas (superposé)
}

impl Rect {
    pub fn split(&self, direction: SplitDirection, ratio: f32) -> (Rect, Rect) {
        // Sécurité : on s'assure que le ratio reste entre 10% et 90% pour ne pas écraser une vue
        let clamped_ratio = ratio.clamp(0.1, 0.9);

        match direction {
            SplitDirection::Vertical => {
                let left_width = ((self.width as f32) * clamped_ratio).round() as u16;
                let left = Rect {
                    width: left_width,
                    ..*self
                };
                let right = Rect {
                    x: self.x + left_width,
                    width: self.width.saturating_sub(left_width),
                    ..*self
                };
                (left, right)
            }
            SplitDirection::Horizontal => {
                let top_height = ((self.height as f32) * clamped_ratio).round() as u16;
                let top = Rect {
                    height: top_height,
                    ..*self
                };
                let bottom = Rect {
                    y: self.y + top_height,
                    height: self.height.saturating_sub(top_height),
                    ..*self
                };
                (top, bottom)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum SplitNode {
    Leaf(View), // Une vue réelle
    Split {
        ratio: f32,
        direction: SplitDirection,
        left: Box<SplitNode>,
        right: Box<SplitNode>,
    },
}

impl Default for SplitNode {
    fn default() -> Self {
        SplitNode::Leaf(View::default())
    }
}
#[derive(Debug)]
pub struct App {
    pub ps: SyntaxSet,
    pub ts: ThemeSet,
    stdin_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    last_clock: String,
    pub buffers: HashMap<String, Buffer>,
    is_searching: bool,
    url_prompt: Option<String>,
    /// La liste de tes espaces de travail (1 à 9 max)
    pub workspaces: Vec<Workspace>,
    pub show_filenames: bool,
    /// L'index du workspace actuellement affiché
    pub active_workspace: usize,
    pub window_mode: bool,
    zen_mode: bool,
    notice: Option<String>,
    show_line_numbers: bool,
    file_search: Option<FileSearch>,
    directory_prompt: Option<String>,
    url_rx: Option<std::sync::mpsc::Receiver<UrlFetchResult>>,
    last_url_poll: Option<std::time::Instant>,
}

#[derive(Debug, Default)]
struct FileSearch {
    query: String,
    selected: usize,
}

impl Default for App {
    fn default() -> Self {
        let mut ts = ThemeSet::load_defaults();

        // On embarque le fichier de thème au moment de la compilation
        let theme_data = include_str!("../../assets/Nord.tmTheme");

        // On demande à syntect de lire ce thème
        if let Ok(theme) = ThemeSet::load_from_reader(&mut Cursor::new(theme_data)) {
            // On l'ajoute à la liste des thèmes disponibles sous le nom "vscode-dark-plus"
            ts.themes.insert("nord".to_string(), theme);
        }
        Self {
            url_prompt: None,
            ps: SyntaxSet::load_defaults_newlines(),
            ts,
            last_clock: String::new(),
            buffers: Default::default(),
            is_searching: false,
            workspaces: Default::default(),
            show_filenames: true,
            active_workspace: 0,
            window_mode: false,
            zen_mode: false,
            notice: None,
            show_line_numbers: false,
            file_search: None,
            directory_prompt: None,
            stdin_rx: None,
            url_rx: None,
            last_url_poll: None,
        }
    }
}
#[derive(Default, Clone, Debug)]
pub struct Workspace {
    pub root: SplitNode,
    directory_files: Option<Vec<String>>,
    directory_page: usize,
    directory_path: Option<PathBuf>,
    skipped_files: usize,
    is_diff_mode: bool,
}
#[derive(Debug, Clone)]
pub struct View {
    pub follow_tail: bool,
    /// La liste des hash des fichiers ouverts dans cette vue (les onglets/tabs)
    pub tabs: Vec<String>,
    /// L'onglet actuellement visible
    pub active_tab: usize,
    /// Pour le scrolling vertical (à quelle ligne on se trouve)
    pub scroll_offset: usize,
    pub is_active: bool,
    pub scroll_x: usize,
    pub is_rotated: bool,
    searches: HashMap<String, SearchState>,
}

#[derive(Debug, Clone, Default)]
struct SearchState {
    query: String,
    selection: Option<SearchMatch>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            follow_tail: false,
            tabs: Vec::new(),
            active_tab: 0,
            scroll_offset: 0,
            is_active: true,
            scroll_x: 0,
            is_rotated: false, // La première vue a toujours le focus par défaut
            searches: HashMap::new(),
        }
    }
}
impl View {
    /// Passe à l'onglet suivant de manière circulaire
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
        }
    }

    /// Revient à l'onglet précédent de manière circulaire
    pub fn previous_tab(&mut self) {
        if !self.tabs.is_empty() {
            if self.active_tab == 0 {
                self.active_tab = self.tabs.len() - 1;
            } else {
                self.active_tab -= 1;
            }
        }
    }

    /// Récupère le hash du fichier actuellement visible
    pub fn get_active_tab_hash(&self) -> Option<&String> {
        self.tabs.get(self.active_tab)
    }

    fn current_search(&self) -> Option<&SearchState> {
        self.searches.get(self.get_active_tab_hash()?)
    }

    fn current_search_mut(&mut self) -> Option<&mut SearchState> {
        let hash = self.get_active_tab_hash()?.clone();
        Some(self.searches.entry(hash).or_default())
    }
}

impl App {
    pub fn add_url(&mut self, url: &str) -> Result<String, String> {
        let (content, virtual_ext) = fetch_url_content(url)?;
        let hint_path = virtual_ext.map(|ext| PathBuf::from(format!("remote.{ext}")));
        let h = self.add_buffer(url.to_string(), hint_path, content, SystemTime::UNIX_EPOCH)?;
        if let Some(buf) = self.buffers.get_mut(&h) {
            buf.source_url = Some(url.to_string());
        }
        Ok(h)
    }

    pub fn refresh_url_buffer(&mut self, hash: String) {
        if self.url_rx.is_some() {
            return; // Une requête est déjà en cours
        }
        let Some(url) = self.buffers.get(&hash).and_then(|b| b.source_url.clone()) else {
            return;
        };
        self.notice = Some(format!("Refreshing {url}..."));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = fetch_url_content(&url);
            let _ = tx.send((hash, res));
        });
        self.url_rx = Some(rx);
    }

    pub fn refresh_active_url(&mut self) {
        let hash = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|w| Self::find_active_view(&w.root))
            .and_then(|v| v.get_active_tab_hash())
            .cloned();

        if let Some(h) = hash {
            if self
                .buffers
                .get(&h)
                .and_then(|b| b.source_url.as_ref())
                .is_some()
            {
                self.refresh_url_buffer(h);
            } else {
                self.notice = Some("Active buffer is not a URL".into());
            }
        }
    }

    fn poll_urls(&mut self) -> bool {
        let mut updated = false;

        // 1. Réception d'une réponse HTTP terminée
        if let Some(rx) = &self.url_rx
            && let Ok((hash, result)) = rx.try_recv()
        {
            self.url_rx = None;
            updated = true;
            match result {
                Ok((new_content, virtual_ext)) => {
                    if let Some(buffer) = self.buffers.get_mut(&hash) {
                        let lines: Vec<String> = new_content.lines().map(str::to_string).collect();
                        let hint_path =
                            virtual_ext.map(|ext| PathBuf::from(format!("remote.{ext}")));
                        buffer.highlights = highlight::parse(hint_path.as_deref(), &lines)
                            .ok()
                            .flatten();
                        buffer.lines = lines;
                        buffer.last_modified = SystemTime::now();
                        self.notice = Some("Updated".into());
                    }
                    self.invalidate_search_selections(&[hash]);
                    self.sync_following_views();
                }
                Err(err) => {
                    self.notice = Some(format!("Refresh failed: {err}"));
                }
            }
        }

        // 2. Rafraîchissement automatique toutes les 3s si +FOLLOW (F) est actif sur une URL
        if self.url_rx.is_none() {
            let should_poll = self
                .last_url_poll
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));

            if should_poll {
                let followed_url_hash = self.workspaces.iter().find_map(|w| {
                    let mut views = Vec::new();
                    Self::collect_views(&w.root, &mut views);
                    views.into_iter().find_map(|v| {
                        if v.follow_tail {
                            let h = v.get_active_tab_hash()?;
                            self.buffers.get(h)?.source_url.as_ref()?;
                            Some(h.clone())
                        } else {
                            None
                        }
                    })
                });

                if let Some(h) = followed_url_hash {
                    self.last_url_poll = Some(std::time::Instant::now());
                    self.refresh_url_buffer(h);
                }
            }
        }

        updated
    }

    fn mode_label(&self) -> String {
        let is_following = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|w| Self::find_active_view(&w.root))
            .is_some_and(|v| v.follow_tail);
        let mode = if self.url_prompt.is_some() {
            "URL"
        } else if self.directory_prompt.is_some() {
            "DIRECTORY"
        } else if self.file_search.is_some() {
            "FILES"
        } else if self.is_searching {
            "SEARCH"
        } else if self.window_mode {
            "PANES"
        } else {
            "NORMAL"
        };
        format!(
            "[{mode}{}{}{}]",
            if self.zen_mode { "+ZEN" } else { "" },
            if self
                .workspaces
                .get(self.active_workspace)
                .is_some_and(|workspace| workspace.is_diff_mode)
            {
                "+DIFF"
            } else {
                ""
            },
            if is_following { "+FOLLOW" } else { "" }
        )
    }
    fn matching_directory_files(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        self.workspaces
            .get(self.active_workspace)
            .and_then(|workspace| workspace.directory_files.as_ref())
            .iter()
            .flat_map(|files| files.iter())
            .enumerate()
            .filter_map(|(index, hash)| {
                self.buffers
                    .get(hash)
                    .filter(|buffer| buffer.original_name.to_lowercase().contains(&query))
                    .map(|_| index)
            })
            .collect()
    }

    fn open_directory_match(&mut self, index: usize) {
        let workspace = &self.workspaces[self.active_workspace];
        let Some(hash) = workspace
            .directory_files
            .as_ref()
            .and_then(|files| files.get(index))
            .cloned()
        else {
            self.notice = Some("File no longer available".into());
            return;
        };
        let page = index / 4;
        if page != workspace.directory_page {
            self.workspaces[self.active_workspace].directory_page = page;
            self.update_directory_grid();
        }
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            let mut views = Vec::new();
            Self::collect_views_mut(&mut workspace.root, &mut views);
            let target = views
                .iter()
                .position(|view| view.is_active && view.tabs.contains(&hash))
                .or_else(|| views.iter().position(|view| view.tabs.contains(&hash)));
            if let Some(target) = target {
                for (index, view) in views.iter_mut().enumerate() {
                    view.is_active = index == target;
                    if view.is_active {
                        let tab = view
                            .tabs
                            .iter()
                            .position(|tab| tab == &hash)
                            .expect("matched tab");
                        if view.active_tab != tab {
                            view.active_tab = tab;
                            view.scroll_offset = 0;
                            view.scroll_x = 0;
                        }
                    }
                }
            } else if let Some(view) = views.iter_mut().find(|view| view.is_active) {
                view.tabs.push(hash);
                view.active_tab = view.tabs.len() - 1;
                view.scroll_offset = 0;
                view.scroll_x = 0;
            }
        }
    }

    fn rotate_grid(&mut self, clockwise: bool) -> bool {
        fn pair(node: &mut SplitNode, horizontal: bool) -> Option<(&mut View, &mut View)> {
            match node {
                SplitNode::Split {
                    direction,
                    left,
                    right,
                    ..
                } if matches!(
                    (*direction, horizontal),
                    (SplitDirection::Horizontal, true) | (SplitDirection::Vertical, false)
                ) =>
                {
                    match (&mut **left, &mut **right) {
                        (SplitNode::Leaf(a), SplitNode::Leaf(b)) => Some((a, b)),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        let Some(workspace) = self.workspaces.get_mut(self.active_workspace) else {
            return false;
        };
        let SplitNode::Split {
            direction,
            left,
            right,
            ..
        } = &mut workspace.root
        else {
            return false;
        };
        match (&**left, &**right) {
            (SplitNode::Split { ratio: first, .. }, SplitNode::Split { ratio: second, .. })
                if (first - second).abs() <= f32::EPSILON => {}
            _ => return false,
        }
        let horizontal_children = matches!(direction, SplitDirection::Vertical);
        let Some((a, b)) = pair(left, horizontal_children) else {
            return false;
        };
        let Some((c, d)) = pair(right, horizontal_children) else {
            return false;
        };
        let (top_left, top_right, bottom_right, bottom_left) = if horizontal_children {
            (a, c, d, b)
        } else {
            (a, b, d, c)
        };
        if clockwise {
            std::mem::swap(top_left, bottom_left);
            std::mem::swap(top_right, bottom_left);
            std::mem::swap(bottom_right, bottom_left);
        } else {
            std::mem::swap(bottom_right, bottom_left);
            std::mem::swap(top_right, bottom_left);
            std::mem::swap(top_left, bottom_left);
        }
        true
    }

    fn move_focus(&mut self, direction: char) {
        fn collect(node: &SplitNode, area: Rect, views: &mut Vec<(Rect, bool)>) {
            match node {
                SplitNode::Leaf(view) => views.push((area, view.is_active)),
                SplitNode::Split {
                    direction,
                    ratio,
                    left,
                    right,
                } => {
                    let (first, second) = area.split(*direction, *ratio);
                    collect(left, first, views);
                    collect(right, second, views);
                }
            }
        }
        let Some(workspace) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        let mut views = Vec::new();
        collect(
            &workspace.root,
            Rect {
                x: 0,
                y: 0,
                width: 10000,
                height: 10000,
            },
            &mut views,
        );
        let Some((area, _)) = views.iter().find(|(_, active)| *active) else {
            return;
        };
        let center = |rect: Rect| {
            (
                i32::from(rect.x) * 2 + i32::from(rect.width),
                i32::from(rect.y) * 2 + i32::from(rect.height),
            )
        };
        let (x, y) = center(*area);
        let target = views
            .iter()
            .enumerate()
            .filter_map(|(index, (rect, active))| {
                if *active {
                    return None;
                }
                let (cx, cy) = center(*rect);
                let (primary, secondary) = match direction {
                    'h' => (x - cx, (y - cy).abs()),
                    'l' => (cx - x, (y - cy).abs()),
                    'k' => (y - cy, (x - cx).abs()),
                    'j' => (cy - y, (x - cx).abs()),
                    _ => return None,
                };
                (primary > 0).then_some((index, primary + secondary * 2, secondary))
            })
            .min_by_key(|(_, score, secondary)| (*score, *secondary));
        if let Some((index, _, _)) = target {
            Self::apply_focus_idx(&mut workspace.root, &mut 0, index);
        }
    }

    pub fn toggle_layout(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            Self::recursive_toggle_direction(&mut workspace.root);
        }
    }

    fn recursive_toggle_direction(node: &mut SplitNode) {
        match node {
            SplitNode::Split {
                direction,
                left,
                right,
                ..
            } => {
                // On inverse la direction du split actuel
                *direction = match direction {
                    SplitDirection::Vertical => SplitDirection::Horizontal,
                    SplitDirection::Horizontal => SplitDirection::Vertical,
                };

                // On propage le changement à toutes les sous-fenêtres
                Self::recursive_toggle_direction(left);
                Self::recursive_toggle_direction(right);
            }
            SplitNode::Leaf(_) => {} // Si c'est une vue finale, on ne fait rien
        }
    }
    pub fn scroll_up(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            if workspace.is_diff_mode {
                let mut views = Vec::new();
                Self::collect_views_mut(&mut workspace.root, &mut views);
                for view in views.into_iter().take(2) {
                    if view.is_rotated {
                        view.scroll_x = view.scroll_x.saturating_sub(1); // Haut = Gauche
                    } else {
                        view.scroll_offset = view.scroll_offset.saturating_sub(1);
                    }
                }
            } else if let Some(view) = Self::find_active_view_mut(&mut workspace.root) {
                if view.is_rotated {
                    view.scroll_x = view.scroll_x.saturating_sub(1); // Haut = Gauche
                } else {
                    view.scroll_offset = view.scroll_offset.saturating_sub(1);
                }
            }
        }
    }

    pub fn scroll_down(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            if workspace.is_diff_mode {
                let mut views = Vec::new();
                Self::collect_views_mut(&mut workspace.root, &mut views);
                for view in views.into_iter().take(2) {
                    if view.is_rotated {
                        view.scroll_x += 1; // Bas = Droite
                    } else {
                        view.scroll_offset += 1;
                    }
                }
            } else if let Some(view) = Self::find_active_view_mut(&mut workspace.root) {
                if view.is_rotated {
                    view.scroll_x += 1; // Bas = Droite
                } else {
                    let max_lines = self
                        .buffers
                        .get(view.get_active_tab_hash().unwrap_or(&String::new()))
                        .map(|b| b.lines.len())
                        .unwrap_or(0);

                    if view.scroll_offset + 1 < max_lines {
                        view.scroll_offset += 1;
                    }
                }
            }
        }
    }

    pub fn scroll_left(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
            && view.is_rotated
        {
            view.scroll_offset = view.scroll_offset.saturating_sub(1); // Gauche = Haut
        }
    }

    pub fn scroll_right(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
            && view.is_rotated
        {
            // Idéalement, on vérifierait max_lines ici aussi
            view.scroll_offset += 1; // Droite = Bas
        }
    }
    fn visible_tail_offset(&self, total_lines: usize) -> usize {
        let (_, rows) = size().unwrap_or((80, 24));
        // Hauteur disponible : rows - 3 (en-tête + barre d'état) - 1 (barre d'onglets)
        let visible_lines = (rows as usize).saturating_sub(4).max(1);
        total_lines.saturating_sub(visible_lines)
    }

    pub fn scroll_top(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
        {
            view.scroll_offset = 0;
            view.follow_tail = false;
        }
    }
    pub fn scroll_bottom(&mut self) {
        let total = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|w| Self::find_active_view(&w.root))
            .and_then(|v| v.get_active_tab_hash())
            .and_then(|h| self.buffers.get(h))
            .map(|b| b.lines.len());

        if let Some(total) = total {
            let offset = self.visible_tail_offset(total);
            if let Some(w) = self.workspaces.get_mut(self.active_workspace)
                && let Some(view) = Self::find_active_view_mut(&mut w.root)
            {
                view.scroll_offset = offset;
            }
        }
    }

    pub fn toggle_follow_tail(&mut self) {
        let total = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|w| Self::find_active_view(&w.root))
            .and_then(|v| v.get_active_tab_hash())
            .and_then(|h| self.buffers.get(h))
            .map(|b| b.lines.len());

        let offset = total.map(|t| self.visible_tail_offset(t));
        if let Some(w) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut w.root)
        {
            view.follow_tail = !view.follow_tail;
            if view.follow_tail
                && let Some(offset) = offset
            {
                view.scroll_offset = offset;
            }
        }
    }

    fn sync_following_views(&mut self) {
        let (_, rows) = size().unwrap_or((80, 24));
        let visible_lines = (rows as usize).saturating_sub(4).max(1);

        for workspace in &mut self.workspaces {
            let mut views = Vec::new();
            Self::collect_views_mut(&mut workspace.root, &mut views);
            for view in views {
                if view.follow_tail
                    && let Some(hash) = view.get_active_tab_hash()
                    && let Some(buffer) = self.buffers.get(hash)
                {
                    view.scroll_offset = buffer.lines.len().saturating_sub(visible_lines);
                }
            }
        }
    }
    // Nouvelle fonction pour trouver la vue active sans la modifier
    pub fn find_active_view(node: &SplitNode) -> Option<&View> {
        match node {
            SplitNode::Leaf(view) => {
                if view.is_active {
                    Some(view)
                } else {
                    None
                }
            }
            SplitNode::Split { left, right, .. } => {
                if let Some(v) = Self::find_active_view(left) {
                    return Some(v);
                }
                Self::find_active_view(right)
            }
        }
    }
    pub fn copy_active_view_to_clipboard(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
            && let Some(hash) = view.get_active_tab_hash()
            && let Some(buffer) = self.buffers.get(hash)
        {
            // On rassemble toutes les lignes avec un retour à la ligne
            let text_to_copy = buffer.lines.join("\n");

            // ASTUCE : On utilise un thread_local pour s'assurer que la connexion
            // Wayland n'est créée qu'une seule fois et survit à la fin de la fonction.
            thread_local! {
                static CLIPBOARD: std::cell::RefCell<Option<Clipboard>> = std::cell::RefCell::new(Clipboard::new().ok());
            }

            CLIPBOARD.with(|clipboard_cell| {
                if let Some(clipboard) = clipboard_cell.borrow_mut().as_mut() {
                    let _ = clipboard.set_text(text_to_copy);
                }
            });
        }
    }
    pub fn search_next(&mut self) {
        self.navigate_search(Direction::Forward, false);
    }

    pub fn search_previous(&mut self) {
        self.navigate_search(Direction::Backward, false);
    }

    fn navigate_search(&mut self, direction: Direction, include_line: bool) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
            && let Some(hash) = view.get_active_tab_hash().cloned()
            && let Some(buffer) = self.buffers.get(&hash)
            && let Some(search) = view.searches.get_mut(&hash)
        {
            if search.query.is_empty() {
                return;
            }
            let re = match Regex::new(&search.query) {
                Ok(re) => re,
                Err(_) => return,
            };
            let selected = search
                .selection
                .filter(|item| item.line == view.scroll_offset);
            if let Some(found) = search::navigate(
                &buffer.lines,
                &re,
                view.scroll_offset,
                selected,
                direction,
                include_line,
            ) {
                view.scroll_offset = found.line;
                let column = buffer.lines[found.line][..found.start].chars().count();
                let (cols, _) = size().unwrap_or((80, 24));
                let visible_width = (cols as usize).saturating_sub(10).max(1);
                view.scroll_x = if column < visible_width {
                    0
                } else {
                    column.saturating_sub(10)
                };
                search.selection = Some(found);
            } else {
                search.selection = None;
            }
        }
    }

    fn active_search_mut(&mut self) -> Option<&mut SearchState> {
        let workspace = self.workspaces.get_mut(self.active_workspace)?;
        Self::find_active_view_mut(&mut workspace.root)?.current_search_mut()
    }
    pub fn cycle_focus(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            let mut view_count = 0;
            let mut active_idx = None;

            // 1. On compte les fenêtres et on repère l'index de la fenêtre active
            Self::find_active_idx(&workspace.root, &mut view_count, &mut active_idx);

            // S'il y a plus d'une fenêtre, on bascule
            if view_count > 1 {
                let next_idx = active_idx.map(|i| (i + 1) % view_count).unwrap_or(0);
                let mut current = 0;
                // 2. On applique le nouveau focus
                Self::apply_focus_idx(&mut workspace.root, &mut current, next_idx);
            }
        }
    }

    fn find_active_idx(node: &SplitNode, count: &mut usize, active: &mut Option<usize>) {
        match node {
            SplitNode::Leaf(v) => {
                if v.is_active {
                    *active = Some(*count);
                }
                *count += 1;
            }
            SplitNode::Split { left, right, .. } => {
                Self::find_active_idx(left, count, active);
                Self::find_active_idx(right, count, active);
            }
        }
    }

    fn apply_focus_idx(node: &mut SplitNode, current: &mut usize, target: usize) {
        match node {
            SplitNode::Leaf(v) => {
                v.is_active = *current == target; // Devient true UNIQUEMENT si c'est la cible
                *current += 1;
            }
            SplitNode::Split { left, right, .. } => {
                Self::apply_focus_idx(left, current, target);
                Self::apply_focus_idx(right, current, target);
            }
        }
    }
    pub fn next_tab_action(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            // On utilise notre nouvelle fonction pour cibler la bonne fenêtre
            if let Some(view) = Self::find_active_view_mut(&mut workspace.root) {
                view.next_tab();
            }
        }
    }
    pub fn previous_tab_action(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
        {
            view.previous_tab();
        }
    }
    pub fn split_active_view(&mut self, direction: SplitDirection) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            // Plus besoin de réassigner workspace.root, la fonction modifie l'arbre en place
            Self::recursive_split(&mut workspace.root, direction);
        }
    }

    fn recursive_split(node: &mut SplitNode, direction: SplitDirection) {
        match node {
            SplitNode::Leaf(view) => {
                // SÉCURITÉ : On ne split QUE la vue active
                if !view.is_active {
                    return;
                }

                let old_view = std::mem::take(view);
                let mut new_view = old_view.clone();

                // La nouvelle vue créée ne vole pas le focus à l'ancienne
                new_view.is_active = false;
                new_view.searches.clear();

                *node = SplitNode::Split {
                    direction,
                    left: Box::new(SplitNode::Leaf(old_view)),
                    right: Box::new(SplitNode::Leaf(new_view)),
                    ratio: 0.5,
                };
            }
            SplitNode::Split { left, right, .. } => {
                // On fouille dans les deux branches pour trouver la vue active
                Self::recursive_split(left, direction);
                Self::recursive_split(right, direction);
            }
        }
    }
    /// Passe au workspace suivant de manière circulaire
    pub fn next_workspace(&mut self) {
        if !self.workspaces.is_empty() {
            self.active_workspace = (self.active_workspace + 1) % self.workspaces.len();
        }
    }

    /// Revient au workspace précédent de manière circulaire
    pub fn previous_workspace(&mut self) {
        if !self.workspaces.is_empty() {
            if self.active_workspace == 0 {
                self.active_workspace = self.workspaces.len() - 1;
            } else {
                self.active_workspace -= 1;
            }
        }
    }

    /// Saute directement à un workspace spécifique (pour les raccourcis 1 à 9)
    pub fn go_to_workspace(&mut self, index: usize) {
        if index < self.workspaces.len() {
            self.active_workspace = index;
        }
    }

    fn toggle_diff_mode(&mut self) {
        let workspace = &mut self.workspaces[self.active_workspace];
        workspace.is_diff_mode = !workspace.is_diff_mode;
        if workspace.is_diff_mode {
            let mut view_count = 0;
            let mut active_idx = None;
            Self::find_active_idx(&workspace.root, &mut view_count, &mut active_idx);
            if view_count < 2 {
                self.split_active_view(SplitDirection::Vertical);
                self.cycle_focus();
                self.next_tab_action();
            }
        }
    }
    pub fn draw(&mut self) -> std::io::Result<()> {
        let (cols, rows) = size()?;

        // On récupère la sortie standard
        let stdout_handle = stdout();

        // NOUVEAU : On crée un buffer de 8 Mégaoctets !
        // Rien ne partira vers l'écran avant que tu ne l'autorises.
        let mut stdout = BufWriter::with_capacity(8 * 1024 * 1024, stdout_handle);

        // Nettoyage de l'écran avant le rendu (gardé en mémoire, sans clignoter)
        queue!(stdout, Clear(ClearType::All))?;

        // Rendu de l'indicateur de workspace en haut à droite
        let workspace = &self.workspaces[self.active_workspace];
        let ws_text = if let Some(files) = &workspace.directory_files {
            format!(
                "[W{}/{} P{}/{}]",
                self.active_workspace + 1,
                self.workspaces.len(),
                workspace.directory_page + 1,
                files.len().div_ceil(4).max(1)
            )
        } else {
            format!("[W{}/{}]", self.active_workspace + 1, self.workspaces.len())
        };
        let x_pos = cols.saturating_sub(ws_text.len() as u16);
        queue!(
            stdout,
            crossterm::cursor::MoveTo(x_pos, 0),
            SetForegroundColor(Color::DarkGrey),
            Print(ws_text),
            ResetColor
        )?;

        // Reserve the last row for the status bar.
        let area = Rect {
            x: 0,
            y: 2,
            width: cols,
            height: rows.saturating_sub(3),
        };

        // Lancement du rendu récursif depuis la racine du workspace actif
        self.draw_workspace(area, &mut stdout)?;

        if self.directory_prompt.is_some() {
            self.draw_directory_prompt(area, &mut stdout)?;
        } else if self.file_search.is_some() {
            self.draw_file_search(area, &mut stdout)?;
        }
        let active_view = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|workspace| Self::find_active_view(&workspace.root));
        let active_search = active_view.and_then(View::current_search);
        let query = active_search.map_or("", |search| search.query.as_str());
        let mut match_count = 0;
        let mut selected_index = None;
        let mut valid_regex = true;
        let mut status = "No file".to_string();
        if let Some(workspace) = self.workspaces.get(self.active_workspace)
            && let Some(view) = Self::find_active_view(&workspace.root)
            && let Some(hash) = view.get_active_tab_hash()
            && let Some(buffer) = self.buffers.get(hash)
        {
            status = format!(
                "{}  ·  line {}/{}",
                buffer.original_name,
                if buffer.lines.is_empty() {
                    0
                } else {
                    view.scroll_offset.saturating_add(1).min(buffer.lines.len())
                },
                buffer.lines.len()
            );
        }
        if !query.is_empty() {
            match Regex::new(query) {
                Ok(re) => {
                    if let Some(workspace) = self.workspaces.get(self.active_workspace)
                        && let Some(view) = Self::find_active_view(&workspace.root)
                        && let Some(hash) = view.get_active_tab_hash()
                        && let Some(buffer) = self.buffers.get(hash)
                    {
                        for item in search::matches(&buffer.lines, &re) {
                            match_count += 1;
                            if active_search.and_then(|search| search.selection) == Some(item)
                                && item.line == view.scroll_offset
                            {
                                selected_index = Some(match_count);
                            }
                        }
                    }
                }
                Err(_) => valid_regex = false,
            }
        }
        let right = if let Some(notice) = &self.notice {
            notice.clone()
        } else if self.url_prompt.is_some() {
            String::new()
        } else if self.directory_prompt.is_some() {
            "Enter open · Esc cancel".to_string()
        } else if self.file_search.is_some() {
            "Up/Down · Enter open · Esc cancel".to_string()
        } else if self.window_mode {
            "Tab pane · Alt+w/Esc exit".to_string()
        } else if !query.is_empty() {
            if !valid_regex {
                "Invalid regex".to_string()
            } else if match_count == 0 {
                "No results".to_string()
            } else if let Some(index) = selected_index {
                format!("{index}/{match_count} matches")
            } else {
                format!("{match_count} matches")
            }
        } else if self.zen_mode {
            "Zen · Alt+h/j/k/l pane · Alt+z exit".to_string()
        } else if workspace.skipped_files > 0 {
            format!("{} skipped · see stderr", workspace.skipped_files)
        } else if workspace.directory_files.is_some() {
            "Alt+w Tab pane · PgUp/PgDn pages".to_string()
        } else {
            "Alt+w Tab pane · / search · q quit".to_string()
        };
        if let Some(url) = &self.url_prompt {
            status = format!(" {url}");
        } else if let Some(path) = &self.directory_prompt {
            status = format!("Open directory: {path}");
        } else if let Some(file_search) = &self.file_search {
            status = format!("Find file: {}", file_search.query);
        } else if self.is_searching || !query.is_empty() {
            status = format!("/{query}");
        }
        let mode = self.mode_label();
        status = format!("{mode} {status}");
        let clock = chrono::Local::now().format("%H:%M:%S").to_string();
        let show_clock = cols as usize >= mode.len() + clock.len() + 4;
        let bar_width = if show_clock {
            (cols as usize).saturating_sub(clock.len() + 1)
        } else {
            cols as usize
        };
        let available_right = bar_width.saturating_sub(mode.len().min(bar_width) + 1);
        let right: String = right.chars().take(available_right).collect();
        let left_width = if right.is_empty() {
            bar_width
        } else {
            bar_width.saturating_sub(right.chars().count() + 1)
        };
        let left: String = status.chars().take(left_width).collect();

        queue!(
            stdout,
            crossterm::cursor::MoveTo(0, rows - 1),
            SetBackgroundColor(Color::Rgb {
                r: 36,
                g: 36,
                b: 36
            }),
            SetForegroundColor(Color::Rgb {
                r: 153,
                g: 193,
                b: 241,
            }),
            Clear(ClearType::CurrentLine),
            Print(left),
        )?;
        if !right.is_empty() {
            queue!(
                stdout,
                crossterm::cursor::MoveTo(
                    bar_width.saturating_sub(right.chars().count()) as u16,
                    rows - 1
                ),
                SetForegroundColor(if valid_regex && self.notice.is_none() {
                    Color::Rgb {
                        r: 153,
                        g: 193,
                        b: 241,
                    }
                } else {
                    Color::Red
                }),
                Print(right),
            )?;
        }
        if show_clock {
            queue!(
                stdout,
                crossterm::cursor::MoveTo(cols.saturating_sub(clock.len() as u16), rows - 1),
                SetForegroundColor(Color::Rgb {
                    r: 153,
                    g: 193,
                    b: 241,
                }),
                Print(clock),
            )?;
        }
        queue!(stdout, ResetColor)?;
        stdout.flush()
    }

    fn draw_workspace(&self, area: Rect, stdout: &mut impl Write) -> std::io::Result<()> {
        let root = &self.workspaces[self.active_workspace].root;
        if self.zen_mode {
            if let Some(view) = Self::find_active_view(root) {
                let width = area.width.min(120);
                let centered = Rect {
                    x: area.x + (area.width - width) / 2,
                    width,
                    ..area
                };
                self.draw_node(&SplitNode::Leaf(view.clone()), centered, stdout)?;
            }
        } else {
            self.draw_node(root, area, stdout)?;
        }
        Ok(())
    }

    fn draw_file_search(&self, area: Rect, stdout: &mut impl Write) -> std::io::Result<()> {
        let Some(search) = &self.file_search else {
            return Ok(());
        };
        let width = area.width.min(70);
        let height = area.height.min(12);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let x = area.x + (area.width - width) / 2;
        let y = area.y + (area.height - height) / 2;
        let matches = self.matching_directory_files(&search.query);
        let visible = height.saturating_sub(1) as usize;
        let start = if visible == 0 {
            0
        } else {
            search.selected.saturating_add(1).saturating_sub(visible)
        };
        for row in 0..height {
            queue!(
                stdout,
                crossterm::cursor::MoveTo(x, y + row),
                SetBackgroundColor(Color::Rgb {
                    r: 36,
                    g: 36,
                    b: 36
                }),
                SetForegroundColor(Color::White),
                Print(" ".repeat(width as usize)),
                crossterm::cursor::MoveTo(x, y + row)
            )?;
            let text = if row == 0 {
                format!("Find file: {}", search.query)
            } else if matches.is_empty() && row == 1 {
                "No matching files".to_string()
            } else if let Some(index) = matches.get(start + row as usize - 1) {
                if start + row as usize - 1 == search.selected {
                    queue!(stdout, SetBackgroundColor(Color::DarkBlue))?;
                }
                let hash = &self.workspaces[self.active_workspace]
                    .directory_files
                    .as_ref()
                    .expect("directory search")[*index];
                format!(
                    "{} {}",
                    if start + row as usize - 1 == search.selected {
                        ">"
                    } else {
                        " "
                    },
                    self.buffers[hash].original_name
                )
            } else {
                String::new()
            };
            queue!(
                stdout,
                Print(text.chars().take(width as usize).collect::<String>()),
                ResetColor
            )?;
        }
        Ok(())
    }

    fn draw_directory_prompt(&self, area: Rect, stdout: &mut impl Write) -> std::io::Result<()> {
        let Some(path) = &self.directory_prompt else {
            return Ok(());
        };
        let width = area.width.min(80);
        let height = area.height.min(4);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let x = area.x + (area.width - width) / 2;
        let y = area.y + (area.height - height) / 2;
        let max_chars = width.saturating_sub(2) as usize;
        let tail: String = path
            .chars()
            .rev()
            .take(max_chars)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let input = format!(
            "{}{}",
            if path.chars().count() > max_chars {
                "< "
            } else {
                "> "
            },
            tail
        );
        for row in 0..height {
            let text = match row {
                0 => "Open directory".to_string(),
                1 => input.clone(),
                2 => "Enter: open  Esc: cancel".to_string(),
                _ => self.notice.clone().unwrap_or_default(),
            };
            queue!(
                stdout,
                crossterm::cursor::MoveTo(x, y + row),
                SetBackgroundColor(Color::Rgb {
                    r: 36,
                    g: 36,
                    b: 36
                }),
                SetForegroundColor(if row == 3 && self.notice.is_some() {
                    Color::Red
                } else {
                    Color::White
                }),
                Print(" ".repeat(width as usize)),
                crossterm::cursor::MoveTo(x, y + row),
                Print(text.chars().take(width as usize).collect::<String>()),
                ResetColor
            )?;
        }
        Ok(())
    }

    fn draw_node(
        &self,
        node: &SplitNode,
        area: Rect,
        stdout: &mut impl Write, // <--- Modification ici ! On remplace std::io::Stdout
    ) -> std::io::Result<()> {
        match node {
            SplitNode::Leaf(view) => {
                if area.width == 0 || area.height == 0 {
                    return Ok(());
                }
                // 1. Rendu des onglets pour cette vue
                let mut x_offset = area.x;
                if view.is_active {
                    queue!(
                        stdout,
                        crossterm::cursor::MoveTo(area.x, area.y),
                        SetBackgroundColor(Color::Rgb {
                            r: 36,
                            g: 36,
                            b: 36
                        }),
                        SetForegroundColor(Color::Rgb {
                            r: 153,
                            g: 193,
                            b: 241
                        }),
                        Print("▶ "),
                        ResetColor
                    )?;
                    x_offset += 2;
                }
                if view.tabs.is_empty()
                    && self.workspaces[self.active_workspace]
                        .directory_files
                        .is_some()
                {
                    queue!(
                        stdout,
                        crossterm::cursor::MoveTo(x_offset, area.y),
                        SetForegroundColor(Color::DarkGrey),
                        Print("[empty]"),
                        ResetColor
                    )?;
                }
                for (i, tab_hash) in view.tabs.iter().enumerate() {
                    let remaining = area.x.saturating_add(area.width).saturating_sub(x_offset);
                    if remaining == 0 {
                        break;
                    }
                    let text = if self.show_filenames {
                        &self.buffers[tab_hash].original_name
                    } else {
                        tab_hash
                    };
                    let text: String = text.chars().take(remaining as usize).collect();

                    queue!(stdout, crossterm::cursor::MoveTo(x_offset, area.y))?;
                    if i == view.active_tab {
                        queue!(
                            stdout,
                            SetForegroundColor(Color::White),
                            SetAttribute(Attribute::Underlined),
                            Print(&text),
                            ResetColor,
                            SetAttribute(Attribute::NoUnderline)
                        )?;
                    } else {
                        queue!(
                            stdout,
                            SetForegroundColor(Color::DarkGrey),
                            Print(&text),
                            ResetColor
                        )?;
                    }
                    x_offset = x_offset.saturating_add(text.chars().count() as u16 + 1);
                }

                // 2. PRÉPARATION DU CONTENU (Side-by-Side Diff ou Normal)
                let content_height = area.height.saturating_sub(1) as usize;
                let mut rendered_lines: Vec<(String, Color, Option<usize>)> = Vec::new();
                let mut is_diff_rendered = false;

                if self.workspaces[self.active_workspace].is_diff_mode
                    && let Some((b1, b2)) = self.get_diff_buffers()
                {
                    let current_hash = view.get_active_tab_hash();

                    // On identifie les deux volets principaux
                    let mut views = Vec::new();
                    Self::collect_views(&self.workspaces[self.active_workspace].root, &mut views);

                    let hash_left = views.first().and_then(|v| v.get_active_tab_hash());
                    let hash_right = views.get(1).and_then(|v| v.get_active_tab_hash());

                    let is_left = current_hash == hash_left;
                    let is_right = current_hash == hash_right;

                    // Si la vue courante fait partie du diff, on calcule et on aligne
                    if is_left || is_right {
                        is_diff_rendered = true;
                        let t1 = b1.lines.join("\n");
                        let t2 = b2.lines.join("\n");
                        let diff = TextDiff::from_lines(&t1, &t2);
                        let mut left_line = 0;
                        let mut right_line = 0;

                        for change in diff.iter_all_changes() {
                            // On nettoie les retours à la ligne pour le rendu
                            let val = change.value().trim_end_matches(['\r', '\n']).to_string();

                            let left_number = if change.tag() != ChangeTag::Insert {
                                left_line += 1;
                                Some(left_line)
                            } else {
                                None
                            };
                            let right_number = if change.tag() != ChangeTag::Delete {
                                right_line += 1;
                                Some(right_line)
                            } else {
                                None
                            };
                            match change.tag() {
                                ChangeTag::Equal => rendered_lines.push((
                                    val,
                                    Color::Reset,
                                    if is_left { left_number } else { right_number },
                                )),
                                ChangeTag::Delete => {
                                    if is_left {
                                        rendered_lines.push((val, Color::Red, left_number));
                                    } else {
                                        rendered_lines.push(("".to_string(), Color::Reset, None)); // Ligne vide d'alignement
                                    }
                                }
                                ChangeTag::Insert => {
                                    if is_left {
                                        rendered_lines.push(("".to_string(), Color::Reset, None)); // Ligne vide d'alignement
                                    } else {
                                        rendered_lines.push((val, Color::Green, right_number));
                                    }
                                }
                            }
                        }
                    }
                }

                // Si le mode diff est désactivé ou qu'on n'a pas 2 volets valides, comportement normal
                if !is_diff_rendered
                    && let Some(buffer) = self
                        .buffers
                        .get(view.get_active_tab_hash().unwrap_or(&"".to_string()))
                {
                    for (index, line) in buffer.lines.iter().enumerate() {
                        rendered_lines.push((line.clone(), Color::Reset, Some(index + 1)));
                    }
                }
                // 3. RENDU DES LIGNES (Vertical ou Horizontal)
                let active_search = view.is_active.then(|| view.current_search()).flatten();
                let search_re = active_search
                    .filter(|search| !search.query.is_empty())
                    .and_then(|search| Regex::new(&search.query).ok());
                let fallback_hash = String::new();
                let active_hash = view.get_active_tab_hash().unwrap_or(&fallback_hash);
                let number_width = self
                    .buffers
                    .get(active_hash)
                    .map_or(1, |buffer| buffer.lines.len().max(1).to_string().len());
                let gutter = if self.show_line_numbers && area.width as usize > number_width + 1 {
                    number_width + 1
                } else {
                    0
                };
                let content_width = area.width as usize - gutter;
                let extension = if let Some(buffer) = self.buffers.get(active_hash) {
                    // On extrait l'extension (ex: "rs", "toml", "md"), sinon on utilise "txt"
                    buffer
                        .original_path
                        .as_ref()
                        .and_then(|path| path.extension())
                        .and_then(|ext| ext.to_str())
                        .unwrap_or("txt")
                } else {
                    "txt"
                };
                let syntax = self
                    .ps
                    .find_syntax_by_extension(extension)
                    .unwrap_or_else(|| self.ps.find_syntax_plain_text());
                let mut h = HighlightLines::new(syntax, &self.ts.themes["nord"]);

                // 2. PRÉCHAUFFAGE : On lit toutes les lignes cachées au-dessus de l'écran
                let tree_highlights = (!is_diff_rendered)
                    .then(|| {
                        self.buffers
                            .get(active_hash)
                            .and_then(|buffer| buffer.highlights.as_ref())
                    })
                    .flatten();
                if tree_highlights.is_none()
                    && let Some(hash) = view.get_active_tab_hash()
                    && let Some(buffer) = self.buffers.get(hash)
                {
                    for line in buffer.lines.iter().take(view.scroll_offset) {
                        // On traite la ligne pour mettre à jour l'état de syntect, mais on ne l'affiche pas
                        let _ = h.highlight_line(line, &self.ps);
                    }
                }
                // --- MODE NORMAL (Horizontal) - Ton code actuel ---
                let visible_lines = rendered_lines
                    .iter()
                    .skip(view.scroll_offset)
                    .take(content_height);

                // On prépare la coloration en fonction du langage (ici forcé en Rust pour l'exemple)
                // Dans l'idéal, tu pourrais extraire l'extension depuis buffer.original_name

                for (i, (line, base_color, line_number)) in visible_lines.enumerate() {
                    queue!(
                        stdout,
                        crossterm::cursor::MoveTo(area.x, area.y + 1 + i as u16)
                    )?;
                    if gutter > 0 {
                        let number = line_number.map_or(String::new(), |number| number.to_string());
                        queue!(
                            stdout,
                            SetForegroundColor(Color::DarkGrey),
                            Print(format!("{number:>number_width$} ")),
                            ResetColor
                        )?;
                    }

                    let truncated: String = line
                        .chars()
                        .skip(view.scroll_x)
                        .take(content_width)
                        .collect();
                    let start_byte = line
                        .char_indices()
                        .nth(view.scroll_x)
                        .map_or(line.len(), |(offset, _)| offset);

                    // On vérifie si la ligne contient une occurrence de la recherche
                    let end_byte = start_byte + truncated.len();
                    let is_search_match = search_re.as_ref().is_some_and(|re| {
                        search::visible_matches(line, re, start_byte, end_byte)
                            .next()
                            .is_some()
                    });

                    if let Some(spans) =
                        tree_highlights.and_then(|lines| lines.get(view.scroll_offset + i))
                    {
                        let matches: Vec<_> = search_re
                            .as_ref()
                            .map(|re| {
                                search::visible_matches(line, re, start_byte, end_byte).collect()
                            })
                            .unwrap_or_default();
                        let mut span_index = 0;
                        let mut previous = None;
                        let mut text = String::new();
                        for (offset, character) in truncated.char_indices() {
                            let byte = start_byte + offset;
                            while span_index < spans.len() && spans[span_index].range.end <= byte {
                                span_index += 1;
                            }
                            let foreground = spans
                                .get(span_index)
                                .filter(|span| span.range.contains(&byte))
                                .map_or(
                                    Color::Rgb {
                                        r: 212,
                                        g: 212,
                                        b: 212,
                                    },
                                    |span| span.color,
                                );
                            let matched = matches
                                .iter()
                                .find(|item| item.start() <= byte && byte < item.end());
                            let background = matched.map(|item| {
                                if active_search
                                    .and_then(|search| search.selection)
                                    .is_some_and(|selected| {
                                        selected.line == view.scroll_offset + i
                                            && selected.start == item.start()
                                            && selected.end == item.end()
                                    })
                                {
                                    Color::Rgb {
                                        r: 153,
                                        g: 193,
                                        b: 241,
                                    }
                                } else {
                                    Color::White
                                }
                            });
                            let style = (
                                if background.is_some() {
                                    Color::Black
                                } else {
                                    foreground
                                },
                                background,
                            );
                            if previous.is_some_and(|old| old != style) {
                                queue!(stdout, Print(&text))?;
                                text.clear();
                            }
                            if previous != Some(style) {
                                queue!(stdout, ResetColor, SetForegroundColor(style.0))?;
                                if let Some(background) = style.1 {
                                    queue!(stdout, SetBackgroundColor(background))?;
                                }
                                previous = Some(style);
                            }
                            text.push(character);
                        }
                        queue!(stdout, Print(text))?;
                    } else if is_search_match {
                        // --- 1. SURLIGNAGE DE LA RECHERCHE ---
                        let re = search_re.as_ref().unwrap();
                        h.highlight_line(line, &self.ps)
                            .map_err(std::io::Error::other)?;
                        let mut last_end = 0;
                        for mat in search::visible_matches(line, re, start_byte, end_byte) {
                            let start = mat.start().max(start_byte) - start_byte;
                            let end = mat.end().min(end_byte) - start_byte;

                            if start > last_end {
                                if *base_color != Color::Reset {
                                    queue!(stdout, SetForegroundColor(*base_color))?;
                                } else {
                                    queue!(stdout, ResetColor)?;
                                }
                                queue!(stdout, Print(&truncated[last_end..start]))?;
                            }

                            queue!(
                                stdout,
                                SetForegroundColor(Color::Black),
                                SetBackgroundColor(
                                    if active_search
                                        .and_then(|search| search.selection)
                                        .is_some_and(|selected| {
                                            selected.line == view.scroll_offset + i
                                                && selected.start == mat.start()
                                                && selected.end == mat.end()
                                        })
                                    {
                                        Color::Rgb {
                                            r: 153,
                                            g: 193,
                                            b: 241,
                                        }
                                    } else {
                                        Color::White
                                    }
                                ),
                                Print(&truncated[start..end]),
                                ResetColor
                            )?;

                            last_end = end;
                        }
                        if last_end < truncated.len() {
                            if *base_color != Color::Reset {
                                queue!(stdout, SetForegroundColor(*base_color))?;
                            } else {
                                queue!(stdout, ResetColor)?;
                            }
                            queue!(stdout, Print(&truncated[last_end..]))?;
                        }
                    } else if *base_color != Color::Reset {
                        // --- 2. MODE DIFF (Rouge / Vert) ---
                        queue!(stdout, SetForegroundColor(*base_color), Print(&truncated))?;
                    } else {
                        // --- 3. COLORATION SYNTAXIQUE (Nord) ---
                        let ranges: Vec<(syntect::highlighting::Style, &str)> = h
                            .highlight_line(line, &self.ps)
                            .map_err(std::io::Error::other)?;

                        let mut chars_skipped = 0;
                        let mut chars_printed = 0;
                        let max_width = content_width;

                        for (style, text) in ranges {
                            if chars_printed >= max_width {
                                break;
                            }

                            let mut display_text = String::new();
                            for c in text.chars() {
                                if chars_skipped < view.scroll_x {
                                    chars_skipped += 1;
                                } else if chars_printed < max_width {
                                    display_text.push(c);
                                    chars_printed += 1;
                                }
                            }

                            if !display_text.is_empty() {
                                let fg = Color::Rgb {
                                    r: style.foreground.r,
                                    g: style.foreground.g,
                                    b: style.foreground.b,
                                };
                                queue!(stdout, SetForegroundColor(fg), Print(display_text))?;
                            }
                        }
                    }

                    // On s'assure toujours de réinitialiser la couleur à la fin de la ligne
                    queue!(stdout, ResetColor)?;
                }
            }
            SplitNode::Split {
                direction,
                left,
                right,
                ratio,
            } => {
                // Diviser la zone en deux et appeler récursivement
                let (rect1, rect2) = area.split(*direction, *ratio);
                self.draw_node(left, rect1, stdout)?;
                self.draw_node(right, rect2, stdout)?;
            }
        }
        Ok(())
    }

    /// Récupère les deux buffers si le workspace est divisé en deux panes
    pub fn get_diff_buffers(&self) -> Option<(&Buffer, &Buffer)> {
        let workspace = self.workspaces.get(self.active_workspace)?;

        // On a besoin d'une fonction pour extraire les deux feuilles d'un split
        // Si ton arbre est complexe, on se contente de chercher les deux premières feuilles
        let mut views = Vec::new();
        Self::collect_views(&workspace.root, &mut views);

        if views.len() >= 2 {
            let hash1 = views[0].get_active_tab_hash()?;
            let hash2 = views[1].get_active_tab_hash()?;

            return Some((self.buffers.get(hash1)?, self.buffers.get(hash2)?));
        }
        None
    }

    fn collect_views<'a>(node: &'a SplitNode, views: &mut Vec<&'a View>) {
        match node {
            SplitNode::Leaf(view) => views.push(view),
            SplitNode::Split { left, right, .. } => {
                Self::collect_views(left, views);
                Self::collect_views(right, views);
            }
        }
    }

    pub fn close_active_view(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            // On extrait l'arbre actuel pour le manipuler
            let current_root = std::mem::take(&mut workspace.root);

            // On reconstruit l'arbre en supprimant la vue active
            if let Some(new_root) = Self::recursive_close(current_root) {
                workspace.root = new_root;

                // IMPORTANT : On vient de détruire la fenêtre qui avait le focus.
                // Il faut obligatoirement redonner le focus à une autre fenêtre, sinon l'application gèlera.
                Self::force_focus_first(&mut workspace.root);
            } else {
                // S'il n'y avait qu'une seule fenêtre et qu'on la ferme, on recrée une vue vide par défaut.
                workspace.root = SplitNode::default();
            }
        }
    }

    fn recursive_close(node: SplitNode) -> Option<SplitNode> {
        match node {
            SplitNode::Leaf(view) => {
                // Si c'est la vue active, on renvoie None pour exiger sa destruction
                if view.is_active {
                    None
                } else {
                    Some(SplitNode::Leaf(view))
                }
            }
            SplitNode::Split {
                direction,
                left,
                right,
                ratio,
            } => {
                let new_left = Self::recursive_close(*left);
                let new_right = Self::recursive_close(*right);

                match (new_left, new_right) {
                    (Some(l), Some(r)) => {
                        // Aucun des enfants n'a été fermé, on reconstruit le split intact
                        Some(SplitNode::Split {
                            direction,
                            left: Box::new(l),
                            right: Box::new(r),
                            ratio,
                        })
                    }
                    (Some(l), None) => Some(l), // Le côté droit a été fermé, le côté gauche remonte pour remplacer le split
                    (None, Some(r)) => Some(r), // Le côté gauche a été fermé, le côté droit remonte
                    (None, None) => None,       // Cas extrême (ne devrait pas arriver)
                }
            }
        }
    }

    // Fonction de secours qui donne le focus à la première vue trouvée
    fn force_focus_first(node: &mut SplitNode) -> bool {
        match node {
            SplitNode::Leaf(view) => {
                view.is_active = true;
                true // Focus réattribué avec succès
            }
            SplitNode::Split { left, right, .. } => {
                // On tente de donner le focus à gauche d'abord, puis à droite
                if Self::force_focus_first(left) {
                    return true;
                }
                Self::force_focus_first(right)
            }
        }
    }

    pub fn add_workspaces(&mut self) -> &mut Self {
        self.workspaces.push(Workspace::default());
        self
    }
    fn add_buffer(
        &mut self,
        name: String,
        path: Option<PathBuf>,
        content: String,
        last_modified: SystemTime,
    ) -> Result<String, String> {
        let base = hash(content.as_bytes());
        let mut h = base.clone();
        let mut suffix = 1;
        while let Some(existing) = self.buffers.get(&h) {
            if path.is_some() && existing.original_path == path {
                return Ok(h);
            }
            h = format!("{base}-{suffix}");
            suffix += 1;
        }
        let lines: Vec<String> = content.lines().map(str::to_string).collect();
        let highlights = highlight::parse(path.as_deref(), &lines)
            .map_err(|error| format!("{name}: {error}"))?;
        self.buffers.insert(
            h.clone(),
            Buffer {
                source_url: None,
                original_name: name,
                original_path: path,
                lines,
                highlights,
                last_modified,
            },
        );
        if !self.workspaces.is_empty()
            && let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
            && !view.tabs.contains(&h)
        {
            view.tabs.push(h.clone());
            // On donne automatiquement le focus au nouvel onglet
            view.active_tab = view.tabs.len() - 1;
        }
        Ok(h)
    }

    pub fn add_file(&mut self, file: &Path) -> Result<String, String> {
        let name = file
            .file_name()
            .ok_or_else(|| format!("Invalid file name: {}", file.display()))?
            .to_string_lossy()
            .into_owned();
        let content = fs::read_to_string(file)
            .map_err(|error| format!("Cannot read {} as UTF-8 text: {error}", file.display()))?;
        if content.contains('\0') {
            return Err(format!(
                "Cannot display {}: contains NUL bytes",
                file.display()
            ));
        }
        let modified = fs::metadata(file)
            .and_then(|m| m.modified())
            .map_err(|error| format!("Cannot read metadata for {}: {error}", file.display()))?;
        self.add_buffer(name, Some(file.to_path_buf()), content, modified)
    }

    pub fn open_directory(&mut self, directory: &Path) -> Result<(), String> {
        let directory = fs::canonicalize(directory)
            .map_err(|error| format!("Cannot open directory: {error} ({})", directory.display()))?;
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("Cannot read directory: {error} ({})", directory.display()))?;
        let mut paths = Vec::new();
        let mut skipped_files = 0;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    eprintln!("xwq: skipped entry in {}: {error}", directory.display());
                    skipped_files += 1;
                    continue;
                }
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(error) => {
                    eprintln!("xwq: skipped {}: {error}", entry.path().display());
                    skipped_files += 1;
                    continue;
                }
            };
            if kind.is_file() {
                paths.push(entry.path());
            }
        }
        paths.sort();
        let mut files = Vec::new();
        for path in paths {
            match self.add_file(&path) {
                Ok(hash) => files.push(hash),
                Err(error) => {
                    eprintln!("xwq: skipped: {error}");
                    skipped_files += 1;
                }
            }
        }
        let workspace = &mut self.workspaces[self.active_workspace];
        workspace.directory_files = Some(files);
        workspace.directory_page = 0;
        workspace.directory_path = Some(directory);
        workspace.skipped_files = skipped_files;
        self.update_directory_grid();
        Ok(())
    }

    fn open_new_directory(&mut self, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("Enter a directory path".into());
        }
        let path = if path == "~" || path.starts_with("~/") {
            let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
            PathBuf::from(home).join(path.strip_prefix("~/").unwrap_or(""))
        } else {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else if let Some(base) = &self.workspaces[self.active_workspace].directory_path {
                base.join(path)
            } else {
                std::env::current_dir()
                    .map_err(|error| format!("Cannot determine current directory: {error}"))?
                    .join(path)
            }
        };
        let previous = self.active_workspace;
        self.add_workspaces();
        self.active_workspace = self.workspaces.len() - 1;
        if let Err(error) = self.open_directory(&path) {
            self.workspaces.pop();
            self.active_workspace = previous;
            return Err(error);
        }
        Ok(())
    }

    fn update_directory_grid(&mut self) {
        let Some(workspace) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        let Some(files) = &workspace.directory_files else {
            return;
        };
        let page = workspace.directory_page;
        let view = |index: usize| {
            let mut view = View {
                is_active: index == 0,
                ..View::default()
            };
            if let Some(hash) = files.get(page * 4 + index) {
                view.tabs.push(hash.clone());
            }
            SplitNode::Leaf(view)
        };
        let column = |top, bottom| SplitNode::Split {
            direction: SplitDirection::Horizontal,
            ratio: 0.5,
            left: Box::new(top),
            right: Box::new(bottom),
        };
        workspace.root = SplitNode::Split {
            direction: SplitDirection::Vertical,
            ratio: 0.5,
            left: Box::new(column(view(0), view(2))),
            right: Box::new(column(view(1), view(3))),
        };
    }

    fn change_directory_page(&mut self, forward: bool) {
        let workspace = &mut self.workspaces[self.active_workspace];
        let Some(files) = &workspace.directory_files else {
            return;
        };
        let pages = files.len().div_ceil(4).max(1);
        workspace.directory_page = if forward {
            (workspace.directory_page + 1).min(pages - 1)
        } else {
            workspace.directory_page.saturating_sub(1)
        };
        self.update_directory_grid();
    }

    fn invalidate_search_selections(&mut self, changed: &[String]) {
        for workspace in &mut self.workspaces {
            let mut views = Vec::new();
            Self::collect_views_mut(&mut workspace.root, &mut views);
            for view in views {
                for hash in changed {
                    if let Some(search) = view.searches.get_mut(hash) {
                        search.selection = None;
                    }
                }
            }
        }
    }

    fn collect_views_mut<'a>(node: &'a mut SplitNode, views: &mut Vec<&'a mut View>) {
        match node {
            SplitNode::Leaf(view) => views.push(view),
            SplitNode::Split { left, right, .. } => {
                Self::collect_views_mut(left, views);
                Self::collect_views_mut(right, views);
            }
        }
    }

    pub fn make(&mut self) -> &mut Self {
        self
    }

    pub fn find_active_view_mut(node: &mut SplitNode) -> Option<&mut View> {
        match node {
            SplitNode::Leaf(view) => {
                if view.is_active {
                    Some(view)
                } else {
                    None
                }
            }
            SplitNode::Split { left, right, .. } => {
                if let Some(v) = Self::find_active_view_mut(left) {
                    return Some(v);
                }
                Self::find_active_view_mut(right)
            }
        }
    }
    // Remplace add_stdin(&mut self) dans src/app/mod.rs :
    pub fn add_stdin(&mut self) -> Result<(), String> {
        if !stdin().is_terminal() {
            let h = self.add_buffer("stdin".into(), None, String::new(), SystemTime::UNIX_EPOCH)?;
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                use std::io::BufRead;
                let reader = std::io::BufReader::new(stdin());
                for line in reader.lines() {
                    match line {
                        Ok(text) if text.contains('\0') => {
                            let _ = tx.send(Err("Cannot display stdin: contains NUL bytes".into()));
                            break;
                        }
                        Ok(text) => {
                            if tx.send(Ok(text)).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(format!("Cannot read stdin: {err}")));
                            break;
                        }
                    }
                }
            });
            self.stdin_rx = Some(rx);
            let _ = h;
        }
        Ok(())
    }
    fn recursive_adjust_ratio(node: &mut SplitNode, delta: f32) -> bool {
        match node {
            SplitNode::Leaf(view) => {
                // Si c'est la vue active, on signale au nœud parent qu'il doit s'ajuster
                view.is_active
            }
            SplitNode::Split {
                left, right, ratio, ..
            } => {
                // On fouille dans la branche de gauche puis celle de droite
                let found_in_left = Self::recursive_adjust_ratio(left, delta);
                let found_in_right = Self::recursive_adjust_ratio(right, delta);

                // Si l'un des enfants DIRECTS est la vue active, c'est ce split qu'on modifie
                if found_in_left || found_in_right {
                    // On applique le delta et on utilise clamp pour la sécurité
                    *ratio = (*ratio + delta).clamp(0.1, 0.9);

                    // On retourne false pour arrêter la propagation du signal.
                    // Ainsi, les "grands-parents" ne se redimensionneront pas.
                    return false;
                }

                // Si on n'a rien trouvé à ce niveau, on continue de renvoyer false
                false
            }
        }
    }
    pub fn adjust_active_ratio(&mut self, delta: f32) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            // On lance la recherche et l'ajustement depuis la racine du workspace
            Self::recursive_adjust_ratio(&mut workspace.root, delta);
        }
    }

    fn refresh_buffers(&mut self) -> bool {
        let mut changed = Vec::new();
        let mut redraw = false;
        for (hash, buffer) in self.buffers.iter_mut() {
            if let Some(path) = &buffer.original_path
                && let Ok(metadata) = std::fs::metadata(path)
                && let Ok(modified) = metadata.modified()
                && modified > buffer.last_modified
                && let Ok(new_content) = std::fs::read_to_string(path)
            {
                let lines: Vec<String> = new_content.lines().map(str::to_string).collect();
                buffer.last_modified = modified;
                match highlight::parse(Some(path), &lines) {
                    Ok(highlights) => {
                        buffer.lines = lines;
                        buffer.highlights = highlights;
                        changed.push(hash.clone());
                    }
                    Err(error) => {
                        let message = format!("{}: {error}", path.display());
                        eprintln!("xwq: {message}");
                        self.notice = Some(format!("Reload failed: {message}"));
                    }
                }
                redraw = true;
            }
        }
        if !changed.is_empty() {
            self.invalidate_search_selections(&changed);
        }
        redraw
    }

    fn poll_stdin(&mut self) -> bool {
        // Dans poll_stdin(&mut self) (lorsqu'une ligne `line` arrive) :
        let mut updated = false;
        let Some(rx) = &self.stdin_rx else {
            return false;
        };
        let mut disconnected = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Ok(line) => {
                    if let Some(buf) = self
                        .buffers
                        .values_mut()
                        .find(|b| b.original_name == "stdin")
                    {
                        let (clean_line, spans) = highlight::parse_ansi(&line);
                        buf.lines.push(clean_line);
                        buf.highlights.get_or_insert_with(Vec::new).push(spans);
                        updated = true;
                    }
                }
                Err(err) => {
                    self.notice = Some(err);
                    disconnected = true;
                    updated = true;
                    break;
                }
            }
        }
        if matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ) || disconnected
        {
            self.stdin_rx = None;
        }
        self.sync_following_views();
        updated
    }

    pub fn run(&mut self) -> ExitCode {
        let mut stdout = stdout();

        enable_raw_mode().expect("Raw mode");
        execute!(stdout, EnterAlternateScreen, crossterm::cursor::Hide).ok();
        let mut needs_redraw = true;
        // --- 2. BOUCLE PRINCIPALE ---
        loop {
            // A. Rendu de l'interface
            if needs_redraw {
                self.draw().expect("Erreur de rendu");
                needs_redraw = false; // On baisse le drapeau une fois l'écran mis à jour
            }
            let current_clock = chrono::Local::now().format("%H:%M:%S").to_string(); // ou "%H:%M:%S" pour les secondes
            if current_clock != self.last_clock {
                self.last_clock = current_clock;
                needs_redraw = true;
            }
            needs_redraw |= self.refresh_buffers() || self.poll_stdin();

            needs_redraw |= self.poll_urls();

            // B. Gestion des événements clavier
            if poll(Duration::from_millis(10)).expect("msg")
                && let Ok(event) = event::read()
                && let Some(e) = event.as_key_event()
            {
                needs_redraw = true;
                self.notice = None;
                if self.url_prompt.is_some() {
                    match e.code {
                        KeyCode::Esc => self.url_prompt = None,
                        KeyCode::Enter => {
                            let raw = self
                                .url_prompt
                                .as_ref()
                                .expect("url prompt")
                                .trim()
                                .to_string();
                            if raw.is_empty() {
                                self.notice = Some("Enter a URL".into());
                            } else {
                                let url =
                                    if raw.starts_with("http://") || raw.starts_with("https://") {
                                        raw
                                    } else {
                                        format!("https://{raw}")
                                    };
                                match self.add_url(&url) {
                                    Ok(_) => self.url_prompt = None,
                                    Err(error) => self.notice = Some(error),
                                }
                            }
                        }
                        KeyCode::Backspace => {
                            self.url_prompt.as_mut().expect("url prompt").pop();
                        }
                        KeyCode::Char(c)
                            if !e
                                .modifiers
                                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                        {
                            self.url_prompt.as_mut().expect("url prompt").push(c);
                        }
                        _ => {}
                    }
                } else if self.directory_prompt.is_some() {
                    match e.code {
                        KeyCode::Esc => self.directory_prompt = None,
                        KeyCode::Enter => {
                            let path = self
                                .directory_prompt
                                .as_ref()
                                .expect("directory prompt")
                                .clone();
                            match self.open_new_directory(&path) {
                                Ok(()) => self.directory_prompt = None,
                                Err(error) => self.notice = Some(error),
                            }
                        }
                        KeyCode::Backspace => {
                            self.directory_prompt
                                .as_mut()
                                .expect("directory prompt")
                                .pop();
                        }
                        KeyCode::Char(c)
                            if !e
                                .modifiers
                                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                        {
                            self.directory_prompt
                                .as_mut()
                                .expect("directory prompt")
                                .push(c);
                        }
                        _ => {}
                    }
                } else if self.file_search.is_some() {
                    let search = self.file_search.as_ref().expect("file search");
                    let matches = self.matching_directory_files(&search.query);
                    match e.code {
                        KeyCode::Esc => self.file_search = None,
                        KeyCode::Enter => {
                            if let Some(index) = matches.get(search.selected).copied() {
                                self.file_search = None;
                                self.open_directory_match(index);
                            }
                        }
                        KeyCode::Up => {
                            let search = self.file_search.as_mut().expect("file search");
                            search.selected = search.selected.saturating_sub(1);
                        }
                        KeyCode::Down => {
                            let search = self.file_search.as_mut().expect("file search");
                            search.selected =
                                (search.selected + 1).min(matches.len().saturating_sub(1));
                        }
                        KeyCode::Backspace => {
                            let search = self.file_search.as_mut().expect("file search");
                            search.query.pop();
                            search.selected = 0;
                        }
                        KeyCode::Char(c)
                            if !e
                                .modifiers
                                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                        {
                            let search = self.file_search.as_mut().expect("file search");
                            search.query.push(c);
                            search.selected = 0;
                        }
                        _ => {}
                    }
                } else if e.modifiers == KeyModifiers::ALT && e.code == KeyCode::Char('d') {
                    self.is_searching = false;
                    self.toggle_diff_mode();
                } else if e.modifiers == KeyModifiers::ALT
                    && matches!(
                        e.code,
                        KeyCode::Char(',' | '.') | KeyCode::Left | KeyCode::Right
                    )
                {
                    self.is_searching = false;
                    self.window_mode = false;
                    if matches!(e.code, KeyCode::Char(',') | KeyCode::Left) {
                        self.previous_workspace();
                    } else {
                        self.next_workspace();
                    }
                } else if e.modifiers == KeyModifiers::ALT && e.code == KeyCode::Char('n') {
                    self.show_line_numbers = !self.show_line_numbers;
                } else if e.modifiers == KeyModifiers::ALT && e.code == KeyCode::Char('w') {
                    self.is_searching = false;
                    self.window_mode = !self.window_mode;
                } else if e.modifiers.contains(KeyModifiers::ALT)
                    && matches!(e.code, KeyCode::Char('z' | 'Z'))
                {
                    self.zen_mode = !self.zen_mode;
                } else if e.modifiers.contains(KeyModifiers::ALT)
                    && matches!(e.code, KeyCode::Char('r' | 'R'))
                {
                    let clockwise =
                        e.code == KeyCode::Char('r') && !e.modifiers.contains(KeyModifiers::SHIFT);
                    if !self.rotate_grid(clockwise) {
                        self.notice = Some("Rotation requires a 2x2 grid".into());
                    }
                } else if self.zen_mode
                    && e.modifiers.contains(KeyModifiers::ALT)
                    && let KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) = e.code
                {
                    self.move_focus(c);
                } else if self.is_searching {
                    match e.code {
                        KeyCode::Esc => self.is_searching = false,
                        KeyCode::Enter => {
                            let valid = self.active_search_mut().is_some_and(|search| {
                                search.query.is_empty() || Regex::new(&search.query).is_ok()
                            });
                            if valid {
                                self.navigate_search(Direction::Forward, true);
                                self.is_searching = false;
                            }
                        }
                        KeyCode::Backspace => {
                            if let Some(search) = self.active_search_mut() {
                                search.query.pop();
                                search.selection = None;
                            }
                        }
                        KeyCode::Char(c) => {
                            if let Some(search) = self.active_search_mut() {
                                search.query.push(c);
                                search.selection = None;
                            }
                        }
                        _ => {}
                    }
                }
                // Logique Mode Fenêtre (window_mode)
                else if self.window_mode {
                    match e.code {
                        KeyCode::Char('r') => self.toggle_layout(),
                        KeyCode::Char('v') => self.split_active_view(SplitDirection::Vertical),
                        KeyCode::Char('h') => self.split_active_view(SplitDirection::Horizontal),
                        KeyCode::Tab => self.cycle_focus(),
                        KeyCode::Char('q') => self.close_active_view(),
                        KeyCode::Esc => self.window_mode = false,
                        _ => {}
                    }
                }
                // Logique standard
                else {
                    match e.code {
                        KeyCode::Char('r') if e.modifiers.contains(KeyModifiers::CONTROL) => {
                            if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
                                && let Some(view) = Self::find_active_view_mut(&mut workspace.root)
                            {
                                view.is_rotated = !view.is_rotated;
                            }
                        }
                        KeyCode::Char('y') => {
                            self.copy_active_view_to_clipboard();
                        }
                        KeyCode::Char('/') => {
                            if let Some(search) = self.active_search_mut() {
                                *search = SearchState::default();
                                self.is_searching = true;
                            }
                        }
                        KeyCode::Char('f') if e.modifiers.is_empty() => {
                            if self.workspaces[self.active_workspace]
                                .directory_files
                                .is_some()
                            {
                                self.file_search = Some(FileSearch::default());
                            } else {
                                self.notice = Some("File search requires a directory".into());
                            }
                        }
                        KeyCode::Left if e.modifiers.contains(KeyModifiers::SHIFT) => {
                            self.scroll_left();
                        }
                        KeyCode::Right if e.modifiers.contains(KeyModifiers::SHIFT) => {
                            self.scroll_right();
                        }
                        KeyCode::Char('u') if e.modifiers.is_empty() => {
                            self.url_prompt = Some(String::new());
                        }

                        KeyCode::Char('d') if e.modifiers.is_empty() => {
                            self.directory_prompt = Some(String::new());
                        }
                        KeyCode::Char('h') => self.scroll_left(),
                        KeyCode::Char('l') => self.scroll_right(),
                        KeyCode::PageDown
                            if self.workspaces[self.active_workspace]
                                .directory_files
                                .is_some() =>
                        {
                            self.change_directory_page(true)
                        }
                        KeyCode::PageUp
                            if self.workspaces[self.active_workspace]
                                .directory_files
                                .is_some() =>
                        {
                            self.change_directory_page(false)
                        }
                        KeyCode::Home | KeyCode::Char('g') => self.scroll_top(),
                        KeyCode::End | KeyCode::Char('G') => self.scroll_bottom(),
                        KeyCode::Char('F') => self.toggle_follow_tail(),
                        KeyCode::Char('R') => self.refresh_active_url(),
                        KeyCode::Up | KeyCode::Char('k') => self.scroll_up(),
                        KeyCode::Down | KeyCode::Char('j') => self.scroll_down(),
                        KeyCode::PageDown => self.next_workspace(),
                        KeyCode::PageUp => self.previous_workspace(),
                        KeyCode::Char('>') => self.adjust_active_ratio(0.05),
                        KeyCode::Char('<') => self.adjust_active_ratio(-0.05),
                        KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                            if let Some(digit) = c.to_digit(10) {
                                self.go_to_workspace((digit - 1) as usize);
                            }
                        }
                        KeyCode::Char('q') => {
                            break;
                        }
                        KeyCode::Char('n') => self.search_next(),
                        KeyCode::Char('N') => self.search_previous(),
                        KeyCode::F(2) => self.show_filenames = !self.show_filenames,
                        KeyCode::Tab | KeyCode::Right => self.next_tab_action(),
                        KeyCode::BackTab | KeyCode::Left => self.previous_tab_action(),
                        _ => {}
                    }
                }
            }
        }

        // Cette étape est vitale pour rendre le terminal à l'utilisateur dans un état propre
        execute!(stdout, LeaveAlternateScreen, crossterm::cursor::Show)
            .expect("Échec de la restauration de l'écran");
        disable_raw_mode().expect("Échec de la désactivation du mode brut");

        ExitCode::SUCCESS
    }
}
