//! Les décors, calculés une fois, et les panneaux posés devant. Ceux de Frutiger Aero et leurs
//! bulles sont ici ; ceux de Minecraft et de GTA VI, dans `blocs` et `vice`.

use std::cell::RefCell;

use eframe::egui::{ColorImage, Mesh, TextureHandle, TextureOptions};
use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Decor {
    #[default]
    Prairie,
    Ocean,
    Aurore,
    // Minecraft.
    Plaine,
    Grotte,
    Nether,
    // GTA VI.
    Couchant,
    Neons,
    Plage,
}

impl Decor {
    /// Le style auquel il appartient.
    pub fn theme(self) -> Theme {
        match self {
            Self::Prairie | Self::Ocean | Self::Aurore => Theme::Aero,
            Self::Plaine | Self::Grotte | Self::Nether => Theme::Minecraft,
            Self::Couchant | Self::Neons | Self::Plage => Theme::Gta,
        }
    }
}

const GRANDE: [usize; 2] = [1440, 900];
const PETITE: [usize; 2] = [320, 200];

/// Écart entre les panneaux et le bord de la fenêtre.
const MARGE: f32 = 7.0;
const RAYON: f32 = 14.0;

#[derive(Default)]
struct Images {
    scene: Option<(Decor, TextureHandle)>,
    apercus: Vec<(Decor, TextureHandle)>,
    bulle: Option<TextureHandle>,
}

thread_local! {
    static IMAGES: RefCell<Images> = RefCell::default();
}

/// Rend la mémoire du décor, une fois revenu à l'autre style.
pub fn oublier() {
    IMAGES.with_borrow_mut(|i| {
        i.scene = None;
        i.bulle = None;
    });
}

fn charger(ctx: &egui::Context, decor: Decor, taille: [usize; 2]) -> TextureHandle {
    let nom = format!("décor {decor:?} {}", taille[0]);
    if decor.theme() == Theme::Minecraft {
        let petite = taille == PETITE;
        // En grand, chaque carré reste net.
        let options = if petite {
            TextureOptions::LINEAR
        } else {
            TextureOptions::NEAREST
        };
        return ctx.load_texture(nom, blocs::scene(decor, petite), options);
    }
    ctx.load_texture(nom, scene(decor, taille), TextureOptions::LINEAR)
}

/// Le décor sur toute la fenêtre, et ce qui y bouge. `temps` : en secondes, arrêté avec la musique.
pub fn dessiner(dessin: &egui::Painter, zone: Rect, decor: Decor, temps: f32) {
    let ctx = dessin.ctx().clone();
    let scene = IMAGES.with_borrow_mut(|i| {
        if i.scene.as_ref().is_none_or(|(d, _)| *d != decor) {
            i.scene = Some((decor, charger(&ctx, decor, GRANDE)));
        }
        i.scene.as_ref().map(|(_, t)| t.id())
    });
    let uv = cadrage(zone);
    if let Some(scene) = scene {
        dessin.image(scene, zone, uv, Color32::WHITE);
    }
    match decor.theme() {
        Theme::Minecraft => return blocs::animer(dessin, zone, uv, decor, temps),
        Theme::Gta => return vice::animer(dessin, zone, uv, decor, temps),
        Theme::Verre | Theme::Aero => {}
    }
    let bulle = IMAGES.with_borrow_mut(|i| {
        let bulle = i.bulle.get_or_insert_with(|| {
            ctx.load_texture("bulle", image_bulle(160), TextureOptions::LINEAR)
        });
        bulle.id()
    });
    let entiere = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    for i in 0..13_u32 {
        let h = |n: u32| hasard(i * 7 + n, 91);
        let cote = 16.0 + 74.0 * h(0).powi(2);
        // Les grosses montent plus vite. Chacune a sa colonne, et se balance un peu.
        let vitesse = 7.0 + cote * 0.16;
        let course = zone.height() + 2.0 * cote;
        let y = zone.bottom() + cote - (temps * vitesse + h(1) * course).rem_euclid(course);
        let balance = (temps * (0.4 + h(2)) + h(3) * 6.0).sin() * 9.0;
        let x = zone.left() + (i as f32 + h(4)) / 13.0 * zone.width() + balance;
        let place = Rect::from_center_size(pos2(x, y), Vec2::splat(cote));
        dessin.image(bulle, place, entiere, Color32::from_white_alpha(225));
    }
}

