//! Identifiants : préfixe et 8 caractères `[a-z2-7]` (`docs/format.md` § 3).

pub fn new(prefix: char) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("le système fournit de l'aléa");
    let mut s = String::with_capacity(10);
    s.push(prefix);
    s.push('_');
    s.extend(bytes.iter().map(|b| ALPHABET[(b & 31) as usize] as char));
    s
}
