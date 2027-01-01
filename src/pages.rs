//! Les pages du panneau central et la colonne « Bibliothèque ».
//!
//! Les fonctions lisent les données et notent les clics dans une liste d'`Action`,
//! exécutées ensuite par `Ondine::executer`.

use eframe::egui::epaint::RectShape;
use eframe::egui::{Key, TextEdit};

use super::*;
use crate::compte::{
    Appareil, Collection, Connexion, Donnees, FicheArtiste, Liste, Objet, RETOUR, Source,
};
use crate::filtres::{self, Selection, TRIS, Tri};
use crate::infos::{self, Infos};
use crate::spectre::Niveaux;

#[derive(Clone, PartialEq)]
pub enum Page {
    Accueil,
    Compte,
    Reglages,
    Recherche,
    Paroles,
    Aimes,
    Albums,
    Playlist(Collection),
    Album(Collection),
    Artiste(Collection),
}

impl Page {
    pub fn nom(&self) -> &str {
        match self {
            Page::Accueil => "Accueil",
            Page::Compte => "Mon compte",
            Page::Reglages => "Réglages",
            Page::Recherche => "Recherche",
            Page::Paroles => "Paroles",
            Page::Aimes => "Titres aimés",
            Page::Albums => "Albums",
            Page::Playlist(c) | Page::Album(c) | Page::Artiste(c) => &c.nom,
        }
    }
}

pub enum Action {
    Ouvrir(Page),
    Retour,
    Avancer,
    /// Lancer une playlist, un album ou un morceau par son URI.
    Jouer(String),
    /// Lancer une playlist ou un album dans le désordre.
    JouerAleatoire(String),
    JouerDans {
        contexte: String,
        depart: String,
    },
    JouerSuite(Vec<String>),
    /// D'un rang à un autre, dans la file d'attente.
    DeplacerFile(usize, usize, String),
    RetirerFile(usize, String),
    /// La même chose, depuis la page des titres aimés.
    JouerAimes(Vec<String>),
    JouerTout(String),
    /// Sans playlist : en crée une nouvelle.
    AjouterA(Option<Collection>, Morceau),
    RetirerDe(Collection, Morceau),
    /// Ouvre la question « Supprimer cette playlist ? ».
    DemanderSuppression(Collection),
    Supprimer(Collection),
    Rechercher(String),
    /// Un titre de la page de recherche : on retient qu'il vient de là.
    JouerTrouve(Morceau),
    OublierTrouve(String),
    OublierRecherche(String),
    OublierRecherches,
    MettreEnFile(String),
    Aimer(Objet, bool),
    Charger(Source),
    Reessayer(Source),
    Connecter,
    /// Ouvre l'assistant : nouvelle clé, ou mise à jour de Soloist.
    Reparer,
    /// Ouvre l'appli officielle : certains réglages n'existent que là.
    OuvrirSpotify,
    /// Soloist repart avec ses nouveaux réglages.
    RelancerSoloist,
    /// Montre les nouveautés de cette version.
    Nouveautes,
    /// Ouvre la nouvelle version, déjà en place.
    Relancer,
    AnnulerConnexion,
    Deconnecter,
    Actualiser,
    /// Relit la liste des appareils du compte.
    VoirAppareils,
    /// Envoie la musique sur cet appareil.
    ChangerAppareil(Appareil),
    /// Un artiste dont on n'a que le nom ; vrai pour le lire, faux pour ouvrir sa page.
    ArtisteNomme(String, bool),
}

pub type Actions = Vec<Action>;

/// Colonne de gauche. Renvoie vrai quand le texte de la recherche vient de changer.
#[allow(clippy::too_many_arguments)]
pub fn bibliotheque(
    ui: &mut egui::Ui,
    page: &Page,
    recherche: &mut String,
    // Recherches passées, et titres joués depuis la recherche.
    passe: (&[String], &[Morceau]),
    // Est-ce que ce sont les titres aimés qui passent ?
    aimes_en_cours: bool,
    etat: &Etat,
    niveaux: &Niveaux,
    donnees: &Donnees,
    actions: &mut Actions,
) -> bool {
    let zone = ui.max_rect();
    let reglages = reglages::actuels();
    // Sans le logo, tout remonte : la recherche s'aligne sur la barre du haut.
    let hauteur = if reglages.logo { 60.0 } else { 12.0 };
    let haut = Rect::from_min_size(zone.min, vec2(zone.width(), hauteur));
    fenetre::poignee(ui, haut, "logo", fenetre::BORD);
    vol::colonne(zone.with_max_y(zone.bottom() - defilement::sous_lecteur(ui, zone.bottom())));
    if reglages.logo {
        let place = haut.left_center();
        ecrire(ui, place, Align::Min, "Ondine", titre(23.0), accent());
    }
    ui.add_space(hauteur);
    let change = champ_recherche(ui, recherche, passe, actions);

    let connecte = donnees.connexion == Connexion::Connecte;
    // Tout le reste défile ensemble, et la molette marche dans toute la colonne.
    let colonne = zone.expand2(vec2(22.0, 0.0));
    defilement::vertical_avec(ui, "colonne", 0.0, Some(colonne), |ui, defilement| {
        defilement.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let rubrique = |ui: &mut egui::Ui, nom: &str| {
                ui.add_space(10.0);
                ui.label(RichText::new(nom).font(titre(15.0)));
                ui.add_space(4.0);
            };
            // Dans l'ordre choisi dans les réglages, sans les boutons cachés.
            let visibles = reglages
                .menu
                .iter()
                .filter(|cle| !reglages.menu_cache.contains(cle));
            rubrique(ui, "Menu");
            for cle in visibles {
                let Some((icone, cible)) = entree_menu(cle, connecte) else {
                    continue;
                };
                let ecoutee = cible == Page::Aimes && aimes_en_cours && reglages.mini_spectre;
                let (clic, place) = lien(ui, icone, cible.nom(), *page == cible);
                if cible == Page::Aimes {
                    vol::cible("aimes", place.with_max_x(place.left() + 16.0));
                }
                if ecoutee {
                    mini_spectre(ui, place, niveaux);
                }
                if clic {
                    actions.push(Action::Ouvrir(cible));
                }
            }
            rubrique(ui, "Playlists");
            playlists(ui, page, etat, niveaux, donnees, actions);
            ui.add_space(defilement::marge_basse(ui));
        })
    });
    change
}

/// Clé qui demande de placer le curseur dans la recherche.
const VISER_RECHERCHE: &str = "viser la recherche";

/// Le bouton qui réduit une colonne, ou la rouvre.
pub fn bouton_volet(ui: &mut egui::Ui, centre: Pos2, a_gauche: bool, reduite: bool) {
    let place = Rect::from_center_size(centre, Vec2::splat(32.0));
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt(("volet", a_gauche))
            .max_rect(place),
    );
    let aide = if reduite {
        "Agrandir la colonne"
    } else {
        "Réduire la colonne"
    };
    if bouton(
        &mut ui,
        Icone::Volet(a_gauche),
        32.0,
        None,
        theme::discret(),
        aide,
    ) {
        reglages::replier(a_gauche, !reduite);
        ui.ctx().request_repaint();
    }
}

/// Une case d'une colonne réduite. Le nom s'affiche quand la souris reste dessus.
pub fn case_reduite(ui: &mut egui::Ui, nom: &str, choisie: bool) -> (Rect, egui::Response) {
    let taille = vec2(ui.available_width(), 52.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let carre = Rect::from_center_size(zone.center(), Vec2::splat(50.0));
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nom));
    if choisie || reponse.hovered() || reponse.has_focus() || reponse.context_menu_opened() {
        vitre::poser(ui.painter(), carre, 14.0, theme::survol(), 0.7);
    }
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    let reponse = flou::bulle(reponse, nom);
    (carre.shrink(5.0), reponse)
}

/// Défilement d'une colonne réduite : trop étroite pour une barre, la molette suffit.
pub fn defiler_reduite(ui: &mut egui::Ui, cle: &str, contenu: impl FnOnce(&mut egui::Ui)) {
    ScrollArea::vertical()
        .id_salt(cle)
        .auto_shrink(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            contenu(ui);
            ui.add_space(defilement::marge_basse(ui));
        });
}

