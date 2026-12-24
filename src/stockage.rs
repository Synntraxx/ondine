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
    ] {
        let _ = fs::remove_file(dossier.join(nom));
    }
    for nom in ["listes", "artistes"] {
        let _ = fs::remove_dir_all(dossier.join(nom));
    }
}

/// Secondes depuis 1970.
pub fn maintenant() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
