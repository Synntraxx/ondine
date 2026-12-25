//! Pochettes : téléchargées, réduites à la taille affichée, puis libérées quand on ne les voit plus.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::ecolor::Hsva;
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};

/// Nombre d'images gardées ; au-delà, les moins récemment vues sont libérées.
const MAXIMUM: usize = 90;
/// Tailles possibles, en pixels : une même pochette sert ainsi à plusieurs endroits.
const TAILLES: [u32; 4] = [64, 128, 288, 640];

/// Taille spéciale : version très floue, pour le fond de la fenêtre.
const FLOUE: u32 = 0;

type Cle = (String, u32);

enum Entree {
    Attente,
    Prete {
        texture: TextureHandle,
        vue: Instant,
        /// Couleur dominante, calculée seulement pour la version floue.
        couleur: Color32,
    },
    Erreur(Instant),
}

pub enum Etat {
    Attente,
    Prete(TextureId),
    Floue(TextureId, Color32),
    Erreur,
}

struct Images {
    entrees: Mutex<HashMap<Cle, Entree>>,
    demandes: Mutex<Sender<(Cle, Context)>>,
}

fn images() -> &'static Images {
    static IMAGES: OnceLock<Images> = OnceLock::new();
    IMAGES.get_or_init(|| {
        let (envoi, reception) = mpsc::channel();
        let reception = Arc::new(Mutex::new(reception));
        for _ in 0..3 {
            let reception = reception.clone();
            thread::spawn(move || telecharger_en_boucle(&reception));
        }
        Images {
            entrees: Mutex::default(),
            demandes: Mutex::new(envoi),
        }
    })
}

/// L'image prête à dessiner, ou son état. `cote` est la taille affichée, en points.
///
/// En mode ultra léger, aucune image n'est chargée : chacun dessine sans.
pub fn obtenir(ctx: &Context, url: &str, cote: f32) -> Etat {
    if crate::reglages::leger() {
        return Etat::Erreur;
    }
    let pixels = (cote * ctx.pixels_per_point()) as u32;
    let taille = TAILLES.into_iter().find(|t| *t >= pixels).unwrap_or(640);
    chercher(ctx, (url.to_string(), taille))
}

/// Version floue d'une pochette et sa couleur dominante, si elle est prête.
pub fn obtenir_floue(ctx: &Context, url: &str) -> Option<(TextureId, Color32)> {
    if crate::reglages::leger() {
        return None;
    }
    match chercher(ctx, (url.to_string(), FLOUE)) {
        Etat::Floue(texture, couleur) => Some((texture, couleur)),
        _ => None,
    }
}

/// Libère toutes les images, en passant au mode ultra léger.
pub fn vider() {
    images().entrees.lock().unwrap().clear();
}

fn chercher(ctx: &Context, cle: Cle) -> Etat {
    let mut entrees = images().entrees.lock().unwrap();
    match entrees.get_mut(&cle) {
        Some(Entree::Prete {
            texture,
            vue,
            couleur,
        }) => {
            *vue = Instant::now();
            return if cle.1 == FLOUE {
                Etat::Floue(texture.id(), *couleur)
            } else {
                Etat::Prete(texture.id())
            };
        }
        Some(Entree::Attente) => return Etat::Attente,
        // Peut-être une simple coupure réseau : on réessaie de temps en temps.
        Some(Entree::Erreur(quand)) if quand.elapsed() < Duration::from_secs(30) => {
            return Etat::Erreur;
        }
        _ => {}
    }
    entrees.insert(cle.clone(), Entree::Attente);
    drop(entrees);
    let _ = images().demandes.lock().unwrap().send((cle, ctx.clone()));
    Etat::Attente
}

fn telecharger_en_boucle(reception: &Mutex<Receiver<(Cle, Context)>>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    loop {
        let Ok((cle, ctx)) = reception.lock().unwrap().recv() else {
            return;
        };
        if crate::reglages::leger() {
            // Demandée juste avant de passer au mode ultra léger.
            images().entrees.lock().unwrap().remove(&cle);
            continue;
        }
        let entree = match charger(&agent, &cle) {
            Ok((image, couleur)) => Entree::Prete {
                couleur,
                texture: ctx.load_texture(&cle.0, image, TextureOptions::LINEAR),
                vue: Instant::now(),
            },
            Err(erreur) => {
                eprintln!("Image illisible : {} ({erreur})", cle.0);
                Entree::Erreur(Instant::now())
            }
        };
        let mut entrees = images().entrees.lock().unwrap();
        entrees.insert(cle, entree);
        liberer(&mut entrees);
        drop(entrees);
        ctx.request_repaint();
    }
}

