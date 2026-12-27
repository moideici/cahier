//! Le correcteur, sur son propre fil : la frappe n'attend jamais. L'interface demande, garde les
//! réponses, et les lit quand elles arrivent.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Une faute : positions en caractères dans le texte vérifié.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Issue {
    pub start: usize,
    pub len: usize,
    /// Mot répété : la correction est de le supprimer.
    pub repeated: bool,
    /// Faute de grammaire : ses suggestions et son explication viennent avec elle.
    pub grammar: bool,
    /// Remplacement que le correcteur propose d'office.
    pub replacement: Option<String>,
    pub suggestions: Vec<String>,
    pub explanation: String,
}

/// Un correcteur. Il vit entièrement sur le fil qui l'a créé.
pub trait Speller {
    /// Étiquettes BCP 47 des langues installées.
    fn languages(&mut self) -> Vec<String>;
    fn check(&mut self, lang: &str, text: &str) -> Vec<Issue>;
    fn suggest(&mut self, lang: &str, word: &str) -> Vec<String>;
}

pub type Factory = Box<dyn FnOnce() -> Option<Box<dyn Speller>> + Send>;

/// `(langue demandée, texte)` ; langue vide : détection.
type Key = (String, String);

enum Job {
    Check(Key),
    Suggest(Key),
}

enum Reply {
    Ready(Vec<String>),
    /// Langue employée et fautes.
    Checked(Key, String, Vec<Issue>),
    Suggested(Key, Vec<String>),
}

pub struct Checked {
    pub lang: String,
    pub issues: Vec<Issue>,
}

pub struct Service {
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    /// `None` tant que le correcteur n'a pas répondu.
    pub languages: Option<Vec<String>>,
    checked: HashMap<Key, Checked>,
    suggested: HashMap<Key, Vec<String>>,
    waiting: HashSet<(bool, Key)>,
    /// Le fil s'est arrêté (pas de correcteur sur ce système).
    pub dead: bool,
}

/// Langue installée la plus proche de celle demandée.
pub fn resolve<'a>(installed: &'a [String], wanted: &str) -> Option<&'a str> {
    let primary = |l: &str| l.split('-').next().unwrap_or("").to_ascii_lowercase();
    installed
        .iter()
        .find(|l| l.eq_ignore_ascii_case(wanted))
        .or_else(|| installed.iter().find(|l| primary(l) == primary(wanted)))
        .map(String::as_str)
}

fn words(text: &str) -> usize {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|w| w.chars().count() > 1)
        .count()
}

/// Vérifie ; sans langue choisie, le français, sauf si le passage est manifestement d'une autre
/// langue installée.
fn check(speller: &mut dyn Speller, installed: &[String], key: &Key) -> (String, Vec<Issue>) {
    let (wanted, text) = key;
    let first = if wanted.is_empty() { "fr-FR" } else { wanted };
    let Some(lang) = resolve(installed, first).map(str::to_string) else {
        return (first.to_string(), Vec::new());
    };
    let issues = speller.check(&lang, text);
    let n = words(text);
    // La grammaire ne dit rien de la langue : seuls les mots inconnus comptent.
    let unknown = |found: &[Issue]| found.iter().filter(|i| !i.grammar).count();
    if wanted.is_empty() && n >= 4 && unknown(&issues) * 2 > n {
        let mut best: Option<(String, Vec<Issue>)> = None;
        for other in ["en-US", "it-IT"] {
            let Some(other) = resolve(installed, other).map(str::to_string) else {
                continue;
            };
            let found = speller.check(&other, text);
            if unknown(&found) * 5 <= n
                && best
                    .as_ref()
                    .is_none_or(|b| unknown(&found) < unknown(&b.1))
            {
                best = Some((other, found));
            }
        }
        if let Some(best) = best {
            return best;
        }
    }
    (lang, issues)
}

