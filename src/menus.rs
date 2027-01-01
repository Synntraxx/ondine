//! Les menus du clic droit.

use eframe::egui::PopupCloseBehavior;
use eframe::egui::Response;
use eframe::egui::containers::menu::{MenuConfig, MenuState, SubMenu};

use super::*;
use crate::compte::Collection;
use crate::soloist::Artiste;

/// Dessin placé au début d'une entrée.
enum Devant<'a> {
    Icone(Icone),
    Pochette(Option<&'a str>),
}

const HAUTEUR_ENTREE: f32 = 34.0;

/// Les lettres en pixels prennent plus de place.
fn large(largeur: f32) -> f32 {
    largeur + if theme::carre() { 24.0 } else { 0.0 }
}

/// Une entrée de menu. Le menu se ferme après le clic.
pub fn entree(ui: &mut egui::Ui, icone: Icone, texte: &str) -> bool {
    let clic = rangee_menu(ui, Devant::Icone(icone), texte, false).clicked();
    if clic {
        ui.close();
    }
    clic
}

/// Une ligne de menu, dans le style des autres listes. `sous_menu` ajoute une flèche à droite.
fn rangee_menu(ui: &mut egui::Ui, devant: Devant, texte: &str, sous_menu: bool) -> Response {
    let taille = vec2(ui.available_width(), HAUTEUR_ENTREE);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texte));
    // Reste allumée tant que son sous-menu est ouvert.
    let ouverte = sous_menu
        && MenuState::from_ui(ui, |etat, _| {
            etat.open_item == Some(SubMenu::id_from_widget_id(reponse.id))
        });
    if ouverte || reponse.hovered() || reponse.has_focus() {
        ui.painter()
            .rect_filled(zone, CornerRadius::same(theme::coin(11)), theme::survol());
    }
    let centre = pos2(zone.left() + 20.0, zone.center().y);
    match devant {
        Devant::Icone(icone) => dessiner_icone(ui, icone, centre, 6.5, theme::discret()),
        Devant::Pochette(url) => {
            peindre_pochette(
                ui,
                url,
                Rect::from_center_size(centre, Vec2::splat(24.0)),
                5,
            );
        }
    }
    if sous_menu {
        let fleche = pos2(zone.right() - 14.0, zone.center().y);
        dessiner_icone(ui, Icone::Droite, fleche, 4.5, theme::discret());
    }
    let droite = if sous_menu { 28.0 } else { 10.0 };
    let place = Rect::from_min_max(
        pos2(zone.left() + 42.0, zone.top()),
        zone.max - vec2(droite, 0.0),
    );
    ui.new_child(
        UiBuilder::new()
            .max_rect(place)
            .layout(Layout::left_to_right(Align::Center)),
    )
    .add(
        Label::new(RichText::new(texte).font(titre(13.5)))
            .truncate()
            .sense(Sense::hover()),
    );
    reponse
}

/// Trait fin entre deux groupes d'entrées.
fn separation(ui: &mut egui::Ui) {
    let (zone, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        zone.x_range().shrink(8.0),
        zone.center().y,
        Stroke::new(1.0, filet()),
    );
}

/// Menu d'un morceau. `playlist` : celle où il est affiché, pour pouvoir l'en retirer.
pub fn morceau(
    reponse: &Response,
    morceau: &Morceau,
    playlist: Option<&Collection>,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    egui::Popup::context_menu(reponse)
        .style(flou::style_menu)
        .show(|ui| contenu_morceau(ui, morceau, playlist, None, donnees, actions));
}

/// Le même pour un titre de la file d'attente, qu'on peut en retirer.
pub fn morceau_en_file(
    reponse: &Response,
    morceau: &Morceau,
    rang: usize,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    egui::Popup::context_menu(reponse)
        .style(flou::style_menu)
        .show(|ui| contenu_morceau(ui, morceau, None, Some(rang), donnees, actions));
}

/// Bouton « ••• » : le même menu, avec un clic gauche. Vrai tant qu'il est ouvert.
pub fn bouton_morceau(
    ui: &mut egui::Ui,
    morceau: &Morceau,
    playlist: Option<&Collection>,
    donnees: &Donnees,
    actions: &mut Actions,
) -> bool {
    let reponse = bouton_reponse(
        ui,
        Icone::Points,
        32.0,
        None,
        theme::discret(),
        "Plus d'options",
    );
    egui::Popup::menu(&reponse)
        .style(flou::style_menu)
        .show(|ui| contenu_morceau(ui, morceau, playlist, None, donnees, actions))
        .is_some()
}

