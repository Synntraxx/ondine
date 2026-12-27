//! Le style GTA VI : couchers de soleil, palmiers et néons. Tout est calculé ici, sans aucune image
//! du jeu.

use eframe::egui::Mesh;

use super::aero::{Decor, Rvb, bruit, doux, etages, hasard, melange, nuage};
use super::*;

const ROSE: Color32 = Color32::from_rgb(255, 62, 154);
const ORANGE: Color32 = Color32::from_rgb(255, 166, 74);

// --- Les plaques et les boutons ---

/// Une plaque sombre, avec un trait qui passe du rose à l'orange.
pub fn plaque(zone: Rect, rayon: f32, fond: Color32, eclat: f32) -> Shape {
    let mut formes = Vec::with_capacity(3);
    if fond.a() > 0 {
        formes.push(Shape::rect_filled(zone, rayon, fond));
        // Une lueur en haut, comme si le soleil passait derrière.
        let fin = (48.0 / zone.height()).min(0.6);
        let lueur = [(0.0, 0.13 * eclat), (fin, 0.0)];
        formes.push(aero::degrade(zone, rayon, &lueur));
    }
    let force = (0.85 * eclat).min(0.9);
    let mut trait_ = Mesh::default();
    let tour = vitre::contour(zone, rayon);
    let taille = zone.width() + zone.height();
    let nombre = tour.len() as u32;
    for (i, (ecart, part)) in [(0.4, 0.0), (-0.3, 1.0), (-1.0, 1.0), (-1.8, 0.0)]
        .into_iter()
        .enumerate()
    {
        for (j, (point, normale)) in tour.iter().enumerate() {
            let avance = (point.x - zone.left() + point.y - zone.top()) / taille;
            let couleur = ROSE.lerp_to_gamma(ORANGE, avance);
            trait_.colored_vertex(
                *point + *normale * ecart,
                couleur.gamma_multiply(force * part),
            );
            if i > 0 {
                let a = (i as u32 - 1) * nombre + j as u32;
                let b = (i as u32 - 1) * nombre + (j as u32 + 1) % nombre;
                trait_.add_triangle(a, b, a + nombre);
                trait_.add_triangle(a + nombre, b, b + nombre);
            }
        }
    }
    formes.push(Shape::mesh(trait_));
    Shape::Vec(formes)
}

/// Le gros bouton lecture : un petit soleil couchant.
pub fn bouton(dessin: &egui::Painter, centre: Pos2, rayon: f32, allume: bool) {
    let halo = ROSE.gamma_multiply(if allume { 0.20 } else { 0.12 });
    for plus in [2.0, 4.0, 6.0] {
        dessin.circle_filled(centre, rayon + plus, halo);
    }
    const PAS: u32 = 48;
    let teinte = |y: f32| {
        let couleur = ORANGE.lerp_to_gamma(ROSE, (y + 1.0) / 2.0);
        couleur.lerp_to_gamma(Color32::WHITE, if allume { 0.18 } else { 0.0 })
    };
    let mut forme = Mesh::default();
    forme.colored_vertex(centre, teinte(0.0));
    for i in 0..PAS {
        let sens = Vec2::angled(i as f32 / PAS as f32 * std::f32::consts::TAU);
        forme.colored_vertex(centre + sens * rayon, teinte(sens.y));
        forme.add_triangle(0, i + 1, (i + 1) % PAS + 1);
    }
    dessin.add(forme);
    let bord = Stroke::new(1.5, Color32::from_white_alpha(120));
    dessin.circle_stroke(centre, rayon - 0.7, bord);
}

// --- Ce qui bouge ---