/// La colonne de gauche réduite : les icônes du menu et les pochettes des playlists.
pub fn bibliotheque_reduite(
    ui: &mut egui::Ui,
    page: &Page,
    aimes_en_cours: bool,
    etat: &Etat,
    niveaux: &Niveaux,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let zone = ui.max_rect();
    let reglages = reglages::actuels();
    let haut = zone.with_max_y(zone.top() + 64.0);
    fenetre::poignee(ui, haut, "logo", fenetre::BORD);
    vol::colonne(zone.with_max_y(zone.bottom() - defilement::sous_lecteur(ui, zone.bottom())));
    bouton_volet(ui, haut.center(), true, true);
    ui.add_space(64.0);
    let connecte = donnees.connexion == Connexion::Connecte;
    // La playlist écoutée : ses petites barres, posées sur l'image.
    let ecoute = |ui: &egui::Ui, zone: Rect| {
        ui.painter()
            .rect_filled(zone, theme::coin(6), theme::sur_image());
        let barres = Rect::from_center_size(zone.center(), Vec2::splat(16.0));
        let niveaux = (!reglages.leger).then_some(niveaux);
        ondes::mini(ui, barres, niveaux, accent());
    };
    defiler_reduite(ui, "colonne réduite", |ui| {
        let (place, reponse) = case_reduite(ui, "Rechercher", *page == Page::Recherche);
        dessiner_icone(ui, Icone::Loupe, place.center(), 7.5, theme::texte());
        let raccourci = |i: &mut egui::InputState| i.consume_key(egui::Modifiers::CTRL, Key::F);
        if reponse.clicked() || ui.input_mut(raccourci) {
            reglages::replier(true, false);
            ui.data_mut(|d| d.insert_temp(egui::Id::unique(VISER_RECHERCHE), true));
            ui.ctx().request_repaint();
        }
        let visibles = reglages
            .menu
            .iter()
            .filter(|cle| !reglages.menu_cache.contains(cle));
        for cle in visibles {
            let Some((icone, cible)) = entree_menu(cle, connecte) else {
                continue;
            };
            let choisie = *page == cible;
            let (place, reponse) = case_reduite(ui, cible.nom(), choisie);
            let couleur = if choisie {
                theme::texte()
            } else {
                theme::discret()
            };
            if cible == Page::Aimes {
                vol::cible("aimes", place);
            }
            if cible == Page::Aimes && aimes_en_cours && reglages.mini_spectre {
                ecoute(ui, place);
            } else {
                dessiner_icone(ui, icone, place.center(), 7.5, couleur);
            }
            if reponse.clicked() {
                actions.push(Action::Ouvrir(cible));
            }
        }
        if !connecte {
            return;
        }
        let (trait_, _) = ui.allocate_exact_size(vec2(zone.width(), 13.0), Sense::hover());
        let x = trait_.center().x;
        let ligne = Stroke::new(1.0, filet());
        ui.painter()
            .hline(x - 14.0..=x + 14.0, trait_.center().y, ligne);
        for playlist in &donnees.playlists {
            let choisie = matches!(page, Page::Playlist(p) if p.id == playlist.id);
            let (place, reponse) = case_reduite(ui, &playlist.nom, choisie);
            vol::cible(&playlist.id, place);
            if !ui.is_rect_visible(place) {
                continue;
            }
            peindre_pochette(ui, playlist.image.as_deref(), place, 6);
            if reglages.mini_spectre && etat.contexte == playlist.uri && etat.morceau.is_some() {
                ecoute(ui, place);
            }
            if reponse.clicked() {
                actions.push(Action::Ouvrir(Page::Playlist(playlist.clone())));
            }
            menus::collection(&reponse, playlist, Page::Playlist, donnees, actions);
        }
    });
}

/// Icône et page d'une entrée du menu. Rien si elle demande d'être connecté.
fn entree_menu(cle: &str, connecte: bool) -> Option<(Icone, Page)> {
    Some(match cle {
        "accueil" => (Icone::Accueil, Page::Accueil),
        "aimes" if connecte => (Icone::Coeur(false), Page::Aimes),
        "albums" if connecte => (Icone::Disque, Page::Albums),
        "compte" => (Icone::Compte, Page::Compte),
        "reglages" => (Icone::Reglages, Page::Reglages),
        _ => return None,
    })
}

fn playlists(
    ui: &mut egui::Ui,
    page: &Page,
    etat: &Etat,
    niveaux: &Niveaux,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    const HAUTEUR: f32 = 52.0;
    if donnees.connexion != Connexion::Connecte {
        ui.label(
            RichText::new("Connecte ton compte pour voir tes playlists.").color(theme::discret()),
        );
        return;
    }
    if !donnees.bibliotheque_prete && donnees.playlists.is_empty() {
        fenetre::lignes_squelettes(ui, 7);
        return;
    }
    let avec_spectre = reglages::actuels().mini_spectre;
    for playlist in &donnees.playlists {
        let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HAUTEUR));
        let image = Rect::from_min_size(place.min + vec2(0.0, 6.0), Vec2::splat(HAUTEUR - 12.0));
        vol::cible(&playlist.id, image);
        if !ui.is_rect_visible(place) {
            // Hors de l'écran : on garde sa place, sans la dessiner ni charger son image.
            ui.allocate_space(place.size());
            continue;
        }
        let choisie = matches!(page, Page::Playlist(p) if p.id == playlist.id);
        let ecoutee = avec_spectre && etat.contexte == playlist.uri && etat.morceau.is_some();
        let reponse = ligne_libre(
            ui,
            HAUTEUR,
            playlist.image.as_deref(),
            &playlist.nom,
            &playlist.detail,
            if choisie { accent() } else { theme::texte() },
            if ecoutee { 28.0 } else { 0.0 },
        );
        if ecoutee {
            mini_spectre(ui, place, niveaux);
        }
        if reponse.clicked() {
            actions.push(Action::Ouvrir(Page::Playlist(playlist.clone())));
        }
        menus::collection(&reponse, playlist, Page::Playlist, donnees, actions);
    }
}

/// Petites barres au bout d'une ligne : c'est elle qu'on écoute.
fn mini_spectre(ui: &egui::Ui, ligne: Rect, niveaux: &Niveaux) {
    let centre = pos2(ligne.right() - 18.0, ligne.center().y);
    let zone = Rect::from_center_size(centre, vec2(16.0, 16.0));
    let niveaux = (!reglages::leger()).then_some(niveaux);
    ondes::mini(ui, zone, niveaux, accent());
}

/// Un bouton du menu. Renvoie s'il est cliqué, et sa place.
fn lien(ui: &mut egui::Ui, icone: Icone, nom: &str, choisi: bool) -> (bool, Rect) {
    let (zone, reponse) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nom));
    if choisi || reponse.hovered() || reponse.has_focus() {
        survol(ui, zone, RETRAIT_COLONNE, 0.0);
    }
    let couleur = if choisi {
        theme::texte()
    } else {
        theme::discret()
    };
    let milieu = zone.center().y;
    dessiner_icone(ui, icone, pos2(zone.left() + 8.0, milieu), 7.0, couleur);
    let place = pos2(zone.left() + 30.0, milieu);
    ecrire(ui, place, Align::Min, nom, titre(14.0), couleur);
    (reponse.clicked(), zone)
}

/// Recherche dans tout Spotify. Renvoie vrai quand le texte vient de changer.
fn champ_recherche(
    ui: &mut egui::Ui,
    texte: &mut String,
    (recherches, trouves): (&[String], &[Morceau]),
    actions: &mut Actions,
) -> bool {
    let (zone, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    // Aussi large que les boutons du menu, avec le bouton de la colonne au bout.
    let zone = Rect::from_min_max(
        zone.min - vec2(RETRAIT_COLONNE, 0.0),
        zone.max - vec2(defilement::gouttiere(ui, "colonne"), 0.0),
    );
    let coin = pos2(zone.right() - 16.0, zone.center().y);
    bouton_volet(ui, coin, true, false);
    let zone = zone.with_max_x(zone.right() - 38.0);
    let reponse = champ(ui, zone, texte, "Rechercher…");
    // Ctrl + F, ou la loupe de la colonne réduite.
    let demande = ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(VISER_RECHERCHE)));
    if demande.is_some() || ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::F)) {
        reponse.request_focus();
    }

    // Ce qu'on a cherché et écouté, sous le champ, dès qu'on clique dedans.
    let id = egui::Id::unique("recherches passées");
    let avant = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let mut ouvert = avant;
    if reponse.gained_focus() || reponse.clicked() {
        ouvert = true;
    }
    if reponse.changed() {
        ouvert = texte.is_empty();
    }
    let fini = |i: &egui::InputState| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter);
    if (recherches.is_empty() && trouves.is_empty()) || ui.input(fini) {
        ouvert = false;
    }
    if ouvert {
        let debut = actions.len();
        let cadre = Frame::NONE.inner_margin(Margin::same(8));
        // Jusqu'à la barre de lecture, pas plus bas.
        let bas = ui.ctx().content_rect().bottom() - reglages::actuels().lecteur.hauteur() - 12.0;
        let place = bas - zone.bottom() - 6.0 - 18.0;
        let liste = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(zone.left_bottom() + vec2(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                cadre.show(ui, |ui| {
                    flou::sous_menu(ui);
                    ui.set_width(zone.width().max(330.0) - 18.0);
                    recherches_passees(ui, place, recherches, trouves, actions);
                });
            })
            .response
            .rect;
        let choisie = actions[debut..].iter().any(|a| {
            matches!(
                a,
                Action::Rechercher(_) | Action::JouerTrouve(_) | Action::Ouvrir(_)
            )
        });
        let ailleurs = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !liste.contains(p) && !zone.contains(p))
        });
        ouvert = !choisie && !ailleurs;
    }
    if ouvert != avant {
        ui.data_mut(|d| d.insert_temp(id, ouvert));
        ui.ctx().request_repaint();
    }
    reponse.changed()
}

const HAUTEUR_TROUVE: f32 = 52.0;
const HAUTEUR_RECHERCHE: f32 = 36.0;
const HAUTEUR_RUBRIQUE: f32 = 30.0;

