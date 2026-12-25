//! Chercher, trier et filtrer dans une playlist, un album ou les titres aimés.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Id};

use crate::soloist::Morceau;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tri {
    #[default]
    Origine,
    Inverse,
    Titre,
    Artiste,
    Album,
    Duree,
    Ajout,
}

pub const TRIS: [(Tri, &str); 7] = [
    (Tri::Origine, "Ordre normal"),
    (Tri::Inverse, "Ordre inversé"),
    (Tri::Ajout, "Ajout récent"),
    (Tri::Titre, "Titre"),
    (Tri::Artiste, "Artiste"),
    (Tri::Album, "Album"),
    (Tri::Duree, "Durée"),
];

/// Ce que l'utilisateur a choisi pour une liste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub texte: String,
    pub tri: Tri,
    /// Seulement les titres aimés.
    pub aimes: bool,
}

/// Résultat gardé d'une image à l'autre : trier 5000 titres 60 fois par seconde serait trop lourd.
#[derive(Clone)]
struct Garde {
    selection: Selection,
    /// Nombre de titres, premier titre et nombre de titres aimés au moment du calcul.
    etat: (usize, String, usize),
    indices: Arc<Vec<usize>>,
}

impl Selection {
    pub fn active(&self) -> bool {
        !self.texte.trim().is_empty() || self.tri != Tri::Origine || self.aimes
    }

    pub fn nom_du_tri(&self) -> &'static str {
        TRIS.iter()
            .find(|(tri, _)| *tri == self.tri)
            .map_or("", |t| t.1)
    }

    /// Places des titres à montrer, dans l'ordre. None : la liste telle quelle.
    pub fn visibles(
        &self,
        ctx: &egui::Context,
        id: Id,
        morceaux: &[Morceau],
        aimes: &HashMap<String, bool>,
    ) -> Option<Arc<Vec<usize>>> {
        if !self.active() {
            return None;
        }
        let coeurs = if self.aimes {
            morceaux.iter().filter(|m| est_aime(m, aimes)).count()
        } else {
            0
        };
        let premier = morceaux.first().map(|m| m.uri.clone()).unwrap_or_default();
        let etat = (morceaux.len(), premier, coeurs);
        if let Some(garde) = ctx.data(|d| d.get_temp::<Garde>(id))
            && garde.selection == *self
            && garde.etat == etat
        {
            return Some(garde.indices);
        }
        let indices = Arc::new(self.appliquer(morceaux, aimes));
        let garde = Garde {
            selection: self.clone(),
            etat,
            indices: indices.clone(),
        };
        ctx.data_mut(|d| d.insert_temp(id, garde));
        Some(indices)
    }

    fn appliquer(&self, morceaux: &[Morceau], aimes: &HashMap<String, bool>) -> Vec<usize> {
        let recherche = simplifier(&self.texte);
        let mots: Vec<&str> = recherche.split_whitespace().collect();
        let mut indices: Vec<usize> = morceaux
            .iter()
            .enumerate()
            .filter(|(_, m)| !self.aimes || est_aime(m, aimes))
            .filter(|(_, m)| {
                if mots.is_empty() {
                    return true;
                }
                // Tous les mots, dans n'importe quel ordre : « booba 92 » marche.
                let texte = simplifier(&format!("{} {} {}", m.titre, m.artistes, m.album));
                mots.iter().all(|mot| texte.contains(mot))
            })
            .map(|(i, _)| i)
            .collect();
        match self.tri {
            Tri::Origine => {}
            Tri::Inverse => indices.reverse(),
            Tri::Titre => indices.sort_by_cached_key(|i| simplifier(&morceaux[*i].titre)),
            Tri::Artiste => indices.sort_by_cached_key(|i| simplifier(&morceaux[*i].artistes)),
            Tri::Album => indices.sort_by_cached_key(|i| simplifier(&morceaux[*i].album)),
            Tri::Duree => indices.sort_by_key(|i| morceaux[*i].duree_ms),
            // Écrites « année-mois-jour », les dates se rangent comme du texte.
            Tri::Ajout => indices.sort_by(|a, b| morceaux[*b].ajoute.cmp(&morceaux[*a].ajoute)),
        }
        indices
    }
}

fn est_aime(morceau: &Morceau, aimes: &HashMap<String, bool>) -> bool {
    aimes.get(&morceau.uri).copied().unwrap_or(false)
}

/// Minuscules sans accents : « Beyoncé » se trouve en tapant « beyonce ».
fn simplifier(texte: &str) -> String {
    texte
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            '\u{2019}' => '\'',
            c => c,
        })
        .collect()
}

/// Mélange une liste, chaque ordre ayant la même chance.
pub fn melanger<T>(liste: &mut [T]) {
    for i in (1..liste.len()).rev() {
        let hasard = getrandom::u64().unwrap_or(0);
        liste.swap(i, (hasard % (i as u64 + 1)) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn morceau(titre: &str, artistes: &str, duree_ms: u64) -> Morceau {
        Morceau {
            uri: titre.into(),
            titre: titre.into(),
            artistes: artistes.into(),
            duree_ms,
            ..Morceau::default()
        }
    }

    #[test]
    fn chercher_trier_filtrer() {
        let morceaux = [
            morceau("Zèbre", "Béa", 3),
            morceau("Avion", "Zoé", 1),
            morceau("Été", "Béa", 2),
        ];
        let aimes = HashMap::from([("Avion".to_string(), true), ("Été".to_string(), false)]);
        let montrer = |texte: &str, tri, seulement_aimes| {
            let selection = Selection {
                texte: texte.into(),
                tri,
                aimes: seulement_aimes,
            };
            selection.appliquer(&morceaux, &aimes)
        };
        assert_eq!(montrer("bea", Tri::Origine, false), [0, 2]);
        assert_eq!(montrer("BEA ete", Tri::Origine, false), [2]);
        assert_eq!(montrer("", Tri::Titre, false), [1, 2, 0]);
        assert_eq!(montrer("", Tri::Duree, false), [1, 2, 0]);
        assert_eq!(montrer("", Tri::Inverse, false), [2, 1, 0]);
        assert_eq!(montrer("", Tri::Origine, true), [1]);
        assert!(!Selection::default().active());
    }

    #[test]
    fn melange_sans_rien_perdre() {
        let mut liste: Vec<usize> = (0..200).collect();
        melanger(&mut liste);
        assert_ne!(liste, (0..200).collect::<Vec<_>>());
        liste.sort_unstable();
        assert_eq!(liste, (0..200).collect::<Vec<_>>());
    }
}
