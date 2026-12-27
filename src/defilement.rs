//! Défilement : la molette, une barre à tirer et des flèches aux extrémités.

use eframe::egui::Id;
use eframe::egui::scroll_area::{ScrollAreaOutput, ScrollBarVisibility, ScrollSource};

use super::*;

/// Place laissée à droite du contenu pour la barre et ses flèches.
const GOUTTIERE: f32 = 38.0;
/// La même, quand tout tient sans défiler.
const PETITE_GOUTTIERE: f32 = 10.0;
const FLECHE: f32 = 24.0;

/// Ce qu'on retient d'une image à l'autre pour chaque zone.
#[derive(Clone, Copy, Default)]
struct Suivi {
    position: f32,
    /// Où l'on glisse après un clic sur une flèche.
    cible: Option<f32>,
    /// Tout tient : le contenu prend aussi la place de la barre.
    large: bool,
    /// Taille de la zone et du contenu pour lesquelles élargir fait déborder (des cartes plus
    /// larges sont aussi plus hautes). Sans ça, la page hésiterait sans fin entre les deux.
    refus: Option<(Vec2, f32)>,
    juste_refuse: bool,
}

impl Suivi {
    fn gouttiere(&self) -> f32 {
        if self.large {
            PETITE_GOUTTIERE
        } else {
            GOUTTIERE
        }
    }

    /// Décide s'il faut garder la place de la barre. Vrai si ça vient de changer.
    fn ajuster(&mut self, zone: Vec2, contenu: f32, tient: bool) -> bool {
        let avant = self.large;
        if self.large {
            if !tient {
                self.large = false;
                self.juste_refuse = true;
            }
        } else {
            let mesure = (zone, contenu.round());
            if tient && self.juste_refuse {
                self.refus = Some(mesure);
            } else if tient && self.refus != Some(mesure) {
                self.large = true;
            }
            self.juste_refuse = false;
        }
        avant != self.large
    }
}

/// Place prise en ce moment à droite de la zone `nom`, pour s'aligner sur son contenu.
pub fn gouttiere(ui: &egui::Ui, nom: &str) -> f32 {
    let id = ui.scope_id().with(("défilement", nom));
    let suivi: Suivi = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    suivi.gouttiere()
}

/// Zone qui défile de haut en bas et occupe toute la place restante.
pub fn vertical<R>(
    ui: &mut egui::Ui,
    nom: &str,
    contenu: impl FnOnce(&mut egui::Ui, ScrollArea) -> ScrollAreaOutput<R>,
) -> R {
    vertical_avec(ui, nom, 0.0, None, contenu)
}