/// Des oiseaux et des reflets sur l'eau ; la nuit, des voitures.
pub fn animer(dessin: &egui::Painter, zone: Rect, uv: Rect, decor: Decor, temps: f32) {
    let place =
        |x: f32, y: f32| zone.min + vec2(x - uv.left(), y - uv.top()) / uv.size() * zone.size();
    let nuit = decor == Decor::Neons;
    let (debut, fin) = match decor {
        Decor::Plage => (0.64, 0.78),
        Decor::Neons => (0.78, 0.99),
        _ => (0.73, 0.92),
    };
    for i in 0..34_u32 {
        let h = |n: u32| hasard(i * 7 + n, 71);
        let force = (temps * (0.7 + h(0) * 1.4) + h(1) * 6.0).sin().max(0.0);
        let y = egui::lerp(debut..=fin, h(2));
        // Au coucher du soleil, les reflets restent sous lui.
        let x = if decor == Decor::Couchant {
            0.5 + (h(3) - 0.5) * (0.12 + (y - debut) * 1.6)
        } else {
            h(3)
        };
        let couleur = if nuit && h(4) > 0.5 {
            Color32::from_rgb(90, 230, 255)
        } else if nuit {
            Color32::from_rgb(255, 110, 200)
        } else {
            Color32::from_rgb(255, 236, 196)
        };
        let milieu = place(x, y);
        let demi = 4.0 + 12.0 * h(5) * (y - debut + 0.05) / (fin - debut);
        let trait_ = Stroke::new(1.5, couleur.gamma_multiply(force * 0.7));
        dessin.hline(milieu.x - demi..=milieu.x + demi, milieu.y, trait_);
    }
    if nuit {
        for i in 0..14_u32 {
            let h = |n: u32| hasard(i * 5 + n, 33);
            let droite = i % 2 == 0;
            let avance = (h(0) + temps * (0.025 + 0.03 * h(1))).fract();
            let (x, sens, couleur) = if droite {
                (avance, -1.0, Color32::from_rgb(255, 60, 60))
            } else {
                (1.0 - avance, 1.0, Color32::from_rgb(255, 244, 206))
            };
            let phare = place(x, if droite { 0.757 } else { 0.752 });
            for (loin, force) in [(0.0, 1.0), (4.0, 0.45), (8.0, 0.2)] {
                let point = phare + vec2(sens * loin, 0.0);
                dessin.circle_filled(point, 1.7, couleur.gamma_multiply(force));
            }
        }
        return;
    }
    for i in 0..6_u32 {
        let h = |n: u32| hasard(i * 5 + n, 12);
        let avance = (h(0) + temps * (0.006 + 0.006 * h(1))).fract();
        let vol = (temps * 0.5 + h(2) * 6.0).sin() * 0.012;
        let c = place(avance * 1.1 - 0.05, 0.12 + 0.26 * h(3) + vol);
        let aile = 5.0 + 5.0 * h(4);
        let bat = (temps * (5.0 + 2.0 * h(5)) + h(2) * 9.0).sin() * 0.35 * aile;
        let couleur = Color32::from_rgba_unmultiplied(48, 14, 58, 210);
        for sens in [-1.0, 1.0] {
            let coude = c + vec2(sens * aile * 0.5, -aile * 0.35 - bat * 0.5);
            let bout = c + vec2(sens * aile, -bat);
            dessin.line_segment([c, coude], Stroke::new(1.6, couleur));
            dessin.line_segment([coude, bout], Stroke::new(1.2, couleur));
        }
    }
}

// --- Les paysages ---

/// Net à un pixel près : 1 dedans, 0 dehors.
fn net(ecart: f32) -> f32 {
    1.0 - doux(-0.0008, 0.0008, ecart)
}

struct Palmier {
    x: f32,
    haut: f32,
    penche: f32,
    /// Longueur des palmes.
    palmes: f32,
}