/// Combien de titres et de recherches montrer pour tenir dans `place`.
fn partager_place(place: f32, trouves: usize, recherches: usize) -> (usize, usize) {
    let rubriques = [trouves, recherches].iter().filter(|n| **n > 0).count();
    let mut reste = place - rubriques as f32 * HAUTEUR_RUBRIQUE;
    // Trois recherches gardent toujours leur place, si elles existent.
    let gardees = recherches.min(3) as f32 * HAUTEUR_RECHERCHE;
    let titres = trouves
        .min(5)
        .min(((reste - gardees) / HAUTEUR_TROUVE).max(0.0) as usize);
    reste -= titres as f32 * HAUTEUR_TROUVE;
    let recherches = recherches
        .min(6)
        .min((reste / HAUTEUR_RECHERCHE).max(0.0) as usize);
    (titres, recherches)
}

/// Le contenu du popup : les titres joués depuis la recherche, puis les mots cherchés.
fn recherches_passees(
    ui: &mut egui::Ui,
    place: f32,
    recherches: &[String],
    trouves: &[Morceau],
    actions: &mut Actions,
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let (titres, mots) = partager_place(place, trouves.len(), recherches.len());
    let mut effacer = true;
    let mut rubrique = |ui: &mut egui::Ui, nom: &str, actions: &mut Actions| {
        let taille = vec2(ui.available_width(), HAUTEUR_RUBRIQUE);
        let (zone, reponse) = ui.allocate_exact_size(taille, Sense::hover());
        let gauche = zone.left_center() + vec2(8.0, 0.0);
        ecrire(ui, gauche, Align::Min, nom, titre(13.0), theme::texte());
        // Une seule fois, en haut : il efface les deux listes.
        if std::mem::take(&mut effacer) {
            let bouton = zone.with_min_x(zone.right() - 80.0);
            let reponse = ui
                .interact(bouton, reponse.id.with("effacer"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let couleur = if reponse.hovered() {
                theme::texte()
            } else {
                theme::discret()
            };
            let droite = zone.right_center() - vec2(8.0, 0.0);
            let police = FontId::proportional(12.0);
            ecrire(ui, droite, Align::Max, "Tout effacer", police, couleur);
            if reponse.clicked() {
                actions.push(Action::OublierRecherches);
            }
        }
    };
    if titres > 0 {
        rubrique(ui, "Écoutés récemment", actions);
    }
    for morceau in &trouves[..titres] {
        let (zone, reponse) = ligne_popup(ui, HAUTEUR_TROUVE, &morceau.titre);
        let survolee = reponse.contains_pointer() || reponse.has_focus();
        let image =
            Rect::from_center_size(pos2(zone.left() + 28.0, zone.center().y), Vec2::splat(40.0));
        peindre_pochette(ui, morceau.vignette.as_deref(), image, 6);
        if survolee {
            ui.painter()
                .rect_filled(image, theme::coin(6), theme::sur_image());
            dessiner_icone(ui, Icone::Lecture, image.center(), 6.5, theme::texte());
        }
        let texte = Rect::from_min_max(
            pos2(image.right() + 12.0, zone.top()),
            zone.max - vec2(40.0, 0.0),
        );
        deux_lignes(ui, texte, &morceau.titre, "", theme::texte());
        sous_titre_artistes(ui, reponse.id, texte, morceau, actions);
        if survolee && croix(ui, zone, "Oublier") {
            actions.push(Action::OublierTrouve(morceau.uri.clone()));
        } else if reponse.clicked() {
            actions.push(Action::JouerTrouve(morceau.clone()));
        }
    }
    if mots > 0 {
        rubrique(ui, "Recherches récentes", actions);
    }
    for texte in &recherches[..mots] {
        let (zone, reponse) = ligne_popup(ui, HAUTEUR_RECHERCHE, texte);
        let survolee = reponse.contains_pointer() || reponse.has_focus();
        let couleur = if survolee {
            theme::texte()
        } else {
            theme::discret()
        };
        let milieu = zone.center().y;
        let icone = pos2(zone.left() + 28.0, milieu);
        dessiner_icone(ui, Icone::Horloge, icone, 7.0, couleur);
        let texte_zone = zone
            .with_min_x(zone.left() + 60.0)
            .with_max_x(zone.right() - 40.0);
        // Seule la ligne du haut sert : on la descend au milieu.
        let texte_zone = texte_zone.translate(vec2(0.0, 9.0));
        deux_lignes(ui, texte_zone, texte, "", theme::texte());
        if survolee && croix(ui, zone, "Oublier") {
            actions.push(Action::OublierRecherche(texte.clone()));
        } else if reponse.clicked() {
            actions.push(Action::Rechercher(texte.clone()));
        }
    }
}

/// Une ligne cliquable du popup, éclairée au survol.
fn ligne_popup(ui: &mut egui::Ui, hauteur: f32, nom: &str) -> (Rect, egui::Response) {
    let (zone, reponse) =
        ui.allocate_exact_size(vec2(ui.available_width(), hauteur), Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nom));
    if reponse.contains_pointer() || reponse.has_focus() {
        ui.painter()
            .rect_filled(zone, theme::coin(ARRONDI), theme::survol());
    }
    (zone, reponse)
}

/// La croix au bout d'une ligne.
pub fn croix(ui: &mut egui::Ui, ligne: Rect, aide: &str) -> bool {
    let centre = pos2(ligne.right() - 22.0, ligne.center().y);
    let place = Rect::from_center_size(centre, Vec2::splat(26.0));
    let mut enfant = ui.new_child(
        UiBuilder::new()
            .id_salt(("croix", ligne.top() as i32))
            .max_rect(place),
    );
    bouton(
        &mut enfant,
        Icone::Fermer,
        26.0,
        None,
        theme::discret(),
        aide,
    )
}

/// Un champ avec sa loupe, et une croix pour l'effacer. Arrondi comme les boutons du menu.
fn champ(ui: &mut egui::Ui, zone: Rect, texte: &mut String, indication: &str) -> egui::Response {
    // Creusé dans le verre plutôt que posé dessus : un fond sombre.
    let fond = theme::creux();
    vitre::poser(ui.painter(), zone, zone.height() / 2.0, fond, 0.8);
    let loupe = pos2(zone.left() + 20.0, zone.center().y);
    dessiner_icone(ui, Icone::Loupe, loupe, 7.0, theme::texte());
    let croix = if texte.is_empty() { 12.0 } else { 32.0 };
    let interieur = Rect::from_min_max(
        pos2(zone.left() + 36.0, zone.top()),
        zone.max - vec2(croix, 0.0),
    );
    // egui centre la ligne entière, accents et jambages compris : le texte paraît trop bas.
    // On centre ses majuscules, comme partout ailleurs.
    let police = FontId::proportional(14.0);
    let hauteur = ui
        .painter()
        .layout_no_wrap("H".into(), police.clone(), theme::texte())
        .size()
        .y;
    let interieur = interieur.translate(vec2(0.0, hauteur / 2.0 - milieu_majuscules(ui, &police)));
    let mut enfant = ui.new_child(UiBuilder::new().max_rect(interieur));
    let mut reponse = enfant.put(
        interieur,
        TextEdit::singleline(texte)
            .id(egui::Id::unique("champ").with(indication))
            .hint_text(indication)
            .font(police)
            .frame(Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(interieur.width()),
    );
    if !texte.is_empty() {
        let place = Rect::from_center_size(
            pos2(zone.right() - 18.0, zone.center().y),
            Vec2::splat(24.0),
        );
        let mut enfant = ui.new_child(UiBuilder::new().max_rect(place));
        if bouton(
            &mut enfant,
            Icone::Fermer,
            24.0,
            None,
            theme::discret(),
            "Effacer",
        ) {
            texte.clear();
            reponse.mark_changed();
        }
    }
    reponse
}

pub fn accueil(ui: &mut egui::Ui, etat: &Etat, donnees: &Donnees, actions: &mut Actions) {
    defilement::vertical(ui, "accueil", |ui, zone| {
        zone.show(ui, |ui| {
            if donnees.connexion == Connexion::Connecte
                && !donnees.bibliotheque_prete
                && donnees.playlists.is_empty()
            {
                rangee_de_cartes(ui, "Tes playlists", "", 6, |ui, _, cote| {
                    fenetre::carte_squelette(ui, cote);
                });
            } else if donnees.connexion == Connexion::Connecte {
                collections(
                    ui,
                    "Tes playlists",
                    &donnees.playlists,
                    Page::Playlist,
                    donnees,
                    actions,
                );
            } else {
                ui.horizontal(|ui| {
                    ui.label(
                        "Connecte ton compte pour retrouver tes playlists et tes titres aimés.",
                    );
                    if bouton_texte(ui, "Connecter", true) {
                        actions.push(Action::Ouvrir(Page::Compte));
                    }
                });
                ui.add_space(18.0);
            }

            let recents = sans_doublon(&etat.historique, |m| &m.uri);
            morceaux_en_cartes(
                ui,
                "Écoutés récemment",
                "Les morceaux passés s'afficheront ici.",
                &recents,
                |m| (&m.titre, &m.uri),
                |reponse, m, actions| menus::morceau(reponse, m, None, donnees, actions),
                actions,
            );

            if donnees.albums.is_empty() {
                let tous: Vec<Morceau> = etat
                    .morceau
                    .iter()
                    .chain(&etat.file)
                    .chain(&etat.historique)
                    .filter(|m| !m.album.is_empty())
                    .cloned()
                    .collect();
                let albums = sans_doublon(&tous, |m| &m.album_uri);
                morceaux_en_cartes(
                    ui,
                    "Albums du moment",
                    "Aucun album pour l'instant.",
                    &albums,
                    |m| (&m.album, &m.album_uri),
                    |reponse, m, actions| {
                        if let Some(album) = menus::album_de(m) {
                            menus::collection(reponse, &album, Page::Album, donnees, actions);
                        }
                    },
                    actions,
                );
            } else {
                collections(
                    ui,
                    "Tes albums",
                    &donnees.albums,
                    Page::Album,
                    donnees,
                    actions,
                );
            }
            ui.add_space(defilement::marge_basse(ui));
        })
    });
}

/// Rangée de cartes : un clic lance directement l'URI.
fn morceaux_en_cartes<'a>(
    ui: &mut egui::Ui,
    nom: &str,
    vide: &str,
    morceaux: &[&'a Morceau],
    textes: impl Fn(&'a Morceau) -> (&'a str, &'a str),
    menu: impl Fn(&egui::Response, &Morceau, &mut Actions),
    actions: &mut Actions,
) {
    rangee_de_cartes(ui, nom, vide, morceaux.len(), |ui, i, cote| {
        let morceau = morceaux[i];
        let (haut, uri) = textes(morceau);
        let (choix, reponse) = carte(
            ui,
            cote,
            morceau.vignette.as_deref(),
            haut,
            &morceau.artistes,
        );
        menu(&reponse, morceau, actions);
        if choix != Choix::Rien && !uri.is_empty() {
            actions.push(Action::Jouer(uri.to_string()));
        }
    });
}

/// Rangée de cartes : un clic ouvre la page, le bouton rond lance la lecture.
fn collections(
    ui: &mut egui::Ui,
    nom: &str,
    liste: &[Collection],
    page: impl Fn(Collection) -> Page,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    // Au-delà, la page dédiée ou la colonne de gauche sont plus pratiques.
    let liste = &liste[..liste.len().min(20)];
    rangee_de_cartes(
        ui,
        nom,
        "Rien ici pour l'instant.",
        liste.len(),
        |ui, i, cote| {
            carte_collection(ui, cote, &liste[i], &page, donnees, actions);
        },
    );
}

fn carte_collection(
    ui: &mut egui::Ui,
    cote: f32,
    collection: &Collection,
    page: impl Fn(Collection) -> Page,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let image = collection.image.as_deref();
    let (choix, reponse) = carte(ui, cote, image, &collection.nom, &collection.detail);
    match choix {
        Choix::Ouvrir => actions.push(Action::Ouvrir(page(collection.clone()))),
        Choix::Lire => actions.push(menus::lire(&page(collection.clone()), &collection.uri)),
        Choix::Rien => {}
    }
    menus::collection(&reponse, collection, page, donnees, actions);
}
fn rangee_de_cartes(
    ui: &mut egui::Ui,
    nom: &str,
    vide: &str,
    nombre: usize,
    mut dessiner: impl FnMut(&mut egui::Ui, usize, f32),
) {
    let ligne_titre = ui.label(RichText::new(nom).font(titre(20.0))).rect;
    ui.add_space(8.0);
    if nombre == 0 {
        ui.label(RichText::new(vide).color(theme::discret()));
    } else {
        let (_, cote) = grille(ui.available_width());
        defilement::horizontal(ui, nom, ligne_titre, cote + ESPACE_CARTES, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = ESPACE_CARTES;
                (0..nombre).for_each(|i| dessiner(ui, i, cote));
            });
        });
    }
    ui.add_space(20.0);
}

