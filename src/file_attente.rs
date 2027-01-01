//! La file d'attente à l'écran : on tire un titre pour le déplacer, une croix le retire.

use super::*;

const HAUTEUR: f32 = 52.0;

/// Le titre qu'on est en train de tirer.
#[derive(Clone)]
struct Tire {
    rang: usize,
    morceau: Morceau,
}

/// Entre quels titres se trouve la souris : 0 avant le premier, `nombre` après le dernier.
fn place(y: f32, haut: f32, pas: f32, nombre: usize) -> usize {
    (((y - haut) / pas).round().max(0.0) as usize).min(nombre)
}

/// Le rang final d'un titre parti de `de` et lâché à cette `place`. None s'il ne bouge pas.
fn arrivee(de: usize, place: usize) -> Option<usize> {
    let vers = if place > de { place - 1 } else { place };
    (vers != de).then_some(vers)
}

pub fn liste(ui: &mut egui::Ui, file: &[Morceau], donnees: &Donnees, actions: &mut Actions) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let pas = HAUTEUR + 2.0;
    let cle = egui::Id::unique("titre tiré");
    let mut tire: Option<Tire> = ui.data(|d| d.get_temp(cle));
    // La file avance toute seule : on suit le titre, ou on lâche s'il n'y est plus.
    if let Some(t) = &mut tire
        && file.get(t.rang).is_none_or(|m| m.uri != t.morceau.uri)
    {
        match file.iter().position(|m| m.uri == t.morceau.uri) {
            Some(rang) => t.rang = rang,
            None => tire = None,
        }
    }
    let souris = ui.input(|i| i.pointer.interact_pos());
    let (lache, tenu) = ui.input(|i| (i.pointer.any_released(), i.pointer.any_down()));
    // Un simple clic n'est pas un déplacement : il faut avoir vraiment bougé.
    let parti = ui
        .input(|i| i.pointer.press_origin())
        .zip(souris)
        .is_some_and(|(depart, ici)| depart.distance(ici) > 6.0);
    let annule =
        tire.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if annule || (!tenu && !lache) {
        tire = None;
    }
    // Après Échap, le bouton encore enfoncé ne reprend pas le titre.
    let cle_annule = cle.with("annulé");
    let abandonne = tenu && (annule || ui.data(|d| d.get_temp(cle_annule)).unwrap_or(false));
    ui.data_mut(|d| d.insert_temp(cle_annule, abandonne));

    defilement::vertical(ui, "file", |ui, zone| {
        defilement::rangees(ui, zone, HAUTEUR, file.len(), |ui, visibles| {
            let haut = ui.max_rect().top() - visibles.start as f32 * pas;
            for rang in visibles {
                let morceau = &file[rang];
                let ligne =
                    Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HAUTEUR));
                // Sous la ligne : ses clics et ses boutons marchent toujours.
                let prise = ui.interact(
                    ligne,
                    egui::Id::unique("prise").with((rang, &morceau.uri)),
                    Sense::drag(),
                );
                if tire.is_none()
                    && parti
                    && !annule
                    && !abandonne
                    && prise.dragged_by(egui::PointerButton::Primary)
                {
                    tire = Some(Tire {
                        rang,
                        morceau: morceau.clone(),
                    });
                }
                let bouge = tire.as_ref().is_some_and(|t| t.rang == rang);
                ui.scope(|ui| {
                    if bouge {
                        ui.multiply_opacity(0.35);
                    }
                    ligne_file(ui, rang, morceau, tire.is_some(), donnees, actions);
                });
            }

            let (Some(t), Some(souris)) = (&tire, souris) else {
                return;
            };
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let fenetre = ui.clip_rect();
            let bas = fenetre.bottom() - defilement::sous_lecteur(ui, fenetre.bottom());
            let vue = fenetre.with_max_y(bas);
            // Lâché loin de la colonne : rien ne change.
            let dedans = vue.expand(60.0).contains(souris);
            let cible = place(souris.y, haut, pas, file.len());
            let vers = arrivee(t.rang, cible).filter(|_| dedans);
            if vers.is_some() {
                let y = haut + cible as f32 * pas - 1.0;
                let trait_ = Rect::from_x_y_ranges(ui.max_rect().x_range(), y - 1.5..=y + 1.5);
                ui.painter().rect_filled(trait_, 1.5, accent());
            }
            // Près d'un bord, la liste défile.
            const BORD: f32 = 40.0;
            let pousse = if !dedans {
                0.0
            } else if souris.y < vue.top() + BORD {
                vue.top() + BORD - souris.y
            } else {
                (vue.bottom() - BORD - souris.y).min(0.0)
            };
            if pousse != 0.0 {
                let dt = ui.input(|i| i.stable_dt.min(0.05));
                let pousse = pousse.clamp(-BORD, BORD) * 12.0 * dt;
                ui.scroll_with_delta_animation(
                    vec2(0.0, pousse),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
            fantome(ui, &t.morceau, souris);
            if lache {
                if let Some(vers) = vers {
                    let uri = t.morceau.uri.clone();
                    actions.push(Action::DeplacerFile(t.rang, vers, uri));
                }
                tire = None;
            }
        })
    });
    if lache {
        tire = None;
    }
    ui.data_mut(|d| match tire {
        Some(t) => {
            d.insert_temp(cle, t);
        }
        None => {
            d.remove::<Tire>(cle);
        }
    });
}