fn run(factory: Factory, jobs: Receiver<Job>, replies: Sender<Reply>) {
    let Some(mut speller) = factory() else {
        return;
    };
    let installed = speller.languages();
    if replies.send(Reply::Ready(installed.clone())).is_err() {
        return;
    }
    let mut queue: VecDeque<Job> = VecDeque::new();
    loop {
        if queue.is_empty() {
            match jobs.recv() {
                Ok(job) => queue.push_back(job),
                Err(_) => return,
            }
        }
        while let Ok(job) = jobs.try_recv() {
            queue.push_back(job);
        }
        // Les suggestions d'abord : la personne les attend.
        let at = queue
            .iter()
            .position(|j| matches!(j, Job::Suggest(_)))
            .unwrap_or(0);
        let reply = match queue.remove(at) {
            Some(Job::Check(key)) => {
                let (lang, issues) = check(speller.as_mut(), &installed, &key);
                Reply::Checked(key, lang, issues)
            }
            Some(Job::Suggest(key)) => {
                let list = resolve(&installed, &key.0)
                    .map(|l| speller.suggest(l, &key.1))
                    .unwrap_or_default();
                Reply::Suggested(key, list)
            }
            None => continue,
        };
        if replies.send(reply).is_err() {
            return;
        }
    }
}

impl Service {
    pub fn start(factory: Factory) -> Service {
        let (jobs, todo) = channel();
        let (done, replies) = channel();
        let started = std::thread::Builder::new()
            .name("correcteur".into())
            .spawn(move || run(factory, todo, done));
        Service {
            jobs,
            replies,
            languages: None,
            checked: HashMap::new(),
            suggested: HashMap::new(),
            waiting: HashSet::new(),
            dead: started.is_err(),
        }
    }

    /// Fautes d'un texte, si elles sont connues ; sinon la vérification est demandée.
    pub fn checked(&mut self, lang: &str, text: &str) -> Option<&Checked> {
        let key = (lang.to_string(), text.to_string());
        if !self.checked.contains_key(&key) {
            self.ask(false, key);
            return None;
        }
        self.checked.get(&key)
    }

    /// La langue reconnue, sans rien demander.
    pub fn known_language(&self, lang: &str, text: &str) -> Option<&str> {
        self.checked
            .get(&(lang.to_string(), text.to_string()))
            .map(|c| c.lang.as_str())
    }

    pub fn suggestions(&mut self, lang: &str, word: &str) -> Option<&Vec<String>> {
        let key = (lang.to_string(), word.to_string());
        if !self.suggested.contains_key(&key) {
            self.ask(true, key);
            return None;
        }
        self.suggested.get(&key)
    }

    fn ask(&mut self, suggest: bool, key: Key) {
        if self.dead || !self.waiting.insert((suggest, key.clone())) {
            return;
        }
        let job = if suggest {
            Job::Suggest(key)
        } else {
            Job::Check(key)
        };
        if self.jobs.send(job).is_err() {
            self.dead = true;
            self.waiting.clear();
        }
    }

    pub fn pending(&self) -> bool {
        !self.dead && !self.waiting.is_empty()
    }

    fn take(&mut self, reply: Reply) {
        match reply {
            Reply::Ready(l) => self.languages = Some(l),
            Reply::Checked(key, lang, issues) => {
                // Chaque état d'un paragraphe en cours de frappe laisse une entrée.
                if self.checked.len() > 20_000 {
                    self.checked.clear();
                }
                self.waiting.remove(&(false, key.clone()));
                self.checked.insert(key, Checked { lang, issues });
            }
            Reply::Suggested(key, list) => {
                self.waiting.remove(&(true, key.clone()));
                self.suggested.insert(key, list);
            }
        }
    }

    /// Lit les réponses arrivées ; `true` s'il y en a.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        loop {
            match self.replies.try_recv() {
                Ok(r) => {
                    self.take(r);
                    any = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.dead = true;
                    return any;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return any,
            }
        }
    }

    /// Attend une réponse (essais sans fenêtre). `false` : plus rien à attendre.
    pub fn wait_one(&mut self) -> bool {
        if !self.pending() {
            return false;
        }
        match self.replies.recv_timeout(Duration::from_secs(20)) {
            Ok(r) => {
                self.take(r);
                true
            }
            Err(_) => {
                self.dead = true;
                false
            }
        }
    }
}