pub fn albums(ui: &mut egui::Ui, donnees: &Donnees, actions: &mut Actions) {
    ui.label(RichText::new("Albums").font(titre(28.0)));
    ui.label(
        RichText::new(format!("{} enregistrés", donnees.albums.len())).color(theme::discret()),
    );
    ui.add_space(12.0);
    defilement::vertical(ui, "albums", |ui, zone| {
        let (par_ligne, cote) = grille(ui.available_width());
        let lignes = donnees.albums.len().div_ceil(par_ligne);
        defilement::rangees(ui, zone, cote + 64.0, lignes, |ui, visibles| {
            for n in visibles {
                let debut = n * par_ligne;
                let fin = (debut + par_ligne).min(donnees.albums.len());
                ligne_de_cartes(
                    ui,
                    cote,
                    &donnees.albums[debut..fin],
                    Page::Album,
                    donnees,
                    actions,
                );
            }
        })
    });
}

const ESPACE_CARTES: f32 = 22.0;

/// Nombre de cartes par ligne, et leur côté : elles remplissent la largeur, sans être coupées.
fn grille(largeur: f32) -> (usize, f32) {
    let nombre = (((largeur + ESPACE_CARTES) / (136.0 + ESPACE_CARTES)) as usize).max(1);
    let cote = (largeur + ESPACE_CARTES) / nombre as f32 - ESPACE_CARTES;
    (nombre, cote.floor())
}

fn ligne_de_cartes(
    ui: &mut egui::Ui,
    cote: f32,
    liste: &[Collection],
    page: impl Fn(Collection) -> Page,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ESPACE_CARTES;
        for collection in liste {
            carte_collection(ui, cote, collection, &page, donnees, actions);
        }
    });
}

/// Page d'un artiste : photo, titres, albums et singles.
pub fn artiste(
    ui: &mut egui::Ui,
    artiste: &Collection,
    etat: &Etat,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let vide = Default::default();
    let fiche = donnees.artistes.get(&artiste.id).unwrap_or(&vide);
    defilement::vertical(ui, &artiste.uri, |ui, zone| {
        zone.show(ui, |ui| {
            banniere(ui, artiste, fiche, donnees, actions);
            ui.add_space(22.0);

            if let Some(erreur) = &fiche.erreur {
                ui.label(RichText::new(format!("Page indisponible : {erreur}.")).color(accent()));
                if bouton_texte(ui, "Réessayer", true) {
                    actions.push(Action::Ouvrir(Page::Artiste(artiste.clone())));
                }
                return;
            }
            ui.label(RichText::new("Titres").font(titre(20.0)));
            ui.add_space(6.0);
            if fiche.chargement {
                fenetre::lignes_squelettes(ui, 6);
                return;
            }
            if fiche.morceaux.is_empty() {
                ui.label(RichText::new("Aucun titre trouvé.").color(theme::discret()));
            }
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, morceau) in fiche.morceaux.iter().enumerate() {
                    let image = morceau.vignette.as_deref();
                    if rangee(ui, i, morceau, image, None, true, etat, donnees, actions) {
                        actions.push(suite(&fiche.morceaux[i..]));
                    }
                }
            });
            ui.add_space(24.0);
            similaires(ui, artiste, donnees, actions);
            a_propos(ui, artiste, donnees);
            ui.add_space(defilement::marge_basse(ui));
        })
    });
}

/// Grande bannière : la photo se fond dans sa propre version floue.
fn banniere(
    ui: &mut egui::Ui,
    artiste: &Collection,
    fiche: &FicheArtiste,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    // Plus la page est large, plus la bannière est haute.
    let largeur = ui.available_width();
    let hauteur = (largeur * 0.29).clamp(230.0, 310.0);
    let photo_large = (hauteur * 1.5).min((largeur - 300.0).max(largeur * 0.42));
    let (zone, _) = ui.allocate_exact_size(vec2(largeur, hauteur), Sense::hover());
    let arrondi = CornerRadius::same(theme::coin(14));
    ui.painter().rect_filled(zone, arrondi, theme::rail());
    if let Some(url) = fiche.image.as_deref().or(artiste.image.as_deref()) {
        if let Some((flou, _)) = images::obtenir_floue(ui.ctx(), url) {
            let bande = Rect::from_min_max(pos2(0.0, 0.3), pos2(1.0, 0.7));
            ui.painter().add(
                RectShape::filled(zone, arrondi, Color32::from_white_alpha(230))
                    .with_texture(flou, bande),
            );
            if theme::aero() {
                // Le nom s'écrit en foncé : l'image derrière lui doit rester pâle.
                ui.painter()
                    .rect_filled(zone, arrondi, Color32::from_white_alpha(165));
            }
        }
        if let images::Etat::Prete(photo) = images::obtenir(ui.ctx(), url, photo_large) {
            let cadre = zone.with_min_x(zone.right() - photo_large);
            fondre(ui.painter(), cadre, photo);
        }
    }

    // Les textes et les boutons font environ 150 points : centrés en hauteur.
    let texte = Rect::from_min_max(
        zone.min + vec2(26.0, (hauteur - 150.0) / 2.0),
        zone.max - vec2(photo_large * 0.8, 20.0),
    );
    let mut ui = ui.new_child(UiBuilder::new().max_rect(texte));
    ui.label(RichText::new("Artiste").size(13.0));
    ui.add(
        Label::new(RichText::new(&artiste.nom).font(titre(if largeur < 480.0 {
            26.0
        } else {
            36.0
        })))
        .truncate(),
    );
    let detail = donnees
        .infos
        .get(&artiste.id)
        .map(chiffres)
        .unwrap_or_default();
    ui.label(RichText::new(detail).size(13.0));
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if bouton_texte(ui, "Lire", true) {
            actions.push(Action::JouerTout(artiste.uri.clone()));
        }
        ui.add_space(4.0);
        bouton_suivre(ui, artiste, donnees, actions);
    });
}