fn charger(
    agent: &ureq::Agent,
    (url, taille): &Cle,
) -> Result<(ColorImage, Color32), Box<dyn std::error::Error>> {
    let octets = agent.get(url).call()?.body_mut().read_to_vec()?;
    let image = image::load_from_memory(&octets)?;
    if *taille == FLOUE {
        // Minuscule : une fois étirée, elle n'en est que plus douce, et ne pèse rien.
        let image = image.resize_to_fill(96, 96, image::imageops::FilterType::Triangle);
        let couleur = dominante(&image.to_rgb8());
        let image = image.blur(9.0).to_rgba8();
        // Assombrie, pour que le texte clair reste lisible par-dessus.
        let sombre: Vec<u8> = image
            .as_raw()
            .iter()
            .enumerate()
            .map(|(i, v)| {
                if i % 4 == 3 {
                    *v
                } else {
                    (f32::from(*v) * 0.6) as u8
                }
            })
            .collect();
        let image = ColorImage::from_rgba_unmultiplied([96, 96], &sombre);
        return Ok((image, couleur));
    }
    // On ne grossit jamais une petite image : la carte graphique s'en charge.
    let cote = (*taille).min(image.width().min(image.height())).max(1);
    let image = image
        .resize_to_fill(cote, cote, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let taille = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(taille, image.as_raw());
    Ok((image, Color32::WHITE))
}

/// Teinte la plus présente parmi les couleurs vives, éclaircie pour rester visible sur le fond.
fn dominante(image: &image::RgbImage) -> Color32 {
    const TEINTES: usize = 12;
    // Pour chaque famille de teintes : poids total, puis somme des couleurs.
    let mut familles = [[0.0_f32; 4]; TEINTES];
    for pixel in image.pixels() {
        let [r, v, b] = pixel.0.map(f32::from);
        let (haut, bas) = (r.max(v).max(b), r.min(v).min(b));
        if haut == 0.0 {
            continue;
        }
        let poids = (haut - bas) / haut * (haut / 255.0);
        let teinte = Hsva::from_srgb(pixel.0).h;
        let famille = &mut familles[(teinte * TEINTES as f32) as usize % TEINTES];
        for (somme, valeur) in famille.iter_mut().zip([1.0, r, v, b]) {
            *somme += valeur * poids;
        }
    }
    let [poids, r, v, b] = familles
        .into_iter()
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .unwrap_or_default();
    // Pochette presque grise : une barre claire, sans couleur inventée.
    if poids < 0.02 * (image.width() * image.height()) as f32 {
        return Color32::from_rgb(222, 218, 216);
    }
    let [r, v, b] = [r, v, b].map(|somme| somme / poids);
    let haut = r.max(v).max(b);
    // Au plus lumineux, puis un peu de blanc : un bleu nuit devient un bleu clair.
    let [r, v, b] = [r, v, b].map(|c| (c / haut * 235.0 * 0.78 + 255.0 * 0.22) as u8);
    Color32::from_rgb(r, v, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn couleur_dominante() {
        // Un peu de rouge vif sur beaucoup de noir : c'est le rouge qui compte.
        let rouge = image::RgbImage::from_fn(10, 10, |x, _| {
            image::Rgb(if x < 3 { [150, 10, 10] } else { [5, 5, 5] })
        });
        let c = dominante(&rouge);
        assert!(c.r() > 200 && c.g() < 100 && c.b() < 100, "{c:?}");
        // Une pochette grise donne une barre claire et neutre.
        let gris = image::RgbImage::from_pixel(10, 10, image::Rgb([40, 40, 40]));
        assert_eq!(dominante(&gris), Color32::from_rgb(222, 218, 216));
    }
}

fn liberer(entrees: &mut HashMap<Cle, Entree>) {
    let mut vues: Vec<(Instant, Cle)> = entrees
        .iter()
        .filter_map(|(cle, entree)| match entree {
            Entree::Prete { vue, .. } => Some((*vue, cle.clone())),
            _ => None,
        })
        .collect();
    vues.sort();
    let trop = vues.len().saturating_sub(MAXIMUM);
    for (vue, cle) in vues.into_iter().take(trop) {
        // Jamais une image encore à l'écran, même si la limite est dépassée.
        if vue.elapsed() > Duration::from_secs(3) {
            entrees.remove(&cle);
        }
    }
}