fn contenu_morceau(
    ui: &mut egui::Ui,
    morceau: &Morceau,
    playlist: Option<&Collection>,
    rang: Option<usize>,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    flou::sous_menu(ui);
    ui.set_width(large(236.0));
    ui.spacing_mut().item_spacing.y = 2.0;
    if entree(ui, Icone::Lecture, "Lire") {
        actions.push(Action::Jouer(morceau.uri.clone()));
    }
    if entree(ui, Icone::File, "Ajouter à la file d'attente") {
        actions.push(Action::MettreEnFile(morceau.uri.clone()));
        notifs::dire(Icone::File, "Ajouté à la file d'attente", &morceau.titre);
    }
    if let Some(rang) = rang
        && entree(ui, Icone::Reduire, "Retirer de la file d'attente")
    {
        actions.push(Action::RetirerFile(rang, morceau.uri.clone()));
    }
    // Les fichiers locaux ne peuvent pas être ajoutés par ce moyen.
    let local = morceau.uri.starts_with("spotify:local:");
    if donnees.connexion == Connexion::Connecte && !local {
        // Par défaut, un clic sur une flèche de défilement fermerait le menu.
        let config = MenuConfig::new()
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .style(flou::style_menu);
        let bouton = rangee_menu(
            ui,
            Devant::Icone(Icone::Plus),
            "Ajouter à une playlist",
            true,
        );
        SubMenu::new().config(config).show(ui, &bouton, |ui| {
            choisir_playlist(ui, morceau, donnees, actions)
        });
        if let Some(playlist) = playlist
            && donnees.peut_modifier
            && donnees.modifiable(playlist)
            && entree(ui, Icone::Reduire, "Retirer de cette playlist")
        {
            actions.push(Action::RetirerDe(playlist.clone(), morceau.clone()));
        }
        let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
        let texte = if aime {
            "Retirer des titres aimés"
        } else {
            "Ajouter aux titres aimés"
        };
        if entree(ui, Icone::Coeur(aime), texte) {
            actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
        }
    }
    separation(ui);
    vers_artistes(ui, &morceau.liens_artistes, actions);
    if let Some(album) = album_de(morceau)
        && entree(ui, Icone::Disque, "Aller à l'album")
    {
        actions.push(Action::Ouvrir(Page::Album(album)));
    }
    copier_lien(ui, &morceau.uri);
}

fn choisir_playlist(
    ui: &mut egui::Ui,
    morceau: &Morceau,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    flou::sous_menu(ui);
    ui.set_width(large(250.0));
    ui.spacing_mut().item_spacing.y = 2.0;
    if !donnees.peut_modifier {
        ui.label("Spotify doit t'autoriser une fois à modifier tes playlists.");
        if entree(ui, Icone::Lien, "Autoriser dans le navigateur") {
            actions.push(Action::Connecter);
        }
        return;
    }
    if entree(ui, Icone::Plus, "Nouvelle playlist") {
        actions.push(Action::AjouterA(None, morceau.clone()));
    }
    separation(ui);
    let playlists: Vec<&Collection> = donnees
        .playlists
        .iter()
        .filter(|p| donnees.modifiable(p))
        .collect();
    if playlists.is_empty() {
        ui.label(RichText::new("Aucune playlist à toi pour l'instant.").color(theme::discret()));
        return;
    }
    let pas = HAUTEUR_ENTREE + ui.spacing().item_spacing.y;
    let hauteur = (playlists.len() as f32 * pas).min(300.0);
    ui.allocate_ui(vec2(250.0, hauteur), |ui| {
        defilement::vertical(ui, "choix de playlist", |ui, zone| {
            zone.show_rows(ui, HAUTEUR_ENTREE, playlists.len(), |ui, visibles| {
                for playlist in &playlists[visibles] {
                    let devant = Devant::Pochette(playlist.image.as_deref());
                    if rangee_menu(ui, devant, &playlist.nom, false).clicked() {
                        ui.close();
                        let playlist = Some((*playlist).clone());
                        actions.push(Action::AjouterA(playlist, morceau.clone()));
                    }
                }
            })
        });
    });
}

/// Menu d'une playlist, d'un album ou d'un artiste ; `page` dit duquel il s'agit.
pub fn collection(
    reponse: &Response,
    collection: &Collection,
    page: impl Fn(Collection) -> Page,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let menu = egui::Popup::context_menu(reponse).style(flou::style_menu);
    menu.show(|ui| {
        flou::sous_menu(ui);
        ui.set_width(large(220.0));
        ui.spacing_mut().item_spacing.y = 2.0;
        let page = page(collection.clone());
        if entree(ui, Icone::Lecture, "Lire") {
            actions.push(lire(&page, &collection.uri));
        }
        if !matches!(page, Page::Artiste(_)) && entree(ui, Icone::Aleatoire, "Lire en aléatoire") {
            actions.push(Action::JouerAleatoire(collection.uri.clone()));
        }
        if entree(ui, Icone::Droite, "Ouvrir") {
            actions.push(Action::Ouvrir(page.clone()));
        }
        let aime = donnees.aimes.get(&collection.uri).copied().unwrap_or(false);
        match page {
            Page::Album(album) => {
                let texte = if aime {
                    "Retirer de tes albums"
                } else {
                    "Ajouter à tes albums"
                };
                if donnees.connexion == Connexion::Connecte && entree(ui, Icone::Coeur(aime), texte)
                {
                    actions.push(Action::Aimer(Objet::Album(album), !aime));
                }
                vers_artistes(ui, &collection.liens_artistes, actions);
            }
            Page::Artiste(artiste) if donnees.peut_modifier => {
                if entree(
                    ui,
                    Icone::Compte,
                    if aime { "Ne plus suivre" } else { "Suivre" },
                ) {
                    actions.push(Action::Aimer(Objet::Artiste(artiste), !aime));
                }
            }
            Page::Playlist(playlist) if donnees.suivie(&playlist) => {
                let texte = if donnees.a_moi(&playlist) {
                    "Supprimer la playlist"
                } else {
                    "Retirer de tes playlists"
                };
                if entree(ui, Icone::Corbeille, texte) {
                    actions.push(Action::DemanderSuppression(playlist));
                }
            }
            _ => {}
        }
        copier_lien(ui, &collection.uri);
    });
}

