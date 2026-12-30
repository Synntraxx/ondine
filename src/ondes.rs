//! Les dessins du spectre : quatre formes, en petit ou sur tout le lecteur.

use serde::{Deserialize, Serialize};

use super::*;
use crate::spectre::{BANDES, Niveaux};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Forme {
    #[default]
    Barres,
    /// Des barres qui partent du milieu, vers le haut et vers le bas.
    Miroir,
    Vague,
    Points,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Place {
    Cache,
    /// À côté du temps.
    #[default]
    Petit,
    /// Derrière toute la barre de lecture.
    Entier,
}

/// Le spectre de la grande pochette ou du plein écran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Vue {
    /// Le même que sur la page principale.
    #[default]
    Pareil,
    Forme(Forme),
    Cache,
}

/// Niveau entre deux bandes, pour dessiner plus de barres qu'on n'en mesure. `part` : de 0 à 1.
fn niveau(niveaux: &Niveaux, part: f32) -> f32 {
    let x = part.clamp(0.0, 1.0) * (BANDES - 1) as f32;
    let i = (x as usize).min(BANDES - 2);
    let t = x - i as f32;
    egui::lerp(niveaux[i]..=niveaux[i + 1], t * t * (3.0 - 2.0 * t))
}

thread_local! {
    /// Les hauteurs de l'image en cours, pour les lignes de titres.
    static ACTUELS: std::cell::Cell<Niveaux> = const { std::cell::Cell::new([0.0; BANDES]) };
}

pub fn retenir(niveaux: &Niveaux) {
    ACTUELS.set(*niveaux);
}

pub fn actuels() -> Niveaux {
    ACTUELS.get()
}

/// De combien le bas remonte à cette distance du bord, pour rester dans un coin rond.
fn remontee(distance: f32, rayon: f32) -> f32 {
    let manque = (rayon - distance).clamp(0.0, rayon);
    rayon - (rayon * rayon - manque * manque).sqrt()
}

