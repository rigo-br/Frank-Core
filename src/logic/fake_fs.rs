//! Sistema de arquivos falso para testes.

use super::Fs;
use std::collections::HashMap;

#[derive(Default)]
pub struct FakeFs {
    pub files: HashMap<String, String>,
    pub dirs: Vec<String>,
    /// Arquivos que existem mas não podem ser lidos (permissão).
    pub unreadable: Vec<String>,
}

impl FakeFs {
    pub fn with(mut self, path: &str, text: &str) -> Self {
        self.files.insert(path.into(), text.into());
        self
    }

    pub fn with_unreadable(mut self, path: &str) -> Self {
        self.unreadable.push(path.into());
        self
    }
}

impl Fs for FakeFs {
    fn read(&self, path: &str) -> Option<String> {
        self.files.get(path).cloned()
    }
    fn is_file(&self, path: &str) -> bool {
        self.files.contains_key(path) || self.unreadable.iter().any(|p| p == path)
    }
    fn is_dir(&self, path: &str) -> bool {
        self.dirs.iter().any(|d| d == path)
            || self
                .files
                .keys()
                .chain(self.unreadable.iter())
                .any(|f| f.starts_with(&format!("{path}/")))
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .files
            .keys()
            .chain(self.unreadable.iter())
            .filter_map(|f| f.strip_prefix(&format!("{dir}/")).map(str::to_owned))
            .filter(|n| !n.contains('/'))
            .collect();
        out.sort();
        out
    }
}
