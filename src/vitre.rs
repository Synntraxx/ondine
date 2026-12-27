//! Le verre des petites choses : boutons, champs, lignes et cartes. Dessiné par egui, il ne coûte
//! presque rien ; les grandes surfaces, elles, déforment vraiment ce qu'elles couvrent (`flou`).

use std::f32::consts::FRAC_PI_2;

use eframe::egui::Mesh;

use super::*;

/// D'où vient la lumière : d'en haut à gauche. L'autre bout du verre la renvoie un peu.
const LUMIERE: Vec2 = vec2(-0.55, -0.83);

/// Ajoute une plaque de verre. `fond` : sa couleur. `eclat` : force des reflets, 1 pour un bouton.
pub fn poser(dessin: &egui::Painter, zone: Rect, rayon: f32, fond: Color32, eclat: f32) {
    dessin.add(forme(zone, rayon, fond, eclat));
}

/// Un rond, pour les boutons avec une icône.
pub fn rond(dessin: &egui::Painter, centre: Pos2, rayon: f32, fond: Color32, eclat: f32) {
    let zone = Rect::from_center_size(centre, Vec2::splat(rayon * 2.0));
    poser(dessin, zone, rayon, fond, eclat);
}

pub fn forme(zone: Rect, rayon: f32, fond: Color32, eclat: f32) -> Shape {
    let mut rayon = rayon.min(zone.width() / 2.0).min(zone.height() / 2.0);
    if theme::carre() {
        rayon = 0.0;
    }
    let base = Shape::rect_filled(zone, rayon, fond);
    if reglages::leger() || eclat <= 0.0 || zone.width() < 4.0 || zone.height() < 4.0 {
        return base;
    }
    match theme::actuel() {
        Theme::Verre => {}
        Theme::Aero => return brillante(zone, rayon, fond, eclat.min(1.0)),
        Theme::Minecraft => return blocs::plaque(zone, fond, eclat),
        Theme::Gta => return vice::plaque(zone, rayon, fond, eclat),
    }
    let tour = contour(zone, rayon);
    // Une lueur qui part du bord et s'éteint vers le milieu.
    let profondeur = (zone.height() * 0.4).min(12.0);
    let lueur = |normale: Vec2| {
        let face = normale.dot(LUMIERE);
        0.05 + 0.10 * face.max(0.0) + 0.06 * (-face).max(0.0)
    };
    // Un trait fin, vif du côté de la lumière et à l'opposé, presque éteint entre les deux.
    let trait_ = |normale: Vec2| {
        let face = normale.dot(LUMIERE);
        let renvoi = if face > 0.0 { 0.62 } else { 0.38 };
        0.10 + renvoi * face.abs().powf(1.6)
    };
    let mut verre = Mesh::default();
    anneaux(
        &mut verre,
        &tour,
        &[(0.3, 0.0), (-0.3, 1.0), (-profondeur, 0.0)],
        |n| lueur(n) * eclat,
    );
    anneaux(
        &mut verre,
        &tour,
        &[(0.4, 0.0), (-0.3, 1.0), (-0.9, 1.0), (-1.7, 0.0)],
        |n| trait_(n) * eclat,
    );
    Shape::Vec(vec![base, Shape::mesh(verre)])
}

/// En Frutiger Aero : un reflet net sur la moitié du haut, une lueur en bas, un trait autour.
fn brillante(zone: Rect, rayon: f32, fond: Color32, eclat: f32) -> Shape {
    let mut formes = vec![Shape::rect_filled(zone, rayon, fond)];
    let dedans = zone.shrink(1.0);
    let haute = zone.height();
    // Sans fond, c'est posé par-dessus un texte : il ne faut pas le cacher.
    if fond.a() > 0 {
        let reflet = if haute <= 64.0 {
            vec![
                (0.0, 0.58 * eclat),
                (0.48, 0.16 * eclat),
                (0.48, 0.0),
                (1.0, 0.30 * eclat),
            ]
        } else {
            // Sur une grande plaque, une coupure nette couperait aussi le texte.
            vec![(0.0, 0.62 * eclat), ((56.0 / haute).min(1.0), 0.0)]
        };
        formes.push(aero::degrade(dedans, (rayon - 1.0).max(0.0), &reflet));
    }
    let [r, v, b, a] = fond.to_array();
    let pale = r.min(v).min(b) > 170;
    let bord = if a == 255 && !pale {
        fond.lerp_to_gamma(NOIR, 0.35)
    } else {
        Color32::from_rgba_unmultiplied(28, 108, 168, (70.0 + 60.0 * eclat) as u8)
    };
    let clair = Color32::from_white_alpha((150.0 * eclat) as u8);
    let cote = egui::StrokeKind::Inside;
    formes.push(Shape::rect_stroke(
        dedans,
        (rayon - 1.0).max(0.0),
        Stroke::new(1.0, clair),
        cote,
    ));
    formes.push(Shape::rect_stroke(
        zone,
        rayon,
        Stroke::new(1.0, bord),
        cote,
    ));
    Shape::Vec(formes)
}

/// Le tour d'un rectangle aux coins ronds : chaque point et la direction vers l'extérieur.
pub fn contour(zone: Rect, rayon: f32) -> Vec<(Pos2, Vec2)> {
    const PAS: usize = 8;
    let dedans = zone.shrink(rayon);
    let coins = [
        dedans.right_bottom(),
        dedans.left_bottom(),
        dedans.left_top(),
        dedans.right_top(),
    ];
    let mut tour = Vec::with_capacity(4 * (PAS + 1));
    for (i, coin) in coins.into_iter().enumerate() {
        for j in 0..=PAS {
            let angle = (i as f32 + j as f32 / PAS as f32) * FRAC_PI_2;
            let normale = Vec2::angled(angle);
            tour.push((coin + normale * rayon, normale));
        }
    }
    tour
}

/// Des bandes le long du tour. `etapes` : (écart au bord, part de la force), vers l'intérieur.
fn anneaux(
    forme: &mut Mesh,
    tour: &[(Pos2, Vec2)],
    etapes: &[(f32, f32)],
    force: impl Fn(Vec2) -> f32,
) {
    let debut = forme.vertices.len() as u32;
    let nombre = tour.len() as u32;
    for (ecart, part) in etapes {
        for (point, normale) in tour {
            let blanc = (force(*normale) * part).clamp(0.0, 1.0);
            let couleur = Color32::from_white_alpha((blanc * 255.0) as u8);
            forme.colored_vertex(*point + *normale * *ecart, couleur);
        }
    }
    for etape in 0..etapes.len() as u32 - 1 {
        let (a, b) = (debut + etape * nombre, debut + (etape + 1) * nombre);
        for i in 0..nombre {
            let j = (i + 1) % nombre;
            forme.add_triangle(a + i, a + j, b + i);
            forme.add_triangle(b + i, a + j, b + j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_verre_reste_dans_sa_place() {
        let zone = Rect::from_min_size(pos2(10.0, 20.0), vec2(120.0, 34.0));
        // Un rayon trop grand devient une pilule, sans déborder.
        for rayon in [0.0, 8.0, 17.0, 90.0] {
            let Shape::Vec(formes) = forme(zone, rayon, theme::survol(), 1.0) else {
                panic!("pas de reflets");
            };
            let Shape::Mesh(verre) = &formes[1] else {
                panic!("pas de reflets");
            };
            assert!(verre.is_valid());
            let bord = zone.expand(0.5);
            assert!(
                verre.vertices.iter().all(|v| bord.contains(v.pos)),
                "{rayon}"
            );
        }
    }
}
