//! La grande pochette : toute la fenêtre pour la musique, sans les colonnes. La fenêtre peut alors
//! devenir bien plus petite que d'habitude, pour rester à côté d'un jeu.

use eframe::egui::{ViewportCommand, epaint::Shadow};

use super::*;

pub const MINIMUM: Vec2 = vec2(320.0, 430.0);
const FICHIER: &str = "pochette";
/// Hauteur de la barre du haut, puis du titre, de la progression et des boutons.
const BARRE: f32 = 44.0;
const COMMANDES: f32 = 142.0;
/// Le volume, sous les boutons quand il ne tient pas à côté d'eux.
const VOLUME: f32 = 32.0;
/// Bords qui changent la taille : larges, rien d'autre ne s'y trouve.
pub const BORD: f32 = 9.0;

fn etroit(largeur: f32) -> bool {
    largeur < 228.0 + 2.0 * 186.0
}

fn hauteur_commandes(largeur: f32) -> f32 {
    COMMANDES + if etroit(largeur) { VOLUME } else { 0.0 }
}

/// Où vont la pochette, le spectre et les commandes.
#[derive(Debug)]
struct Places {
    pochette: Rect,
    spectre: Rect,
    commandes: Rect,
}

/// En hauteur, tout est l'un sous l'autre. En largeur, la pochette passe à gauche.
fn places(zone: Rect, spectre: bool) -> Places {
    let marge = (zone.width() * 0.05).clamp(18.0, 48.0);
    let dedans = Rect::from_min_max(
        pos2(zone.left() + marge, zone.top() + BARRE),
        pos2(zone.right() - marge, zone.bottom() - 14.0),
    );
    const ECART: f32 = 32.0;
    let cote = (dedans.height() - 10.0).min(dedans.width() - ECART - 284.0);
    if zone.width() > zone.height() * 1.25 && cote >= COMMANDES + VOLUME + 40.0 {
        let coin = pos2(dedans.left(), dedans.center().y - cote / 2.0);
        let pochette = Rect::from_min_size(coin, Vec2::splat(cote));
        let droite = dedans.with_min_x(pochette.right() + ECART);
        let commandes = droite.with_min_y(pochette.bottom() - hauteur_commandes(droite.width()));
        let haut = commandes.top() - 18.0;
        let hauteur = (cote * 0.4).min(haut - pochette.top());
        return Places {
            pochette,
            spectre: Rect::from_x_y_ranges(droite.x_range(), haut - hauteur..=haut),
            commandes,
        };
    }
    let commandes = dedans.with_min_y(dedans.bottom() - hauteur_commandes(dedans.width()));
    let libre = commandes.top() - dedans.top() - 14.0;
    // Le spectre garde toujours un peu de place, et prend ce que la pochette laisse.
    let garde = if spectre {
        (libre * 0.16).clamp(36.0, 110.0) + 14.0
    } else {
        0.0
    };
    let cote = dedans.width().min(libre - garde);
    let reste = libre - garde - cote;
    let (plus, vide) = if spectre {
        let plus = reste.min(cote * 0.18);
        (plus, reste - plus)
    } else {
        (0.0, reste)
    };
    let coin = pos2(dedans.center().x - cote / 2.0, dedans.top() + vide / 2.0);
    let pochette = Rect::from_min_size(coin, Vec2::splat(cote));
    let haut = pochette.bottom() + 14.0;
    let hauteur = (garde - 14.0).max(0.0) + plus;
    Places {
        pochette,
        spectre: Rect::from_x_y_ranges(dedans.x_range(), haut..=haut + hauteur),
        commandes,
    }
}

