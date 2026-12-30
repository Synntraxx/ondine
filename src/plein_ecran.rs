//! Mode plein écran : la pochette en grand, le spectre et les commandes.

use eframe::egui::ViewportCommand;

use super::*;

/// Sans bouger la souris pendant ce temps (en secondes), les commandes s'effacent.
const REPOS: f32 = 3.0;

impl Ondine {
    pub fn basculer_plein_ecran(&mut self, ctx: &egui::Context) {
        self.plein_ecran = !self.plein_ecran;
        verre::arrondir(!self.plein_ecran);
        // Une fenêtre agrandie garderait la hauteur sans la barre des tâches : on la restaure
        // d'abord, et on l'agrandit de nouveau en sortant.
        if self.plein_ecran {
            self.agrandie_avant = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if self.agrandie_avant {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            }
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.plein_ecran));
        if !self.plein_ecran && self.agrandie_avant {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
    }

    pub fn vue_plein_ecran(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
    ) {
        let zone = ui.max_rect();
        let marge = (zone.width() * 0.05).max(40.0);
        if theme::decore() {
            aero::panneau(ui.painter(), zone.shrink(18.0));
        }
        let bas = Rect::from_min_max(
            pos2(zone.left() + marge, zone.bottom() - 118.0),
            pos2(zone.right() - marge, zone.bottom() - 24.0),
        );

        // Pochette à gauche, textes à droite, le tout centré au-dessus des commandes.
        let haut = zone.with_max_y(bas.top());
        let cote = (haut.height() * 0.68).min(zone.width() * 0.38);
        let ecart = (zone.width() * 0.04).max(32.0);
        let bloc = Rect::from_center_size(haut.center(), vec2(cote * 2.1 + ecart, cote));
        let pochette = Rect::from_min_size(bloc.min, Vec2::splat(cote));
        let textes = bloc.with_min_x(pochette.right() + ecart);

        if let Some(morceau) = &etat.morceau
            && self.paroles_plein
        {
            peindre_pochette(ui, morceau.pochette.as_deref(), pochette, 18);
            // Le titre passe sous la pochette, les paroles prennent toute la hauteur.
            let dessous =
                Rect::from_min_size(pochette.left_bottom() + vec2(0.0, 12.0), vec2(cote, 48.0));
            deux_lignes(
                ui,
                dessous,
                &morceau.titre,
                &morceau.artistes,
                theme::texte(),
            );
            let zone = Rect::from_x_y_ranges(
                textes.left()..=zone.right() - marge,
                haut.top() + 30.0..=haut.bottom() - 20.0,
            );
            let taille = (zone.width() * 0.055).clamp(24.0, 44.0);
            let position = self.position(etat);
            if let Some(ms) = paroles::dessiner(ui, zone, Some(morceau), position, taille) {
                self.client.aller_a(ms);
            }
        } else if let Some(morceau) = &etat.morceau {
            peindre_pochette(ui, morceau.pochette.as_deref(), pochette, 18);
            let mut droite = ui.new_child(UiBuilder::new().max_rect(textes));
            let entete = if etat.en_lecture {
                "En lecture"
            } else {
                "En pause"
            };
            droite.label(RichText::new(entete).size(15.0).color(theme::discret()));
            droite.add_space(4.0);
            let taille = (cote * 0.105).clamp(28.0, 60.0);
            // Deux lignes au plus : un titre très long finit par « … ».
            let mut mise_en_page = egui::text::LayoutJob::simple(
                morceau.titre.clone(),
                titre(taille),
                theme::texte(),
                textes.width(),
            );
            mise_en_page.wrap.max_rows = 2;
            droite.add(Label::new(mise_en_page));
            droite.add_space(2.0);
            artistes_cliquables(
                &mut droite,
                &morceau.liens_artistes,
                &morceau.artistes,
                2,
                actions,
            );
            if !etat.file.is_empty() {
                droite.add_space(cote * 0.06);
                droite.label(RichText::new("À suivre").font(titre(15.0)));
            }
            // Autant de titres que possible, en gardant la place du spectre.
            for prochain in etat.file.iter().take(4) {
                let bas_ligne = droite.min_rect().bottom() + 60.0;
                if bas_ligne > textes.bottom() - cote * 0.28 {
                    break;
                }
                if ligne_morceau(&mut droite, prochain, actions).clicked()
                    && !prochain.uri.is_empty()
                {
                    actions.push(Action::Jouer(prochain.uri.clone()));
                }
            }
            // Le spectre prend la place qui reste, posé sur le bas de la pochette.
            let place = textes.bottom() - droite.min_rect().bottom() - 16.0;
            let hauteur = place.min(cote * 0.28);
            let r = reglages::actuels();
            if let Some(forme) = r.forme_du_spectre(r.spectre_plein)
                && hauteur > 16.0
            {
                let spectre = textes.with_min_y(textes.bottom() - hauteur);
                self.dessiner_spectre(ui, spectre, forme, None);
            }
        } else {
            ui.painter().text(
                haut.center(),
                Align2::CENTER_CENTER,
                "Rien en lecture",
                titre(32.0),
                theme::texte(),
            );
        }

        let position = self.progression(ui, etat, bas.with_max_y(bas.top() + 14.0), 2);

        let repos = ui.input(|i| i.pointer.time_since_last_movement());
        let visible = repos < REPOS || !etat.en_lecture;
        let opacite = ui
            .ctx()
            .animate_bool(egui::Id::unique("commandes plein écran"), visible);
        if !visible {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        self.commandes_plein_ecran(ui, etat, donnees, actions, bas, position, opacite);
    }

    #[allow(clippy::too_many_arguments)]
    fn commandes_plein_ecran(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
        bas: Rect,
        position: u64,
        opacite: f32,
    ) {
        let rangee = bas.with_min_y(bas.top() + 26.0);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rangee));
        ui.set_opacity(opacite);