/// Le même décor, en tout petit, pour les réglages.
pub fn apercu(ui: &egui::Ui, zone: Rect, decor: Decor) {
    let texture = IMAGES.with_borrow_mut(|i| {
        if let Some((_, t)) = i.apercus.iter().find(|(d, _)| *d == decor) {
            return t.id();
        }
        let texture = charger(ui.ctx(), decor, PETITE);
        let id = texture.id();
        i.apercus.push((decor, texture));
        id
    });
    Image::from_texture((texture, zone.size()))
        .uv(cadrage(zone))
        .corner_radius(CornerRadius::same(theme::coin(10)))
        .paint_at(ui, zone);
}

/// La part de l'image qui couvre la zone sans être étirée. Le bas, avec l'herbe, reste visible.
fn cadrage(zone: Rect) -> Rect {
    let voulue = zone.width() / zone.height().max(1.0);
    let image = GRANDE[0] as f32 / GRANDE[1] as f32;
    let (l, h) = ((voulue / image).min(1.0), (image / voulue).min(1.0));
    Rect::from_min_size(pos2((1.0 - l) / 2.0, 1.0 - h), vec2(l, h))
}

// --- Les panneaux ---

/// Une grande plaque : claire en Frutiger Aero, sombre dans les autres décors.
pub fn panneau(dessin: &egui::Painter, zone: Rect) {
    vitre::poser(dessin, zone, RAYON, theme::panneau(), 1.0);
}

/// Une plaque par colonne, et une pour la barre du haut.
pub fn colonnes(dessin: &egui::Painter, ecran: Rect, [gauche, droite]: [f32; 2], bas: f32) {
    let demi = MARGE / 2.0;
    let dehors = ecran.shrink(MARGE).with_max_y(bas - MARGE);
    let (a, b) = (ecran.left() + gauche, ecran.right() - droite);
    let haut = ecran.top() + 60.0;
    panneau(dessin, dehors.with_max_x(a - demi));
    panneau(dessin, dehors.with_min_x(a + demi).with_max_y(haut - demi));
    let dessous = dehors.with_min_y(haut + demi);
    let milieu = dessous.with_min_x(a + demi).with_max_x(b - demi);
    panneau(dessin, milieu);
    panneau(dessin, dessous.with_min_x(b + demi));
}

/// Le gros bouton lecture : une bille de couleur dans un anneau de métal.
pub fn orbe(dessin: &egui::Painter, centre: Pos2, rayon: f32, allume: bool) {
    let couleur = accent();
    let clair = |part: f32| couleur.lerp_to_gamma(Color32::WHITE, part);
    let fonce = couleur.lerp_to_gamma(NOIR, 0.22);
    if allume {
        let halo = clair(0.35).gamma_multiply(0.35);
        dessin.circle_filled(centre, rayon + 3.0, halo);
    }
    dessin.circle_filled(centre, rayon, Color32::from_rgb(118, 156, 186));
    let metal = Color32::from_rgb(196, 218, 234);
    boule(dessin, centre, rayon - 1.0, [Color32::WHITE, metal], -0.5);
    dessin.circle_filled(centre, rayon - 3.0, fonce);
    let lueur = clair(if allume { 0.62 } else { 0.42 });
    boule(dessin, centre, rayon - 3.5, [lueur, fonce], 0.75);
    // Le reflet du ciel, sur la moitié du haut.
    let reflet = Rect::from_min_max(
        centre - vec2(rayon * 0.66, rayon * 0.80),
        centre + vec2(rayon * 0.66, rayon * 0.02),
    );
    let arrondi = reflet.height() / 2.0;
    dessin.add(degrade(reflet, arrondi, &[(0.0, 0.72), (1.0, 0.10)]));
}