impl Ondine {
    pub fn basculer_pochette(&mut self, ctx: &egui::Context) {
        let envoyer = |commande| ctx.send_viewport_cmd(commande);
        let (coin, agrandie) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect.map(|r| r.min), v.maximized.unwrap_or(false))
        });
        let taille = ctx.content_rect().size();
        if let Some(avant) = self.pochette.take() {
            if !agrandie {
                self.coin_pochette = coin;
                stockage::ecrire(FICHIER, &[taille.x, taille.y]);
            }
            envoyer(ViewportCommand::MinInnerSize(mini::MINIMUM));
            if avant.agrandie {
                envoyer(ViewportCommand::Maximized(true));
            } else if !agrandie {
                envoyer(ViewportCommand::InnerSize(avant.taille));
                if let Some(coin) = avant.coin {
                    envoyer(ViewportCommand::OuterPosition(coin));
                }
            }
            return;
        }
        self.pochette = Some(mini::Avant {
            taille: if agrandie {
                mini::FENETRE
            } else {
                taille.max(mini::MINIMUM)
            },
            coin: coin.filter(|_| !agrandie),
            agrandie,
        });
        envoyer(ViewportCommand::MinInnerSize(MINIMUM));
        // La taille de la dernière fois. La toute première fois, rien ne bouge.
        if let Some([l, h]) = stockage::lire::<[f32; 2]>(FICHIER) {
            if agrandie {
                envoyer(ViewportCommand::Maximized(false));
            }
            envoyer(ViewportCommand::InnerSize(vec2(l, h).max(MINIMUM)));
            if let Some(coin) = self.coin_pochette {
                envoyer(ViewportCommand::OuterPosition(coin));
            }
        }
    }

    pub fn vue_pochette(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
    ) {
        let fenetre = ui.max_rect();
        if theme::decore() {
            aero::panneau(ui.painter(), fenetre.shrink(7.0));
        }
        // Toute la fenêtre sert à la déplacer ; ce qui est posé après passe devant.
        fenetre::poignee(ui, fenetre, "grande pochette", BORD);
        self.molette_volume(ui, etat, fenetre);
        self.barre_pochette(ui, etat, donnees);

        let r = reglages::actuels();
        let forme = r.forme_du_spectre(r.spectre_pochette);
        let places = places(fenetre, forme.is_some());
        let Some(morceau) = &etat.morceau else {
            let milieu = places.pochette.center();
            let police = titre(22.0);
            ecrire(
                ui,
                milieu,
                Align::Center,
                "Rien en lecture",
                police,
                theme::texte(),
            );
            return;
        };

        const ARRONDI: u8 = 16;
        if !r.leger {
            // Une lueur de la couleur de la pochette, qui respire avec les graves.
            let graves = self.niveaux.iter().take(4).sum::<f32>() / 4.0;
            let lueur = Shadow {
                offset: [0, 4],
                blur: 44,
                spread: (graves * 16.0) as u8,
                color: self.fond.couleur().gamma_multiply(0.18 + 0.42 * graves),
            };
            let coins = CornerRadius::same(theme::coin(ARRONDI));
            ui.painter().add(lueur.as_shape(places.pochette, coins));
        }
        let id = egui::Id::unique("image de la grande pochette");
        let image = ui.interact(places.pochette, id, Sense::click());
        menus::morceau(&image, morceau, None, donnees, actions);
        peindre_pochette(ui, morceau.pochette.as_deref(), places.pochette, ARRONDI);
        if let Some(forme) = forme.filter(|_| places.spectre.height() > 12.0) {
            self.dessiner_spectre(ui, places.spectre, forme, None);
        }
        self.commandes_pochette(ui, etat, morceau, donnees, actions, places.commandes);
    }

    /// En haut : ce qui se passe à gauche, les boutons de la fenêtre à droite.
    fn barre_pochette(&mut self, ui: &mut egui::Ui, etat: &Etat, donnees: &Donnees) {
        let ctx = ui.ctx().clone();
        let zone = ui.max_rect().shrink2(vec2(14.0, 0.0));
        let zone = Rect::from_min_size(zone.min + vec2(0.0, 6.0), vec2(zone.width(), 36.0));
        let texte = if let Some(volume) = self.volume.cible {
            format!("Volume {volume:.0}")
        } else if let Some(ailleurs) = &donnees.ailleurs {
            // Court : les boutons de la fenêtre sont juste à côté.
            let mut nom: String = ailleurs.appareil.chars().take(16).collect();
            if nom.len() < ailleurs.appareil.len() {
                nom.push('…');
            }
            format!("Sur {nom}")
        } else if etat.bloque(maintenant_ms()) {
            "Titre bloqué".into()
        } else if etat.charge(maintenant_ms()) {
            "Chargement…".into()
        } else if etat.en_lecture {
            "En lecture".into()
        } else {
            "En pause".into()
        };
        let ou = pos2(zone.left() + 6.0, zone.center().y);
        let police = FontId::proportional(13.0);
        ecrire(ui, ou, Align::Min, &texte, police, theme::discret());
        let mut droite = ui.new_child(
            UiBuilder::new()
                .max_rect(zone)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let ui = &mut droite;
        ui.spacing_mut().item_spacing.x = 4.0;
        let couleur = theme::texte();
        if bouton(ui, Icone::Fermer, 30.0, None, couleur, "Fermer") {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if bouton(ui, Icone::Reduire, 30.0, None, couleur, "Réduire") {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        ui.add_space(6.0);
        if bouton(
            ui,
            Icone::PleinEcran,
            30.0,
            None,
            couleur,
            "Plein écran (F11)",
        ) {
            self.basculer_plein_ecran(&ctx);
        }
        let aide = "Retrouver les colonnes (Échap)";
        if bouton(ui, Icone::Pochette, 30.0, None, accent(), aide) {
            self.basculer_pochette(&ctx);
        }
    }

    fn commandes_pochette(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        morceau: &Morceau,
        donnees: &Donnees,
        actions: &mut Actions,
        zone: Rect,
    ) {
        let mettre = |ui: &mut egui::Ui, zone: Rect, sens: Layout| {
            ui.new_child(UiBuilder::new().max_rect(zone).layout(sens))
        };
        let gauche_a_droite = Layout::left_to_right(Align::Center);
        let droite_a_gauche = Layout::right_to_left(Align::Center);

        let textes = zone.with_max_y(zone.top() + 50.0);
        let connecte = donnees.connexion == Connexion::Connecte;
        let mut place = textes;
        if connecte {
            place.max.x -= 42.0;
        }
        let nom = place.with_max_y(place.top() + 27.0);
        mettre(ui, nom, gauche_a_droite)
            .add(Label::new(RichText::new(&morceau.titre).font(titre(19.0))).truncate());
        let artistes = place.with_min_y(place.top() + 27.0);
        artistes_cliquables(
            &mut ui.new_child(UiBuilder::new().max_rect(artistes)),
            &morceau.liens_artistes,
            &morceau.artistes,
            1,
            actions,
        );
        if connecte {
            let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
            if coeur(&mut mettre(ui, textes, droite_a_gauche), aime) {
                actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
            }
        }

        // La ligne, entre les deux temps.
        let y = zone.top() + 68.0;
        let ligne =
            Rect::from_x_y_ranges(zone.left() + 44.0..=zone.right() - 44.0, y - 2.5..=y + 9.5);
        let position = self.progression(ui, etat, ligne, 3);
        for (x, cote, valeur) in [
            (zone.left(), Align::Min, position),
            (zone.right(), Align::Max, morceau.duree_ms),
        ] {
            let police = FontId::proportional(12.0);
            let temps = minutes(valeur);
            ecrire(ui, pos2(x, y), cote, &temps, police, theme::discret());
        }

        let rangee = Rect::from_x_y_ranges(
            zone.x_range(),
            zone.top() + COMMANDES - 54.0..=zone.top() + COMMANDES,
        );
        let centre = Rect::from_center_size(rangee.center(), vec2(228.0, 48.0));
        let mut boutons = ui.new_child(UiBuilder::new().max_rect(centre));
        self.boutons(&mut boutons, etat);
        // Le volume : à côté des boutons s'il y a la place, sinon dessous, sur toute la largeur.
        let etroit = etroit(zone.width());
        let place = if etroit {
            zone.with_min_y(rangee.bottom())
        } else {
            rangee.with_min_x(centre.right())
        };
        let mut ui = mettre(ui, place, droite_a_gauche);
        bouton_sortie(&mut ui, f32::INFINITY, etat, donnees, actions);
        self.volume(&mut ui, etat, etroit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tout_tient_a_toutes_les_tailles() {
        for taille in [
            MINIMUM,
            vec2(420.0, 430.0),
            vec2(537.0, 430.0),
            vec2(538.0, 430.0),
            vec2(620.0, 430.0),
            vec2(670.0, 760.0),
            vec2(320.0, 1400.0),
            vec2(1240.0, 760.0),
            vec2(2560.0, 1400.0),
            vec2(2560.0, 430.0),
        ] {
            for spectre in [false, true] {
                let zone = Rect::from_min_size(Pos2::ZERO, taille);
                let p = places(zone, spectre);
                let morceaux = [p.pochette, p.spectre, p.commandes];
                for (i, a) in morceaux.iter().enumerate() {
                    assert!(zone.contains_rect(*a), "{taille} {p:?}");
                    for b in &morceaux[i + 1..] {
                        let commun = a.shrink(0.1).intersect(b.shrink(0.1));
                        assert!(!commun.is_positive(), "{taille} {p:?}");
                    }
                }
                assert!(p.pochette.width() > 120.0, "{taille} {p:?}");
                assert!(p.commandes.width() > 280.0, "{taille} {p:?}");
            }
        }
    }
}