        let centre = Rect::from_center_size(rangee.center(), vec2(228.0, 48.0));
        ui.new_child(UiBuilder::new().max_rect(centre))
            .add_enabled_ui(etat.morceau.is_some(), |ui| self.boutons(ui, etat));

        let mut gauche = ui.new_child(
            UiBuilder::new()
                .max_rect(rangee.with_max_x(centre.left()))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let duree = etat.morceau.as_ref().map_or(0, |m| m.duree_ms);
        let temps = if etat.bloque(crate::maintenant_ms()) {
            "Titre bloqué".to_string()
        } else if etat.charge(crate::maintenant_ms()) {
            "Chargement…".to_string()
        } else {
            format!("{} / {}", minutes(position), minutes(duree))
        };
        gauche.label(RichText::new(temps).size(14.0).color(theme::discret()));
        if let Some(morceau) = &etat.morceau
            && donnees.connexion == Connexion::Connecte
        {
            gauche.add_space(8.0);
            let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
            if coeur(&mut gauche, aime) {
                actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
            }
        }

        let zone_volume = rangee.with_min_x(rangee.right() - 420.0);
        self.molette_volume(&ui, etat, zone_volume);
        let mut droite = ui.new_child(
            UiBuilder::new()
                .max_rect(zone_volume)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let aide = "Quitter le plein écran (Échap)";
        if bouton(
            &mut droite,
            Icone::QuitterEcran,
            34.0,
            None,
            theme::texte(),
            aide,
        ) {
            self.basculer_plein_ecran(droite.ctx());
        }
        droite.add_space(6.0);
        let couleur = if self.paroles_plein {
            accent()
        } else {
            theme::texte()
        };
        if bouton(&mut droite, Icone::Micro, 34.0, None, couleur, "Paroles") {
            self.paroles_plein = !self.paroles_plein;
        }
        bouton_sortie(&mut droite, f32::INFINITY, etat, donnees, actions);
        self.volume(&mut droite, etat, false);
    }
}
