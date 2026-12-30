//! « Écouter sur » : les appareils du compte Spotify, et le passage de l'un à l'autre.

use super::*;
use crate::compte::Appareil;

/// La fenêtre du bouton « Appareils », ouverte aussi depuis « Lecture sur … ».
pub fn id_fenetre() -> egui::Id {
    egui::Id::unique("appareils et sorties")
}

/// La liste, ce PC en premier. `nous` : le nom d'Ondine dans Spotify.
pub fn panneau(ui: &mut egui::Ui, donnees: &Donnees, nous: &str, actions: &mut Actions) {
    if donnees.connexion != Connexion::Connecte {
        return;
    }
    let appareils = &donnees.appareils;
    entete(ui, appareils.chargement, actions);
    let mut liste: Vec<&Appareil> = appareils.liste.iter().collect();
    liste.sort_by_key(|a| a.nom != nous);
    for appareil in &liste {
        let ici = appareil.nom == nous;
        let en_route = appareils.vers.as_ref() == Some(&appareil.id);
        if ligne(ui, appareil, ici, en_route) && appareils.vers.is_none() {
            actions.push(Action::ChangerAppareil((*appareil).clone()));
        }
    }
    if let Some(erreur) = &appareils.erreur {
        ui.label(RichText::new(erreur).size(12.5).color(accent()));
    } else if liste.iter().any(|a| a.actif && a.nom != nous) {
        note(
            ui,
            "Le spectre, l'égaliseur et la multi-sortie ne marchent que quand la musique sort de ce PC.",
        );
    } else if !appareils.chargement && liste.iter().all(|a| a.nom == nous) {
        note(
            ui,
            "Aucun autre appareil. Ouvre Spotify sur ton téléphone, ta télé ou ton enceinte, puis actualise.",
        );
    }
    ui.add_space(8.0);
}

fn note(ui: &mut egui::Ui, texte: &str) {
    ui.label(RichText::new(texte).size(12.0).color(theme::discret()));
}

fn entete(ui: &mut egui::Ui, chargement: bool, actions: &mut Actions) {
    let (zone, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt("outils des appareils")
            .max_rect(zone)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let angle = if chargement {
        ui.ctx().request_repaint_after(IMAGE);
        ui.input(|i| i.time * 6.0 % std::f64::consts::TAU) as f32
    } else {
        0.0
    };
    let icone = Icone::Actualiser(angle);
    let aide = "Actualiser les appareils";
    if bouton(&mut ui, icone, 30.0, None, theme::discret(), aide) {
        actions.push(Action::VoirAppareils);
    }
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.add(Label::new(RichText::new("Écouter sur").font(titre(16.0))).truncate());
    });
}

/// Un appareil. Renvoie vrai si on veut y envoyer la musique.
fn ligne(ui: &mut egui::Ui, appareil: &Appareil, ici: bool, en_route: bool) -> bool {
    let libre = !appareil.bloque && !appareil.actif;
    let sens = if libre {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (zone, reponse) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), sens);
    let nom = if ici { "Ce PC" } else { &appareil.nom };
    reponse
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, libre, appareil.actif, nom));
    if appareil.actif || (libre && (reponse.contains_pointer() || reponse.has_focus())) {
        ui.painter()
            .rect_filled(zone, theme::coin(ARRONDI_BOUTON), theme::survol());
    }
    let couleur = if appareil.actif {
        accent()
    } else if appareil.bloque {
        theme::discret()
    } else {
        theme::texte()
    };
    let milieu = pos2(zone.left() + 20.0, zone.center().y);
    let icone = if appareil.genre == "Enceinte" {
        Icone::Sorties
    } else {
        Icone::Appareil(appareil.mobile)
    };
    dessiner_icone(ui, icone, milieu, 8.5, couleur);
    let detail = if en_route {
        "La musique arrive…"
    } else if appareil.bloque {
        "Ne se laisse pas commander d'ici"
    } else if appareil.actif {
        "Appareil en cours"
    } else {
        appareil.genre
    };
    let texte = Rect::from_min_max(zone.min + vec2(42.0, 0.0), zone.max - vec2(10.0, 0.0));
    deux_lignes(ui, texte, nom, detail, couleur);
    if libre {
        return reponse
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
    }
    false
}
