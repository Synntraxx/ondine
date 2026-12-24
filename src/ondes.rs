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

/// Niveau entre deux bandes, pour dessiner plus de barres qu'on n'en mesure. `part` : de 0 à 1.
fn niveau(niveaux: &Niveaux, part: f32) -> f32 {
    let x = part.clamp(0.0, 1.0) * (BANDES - 1) as f32;
    let i = (x as usize).min(BANDES - 2);
    let t = x - i as f32;
    egui::lerp(niveaux[i]..=niveaux[i + 1], t * t * (3.0 - 2.0 * t))
}

/// `entier` : grand et discret, derrière les boutons du lecteur.
pub fn peindre(
    ui: &egui::Ui,
    zone: Rect,
    niveaux: &Niveaux,
    forme: Forme,
    couleur: Color32,
    entier: bool,
) {
    let dessin = ui.painter();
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
            for i in 0..nombre {
                let n = niveau(niveaux, i as f32 / (nombre - 1) as f32);
                let hauteur = (n * zone.height()).max(largeur);
                let bas = if forme == Forme::Miroir {
                    zone.center().y + hauteur / 2.0
                } else {
                    zone.bottom()
                };
                let coin = pos2(zone.left() + i as f32 * pas, bas - hauteur);
                let barre = Rect::from_min_size(coin, vec2(largeur, hauteur));
                // Arrondie en haut comme en bas.
                dessin.rect_filled(barre, largeur / 2.0, teinte(n));
            }
        }
        Forme::Vague => {
            let nombre = ((zone.width() / 4.0) as usize).max(8);
            let mut surface = egui::Mesh::default();
            let mut crete = Vec::with_capacity(nombre + 1);
            for i in 0..=nombre {
                let part = i as f32 / nombre as f32;
                let n = niveau(niveaux, part);
                let x = zone.left() + part * zone.width();
                let sommet = pos2(x, zone.bottom() - 1.0 - n * (zone.height() - 2.0));
                surface.colored_vertex(sommet, couleur.gamma_multiply(0.6));
                surface.colored_vertex(pos2(x, zone.bottom()), couleur.gamma_multiply(0.08));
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
            let lignes = ((zone.height() / pas) as usize).max(1);
            for i in 0..colonnes {
                let n = niveau(niveaux, i as f32 / (colonnes - 1) as f32);
                let allumes = ((n * lignes as f32).round() as usize).clamp(1, lignes);
                for j in 0..allumes {
                    let centre = pos2(
                        zone.left() + (i as f32 + 0.5) * pas,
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
    fn niveaux_intermediaires() {
        let niveaux: Niveaux = std::array::from_fn(|i| i as f32 / (BANDES - 1) as f32);
        assert_eq!(niveau(&niveaux, 0.0), 0.0);
        assert!((niveau(&niveaux, 1.0) - 1.0).abs() < 1e-5);
        assert!((niveau(&niveaux, 0.5) - 0.5).abs() < 0.02);
    }
}
