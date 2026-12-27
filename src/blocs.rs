//! Le style Minecraft : des paysages en blocs, des boutons de pierre et des coins carrés. Tout est
//! calculé ici, sans aucune image du jeu.

use eframe::egui::ColorImage;

use super::aero::{Decor, Rvb, bruit, etages, hasard, melange};
use super::*;

/// Un bloc fait 16 points de côté, comme il se doit.
const BLOC: i32 = 16;
const GRANDE: [i32; 2] = [480, 300];
const PETITE: [i32; 2] = [160, 100];

// --- Les plaques et les boutons ---

/// Un rectangle en relief : clair en haut à gauche, sombre en bas à droite, un trait noir autour.
pub fn plaque(zone: Rect, fond: Color32, eclat: f32) -> Shape {
    let e = if zone.height() <= 24.0 { 1.5 } else { 2.5 };
    let mut formes = Vec::with_capacity(9);
    if fond.a() > 0 {
        formes.push(Shape::rect_filled(zone, 0, fond));
    }
    cadre(&mut formes, zone, 1.5, [Color32::from_black_alpha(210); 2]);
    let clair = Color32::from_white_alpha((105.0 * eclat.min(1.0)) as u8);
    let sombre = Color32::from_black_alpha((120.0 * eclat.min(1.0)) as u8);
    cadre(&mut formes, zone.shrink(1.5), e, [clair, sombre]);
    Shape::Vec(formes)
}

/// Quatre bandes de `e` points : les couleurs du haut et de la gauche, puis du bas et de la droite.
fn cadre(formes: &mut Vec<Shape>, zone: Rect, e: f32, [clair, sombre]: [Color32; 2]) {
    let (g, h, d, b) = (zone.left(), zone.top(), zone.right(), zone.bottom());
    for (coin, bout, couleur) in [
        (pos2(g, h), pos2(d, h + e), clair),
        (pos2(g, h + e), pos2(g + e, b - e), clair),
        (pos2(g, b - e), pos2(d, b), sombre),
        (pos2(d - e, h + e), pos2(d, b - e), sombre),
    ] {
        formes.push(Shape::rect_filled(
            Rect::from_min_max(coin, bout),
            0,
            couleur,
        ));
    }
}

/// Le gros bouton lecture : un bloc de couleur, entouré de blanc sous la souris.
pub fn bouton(dessin: &egui::Painter, centre: Pos2, rayon: f32, allume: bool) {
    let zone = Rect::from_center_size(centre, Vec2::splat(rayon * 2.0));
    dessin.rect_filled(zone, 0, accent());
    // Les petites taches d'un bloc, toujours aux mêmes endroits.
    let pas = zone.width() / 8.0;
    for i in 0..64_u32 {
        let force = hasard(i, 5);
        let coin = zone.min + vec2((i % 8) as f32, (i / 8) as f32) * pas;
        let tache = if force > 0.5 {
            Color32::from_white_alpha((force * 38.0) as u8)
        } else {
            Color32::from_black_alpha((force * 90.0) as u8)
        };
        dessin.rect_filled(Rect::from_min_size(coin, Vec2::splat(pas)), 0, tache);
    }
    dessin.add(plaque(zone, Color32::TRANSPARENT, 1.0));
    if allume {
        let tour = Stroke::new(2.0, Color32::WHITE);
        dessin.rect_stroke(zone, 0, tour, egui::StrokeKind::Outside);
    }
}

// --- Ce qui bouge ---