impl Palmier {
    /// À quel point ce palmier couvre ce point. Il part toujours du bas de l'image.
    fn couvre(&self, u: f32, v: f32) -> f32 {
        let monte = (1.02 - v) / self.haut;
        let mut couvert = 0.0_f32;
        if (0.0..=1.0).contains(&monte) {
            let milieu = self.x + self.penche * monte * monte;
            // Des anneaux le long du tronc.
            let anneau = 0.0010 * (v * 420.0).sin();
            let epais = self.palmes * (0.052 - 0.024 * monte) + anneau;
            couvert = net((u - milieu).abs() - epais);
        }
        let (dx, dy) = (u - self.x - self.penche, v - 1.02 + self.haut);
        let long = self.palmes;
        if dx.abs() > long * 1.05 || dy < -long * 1.05 || dy > long * 1.3 {
            return couvert;
        }
        for (i, angle) in [-0.35_f32, 0.05, 0.42, 0.80, 1.18].into_iter().enumerate() {
            for sens in [-1.0, 1.0] {
                let portee = long * (0.80 + 0.20 * hasard(i as u32, (sens + 2.0) as u32));
                let s = dx * sens / (portee * angle.cos());
                if !(0.0..1.0).contains(&s) {
                    continue;
                }
                let ligne = portee * (-angle.sin() * s + 0.85 * s * s);
                let ecart = dy - ligne;
                // Les folioles pendent sous la nervure, de plus en plus courtes.
                let dent = 0.45 + 0.55 * (s * 26.0).fract();
                let pend = portee * 0.24 * (s * 7.0).min(1.0) * (1.0 - s).powf(0.7) * dent;
                let dessus = portee * 0.018;
                couvert = couvert.max(net(ecart - pend) * net(-ecart - dessus));
            }
        }
        couvert
    }
}

fn palmiers(c: Rvb, u: f32, v: f32, ombre: Rvb, liste: &[Palmier]) -> Rvb {
    let couvert = liste.iter().map(|p| p.couvre(u, v)).fold(0.0, f32::max);
    melange(c, ombre, couvert)
}

/// Des immeubles : leur hauteur ici, la place dans l'immeuble (0 à 1) et son numéro.
fn immeuble(u: f32, largeur: f32, graine: u32, haut: [f32; 2]) -> (f32, f32, u32) {
    let n = (u / largeur).floor();
    let numero = n as u32;
    let taille = haut[0] + (haut[1] - haut[0]) * hasard(numero, graine).powf(1.6);
    (taille, u / largeur - n, numero)
}

pub fn couleur(decor: Decor, u: f32, v: f32) -> Rvb {
    match decor {
        Decor::Neons => neons(u, v),
        Decor::Plage => plage(u, v),
        _ => couchant(u, v),
    }
}

fn ciel_couchant(u: f32, v: f32) -> Rvb {
    let mut ciel = etages(
        v,
        &[
            (0.0, [46.0, 24.0, 104.0]),
            (0.28, [142.0, 42.0, 146.0]),
            (0.50, [246.0, 82.0, 134.0]),
            (0.64, [255.0, 146.0, 92.0]),
            (0.72, [255.0, 212.0, 134.0]),
        ],
    );
    let nuages = doux(0.48, 0.74, nuage(u * 1.6 + 5.0, v * 9.0));
    let teinte = etages(
        v,
        &[
            (0.0, [96.0, 40.0, 140.0]),
            (0.4, [255.0, 112.0, 150.0]),
            (0.7, [255.0, 196.0, 140.0]),
        ],
    );
    ciel = melange(ciel, teinte, nuages * 0.75);
    let r = (u - 0.8).hypot(v - 0.55);
    ciel = melange(ciel, [255.0, 190.0, 120.0], (-r * 5.0).exp() * 0.65);
    let soleil = melange(
        [255.0, 246.0, 178.0],
        [255.0, 108.0, 120.0],
        (v - 0.42) / 0.28,
    );
    melange(ciel, soleil, net(r - 0.135))
}