/// `haut` : place prise par un en-tête posé par-dessus.
/// `molette` : zone plus grande où la molette fait aussi défiler.
pub fn vertical_avec<R>(
    ui: &mut egui::Ui,
    nom: &str,
    haut: f32,
    molette: Option<Rect>,
    contenu: impl FnOnce(&mut egui::Ui, ScrollArea) -> ScrollAreaOutput<R>,
) -> R {
    let zone = ui.available_rect_before_wrap();
    let id = ui.scope_id().with(("défilement", nom));
    let mut suivi = avancer(ui, id);
    let interieur = zone.with_max_x(zone.right() - suivi.gouttiere());
    // Le contenu suit déjà la molette ; on ajoute la place de la barre, et `molette`.
    let ailleurs =
        ui.rect_contains_pointer(molette.unwrap_or(zone)) && !ui.rect_contains_pointer(interieur);
    let pousse = if ailleurs {
        ui.input(|i| i.smooth_scroll_delta().y)
    } else {
        0.0
    };
    suivi.position = (suivi.position - pousse).max(0.0);
    let mut defilement = ScrollArea::vertical()
        .id_salt(nom)
        .auto_shrink(false)
        // Sinon une petite fenêtre ferait déborder la zone sur la barre de lecture.
        .min_scrolled_height(0.0)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    if suivi.cible.is_some() || pousse != 0.0 {
        defilement = defilement.vertical_scroll_offset(suivi.position);
    }
    let sortie = ui
        .scope_builder(UiBuilder::new().max_rect(interieur), |ui| {
            contenu(ui, defilement)
        })
        .inner;

    suivi.position = sortie.state.clamped_offset().y;
    let page = sortie.inner_rect.height();
    let maximum = sortie.content_size.y - page;
    if suivi.ajuster(zone.size(), sortie.content_size.y, maximum <= 1.0) {
        ui.ctx().request_repaint();
    }
    let x = zone.right() - FLECHE / 2.0;
    let bas = sortie.inner_rect.bottom();
    let bas = bas - sous_lecteur(ui, bas);
    let fleches = [
        (
            Icone::Haut,
            pos2(x, zone.top() + haut + FLECHE / 2.0),
            "Monter",
        ),
        (Icone::Bas, pos2(x, bas - FLECHE / 2.0 - 10.0), "Descendre"),
    ];
    dessiner_fleches(ui, id, &mut suivi, (page - haut) * 0.8, maximum, fleches);
    if maximum > 1.0 && reglages::actuels().barres {
        let rail = Rect::from_x_y_ranges(
            x - 7.0..=x + 7.0,
            zone.top() + haut + FLECHE + 4.0..=bas - FLECHE - 14.0,
        );
        barre(ui, id.with("barre"), &mut suivi, rail, page, maximum);
    }
    ui.data_mut(|d| d.insert_temp(id, suivi));
    sortie.inner
}

/// Ce que le lecteur flottant couvre d'une zone qui descend jusqu'à `bas`.
pub fn sous_lecteur(ui: &egui::Ui, bas: f32) -> f32 {
    let style = reglages::actuels().lecteur;
    // Les menus passent devant le lecteur.
    if !style.flottant() || ui.layer_id().order != egui::Order::Background {
        return 0.0;
    }
    let lecteur = ui.ctx().content_rect().bottom() - style.hauteur();
    (bas - lecteur).clamp(0.0, style.hauteur())
}

/// Espace laissé sous le dernier élément d'une liste. Elle glisse sous le lecteur flottant,
/// mais sa fin doit pouvoir remonter au-dessus.
pub fn marge_basse(ui: &egui::Ui) -> f32 {
    16.0 + sous_lecteur(ui, ui.clip_rect().bottom())
}

/// Comme `ScrollArea::show_rows` : ne dessine que les lignes visibles, mais avec une marge en bas.
pub fn rangees<R>(
    ui: &mut egui::Ui,
    zone: ScrollArea,
    hauteur: f32,
    nombre: usize,
    contenu: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    rangees_sous(ui, zone, hauteur, nombre, 0.0, contenu)
}