/// Des nuages carrés au-dessus de la plaine, des braises ailleurs.
pub fn animer(dessin: &egui::Painter, zone: Rect, uv: Rect, decor: Decor, temps: f32) {
    // Un point du décor, à l'écran.
    let point = zone.width() / (uv.width() * GRANDE[0] as f32);
    if decor == Decor::Plaine {
        let origine = zone.top() - uv.top() * GRANDE[1] as f32 * point;
        let blanc = Color32::from_white_alpha(205);
        for i in 0..5_u32 {
            let h = |n: u32| hasard(i * 9 + n, 23);
            let cote = 8.0 * point;
            let course = zone.width() + 24.0 * cote;
            let depart = (i as f32 + h(0) * 0.6) / 5.0 * course;
            let x = (depart + temps * (5.0 + 4.0 * h(1))).rem_euclid(course) - 12.0 * cote;
            let y = origine + (10.0 + (h(2) * 5.0).floor() * 8.0) * point;
            let long = 5.0 + (h(3) * 5.0).floor();
            for (dx, dy, l) in [(1.0, 0.0, long - 2.0), (0.0, 1.0, long + 1.0)] {
                let coin = pos2(zone.left() + x + dx * cote, y + dy * cote);
                let morceau = Rect::from_min_size(coin, vec2(l * cote, cote));
                dessin.rect_filled(morceau, 0, blanc);
            }
        }
        return;
    }
    for i in 0..22_u32 {
        let h = |n: u32| hasard(i * 7 + n, 57);
        let course = zone.height() + 40.0;
        let monte = (temps * (14.0 + 26.0 * h(0)) + h(1) * course).rem_euclid(course);
        let x = zone.left() + h(2) * zone.width() + (temps * 0.8 + h(3) * 6.0).sin() * 8.0;
        let vie = 1.0 - monte / course;
        let cote = (1.0 + (h(4) * 2.0).floor()) * point;
        let braise = Color32::from_rgb(255, 120 + (110.0 * h(5)) as u8, 40).gamma_multiply(vie);
        let place = Rect::from_min_size(pos2(x, zone.bottom() - monte), Vec2::splat(cote));
        dessin.rect_filled(place, 0, braise);
    }
}

// --- Les blocs ---

fn h(x: i32, y: i32, n: u32) -> f32 {
    hasard((x + 1000) as u32, (y + 1000) as u32 + n * 4099)
}

fn taches(x: i32, y: i32, n: u32, base: Rvb, force: f32) -> Rvb {
    // Quatre teintes seulement : un vrai bloc n'a que quelques couleurs.
    let teinte = (h(x, y, n) * 4.0).floor() / 3.0 - 0.5;
    base.map(|c| c * (1.0 + teinte * force))
}

fn terre(x: i32, y: i32) -> Rvb {
    taches(x, y, 1, [132.0, 94.0, 64.0], 0.34)
}

fn herbe(x: i32, y: i32) -> Rvb {
    taches(x, y, 2, [106.0, 164.0, 60.0], 0.30)
}

fn pierre(x: i32, y: i32) -> Rvb {
    taches(x / 2, y, 3, [126.0, 126.0, 128.0], 0.16)
}

fn brique(x: i32, y: i32, base: Rvb) -> Rvb {
    let rang = y.div_euclid(4);
    let joint = y.rem_euclid(4) == 3 || (x + rang % 2 * 4).rem_euclid(8) == 7;
    taches(x, y, 4, base, 0.16).map(|c| if joint { c * 0.6 } else { c })
}

fn lave(x: i32, y: i32) -> Rvb {
    let n = bruit(x as f32 * 0.16, y as f32 * 0.3) * 0.75 + h(x / 2, y / 2, 5) * 0.25;
    etages(
        (n * 6.0).floor() / 6.0,
        &[
            (0.0, [196.0, 58.0, 8.0]),
            (0.5, [236.0, 116.0, 20.0]),
            (1.0, [255.0, 220.0, 110.0]),
        ],
    )
}

/// De la pierre, avec parfois du minerai dedans.
fn sous_sol(x: i32, y: i32) -> Rvb {
    let (bx, by) = (x.div_euclid(BLOC), y.div_euclid(BLOC));
    let minerai = match h(bx, by, 6) {
        n if n < 0.045 => [82.0, 226.0, 222.0],
        n if n < 0.08 => [250.0, 208.0, 70.0],
        n if n < 0.11 => [226.0, 40.0, 34.0],
        n if n < 0.13 => [46.0, 210.0, 104.0],
        n if n < 0.20 => [44.0, 44.0, 48.0],
        _ => return pierre(x, y),
    };
    let (tx, ty) = (x.rem_euclid(BLOC), y.rem_euclid(BLOC));
    let dedans = (2..14).contains(&tx) && (2..14).contains(&ty);
    if dedans && h(x / 2, y / 2, 7) > 0.68 {
        taches(x, y, 8, minerai, 0.3)
    } else {
        pierre(x, y)
    }
}

// --- Les paysages ---