fn ligne_file(
    ui: &mut egui::Ui,
    rang: usize,
    morceau: &Morceau,
    en_geste: bool,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let zone = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HAUTEUR));
    let survolee = !en_geste && ui.rect_contains_pointer(zone);
    // La croix prend la place de la fin du titre.
    let reserve = if survolee { 34.0 } else { 0.0 };
    let image = morceau.vignette.as_deref();
    let couleur = theme::texte();
    let reponse = ligne_libre(ui, HAUTEUR, image, &morceau.titre, "", couleur, reserve);
    let texte = Rect::from_min_max(
        zone.min + vec2(50.0, 0.0),
        zone.max - vec2(6.0 + reserve, 0.0),
    );
    sous_titre_artistes(ui, reponse.id, texte, morceau, actions);
    menus::morceau_en_file(&reponse, morceau, rang, donnees, actions);
    if survolee && pages::croix(ui, zone, "Retirer de la file d'attente") {
        actions.push(Action::RetirerFile(rang, morceau.uri.clone()));
    } else if reponse.clicked() && !morceau.uri.is_empty() {
        actions.push(Action::Jouer(morceau.uri.clone()));
    }
}

/// Le titre tiré suit la souris, par-dessus tout le reste.
fn fantome(ui: &mut egui::Ui, morceau: &Morceau, souris: Pos2) {
    let calque = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("fantôme"));
    let dessin = ui.ctx().layer_painter(calque);
    let nom = ui.painter().layout_job({
        let mut nom = egui::text::LayoutJob::simple_singleline(
            morceau.titre.clone(),
            titre(13.5),
            theme::texte(),
        );
        nom.wrap = egui::text::TextWrapping::truncate_at_width(190.0);
        nom
    });
    // À gauche de la souris : la colonne touche le bord droit de la fenêtre.
    let taille = vec2(nom.size().x + 62.0, 44.0);
    let ecran = ui.ctx().content_rect().shrink(4.0);
    let coin = pos2(
        (souris.x - taille.x * 0.5).clamp(ecran.left(), (ecran.right() - taille.x).max(0.0)),
        souris.y + 10.0,
    );
    let zone = Rect::from_min_size(coin, taille);
    // Opaque : il passe au-dessus d'autres titres.
    let fond = if theme::aero() {
        Color32::from_rgb(226, 243, 253)
    } else {
        Color32::from_rgb(38, 40, 47)
    };
    dessin.rect_filled(zone, theme::coin(12), fond);
    dessin.rect_stroke(
        zone,
        theme::coin(12),
        Stroke::new(1.0, accent()),
        egui::StrokeKind::Inside,
    );
    let mut dedans = ui.new_child(UiBuilder::new().max_rect(zone).layer_id(calque));
    dedans.set_clip_rect(ecran);
    let image = Rect::from_min_size(zone.min + vec2(6.0, 6.0), Vec2::splat(32.0));
    peindre_pochette(&dedans, morceau.vignette.as_deref(), image, 5);
    let y = zone.center().y - nom.size().y / 2.0;
    dessin.galley(pos2(image.right() + 10.0, y), nom, theme::texte());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ou_tombe_le_titre() {
        assert_eq!(place(-50.0, 0.0, 54.0, 5), 0);
        assert_eq!(place(20.0, 0.0, 54.0, 5), 0);
        assert_eq!(place(40.0, 0.0, 54.0, 5), 1);
        assert_eq!(place(9000.0, 0.0, 54.0, 5), 5);
        // Juste au-dessus ou juste en dessous de lui-même : il ne bouge pas.
        assert_eq!((arrivee(2, 2), arrivee(2, 3)), (None, None));
        assert_eq!((arrivee(2, 0), arrivee(2, 5)), (Some(0), Some(4)));
    }

    /// Joue un geste, un endroit par image, et rend ce que la file a demandé.
    fn geste(etapes: &[(f32, f32, bool)]) -> Actions {
        let file = soloist::Etat::demo().file;
        let file: Vec<Morceau> = (0..)
            .zip(file)
            .map(|(i, m)| Morceau {
                uri: format!("t{i}"),
                ..m
            })
            .collect();
        let ctx = egui::Context::default();
        let mut recues = Actions::new();
        let mut enfonce = false;
        for (i, &(x, y, appui)) in etapes.iter().enumerate() {
            let pos = pos2(x, y);
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if appui != enfonce {
                enfonce = appui;
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: appui,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let entree = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 500.0))),
                time: Some(i as f64 * 0.1),
                events,
                ..egui::RawInput::default()
            };
            let mut sortie = ctx.run_ui(entree, |ui| {
                liste(ui, &file, &Donnees::default(), &mut recues);
            });
            sortie.textures_delta.clear();
        }
        recues
    }

    #[test]
    fn tirer_un_titre() {
        let recues = geste(&[
            (150.0, 130.0, false),
            (150.0, 130.0, false),
            (150.0, 130.0, true),
            (150.0, 90.0, true),
            (150.0, 5.0, true),
            (150.0, 5.0, false),
            (150.0, 5.0, false),
        ]);
        assert_eq!(recues.len(), 1, "et pas de clic en plus");
        assert!(matches!(&recues[0], Action::DeplacerFile(2, 0, uri) if uri == "t2"));
    }

    /// La croix retire, le reste de la ligne lance le titre.
    #[test]
    fn cliquer_sur_un_titre() {
        let clic = |x: f32| {
            let ici = |appui| (x, 80.0, appui);
            geste(&[false, false, false, true, true, false, false].map(ici))
        };
        let recues = clic(300.0 - 38.0 - 22.0);
        assert_eq!(recues.len(), 1);
        assert!(matches!(&recues[0], Action::RetirerFile(1, uri) if uri == "t1"));
        let recues = clic(60.0);
        assert_eq!(recues.len(), 1);
        assert!(matches!(&recues[0], Action::Jouer(uri) if uri == "t1"));
    }
}