/// « 1,2 M d'auditeurs · 48 M d'écoutes · 892 k fans »
fn chiffres(infos: &Infos) -> String {
    let parties = [
        (infos.auditeurs, "auditeurs"),
        (infos.ecoutes, "écoutes sur ListenBrainz"),
        (infos.fans, "fans sur Deezer"),
    ];
    let parties: Vec<String> = parties
        .into_iter()
        .filter_map(|(nombre, nom)| Some(format!("{} {nom}", infos::abreger(nombre?))))
        .collect();
    parties.join("  ·  ")
}

/// Artistes proches. Deezer n'en donne que le nom : Spotify les retrouve au moment du clic.
fn similaires(ui: &mut egui::Ui, artiste: &Collection, donnees: &Donnees, actions: &mut Actions) {
    let Some(infos) = donnees.infos.get(&artiste.id) else {
        return;
    };
    const NOM: &str = "Artistes similaires";
    let Some(liste) = &infos.similaires else {
        let (nombre, _) = grille(ui.available_width());
        rangee_de_cartes(ui, NOM, "", nombre, |ui, _, cote| {
            fenetre::carte_squelette(ui, cote);
        });
        return;
    };
    if liste.is_empty() {
        return;
    }
    rangee_de_cartes(ui, NOM, "", liste.len(), |ui, i, cote| {
        let proche = &liste[i];
        let (choix, _) = carte(
            ui,
            cote,
            proche.image.as_deref(),
            &proche.nom,
            &proche.detail,
        );
        if choix != Choix::Rien {
            let lire = choix == Choix::Lire;
            actions.push(Action::ArtisteNomme(proche.nom.clone(), lire));
        }
    });
}

/// Biographie, et d'où viennent les chiffres.
fn a_propos(ui: &mut egui::Ui, artiste: &Collection, donnees: &Donnees) {
    let Some(infos) = donnees.infos.get(&artiste.id) else {
        return;
    };
    ui.label(RichText::new("À propos").font(titre(20.0)));
    ui.add_space(8.0);
    if infos.chargement {
        for largeur in [0.95, 0.9, 0.6] {
            let taille = vec2(ui.available_width() * largeur, 11.0);
            let (zone, _) = ui.allocate_exact_size(taille, Sense::hover());
            squelette(ui, zone, 5);
            ui.add_space(6.0);
        }
        return;
    }
    match &infos.bio {
        Some(bio) => {
            let id = egui::Id::unique("biographie ouverte").with(&artiste.id);
            let mut ouverte = ui.data(|d| d.get_temp(id)).unwrap_or(false);
            // Quatre lignes d'abord, le reste à la demande.
            let mut texte = egui::text::LayoutJob::simple(
                bio.texte.clone(),
                FontId::proportional(14.0),
                theme::discret(),
                ui.available_width(),
            );
            if !ouverte {
                texte.wrap.max_rows = 4;
            }
            let galerie = ui.painter().layout_job(texte);
            let coupee = galerie.elided;
            ui.label(galerie);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if (coupee || ouverte)
                    && bouton_texte(ui, if ouverte { "Réduire" } else { "Lire la suite" }, false)
                {
                    ouverte = !ouverte;
                    ui.data_mut(|d| d.insert_temp(id, ouverte));
                }
                let source = RichText::new(format!("Source : {}", bio.source)).size(12.0);
                ui.hyperlink_to(source.color(theme::discret()), &bio.lien);
            });
        }
        None => {
            ui.label(RichText::new("Pas de biographie pour cet artiste.").color(theme::discret()));
        }
    }
    ui.add_space(8.0);
    if infos.ecoutes.is_some() {
        let texte = "Écoutes : celles des utilisateurs de ListenBrainz, bien moins nombreux que ceux de Spotify.";
        let texte = RichText::new(texte).size(12.0).color(theme::discret());
        ui.hyperlink_to(texte, "https://listenbrainz.org");
    }
}