/// `entier` : grand et discret, derrière les boutons du lecteur. Sa valeur est l'arrondi
/// des coins du bas, que le dessin ne dépasse pas.
pub fn peindre(
    ui: &egui::Ui,
    zone: Rect,
    niveaux: &Niveaux,
    forme: Forme,
    couleur: Color32,
    entier: Option<f32>,
) {
    let dessin = ui.painter();
    let rayon = entier.unwrap_or(0.0);
    let entier = entier.is_some();
    // Le point le plus bas permis à cet endroit.
    let sol = |x: f32| {
        let distance = (x - zone.left()).min(zone.right() - x).max(0.0);
        zone.bottom() - remontee(distance, rayon)
    };
    let couleur = if entier {
        couleur.gamma_multiply(0.32)
    } else {
        couleur
    };
    let teinte = |n: f32| couleur.gamma_multiply(0.45 + 0.55 * n);
    match forme {
        Forme::Barres | Forme::Miroir => {
            let nombre = if entier {
                (zone.width() / 10.0) as usize
            } else {
                BANDES
            };
            let nombre = nombre.max(2);
            let pas = zone.width() / nombre as f32;
            let largeur = pas * 0.65;
            // Autant de vide à gauche qu'à droite, d'un bord à l'autre du lecteur.
            let marge = if entier { (pas - largeur) / 2.0 } else { 0.0 };
            for i in 0..nombre {
                let n = niveau(niveaux, i as f32 / (nombre - 1) as f32);
                let hauteur = (n * zone.height()).max(largeur);
                let gauche = zone.left() + marge + i as f32 * pas;
                let barre = if forme == Forme::Miroir {
                    let coin = pos2(gauche, zone.center().y - hauteur / 2.0);
                    Rect::from_min_size(coin, vec2(largeur, hauteur))
                } else {
                    let bas = sol(gauche).min(sol(gauche + largeur));
                    let haut = (zone.bottom() - hauteur).min(bas - largeur);
                    Rect::from_min_max(pos2(gauche, haut), pos2(gauche + largeur, bas))
                };
                // Arrondie en haut comme en bas.
                dessin.rect_filled(barre, largeur / 2.0, teinte(n));
            }
        }
        Forme::Vague => {
            // Assez de points pour bien suivre l'arrondi des coins.
            let nombre = ((zone.width() / 2.0) as usize).max(8);
            let mut surface = egui::Mesh::default();
            let mut crete = Vec::with_capacity(nombre + 1);
            for i in 0..=nombre {
                let part = i as f32 / nombre as f32;
                let n = niveau(niveaux, part);
                let x = zone.left() + part * zone.width();
                let haut = zone.bottom() - 1.0 - n * (zone.height() - 2.0);
                let sommet = pos2(x, haut.min(sol(x)));
                surface.colored_vertex(sommet, couleur.gamma_multiply(0.6));
                surface.colored_vertex(pos2(x, sol(x)), couleur.gamma_multiply(0.08));
                crete.push(sommet);
                if i > 0 {
                    let j = 2 * i as u32;
                    surface.add_triangle(j - 2, j - 1, j);
                    surface.add_triangle(j - 1, j, j + 1);
                }
            }
            dessin.add(surface);
            dessin.line(crete, Stroke::new(1.5, couleur));
        }
        Forme::Points => {
            let pas = if entier { 11.0 } else { zone.width() / 16.0 };
            let colonnes = ((zone.width() / pas) as usize).max(2);
            // Les colonnes se répartissent sur toute la largeur.
            let ecart = zone.width() / colonnes as f32;
            let lignes = ((zone.height() / pas) as usize).max(1);
            for i in 0..colonnes {
                let n = niveau(niveaux, i as f32 / (colonnes - 1) as f32);
                let allumes = ((n * lignes as f32).round() as usize).clamp(1, lignes);
                for j in 0..allumes {
                    let centre = pos2(
                        zone.left() + (i as f32 + 0.5) * ecart,
                        zone.bottom() - (j as f32 + 0.5) * pas,
                    );
                    let part = (j + 1) as f32 / lignes as f32;
                    dessin.circle_filled(centre, pas * 0.32, teinte(part));
                }
            }
        }
    }
}

/// Quatre petites barres, à côté de la playlist en cours. Sans niveaux, elles ne bougent pas.
pub fn mini(ui: &egui::Ui, zone: Rect, niveaux: Option<&Niveaux>, couleur: Color32) {
    const NOMBRE: usize = 4;
    let pas = zone.width() / NOMBRE as f32;
    for i in 0..NOMBRE {
        let n = match niveaux {
            // Le plus fort de chaque quart du spectre.
            Some(niveaux) => {
                let quart = BANDES / NOMBRE;
                let bandes = &niveaux[i * quart..(i + 1) * quart];
                bandes.iter().copied().fold(0.0, f32::max)
            }
            None => [0.55, 0.9, 0.7, 0.4][i],
        };
        let hauteur = (n * zone.height()).max(pas * 0.6);
        let coin = pos2(zone.left() + i as f32 * pas, zone.bottom() - hauteur);
        let barre = Rect::from_min_size(coin, vec2(pas * 0.6, hauteur));
        ui.painter().rect_filled(barre, pas * 0.3, couleur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_spectre_suit_les_coins() {
        assert_eq!(remontee(0.0, 8.0), 8.0);
        assert_eq!(remontee(8.0, 8.0), 0.0);
        assert_eq!(remontee(50.0, 8.0), 0.0);
        assert_eq!(remontee(0.0, 0.0), 0.0);
        assert!(remontee(2.0, 8.0) > remontee(4.0, 8.0));
    }

    #[test]
    fn niveaux_intermediaires() {
        let niveaux: Niveaux = std::array::from_fn(|i| i as f32 / (BANDES - 1) as f32);
        assert_eq!(niveau(&niveaux, 0.0), 0.0);
        assert!((niveau(&niveaux, 1.0) - 1.0).abs() < 1e-5);
        assert!((niveau(&niveaux, 0.5) - 0.5).abs() < 0.02);
    }
}