/// Les mêmes, avec `marge` libre au-dessus de la première : la place d'un en-tête.
pub fn rangees_sous<R>(
    ui: &mut egui::Ui,
    zone: ScrollArea,
    hauteur: f32,
    nombre: usize,
    marge: f32,
    contenu: impl FnOnce(&mut egui::Ui, std::ops::Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    let pas = hauteur + ui.spacing().item_spacing.y;
    zone.show_viewport(ui, |ui, vue| {
        ui.set_height((marge + pas * nombre as f32 + marge_basse(ui)).max(0.0));
        let debut = (((vue.min.y - marge) / pas).floor().max(0.0) as usize).min(nombre);
        let fin = (((vue.max.y - marge) / pas).ceil().max(0.0) as usize + 1).min(nombre);
        let haut = ui.max_rect().top() + marge;
        let visibles = Rect::from_x_y_ranges(
            ui.max_rect().x_range(),
            haut + debut as f32 * pas..=haut + fin as f32 * pas,
        );
        ui.scope_builder(UiBuilder::new().max_rect(visibles), |ui| {
            // Garde les mêmes identifiants aux lignes pendant le défilement.
            ui.skip_ahead_auto_ids(debut);
            contenu(ui, debut..fin)
        })
        .inner
    })
}

/// Rangée qui défile de gauche à droite ; ses flèches sont à droite du titre.
pub fn horizontal(
    ui: &mut egui::Ui,
    nom: &str,
    ligne_titre: Rect,
    // Largeur d'une carte et de son espace : on s'arrête toujours sur une carte entière.
    pas: f32,
    contenu: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.scope_id().with(("défilement", nom));
    let mut suivi = avancer(ui, id);
    let mut defilement = ScrollArea::horizontal()
        .id_salt(nom)
        .scroll_source(ScrollSource::NONE)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    if suivi.cible.is_some() {
        defilement = defilement.horizontal_scroll_offset(suivi.position);
    }
    let droite = ui.max_rect().right();
    let sortie = defilement.show(ui, contenu);

    suivi.position = sortie.state.clamped_offset().x;
    let page = sortie.inner_rect.width();
    // Après un changement de taille de la fenêtre, on se recale sur une carte.
    if suivi.cible.is_none() {
        let maximum = (sortie.content_size.x - page).max(0.0);
        let calee = ((suivi.position / pas).round() * pas).min(maximum);
        if (calee - suivi.position).abs() > 1.0 {
            suivi.cible = Some(calee);
            ui.ctx().request_repaint();
        }
    }
    let saut = ((page / pas).round() * pas).max(pas);
    let y = ligne_titre.center().y;
    let fleches = [
        (
            Icone::Gauche,
            pos2(droite - FLECHE * 1.5 - 4.0, y),
            "Reculer",
        ),
        (Icone::Droite, pos2(droite - FLECHE / 2.0, y), "Avancer"),
    ];
    let maximum = sortie.content_size.x - page;
    dessiner_fleches(ui, id, &mut suivi, saut, maximum, fleches);
    ui.data_mut(|d| d.insert_temp(id, suivi));
}

/// La barre elle-même : on la tire, ou on clique où l'on veut aller.
fn barre(ui: &egui::Ui, id: Id, suivi: &mut Suivi, rail: Rect, page: f32, maximum: f32) {
    const MINIMUM: f32 = 30.0;
    if rail.height() < MINIMUM * 1.5 {
        return;
    }
    let taille = (page / (page + maximum) * rail.height()).max(MINIMUM);
    let course = rail.height() - taille;
    let sommet = |position: f32| rail.top() + (position / maximum).clamp(0.0, 1.0) * course;
    let reponse = ui
        .interact(rail, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    // Où la barre a été attrapée, pour qu'elle ne saute pas sous la souris.
    let prise: Option<f32> = ui.data(|d| d.get_temp(id));
    if reponse.is_pointer_button_down_on()
        && let Some(souris) = reponse.interact_pointer_pos()
    {
        let prise = prise.unwrap_or_else(|| {
            let ecart = souris.y - sommet(suivi.position);
            if (0.0..=taille).contains(&ecart) {
                ecart
            } else {
                taille / 2.0
            }
        });
        ui.data_mut(|d| d.insert_temp(id, prise));
        let part = ((souris.y - prise - rail.top()) / course).clamp(0.0, 1.0);
        suivi.position = part * maximum;
        suivi.cible = Some(suivi.position);
        ui.ctx().request_repaint();
    } else if prise.is_some() {
        ui.data_mut(|d| d.remove::<f32>(id));
    }
    let actif = reponse.hovered() || reponse.is_pointer_button_down_on();
    let (largeur, couleur, eclat) = if actif {
        (9.0, theme::discret(), 1.0)
    } else {
        (6.0, theme::rail(), 0.7)
    };
    let fine = |haut: f32, bas: f32| {
        Rect::from_x_y_ranges(
            rail.center().x - largeur / 2.0..=rail.center().x + largeur / 2.0,
            haut..=bas,
        )
    };
    let dessin = ui.painter();
    dessin.rect_filled(
        fine(rail.top(), rail.bottom()),
        largeur / 2.0,
        theme::survol(),
    );
    let haut = sommet(suivi.position);
    vitre::poser(
        dessin,
        fine(haut, haut + taille),
        largeur / 2.0,
        couleur,
        eclat,
    );
}

/// Rapproche la position de la cible. Un coup de molette reprend la main.
fn avancer(ui: &egui::Ui, id: Id) -> Suivi {
    let mut suivi: Suivi = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (molette, dt) =
        ui.input(|i| (i.smooth_scroll_delta() != Vec2::ZERO, i.stable_dt.min(0.05)));
    if molette {
        suivi.cible = None;
    }
    if let Some(cible) = suivi.cible {
        let ecart = cible - suivi.position;
        if ecart.abs() < 1.0 {
            suivi.position = cible;
        } else {
            suivi.position += ecart * (1.0 - (-14.0 * dt).exp());
            ui.ctx().request_repaint();
        }
    }
    suivi
}

fn dessiner_fleches(
    ui: &mut egui::Ui,
    id: Id,
    suivi: &mut Suivi,
    saut: f32,
    maximum: f32,
    fleches: [(Icone, Pos2, &str); 2],
) {
    if suivi
        .cible
        .is_some_and(|cible| (cible - suivi.position).abs() < 1.0)
    {
        suivi.cible = None;
    }
    // Rien à faire défiler : pas de flèches du tout.
    if maximum > 1.0 {
        let depart = suivi.cible.unwrap_or(suivi.position);
        let possibles = [suivi.position > 1.0, suivi.position < maximum - 1.0];
        for (i, (icone, centre, aide)) in fleches.into_iter().enumerate() {
            let zone = Rect::from_center_size(centre, Vec2::splat(FLECHE));
            // `new_child` ne prend pas de place dans la page.
            let mut enfant = ui.new_child(UiBuilder::new().id_salt((id, i)).max_rect(zone));
            if !possibles[i] {
                enfant.disable();
            }
            if bouton(&mut enfant, icone, FLECHE, None, theme::texte(), aide) {
                let pas = saut * if i == 0 { -1.0 } else { 1.0 };
                suivi.cible = Some((depart + pas).clamp(0.0, maximum));
                ui.ctx().request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La liste glisse sous le lecteur flottant, mais sa dernière ligne remonte au-dessus.
    #[test]
    fn la_derniere_ligne_reste_visible() {
        let style = reglages::actuels().lecteur;
        assert!(style.flottant());
        let ctx = egui::Context::default();
        let ecran = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut derniere = Rect::NOTHING;
        let mut fin = 0.0;
        for _ in 0..3 {
            let entree = egui::RawInput {
                screen_rect: Some(ecran),
                ..egui::RawInput::default()
            };
            let mut sortie = ctx.run_ui(entree, |ui| {
                let zone = ScrollArea::vertical().auto_shrink(false);
                let sortie = rangees(
                    ui,
                    zone.vertical_scroll_offset(fin),
                    50.0,
                    40,
                    |ui, visibles| {
                        for _ in visibles {
                            derniere = ui.allocate_space(vec2(100.0, 50.0)).1;
                        }
                    },
                );
                fin = sortie.content_size.y - sortie.inner_rect.height();
            });
            sortie.textures_delta.clear();
        }
        let lecteur = ecran.bottom() - style.hauteur();
        assert!(derniere.bottom() <= lecteur, "{derniere:?} / {lecteur}");
        assert!(
            derniere.bottom() > lecteur - 40.0,
            "{derniere:?} / {lecteur}"
        );
    }

    #[test]
    fn la_place_de_la_barre() {
        let zone = vec2(400.0, 300.0);
        let mut suivi = Suivi::default();
        assert!(suivi.ajuster(zone, 200.0, true) && suivi.large);
        // Élargi, le contenu grandit et déborde : on revient, et on y reste.
        assert!(suivi.ajuster(zone, 320.0, false) && !suivi.large);
        for _ in 0..3 {
            assert!(!suivi.ajuster(zone, 290.0, true) && !suivi.large);
        }
        // Un contenu plus court est une autre situation : on réessaie.
        assert!(suivi.ajuster(zone, 100.0, true) && suivi.large);
    }
}
