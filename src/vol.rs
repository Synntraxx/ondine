//! La pochette d'un titre aimé ou ajouté s'envole vers les titres aimés ou la playlist.

use std::cell::RefCell;
use std::f32::consts::PI;

use super::*;

/// En secondes : le trajet, puis le rond qui s'ouvre à l'arrivée.
const TRAJET: f64 = 0.7;
const ARRIVEE: f64 = 0.35;
/// Taille de la pochette en arrivant.
const PETITE: f32 = 26.0;

/// Où se trouve chaque chose sur l'image en cours. Remis à zéro à chaque image.
#[derive(Default)]
struct Scene {
    pochettes: Vec<(egui::Id, Rect)>,
    cibles: Vec<(egui::Id, Rect)>,
    /// La colonne de gauche.
    colonne: Option<Rect>,
}

thread_local! {
    static SCENE: RefCell<Scene> = RefCell::default();
}

pub fn nouvelle_image() {
    SCENE.with_borrow_mut(|s| {
        s.pochettes.clear();
        s.cibles.clear();
        s.colonne = None;
    });
}

pub fn pochette(url: &str, zone: Rect) {
    SCENE.with_borrow_mut(|s| s.pochettes.push((egui::Id::unique(url), zone)));
}

/// Un endroit où une pochette peut se poser : « aimes », ou l'identifiant d'une playlist.
pub fn cible(nom: &str, zone: Rect) {
    SCENE.with_borrow_mut(|s| s.cibles.push((egui::Id::unique(nom), zone)));
}

pub fn colonne(zone: Rect) {
    SCENE.with_borrow_mut(|s| s.colonne = Some(zone));
}

pub struct Vol {
    url: Option<String>,
    depart: Rect,
    arrivee: Pos2,
    debut: f64,
}

/// Prépare le vol, depuis la pochette de ce titre la plus proche de la souris.
pub fn preparer(ctx: &egui::Context, morceau: &Morceau, vers: &str) -> Option<Vol> {
    let (souris, debut) = ctx.input(|i| (i.pointer.latest_pos(), i.time));
    let urls: Vec<&String> = [&morceau.vignette, &morceau.pochette]
        .into_iter()
        .flatten()
        .collect();
    let ids: Vec<egui::Id> = urls.iter().map(egui::Id::unique).collect();
    SCENE.with_borrow(|s| {
        // Sans colonne, en plein écran, il n'y a nulle part où aller.
        let colonne = s.colonne?;
        let distance = |zone: &Rect| souris.map_or(0.0, |p| zone.distance_to_pos(p));
        let trouvee = s
            .pochettes
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)));
        let depart = match (trouvee, souris) {
            (Some((_, zone)), _) => *zone,
            (None, Some(souris)) => Rect::from_center_size(souris, Vec2::splat(46.0)),
            (None, None) => return None,
        };
        let nom = egui::Id::unique(vers);
        let place = s.cibles.iter().find(|(id, _)| *id == nom);
        // Une playlist plus bas dans la liste : on s'arrête au bord de la colonne.
        let arrivee = place.map_or(colonne.center(), |(_, zone)| zone.center());
        Some(Vol {
            url: urls.first().map(|u| u.to_string()),
            depart,
            arrivee: colonne.shrink(20.0).clamp(arrivee),
            debut,
        })
    })
}

/// Dessine les pochettes en vol, devant tout le reste.
pub fn dessiner(ui: &mut egui::Ui, vols: &mut Vec<Vol>) {
    let temps = ui.input(|i| i.time);
    vols.retain(|v| temps - v.debut < TRAJET + ARRIVEE);
    if vols.is_empty() {
        return;
    }
    let calque = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("vols"));
    let mut ui = ui.new_child(UiBuilder::new().layer_id(calque));
    ui.set_clip_rect(ui.ctx().content_rect());
    for vol in &*vols {
        let part = ((temps - vol.debut) / TRAJET) as f32;
        if part < 1.0 {
            let zone = trajet(vol.depart, vol.arrivee, part);
            let ombre = zone.translate(vec2(0.0, 3.0)).expand(2.0);
            let arrondi = (zone.width() * 0.14).clamp(5.0, 14.0) as u8;
            ui.painter()
                .rect_filled(ombre, arrondi, Color32::from_black_alpha(90));
            dessiner_pochette(&ui, vol.url.as_deref(), zone, arrondi, vol.depart.width());
        } else {
            let part = ((temps - vol.debut - TRAJET) / ARRIVEE).clamp(0.0, 1.0) as f32;
            let couleur = accent().gamma_multiply(1.0 - part);
            ui.painter().circle_stroke(
                vol.arrivee,
                egui::lerp(8.0..=24.0, part),
                Stroke::new(2.5, couleur),
            );
        }
    }
    ui.ctx().request_repaint_after(IMAGE);
}

/// Place de la pochette pendant le vol : une courbe, douce au départ et à l'arrivée.
fn trajet(depart: Rect, arrivee: Pos2, part: f32) -> Rect {
    let doux = part * part * (3.0 - 2.0 * part);
    let hauteur = (depart.center().distance(arrivee) * 0.18).min(90.0);
    let mut centre = depart.center().lerp(arrivee, doux);
    centre.y -= (doux * PI).sin() * hauteur;
    let cote = egui::lerp(depart.width()..=PETITE, doux);
    Rect::from_center_size(centre, Vec2::splat(cote))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_pochette_part_et_arrive_au_bon_endroit() {
        let ctx = egui::Context::default();
        let ecran = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let morceau = Morceau {
            vignette: Some("a".into()),
            ..Morceau::default()
        };
        let loin = Rect::from_min_size(pos2(500.0, 100.0), Vec2::splat(40.0));
        let pres = Rect::from_min_size(pos2(500.0, 500.0), Vec2::splat(40.0));
        let entree = egui::RawInput {
            screen_rect: Some(ecran),
            events: vec![egui::Event::PointerMoved(pos2(900.0, 520.0))],
            ..egui::RawInput::default()
        };
        let mut sortie = ctx.run_ui(entree, |_| {
            nouvelle_image();
            pochette("a", loin);
            pochette("b", pres);
            pochette("a", pres);
            // Sans colonne, pas de vol.
            assert!(preparer(&ctx, &morceau, "aimes").is_none());
            colonne(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 600.0)));
            cible(
                "aimes",
                Rect::from_center_size(pos2(30.0, 200.0), Vec2::splat(16.0)),
            );
            cible(
                "basse",
                Rect::from_center_size(pos2(40.0, 3000.0), Vec2::splat(40.0)),
            );
            let vol = preparer(&ctx, &morceau, "aimes").unwrap();
            assert_eq!(vol.depart, pres);
            assert_eq!(vol.arrivee, pos2(30.0, 200.0));
            // Hors de l'écran : elle s'arrête en bas de la colonne.
            let vol = preparer(&ctx, &morceau, "basse").unwrap();
            assert_eq!(vol.arrivee, pos2(40.0, 580.0));
        });
        sortie.textures_delta.clear();
        assert_eq!(trajet(loin, pos2(30.0, 200.0), 0.0), loin);
        let fin = trajet(loin, pos2(30.0, 200.0), 1.0);
        assert!(fin.center().distance(pos2(30.0, 200.0)) < 0.1);
        assert!((fin.width() - PETITE).abs() < 0.1);
    }
}