/// Photo dont le bord gauche s'efface progressivement.
fn fondre(dessin: &egui::Painter, cadre: Rect, photo: egui::TextureId) {
    const PART: f32 = 0.32;
    const PAS: u32 = 12;
    let limite = cadre.left() + cadre.width() * PART;
    // La photo est carrée et le cadre plus large : on coupe surtout le bas, jamais les têtes.
    let visible = (cadre.height() / cadre.width()).min(1.0);
    let haut = (1.0 - visible) * 0.3;
    // Cadre plus haut que large, dans une petite fenêtre : on coupe les côtés, sans étirer.
    let large = (cadre.width() / cadre.height()).min(1.0);
    let u_de = |part: f32| (1.0 - large) / 2.0 + part * large;
    let mut bord = egui::Mesh::with_texture(photo);
    let mut colonne = |x: f32, opacite: f32| {
        let u = u_de((x - cadre.left()) / cadre.width());
        for (y, v) in [(cadre.top(), haut), (cadre.bottom(), haut + visible)] {
            bord.vertices.push(egui::epaint::Vertex {
                pos: pos2(x, y),
                uv: pos2(u, v),
                color: Color32::WHITE.gamma_multiply(opacite),
            });
        }
    };
    for i in 0..=PAS {
        let t = i as f32 / PAS as f32;
        // Douce au début et à la fin : aucun bord visible.
        colonne(
            egui::lerp(cadre.left()..=limite, t),
            t * t * (3.0 - 2.0 * t),
        );
    }
    // Dépasse un peu sur l'autre partie, pour cacher la jointure.
    colonne(limite + 3.0, 1.0);
    for i in 0..(PAS + 1) * 2 {
        bord.add_triangle(i, i + 1, i + 2);
    }
    let coins = CornerRadius {
        ne: theme::coin(14),
        se: theme::coin(14),
        ..CornerRadius::ZERO
    };
    let uv = Rect::from_min_max(pos2(u_de(PART), haut), pos2(u_de(1.0), haut + visible));
    dessin.add(
        RectShape::filled(cadre.with_min_x(limite), coins, Color32::WHITE).with_texture(photo, uv),
    );
    dessin.add(bord);
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filtre {
    #[default]
    Tout,
    Albums,
    Singles,
}

/// Colonne de droite sur la page d'un artiste.
pub fn discographie(
    ui: &mut egui::Ui,
    artiste: &Collection,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    ui.label(RichText::new("Discographie").font(titre(20.0)));
    ui.add_space(10.0);
    let id = egui::Id::unique("filtre de la discographie");
    let mut filtre: Filtre = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        for (choix, nom) in [
            (Filtre::Tout, "Tout"),
            (Filtre::Albums, "Albums"),
            (Filtre::Singles, "Singles"),
        ] {
            let choisi = filtre == choix;
            let (fond, couleur) = if choisi {
                (theme::texte(), theme::inverse())
            } else {
                (theme::survol(), theme::texte())
            };
            let texte = RichText::new(nom).size(12.5).color(couleur);
            let bouton = egui::Button::new(texte)
                .fill(fond)
                .corner_radius(CornerRadius::same(theme::coin(13)))
                .min_size(vec2(56.0, 26.0));
            let reponse = ui.add(bouton);
            vitre::poser(ui.painter(), reponse.rect, 13.0, Color32::TRANSPARENT, 0.8);
            if reponse.clicked() {
                filtre = choix;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, filtre));
    ui.add_space(12.0);

    let Some(fiche) = donnees.artistes.get(&artiste.id).filter(|f| !f.chargement) else {
        fenetre::lignes_squelettes(ui, 6);
        return;
    };
    let albums: Vec<&Collection> = fiche
        .albums
        .iter()
        .filter(|a| match filtre {
            Filtre::Tout => true,
            Filtre::Albums => !a.single,
            Filtre::Singles => a.single,
        })
        .collect();
    if let Some(erreur) = &fiche.erreur_albums {
        let texte = if fiche.albums.is_empty() {
            format!("Discographie indisponible : {erreur}.")
        } else {
            "Liste incomplète pour l'instant : Spotify limite cette demande.".to_string()
        };
        ui.label(RichText::new(texte).size(12.5).color(theme::discret()));
        ui.add_space(8.0);
        if fiche.albums.is_empty() {
            if bouton_texte(ui, "Réessayer", true) {
                actions.push(Action::Ouvrir(Page::Artiste(artiste.clone())));
            }
            return;
        }
    }
    if albums.is_empty() {
        ui.label(RichText::new("Rien dans cette catégorie.").color(theme::discret()));
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    let cle = format!("discographie {} {}", artiste.id, filtre as u8);
    defilement::vertical(ui, &cle, |ui, zone| {
        defilement::rangees(ui, zone, 64.0, albums.len(), |ui, visibles| {
            for album in &albums[visibles] {
                let image = album.image.as_deref();
                let reponse = ligne_haute(ui, 64.0, image, &album.nom, &album.detail);
                if reponse.clicked() {
                    actions.push(Action::Ouvrir(Page::Album((*album).clone())));
                }
                menus::collection(&reponse, album, Page::Album, donnees, actions);
            }
        })
    });
}

/// La discographie dans la colonne réduite : les pochettes seulement.
pub fn discographie_reduite(
    ui: &mut egui::Ui,
    artiste: &Collection,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let Some(fiche) = donnees.artistes.get(&artiste.id) else {
        return;
    };
    defiler_reduite(ui, &format!("discographie réduite {}", artiste.id), |ui| {
        for album in &fiche.albums {
            let (place, reponse) = case_reduite(ui, &album.nom, false);
            if !ui.is_rect_visible(place) {
                continue;
            }
            peindre_pochette(ui, album.image.as_deref(), place, 6);
            if reponse.clicked() {
                actions.push(Action::Ouvrir(Page::Album(album.clone())));
            }
            menus::collection(&reponse, album, Page::Album, donnees, actions);
        }
    });
}

fn bouton_suivre(
    ui: &mut egui::Ui,
    artiste: &Collection,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    if !donnees.peut_modifier {
        // Sans la nouvelle autorisation, Spotify refuserait.
        if bouton_texte(ui, "Autoriser le suivi d'artistes", false) {
            actions.push(Action::Connecter);
        }
        return;
    }
    let suivi = donnees.aimes.get(&artiste.uri).copied().unwrap_or(false);
    if bouton_texte(ui, if suivi { "Suivi" } else { "Suivre" }, false) {
        actions.push(Action::Aimer(Objet::Artiste(artiste.clone()), !suivi));
    }
}

/// Page d'une liste de morceaux : titres aimés, playlist ou album.
pub fn liste(
    ui: &mut egui::Ui,
    source: Source,
    collection: Option<&Collection>,
    etat: &Etat,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let debut_actions = actions.len();
    let vide = Default::default();
    let liste = donnees.listes.get(&source).unwrap_or(&vide);
    let est_album = matches!(source, Source::Album(_));

    if let Some(erreur) = &liste.erreur {
        ui.label(RichText::new(format!("Contenu indisponible : {erreur}.")).color(accent()));
        if collection.is_some() {
            ui.label("Tu peux quand même lancer la lecture avec le bouton ci-dessous.");
        }
        if bouton_texte(ui, "Réessayer", true) {
            actions.push(Action::Reessayer(source.clone()));
        }
        ui.add_space(12.0);
    }

    // Une clé par liste : chacune garde sa position, sa recherche et son tri.
    let cle = format!("{source:?}");
    let id_selection = egui::Id::unique("sélection").with(&cle);
    let mut selection: Selection = ui.data(|d| d.get_temp(id_selection)).unwrap_or_default();
    let choisis = selection.visibles(
        ui.ctx(),
        id_selection.with("résultat"),
        &liste.morceaux,
        &donnees.aimes,
    );

    /// Espace avant le premier titre.
    const ESPACE: f32 = 8.0;
    let page = ui.available_rect_before_wrap();
    // La carte dépasse autant que le survol des lignes : son contenu reste aligné sur elles.
    let droite = page.right() - defilement::gouttiere(ui, &cle) + 12.0;
    // Dans une page étroite, la recherche et le tri passent sous le reste.
    let etroite = droite - page.left() < 660.0;
    let entete = if etroite { 184.0 } else { 136.0 };
    let carte = Rect::from_min_max(
        page.min - vec2(12.0, 0.0),
        pos2(droite, page.top() + entete),
    );
    let total = liste.morceaux.len();
    let nombre = choisis.as_ref().map_or(total, |c| c.len());
    let mut dernier_visible = 0;
    // Les titres passent sous l'en-tête : la souris ne doit pas les allumer là.
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("en-tête"), carte));
    if nombre == 0 {
        ui.add_space(entete + ESPACE + 6.0);
        if liste.complete() {
            let texte = if total == 0 {
                "Aucun titre ici."
            } else {
                "Aucun titre ne correspond."
            };
            ui.label(RichText::new(texte).color(theme::discret()));
        } else if liste.erreur.is_none() {
            ui.spacing_mut().item_spacing.y = 2.0;
            fenetre::lignes_squelettes(ui, 7);
        }
    } else {
        ui.spacing_mut().item_spacing.y = 0.0;
        let playlist = collection.filter(|_| matches!(source, Source::Playlist(_)));
        let haut = entete + ESPACE;
        defilement::vertical_avec(ui, &cle, haut, None, |ui, zone| {
            defilement::rangees_sous(ui, zone, HAUTEUR_RANGEE, nombre, haut, |ui, visibles| {
                dernier_visible = visibles.end;
                for rang in visibles {
                    let i = choisis.as_ref().map_or(rang, |c| c[rang]);
                    let morceau = &liste.morceaux[i];
                    // Les titres d'un album n'ont pas d'image propre : on prend celle de l'album.
                    let image = morceau.vignette.as_deref().or(collection
                        .filter(|_| est_album)
                        .and_then(|c| c.image.as_deref()));
                    if rangee(
                        ui, i, morceau, image, playlist, est_album, etat, donnees, actions,
                    ) {
                        actions.push(match (collection, &choisis) {
                            // Triée ou filtrée : on suit l'ordre affiché.
                            (_, Some(c)) => suite(c[rang..].iter().map(|i| &liste.morceaux[*i])),
                            (Some(c), None) => Action::JouerDans {
                                contexte: c.uri.clone(),
                                depart: morceau.uri.clone(),
                            },
                            (None, None) => suite(&liste.morceaux[i..]),
                        });
                    }
                }
            })
        });
    }

    // Seulement pour cette liste : ailleurs, rien ne couvre les titres.
    ui.data_mut(|d| d.remove::<Rect>(egui::Id::unique("en-tête")));

    // En dernier, par-dessus les titres : ils se voient flous au travers.
    let id = egui::Id::unique("fond de l'en-tête");
    ui.interact(carte, id, Sense::click());
    // L'ombre et les reflets débordent un peu de la page.
    let dessin = ui.painter().with_clip_rect(ui.clip_rect().expand(20.0));
    flou::poser(&dessin, carte, flou::Verre::entete(24.0));
    let mut dedans = ui.new_child(UiBuilder::new().max_rect(carte.shrink(12.0)));
    let choisis = choisis.as_ref().map(|c| c.as_slice());
    entete_liste(
        &mut dedans,
        liste,
        choisis,
        est_album,
        collection,
        donnees,
        actions,
    );
    if total > 1 {
        let bas = carte.shrink2(vec2(14.0, 14.0));
        let mut outils = bas.with_min_y(bas.bottom() - 38.0);
        if !etroite {
            outils = outils.with_min_x(outils.right() - 390.0);
        }
        let avec_aimes = source != Source::Aimes && donnees.connexion == Connexion::Connecte;
        let avant = selection.clone();
        outils_liste(ui, outils, &mut selection, avec_aimes);
        if selection != avant {
            ui.data_mut(|d| d.insert_temp(id_selection, selection.clone()));
            ui.ctx().request_repaint();
        }
    }

    // Pour montrer plus tard que ce sont les titres aimés qui passent.
    if source == Source::Aimes {
        for action in &mut actions[debut_actions..] {
            if let Action::JouerSuite(uris) = action {
                *action = Action::JouerAimes(std::mem::take(uris));
            }
        }
    }

    // Charge la suite quand on approche de la fin. Chercher ou trier demande toute la liste.
    if (selection.active() || dernier_visible + 10 >= nombre)
        && !liste.complete()
        && !liste.chargement
        && liste.erreur.is_none()
    {
        actions.push(Action::Charger(source));
    }
}

/// Recherche, tri et filtre d'une liste, de gauche à droite.
fn outils_liste(ui: &mut egui::Ui, zone: Rect, selection: &mut Selection, avec_aimes: bool) {
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt("outils de la liste")
            .max_rect(zone)
            .layout(Layout::right_to_left(Align::Center)),
    );
    ui.spacing_mut().item_spacing.x = 8.0;
    if avec_aimes {
        let (couleur, aide) = if selection.aimes {
            (accent(), "Montrer tous les titres")
        } else {
            (theme::discret(), "Seulement les titres aimés")
        };
        if bouton(
            &mut ui,
            Icone::Coeur(selection.aimes),
            34.0,
            None,
            couleur,
            aide,
        ) {
            selection.aimes = !selection.aimes;
        }
    }
    let trie = selection.tri != Tri::Origine;
    let nom = if trie {
        selection.nom_du_tri()
    } else {
        "Trier"
    };
    let reponse = bouton_texte_reponse(&mut ui, nom, trie);
    let menu = egui::Popup::menu(&reponse).style(flou::style_menu);
    // Sous la carte de l'en-tête, pas à cheval sur son bord.
    menu.gap(24.0).show(|ui| {
        flou::sous_menu(ui);
        ui.set_width(180.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (tri, nom) in TRIS {
            if menus::entree(ui, Icone::Coche(tri == selection.tri), nom) {
                selection.tri = tri;
            }
        }
    });
    let reste = ui.available_rect_before_wrap();
    let place = Rect::from_center_size(reste.center(), vec2(reste.width(), 36.0));
    champ(&mut ui, place, &mut selection.texte, "Chercher ici…");
}

