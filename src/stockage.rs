//! Ce qu'Ondine garde sur le disque : réglages et réponses de Spotify déjà reçues.
//!
//! Spotify compte chaque demande : tout ce qui est gardé ici n'est pas redemandé.
//! Aucun secret : les clés sont dans le Gestionnaire d'identification de Windows.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::installation;

/// `%LOCALAPPDATA%\Ondine`. Rien en mode démo, pour ne pas toucher aux vrais fichiers.
fn dossier() -> Option<PathBuf> {
    if let Some(essai) = installation::essai() {
        return Some(essai.join("reglages"));
    }
    if cfg!(test) || std::env::args().any(|a| a == "--demo") {
        return None;
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Ondine"))
}

/// Lit un fichier gardé. None s'il n'existe pas ou s'il est illisible.
pub fn lire<T: DeserializeOwned>(nom: &str) -> Option<T> {
    let octets = fs::read(dossier()?.join(format!("{nom}.json"))).ok()?;
    serde_json::from_slice(&octets).ok()
}

/// Un échec n'est pas grave : l'information sera simplement redemandée.
pub fn ecrire<T: Serialize>(nom: &str, valeur: &T) {
    let Some(dossier) = dossier() else { return };
    let chemin = dossier.join(format!("{nom}.json"));
    let provisoire = dossier.join(format!("{nom}.nouveau"));
    if let Some(parent) = chemin.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(texte) = serde_json::to_vec(valeur)
        && fs::write(&provisoire, texte).is_ok()
    {
        let _ = fs::rename(&provisoire, &chemin);
    }
}

/// À la déconnexion : oublie tout ce qui vient du compte, mais garde les réglages.
pub fn oublier_compte() {
    let Some(dossier) = dossier() else { return };
    for nom in [
        "bibliotheque.json",
        "aimes.json",
        "recentes.json",
        "recherches.json",
        "trouves.json",
    ] {
        let _ = fs::remove_file(dossier.join(nom));
    }
    for nom in ["listes", "artistes"] {
        let _ = fs::remove_dir_all(dossier.join(nom));
    }
}

/// Jours depuis 1970 pour une date « 2024-03-12T… ». None si elle est illisible ou d'avant.
fn jours(date: &str) -> Option<i64> {
    let mut parties = date
        .get(..10)?
        .split('-')
        .map(|p| p.parse::<i64>().unwrap_or(0));
    let (a, m, j) = (parties.next()?, parties.next()?, parties.next()?);
    if a < 1970 || !(1..=12).contains(&m) || !(1..=31).contains(&j) {
        return None;
    }
    // L'année commence ici en mars : le 29 février tombe à la fin et ne gêne plus le calcul.
    let (a, m) = if m > 2 { (a, m - 3) } else { (a - 1, m + 9) };
    Some(a * 365 + a / 4 - a / 100 + a / 400 + (m * 153 + 2) / 5 + j - 1 - 719_468)
}

/// La date d'aujourd'hui, comme Spotify l'écrit.
pub fn aujourdhui() -> String {
    date_du_jour((maintenant() / 86_400) as i64)
}

/// Une date à partir des jours depuis 1970 : l'inverse de `jours`.
pub fn date_du_jour(jours: i64) -> String {
    let z = jours + 719_468;
    let siecles = z.div_euclid(146_097);
    let reste = z.rem_euclid(146_097);
    let annee = (reste - reste / 1460 + reste / 36_524 - reste / 146_096) / 365;
    let jour = reste - (365 * annee + annee / 4 - annee / 100);
    let mois = (5 * jour + 2) / 153;
    let j = jour - (153 * mois + 2) / 5 + 1;
    let m = if mois < 10 { mois + 3 } else { mois - 9 };
    let a = annee + siecles * 400 + i64::from(m <= 2);
    format!("{a:04}-{m:02}-{j:02}")
}

/// « Aujourd'hui », « Hier », « Il y a 5 j », puis « 12 mars 2024 ».
pub fn date_lisible(date: &str) -> Option<String> {
    date_vue_le(date, (maintenant() / 86_400) as i64)
}

fn date_vue_le(date: &str, ce_jour: i64) -> Option<String> {
    const MOIS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    let jour = jours(date)?;
    // Spotify met 1970 quand il ne sait pas.
    if jour == 0 {
        return None;
    }
    Some(match ce_jour - jour {
        ..=0 => "Aujourd'hui".into(),
        1 => "Hier".into(),
        ecart @ 2..=6 => format!("Il y a {ecart} j"),
        _ => {
            let mois: usize = date[5..7].parse().ok()?;
            let numero = date[8..10].trim_start_matches('0');
            format!("{numero} {} {}", MOIS[mois - 1], &date[..4])
        }
    })
}

/// Secondes depuis 1970.
pub fn maintenant() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_lisibles() {
        assert_eq!(jours("1970-01-02T00:00:00Z"), Some(1));
        assert_eq!(jours("2024-03-01"), Some(19_783));
        for n in [0, 58, 59, 60, 11_016, 19_782, 19_783, 20_811] {
            assert_eq!(jours(&date_du_jour(n)), Some(n));
        }
        let vue = |date: &str| date_vue_le(date, jours("2024-03-12").unwrap());
        assert_eq!(vue("2024-03-12T09:00:00Z").as_deref(), Some("Aujourd'hui"));
        assert_eq!(vue("2024-03-11T23:00:00Z").as_deref(), Some("Hier"));
        assert_eq!(vue("2024-03-07T00:00:00Z").as_deref(), Some("Il y a 5 j"));
        assert_eq!(vue("2023-05-04T00:00:00Z").as_deref(), Some("4 mai 2023"));
        for illisible in ["", "1970-01-01T00:00:00Z", "2024-13-01", "pas une date"] {
            assert_eq!(vue(illisible), None);
        }
    }
}