fn vague(bx: i32, a: f32, b: f32) -> i32 {
    let x = bx as f32;
    (1.7 * (x * 0.43 + a).sin() + 0.9 * (x * 1.1 + b).sin()).round() as i32
}

fn plaine(x: i32, y: i32) -> Rvb {
    const EAU: i32 = 14;
    let (bx, by) = (x.div_euclid(BLOC), y.div_euclid(BLOC));
    let (tx, ty) = (x.rem_euclid(BLOC), y.rem_euclid(BLOC));
    let sol = |bx: i32| 13 - vague(bx, 0.6, 0.0);
    let haut = sol(bx);
    if by == haut {
        let frange = 3 + (h(x, 0, 9) * 3.5) as i32;
        return if ty < frange && haut <= EAU {
            herbe(x, y)
        } else {
            terre(x, y)
        };
    }
    if by > haut {
        return if by <= haut + 2 {
            terre(x, y)
        } else {
            sous_sol(x, y)
        };
    }
    // Les arbres : un tronc, et des feuilles avec quelques trous.
    for tronc in [3, 11, 18, 26] {
        let pied = sol(tronc);
        let (dx, monte) = ((bx - tronc).abs(), pied - by);
        let feuilles = match monte {
            3 | 4 => dx <= 2,
            5 => dx <= 1,
            6 => dx == 0 || (dx == 1 && ty >= 8),
            _ => false,
        };
        if feuilles && h(x, y, 10) > 0.05 {
            let ombre = if h(x / 2, y / 2, 11) > 0.6 { 0.72 } else { 1.0 };
            return taches(x, y, 12, [64.0, 128.0, 44.0], 0.42).map(|c| c * ombre);
        }
        if dx == 0 && (1..=4).contains(&monte) {
            let fibre = if h(x, y / 5, 13) > 0.6 { 0.72 } else { 1.0 };
            return [110.0, 84.0, 50.0].map(|c| c * fibre);
        }
    }
    if by >= EAU {
        let clair = if ty < 2 && by == EAU { 1.35 } else { 1.0 };
        return taches(x / 4, y, 14, [52.0, 104.0, 206.0], 0.14).map(|c| c * clair);
    }
    // Des fleurs et des herbes hautes.
    if by == haut - 1 && haut <= EAU {
        let choix = h(bx, 3, 15);
        if choix < 0.22 {
            let couleur = if choix < 0.11 {
                [226.0, 44.0, 40.0]
            } else {
                [252.0, 218.0, 54.0]
            };
            if (6..10).contains(&tx) && (6..10).contains(&ty) {
                return taches(x, y, 16, couleur, 0.2);
            }
            if tx == 7 && ty >= 10 {
                return [58.0, 124.0, 40.0];
            }
        } else if choix < 0.6 && f32::from(ty as i16) > 15.0 - h(x, 5, 17) * 11.0 && x % 2 == 0 {
            return herbe(x, y).map(|c| c * 0.88);
        }
    }
    let cretes = 128
        - 8 * ((x / 8) as f32 * 0.17 + 2.0)
            .sin()
            .mul_add(3.0, 0.0)
            .round() as i32;
    if y >= cretes {
        let loin = taches(x / 2, y / 2, 18, [112.0, 168.0, 132.0], 0.08);
        return melange(loin, [176.0, 210.0, 236.0], 0.35);
    }
    if (384..412).contains(&x) && (22..50).contains(&y) {
        let bord = !(388..408).contains(&x) || !(26..46).contains(&y);
        return if bord {
            [255.0, 238.0, 150.0]
        } else {
            [255.0, 252.0, 224.0]
        };
    }
    // Le ciel descend par marches, comme le reste.
    let t = (y / 6 * 6) as f32 / 150.0;
    melange([92.0, 148.0, 246.0], [186.0, 216.0, 255.0], t.min(1.0))
}

const TORCHES: [(i32, i32); 5] = [(4, 8), (10, 6), (16, 9), (22, 6), (27, 9)];