fn couchant(u: f32, v: f32) -> Rvb {
    const HORIZON: f32 = 0.71;
    let mut c = if v < HORIZON {
        let ciel = ciel_couchant(u, v);
        let (haut, _, _) = immeuble(u, 0.033, 4, [0.012, 0.13]);
        // La ville laisse la place au soleil.
        let haut = haut * doux(0.14, 0.42, (u - 0.8).abs()) + 0.006;
        melange(ciel, [118.0, 34.0, 104.0], net(HORIZON - haut - v) * 0.85)
    } else {
        let fond = v - HORIZON;
        // Les vagues déplacent le reflet, de plus en plus en s'approchant.
        let vague = (bruit(u * 9.0, fond * 190.0 / (1.0 + fond * 5.0)) - 0.5) * (0.05 + fond);
        let reflet = ciel_couchant(u + vague * 0.6, HORIZON - fond * 1.15 - vague.abs() * 0.2);
        let mer = melange(reflet, [74.0, 22.0, 96.0], 0.34 + fond * 0.9);
        let large = 0.09 + fond * 0.35;
        let trainee = (1.0 - ((u - 0.8 + vague).abs() / large)).max(0.0);
        melange(mer, [255.0, 204.0, 140.0], trainee * 0.6)
    };
    c = palmiers(
        c,
        u,
        v,
        [34.0, 10.0, 48.0],
        &[
            Palmier {
                x: 0.06,
                haut: 0.70,
                penche: 0.09,
                palmes: 0.21,
            },
            Palmier {
                x: 0.27,
                haut: 0.47,
                penche: -0.04,
                palmes: 0.15,
            },
            Palmier {
                x: 1.53,
                haut: 0.76,
                penche: -0.11,
                palmes: 0.22,
            },
            Palmier {
                x: 1.29,
                haut: 0.50,
                penche: 0.05,
                palmes: 0.15,
            },
        ],
    );
    let rive = 0.965 - 0.02 * (u * 5.0).sin();
    melange(c, [30.0, 8.0, 42.0], net(rive - v))
}

fn ville(u: f32, v: f32) -> Rvb {
    const SOL: f32 = 0.75;
    let mut c = etages(
        v,
        &[
            (0.0, [12.0, 8.0, 40.0]),
            (0.4, [48.0, 18.0, 92.0]),
            (0.75, [190.0, 44.0, 140.0]),
        ],
    );
    let (ex, ey) = ((u * 260.0).floor(), (v * 260.0).floor());
    if hasard(ex as u32, ey as u32 + 900) > 0.9965 {
        c = melange(c, [255.0; 3], 0.75 - v);
    }
    for (couche, largeur, haut, mur) in [
        (0_u32, 0.052, [0.10, 0.44], [58.0, 22.0, 98.0]),
        (1, 0.082, [0.05, 0.36], [28.0, 12.0, 58.0]),
    ] {
        let (taille, dedans, numero) = immeuble(u, largeur, 60 + couche, haut);
        let toit = SOL - taille;
        if v < toit || !(0.05..0.95).contains(&dedans) {
            continue;
        }
        c = melange(c, mur, 0.94);
        let (fx, fy) = (dedans * largeur * 150.0, (v - toit) * 105.0);
        let fenetre = (0.25..0.75).contains(&fx.fract()) && (0.3..0.75).contains(&fy.fract());
        let etage = fx.floor() as u32 + numero * 40;
        if fenetre && hasard(etage, fy.floor() as u32 + couche * 700) > 0.60 {
            let chaude = hasard(etage, fy.floor() as u32 + 77) > 0.3;
            let lampe = if chaude {
                [255.0, 204.0, 128.0]
            } else {
                [130.0, 226.0, 255.0]
            };
            c = melange(c, lampe, 0.72);
        }
        // Un néon en haut d'un immeuble sur deux.
        if hasard(numero, 80 + couche) > 0.45 && v - toit < 0.007 {
            c = if hasard(numero, 90 + couche) > 0.5 {
                [255.0, 70.0, 180.0]
            } else {
                [70.0, 234.0, 255.0]
            };
        }
    }
    c
}

