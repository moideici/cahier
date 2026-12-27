//! Le correcteur orthographique de Windows (`ISpellChecker`, Windows 8 et suivants). Il corrige
//! l'orthographe et les mots répétés ; il ne fait pas de grammaire.

use std::collections::HashMap;

use windows::Win32::Foundation::S_OK;
use windows::Win32::Globalization::{
    CORRECTIVE_ACTION_DELETE, CORRECTIVE_ACTION_REPLACE, ISpellChecker, ISpellCheckerFactory,
    ISpellingError, SpellCheckerFactory,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    IEnumString,
};
use windows::core::{HSTRING, PWSTR};

use super::speller::{Factory, Issue, Speller};

struct System {
    factory: ISpellCheckerFactory,
    checkers: HashMap<String, Option<ISpellChecker>>,
}

/// Texte rendu par COM, puis libéré.
fn take(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY : chaîne terminée par zéro, allouée par COM et à nous.
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn strings(list: &IEnumString) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let mut one = [PWSTR::null()];
        // SAFETY : un tableau d'une case, rempli par COM.
        if unsafe { list.Next(&mut one, None) } != S_OK {
            return out;
        }
        out.extend(take(one[0]));
    }
}

impl System {
    fn new() -> Option<System> {
        // SAFETY : COM initialisé une fois pour ce fil, qui ne sert qu'au correcteur.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let factory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            Some(System {
                factory,
                checkers: HashMap::new(),
            })
        }
    }

    fn checker(&mut self, lang: &str) -> Option<&ISpellChecker> {
        let factory = &self.factory;
        self.checkers
            .entry(lang.to_string())
            // SAFETY : appel COM ordinaire.
            .or_insert_with(|| unsafe { factory.CreateSpellChecker(&HSTRING::from(lang)).ok() })
            .as_ref()
    }
}

impl Speller for System {
    fn languages(&mut self) -> Vec<String> {
        // SAFETY : appel COM ordinaire.
        unsafe { self.factory.SupportedLanguages() }
            .map(|l| strings(&l))
            .unwrap_or_default()
    }

    fn check(&mut self, lang: &str, text: &str) -> Vec<Issue> {
        let Some(checker) = self.checker(lang) else {
            return Vec::new();
        };
        // Un objet du paragraphe n'est qu'un blanc pour lui.
        let text = &text.replace('\u{fffc}', " ");
        // Windows compte en unités UTF-16, Cahier en caractères.
        let mut chars = Vec::with_capacity(text.len());
        for (i, c) in text.chars().enumerate() {
            chars.extend(std::iter::repeat_n(i, c.len_utf16()));
        }
        chars.push(text.chars().count());
        let mut out = Vec::new();
        // SAFETY : énumération COM, une erreur à la fois.
        unsafe {
            let Ok(errors) = checker.ComprehensiveCheck(&HSTRING::from(text)) else {
                return out;
            };
            loop {
                let mut error: Option<ISpellingError> = None;
                if errors.Next(&mut error) != S_OK {
                    break;
                }
                let Some(e) = error else { break };
                let (Ok(start), Ok(len)) = (e.StartIndex(), e.Length()) else {
                    continue;
                };
                let (Some(&a), Some(&b)) =
                    (chars.get(start as usize), chars.get((start + len) as usize))
                else {
                    continue;
                };
                let action = e.CorrectiveAction().unwrap_or_default();
                let replacement = (action == CORRECTIVE_ACTION_REPLACE)
                    .then(|| e.Replacement().ok().and_then(take))
                    .flatten();
                out.push(Issue {
                    start: a,
                    len: b - a,
                    repeated: action == CORRECTIVE_ACTION_DELETE,
                    replacement,
                    ..Issue::default()
                });
            }
        }
        out
    }

    fn suggest(&mut self, lang: &str, word: &str) -> Vec<String> {
        let Some(checker) = self.checker(lang) else {
            return Vec::new();
        };
        // SAFETY : appel COM ordinaire.
        unsafe { checker.Suggest(&HSTRING::from(word)) }
            .map(|l| strings(&l))
            .unwrap_or_default()
    }
}

pub fn factory() -> Factory {
    Box::new(|| System::new().map(|s| Box::new(s) as Box<dyn Speller>))
}