/// Un disque dont la couleur va du point `bas` (-1 en haut, 1 en bas) jusqu'au bord.
fn boule(dessin: &egui::Painter, centre: Pos2, rayon: f32, [dedans, bord]: [Color32; 2], bas: f32) {
    const PAS: u32 = 40;
    let mut forme = Mesh::default();
    forme.colored_vertex(centre + vec2(0.0, bas * rayon), dedans);
    for i in 0..PAS {
        let angle = i as f32 / PAS as f32 * std::f32::consts::TAU;
        forme.colored_vertex(centre + Vec2::angled(angle) * rayon, bord);
        forme.add_triangle(0, i + 1, (i + 1) % PAS + 1);
    }
    dessin.add(forme);
}

/// Du blanc plus ou moins fort, de haut en bas, dans un rectangle aux coins ronds.
/// `etapes` : (hauteur, force). Deux étapes à la même hauteur font une coupure nette.
pub fn degrade(zone: Rect, rayon: f32, etapes: &[(f32, f32)]) -> Shape {
    const PAS: usize = 8;
    let mut forme = Mesh::default();
    let rayon = rayon.min(zone.width() / 2.0).min(zone.height() / 2.0);
    let retrait = |y: f32| {
        let coin = (rayon - (y - zone.top()).min(zone.bottom() - y)).max(0.0);
        rayon - (rayon * rayon - coin * coin).max(0.0).sqrt()
    };
    for deux in etapes.windows(2) {
        let ((t0, f0), (t1, f1)) = (deux[0], deux[1]);
        if t1 <= t0 {
            continue;
        }
        for i in 0..=PAS {
            let part = i as f32 / PAS as f32;
            let y = egui::lerp(zone.y_range(), egui::lerp(t0..=t1, part));
            let force = egui::lerp(f0..=f1, part).clamp(0.0, 1.0);
            let couleur = Color32::from_white_alpha((force * 255.0) as u8);
            let x = retrait(y);
            let n = forme.vertices.len() as u32;
            forme.colored_vertex(pos2(zone.left() + x, y), couleur);
            forme.colored_vertex(pos2(zone.right() - x, y), couleur);
            if i > 0 {
                forme.add_triangle(n - 2, n - 1, n);
                forme.add_triangle(n, n - 1, n + 1);
            }
        }
    }
    Shape::mesh(forme)
}

// --- Le calcul des images ---

pub type Rvb = [f32; 3];

pub fn hasard(x: u32, y: u32) -> f32 {
    let mut n = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA77));
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32
}

