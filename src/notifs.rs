//! Les notifications : de petites plaques de verre, en haut à droite, qui repartent toutes seules.

use std::sync::{Mutex, OnceLock};

use super::*;

const LARGEUR: f32 = 340.0;
const HAUTEUR: f32 = 60.0;
const ECART: f32 = 10.0;
/// Temps d'affichage, et temps du glissement, en secondes.
const DUREE: f32 = 5.0;
const GLISSE: f32 = 0.28;
/// Au-delà, les plus anciennes laissent la place.
const MAXIMUM: usize = 4;

struct Notif {
    icone: Icone,
    haut: String,
    bas: String,
    debut: Instant,
}

static LISTE: Mutex<Vec<Notif>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// À appeler une fois : une notification peut venir d'un autre fil, il faut réveiller la fenêtre.
pub fn preparer(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}

/// Montre une notification. La même, déjà affichée, est remplacée.
pub fn dire(icone: Icone, haut: impl Into<String>, bas: impl Into<String>) {
    let (haut, bas) = (haut.into(), bas.into());
    let mut liste = LISTE.lock().unwrap();
    liste.retain(|n| n.haut != haut || n.bas != bas);
    liste.push(Notif {
        icone,
        haut,
        bas,
        debut: Instant::now(),
    });
    let trop = liste.len().saturating_sub(MAXIMUM);
    liste.drain(..trop);
    drop(liste);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// Part visible d'une notification de cet âge : elle entre et sort en glissant.
fn part(age: f32) -> f32 {
    let entree = (age / GLISSE).clamp(0.0, 1.0);
    let sortie = ((DUREE - age) / GLISSE).clamp(0.0, 1.0);
    let t = entree.min(sortie);
    1.0 - (1.0 - t).powi(3)
}

/// Dessine les notifications, la mise à jour en premier.
pub fn dessiner(ctx: &egui::Context, maj_plus_tard: &mut bool, actions: &mut Actions) {
    let ecran = ctx.content_rect();
    let largeur = LARGEUR.min(ecran.width() - 32.0);
    let mut place = Rect::from_min_size(
        pos2(ecran.right() - largeur - 16.0, 72.0),
        vec2(largeur, HAUTEUR),
    );
    if !*maj_plus_tard && mise_a_jour(ctx, place, maj_plus_tard, actions) {
        place = place.translate(vec2(0.0, HAUTEUR + ECART));
    }
    let r = reglages::actuels();
    let anime = r.animations && !r.leger;
    let mut liste = LISTE.lock().unwrap();
    liste.retain(|n| n.debut.elapsed().as_secs_f32() < DUREE);
    let mut fermee = None;
    for (i, notif) in liste.iter().enumerate() {
        let age = notif.debut.elapsed().as_secs_f32();
        let visible = if anime { part(age) } else { 1.0 };
        let zone = place.translate(vec2((1.0 - visible) * (LARGEUR + 40.0), 0.0));
        // La suivante prend sa place en douceur quand elle s'en va.
        let reste = if age > GLISSE { visible } else { 1.0 };
        place = place.translate(vec2(0.0, (HAUTEUR + ECART) * reste));
        plaque(ctx, ("notif", i), zone, |ui| {
            dessiner_icone(ui, notif.icone, rond(zone), 7.5, accent());
            let mut croix = a_droite(ui, zone);
            if bouton(
                &mut croix,
                Icone::Fermer,
                26.0,
                None,
                theme::discret(),
                "Fermer",
            ) {
                fermee = Some(i);
            }
            textes(ui, zone, croix.min_rect().left(), &notif.haut, &notif.bas);
        });
        let attente = if anime && visible < 1.0 {
            IMAGE
        } else {
            Duration::from_secs_f32((DUREE - GLISSE - age).max(0.016))
        };
        ctx.request_repaint_after(attente);
    }
    if let Some(i) = fermee {
        liste.remove(i);
        ctx.request_repaint();
    }
}

/// La nouvelle version : elle arrive, puis elle attend qu'on relance.
fn mise_a_jour(
    ctx: &egui::Context,
    zone: Rect,
    plus_tard: &mut bool,
    actions: &mut Actions,
) -> bool {
    let (haut, bas, prete) = match maj::etat() {
        maj::Etat::Telechargement(version, part) => (
            format!("Ondine {version} est disponible"),
            format!("Téléchargement : {:.0} %", part * 100.0),
            false,
        ),
        maj::Etat::Prete(version) => (
            format!("Ondine {version} est prête"),
            "La musique s'arrêtera un instant.".into(),
            true,
        ),
        _ => return false,
    };
    // Avec ses boutons, elle a besoin de plus de place.
    let place = ctx.content_rect().width() - 32.0;
    let zone = zone.with_min_x(zone.right() - if prete { 460.0 } else { LARGEUR }.min(place));
    plaque(ctx, ("notif", usize::MAX), zone, |ui| {
        dessiner_icone(ui, Icone::Bas, rond(zone), 7.0, accent());
        let mut boutons = a_droite(ui, zone);
        boutons.spacing_mut().item_spacing.x = 8.0;
        if prete {
            if pages::bouton_texte(&mut boutons, "Relancer", true) {
                actions.push(Action::Relancer);
            }
            // Dans une petite fenêtre, une croix suffit : le texte garde sa place.
            let ferme = if place < 460.0 {
                let couleur = theme::discret();
                bouton(
                    &mut boutons,
                    Icone::Fermer,
                    26.0,
                    None,
                    couleur,
                    "Plus tard",
                )
            } else {
                pages::bouton_texte(&mut boutons, "Plus tard", false)
            };
            if ferme {
                *plus_tard = true;
            }
        }
        textes(ui, zone, boutons.min_rect().left(), &haut, &bas);
    });
    true
}

fn rond(zone: Rect) -> Pos2 {
    pos2(zone.left() + 28.0, zone.center().y)
}

fn a_droite(ui: &mut egui::Ui, zone: Rect) -> egui::Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(zone.shrink2(vec2(13.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    )
}

fn textes(ui: &mut egui::Ui, zone: Rect, fin: f32, haut: &str, bas: &str) {
    let place = Rect::from_min_max(
        pos2(zone.left() + 52.0, zone.top()),
        pos2(fin.min(zone.right() - 13.0) - 8.0, zone.bottom()),
    );
    if bas.is_empty() {
        // Une seule ligne : au milieu.
        deux_lignes(
            ui,
            place.translate(vec2(0.0, 9.0)),
            haut,
            "",
            theme::texte(),
        );
    } else {
        deux_lignes(ui, place, haut, bas, theme::texte());
    }
}

fn plaque(
    ctx: &egui::Context,
    cle: (&str, usize),
    zone: Rect,
    contenu: impl FnOnce(&mut egui::Ui),
) {
    egui::Area::new(egui::Id::unique(cle))
        .order(egui::Order::Foreground)
        .fixed_pos(zone.min)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            // L'ombre dépasse de la zone.
            ui.set_clip_rect(ctx.content_rect());
            ui.allocate_rect(zone, Sense::click());
            let verre = flou::Verre {
                rayon: 20.0,
                ..flou::Verre::menu()
            };
            flou::poser(ui.painter(), zone, verre);
            contenu(ui);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entre_reste_et_sort() {
        assert_eq!(part(0.0), 0.0);
        assert_eq!(part(DUREE / 2.0), 1.0);
        assert_eq!(part(DUREE), 0.0);
        assert!(part(GLISSE / 2.0) > 0.5);
    }

    #[test]
    fn pas_plus_de_quatre() {
        for i in 0..7 {
            dire(Icone::Plus, format!("essai {i}"), "");
        }
        dire(Icone::Plus, "essai 6", "");
        let liste = LISTE.lock().unwrap();
        assert_eq!(liste.len(), MAXIMUM);
        assert_eq!(liste.last().unwrap().haut, "essai 6");
        assert_eq!(liste[0].haut, "essai 3");
    }
}