/// Image, nom, nombre de titres et bouton lecture. `choisis` : titres montrés, si on a trié.
fn entete_liste(
    ui: &mut egui::Ui,
    liste: &Liste,
    choisis: Option<&[usize]>,
    est_album: bool,
    collection: Option<&Collection>,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    // En-tête : image, nom, bouton lecture.
    ui.horizontal(|ui| {
        let (zone, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
        match collection {
            Some(c) => peindre_pochette(ui, c.image.as_deref(), zone, 12),
            None => {
                vitre::poser(ui.painter(), zone, 16.0, accent(), 1.3);
                dessiner_icone(ui, Icone::Coeur(true), zone.center(), 26.0, sur_accent());
            }
        }
        ui.add_space(10.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            let nom = collection.map_or("Titres aimés", |c| &c.nom);
            ui.add(Label::new(RichText::new(nom).font(titre(28.0))).truncate());
            let mut detail = match liste.total {
                Some(1) => "1 titre".to_string(),
                Some(n) => format!("{n} titres"),
                None => String::new(),
            };
            if let Some(choisis) = choisis {
                detail = format!("{} sur {detail}", choisis.len());
                if !liste.complete() && liste.erreur.is_none() {
                    detail = format!("{detail} · {} déjà lus…", liste.morceaux.len());
                }
            }
            match collection.filter(|_| est_album) {
                Some(album) if !album.liens_artistes.is_empty() => {
                    artistes_cliquables(ui, &album.liens_artistes, "", 1, actions);
                }
                Some(album) => detail = format!("{}  {detail}", album.detail),
                None => {}
            }
            ui.label(RichText::new(detail).color(theme::discret()));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let vert = Some(accent());
                if bouton(ui, Icone::Lecture, 40.0, vert, sur_accent(), "Tout lire") {
                    actions.push(match (collection, choisis) {
                        (_, Some(c)) => suite(c.iter().map(|i| &liste.morceaux[*i])),
                        (Some(c), None) => Action::Jouer(c.uri.clone()),
                        (None, None) => suite(&liste.morceaux),
                    });
                }
                let aide = "Lire en aléatoire";
                if bouton(
                    ui,
                    Icone::Aleatoire,
                    36.0,
                    Some(theme::survol()),
                    theme::texte(),
                    aide,
                ) {
                    let mut uris: Vec<String> = match (collection, choisis) {
                        (_, Some(c)) => c.iter().map(|i| liste.morceaux[*i].uri.clone()).collect(),
                        (Some(_), None) => Vec::new(),
                        // Tous les titres aimés, même ceux pas encore affichés.
                        (None, None) => donnees.titres_aimes().into_iter().collect(),
                    };
                    filtres::melanger(&mut uris);
                    actions.push(match (collection, choisis) {
                        // Spotify mélange lui-même toute la playlist.
                        (Some(c), None) => Action::JouerAleatoire(c.uri.clone()),
                        _ => suite_uris(uris.iter()),
                    });
                }
                if let (true, Some(album)) = (est_album, collection) {
                    let aime = donnees.aimes.get(&album.uri).copied().unwrap_or(false);
                    if coeur(ui, aime) {
                        actions.push(Action::Aimer(Objet::Album(album.clone()), !aime));
                    }
                }
                if let Some(playlist) = collection.filter(|c| donnees.suivie(c)) {
                    let aide = if donnees.a_moi(playlist) {
                        "Supprimer la playlist"
                    } else {
                        "Retirer de tes playlists"
                    };
                    if bouton(ui, Icone::Corbeille, 34.0, None, theme::discret(), aide) {
                        actions.push(Action::DemanderSuppression(playlist.clone()));
                    }
                }
            });
        });
    });
}

/// Ces morceaux l'un après l'autre (100 au plus).
fn suite<'a>(morceaux: impl IntoIterator<Item = &'a Morceau>) -> Action {
    suite_uris(morceaux.into_iter().map(|m| &m.uri))
}

fn suite_uris<'a>(uris: impl Iterator<Item = &'a String>) -> Action {
    Action::JouerSuite(
        uris.filter(|uri| uri.starts_with("spotify:track:"))
            .take(100)
            .cloned()
            .collect(),
    )
}

const HAUTEUR_RANGEE: f32 = 60.0;

/// Une ligne de morceau : numéro, titre, album, durée, cœur et menu. Renvoie vrai si on veut le lire.
#[allow(clippy::too_many_arguments)]
fn rangee(
    ui: &mut egui::Ui,
    numero: usize,
    morceau: &Morceau,
    image: Option<&str>,
    playlist: Option<&Collection>,
    // Comptées seulement sur les pages d'artistes et d'albums.
    avec_ecoutes: bool,
    etat: &Etat,
    donnees: &Donnees,
    actions: &mut Actions,
) -> bool {
    let en_cours = etat.morceau.as_ref().is_some_and(|m| m.uri == morceau.uri);
    let taille = vec2(ui.available_width(), HAUTEUR_RANGEE);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &morceau.titre));
    // `contains_pointer` reste vrai quand la souris est sur un bouton de la ligne.
    let id_options = reponse.id.with("options");
    let options_ouvertes: bool = ui.data(|d| d.get_temp(id_options)).unwrap_or(false);
    let couverte = ui.data(|d| d.get_temp::<Rect>(egui::Id::unique("en-tête")));
    let souris = ui.input(|i| i.pointer.hover_pos());
    let cachee = couverte.zip(souris).is_some_and(|(r, s)| r.contains(s));
    // Et la ligne reste allumée tant que son menu est ouvert.
    if (reponse.contains_pointer() && !cachee)
        || reponse.has_focus()
        || reponse.context_menu_opened()
        || options_ouvertes
    {
        // Un peu moins haut que la ligne, pour ne pas toucher les traits.
        survol(ui, zone.shrink2(vec2(0.0, 2.5)), RETRAIT, RETRAIT);
    }
    ui.painter()
        .hline(zone.x_range(), zone.bottom(), Stroke::new(1.0, filet()));

    let milieu = zone.center().y;
    let place = pos2(zone.left() + 12.0, milieu);
    if en_cours && reglages::actuels().mini_spectre {
        // Le titre qu'on écoute : ses petites barres remplacent son numéro.
        let barres = Rect::from_center_size(place, Vec2::splat(16.0));
        let niveaux = ondes::actuels();
        ondes::mini(
            ui,
            barres,
            (!reglages::leger()).then_some(&niveaux),
            accent(),
        );
    } else {
        ui.painter().text(
            place,
            Align2::CENTER_CENTER,
            numero + 1,
            FontId::proportional(13.0),
            if en_cours { accent() } else { theme::discret() },
        );
    }
    let pochette = Rect::from_center_size(pos2(zone.left() + 55.0, milieu), Vec2::splat(42.0));
    peindre_pochette(ui, image, pochette, 7);

    // L'album prend une colonne à part quand il y a la place.
    const ACTIONS: f32 = 140.0;
    const ECOUTES: f32 = 64.0;
    let debut = pochette.right() + 14.0;
    let actions_a = zone.right() - ACTIONS;
    let fin = if avec_ecoutes {
        if let Some(ecoutes) = donnees.ecoutes.get(&morceau.uri) {
            ui.painter().text(
                pos2(actions_a + 2.0, milieu),
                Align2::RIGHT_CENTER,
                infos::abreger(*ecoutes),
                FontId::proportional(13.0),
                theme::discret(),
            );
        }
        actions_a - ECOUTES
    } else {
        actions_a
    };
    // La date d'ajout a sa colonne ; s'il manque de la place, elle passe sous l'album.
    const DATE: f32 = 104.0;
    let date = stockage::date_lisible(&morceau.ajoute);
    let avec_album = !morceau.album.is_empty();
    let colonne_date = date.is_some()
        && (fin - debut > 330.0 + DATE || (!avec_album && fin - debut > 150.0 + DATE));
    let fin = if colonne_date { fin - DATE } else { fin };
    let large = fin - debut > 330.0 && avec_album;
    let coupure = if large {
        debut + (fin - debut) * 0.6
    } else {
        fin
    };
    let colonne = |gauche: f32, droite: f32| {
        Rect::from_min_max(pos2(gauche, zone.top()), pos2(droite - 12.0, zone.bottom()))
    };
    let couleur = if en_cours { accent() } else { theme::texte() };
    deux_lignes(ui, colonne(debut, coupure), &morceau.titre, "", couleur);
    let zone_artistes = colonne(debut, coupure);
    sous_titre_artistes(ui, reponse.id, zone_artistes, morceau, actions);
    if let Some(date) = date.as_deref().filter(|_| colonne_date) {
        let police = FontId::proportional(13.0);
        ecrire(
            ui,
            pos2(fin, milieu),
            Align::Min,
            date,
            police,
            theme::discret(),
        );
    }
    if let Some(date) = date.as_deref().filter(|_| large && !colonne_date) {
        let zone = colonne(coupure, fin);
        for (texte, taille, y) in [(morceau.album.as_str(), 13.0, -9.0), (date, 12.0, 10.0)] {
            let mut ligne = egui::text::LayoutJob::simple_singleline(
                texte.to_string(),
                FontId::proportional(taille),
                theme::discret(),
            );
            ligne.wrap = egui::text::TextWrapping::truncate_at_width(zone.width());
            let haut = milieu + y - milieu_majuscules(ui, &FontId::proportional(taille));
            let galerie = ui.painter().layout_job(ligne);
            ui.painter()
                .galley(pos2(zone.left(), haut), galerie, theme::discret());
        }
    } else if large {
        let mut enfant = ui.new_child(
            UiBuilder::new()
                .max_rect(colonne(coupure, fin))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let album = RichText::new(&morceau.album)
            .size(13.0)
            .color(theme::discret());
        enfant.add(Label::new(album).truncate().sense(Sense::hover()));
    }

    // Dessinés après la ligne : ces boutons reçoivent le clic en priorité.
    let mut boutons = ui.new_child(
        UiBuilder::new()
            .id_salt(("actions", numero))
            .max_rect(zone.with_min_x(actions_a))
            .layout(Layout::right_to_left(Align::Center)),
    );
    boutons.spacing_mut().item_spacing.x = 6.0;
    let ouvertes = menus::bouton_morceau(&mut boutons, morceau, playlist, donnees, actions);
    if ouvertes != options_ouvertes {
        boutons.data_mut(|d| d.insert_temp(id_options, ouvertes));
    }
    if donnees.connexion == Connexion::Connecte {
        let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
        if coeur(&mut boutons, aime) {
            actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
        }
    }
    let duree = RichText::new(minutes(morceau.duree_ms)).size(13.0);
    boutons.label(duree.color(theme::discret()));

    menus::morceau(&reponse, morceau, playlist, donnees, actions);
    reponse.clicked() && !morceau.uri.is_empty()
}