fn grotte(x: i32, y: i32) -> Rvb {
    const LAVE: i32 = 16;
    let (bx, by) = (x.div_euclid(BLOC), y.div_euclid(BLOC));
    let (tx, ty) = (x.rem_euclid(BLOC), y.rem_euclid(BLOC));
    let plafond = 3 + vague(bx, 2.0, 1.0);
    let sol = 14 - vague(bx, 4.4, 3.0);
    if TORCHES.contains(&(bx, by)) && (7..9).contains(&tx) && ty >= 4 {
        return match ty {
            4 => [255.0, 250.0, 210.0],
            5 | 6 => [255.0, 206.0, 80.0],
            _ => taches(x, y, 19, [126.0, 92.0, 52.0], 0.2),
        };
    }
    if by >= LAVE && by < sol {
        return lave(x, y);
    }
    let creux = by > plafond && by < sol;
    let matiere = if creux {
        pierre(x, y).map(|c| c * 0.66)
    } else {
        sous_sol(x, y)
    };
    // La lumière baisse par petits carrés, en s'éloignant des torches et de la lave.
    let (lx, ly) = ((x / 4 * 4 + 2) as f32, (y / 4 * 4 + 2) as f32);
    let mut lumiere = 0.0_f32;
    for (a, b) in TORCHES {
        let ecart = (lx - (a * BLOC + 8) as f32).hypot(ly - (b * BLOC + 5) as f32);
        lumiere = lumiere.max(1.0 - ecart / 135.0);
    }
    lumiere = lumiere.max((ly - 215.0) / 130.0).max(0.0);
    let teinte = melange([0.40, 0.42, 0.52], [1.85, 1.48, 1.0], lumiere);
    std::array::from_fn(|i| matiere[i] * teinte[i])
}

fn nether(x: i32, y: i32) -> Rvb {
    const LAVE: i32 = 15;
    let (bx, by) = (x.div_euclid(BLOC), y.div_euclid(BLOC));
    let roche = |x, y| taches(x, y, 20, [118.0, 40.0, 38.0], 0.55);
    let plafond = 2 + vague(bx, 1.0, 5.0);
    let sol = 14 - vague(bx, 3.0, 2.0);
    if by <= plafond {
        return roche(x, y);
    }
    // Des pierres qui brillent, accrochées au plafond.
    if by <= plafond + 2 && h(bx / 2, 1, 21) > 0.62 && h(bx, by, 22) > 0.25 {
        return taches(x / 2, y / 2, 23, [236.0, 184.0, 104.0], 0.6);
    }
    if by >= sol {
        return roche(x, y);
    }
    if by >= LAVE {
        return lave(x, y);
    }
    // La forteresse, au fond, avec ses piliers.
    let mur = [62.0, 28.0, 36.0];
    if (12..29).contains(&bx) {
        let creneau = y >= 7 * BLOC + 8 && (bx % 2 == 0 || y >= 8 * BLOC);
        if (creneau && y < 9 * BLOC + 8) || (bx % 5 == 3 && y >= 9 * BLOC) {
            return brique(x, y, mur);
        }
    }
    if matches!(bx, 7 | 8) {
        // Une chute de lave.
        return lave(x, y / 3);
    }
    let fond = 9 * BLOC - 8 * ((x / 8) as f32 * 0.21).sin().mul_add(2.5, 0.0).round() as i32;
    if y > fond {
        return taches(x / 2, y / 2, 24, [104.0, 30.0, 24.0], 0.14);
    }
    let t = (y / 6 * 6) as f32 / 230.0;
    melange([58.0, 12.0, 14.0], [176.0, 58.0, 26.0], t.min(1.0))
}

/// `petite` : un morceau du paysage seulement, pour que les blocs restent visibles.
pub fn scene(decor: Decor, petite: bool) -> ColorImage {
    let ([l, h], [ox, oy]) = match decor {
        _ if !petite => (GRANDE, [0, 0]),
        Decor::Grotte => (PETITE, [96, 78]),
        Decor::Nether => (PETITE, [92, 100]),
        _ => (PETITE, [128, 122]),
    };
    let texel = match decor {
        Decor::Grotte => grotte,
        Decor::Nether => nether,
        _ => plaine,
    };
    let pixels = (0..l * h)
        .map(|n| {
            let [r, v, b] = texel(ox + n % l, oy + n / l).map(|c| c.clamp(0.0, 255.0) as u8);
            Color32::from_rgb(r, v, b)
        })
        .collect();
    ColorImage::new([l as usize, h as usize], pixels)
}