pub fn doux(debut: f32, fin: f32, x: f32) -> f32 {
    let t = ((x - debut) / (fin - debut)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn melange(a: Rvb, b: Rvb, part: f32) -> Rvb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}

fn eclairer(a: Rvb, part: f32) -> Rvb {
    melange(a, [255.0; 3], part.clamp(0.0, 1.0))
}

/// Un bruit lisse, entre 0 et 1.
pub fn bruit(x: f32, y: f32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let (tx, ty) = (doux(0.0, 1.0, x - cx), doux(0.0, 1.0, y - cy));
    let h = |i: i32, j: i32| hasard((cx as i32 + i) as u32, (cy as i32 + j) as u32);
    let haut = h(0, 0) + (h(1, 0) - h(0, 0)) * tx;
    let bas = h(0, 1) + (h(1, 1) - h(0, 1)) * tx;
    haut + (bas - haut) * ty
}

pub fn nuage(x: f32, y: f32) -> f32 {
    let mut somme = 0.0;
    let mut force = 0.5;
    let (mut x, mut y) = (x, y);
    for _ in 0..4 {
        somme += bruit(x, y) * force;
        force *= 0.5;
        (x, y) = (x * 2.03 + 17.0, y * 2.03 + 9.0);
    }
    somme
}

/// Un dégradé qui passe par ces couleurs, à ces hauteurs.
pub fn etages(t: f32, couleurs: &[(f32, Rvb)]) -> Rvb {
    for deux in couleurs.windows(2) {
        let ((t0, a), (t1, b)) = (deux[0], deux[1]);
        if t < t1 {
            return melange(a, b, ((t - t0) / (t1 - t0)).clamp(0.0, 1.0));
        }
    }
    couleurs[couleurs.len() - 1].1
}

/// Un ruban de lumière : net d'un côté, il s'éteint doucement de l'autre.
fn ruban(ecart: f32, largeur: f32) -> f32 {
    if ecart < 0.0 {
        (ecart / 0.004).exp()
    } else {
        (-ecart / largeur).exp()
    }
}

/// `u` va de 0 à 1,6 et `v` de 0 en haut à 1 en bas.
fn couleur(decor: Decor, u: f32, v: f32) -> Rvb {
    match decor {
        Decor::Prairie => prairie(u, v),
        Decor::Ocean => ocean(u, v),
        Decor::Aurore => aurore(u, v),
        _ => vice::couleur(decor, u, v),
    }
}

fn prairie(u: f32, v: f32) -> Rvb {
    let loin = 0.70 + 0.045 * (u * 2.3 + 0.4).sin();
    let pres = 0.80 - 0.075 * (u * 2.0 + 2.3).sin();
    if v > pres {
        let fond = (v - pres) / (1.0 - pres);
        let herbe = etages(
            fond,
            &[
                (0.0, [186.0, 232.0, 74.0]),
                (0.18, [122.0, 201.0, 44.0]),
                (1.0, [34.0, 128.0, 26.0]),
            ],
        );
        // Des brins : un bruit fin, étiré en hauteur.
        let brins = (bruit(u * 420.0, v * 90.0) - 0.5) * 26.0 * doux(0.0, 0.3, fond);
        return herbe.map(|c| c + brins);
    }
    if v > loin {
        let fond = (v - loin) / 0.24;
        return melange([172.0, 226.0, 128.0], [84.0, 178.0, 78.0], fond.min(1.0));
    }
    let mut ciel = etages(
        v / 0.72,
        &[
            (0.0, [14.0, 112.0, 206.0]),
            (0.45, [74.0, 180.0, 240.0]),
            (1.0, [214.0, 244.0, 255.0]),
        ],
    );
    let nuages = doux(0.46, 0.78, nuage(u * 2.6 + 3.0, v * 6.5));
    ciel = eclairer(ciel, nuages * 0.85 * doux(0.02, 0.25, v));
    let soleil = (u - 1.22).powi(2) + (v - 0.10).powi(2);
    ciel = eclairer(ciel, (-soleil * 14.0).exp() * 0.75);
    let vague = 0.40 + 0.10 * (u * 2.1 + 0.8).sin();
    eclairer(ciel, ruban(v - vague, 0.10) * 0.26)
}

fn ocean(u: f32, v: f32) -> Rvb {
    let eau = etages(
        v,
        &[
            (0.0, [196.0, 246.0, 255.0]),
            (0.22, [92.0, 212.0, 242.0]),
            (0.62, [22.0, 142.0, 212.0]),
            (1.0, [6.0, 78.0, 156.0]),
        ],
    );
    // Les rayons partent tous du même point, au-dessus de l'eau.
    let angle = (u - 0.95) / (v + 0.42);
    let rayons = doux(0.42, 0.92, bruit(angle * 11.0, 3.0)) * (1.0 - v).powf(1.4);
    let eau = eclairer(eau, rayons * 0.55);
    let vague = 0.12 + 0.035 * (u * 4.2).sin() + 0.02 * (u * 9.0 + 1.0).sin();
    let eau = eclairer(eau, ruban(v - vague, 0.05) * 0.45);
    let fond = 0.86 + 0.05 * (u * 2.4 + 1.0).sin();
    eclairer(eau, ruban(v - fond, 0.12) * 0.16)
}

fn aurore(u: f32, v: f32) -> Rvb {
    let mut c = etages(
        u * 0.28 + v * 0.62,
        &[
            (0.0, [10.0, 84.0, 158.0]),
            (0.38, [24.0, 160.0, 200.0]),
            (0.70, [70.0, 204.0, 168.0]),
            (1.0, [196.0, 238.0, 116.0]),
        ],
    );
    for (hauteur, ampleur, pente, largeur, force) in [
        (0.24, 0.13, 2.0, 0.22, 0.42),
        (0.46, 0.16, 1.6, 0.26, 0.34),
        (0.70, 0.12, 2.5, 0.18, 0.38),
    ] {
        let ligne = hauteur + ampleur * (u * pente + hauteur * 9.0).sin();
        // Le ruban respire : plus vif par endroits.
        let vif = 0.45 + 0.55 * bruit(u * 2.4 + hauteur * 30.0, 1.0);
        c = eclairer(c, ruban(v - ligne, largeur) * force * vif);
    }
    c
}

/// Le décor entier, calculé sur plusieurs fils : une image par fil et par tranche.
fn scene(decor: Decor, [l, h]: [usize; 2]) -> ColorImage {
    // Des ronds de lumière flous, comme sur une photo.
    let nombre = if decor.theme() == Theme::Aero { 11 } else { 0 };
    let ronds: Vec<[f32; 4]> = (0..nombre)
        .map(|i| {
            let n = |j: u32| hasard(i * 5 + j, 40 + decor as u32);
            [
                n(0) * 1.6,
                n(1) * 0.95,
                0.025 + 0.075 * n(2),
                0.05 + 0.08 * n(3),
            ]
        })
        .collect();
    let mut pixels = vec![Color32::BLACK; l * h];
    let fils = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let lignes = h.div_ceil(fils);
    let echelle = 1.0 / h as f32;
    let ronds = &ronds;
    std::thread::scope(|fil| {
        for (i, tranche) in pixels.chunks_mut(lignes * l).enumerate() {
            fil.spawn(move || {
                for (n, pixel) in tranche.iter_mut().enumerate() {
                    let (x, y) = (n % l, i * lignes + n / l);
                    let (u, v) = (x as f32 * 1.6 / l as f32, y as f32 * echelle);
                    let mut c = couleur(decor, u, v);
                    for [cx, cy, rayon, force] in ronds {
                        let (dx, dy) = (u - cx, v - cy);
                        let carre = dx * dx + dy * dy;
                        if carre < rayon * rayon {
                            let t = carre.sqrt() / rayon;
                            let bord = 1.0 - doux(0.94, 1.0, t);
                            c = eclairer(c, force * (0.6 + 0.6 * t * t * t) * bord);
                        }
                    }
                    // Un grain invisible, sans lequel les dégradés feraient des bandes.
                    let grain = hasard(x as u32, y as u32);
                    let [r, v, b] = c.map(|c| (c + grain).clamp(0.0, 255.0) as u8);
                    *pixel = Color32::from_rgb(r, v, b);
                }
            });
        }
    });
    ColorImage::new([l, h], pixels)
}

/// Une bulle de savon : presque rien au milieu, un bord irisé et deux reflets.
fn image_bulle(cote: usize) -> ColorImage {
    let pixels = (0..cote * cote)
        .map(|n| {
            let de = |i: usize| (i as f32 + 0.5) / cote as f32 * 2.0 - 1.0;
            let (x, y) = (de(n % cote) * 1.03, de(n / cote) * 1.03);
            let r = x.hypot(y);
            let dedans = 1.0 - doux(0.97, 1.0, r);
            let tour = r.powi(5) * 0.62 + 0.05;
            let reflet = |cx: f32, cy: f32, l: f32, h: f32| {
                let (dx, dy) = (x - cx, y - cy);
                // L'ellipse suit le tour de la bulle.
                let (a, b) = ((dx - dy) * 0.707, (dx + dy) * 0.707);
                1.0 - doux(0.35, 1.0, (a / l).hypot(b / h))
            };
            let vif = reflet(-0.40, -0.46, 0.36, 0.20) * 0.9 + reflet(0.50, 0.52, 0.28, 0.10) * 0.5;
            let alpha = ((tour + vif) * dedans).clamp(0.0, 1.0);
            let angle = y.atan2(x);
            let teinte = [
                225.0 + 30.0 * (angle * 2.0).sin(),
                246.0,
                250.0 + 5.0 * (angle * 3.0).cos(),
            ];
            let blanc = (vif / (tour + vif)).clamp(0.0, 1.0);
            let [r, v, b] = melange(teinte, [255.0; 3], blanc).map(|c| (c * alpha) as u8);
            Color32::from_rgba_premultiplied(r, v, b, (alpha * 255.0) as u8)
        })
        .collect();
    ColorImage::new([cote, cote], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_reflets_restent_dans_leur_place() {
        let zone = Rect::from_min_size(pos2(5.0, 9.0), vec2(80.0, 34.0));
        for rayon in [0.0, 12.0, 90.0] {
            let etapes = [(0.0, 0.6), (0.5, 0.2), (0.5, 0.0), (1.0, 0.3)];
            let Shape::Mesh(forme) = degrade(zone, rayon, &etapes) else {
                panic!("pas de forme");
            };
            assert!(forme.is_valid());
            let bord = zone.expand(0.01);
            assert!(forme.vertices.iter().all(|s| bord.contains(s.pos)));
        }
    }

    #[test]
    fn le_decor_couvre_sans_etirer() {
        for taille in [vec2(1240.0, 760.0), vec2(384.0, 152.0), vec2(600.0, 900.0)] {
            let uv = cadrage(Rect::from_min_size(Pos2::ZERO, taille));
            assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0 && uv.max.y <= 1.001);
            let pris = uv.width() * GRANDE[0] as f32 / (uv.height() * GRANDE[1] as f32);
            assert!((pris - taille.x / taille.y).abs() < 0.01, "{uv:?}");
        }
    }

    #[test]
    fn chaque_decor_est_clair_et_different() {
        let images = [Decor::Prairie, Decor::Ocean, Decor::Aurore].map(|d| scene(d, [48, 30]));
        for image in &images {
            let total: u32 = image.pixels().iter().map(|p| u32::from(p.g())).sum();
            assert!(total / image.pixels().len() as u32 > 110);
        }
        assert_ne!(images[0].pixels(), images[1].pixels());
        assert_ne!(images[1].pixels(), images[2].pixels());
    }

    #[test]
    fn les_autres_decors_se_dessinent() {
        let mut vus: Vec<ColorImage> = Vec::new();
        for decor in [Decor::Plaine, Decor::Grotte, Decor::Nether] {
            assert_eq!(decor.theme(), Theme::Minecraft);
            let grande = blocs::scene(decor, false);
            // Les mêmes proportions que les autres : le cadrage est commun.
            assert_eq!(
                grande.resolution()[0] * GRANDE[1],
                grande.resolution()[1] * GRANDE[0]
            );
            vus.push(blocs::scene(decor, true));
        }
        for decor in [Decor::Couchant, Decor::Neons, Decor::Plage] {
            assert_eq!(decor.theme(), Theme::Gta);
            vus.push(scene(decor, [48, 30]));
        }
        for (i, a) in vus.iter().enumerate() {
            assert!(a.pixels().iter().any(|p| *p != a.pixels()[0]));
            assert!(vus[i + 1..].iter().all(|b| a.pixels() != b.pixels()));
        }
    }
}