pub fn recherche(ui: &mut egui::Ui, etat: &Etat, donnees: &Donnees, actions: &mut Actions) {
    if donnees.connexion != Connexion::Connecte {
        ui.label("La recherche a besoin de ton compte Spotify.");
        if bouton_texte(ui, "Connecter", true) {
            actions.push(Action::Ouvrir(Page::Compte));
        }
        return;
    }
    let r = &donnees.recherche;
    if let Some(erreur) = &r.erreur {
        ui.label(RichText::new(format!("Recherche impossible : {erreur}.")).color(accent()));
        return;
    }
    if r.chargement {
        fenetre::lignes_squelettes(ui, 8);
        return;
    }
    if r.texte.is_empty() {
        ui.label(RichText::new("Tape au moins deux lettres.").color(theme::discret()));
        return;
    }
    if r.morceaux.is_empty()
        && r.artistes.is_empty()
        && r.albums.is_empty()
        && r.playlists.is_empty()
    {
        ui.label(format!("Aucun résultat pour « {} ».", r.texte));
        return;
    }
    let debut = actions.len();
    defilement::vertical(ui, "recherche", |ui, zone| {
        zone.show(ui, |ui| {
            ui.label(RichText::new("Titres").font(titre(20.0)));
            ui.add_space(6.0);
            for (i, morceau) in r.morceaux.iter().enumerate() {
                let image = morceau.vignette.as_deref();
                if rangee(ui, i, morceau, image, None, false, etat, donnees, actions) {
                    actions.push(Action::Jouer(morceau.uri.clone()));
                }
            }
            ui.add_space(20.0);
            collections(
                ui,
                "Artistes trouvés",
                &r.artistes,
                Page::Artiste,
                donnees,
                actions,
            );
            collections(
                ui,
                "Albums trouvés",
                &r.albums,
                Page::Album,
                donnees,
                actions,
            );
            collections(
                ui,
                "Playlists trouvées",
                &r.playlists,
                Page::Playlist,
                donnees,
                actions,
            );
            ui.add_space(defilement::marge_basse(ui));
        })
    });
    // Un clic ou le menu « Lire » : ce titre rejoint ceux joués depuis la recherche.
    for action in &mut actions[debut..] {
        if let Action::Jouer(uri) = action
            && let Some(morceau) = r.morceaux.iter().find(|m| m.uri == *uri)
        {
            *action = Action::JouerTrouve(morceau.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sinon, sur la page suivante, les premiers titres ne s'allument plus sous la souris.
    #[test]
    fn l_en_tete_ne_reste_pas() {
        let ctx = egui::Context::default();
        let entree = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            ..egui::RawInput::default()
        };
        let mut sortie = ctx.run_ui(entree, |ui| {
            let (etat, donnees) = (Etat::demo(), Donnees::default());
            liste(ui, Source::Aimes, None, &etat, &donnees, &mut Vec::new());
        });
        sortie.textures_delta.clear();
        let reste = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("en-tête")));
        assert_eq!(reste, None);
    }

    #[test]
    fn le_popup_tient_dans_la_fenetre() {
        assert_eq!(partager_place(560.0, 20, 20), (5, 6));
        assert_eq!(partager_place(560.0, 0, 20), (0, 6));
        assert_eq!(partager_place(560.0, 20, 0), (5, 0));
        for place in [40, 200, 380, 500] {
            let (t, r) = partager_place(place as f32, 20, 20);
            let prise =
                2.0 * HAUTEUR_RUBRIQUE + t as f32 * HAUTEUR_TROUVE + r as f32 * HAUTEUR_RECHERCHE;
            assert!(prise <= place as f32 || (t, r) == (0, 0));
        }
    }
}

/// Un Client ID Spotify fait 32 caractères hexadécimaux.
pub fn client_id_valide(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())
}

/// Page « Mon compte » : connexion à Spotify.
pub fn compte(ui: &mut egui::Ui, donnees: &Donnees, client_id: &mut String, actions: &mut Actions) {
    ui.label(RichText::new("Mon compte").font(titre(28.0)));
    ui.add_space(12.0);
    match donnees.connexion {
        Connexion::Connecte => {
            if let Some(profil) = &donnees.profil {
                ui.horizontal(|ui| {
                    let (zone, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                    fenetre::avatar(ui, profil.image.as_deref(), zone);
                    ui.add_space(10.0);
                    ui.label(RichText::new(&profil.nom).font(titre(24.0)));
                });
                ui.add_space(10.0);
            }
            ui.label("Ton compte Spotify est connecté.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if bouton_texte(ui, "Actualiser la bibliothèque", true) {
                    actions.push(Action::Actualiser);
                }
                if bouton_texte(ui, "Se déconnecter", false) {
                    actions.push(Action::Deconnecter);
                }
                if bouton_texte(ui, "Mettre à jour Soloist", false) {
                    actions.push(Action::Reparer);
                }
            });
        }
        Connexion::EnCours => {
            ui.label("Termine la connexion dans ton navigateur, puis reviens ici.");
            ui.add_space(10.0);
            if bouton_texte(ui, "Annuler", false) {
                actions.push(Action::AnnulerConnexion);
            }
        }
        Connexion::Deconnecte => {
            ui.label("À faire une seule fois :");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("1. Ouvre ton");
                ui.hyperlink_to(
                    RichText::new("tableau de bord Spotify").color(accent()),
                    "https://developer.spotify.com/dashboard",
                );
                ui.label("et crée une application. Coche « Web API ».");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("2. Comme « Redirect URI », mets exactement :");
                ui.label(RichText::new(RETOUR).color(accent()));
                if ui.button("Copier").clicked() {
                    ui.ctx().copy_text(RETOUR.to_string());
                }
            });
            ui.label("3. Copie le « Client ID » de l'application et colle-le ici.");
            ui.label(
                RichText::new(
                    "Le « Client secret » n'est pas nécessaire : ne le colle nulle part.",
                )
                .color(theme::discret()),
            );
            ui.add_space(12.0);
            ui.add(
                TextEdit::singleline(client_id)
                    .hint_text("Client ID")
                    .desired_width(360.0)
                    .margin(Margin::symmetric(12, 8)),
            );
            ui.add_space(10.0);
            let id = client_id.trim();
            let valide = client_id_valide(id);
            ui.add_enabled_ui(valide, |ui| {
                if bouton_texte(ui, "Se connecter", true) {
                    actions.push(Action::Connecter);
                }
            });
            if !valide && !id.is_empty() {
                ui.label(RichText::new("Le Client ID fait 32 caractères.").color(theme::discret()));
            }
        }
    }
}

pub fn bouton_texte(ui: &mut egui::Ui, texte: &str, principal: bool) -> bool {
    bouton_texte_reponse(ui, texte, principal).clicked()
}

fn bouton_texte_reponse(ui: &mut egui::Ui, texte: &str, principal: bool) -> egui::Response {
    let (fond, couleur) = if principal {
        (accent(), sur_accent())
    } else {
        (theme::survol(), theme::texte())
    };
    let police = titre(14.0);
    let galerie = ui
        .painter()
        .layout_no_wrap(texte.to_string(), police.clone(), couleur);
    let taille = vec2((galerie.size().x + 28.0).max(76.0), 34.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texte));
    let rayon = zone.height() / 2.0;
    vitre::poser(ui.painter(), zone, rayon, fond, 1.0);
    if reponse.hovered() || reponse.has_focus() {
        ui.painter()
            .add(vitre::forme(zone, rayon, theme::survol(), 0.0));
    }
    ecrire(ui, zone.center(), Align::Center, texte, police, couleur);
    reponse
}
