//! La fenêtre elle-même : barre du haut maison, redimensionnement et squelettes.

use eframe::egui::{CursorIcon, Id, ResizeDirection, ViewportCommand};

use super::*;

/// Épaisseur des bords qui changent la taille de la fenêtre.
pub const BORD: f32 = 5.0;

/// De quel bord de la fenêtre s'agit-il ? None au milieu.
fn cote(souris: Pos2, zone: Rect, bord: f32) -> Option<ResizeDirection> {
    if zone.shrink(bord).contains(souris) {
        return None;
    }
    // Les coins débordent sur les côtés : ils sont plus faciles à attraper.
    let coin = bord * 2.5;
    let pres = |marge: f32| {
        (
            souris.x < zone.left() + marge,
            souris.x > zone.right() - marge,
            souris.y < zone.top() + marge,
            souris.y > zone.bottom() - marge,
        )
    };
    Some(match pres(coin) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        _ => match pres(bord) {
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            _ => ResizeDirection::South,
        },
    })
}

/// Zone qui sert à déplacer la fenêtre. À poser avant les boutons : ils passent devant.
/// `bord` : l'épaisseur laissée à `redimensionner`, 0 si la taille ne change pas.
pub fn poignee(ui: &egui::Ui, zone: Rect, nom: &str, bord: f32) {
    let ctx = ui.ctx();
    let poignee = ui.interact(zone, Id::unique(nom), Sense::click_and_drag());
    let agrandie = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    // Un geste parti du bord change la taille : il ne doit pas aussi déplacer la fenêtre.
    let au_bord = !agrandie
        && ctx
            .input(|i| Some((i.pointer.press_origin()?, i.content_rect())))
            .is_some_and(|(souris, fenetre)| cote(souris, fenetre, bord).is_some());
    if poignee.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!agrandie));
    } else if poignee.drag_started() && !au_bord {
        verre::debloquer_deplacement();
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Barre du haut : retour et fil d'Ariane à gauche, compte et fenêtre à droite.
pub fn barre_titre(
    ui: &mut egui::Ui,
    page: &Page,
    [retour_possible, suite_possible]: [bool; 2],
    donnees: &Donnees,
    memoire: u64,
    images: Option<f32>,
    actions: &mut Actions,
) {
    let zone = ui.max_rect();
    let ctx = ui.ctx().clone();
    let agrandie = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    poignee(ui, zone, "barre du haut", BORD);

    let chemin = zone.with_max_x(zone.right() - 520.0);
    let mut gauche = ui.new_child(
        UiBuilder::new()
            .max_rect(chemin)
            .layout(Layout::left_to_right(Align::Center)),
    );
    gauche.spacing_mut().item_spacing.x = 10.0;
    gauche.add_enabled_ui(retour_possible, |ui| {
        if bouton(
            ui,
            Icone::Gauche,
            30.0,
            Some(theme::survol()),
            theme::texte(),
            "Retour",
        ) {
            actions.push(Action::Retour);
        }
    });
    gauche.add_enabled_ui(suite_possible, |ui| {
        if bouton(
            ui,
            Icone::Droite,
            30.0,
            Some(theme::survol()),
            theme::texte(),
            "Page suivante",
        ) {
            actions.push(Action::Avancer);
        }
    });
    gauche.add_space(6.0);
    if *page != Page::Accueil {
        let accueil = Label::new(RichText::new("Accueil").font(titre(13.5)));
        let accueil = gauche.add(accueil.sense(Sense::click()));
        if accueil.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            actions.push(Action::Ouvrir(Page::Accueil));
        }
        let (fleche, _) = gauche.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
        dessiner_icone(&gauche, Icone::Droite, fleche.center(), 5.0, theme::texte());
    }
    gauche.add(Label::new(RichText::new(page.nom()).font(titre(13.5))).truncate());
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(zone)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if bouton(ui, Icone::Fermer, 30.0, None, theme::texte(), "Fermer") {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            let aide = if agrandie { "Restaurer" } else { "Agrandir" };
            if bouton(ui, Icone::Agrandir, 30.0, None, theme::texte(), aide) {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!agrandie));
            }
            if bouton(ui, Icone::Reduire, 30.0, None, theme::texte(), "Réduire") {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            ui.add_space(10.0);
            if let Some(profil) = &donnees.profil {
                // Seulement la photo : le nom reste sur la page du compte.
                let (photo, reponse) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                let aide = "Mon compte";
                reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, aide));
                avatar(ui, profil.image.as_deref(), photo);
                let reponse = reponse.on_hover_cursor(CursorIcon::PointingHand);
                if flou::bulle(reponse, aide).clicked() {
                    actions.push(Action::Ouvrir(Page::Compte));
                }
                ui.add_space(10.0);
            }

            minuteur::bouton(ui);
            ui.add_space(8.0);
            if memoire > 0 {
                let texte = format!("RAM {} Mo", memoire / 1_048_576);
                let reponse = ui.label(RichText::new(texte).size(12.0).color(theme::discret()));
                flou::bulle(reponse, "Mémoire utilisée par Ondine et Soloist");
                let (logo, _) = ui.allocate_exact_size(vec2(18.0, 16.0), Sense::hover());
                dessiner_icone(ui, Icone::Memoire, logo.center(), 7.5, theme::discret());
            }
            if let Some(images) = images {
                ui.add_space(10.0);
                let texte = format!("{images:.0} images/s");
                ui.label(RichText::new(texte).size(12.0).color(theme::discret()));
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_bords_s_attrapent() {
        let zone = Rect::from_min_size(Pos2::ZERO, vec2(320.0, 430.0));
        let vu = |x, y| cote(pos2(x, y), zone, 9.0);
        assert_eq!(vu(160.0, 200.0), None);
        assert_eq!(vu(8.0, 200.0), Some(ResizeDirection::West));
        assert_eq!(vu(312.0, 200.0), Some(ResizeDirection::East));
        assert_eq!(vu(160.0, 1.0), Some(ResizeDirection::North));
        assert_eq!(vu(160.0, 429.0), Some(ResizeDirection::South));
        // Un coin s'attrape aussi un peu plus loin, le long du bord.
        assert_eq!(vu(300.0, 428.0), Some(ResizeDirection::SouthEast));
        assert_eq!(vu(2.0, 20.0), Some(ResizeDirection::NorthWest));
        // Sans bord, rien ne change la taille.
        assert_eq!(cote(pos2(1.0, 200.0), zone, 0.0), None);
    }

    /// Rejoue un geste, une liste d'endroits par image, et rend ce que la fenêtre a reçu.
    fn geste(images: &[&[(f32, bool)]]) -> Vec<ViewportCommand> {
        let ctx = egui::Context::default();
        let zone = Rect::from_min_size(Pos2::ZERO, vec2(420.0, 560.0));
        let mut recues = Vec::new();
        let mut enfonce = false;
        for (i, endroits) in images.iter().enumerate() {
            let mut entree = egui::RawInput {
                screen_rect: Some(zone),
                time: Some(i as f64 * 0.5),
                ..Default::default()
            };
            for (x, appui) in *endroits {
                let pos = pos2(*x, 300.0);
                entree.events.push(egui::Event::PointerMoved(pos));
                if *appui != enfonce {
                    enfonce = *appui;
                    entree.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: enfonce,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let mut sortie = ctx.run_ui(entree, |ui| {
                poignee(ui, zone, "essai", 9.0);
                redimensionner(ui.ctx(), 9.0);
            });
            sortie.textures_delta.clear();
            for vue in std::mem::take(&mut sortie.viewport_output).into_values() {
                let gestes = |c: &ViewportCommand| !matches!(c, ViewportCommand::SetTheme(_));
                recues.extend(vue.commands.into_iter().filter(gestes));
            }
        }
        recues
    }

    #[test]
    fn changer_la_taille_ne_deplace_pas() {
        let taille = [ViewportCommand::BeginResize(ResizeDirection::East)];
        // Un geste vif : l'appui et le mouvement arrivent dans la même image.
        let vif = geste(&[&[], &[(415.0, false)], &[(415.0, true), (380.0, true)], &[]]);
        assert_eq!(vif, taille);
        // Un appui long, sans bouger, puis un mouvement.
        let long = geste(&[
            &[],
            &[(413.0, false)],
            &[(413.0, true)],
            &[],
            &[],
            &[],
            &[(350.0, true)],
        ]);
        assert_eq!(long, taille);
        // Au milieu, on déplace.
        let milieu = geste(&[&[], &[(200.0, false)], &[(200.0, true)], &[(240.0, true)]]);
        assert_eq!(milieu, [ViewportCommand::StartDrag]);
    }
}

/// Photo de profil ronde, ou silhouette s'il n'y en a pas.
pub fn avatar(ui: &egui::Ui, url: Option<&str>, zone: Rect) {
    ui.painter()
        .circle_filled(zone.center(), zone.width() / 2.0, theme::survol());
    dessiner_icone(
        ui,
        Icone::Compte,
        zone.center(),
        zone.width() * 0.25,
        theme::discret(),
    );
    if let Some(url) = url
        && let images::Etat::Prete(texture) = images::obtenir(ui.ctx(), url, zone.width())
    {
        Image::from_texture((texture, zone.size()))
            .corner_radius(CornerRadius::same((zone.width() / 2.0) as u8))
            .paint_at(ui, zone);
    }
}
/// Sans la bande de Windows, c'est à nous de gérer les bords de la fenêtre.
pub fn redimensionner(ctx: &egui::Context, bord: f32) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let (souris, zone, clic) = ctx.input(|i| {
        let clic = i.pointer.primary_pressed();
        // L'endroit du clic, et pas celui de la souris : un geste vif a déjà quitté le bord.
        let depart = i.pointer.press_origin().filter(|_| clic);
        (
            depart.or(i.pointer.hover_pos()),
            i.content_rect(),
            depart.is_some(),
        )
    });
    let Some(sens) = souris.and_then(|souris| cote(souris, zone, bord)) else {
        return;
    };
    ctx.set_cursor_icon(match sens {
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::West | ResizeDirection::East => CursorIcon::ResizeHorizontal,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
    });
    if clic {
        verre::debloquer_deplacement();
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(sens));
    }
}