/// Un artiste se lance par la Web API, le reste directement par Soloist.
pub fn lire(page: &Page, uri: &str) -> Action {
    match page {
        Page::Artiste(_) => Action::JouerTout(uri.to_string()),
        _ => Action::Jouer(uri.to_string()),
    }
}

fn vers_artistes(ui: &mut egui::Ui, artistes: &[Artiste], actions: &mut Actions) {
    let seul = artistes.len() == 1;
    for lien in artistes {
        let Some(artiste) = Collection::artiste(lien) else {
            continue;
        };
        let texte = if seul {
            "Aller à l'artiste".to_string()
        } else {
            format!("Aller à {}", lien.nom)
        };
        if entree(ui, Icone::Compte, &texte) {
            actions.push(Action::Ouvrir(Page::Artiste(artiste)));
        }
    }
}

/// L'album d'un morceau, avec ce qu'on en sait déjà.
pub fn album_de(morceau: &Morceau) -> Option<Collection> {
    Some(Collection {
        id: morceau
            .album_uri
            .strip_prefix("spotify:album:")?
            .to_string(),
        uri: morceau.album_uri.clone(),
        nom: morceau.album.clone(),
        detail: morceau.artistes.clone(),
        image: morceau.vignette.clone(),
        liens_artistes: morceau.liens_artistes.clone(),
        ..Collection::default()
    })
}

fn copier_lien(ui: &mut egui::Ui, uri: &str) {
    if let Some(lien) = lien_public(uri)
        && entree(ui, Icone::Lien, "Copier le lien")
    {
        ui.ctx().copy_text(lien);
        notifs::dire(Icone::Lien, "Lien copié", "");
    }
}

/// « spotify:track:abc » → « https://open.spotify.com/track/abc »
fn lien_public(uri: &str) -> Option<String> {
    let (genre, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    let connu = matches!(genre, "track" | "album" | "artist" | "playlist" | "episode");
    connu.then(|| format!("https://open.spotify.com/{genre}/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le clic droit ouvre le menu sous la souris, posé sur sa plaque de verre.
    #[test]
    fn clic_droit_en_verre() {
        let ctx = egui::Context::default();
        let ecran = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0));
        let ici = pos2(100.0, 100.0);
        let titre_ = Morceau {
            uri: "spotify:track:a".into(),
            ..Morceau::default()
        };
        let mut temps = 0.0;
        // Une image avec ces gestes : la zone du verre, s'il y en a un.
        let mut image = |events: Vec<egui::Event>| {
            temps += 0.1;
            let entree = egui::RawInput {
                screen_rect: Some(ecran),
                time: Some(temps),
                events,
                ..egui::RawInput::default()
            };
            let mut sortie = ctx.run_ui(entree, |ui| {
                let zone = Rect::from_min_size(pos2(50.0, 80.0), vec2(300.0, 40.0));
                let reponse = ui.interact(zone, egui::Id::unique("ligne"), Sense::click());
                morceau(
                    &reponse,
                    &titre_,
                    None,
                    &Donnees::default(),
                    &mut Vec::new(),
                );
            });
            sortie.textures_delta.clear();
            sortie.shapes.iter().find_map(|s| match &s.shape {
                Shape::Callback(verre) => Some(verre.rect),
                _ => None,
            })
        };
        let bouton = |pressed| {
            vec![egui::Event::PointerButton {
                pos: ici,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        for _ in 0..2 {
            assert_eq!(image(vec![egui::Event::PointerMoved(ici)]), None);
        }
        image(bouton(true));
        image(bouton(false));
        image(vec![]);
        let verre = image(vec![]).expect("le menu est ouvert");
        assert!(verre.contains(ici + vec2(20.0, 20.0)));
        assert!(verre.width() > 236.0 && verre.height() > 60.0, "{verre:?}");
    }

    #[test]
    fn liens_publics() {
        assert_eq!(
            lien_public("spotify:track:abc").as_deref(),
            Some("https://open.spotify.com/track/abc")
        );
        assert_eq!(lien_public("spotify:local:a:b:c:1"), None);
        assert_eq!(lien_public("demo:aime:1"), None);
    }
}
