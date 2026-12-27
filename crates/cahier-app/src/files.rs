//! Fichiers de l'application : documents récents, récupération, lecture d'une image.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use cahier_core::{Document, format};

const RECENTS: usize = 12;

/// Dossier de l'application ; les essais en donnent un à eux.
pub struct State {
    dir: PathBuf,
    /// Verrou de cette instance : tant qu'il est tenu, sa récupération n'est pas orpheline.
    lock: Option<(String, File)>,
}

impl State {
    pub fn new(dir: PathBuf) -> State {
        State { dir, lock: None }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn recents(&self) -> Vec<PathBuf> {
        fs::read(self.dir.join("recent.json"))
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    pub fn add_recent(&self, path: &Path) {
        let mut list = self.recents();
        list.retain(|p| p != path);
        list.insert(0, path.to_path_buf());
        list.truncate(RECENTS);
        if fs::create_dir_all(&self.dir).is_ok()
            && let Ok(json) = serde_json::to_vec_pretty(&list)
        {
            // Une liste de récents perdue ne coûte rien.
            let _ = fs::write(self.dir.join("recent.json"), json);
        }
    }

    fn recovery_dir(&self) -> PathBuf {
        self.dir.join("recuperation")
    }

    fn name(&mut self) -> Result<String, String> {
        if let Some((n, _)) = &self.lock {
            return Ok(n.clone());
        }
        let dir = self.recovery_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = cahier_core::id::new('r');
        let file = File::create(dir.join(format!("{name}.lock"))).map_err(|e| e.to_string())?;
        file.try_lock().map_err(|e| e.to_string())?;
        self.lock = Some((name.clone(), file));
        Ok(name)
    }

    pub fn save_recovery(&mut self, doc: &Document) -> Result<(), String> {
        let name = self.name()?;
        let path = self.recovery_dir().join(format!("{name}.dpr"));
        format::save(doc, &path).map_err(|e| e.to_string())
    }

    /// Le document est enregistré ou abandonné : sa copie ne sert plus.
    pub fn clear_recovery(&mut self) {
        if let Some((name, _)) = &self.lock {
            let _ = fs::remove_file(self.recovery_dir().join(format!("{name}.dpr")));
        }
    }

    /// Copies laissées par une instance qui ne tourne plus, la plus récente d'abord.
    pub fn orphans(&self) -> Vec<PathBuf> {
        let mut out: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(self.recovery_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "dpr"))
            .filter(|p| {
                let lock = p.with_extension("lock");
                match File::options().write(true).open(lock) {
                    Ok(f) => f.try_lock().is_ok(),
                    Err(_) => true,
                }
            })
            .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
        out.sort_by(|a, b| b.cmp(a));
        out.into_iter().map(|x| x.1).collect()
    }

    pub fn discard(&self, path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(path.with_extension("lock"));
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // Sortie normale sans copie : on ne laisse pas le verrou derrière soi.
        if let Some((name, file)) = self.lock.take() {
            drop(file);
            let dir = self.recovery_dir();
            if !dir.join(format!("{name}.dpr")).exists() {
                let _ = fs::remove_file(dir.join(format!("{name}.lock")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_of_a_dead_instance_only() {
        let dir = std::env::temp_dir().join(cahier_core::id::new('t'));
        let doc = cahier_core::template::blank();
        let mut live = State::new(dir.clone());
        live.save_recovery(&doc).expect("copie");
        assert!(State::new(dir.clone()).orphans().is_empty());
        drop(live);
        let other = State::new(dir.clone());
        assert_eq!(other.orphans().len(), 1);
        other.discard(&other.orphans()[0]);
        assert!(other.orphans().is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