fn neons(u: f32, v: f32) -> Rvb {
    let c = if v < 0.75 {
        ville(u, v)
    } else if v < 0.765 {
        [34.0, 20.0, 52.0]
    } else {
        let fond = v - 0.765;
        let vague = (bruit(u * 14.0, fond * 150.0) - 0.5) * (0.012 + fond * 0.12);
        let reflet = ville((u + vague).max(0.0), 0.745 - fond * 1.7);
        melange(reflet, [22.0, 10.0, 60.0], 0.42)
    };
    palmiers(
        c,
        u,
        v,
        [14.0, 5.0, 30.0],
        &[
            Palmier {
                x: 0.12,
                haut: 0.66,
                penche: -0.05,
                palmes: 0.19,
            },
            Palmier {
                x: 0.30,
                haut: 0.44,
                penche: 0.05,
                palmes: 0.14,
            },
            Palmier {
                x: 1.48,
                haut: 0.72,
                penche: 0.04,
                palmes: 0.20,
            },
        ],
    )
}

fn plage(u: f32, v: f32) -> Rvb {
    const HORIZON: f32 = 0.62;
    let sable = 0.80 + 0.018 * (u * 4.0).sin() + 0.006 * (u * 13.0).sin();
    let mut c = if v < HORIZON {
        let ciel = etages(
            v,
            &[
                (0.0, [72.0, 132.0, 222.0]),
                (0.26, [176.0, 156.0, 226.0]),
                (0.46, [255.0, 164.0, 186.0]),
                (0.62, [255.0, 218.0, 178.0]),
            ],
        );
        let nuages = doux(0.46, 0.72, nuage(u * 2.0 + 1.0, v * 7.0));
        melange(ciel, [255.0, 226.0, 230.0], nuages * 0.7)
    } else if v < sable {
        let part = (v - HORIZON) / (sable - HORIZON);
        let mer = melange([44.0, 150.0, 190.0], [122.0, 226.0, 214.0], part);
        let ecume = doux(0.62, 0.8, bruit(u * 12.0, v * 130.0)) * 0.4;
        let bord = doux(0.94, 0.98, part);
        melange(mer, [255.0, 246.0, 240.0], ecume.max(bord))
    } else {
        let fond = (v - sable) / 0.2;
        let grain = (bruit(u * 160.0, v * 160.0) - 0.5) * 16.0;
        melange([250.0, 212.0, 176.0], [232.0, 164.0, 142.0], fond).map(|c| c + grain)
    };
    // Le poste des sauveteurs, sur ses pieds.
    let (x, y) = (u - 1.12, v - 0.70);
    let forme = |c: Rvb, g: f32, d: f32, h: f32, b: f32, teinte: Rvb| {
        let dedans = net(g - x) * net(x - d) * net(h - y) * net(y - b);
        melange(c, teinte, dedans)
    };
    for pied in [-0.062, 0.0, 0.055] {
        c = forme(c, pied, pied + 0.007, 0.0, 0.155, [214.0, 236.0, 236.0]);
    }
    c = forme(c, -0.085, 0.085, 0.0, 0.012, [255.0, 246.0, 240.0]);
    c = forme(c, -0.060, 0.060, -0.10, 0.0, [255.0, 116.0, 162.0]);
    c = forme(c, -0.030, 0.030, -0.075, -0.030, [70.0, 40.0, 96.0]);
    let pente = -0.10 - (0.085 - x.abs()) * 0.45;
    c = melange(c, [60.0, 206.0, 200.0], net(pente - y) * net(y + 0.098));
    palmiers(
        c,
        u,
        v,
        [44.0, 60.0, 82.0],
        &[
            Palmier {
                x: 0.08,
                haut: 0.74,
                penche: 0.10,
                palmes: 0.22,
            },
            Palmier {
                x: 0.36,
                haut: 0.50,
                penche: -0.06,
                palmes: 0.16,
            },
            Palmier {
                x: 1.52,
                haut: 0.68,
                penche: -0.07,
                palmes: 0.20,
            },
        ],
    )
}