// --- Squelettes de chargement ---

/// Rectangle gris traversé par un reflet, affiché en attendant le vrai contenu.
pub fn squelette(ui: &egui::Ui, zone: Rect, arrondi: u8) {
    let temps = ui.input(|i| i.time) as f32;
    let vague = ((temps * 3.5 - zone.left() * 0.006 - zone.top() * 0.003).sin() + 1.0) / 2.0;
    let force = 14.0 + 24.0 * vague;
    let couleur = if theme::aero() {
        Color32::from_rgba_unmultiplied(40, 130, 190, (force * 1.8) as u8)
    } else {
        Color32::from_white_alpha(force as u8)
    };
    ui.painter()
        .rect_filled(zone, CornerRadius::same(theme::coin(arrondi)), couleur);
    ui.ctx().request_repaint_after(IMAGE);
}

pub fn lignes_squelettes(ui: &mut egui::Ui, nombre: usize) {
    for i in 0..nombre {
        let (zone, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let coin = zone.min + vec2(0.0, 6.0);
        squelette(ui, Rect::from_min_size(coin, Vec2::splat(40.0)), 6);
        // Des longueurs variées, comme de vrais titres.
        let largeur = (zone.width() - 70.0).min(300.0) * [0.85, 0.6, 0.75, 0.5][i % 4];
        let texte = coin + vec2(50.0, 5.0);
        squelette(ui, Rect::from_min_size(texte, vec2(largeur, 11.0)), 5);
        let sous_texte = Rect::from_min_size(texte + vec2(0.0, 20.0), vec2(largeur * 0.6, 9.0));
        squelette(ui, sous_texte, 4);
    }
}

pub fn carte_squelette(ui: &mut egui::Ui, cote: f32) {
    let (zone, _) = ui.allocate_exact_size(vec2(cote, cote + 64.0), Sense::hover());
    let coin = zone.min + vec2(0.0, 8.0);
    squelette(ui, Rect::from_min_size(coin, Vec2::splat(cote)), 10);
    let texte = coin + vec2(0.0, cote + 12.0);
    squelette(ui, Rect::from_min_size(texte, vec2(110.0, 11.0)), 5);
    let sous_texte = Rect::from_min_size(texte + vec2(0.0, 19.0), vec2(70.0, 9.0));
    squelette(ui, sous_texte, 4);
}
