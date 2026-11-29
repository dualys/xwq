use super::highlight::Span;
use std::path::PathBuf;
use std::time::SystemTime;
#[derive(Debug)]
pub struct Buffer {
    /// Le nom d'origine (ex: "README.md")
    pub original_name: String,

    /// Le chemin du fichier d'origine
    pub original_path: Option<PathBuf>,

    /// L'URL d'origine si le buffer provient d'une requête HTTP
    pub source_url: Option<String>,

    /// Le contenu découpé en lignes pour faciliter la pagination par crossterm.
    pub lines: Vec<String>,
    pub highlights: Option<Vec<Vec<Span>>>,

    /// Le dernier timestamp de modification du fichier
    pub last_modified: SystemTime,
}

impl Default for Buffer {
    fn default() -> Self {
        Self {
            original_name: String::new(),
            original_path: None,
            source_url: None,
            lines: Vec::new(),
            highlights: None,
            last_modified: SystemTime::UNIX_EPOCH,
        }
    }
}
