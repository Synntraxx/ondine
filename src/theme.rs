//! Les deux styles d'Ondine, et leurs couleurs : le verre liquide, sombre, et Frutiger Aero, clair.

use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Verre,
    /// Ciel, herbe, bulles et boutons brillants, comme en 2007.
    Aero,
}

/// Lu partout, à chaque image : plus rapide que le verrou des réglages.
static AERO: AtomicBool = AtomicBool::new(false);

pub fn choisir(theme: Theme) {
    AERO.store(theme == Theme::Aero, Ordering::Relaxed);
}

pub fn aero() -> bool {
    AERO.load(Ordering::Relaxed)
}

fn selon(verre: Color32, aero_: Color32) -> Color32 {
    if aero() { aero_ } else { verre }
}

const fn voile(gris: u8) -> Color32 {
    Color32::from_rgba_premultiplied(gris, gris, gris, gris)
}

pub fn texte() -> Color32 {
    selon(
        Color32::from_rgb(245, 241, 238),
        Color32::from_rgb(12, 38, 64),
    )
}

pub fn discret() -> Color32 {
    selon(
        Color32::from_rgb(184, 178, 181),
        Color32::from_rgb(50, 84, 114),
    )
}

/// Voiles transparents : le fond se voit au travers.
pub fn survol() -> Color32 {
    selon(
        voile(26),
        Color32::from_rgba_unmultiplied(105, 195, 245, 90),
    )
}

pub fn rail() -> Color32 {
    selon(voile(58), Color32::from_rgba_unmultiplied(20, 75, 125, 75))
}

pub fn filet() -> Color32 {
    selon(voile(34), Color32::from_rgba_unmultiplied(30, 105, 165, 60))
}

pub fn menu() -> Color32 {
    selon(
        Color32::from_rgb(34, 31, 35),
        Color32::from_rgb(232, 246, 255),
    )
}

/// Le verre clair du bouton lecture et des boules.
pub fn goutte() -> Color32 {
    selon(
        voile(66),
        Color32::from_rgba_unmultiplied(255, 255, 255, 170),
    )
}

/// Le contraire du texte, pour écrire dessus.
pub fn inverse() -> Color32 {
    selon(NOIR, Color32::WHITE)
}

/// Pose sur une image, pour que ce qu'on dessine dessus se lise.
pub fn sur_image() -> Color32 {
    selon(
        Color32::from_black_alpha(150),
        Color32::from_white_alpha(195),
    )
}

/// Le fond des champs de texte.
pub fn creux() -> Color32 {
    selon(
        Color32::from_black_alpha(60),
        Color32::from_white_alpha(205),
    )
}

/// Le fond des petites images dans les réglages.
pub fn apercu() -> Color32 {
    selon(
        Color32::from_rgb(20, 19, 22),
        Color32::from_rgb(206, 233, 248),
    )
}

/// Sur un fond clair, une couleur trop pâle devient plus foncée, sans changer de teinte.
pub fn lisible(couleur: Color32) -> Color32 {
    if !aero() {
        return couleur;
    }
    /// Luminosité la plus forte où du blanc se lit encore dessus.
    const LIMITE: f32 = 0.18;
    let [r, v, b, a] = couleur.to_array();
    let lineaire = [r, v, b].map(egui::ecolor::linear_f32_from_gamma_u8);
    let lumiere = lineaire[0] * 0.2126 + lineaire[1] * 0.7152 + lineaire[2] * 0.0722;
    // Un peu de marge : une couleur déjà corrigée ne doit plus bouger.
    if lumiere <= LIMITE + 0.01 {
        return couleur;
    }
    // La puissance écarte les trois composantes : plus foncée, elle resterait terne sans ça.
    let vive = lineaire.map(|c| c.powf(1.5));
    let force = LIMITE / (vive[0] * 0.2126 + vive[1] * 0.7152 + vive[2] * 0.0722);
    let [r, v, b] = vive.map(|c| egui::ecolor::gamma_u8_from_linear_f32(c * force));
    Color32::from_rgba_premultiplied(r, v, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lumiere(c: Color32) -> f32 {
        let [r, v, b, _] = c.to_array().map(egui::ecolor::linear_f32_from_gamma_u8);
        r * 0.2126 + v * 0.7152 + b * 0.0722
    }

    fn contraste(a: Color32, b: Color32) -> f32 {
        let (a, b) = (lumiere(a), lumiere(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Un seul test touche au style : les autres comptent sur celui d'origine.
    #[test]
    fn frutiger_aero_se_lit() {
        let jaune = Color32::from_rgb(250, 204, 21);
        assert_eq!(lisible(jaune), jaune);
        choisir(Theme::Aero);
        let (texte, discret, menu) = (texte(), discret(), menu());
        let couleurs = [
            jaune,
            Color32::WHITE,
            Color32::from_rgb(52, 211, 140),
            Color32::from_rgb(10, 20, 120),
        ]
        .map(lisible);
        assert_eq!(couleurs.map(lisible), couleurs);
        choisir(Theme::Verre);
        assert!(contraste(texte, menu) > 7.0);
        assert!(contraste(discret, menu) > 4.5);
        for couleur in couleurs {
            assert!(contraste(couleur, menu) > 3.0, "{couleur:?}");
            assert!(contraste(couleur, Color32::WHITE) > 4.0, "{couleur:?}");
        }
        // Déjà assez foncée : elle ne change pas.
        assert_eq!(couleurs[3], Color32::from_rgb(10, 20, 120));
    }
}
