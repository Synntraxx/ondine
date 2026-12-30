//! Ondine : une interface pour piloter Spotify Soloist.

// Pas de fenêtre de terminal pour la version installée ; elle reste avec `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aero;
mod airplay;
mod appareils;
mod barre_taches;
mod blocs;
mod compte;
mod defilement;
mod egaliseur;
mod fenetre;
mod filtres;
mod flou;
mod images;
mod infos;
mod installation;
mod maj;
mod menus;
mod mini;
mod minuteur;
mod moteur;
mod notifs;
mod nouveautes;
mod ondes;
mod pages;
mod paroles;
mod pixels;
mod plein_ecran;
mod pochette;
mod raccourcis;
mod reglages;
mod soloist;
mod sorties;
mod spectre;
mod stockage;
mod theme;
mod verre;
mod vice;
mod visibilite;
mod vitre;
mod vol;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use compte::{Collection, Compte, Connexion, Donnees, Objet, Source};
use theme::Theme;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Image, Label, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Slider,
    Stroke, UiBuilder, Vec2, pos2, vec2,
};
use fenetre::squelette;
use moteur::Moteur;
use pages::{Action, Actions, Page};
use reglages::{accent, filet, sur_accent};
use soloist::{Artiste, Client, Etat, Morceau, Repetition, maintenant_ms};
use spectre::{Niveaux, Spectre};

const NOIR: Color32 = Color32::from_rgb(0, 0, 0);

/// Rythme des animations, vers 60 images/s. En dessous de 17 ms, egui redessine aussi vite que l'écran le permet.
const IMAGE: Duration = Duration::from_millis(17);
/// Coins des boutons, des lignes survolées et du champ de recherche.
const ARRONDI: u8 = 13;
/// Coins des petites lignes et des listes à ranger.
const ARRONDI_BOUTON: u8 = 12;
const ARRONDI_MENU: f32 = 18.0;

/// Police demi-grasse, pour les titres.
fn titre(taille: f32) -> FontId {
    FontId::new(taille, FontFamily::Name("titre".into()))
}

/// Ouvrir directement la page d'un artiste : lecteur.exe spotify:artist:…
fn artiste_demande() -> Option<Collection> {
    let arguments: Vec<String> = std::env::args().collect();
    arguments.iter().enumerate().find_map(|(i, uri)| {
        Collection::artiste(&Artiste {
            // Son nom peut suivre : lecteur.exe spotify:artist:… Booba
            nom: arguments.get(i + 1).cloned().unwrap_or("Artiste".into()),
            uri: uri.clone(),
        })
    })
}

struct Ondine {
    client: Client,
    compte: Compte,
    page: Page,
    /// Pages précédentes, pour le bouton retour.
    chemin: Vec<Page>,
    /// Pages quittées avec retour, pour y revenir.
    avenir: Vec<Page>,
    plein_ecran: bool,
    /// La fenêtre était-elle agrandie avant le plein écran ?
    agrandie_avant: bool,
    /// En mini lecteur : la grande fenêtre à retrouver.
    mini: Option<mini::Avant>,
    /// Où était le mini lecteur la dernière fois.
    coin_mini: Option<Pos2>,
    /// En grande pochette : la fenêtre à retrouver.
    pochette: Option<mini::Avant>,
    /// Où était la grande pochette la dernière fois.
    coin_pochette: Option<Pos2>,
    /// Les paroles à la place du titre, en plein écran.
    paroles_plein: bool,
    fond: verre::Fond,
    /// Texte tapé, et moment de la dernière frappe s'il reste à chercher.
    recherche: String,
    frappe: Option<Instant>,
    client_id: String,
    /// Morceaux dont on a déjà demandé s'ils sont aimés.
    verifies: HashSet<String>,
    /// Valeurs des curseurs pendant qu'on les déplace.
    position_voulue: Option<u64>,
    volume: Volume,
    /// Volume à remettre quand on quitte le mode muet.
    avant_muet: Option<f32>,
    /// Dernière playlist vue en lecture.
    contexte: String,
    spectre: Spectre,
    /// Hauteurs du spectre pour cette image.
    niveaux: Niveaux,
    /// Playlist dont on demande la suppression, en attendant la réponse.
    a_supprimer: Option<Collection>,
    /// Recherches passées, la dernière en premier, et la date de celle-ci.
    recherches: Vec<String>,
    derniere_recherche: Option<Instant>,
    /// Titres lancés depuis la page de recherche, le dernier en premier.
    trouves: Vec<Morceau>,
    aimes_lances: Option<AimesLances>,
    /// « Plus tard » : la nouvelle version attendra le prochain lancement.
    maj_plus_tard: bool,
    nouveautes: nouveautes::Nouveautes,
    /// Dernier regard vers les autres appareils, et si Ondine jouait à ce moment-là.
    vu_ailleurs: (Instant, bool),
    memoire: Arc<AtomicU64>,
    mesures: Mesures,
    boutons_taches: barre_taches::Boutons,
    /// Pochettes en route vers les titres aimés ou une playlist.
    vols: Vec<vol::Vol>,
}

/// Les titres aimés lancés depuis Ondine. Spotify n'y voit qu'une suite de morceaux, sans nom :
/// c'est à nous de retenir d'où ils viennent.
struct AimesLances {
    uris: HashSet<String>,
    /// Ce qui passait juste avant : Soloist peut mettre un moment à l'oublier.
    contexte_avant: String,
}

/// Est-ce que ce sont les titres aimés qui passent ?
fn aimes_en_cours(etat: &Etat, lances: Option<&AimesLances>) -> bool {
    let Some(morceau) = &etat.morceau else {
        return false;
    };
    // Lancés depuis l'appli Spotify, ils portent ce nom-là.
    if etat.contexte.ends_with(":collection") {
        return true;
    }
    lances.is_some_and(|l| {
        let autre_playlist =
            etat.contexte.starts_with("spotify:playlist:") && etat.contexte != l.contexte_avant;
        l.uris.contains(&morceau.uri) && !autre_playlist
    })
}

/// Le volume glisse vers sa cible au lieu de sauter d'un coup.
struct Volume {
    actuel: f32,
    cible: Option<f32>,
    dernier_envoi: Instant,
}

impl Ondine {
    /// `soloist` : chemin du lecteur, ou rien en mode démo.
    fn new(
        cc: &eframe::CreationContext<'_>,
        soloist: Option<PathBuf>,
        memoire: Arc<AtomicU64>,
    ) -> Self {
        let demo = soloist.is_none();
        let ctx = cc.egui_ctx.clone();
        maj::demarrer(move || ctx.request_repaint());
        notifs::preparer(&cc.egui_ctx);
        charger_polices(&cc.egui_ctx);
        appliquer_style(&cc.egui_ctx);
        let (client, compte) = if demo {
            (Client::demo(), Compte::demo())
        } else {
            let ctx = cc.egui_ctx.clone();
            let client = Client::demarrer(move || ctx.request_repaint());
            let ctx = cc.egui_ctx.clone();
            let compte = Compte::demarrer(client.clone(), move || ctx.request_repaint());
            (client, compte)
        };
        let client_id = if demo {
            String::new()
        } else {
            compte::client_id_enregistre().unwrap_or_default()
        };
        // Pratique pour travailler sur une page précise : --demo --aimes ou --demo --artiste
        let option = |nom: &str| demo && std::env::args().any(|a| a == nom);
        // Le fond d'abord : c'est lui qui trouve la fenêtre, utile aux deux suivants.
        let fond = verre::Fond::new(cc);
        let mut nouveautes = nouveautes::Nouveautes::default();
        if option("--nouveautes") {
            nouveautes.ouvrir();
        } else if !demo {
            nouveautes = nouveautes::Nouveautes::au_lancement();
        }
        // --demo --notifs : de quoi les voir.
        if option("--notifs") {
            let haut = "Ajouté à Playlist 2";
            notifs::dire(Icone::Coche(true), haut, "Morceau d'essai");
            notifs::dire(Icone::Lien, "Lien copié", "");
        }
        let boutons_taches = barre_taches::Boutons::preparer(&client, &cc.egui_ctx);
        visibilite::surveiller(cc.egui_ctx.clone());
        minuteur::demarrer(client.clone());
        // Deux Ondine se disputeraient les touches : la démo n'y touche pas.
        if !demo {
            raccourcis::demarrer(client.clone(), cc.egui_ctx.clone());
        }
        let page = if option("--reglages") {
            Page::Reglages
        } else if option("--paroles") {
            Page::Paroles
        } else if option("--aimes") {
            client.etat.lock().unwrap().contexte = "demo:collection".into();
            Page::Aimes
        } else if option("--artiste") {
            Page::Artiste(Compte::artiste_demo())
        } else if !demo && std::env::args().any(|a| a == "--connexion") {
            // Lancée par l'assistant : on enchaîne sur la connexion à Spotify.
            if !client_id.is_empty() {
                compte.connecter(&client_id);
            }
            Page::Compte
        } else if let Some(artiste) = artiste_demande() {
            compte.charger_artiste(&artiste);
            compte.charger_infos(&artiste);
            Page::Artiste(artiste)
        } else {
            Page::Accueil
        };
        let mut ondine = Self {
            client,
            compte,
            page,
            chemin: Vec::new(),
            avenir: Vec::new(),
            // Pour travailler sur cette vue sans occuper l'écran : --demo --plein
            plein_ecran: option("--plein"),
            agrandie_avant: false,
            mini: None,
            coin_mini: None,
            pochette: None,
            coin_pochette: None,
            paroles_plein: option("--paroles"),
            fond,
            recherche: String::new(),
            frappe: None,
            client_id,
            verifies: HashSet::new(),
            position_voulue: None,
            volume: Volume {
                actuel: 0.0,
                cible: None,
                dernier_envoi: Instant::now(),
            },
            avant_muet: None,
            contexte: String::new(),
            spectre: Spectre::demarrer(soloist),
            niveaux: Niveaux::default(),
            a_supprimer: None,
            recherches: stockage::lire("recherches").unwrap_or_default(),
            derniere_recherche: None,
            trouves: stockage::lire("trouves").unwrap_or_default(),
            aimes_lances: None,
            maj_plus_tard: false,
            nouveautes,
            vu_ailleurs: (Instant::now(), false),
            memoire,
            mesures: Mesures::new(),
            boutons_taches,
            vols: Vec::new(),
        };
        if option("--mini") {
            ondine.basculer_mini(&cc.egui_ctx);
        }
        if option("--pochette") {
            ondine.basculer_pochette(&cc.egui_ctx);
        }
        ondine
    }

    /// Barre du bas : progression sur toute la largeur, puis morceau, commandes et volume.
    fn barre_lecture(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
    ) {
        let r = reglages::actuels();
        let style = r.lecteur;
        let ligne = style.progression(ui.max_rect());
        let tout = style.cadre(ui.max_rect());
        let place_spectre = r.spectre_place;
        if place_spectre == ondes::Place::Entier {
            // Derrière tout le reste, d'un bord à l'autre ; le trait du tour reste visible.
            let bord = if style.flottant() { 1.5 } else { 0.0 };
            let place = tout.shrink(bord).with_min_y(tout.top() + 8.0);
            let rayon = (style.arrondi() - bord).max(0.0);
            self.dessiner_spectre(ui, place, r.spectre_forme, Some(rayon));
        }
        let position = self.position(etat);
        // De la place en haut pour la ligne de progression, sauf si elle est au milieu.
        let haut = match (style.centre(), style.flottant()) {
            (true, _) => 2.0,
            (_, true) => 13.0,
            _ => 8.0,
        };
        let zone = Rect::from_min_max(tout.min + vec2(22.0, haut), tout.max - vec2(26.0, 2.0));

        let gauche = zone.with_max_x(zone.left() + (zone.width() * 0.32).min(360.0));
        let milieu = if style.centre() {
            pos2(tout.center().x, ligne.top() - 32.0)
        } else {
            zone.center()
        };
        let centre = Rect::from_center_size(milieu, vec2(228.0, 48.0));
        let place = (zone.right() - centre.right() - 14.0).min(470.0);
        let droite = zone.with_min_x(zone.right() - place);

        if let Some(morceau) = &etat.morceau {
            let cote = if style == reglages::StyleLecteur::Compact {
                42.0
            } else {
                52.0
            };
            let image = Rect::from_min_size(
                pos2(gauche.left(), gauche.center().y - cote / 2.0),
                Vec2::splat(cote),
            );
            // Posé avant le cœur, qui garde ainsi la priorité sur les clics.
            let id = egui::Id::unique("morceau en cours");
            let reponse = ui.interact(gauche, id, Sense::click());
            menus::morceau(&reponse, morceau, None, donnees, actions);
            let coin = style.arrondi_pochette();
            peindre_pochette(ui, morceau.vignette.as_deref(), image, coin);
            // Un clic sur l'image l'affiche en grand.
            let agrandir = ui
                .interact(image, id.with("image"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            menus::morceau(&agrandir, morceau, None, donnees, actions);
            if agrandir.hovered() {
                ui.painter()
                    .rect_filled(image, theme::coin(coin), theme::sur_image());
                dessiner_icone(ui, Icone::PleinEcran, image.center(), 8.0, theme::texte());
            }
            if flou::bulle(agrandir, POCHETTE).clicked() {
                self.basculer_pochette(ui.ctx());
            }
            let texte = Rect::from_min_max(
                pos2(image.right() + 14.0, gauche.top()),
                gauche.max - vec2(44.0, 0.0),
            );
            deux_lignes(ui, texte, &morceau.titre, "", theme::texte());
            sous_titre_artistes(ui, id, texte, morceau, actions);
            if donnees.connexion == Connexion::Connecte {
                let zone_coeur = Rect::from_center_size(
                    pos2(gauche.right() - 20.0, gauche.center().y),
                    Vec2::splat(34.0),
                );
                let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
                let mut enfant = ui.new_child(UiBuilder::new().max_rect(zone_coeur));
                if coeur(&mut enfant, aime) {
                    actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
                }
            }
        }

        let mut commandes = ui.new_child(UiBuilder::new().max_rect(centre));
        commandes.add_enabled_ui(etat.morceau.is_some(), |ui| self.boutons(ui, etat));

        self.molette_volume(ui, etat, droite);
        let mut reglages = ui.new_child(
            UiBuilder::new()
                .max_rect(droite)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let aide = "Plein écran (F11)";
        if bouton(
            &mut reglages,
            Icone::PleinEcran,
            32.0,
            None,
            theme::texte(),
            aide,
        ) {
            self.basculer_plein_ecran(reglages.ctx());
        }
        if bouton(
            &mut reglages,
            Icone::Pochette,
            32.0,
            None,
            theme::texte(),
            POCHETTE,
        ) {
            self.basculer_pochette(reglages.ctx());
        }
        // Dans une petite fenêtre, le temps et le volume passent d'abord.
        let serre = place < 330.0;
        if !serre
            && bouton(
                &mut reglages,
                Icone::Mini,
                32.0,
                None,
                theme::texte(),
                "Mini lecteur",
            )
        {
            self.basculer_mini(reglages.ctx());
        }
        bouton_sortie(&mut reglages, tout.top(), etat, donnees, actions);
        let ouvertes = self.page == Page::Paroles;
        let couleur = if ouvertes { accent() } else { theme::texte() };
        if bouton(&mut reglages, Icone::Micro, 32.0, None, couleur, "Paroles") {
            actions.push(if ouvertes {
                Action::Retour
            } else {
                Action::Ouvrir(Page::Paroles)
            });
        }
        self.volume(&mut reglages, etat, false);
        reglages.add_space(8.0);
        // Quand ça joue ailleurs, ni le temps ni le spectre d'ici n'ont de sens.
        if let Some(ailleurs) = &donnees.ailleurs {
            if lecture_ailleurs(&mut reglages, ailleurs) {
                egui::Popup::open_id(reglages.ctx(), appareils::id_fenetre());
                actions.push(Action::VoirAppareils);
            }
            return;
        }
        let duree = etat.morceau.as_ref().map_or(0, |m| m.duree_ms);
        let temps = if etat.bloque(maintenant_ms()) {
            "Titre bloqué".to_string()
        } else if etat.charge(maintenant_ms()) {
            "Chargement…".to_string()
        } else if style.centre() {
            // De chaque côté de la ligne, plutôt qu'à droite.
            let y = ligne.top() + 1.5;
            let police = FontId::proportional(12.0);
            for (x, cote, valeur) in [
                (ligne.left() - 10.0, Align::Max, position),
                (ligne.right() + 10.0, Align::Min, duree),
            ] {
                let police = police.clone();
                ecrire(
                    ui,
                    pos2(x, y),
                    cote,
                    &minutes(valeur),
                    police,
                    theme::discret(),
                );
            }
            String::new()
        } else {
            format!("{} / {}", minutes(position), minutes(duree))
        };
        let reponse = reglages.label(RichText::new(temps).size(12.0).color(theme::discret()));
        if etat.bloque(maintenant_ms()) {
            flou::bulle(
                reponse,
                "Spotify n'envoie pas la suite de ce titre. Essaie un titre déjà écouté, \
                 ou attends un peu.",
            );
        }
        reglages.add_space(10.0);
        let largeur = reglages.available_width().min(96.0);
        if largeur > 30.0 && place_spectre == ondes::Place::Petit && !reglages::leger() {
            let (zone, _) = reglages.allocate_exact_size(vec2(largeur, 30.0), Sense::hover());
            self.dessiner_spectre(ui, zone, r.spectre_forme, None);
        }
    }

    /// Les boutons de lecture, dans l'ordre choisi dans les réglages.
    fn boutons(&self, ui: &mut egui::Ui, etat: &Etat) {
        const ESPACE: f32 = 12.0;
        let teinte = |actif: bool| if actif { accent() } else { theme::discret() };
        let reglages = reglages::actuels();
        let visibles: Vec<&str> = reglages
            .commandes
            .iter()
            .filter(|cle| !reglages.commandes_cachees.contains(cle))
            .map(String::as_str)
            .collect();
        let occupe: f32 = visibles
            .iter()
            .map(|cle| if *cle == "lecture" { 44.0 } else { 34.0 } + ESPACE)
            .sum();
        ui.allocate_ui_with_layout(
            vec2(228.0, 48.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = ESPACE;
                // Ceux qui restent sont centrés.
                ui.add_space(((228.0 + ESPACE - occupe) / 2.0).max(0.0));
                for cle in visibles {
                    match cle {
                        "aleatoire" => {
                            let couleur = teinte(etat.aleatoire);
                            let aide = "Lecture aléatoire";
                            if bouton(ui, Icone::Aleatoire, 34.0, None, couleur, aide) {
                                self.client.regler_aleatoire(!etat.aleatoire);
                            }
                        }
                        "precedent" => {
                            let aide = "Morceau précédent";
                            if bouton(ui, Icone::Precedent, 34.0, None, theme::texte(), aide) {
                                self.client.envoyer("skip_prev");
                            }
                        }
                        "lecture" => {
                            let (icone, commande, aide) = if etat.en_lecture {
                                (Icone::Pause, "pause", "Pause")
                            } else {
                                (Icone::Lecture, "play", "Lecture")
                            };
                            if bouton(ui, icone, 44.0, Some(theme::goutte()), theme::texte(), aide)
                            {
                                self.client.envoyer(commande);
                            }
                        }
                        "suivant" => {
                            let aide = "Morceau suivant";
                            if bouton(ui, Icone::Suivant, 34.0, None, theme::texte(), aide) {
                                self.client.envoyer("skip_next");
                            }
                        }
                        _ => {
                            let (icone, suivante, aide) = match etat.repetition {
                                Repetition::Non => {
                                    (Icone::Repeter, Repetition::Contexte, "Répéter la liste")
                                }
                                Repetition::Contexte => {
                                    (Icone::Repeter, Repetition::Morceau, "Répéter le morceau")
                                }
                                Repetition::Morceau => {
                                    (Icone::RepeterUn, Repetition::Non, "Ne plus répéter")
                                }
                            };
                            let couleur = teinte(etat.repetition != Repetition::Non);
                            if bouton(ui, icone, 34.0, None, couleur, aide) {
                                self.client.regler_repetition(suivante);
                            }
                        }
                    }
                }
            },
        );
    }

    /// Position affichée : celle qu'on est en train de choisir, sinon la vraie.
    fn position(&self, etat: &Etat) -> u64 {
        self.position_voulue
            .unwrap_or_else(|| etat.position_ms(maintenant_ms()))
    }

    /// Barre de progression, sur toute la largeur. Renvoie la position affichée.
    fn progression(&mut self, ui: &egui::Ui, etat: &Etat, zone: Rect, arrondi: u8) -> u64 {
        let duree = etat.morceau.as_ref().map_or(0, |m| m.duree_ms);
        let id = egui::Id::unique("progression");
        // Bien plus haute que la ligne dessinée : pas besoin de viser au pixel près.
        let sensible = zone.with_min_y(zone.top() - 10.0);
        let reponse = ui.interact(sensible, id, Sense::click_and_drag());
        reponse.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Slider, true, "Position dans le morceau")
        });
        if duree > 0
            && (reponse.dragged() || reponse.clicked())
            && let Some(souris) = reponse.interact_pointer_pos()
        {
            let part = ((souris.x - zone.left()) / zone.width()).clamp(0.0, 1.0);
            self.position_voulue = Some((part * duree as f32) as u64);
        }
        // On n'envoie la position qu'une fois la souris relâchée.
        if !reponse.dragged()
            && let Some(voulue) = self.position_voulue.take()
        {
            self.client.aller_a(voulue);
        }
        let position = self.position(etat);

        let part = position as f32 / duree.max(1) as f32;
        let x = zone.left() + part.min(1.0) * zone.width();
        let actif = duree > 0 && (reponse.hovered() || reponse.dragged());
        // Un peu plus épaisse quand elle flotte dans le verre.
        let fine = if arrondi > 0 { 5.0 } else { 3.0 };
        let ligne = zone.with_max_y(zone.top() + if actif { 7.0 } else { fine });
        ui.painter().rect_filled(ligne, arrondi, theme::rail());
        ui.painter()
            .rect_filled(ligne.with_max_x(x), arrondi, self.fond.couleur());
        if actif {
            // La boule est centrée sur la ligne, et dépasse donc un peu au-dessus de la barre.
            let x = x.clamp(zone.left() + 8.0, zone.right() - 8.0);
            let centre = pos2(x, ligne.center().y);
            let calque = egui::LayerId::new(egui::Order::Middle, id);
            let dessin = if ui.layer_id().order == egui::Order::Background {
                ui.ctx().layer_painter(calque)
            } else {
                ui.painter().clone()
            };
            boule(&dessin, centre, vec2(24.0, 16.0));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        position
    }

    fn dessiner_spectre(
        &self,
        ui: &egui::Ui,
        zone: Rect,
        forme: ondes::Forme,
        entier: Option<f32>,
    ) {
        if !reglages::leger() {
            ondes::peindre(ui, zone, &self.niveaux, forme, self.fond.couleur(), entier);
        }
    }

    /// Met à jour les hauteurs du spectre, une fois par image.
    fn suivre_spectre(&mut self, ui: &egui::Ui, etat: &Etat) {
        let r = reglages::actuels();
        let visible = !r.leger
            && !visibilite::endormie()
            && (r.mini_spectre
                || if self.plein_ecran {
                    r.forme_du_spectre(r.spectre_plein).is_some()
                } else if self.pochette.is_some() {
                    r.forme_du_spectre(r.spectre_pochette).is_some()
                } else {
                    r.spectre_place != ondes::Place::Cache
                });
        let (temps, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.1)));
        // S'il ne se voit nulle part, le son n'est plus écouté du tout.
        self.niveaux = *self.spectre.animer(etat.en_lecture && visible, temps, dt);
        ondes::retenir(&self.niveaux);
        // Les barres finissent de retomber après une pause.
        if visible && self.niveaux.iter().any(|n| *n > 0.01) {
            ui.ctx().request_repaint_after(IMAGE);
        }
    }

    /// Molette au-dessus du volume : 4 % par cran.
    fn molette_volume(&mut self, ui: &egui::Ui, etat: &Etat, zone: Rect) {
        if !etat.connecte || !ui.rect_contains_pointer(zone) {
            return;
        }
        let crans: f32 = ui.input(|i| {
            i.events
                .iter()
                .map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => match unit {
                        egui::MouseWheelUnit::Point => delta.y / 50.0,
                        _ => delta.y,
                    },
                    _ => 0.0,
                })
                .sum()
        });
        if crans != 0.0 {
            let depart = self.volume.cible.unwrap_or(f32::from(etat.volume));
            self.volume.cible = Some((depart + crans * 4.0).clamp(0.0, 100.0));
        }
    }

    /// Rapproche le volume de sa cible, par petits pas envoyés à Soloist.
    fn animer_volume(&mut self, ctx: &egui::Context, etat: &Etat) {
        const PAS: Duration = Duration::from_millis(50);
        let v = &mut self.volume;
        let Some(cible) = v.cible else {
            v.actuel = f32::from(etat.volume);
            return;
        };
        if v.dernier_envoi.elapsed() >= PAS {
            let ecart = cible - v.actuel;
            if ecart.abs() < 0.5 {
                // Arrivé : on attend un peu la confirmation de Soloist avant de le suivre.
                let confirme = etat.volume == cible.round() as u8;
                if confirme || v.dernier_envoi.elapsed() > Duration::from_secs(1) {
                    v.cible = None;
                }
            } else {
                let avance = (ecart * 0.3).abs().max(1.0).min(ecart.abs());
                v.actuel += avance.copysign(ecart);
                self.client.regler_volume(v.actuel.round() as u8);
                v.dernier_envoi = Instant::now();
            }
        }
        ctx.request_repaint_after(IMAGE);
    }

    /// `etire` : le curseur prend toute la largeur qui reste.
    fn volume(&mut self, ui: &mut egui::Ui, etat: &Etat, etire: bool) {
        // On montre la cible : le curseur répond tout de suite, le son suit en douceur.
        let mut volume = self.volume.cible.unwrap_or(f32::from(etat.volume));
        // Plus court dans une petite fenêtre, pour ne pas pousser le temps sur les boutons.
        ui.spacing_mut().slider_width = if etire {
            // Moins le chiffre, l'icône et les espaces.
            ui.available_width() - 56.0 - 3.0 * ui.spacing().item_spacing.x
        } else if ui.available_width() < 260.0 {
            76.0
        } else {
            110.0
        };
        let valeur = RichText::new(format!("{volume:.0}"))
            .size(11.5)
            .color(theme::discret());
        ui.add_sized([26.0, 18.0], Label::new(valeur));
        let reponse = curseur(
            ui,
            &mut volume,
            0.0..=100.0,
            etat.connecte,
            self.fond.couleur(),
        );
        if reponse.changed() {
            self.volume.cible = Some(volume);
        }
        let (niveau, aide) = match volume {
            v if v < 1.0 => (0, "Remettre le son"),
            v if v < 50.0 => (1, "Couper le son"),
            _ => (2, "Couper le son"),
        };
        ui.add_enabled_ui(etat.connecte, |ui| {
            if bouton(
                ui,
                Icone::Volume(niveau),
                30.0,
                None,
                theme::discret(),
                aide,
            ) {
                self.basculer_muet(volume);
            }
        });
    }

    /// Coupe ou remet le son tout de suite, sans glisser.
    fn basculer_muet(&mut self, volume: f32) {
        let nouveau = if volume >= 1.0 {
            self.avant_muet = Some(volume);
            0.0
        } else {
            self.avant_muet.take().unwrap_or(40.0)
        };
        self.volume.cible = Some(nouveau);
        self.volume.actuel = nouveau;
        self.volume.dernier_envoi = Instant::now();
        self.client.regler_volume(nouveau.round() as u8);
    }

    /// Les raccourcis clavier que seule la fenêtre sait faire.
    fn suivre_raccourcis(&mut self, ctx: &egui::Context) {
        for geste in raccourcis::a_faire() {
            if geste == raccourcis::Geste::Mini {
                // Une fenêtre réduite doit d'abord revenir.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.basculer_mini(ctx);
                continue;
            }
            let Some(morceau) = self.client.etat.lock().unwrap().morceau.clone() else {
                continue;
            };
            let aime = {
                let donnees = self.compte.donnees.lock().unwrap();
                if donnees.connexion != Connexion::Connecte {
                    continue;
                }
                donnees.aimes.get(&morceau.uri).copied().unwrap_or(false)
            };
            let texte = if aime {
                "Retiré des titres aimés"
            } else {
                "Ajouté aux titres aimés"
            };
            notifs::dire(Icone::Coeur(!aime), texte, morceau.titre.clone());
            self.compte.aimer(Objet::Morceau(morceau), !aime);
        }
    }

    /// Demande de temps en temps si un autre appareil du compte joue. Plus vite quand on revient
    /// sur Ondine, ou quand elle vient de démarrer ou de s'arrêter.
    fn suivre_ailleurs(&mut self, ctx: &egui::Context, etat: &Etat, donnees: &mut Donnees) {
        const COURT: Duration = Duration::from_secs(5);
        let Some(prevu) = donnees.prochain_ailleurs else {
            return;
        };
        if donnees.connexion != Connexion::Connecte || etat.nom_appareil.is_empty() {
            return;
        }
        let maintenant = Instant::now();
        let revenue = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        let change = self.vu_ailleurs.1 != etat.en_lecture;
        self.vu_ailleurs.1 = etat.en_lecture;
        let mut quand = prevu;
        if etat.en_lecture && donnees.ailleurs.is_none() {
            // La musique sort d'ici : presque aucune chance qu'elle sorte aussi d'ailleurs.
            quand = quand.max(self.vu_ailleurs.0 + Duration::from_secs(180));
        }
        // Après une erreur, l'attente est longue, et elle doit le rester.
        let erreur = prevu > maintenant + Duration::from_secs(60);
        if (revenue || change) && !erreur {
            // Un petit délai : Spotify met un instant à savoir ce qui vient de changer.
            quand = (maintenant + Duration::from_secs(1)).max(self.vu_ailleurs.0 + COURT);
            donnees.prochain_ailleurs = Some(quand);
        }
        if quand <= maintenant {
            self.vu_ailleurs.0 = maintenant;
            self.compte.voir_ailleurs(donnees, &etat.nom_appareil);
        } else {
            ctx.request_repaint_after(quand - maintenant);
        }
    }

    /// Lance la recherche une fois que l'utilisateur a fini de taper.
    fn suivre_recherche(&mut self, ui: &egui::Ui) {
        const PAUSE: Duration = Duration::from_millis(700);
        let Some(frappe) = self.frappe else { return };
        if frappe.elapsed() < PAUSE {
            ui.ctx().request_repaint_after(PAUSE);
            return;
        }
        self.frappe = None;
        let texte = self.recherche.trim();
        if texte.chars().count() >= 2 {
            self.compte.chercher(texte);
            if reglages::actuels().garder_recherches {
                // Même mot, encore en train d'être tapé ?
                let suite = self
                    .derniere_recherche
                    .is_some_and(|quand| quand.elapsed() < Duration::from_secs(8));
                noter_recherche(&mut self.recherches, texte, suite);
                self.derniere_recherche = Some(Instant::now());
                stockage::ecrire("recherches", &self.recherches);
            }
        }
    }

    fn aller_vers(&mut self, page: Page) {
        if page != self.page {
            self.avenir.clear();
            self.chemin.push(std::mem::replace(&mut self.page, page));
            // Trente pages en arrière suffisent largement.
            if self.chemin.len() > 30 {
                self.chemin.remove(0);
            }
        }
    }

    fn executer(&mut self, ctx: &egui::Context, action: Action, appareil: &str) {
        let connecte = self.compte.donnees.lock().unwrap().connexion == Connexion::Connecte;
        if matches!(
            action,
            Action::Jouer(_)
                | Action::JouerAleatoire(_)
                | Action::JouerDans { .. }
                | Action::JouerTout(_)
                | Action::JouerSuite(_)
                | Action::JouerTrouve(_)
        ) {
            self.aimes_lances = None;
        }
        let r = reglages::actuels();
        if connecte && r.animations && !r.leger {
            let vol = match &action {
                Action::Aimer(Objet::Morceau(m), true) => vol::preparer(ctx, m, "aimes"),
                Action::AjouterA(Some(playlist), m) => vol::preparer(ctx, m, &playlist.id),
                _ => None,
            };
            if vol.is_some() {
                self.vols.extend(vol);
                ctx.request_repaint();
            }
        }
        match action {
            Action::Ouvrir(page) => {
                if let Page::Artiste(artiste) = &page {
                    self.compte.charger_artiste(artiste);
                    self.compte.charger_infos(artiste);
                    // Savoir si on le suit demande la nouvelle autorisation.
                    let permis = self.compte.donnees.lock().unwrap().peut_modifier;
                    if permis && self.verifies.insert(artiste.uri.clone()) {
                        self.compte.verifier(&artiste.uri);
                    }
                }
                self.aller_vers(page);
            }
            Action::Retour => {
                if let Some(page) = self.chemin.pop() {
                    self.avenir.push(std::mem::replace(&mut self.page, page));
                }
            }
            Action::Avancer => {
                if let Some(page) = self.avenir.pop() {
                    self.chemin.push(std::mem::replace(&mut self.page, page));
                }
            }
            Action::Jouer(uri) => self.client.jouer(&uri),
            Action::JouerAleatoire(uri) => {
                self.client.regler_aleatoire(true);
                self.client.jouer(&uri);
                // Redit après : sans rien en lecture, le premier réglage peut se perdre.
                self.client.regler_aleatoire(true);
            }
            Action::JouerDans { contexte, depart } => {
                self.compte.lire_contexte(&contexte, &depart, appareil);
            }
            Action::JouerTout(uri) => self.compte.lire_tout(&uri, appareil),
            Action::AjouterA(playlist, morceau) => self.compte.ajouter(playlist, morceau),
            Action::RetirerDe(playlist, morceau) => self.compte.retirer(playlist, morceau),
            Action::DemanderSuppression(playlist) => self.a_supprimer = Some(playlist),
            Action::Supprimer(playlist) => {
                // On quitte sa page, et on n'y revient pas avec les flèches.
                let autre = |p: &Page| !matches!(p, Page::Playlist(c) if c.id == playlist.id);
                self.chemin.retain(autre);
                self.avenir.retain(autre);
                if !autre(&self.page) {
                    self.page = self.chemin.pop().unwrap_or(Page::Accueil);
                }
                self.compte.supprimer(playlist);
            }
            Action::Rechercher(texte) => {
                self.compte.chercher(&texte);
                self.recherche = texte;
                self.aller_vers(Page::Recherche);
            }
            Action::OublierRecherche(texte) => {
                self.recherches.retain(|r| *r != texte);
                stockage::ecrire("recherches", &self.recherches);
            }
            Action::OublierRecherches => {
                self.recherches.clear();
                stockage::ecrire("recherches", &self.recherches);
                self.trouves.clear();
                stockage::ecrire("trouves", &self.trouves);
            }
            Action::JouerTrouve(morceau) => {
                self.client.jouer(&morceau.uri);
                if reglages::actuels().garder_recherches {
                    noter_trouve(&mut self.trouves, morceau);
                    stockage::ecrire("trouves", &self.trouves);
                }
            }
            Action::OublierTrouve(uri) => {
                self.trouves.retain(|m| m.uri != uri);
                stockage::ecrire("trouves", &self.trouves);
            }
            Action::JouerSuite(uris) => self.compte.lire_morceaux(uris, appareil),
            Action::JouerAimes(uris) => {
                self.aimes_lances = Some(AimesLances {
                    uris: uris.iter().cloned().collect(),
                    contexte_avant: self.contexte.clone(),
                });
                self.compte.lire_morceaux(uris, appareil);
            }
            Action::MettreEnFile(uri) => self.client.mettre_en_file(&uri),
            Action::Aimer(objet, aime) if connecte => self.compte.aimer(objet, aime),
            Action::Aimer(..) => {}
            Action::Charger(source) => self.compte.charger(&source),
            Action::Reessayer(source) => self.compte.reessayer(&source),
            Action::Reparer => {
                if installation::reparer().is_ok() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::OuvrirSpotify => ouvrir_spotify(),
            Action::RelancerSoloist => moteur::relancer(),
            Action::Nouveautes => self.nouveautes.ouvrir(),
            Action::Relancer => {
                if maj::relancer().is_ok() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Connecter => self.compte.connecter(&self.client_id),
            Action::AnnulerConnexion => self.compte.annuler_connexion(),
            Action::Deconnecter => {
                self.verifies.clear();
                self.recherches.clear();
                self.trouves.clear();
                self.compte.deconnecter();
            }
            Action::Actualiser => self.compte.actualiser(),
            Action::VoirAppareils => self.compte.voir_appareils(),
            Action::ChangerAppareil(choisi) => {
                // En pause, l'autre appareil reste en pause.
                let joue = self.client.etat.lock().unwrap().en_lecture
                    || self.compte.donnees.lock().unwrap().ailleurs.is_some();
                self.compte.changer_appareil(choisi, appareil, joue);
            }
            Action::ArtisteNomme(nom, lire) => self.compte.trouver_artiste(&nom, lire),
        }
    }

    /// « Supprimer cette playlist ? » : rien ne part sans un clic sur le bouton.
    fn confirmer_suppression(&mut self, ui: &egui::Ui, donnees: &Donnees, actions: &mut Actions) {
        let Some(playlist) = &self.a_supprimer else {
            return;
        };
        let a_moi = donnees.a_moi(playlist);
        let cadre = Frame::NONE.inner_margin(Margin::same(22));
        let mut fini = false;
        let fenetre = egui::Modal::new(egui::Id::unique("suppression"))
            .frame(cadre)
            .show(ui.ctx(), |ui| {
                flou::sous_menu(ui);
                ui.set_width(380.0);
                let (question, detail, oui) = if a_moi {
                    (
                        format!("Supprimer « {} » ?", playlist.nom),
                        "Elle disparaîtra de ton compte Spotify, sur tous tes appareils. Tu pourras la récupérer pendant 90 jours sur le site de Spotify.",
                        "Supprimer",
                    )
                } else {
                    (
                        format!("Retirer « {} » ?", playlist.nom),
                        "Elle n'est pas à toi : elle quittera seulement ta bibliothèque, sur tous tes appareils.",
                        "Retirer",
                    )
                };
                ui.label(RichText::new(question).font(titre(18.0)));
                ui.add_space(6.0);
                ui.label(RichText::new(detail).color(theme::discret()));
                ui.add_space(14.0);
                if !donnees.peut_modifier {
                    ui.label("Spotify doit d'abord t'autoriser à modifier tes playlists.");
                    ui.add_space(10.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if donnees.peut_modifier {
                        if pages::bouton_texte(ui, oui, true) {
                            actions.push(Action::Supprimer(playlist.clone()));
                            fini = true;
                        }
                    } else if pages::bouton_texte(ui, "Autoriser", true) {
                        actions.push(Action::Connecter);
                        fini = true;
                    }
                    if pages::bouton_texte(ui, "Annuler", false) {
                        fini = true;
                    }
                });
            });
        if fini || fenetre.should_close() {
            self.a_supprimer = None;
        }
    }

    fn page_centrale(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
    ) {
        let panne = moteur::panne().filter(|_| !etat.connecte);
        let alerte = if let Some(panne) = panne {
            Some(panne.to_string())
        } else if !etat.connecte {
            Some("Démarrage de Soloist… Si ce message reste, vérifie que son dossier est à côté d'Ondine.".into())
        } else if !etat.compte_relie {
            Some("Choisis « Lecteur Rust » dans la liste des appareils de l'appli Spotify.".into())
        } else {
            etat.erreur.as_ref().map(|e| format!("Soloist : {e}"))
        };
        for texte in alerte.iter().chain(&donnees.erreur) {
            ui.label(RichText::new(texte).color(accent()));
            ui.add_space(8.0);
        }

        if panne.is_some() {
            ui.horizontal(|ui| {
                let cle = installation::cle_presente();
                if cle && pages::bouton_texte(ui, "Relancer Soloist", true) {
                    actions.push(Action::RelancerSoloist);
                }
                if pages::bouton_texte(ui, "Réparer", !cle) {
                    actions.push(Action::Reparer);
                }
            });
            ui.add_space(12.0);
        }

        match &self.page {
            Page::Paroles => {
                if let Some(ms) = paroles::page(ui, etat, self.position(etat)) {
                    self.client.aller_a(ms);
                }
            }
            Page::Accueil => pages::accueil(ui, etat, donnees, actions),
            Page::Compte => pages::compte(ui, donnees, &mut self.client_id, actions),
            Page::Reglages => reglages::page(ui, etat, &self.recherches, actions),
            Page::Recherche => pages::recherche(ui, etat, donnees, actions),
            Page::Albums => pages::albums(ui, donnees, actions),
            Page::Aimes => pages::liste(ui, Source::Aimes, None, etat, donnees, actions),
            Page::Artiste(a) => pages::artiste(ui, a, etat, donnees, actions),
            Page::Playlist(p) => {
                let source = Source::Playlist(p.id.clone());
                pages::liste(ui, source, Some(p), etat, donnees, actions);
            }
            Page::Album(a) => {
                let source = Source::Album(a.id.clone());
                pages::liste(ui, source, Some(a), etat, donnees, actions);
            }
        }
    }
}

/// Compte les images par seconde. Avec la variable ONDINE_MESURE, les écrit aussi dans le
/// terminal, avec l'état du spectre.
struct Mesures {
    active: bool,
    /// Résultat de la dernière seconde.
    par_seconde: f32,
    images: u32,
    debut: Instant,
}

impl Mesures {
    fn new() -> Self {
        Self {
            active: std::env::var_os("ONDINE_MESURE").is_some(),
            par_seconde: 0.0,
            images: 0,
            debut: Instant::now(),
        }
    }

    fn image(&mut self, spectre: &Spectre) {
        self.images += 1;
        let duree = self.debut.elapsed().as_secs_f32();
        if duree >= 1.0 {
            self.par_seconde = self.images as f32 / duree;
            if self.active {
                eprintln!(
                    "{:.0} images/s, spectre {:.2}, {}",
                    self.par_seconde,
                    spectre.niveau(),
                    spectre.diagnostic()
                );
            }
            self.images = 0;
            self.debut = Instant::now();
        }
    }
}

impl eframe::App for Ondine {
    /// Rien d'opaque sous le dessin : c'est ce qui laisse voir le verre.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Appelée même quand la fenêtre est réduite, contrairement à `ui`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.suivre_raccourcis(ctx);
        if self.page != Page::Reglages {
            // Parti au milieu du choix d'une touche.
            raccourcis::suspendre(false);
        }
        let (en_lecture, morceau) = {
            let etat = self.client.etat.lock().unwrap();
            (etat.en_lecture, etat.morceau.is_some())
        };
        self.boutons_taches.suivre(en_lecture, morceau);
        if visibilite::endormie() {
            // Le son n'est plus écouté : `ui`, qui le fait d'habitude, ne tourne peut-être pas.
            self.spectre.animer(false, 0.0, 0.0);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.mesures.image(&self.spectre);
        vol::nouvelle_image();
        let etat = self.client.etat.lock().unwrap().clone();
        if etat.contexte != self.contexte {
            self.contexte = etat.contexte.clone();
            if self.contexte.starts_with("spotify:playlist:") {
                self.compte.playlist_jouee(&self.contexte);
            }
        }
        reglages::enregistrer(ui.ctx());
        self.suivre_spectre(ui, &etat);
        self.suivre_recherche(ui);
        self.animer_volume(ui.ctx(), &etat);
        let partage = self.compte.donnees.clone();
        let mut actions = Actions::new();
        let mut donnees = partage.lock().unwrap();
        self.suivre_ailleurs(ui.ctx(), &etat, &mut donnees);
        if let Some((artiste, lire)) = donnees.trouve.take() {
            if lire {
                actions.push(Action::JouerTout(artiste.uri));
            } else if matches!(self.page, Page::Artiste(_)) {
                // Sinon, on est déjà parti voir autre chose.
                actions.push(Action::Ouvrir(Page::Artiste(artiste)));
            }
        }
        if self.client_id.is_empty() && !donnees.client_id.is_empty() {
            self.client_id = donnees.client_id.clone();
        }

        // Espace = lecture / pause.
        // Sauf si un champ de texte ou un bouton a le focus.
        if etat.morceau.is_some()
            && ui.ctx().memory(|m| m.focused().is_none())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            self.client
                .envoyer(if etat.en_lecture { "pause" } else { "play" });
        }
        // Pendant la lecture, on redessine en continu, que la souris soit sur Ondine ou non.
        // Sauf si on ne la voit pas : `visibilite` la réveillera.
        let reduite = ui.input(|i| i.viewport().minimized.unwrap_or(false));
        if etat.en_lecture && !reduite && !visibilite::endormie() {
            // En version légère, juste de quoi faire avancer le temps.
            let rythme = if reglages::leger() {
                Duration::from_millis(500)
            } else {
                IMAGE
            };
            ui.ctx().request_repaint_after(rythme);
        }
        // Boutons « page précédente » et « page suivante » de la souris.
        let [retour, suite] = ui.input(|i| {
            [egui::PointerButton::Extra1, egui::PointerButton::Extra2]
                .map(|bouton| i.pointer.button_pressed(bouton))
        });
        let echap = |ui: &mut egui::Ui| {
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        };
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11))
            || (self.plein_ecran && (retour || echap(ui)))
        {
            if self.mini.is_some() {
                self.basculer_mini(ui.ctx());
            }
            self.basculer_plein_ecran(ui.ctx());
        } else if self.mini.is_none()
            && !self.plein_ecran
            && (ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F9))
                || (self.pochette.is_some()
                    && !egui::Popup::is_any_open(ui.ctx())
                    && (retour || echap(ui))))
        {
            self.basculer_pochette(ui.ctx());
        } else if retour {
            actions.push(Action::Retour);
        } else if suite && !self.plein_ecran {
            actions.push(Action::Avancer);
        }

        let pochette = etat.morceau.as_ref().and_then(|m| m.vignette.as_deref());
        if self.mini.is_some() {
            self.vols.clear();
            self.fond.dessiner(ui, pochette, None);
            self.vue_mini(ui, &etat, &donnees, &mut actions);
            drop(donnees);
            for action in actions {
                self.executer(ui.ctx(), action, &etat.nom_appareil);
            }
            return;
        }
        if self.plein_ecran {
            self.vols.clear();
            self.fond.dessiner(ui, pochette, None);
            self.vue_plein_ecran(ui, &etat, &donnees, &mut actions);
            notifs::dessiner(ui.ctx(), &mut self.maj_plus_tard, &mut actions);
            drop(donnees);
            // Ouvrir une page, un artiste par exemple, ramène à la fenêtre normale.
            if actions.iter().any(|a| matches!(a, Action::Ouvrir(_))) {
                self.basculer_plein_ecran(ui.ctx());
            }
            for action in actions {
                self.executer(ui.ctx(), action, &etat.nom_appareil);
            }
            return;
        }
        if self.pochette.is_some() {
            self.vols.clear();
            self.fond.dessiner(ui, pochette, None);
            self.vue_pochette(ui, &etat, &donnees, &mut actions);
            notifs::dessiner(ui.ctx(), &mut self.maj_plus_tard, &mut actions);
            drop(donnees);
            fenetre::redimensionner(ui.ctx(), pochette::BORD);
            if actions.iter().any(|a| matches!(a, Action::Ouvrir(_))) {
                self.basculer_pochette(ui.ctx());
            }
            for action in actions {
                self.executer(ui.ctx(), action, &etat.nom_appareil);
            }
            return;
        }
        let style = reglages::actuels().lecteur;
        let fenetre = ui.max_rect();
        let place = fenetre.with_min_y(fenetre.bottom() - style.hauteur());
        let flottant = style.flottant();
        self.fond
            .dessiner(ui, pochette, (!flottant).then_some(place));

        // Aucun cadre : tout est posé directement sur le verre.
        let marges = |gauche: i8, droite: i8, haut: i8, bas: i8| {
            Frame::NONE.inner_margin(Margin {
                left: gauche,
                right: droite,
                top: haut,
                bottom: bas,
            })
        };

        // Flottant, il est dessiné à la fin, par-dessus les pages qui glissent dessous.
        if !flottant {
            egui::Panel::bottom("lecture")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(style.hauteur())
                .frame(Frame::NONE)
                .show(ui, |ui| {
                    self.barre_lecture(ui, &etat, &donnees, &mut actions)
                });
        }
        let ecran = ui.max_rect();
        let bas_traits = if flottant {
            fenetre.bottom()
        } else {
            place.top()
        };
        let reglages = reglages::actuels();
        let [largeur_gauche, largeur_droite] = reglages::colonnes(ecran.width());
        let [gauche_reduite, droite_reduite] = reglages.reduites;
        let decore = theme::decore();
        if decore {
            let largeurs = [largeur_gauche, largeur_droite];
            aero::colonnes(ui.painter(), ecran, largeurs, bas_traits);
        }
        // Avec un décor, l'espace entre les panneaux suffit à séparer les colonnes.
        let trait_colonne = if decore {
            Color32::TRANSPARENT
        } else {
            filet()
        };
        let menu = egui::Panel::left("bibliotheque")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(largeur_gauche)
            .frame(if gauche_reduite {
                Frame::NONE
            } else {
                marges(22, 4, 0, 0)
            })
            .show(ui, |ui| {
                if gauche_reduite {
                    let aimes = aimes_en_cours(&etat, self.aimes_lances.as_ref());
                    pages::bibliotheque_reduite(
                        ui,
                        &self.page,
                        aimes,
                        &etat,
                        &self.niveaux,
                        &donnees,
                        &mut actions,
                    );
                } else if pages::bibliotheque(
                    ui,
                    &self.page,
                    &mut self.recherche,
                    (&self.recherches, &self.trouves),
                    aimes_en_cours(&etat, self.aimes_lances.as_ref()),
                    &etat,
                    &self.niveaux,
                    &donnees,
                    &mut actions,
                ) {
                    self.aller_vers(Page::Recherche);
                    self.frappe = Some(Instant::now());
                }
            })
            .response
            .rect;
        ui.painter().vline(
            menu.right(),
            menu.top()..=bas_traits,
            Stroke::new(1.0, trait_colonne),
        );
        egui::Panel::top("titre")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(64.0)
            .frame(marges(28, 16, 0, 0))
            .show(ui, |ui| {
                let memoire = if reglages.ram {
                    self.memoire.load(Ordering::Relaxed)
                } else {
                    0
                };
                // En pause, Ondine ne se redessine presque pas : le compteur n'aurait pas de sens.
                let images = (etat.en_lecture && !reglages.leger && reglages.images)
                    .then_some(self.mesures.par_seconde);
                fenetre::barre_titre(
                    ui,
                    &self.page,
                    [!self.chemin.is_empty(), !self.avenir.is_empty()],
                    &donnees,
                    memoire,
                    images,
                    &mut actions,
                );
            });
        let cote = egui::Panel::right("cote")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(largeur_droite)
            .frame(if droite_reduite {
                Frame::NONE
            } else {
                marges(24, 6, 6, 0)
            })
            .show(ui, |ui| {
                let zone = ui.max_rect();
                let coin = if droite_reduite {
                    pos2(zone.center().x, zone.top() + 20.0)
                } else {
                    pos2(zone.right() - 26.0, zone.top() + 14.0)
                };
                pages::bouton_volet(ui, coin, false, droite_reduite);
                if droite_reduite {
                    ui.add_space(42.0);
                }
                match (&self.page, droite_reduite) {
                    (Page::Artiste(a), false) => {
                        pages::discographie(ui, a, &donnees, &mut actions);
                    }
                    (Page::Artiste(a), true) => {
                        pages::discographie_reduite(ui, a, &donnees, &mut actions);
                    }
                    (_, false) => en_cours(ui, &etat, &donnees, &mut actions),
                    (_, true) => en_cours_reduit(ui, &etat, &donnees, &mut actions),
                }
            })
            .response
            .rect;
        ui.painter().vline(
            cote.left(),
            cote.top()..=bas_traits,
            Stroke::new(1.0, trait_colonne),
        );
        egui::CentralPanel::default()
            .frame(marges(28, 14, 6, 0))
            .show(ui, |ui| {
                self.page_centrale(ui, &etat, &donnees, &mut actions)
            });

        poignees_colonnes(ui, ecran.with_max_y(place.top()), menu.right(), cote.left());
        self.confirmer_suppression(ui, &donnees, &mut actions);
        self.nouveautes.dessiner(ui.ctx());

        let ligne = style.progression(place);
        if flottant {
            let cadre = style.cadre(place);
            egui::Area::new(egui::Id::unique("lecteur flottant"))
                .order(egui::Order::Middle)
                .fixed_pos(cadre.min)
                .constrain(false)
                .fade_in(false)
                .show(ui.ctx(), |ui| {
                    // L'ombre dépasse de la zone.
                    ui.set_clip_rect(fenetre);
                    ui.allocate_rect(cadre, Sense::hover());
                    let verre = flou::Verre::lecteur(style.arrondi());
                    flou::poser(ui.painter(), cadre, verre);
                    let mut ui = ui.new_child(UiBuilder::new().max_rect(place));
                    self.barre_lecture(&mut ui, &etat, &donnees, &mut actions);
                    self.progression(&ui, &etat, ligne, 3);
                });
        } else {
            // Posée en dernier : elle passe devant les listes, même un peu au-dessus de la ligne.
            self.progression(ui, &etat, ligne, if style.centre() { 3 } else { 0 });
        }
        notifs::dessiner(ui.ctx(), &mut self.maj_plus_tard, &mut actions);
        vol::dessiner(ui, &mut self.vols);

        // On libère les données avant d'agir : les actions en ont besoin aussi.
        drop(donnees);
        fenetre::redimensionner(ui.ctx(), fenetre::BORD);
        for action in actions {
            self.executer(ui.ctx(), action, &etat.nom_appareil);
        }
    }
}

/// Les traits entre les colonnes : on les tire pour changer la largeur, un double-clic la remet.
fn poignees_colonnes(ui: &egui::Ui, ecran: Rect, gauche: f32, droite: f32) {
    let reduites = reglages::actuels().reduites;
    for ((nom, x), reduite) in [("gauche", gauche), ("droite", droite)]
        .into_iter()
        .zip(reduites)
    {
        // Une colonne réduite a une taille fixe : son bouton la rouvre.
        if reduite {
            continue;
        }
        let zone = Rect::from_x_y_ranges(x - 4.0..=x + 4.0, ecran.y_range());
        let id = egui::Id::unique("trait des colonnes").with(nom);
        let reponse = ui
            .interact(zone, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        let actuelles = [gauche - ecran.left(), ecran.right() - droite];
        if reponse.double_clicked() {
            reglages::elargir(nom == "gauche", None, actuelles, ecran.width());
        } else if reponse.dragged()
            && let Some(souris) = reponse.interact_pointer_pos()
        {
            let voulue = if nom == "gauche" {
                souris.x - ecran.left()
            } else {
                ecran.right() - souris.x
            };
            reglages::elargir(nom == "gauche", Some(voulue), actuelles, ecran.width());
            ui.ctx().request_repaint();
        }
        // Le trait n'apparaît qu'après une seconde : en passant dessus, rien ne clignote.
        const ATTENTE: f64 = 1.0;
        let maintenant = ui.input(|i| i.time);
        let depuis: Option<f64> = ui.data(|d| d.get_temp(id)).flatten();
        let depuis = reponse.hovered().then(|| depuis.unwrap_or(maintenant));
        ui.data_mut(|d| d.insert_temp(id, depuis));
        let reste = depuis.map_or(0.0, |debut| ATTENTE - (maintenant - debut));
        if reste > 0.0 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(reste));
        }
        let visible = reponse.dragged() || (depuis.is_some() && reste <= 0.0);
        let force = ui.ctx().animate_bool(id.with("trait"), visible);
        if force > 0.0 {
            let couleur = accent().gamma_multiply(force);
            ui.painter()
                .vline(x, ecran.y_range(), Stroke::new(2.0, couleur));
        }
    }
}

/// Retient une recherche. `suite` : c'est la précédente qu'on finit de taper, on la remplace.
fn noter_recherche(liste: &mut Vec<String>, texte: &str, suite: bool) {
    let nouvelle = texte.to_lowercase();
    if suite
        && liste.first().is_some_and(|ancienne| {
            let ancienne = ancienne.to_lowercase();
            nouvelle.starts_with(&ancienne) || ancienne.starts_with(&nouvelle)
        })
    {
        liste.remove(0);
    }
    liste.retain(|r| r.to_lowercase() != nouvelle);
    liste.insert(0, texte.to_string());
    liste.truncate(20);
}

/// Retient un titre lancé depuis la recherche, une seule fois et en premier.
fn noter_trouve(liste: &mut Vec<Morceau>, morceau: Morceau) {
    liste.retain(|m| m.uri != morceau.uri);
    liste.insert(0, morceau);
    liste.truncate(20);
}

/// Un curseur avec une boule pleine : celle d'egui n'est qu'un anneau.
fn curseur(
    ui: &mut egui::Ui,
    valeur: &mut f32,
    plage: std::ops::RangeInclusive<f32>,
    actif: bool,
    couleur: Color32,
) -> egui::Response {
    let (debut, fin) = (*plage.start(), *plage.end());
    // egui gère la souris et le clavier ; le dessin, lui, est à nous.
    let reponse = ui
        .scope(|ui| {
            ui.set_opacity(0.0);
            ui.add_enabled(actif, Slider::new(valeur, plage).show_value(false))
        })
        .inner;
    let zone = reponse.rect;
    let rayon = zone.height() / 2.5;
    let course = zone.width() - 2.0 * rayon;
    let x = zone.left() + rayon + (*valeur - debut) / (fin - debut) * course;
    let milieu = zone.center().y;
    let rail = Rect::from_x_y_ranges(zone.x_range(), milieu - 3.0..=milieu + 3.0);
    ui.painter().rect_filled(rail, 3, theme::rail());
    ui.painter().rect_filled(rail.with_max_x(x), 3, couleur);
    let taille = if reponse.hovered() || reponse.dragged() {
        vec2(28.0, 19.0)
    } else {
        vec2(24.0, 16.0)
    };
    boule(ui.painter(), pos2(x, milieu), taille);
    reponse
}

/// La boule d'un curseur ou d'un interrupteur : une goutte de verre qui grossit ce qu'elle couvre.
fn boule(dessin: &egui::Painter, centre: Pos2, taille: Vec2) {
    let zone = Rect::from_center_size(centre, taille);
    flou::poser(
        dessin,
        zone,
        flou::Verre::goutte(taille.y / 2.0, theme::goutte()),
    );
}

/// Panneau de droite : le morceau en cours, en grand.
/// La colonne de droite réduite : la pochette en cours, puis celles des titres à suivre.
fn en_cours_reduit(ui: &mut egui::Ui, etat: &Etat, donnees: &Donnees, actions: &mut Actions) {
    let Some(morceau) = &etat.morceau else {
        return;
    };
    let nom = |m: &Morceau| format!("{}\n{}", m.titre, m.artistes);
    pages::defiler_reduite(ui, "file réduite", |ui| {
        let (place, reponse) = pages::case_reduite(ui, &nom(morceau), true);
        peindre_pochette(ui, morceau.vignette.as_deref(), place, 6);
        menus::morceau(&reponse, morceau, None, donnees, actions);
        ui.add_space(8.0);
        for morceau in &etat.file {
            let (place, reponse) = pages::case_reduite(ui, &nom(morceau), false);
            if !ui.is_rect_visible(place) {
                continue;
            }
            peindre_pochette(ui, morceau.vignette.as_deref(), place, 6);
            if reponse.clicked() && !morceau.uri.is_empty() {
                actions.push(Action::Jouer(morceau.uri.clone()));
            }
            menus::morceau(&reponse, morceau, None, donnees, actions);
        }
    });
}

fn en_cours(ui: &mut egui::Ui, etat: &Etat, donnees: &Donnees, actions: &mut Actions) {
    let entete = if etat.en_lecture {
        "En lecture"
    } else {
        "En pause"
    };
    let Some(morceau) = &etat.morceau else {
        ui.label(RichText::new("Rien en lecture").font(titre(15.0)));
        return;
    };
    ui.label(RichText::new(entete).font(titre(20.0)));
    ui.add_space(8.0);
    let largeur = ui.available_width() - 10.0;
    let bas = ui.max_rect().bottom();
    if ui.available_height() - defilement::sous_lecteur(ui, bas) < largeur + 290.0 {
        // Petite fenêtre : tout sur une ligne, et la place restante à la file d'attente.
        const COTE: f32 = 72.0;
        let (zone, reponse) = ui.allocate_exact_size(vec2(largeur, COTE), Sense::click());
        menus::morceau(&reponse, morceau, None, donnees, actions);
        let image = Rect::from_min_size(zone.min, Vec2::splat(COTE));
        peindre_pochette(ui, morceau.pochette.as_deref(), image, 10);
        let texte = Rect::from_min_max(image.right_top() + vec2(12.0, 12.0), zone.max);
        let mut texte = ui.new_child(UiBuilder::new().max_rect(texte));
        texte.add(Label::new(RichText::new(&morceau.titre).font(titre(17.0))).truncate());
        artistes_cliquables(
            &mut texte,
            &morceau.liens_artistes,
            &morceau.artistes,
            1,
            actions,
        );
        ui.add_space(8.0);
    } else {
        let (zone, reponse) = ui.allocate_exact_size(Vec2::splat(largeur), Sense::click());
        menus::morceau(&reponse, morceau, None, donnees, actions);
        peindre_pochette(ui, morceau.pochette.as_deref(), zone, 14);
        ui.add_space(8.0);
        ui.add(Label::new(RichText::new(&morceau.titre).font(titre(21.0))).truncate());
        artistes_cliquables(ui, &morceau.liens_artistes, &morceau.artistes, 2, actions);
        ui.add_space(8.0);
    }
    ui.label(RichText::new("À suivre").font(titre(15.0)));
    ui.add_space(2.0);
    if etat.file.is_empty() {
        ui.label(RichText::new("La file d'attente est vide.").color(theme::discret()));
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    defilement::vertical(ui, "file", |ui, zone| {
        defilement::rangees(ui, zone, 52.0, etat.file.len(), |ui, visibles| {
            for morceau in &etat.file[visibles] {
                let reponse = ligne_morceau(ui, morceau, actions);
                if reponse.clicked() && !morceau.uri.is_empty() {
                    actions.push(Action::Jouer(morceau.uri.clone()));
                }
                menus::morceau(&reponse, morceau, None, donnees, actions);
            }
        })
    });
}

/// Les noms des artistes, chacun menant à sa page, sur `lignes` lignes au plus.
fn artistes_cliquables(
    ui: &mut egui::Ui,
    artistes: &[Artiste],
    secours: &str,
    lignes: usize,
    actions: &mut Actions,
) {
    let police = FontId::proportional(15.0);
    if artistes.is_empty() {
        ui.add(Label::new(RichText::new(secours).font(police).color(theme::discret())).truncate());
        return;
    }
    let largeur = |ui: &egui::Ui, texte: &str| {
        let dessin = ui.painter();
        let galerie = dessin.layout_no_wrap(texte.to_string(), police.clone(), theme::discret());
        galerie.size().x
    };
    let place = ui.available_width();
    let suite = largeur(ui, "…");
    // On range les noms ligne par ligne ; ceux qui ne tiennent pas deviennent « … ».
    let mut rangees: Vec<Vec<(&str, &str, usize)>> = vec![Vec::new()];
    let mut occupe = 0.0;
    for (i, artiste) in artistes.iter().enumerate() {
        let dernier = i + 1 == artistes.len();
        let virgule = if dernier { "" } else { ", " };
        let taille = largeur(ui, &format!("{}{virgule}", artiste.nom));
        let derniere_ligne = rangees.len() == lignes;
        let reserve = if derniere_ligne && !dernier {
            suite
        } else {
            0.0
        };
        if occupe > 0.0 && occupe + taille + reserve > place {
            if derniere_ligne {
                rangees[lignes - 1].push(("…", "", i));
                break;
            }
            rangees.push(Vec::new());
            occupe = 0.0;
        }
        occupe += taille;
        if let Some(rangee) = rangees.last_mut() {
            rangee.push((&artiste.nom, virgule, i));
        }
    }
    for rangee in rangees {
        let (zone, reponse) = ui.allocate_exact_size(vec2(place, 20.0), Sense::hover());
        let mut x = zone.left();
        for (nom, virgule, i) in rangee {
            let ou = Rect::from_min_max(pos2(x, zone.top()), zone.max);
            let id = reponse.id.with(i);
            let artiste = &artistes[i];
            x += nom_artiste(ui, id, ou, (nom, virgule), &police, artiste, actions).0;
        }
    }
}

/// Le nom d'un artiste au début de `zone`, souligné au survol ; un clic mène à sa page.
/// Renvoie sa largeur, et s'il a fallu le couper.
fn nom_artiste(
    ui: &egui::Ui,
    id: egui::Id,
    zone: Rect,
    (nom, virgule): (&str, &str),
    police: &FontId,
    artiste: &Artiste,
    actions: &mut Actions,
) -> (f32, bool) {
    let mut texte = egui::text::LayoutJob::simple_singleline(
        format!("{nom}{virgule}"),
        police.clone(),
        Color32::PLACEHOLDER,
    );
    texte.wrap = egui::text::TextWrapping::truncate_at_width(zone.width());
    let galerie = ui.painter().layout_job(texte);
    let (largeur, coupe) = (galerie.size().x, galerie.elided);
    let milieu = zone.center().y;
    let haut = pos2(zone.left(), milieu - milieu_majuscules(ui, police));
    let mut couleur = theme::discret();
    if let Some(cible) = Collection::artiste(artiste) {
        let place = Rect::from_min_size(haut, galerie.size());
        let reponse = ui
            .interact(place, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, nom));
        if reponse.hovered() || reponse.has_focus() {
            couleur = theme::texte();
            // Le nom seulement, pas la virgule.
            let nom = ui
                .painter()
                .layout_no_wrap(nom.to_string(), police.clone(), couleur);
            let fin = zone.left() + nom.size().x.min(largeur);
            let y = milieu + police.size * 0.36 + 2.5;
            ui.painter()
                .hline(zone.left()..=fin, y, Stroke::new(1.0, couleur));
        }
        if reponse.clicked() {
            actions.push(Action::Ouvrir(Page::Artiste(cible)));
        }
    }
    ui.painter().galley(haut, galerie, couleur);
    (largeur, coupe)
}

/// Les artistes sous le titre, là où `deux_lignes` écrit sa deuxième ligne.
fn sous_titre_artistes(
    ui: &egui::Ui,
    id: egui::Id,
    zone: Rect,
    morceau: &Morceau,
    actions: &mut Actions,
) {
    let police = FontId::proportional(12.0);
    let mut reste =
        Rect::from_center_size(zone.center() + vec2(0.0, 10.0), vec2(zone.width(), 18.0));
    // Sans lien connu, le texte tout simple.
    let secours = [Artiste {
        nom: morceau.artistes.clone(),
        uri: String::new(),
    }];
    let artistes = if morceau.liens_artistes.is_empty() {
        &secours[..]
    } else {
        &morceau.liens_artistes[..]
    };
    for (i, artiste) in artistes.iter().enumerate() {
        let virgule = if i + 1 == artistes.len() { "" } else { ", " };
        let nom = (artiste.nom.as_str(), virgule);
        let id = id.with(("artiste", i));
        let (largeur, coupe) = nom_artiste(ui, id, reste, nom, &police, artiste, actions);
        reste.min.x += largeur;
        if coupe || reste.width() < 14.0 {
            break;
        }
    }
}

/// Une ligne de la file d'attente, avec ses artistes cliquables.
fn ligne_morceau(ui: &mut egui::Ui, morceau: &Morceau, actions: &mut Actions) -> egui::Response {
    let reponse = ligne(ui, morceau.vignette.as_deref(), &morceau.titre, "", false);
    let zone = reponse.rect;
    let texte = Rect::from_min_max(zone.min + vec2(50.0, 0.0), zone.max - vec2(6.0, 0.0));
    sous_titre_artistes(ui, reponse.id, texte, morceau, actions);
    reponse
}

#[derive(Clone, Copy, PartialEq)]
enum Choix {
    Rien,
    Ouvrir,
    Lire,
}
/// Carte cliquable ; le bouton rond qui apparaît au survol renvoie `Choix::Lire`.
fn carte(
    ui: &mut egui::Ui,
    cote: f32,
    url: Option<&str>,
    haut: &str,
    bas: &str,
) -> (Choix, egui::Response) {
    let (zone, reponse) = ui.allocate_exact_size(vec2(cote, cote + 64.0), Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, haut));
    let actif = reponse.hovered() || reponse.has_focus() || reponse.context_menu_opened();
    if actif {
        survol(ui, zone, RETRAIT, RETRAIT);
    }
    let image = Rect::from_min_size(zone.min + vec2(0.0, 8.0), Vec2::splat(cote));
    peindre_pochette(ui, url, image, 10);
    let centre = image.right_bottom() - Vec2::splat(24.0);
    if actif {
        vitre::rond(ui.painter(), centre, 17.0, accent(), 1.2);
        dessiner_icone(ui, Icone::Lecture, centre, 6.5, sur_accent());
    }
    let texte = Rect::from_min_max(
        pos2(image.left(), image.bottom() + 4.0),
        zone.max - Vec2::splat(6.0),
    );
    deux_lignes(ui, texte, haut, bas, theme::texte());
    let sur_bouton = reponse
        .interact_pointer_pos()
        .is_some_and(|p| p.distance(centre) <= 18.0);
    let choix = match (reponse.clicked(), sur_bouton) {
        (false, _) => Choix::Rien,
        (true, true) => Choix::Lire,
        (true, false) => Choix::Ouvrir,
    };
    (choix, reponse)
}

/// Débord du fond de survol : le contenu, lui, reste aligné sur les titres.
const RETRAIT: f32 = 8.0;
/// Le même, pour les lignes des colonnes de gauche et de droite.
const RETRAIT_COLONNE: f32 = 12.0;

/// Fond d'un élément survolé, plus large que lui à gauche et à droite.
fn survol(ui: &egui::Ui, zone: Rect, gauche: f32, droite: f32) {
    let fond = Rect::from_min_max(zone.min - vec2(gauche, 0.0), zone.max + vec2(droite, 0.0));
    // Les zones qui défilent couperaient ce débord : on l'autorise, sur les côtés seulement.
    let limite = ui.clip_rect().expand2(vec2(gauche.max(droite), 0.0));
    let mut dessin = ui.painter().clone();
    dessin.set_clip_rect(limite);
    vitre::poser(&dessin, fond, f32::from(ARRONDI), theme::survol(), 0.55);
}

fn ligne(
    ui: &mut egui::Ui,
    url: Option<&str>,
    haut: &str,
    bas: &str,
    choisie: bool,
) -> egui::Response {
    ligne_libre(
        ui,
        52.0,
        url,
        haut,
        bas,
        if choisie { accent() } else { theme::texte() },
        0.0,
    )
}

fn ligne_haute(
    ui: &mut egui::Ui,
    hauteur: f32,
    url: Option<&str>,
    haut: &str,
    bas: &str,
) -> egui::Response {
    ligne_libre(ui, hauteur, url, haut, bas, theme::texte(), 0.0)
}

/// Une ligne avec image et deux textes. `reserve` : place gardée libre à droite.
fn ligne_libre(
    ui: &mut egui::Ui,
    hauteur: f32,
    url: Option<&str>,
    haut: &str,
    bas: &str,
    couleur: Color32,
    reserve: f32,
) -> egui::Response {
    let taille = vec2(ui.available_width(), hauteur);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, haut));
    // `contains_pointer` reste vrai quand la souris est sur le cœur de la ligne.
    // Et la ligne reste allumée tant que son menu est ouvert.
    if reponse.contains_pointer() || reponse.has_focus() || reponse.context_menu_opened() {
        survol(ui, zone, RETRAIT_COLONNE, 0.0);
    }
    let image = Rect::from_min_size(zone.min + vec2(0.0, 6.0), Vec2::splat(hauteur - 12.0));
    peindre_pochette(ui, url, image, 6);
    let texte = Rect::from_min_max(
        pos2(image.right() + 10.0, zone.top()),
        zone.max - vec2(6.0 + reserve, 0.0),
    );
    deux_lignes(ui, texte, haut, bas, couleur);
    reponse
}

/// Bouton des appareils et de la multi-sortie, coloré quand le son sort aussi ailleurs. Un clic
/// ouvre ses réglages, au-dessus du lecteur, dont `haut` est le bord (ou juste au-dessus du
/// bouton, sans bord).
fn bouton_sortie(
    ui: &mut egui::Ui,
    haut: f32,
    etat: &Etat,
    donnees: &Donnees,
    actions: &mut Actions,
) {
    let couleur = if reglages::actuels().sorties.is_empty() && donnees.ailleurs.is_none() {
        theme::discret()
    } else {
        accent()
    };
    let aide = "Appareils et multi-sortie";
    let reponse = bouton_reponse(ui, Icone::Sorties, 32.0, None, couleur, aide);
    let ouvert = egui::Popup::menu(&reponse)
        .id(appareils::id_fenetre())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(flou::style_menu)
        .align(egui::RectAlign::TOP_END)
        .gap((reponse.rect.top() - haut).max(0.0) + 10.0)
        .show(|ui| {
            reglages::panneau_sortie(ui, |ui| {
                appareils::panneau(ui, donnees, &etat.nom_appareil, actions);
            });
        });
    if ouvert.is_some() && reponse.clicked() {
        actions.push(Action::VoirAppareils);
    }
}

/// Ouvre l'appli Spotify officielle, si elle est installée.
fn ouvrir_spotify() {
    use std::os::windows::process::CommandExt;
    let lancer = |programme: &str, options: &[&str]| {
        std::process::Command::new(programme)
            .args(options)
            .creation_flags(moteur::SANS_FENETRE)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
    };
    // L'adresse « spotify: » n'existe dans Windows que si l'appli est là.
    let installee = lancer("reg", &["query", r"HKCR\spotify"]).is_ok_and(|s| s.success());
    if installee {
        let _ = lancer("explorer", &["spotify:"]);
    } else {
        notifs::dire(
            Icone::Fermer,
            "Appli Spotify introuvable",
            "Elle n'est pas installée sur ce PC.",
        );
    }
}

/// « Lecture sur iPhone », dans la place qui reste à droite du lecteur. Vrai si on clique dessus.
fn lecture_ailleurs(ui: &mut egui::Ui, ailleurs: &compte::Ailleurs) -> bool {
    let police = titre(14.0);
    let largeur = |texte: &str, police: FontId| {
        let texte = ui
            .painter()
            .layout_no_wrap(texte.into(), police, theme::texte());
        texte.size().x
    };
    let voulue =
        largeur(&ailleurs.appareil, police).max(largeur("Lecture sur", FontId::proportional(12.0)));
    let taille = vec2((voulue + 30.0).min(ui.available_width()), 40.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Changer d'appareil"));
    let icone = pos2(zone.left() + 9.0, zone.center().y);
    dessiner_icone(ui, Icone::Appareil(ailleurs.mobile), icone, 9.0, accent());
    let texte = zone.with_min_x(zone.left() + 28.0);
    let milieu = zone.center().y;
    let haut = pos2(texte.left(), milieu - 9.0);
    let petite = FontId::proportional(12.0);
    ecrire(
        ui,
        haut,
        Align::Min,
        "Lecture sur",
        petite,
        theme::discret(),
    );
    // La ligne du haut de `deux_lignes` sait couper un nom trop long.
    let bas = texte.translate(vec2(0.0, 17.0));
    deux_lignes(ui, bas, &ailleurs.appareil, "", accent());
    let mut aide = format!("Lecture sur {}", ailleurs.appareil);
    if !ailleurs.titre.is_empty() {
        aide = format!("{aide}\n{}", ailleurs.titre);
    }
    flou::bulle(reponse, &format!("{aide}\nClique pour changer d'appareil")).clicked()
}

/// Bouton « j'aime ».
fn coeur(ui: &mut egui::Ui, aime: bool) -> bool {
    let (couleur, aide) = if aime {
        (accent(), "Retirer de la bibliothèque")
    } else {
        (theme::discret(), "Ajouter à la bibliothèque")
    };
    bouton(ui, Icone::Coeur(aime), 34.0, None, couleur, aide)
}
/// Distance entre le haut d'un texte et le milieu de ses majuscules. Chaque police a la sienne :
/// sans en tenir compte, les textes paraissent trop bas à côté des icônes.
fn milieu_majuscules(ui: &egui::Ui, police: &FontId) -> f32 {
    let lettre = ui
        .painter()
        .layout_no_wrap("H".into(), police.clone(), theme::texte());
    lettre.mesh_bounds.center().y
}

/// Écrit une ligne exactement centrée en hauteur sur `ou`.
fn ecrire(ui: &egui::Ui, ou: Pos2, cote: Align, texte: &str, police: FontId, couleur: Color32) {
    let haut = ou.y - milieu_majuscules(ui, &police);
    let galerie = ui
        .painter()
        .layout_no_wrap(texte.to_string(), police, couleur);
    let x = match cote {
        Align::Min => ou.x,
        Align::Center => ou.x - galerie.size().x / 2.0,
        Align::Max => ou.x - galerie.size().x,
    };
    ui.painter().galley(pos2(x, haut), galerie, couleur);
}

/// Titre et sous-titre, centrés en hauteur dans `zone` et coupés s'ils sont trop longs.
fn deux_lignes(ui: &mut egui::Ui, zone: Rect, haut: &str, bas: &str, couleur: Color32) {
    let milieu = zone.center().y;
    let rangees = [
        (haut, titre(14.0), couleur, milieu - 9.0),
        (
            bas,
            FontId::proportional(12.0),
            theme::discret(),
            milieu + 10.0,
        ),
    ];
    for (texte, police, couleur, y) in rangees {
        let haut = y - milieu_majuscules(ui, &police);
        let mut mise_en_page =
            egui::text::LayoutJob::simple_singleline(texte.to_string(), police, couleur);
        mise_en_page.wrap = egui::text::TextWrapping::truncate_at_width(zone.width());
        let galerie = ui.painter().layout_job(mise_en_page);
        ui.painter()
            .galley_with_override_text_color(pos2(zone.left(), haut), galerie, couleur);
    }
}

fn peindre_pochette(ui: &egui::Ui, url: Option<&str>, zone: Rect, arrondi: u8) {
    if let Some(url) = url
        && ui.is_rect_visible(zone)
    {
        vol::pochette(url, zone);
    }
    dessiner_pochette(ui, url, zone, arrondi, zone.width());
}

/// `cote` : taille de l'image à demander, si ce n'est pas celle de la zone.
fn dessiner_pochette(ui: &egui::Ui, url: Option<&str>, zone: Rect, arrondi: u8, cote_image: f32) {
    // Disque dessiné, visible sans pochette ou pendant son chargement.
    let dessin = ui.painter();
    let arrondi = theme::coin(arrondi);
    let (centre, cote) = (zone.center(), zone.width());
    dessin.rect_filled(zone, CornerRadius::same(arrondi), theme::survol());
    dessin.circle_filled(centre, cote * 0.34, theme::rail());
    dessin.circle_filled(centre, cote * 0.12, accent());
    dessin.circle_filled(centre, cote * 0.03, NOIR);
    let Some(url) = url else { return };
    match images::obtenir(ui.ctx(), url, cote_image) {
        images::Etat::Attente => squelette(ui, zone, arrondi),
        images::Etat::Prete(texture) => Image::from_texture((texture, zone.size()))
            .corner_radius(CornerRadius::same(arrondi))
            .paint_at(ui, zone),
        images::Etat::Floue(..) | images::Etat::Erreur => {}
    }
}
/// Garde la première apparition de chaque clé. Les clés vides sont ignorées
/// (en mode démo, les morceaux n'ont pas d'URI : on les garde tous).
fn sans_doublon<'a>(liste: &'a [Morceau], cle: impl Fn(&Morceau) -> &String) -> Vec<&'a Morceau> {
    let mut vus = std::collections::HashSet::new();
    liste
        .iter()
        .filter(|m| cle(m).is_empty() || vus.insert(cle(m).clone()))
        .collect()
}

#[derive(Clone, Copy)]
enum Icone {
    Lecture,
    Pause,
    Precedent,
    Suivant,
    Aleatoire,
    Repeter,
    RepeterUn,
    /// 0 : muet, 1 : faible, 2 : fort.
    Volume(u8),
    Reglages,
    Corbeille,
    /// Choix en cours dans un menu, ou rien du tout.
    Coche(bool),
    /// Ouvert (vrai) ou barré (faux).
    Oeil(bool),
    /// Une barrette de mémoire.
    Memoire,
    /// Plein (vrai) ou vide (faux).
    Coeur(bool),
    Accueil,
    Disque,
    Compte,
    Fermer,
    Agrandir,
    Reduire,
    Haut,
    Bas,
    Gauche,
    Droite,
    /// Trois points.
    Points,
    Loupe,
    /// Une recherche déjà faite.
    Horloge,
    /// Deux enceintes.
    Sorties,
    /// Une flèche qui fait le tour, tournée de cet angle.
    Actualiser(f32),
    /// Pleine (vrai) ou vide (faux).
    Etoile(bool),
    /// Un téléphone (vrai) ou un écran (faux).
    Appareil(bool),
    PleinEcran,
    QuitterEcran,
    Plus,
    /// Lignes et un plus : la file d'attente.
    File,
    /// Une fenêtre et sa colonne, à gauche (vrai) ou à droite (faux).
    Volet(bool),
    Eclair,
    Lien,
    /// Les paroles.
    Micro,
    Lune,
    /// Une petite fenêtre dans une grande.
    Mini,
    /// Une image, et le spectre dessous.
    Pochette,
}

const POCHETTE: &str = "Grande pochette (F9)";

fn bouton(
    ui: &mut egui::Ui,
    icone: Icone,
    taille: f32,
    fond: Option<Color32>,
    couleur: Color32,
    aide: &str,
) -> bool {
    bouton_reponse(ui, icone, taille, fond, couleur, aide).clicked()
}

fn bouton_reponse(
    ui: &mut egui::Ui,
    icone: Icone,
    taille: f32,
    fond: Option<Color32>,
    couleur: Color32,
    aide: &str,
) -> egui::Response {
    let (zone, reponse) = ui.allocate_exact_size(Vec2::splat(taille), Sense::click());
    // Nom lu par les lecteurs d'écran, puisque le bouton n'a pas de texte.
    reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, aide));
    let actif = reponse.hovered() || reponse.has_focus();
    let (fond, mut couleur) = if ui.is_enabled() {
        (fond.or(actif.then_some(theme::survol())), couleur)
    } else {
        (fond.map(|_| theme::survol()), theme::rail())
    };
    if let Some(fond) = fond {
        let rayon = taille / 2.0 + if actif { 1.0 } else { 0.0 };
        if taille >= 44.0 && theme::decore() && ui.is_enabled() {
            let (dessin, centre) = (ui.painter(), zone.center());
            couleur = Color32::WHITE;
            match theme::actuel() {
                Theme::Minecraft => {
                    blocs::bouton(dessin, centre, rayon, actif);
                    couleur = reglages::sur_accent();
                }
                Theme::Gta => vice::bouton(dessin, centre, rayon, actif),
                Theme::Aero | Theme::Verre => aero::orbe(dessin, centre, rayon, actif),
            }
        } else if taille >= 44.0 && flou::possible() {
            // Le grand bouton lecture : une vraie goutte, qui déforme le spectre derrière elle.
            let teinte = if actif { fond + theme::survol() } else { fond };
            let goutte = Rect::from_center_size(zone.center(), Vec2::splat(rayon * 2.0));
            flou::poser(ui.painter(), goutte, flou::Verre::goutte(rayon, teinte));
        } else {
            vitre::rond(ui.painter(), zone.center(), rayon, fond, 1.0);
        }
    }
    dessiner_icone(ui, icone, zone.center(), 7.5, couleur);
    flou::bulle(
        reponse.on_hover_cursor(egui::CursorIcon::PointingHand),
        aide,
    )
}

/// Le tour d'un cœur : deux ronds, et deux droites jusqu'à une pointe un peu arrondie.
fn contour_coeur() -> impl Iterator<Item = (f32, f32)> {
    const PAS: usize = 18;
    /// Centre et rayon du rond de droite, puis hauteur de la pointe.
    const ROND: (f32, f32, f32) = (0.5, -0.32, 0.56);
    const POINTE: f32 = 0.98;
    let (cx, cy, rayon) = ROND;
    // Du creux, en haut au milieu, jusqu'où la droite vers la pointe touche le rond.
    let creux = -(std::f32::consts::PI - (cx / rayon).acos());
    let vers_pointe = (POINTE - cy).atan2(-cx);
    let touche = vers_pointe - (rayon / cx.hypot(POINTE - cy)).acos();
    let mut droite: Vec<(f32, f32)> = (0..=PAS)
        .map(|i| {
            let angle = egui::lerp(creux..=touche, i as f32 / PAS as f32);
            (cx + rayon * angle.cos(), cy + rayon * angle.sin())
        })
        .collect();
    // La pointe : une petite courbe entre les deux droites.
    let (x, y) = droite[PAS];
    let (bx, by) = (x * 0.22, POINTE + (y - POINTE) * 0.22);
    droite.extend((0..=3).map(|i| {
        let t = i as f32 / 6.0;
        let bord = (1.0 - t) * (1.0 - t) + t * t;
        (bx * (1.0 - 2.0 * t), by * bord + POINTE * (1.0 - bord))
    }));
    // Le creux et le bout de la pointe sont au milieu : pas de double de l'autre côté.
    let gauche: Vec<(f32, f32)> = droite[1..droite.len() - 1]
        .iter()
        .rev()
        .map(|(x, y)| (-x, *y))
        .collect();
    droite.into_iter().chain(gauche)
}

/// Dessine une icône centrée sur `c` ; `r` est sa demi-hauteur.
fn dessiner_icone(ui: &egui::Ui, icone: Icone, c: Pos2, r: f32, couleur: Color32) {
    let dessin = ui.painter();
    let trait_ = Stroke::new(1.7, couleur);
    let point = |x: f32, y: f32| c + vec2(x * r, y * r);
    // Triangle pointant vers la droite (sens = 1) ou la gauche (sens = -1).
    let triangle = |x: f32, y: f32, sens: f32, t: f32| {
        dessin.add(Shape::convex_polygon(
            vec![
                point(x - sens * t * 0.8, y - t),
                point(x + sens * t, y),
                point(x - sens * t * 0.8, y + t),
            ],
            couleur,
            Stroke::NONE,
        ));
    };
    let barre = |x: f32, largeur: f32| {
        let zone = Rect::from_center_size(point(x, 0.0), vec2(largeur * r, r * 2.0));
        dessin.rect_filled(zone, CornerRadius::same(1), couleur);
    };
    match icone {
        Icone::Sorties => {
            let fin = Stroke::new(1.5, couleur);
            let devant = Rect::from_min_max(point(-0.25, -1.05), point(1.05, 1.05));
            dessin.rect_stroke(devant, 2, fin, egui::StrokeKind::Middle);
            dessin.circle_stroke(point(0.4, 0.38), r * 0.32, fin);
            dessin.circle_filled(point(0.4, -0.5), r * 0.16, couleur);
            // Celle de derrière, à moitié cachée.
            let derriere = [(-0.6, -0.75), (-1.1, -0.75), (-1.1, 0.75), (-0.6, 0.75)];
            let tour = derriere.map(|(x, y)| point(x, y)).to_vec();
            dessin.add(Shape::line(tour, fin));
        }
        Icone::Actualiser(angle) => {
            let tour = |i: f32| c + Vec2::angled(angle + i) * r * 0.9;
            // Un tour presque complet, puis la pointe.
            let arc = (0..=20).map(|i| tour(i as f32 / 20.0 * 5.0)).collect();
            dessin.add(Shape::line(arc, trait_));
            let bout = tour(5.0);
            let avant = Vec2::angled(angle + 5.0 + std::f32::consts::FRAC_PI_2);
            let cote = avant.rot90();
            dessin.add(Shape::convex_polygon(
                vec![
                    bout + avant * r * 0.62,
                    bout + cote * r * 0.5,
                    bout - cote * r * 0.5,
                ],
                couleur,
                Stroke::NONE,
            ));
        }
        Icone::Etoile(pleine) => {
            let branche = |i: i32| {
                let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
                let rayon = if i % 2 == 0 { 1.08 } else { 0.48 };
                c + Vec2::angled(angle) * r * rayon + vec2(0.0, r * 0.06)
            };
            let tour: Vec<Pos2> = (0..10).map(branche).collect();
            if pleine {
                // Une étoile est creuse : on la remplit en triangles autour du centre.
                let mut forme = egui::Mesh::default();
                forme.colored_vertex(c + vec2(0.0, r * 0.06), couleur);
                for (i, p) in tour.iter().enumerate() {
                    forme.colored_vertex(*p, couleur);
                    let i = i as u32;
                    forme.add_triangle(0, i + 1, (i + 1) % 10 + 1);
                }
                dessin.add(Shape::mesh(forme));
            }
            // Le trait arrondit les pointes et adoucit les bords.
            let trait_ = Stroke::new(if pleine { 1.0 } else { 1.4 }, couleur);
            dessin.add(Shape::closed_line(tour, trait_));
        }
        Icone::Appareil(mobile) => {
            let fin = Stroke::new(1.5, couleur);
            if mobile {
                let cadre = Rect::from_center_size(c, vec2(r * 1.2, r * 2.0));
                dessin.rect_stroke(cadre, 3, fin, egui::StrokeKind::Middle);
                dessin.line_segment([point(-0.18, 0.68), point(0.18, 0.68)], fin);
            } else {
                let cadre = Rect::from_min_max(point(-1.1, -0.85), point(1.1, 0.5));
                dessin.rect_stroke(cadre, 2, fin, egui::StrokeKind::Middle);
                dessin.line_segment([point(-0.5, 0.95), point(0.5, 0.95)], fin);
            }
        }
        Icone::Volet(a_gauche) => {
            let fin = Stroke::new(1.5, couleur);
            let cadre = Rect::from_center_size(c, vec2(r * 2.2, r * 1.8));
            dessin.rect_stroke(cadre, 3, fin, egui::StrokeKind::Middle);
            let sens = if a_gauche { -1.0 } else { 1.0 };
            dessin.line_segment([point(sens * 0.35, -0.9), point(sens * 0.35, 0.9)], fin);
        }
        Icone::Eclair => {
            // Deux triangles qui se croisent.
            for sens in [1.0, -1.0] {
                let coins = [(0.45, -1.1), (-0.7, 0.2), (0.15, 0.2)];
                let coins = coins.map(|(x, y)| point(x * sens, y * sens)).to_vec();
                dessin.add(Shape::convex_polygon(coins, couleur, Stroke::NONE));
            }
        }
        Icone::Micro => {
            let fin = Stroke::new(1.5, couleur);
            let tete = Rect::from_center_size(point(0.0, -0.4), vec2(r * 0.9, r * 1.4));
            dessin.rect_stroke(tete, r * 0.45, fin, egui::StrokeKind::Middle);
            let arc = (0..=12).map(|i| {
                let angle = std::f32::consts::PI * i as f32 / 12.0;
                point(0.85 * angle.cos(), -0.2 + 0.8 * angle.sin())
            });
            dessin.add(Shape::line(arc.collect(), fin));
            dessin.line_segment([point(0.0, 0.6), point(0.0, 1.05)], fin);
        }
        Icone::Lune => {
            // Un rond creusé par un autre : deux arcs, entre leurs points de rencontre.
            const RAYON: f32 = 0.8;
            let creux = vec2(0.5, -0.45);
            let (loin, sens) = (creux.length(), creux.angle());
            let corde = (loin * loin + 1.0 - RAYON * RAYON) / (2.0 * loin);
            let dehors = corde.acos();
            let dedans = ((loin - corde) / RAYON).acos();
            let demi_tour = std::f32::consts::PI;
            let fin = Stroke::new(1.6, couleur);
            for (centre, rayon, de, a) in [
                (
                    Vec2::ZERO,
                    1.0,
                    sens + dehors,
                    sens - dehors + 2.0 * demi_tour,
                ),
                (
                    creux,
                    RAYON,
                    sens + demi_tour - dedans,
                    sens + demi_tour + dedans,
                ),
            ] {
                let arc = (0..=20).map(|i| {
                    let ou = centre + Vec2::angled(egui::lerp(de..=a, i as f32 / 20.0)) * rayon;
                    point(ou.x, ou.y)
                });
                dessin.add(Shape::line(arc.collect(), fin));
            }
        }
        Icone::Mini => {
            let fin = Stroke::new(1.5, couleur);
            let cadre = Rect::from_center_size(c, vec2(r * 2.2, r * 1.8));
            dessin.rect_stroke(cadre, 3, fin, egui::StrokeKind::Middle);
            let petite = Rect::from_min_max(point(0.05, 0.0), point(0.8, 0.6));
            dessin.rect_filled(petite, 1, couleur);
        }
        Icone::Pochette => {
            let fin = Stroke::new(1.5, couleur);
            let image = Rect::from_min_max(point(-0.95, -1.05), point(0.95, 0.3));
            dessin.rect_stroke(image, 2, fin, egui::StrokeKind::Middle);
            for (x, haut) in [(-0.8, 0.8), (-0.27, 0.6), (0.27, 0.72), (0.8, 0.58)] {
                dessin.line_segment([point(x, haut), point(x, 1.1)], fin);
            }
        }
        Icone::Horloge => {
            dessin.circle_stroke(c, r, trait_);
            dessin.line_segment([point(0.0, -0.55), c], trait_);
            dessin.line_segment([c, point(0.45, 0.2)], trait_);
        }
        Icone::Lecture => triangle(0.1, 0.0, 1.0, 1.0),
        Icone::Pause => {
            barre(-0.5, 0.55);
            barre(0.5, 0.55);
        }
        Icone::Precedent => {
            triangle(0.2, 0.0, -1.0, 0.9);
            barre(-0.95, 0.3);
        }
        Icone::Suivant => {
            triangle(-0.2, 0.0, 1.0, 0.9);
            barre(0.95, 0.3);
        }
        Icone::Aleatoire => {
            for sens in [-1.0, 1.0] {
                dessin.line(
                    vec![
                        point(-1.1, 0.65 * sens),
                        point(-0.5, 0.65 * sens),
                        point(0.3, -0.65 * sens),
                        point(0.8, -0.65 * sens),
                    ],
                    trait_,
                );
                triangle(0.9, -0.65 * sens, 1.0, 0.38);
            }
        }
        Icone::Repeter | Icone::RepeterUn => {
            let zone = Rect::from_center_size(c, vec2(r * 2.2, r * 1.5));
            dessin.rect_stroke(
                zone,
                CornerRadius::same(4),
                trait_,
                egui::StrokeKind::Middle,
            );
            triangle(0.1, -0.75, 1.0, 0.45);
            if matches!(icone, Icone::RepeterUn) {
                dessin.circle_filled(point(1.0, 0.75), 5.5, couleur);
                dessin.text(
                    point(1.0, 0.75),
                    Align2::CENTER_CENTER,
                    "1",
                    titre(9.0),
                    theme::inverse(),
                );
            }
        }
        Icone::Coeur(plein) => {
            let contour: Vec<Pos2> = contour_coeur().map(|(x, y)| point(x, y)).collect();
            if plein {
                // Un cœur n'est pas convexe : on le remplit en éventail depuis son milieu.
                let mut forme = egui::Mesh::default();
                forme.colored_vertex(point(0.0, 0.1), couleur);
                for p in &contour {
                    forme.colored_vertex(*p, couleur);
                }
                let nombre = contour.len() as u32;
                for i in 0..nombre {
                    forme.add_triangle(0, i + 1, (i + 1) % nombre + 1);
                }
                dessin.add(forme);
                // Ce trait fin adoucit le bord, que l'éventail laisse en escalier.
                dessin.add(Shape::closed_line(contour, Stroke::new(1.0, couleur)));
            } else {
                dessin.add(Shape::closed_line(contour, trait_));
            }
        }
        Icone::Accueil => {
            dessin.add(Shape::closed_line(
                vec![
                    point(0.0, -1.0),
                    point(1.0, -0.1),
                    point(1.0, 1.0),
                    point(-1.0, 1.0),
                    point(-1.0, -0.1),
                ],
                trait_,
            ));
        }
        Icone::Fermer => {
            dessin.line_segment([point(-0.65, -0.65), point(0.65, 0.65)], trait_);
            dessin.line_segment([point(-0.65, 0.65), point(0.65, -0.65)], trait_);
        }
        Icone::Agrandir => {
            let zone = Rect::from_center_size(c, Vec2::splat(r * 1.25));
            dessin.rect_stroke(
                zone,
                CornerRadius::same(2),
                trait_,
                egui::StrokeKind::Middle,
            );
        }
        Icone::Reduire => {
            dessin.line_segment([point(-0.65, 0.0), point(0.65, 0.0)], trait_);
        }
        Icone::Haut | Icone::Bas | Icone::Gauche | Icone::Droite => {
            // Un chevron, tourné selon le sens.
            let pointe = |x: f32, y: f32| match icone {
                Icone::Haut => point(x, y),
                Icone::Bas => point(x, -y),
                Icone::Gauche => point(y, x),
                _ => point(-y, x),
            };
            dessin.line(
                vec![pointe(-0.75, 0.35), pointe(0.0, -0.4), pointe(0.75, 0.35)],
                Stroke::new(2.0, couleur),
            );
        }
        Icone::Points => {
            for x in [-0.8, 0.0, 0.8] {
                dessin.circle_filled(point(x, 0.0), r * 0.24, couleur);
            }
        }
        Icone::Loupe => {
            dessin.circle_stroke(point(-0.2, -0.2), r * 0.7, trait_);
            dessin.line_segment([point(0.32, 0.32), point(0.95, 0.95)], trait_);
        }
        Icone::PleinEcran | Icone::QuitterEcran => {
            // Quatre coins, tournés vers l'extérieur ou vers l'intérieur.
            let (angle, bout) = match icone {
                Icone::PleinEcran => (0.85, 0.3),
                _ => (0.3, 0.9),
            };
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                dessin.line(
                    vec![
                        point(x * bout, y * angle),
                        point(x * angle, y * angle),
                        point(x * angle, y * bout),
                    ],
                    trait_,
                );
            }
        }
        Icone::Plus => {
            dessin.line_segment([point(-0.8, 0.0), point(0.8, 0.0)], trait_);
            dessin.line_segment([point(0.0, -0.8), point(0.0, 0.8)], trait_);
        }
        Icone::File => {
            dessin.line_segment([point(-1.0, -0.75), point(1.0, -0.75)], trait_);
            dessin.line_segment([point(-1.0, 0.0), point(1.0, 0.0)], trait_);
            dessin.line_segment([point(-1.0, 0.75), point(0.1, 0.75)], trait_);
        }
        Icone::Lien => {
            // Une flèche qui sort d'un carré.
            dessin.line(
                vec![
                    point(-0.1, -0.8),
                    point(-0.8, -0.8),
                    point(-0.8, 0.8),
                    point(0.8, 0.8),
                    point(0.8, 0.1),
                ],
                trait_,
            );
            dessin.line_segment([point(-0.05, 0.05), point(0.95, -0.95)], trait_);
            dessin.line(
                vec![point(0.35, -0.95), point(0.95, -0.95), point(0.95, -0.35)],
                trait_,
            );
        }
        Icone::Disque => {
            dessin.circle_stroke(c, r, trait_);
            dessin.circle_filled(c, r * 0.3, couleur);
        }
        Icone::Compte => {
            dessin.circle_stroke(point(0.0, -0.45), r * 0.5, trait_);
            dessin.line(
                (0..=12)
                    .map(|i| {
                        let t = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
                        point(t.cos(), 1.0 + 0.7 * t.sin())
                    })
                    .collect(),
                trait_,
            );
        }
        Icone::Volume(niveau) => {
            // Le haut-parleur, d'un seul tenant.
            let corps = Rect::from_min_max(point(-1.15, -0.38), point(-0.5, 0.38));
            dessin.rect_filled(corps, CornerRadius::same(1), couleur);
            dessin.add(Shape::convex_polygon(
                vec![
                    point(-0.72, -0.38),
                    point(-0.05, -0.95),
                    point(-0.05, 0.95),
                    point(-0.72, 0.38),
                ],
                couleur,
                Stroke::NONE,
            ));
            if niveau == 0 {
                dessin.line_segment([point(0.42, -0.38), point(1.18, 0.38)], trait_);
                dessin.line_segment([point(0.42, 0.38), point(1.18, -0.38)], trait_);
            }
            // Une ou deux ondes selon le volume.
            for onde in 0..niveau {
                let rayon = 0.55 + 0.5 * f32::from(onde);
                let arc = (-8..=8)
                    .map(|i| {
                        let angle = i as f32 / 8.0 * 0.85;
                        point(0.08 + rayon * angle.cos(), rayon * angle.sin())
                    })
                    .collect();
                dessin.line(arc, trait_);
            }
        }
        Icone::Corbeille => {
            let fin = Stroke::new(1.5, couleur);
            dessin.line_segment([point(-0.95, -0.6), point(0.95, -0.6)], fin);
            dessin.line(
                vec![
                    point(-0.35, -0.6),
                    point(-0.35, -1.0),
                    point(0.35, -1.0),
                    point(0.35, -0.6),
                ],
                fin,
            );
            dessin.line(
                vec![
                    point(-0.7, -0.6),
                    point(-0.58, 1.0),
                    point(0.58, 1.0),
                    point(0.7, -0.6),
                ],
                fin,
            );
            for x in [-0.2, 0.2] {
                dessin.line_segment([point(x, -0.2), point(x, 0.6)], Stroke::new(1.2, couleur));
            }
        }
        Icone::Coche(false) => {}
        Icone::Coche(true) => {
            dessin.line(
                vec![point(-0.85, 0.05), point(-0.25, 0.65), point(0.9, -0.6)],
                Stroke::new(2.0, couleur),
            );
        }
        Icone::Oeil(ouvert) => {
            let paupiere = |sens: f32| {
                (-8..=8)
                    .map(|i| {
                        let x = i as f32 / 8.0;
                        point(x * 1.15, sens * 0.72 * (1.0 - x * x))
                    })
                    .collect::<Vec<Pos2>>()
            };
            dessin.line(paupiere(-1.0), Stroke::new(1.5, couleur));
            dessin.line(paupiere(1.0), Stroke::new(1.5, couleur));
            dessin.circle_filled(c, r * 0.3, couleur);
            if !ouvert {
                dessin.line_segment([point(-0.9, 0.9), point(0.9, -0.9)], trait_);
            }
        }
        Icone::Memoire => {
            let carte = Rect::from_min_max(point(-1.1, -0.65), point(1.1, 0.4));
            let fin = Stroke::new(1.3, couleur);
            dessin.rect_stroke(carte, CornerRadius::same(2), fin, egui::StrokeKind::Middle);
            for x in [-0.6, 0.0, 0.6] {
                let puce = Rect::from_center_size(point(x, -0.12), vec2(r * 0.34, r * 0.5));
                dessin.rect_filled(puce, 0, couleur);
            }
            for x in [-0.8, -0.4, 0.0, 0.4, 0.8] {
                dessin.line_segment([point(x, 0.4), point(x, 0.8)], fin);
            }
        }
        Icone::Reglages => {
            // Trois curseurs.
            for (y, x) in [(-0.75, 0.4), (0.0, -0.4), (0.75, 0.2)] {
                dessin.line_segment([point(-1.0, y), point(1.0, y)], Stroke::new(1.5, couleur));
                dessin.circle_filled(point(x, y), r * 0.3, couleur);
            }
        }
    }
}
fn minutes(ms: u64) -> String {
    let secondes = ms / 1000;
    format!("{}:{:02}", secondes / 60, secondes % 60)
}

/// Charge la police choisie, fournie avec Windows ; Segoe UI complète les signes manquants.
fn charger_polices(ctx: &egui::Context) {
    let options = reglages::actuels();
    let defaut = reglages::POLICES[0];
    let mut police = reglages::POLICES
        .into_iter()
        .find(|p| p.0 == options.police)
        .unwrap_or(defaut);
    // En GTA VI, des titres bien épais, sauf si une autre police est choisie.
    if options.theme == Theme::Gta && police == defaut {
        police.2 = "seguibl.ttf";
    }
    let mut polices = FontDefinitions::default();
    let secours = polices.families[&FontFamily::Proportional].clone();
    let famille_titre = FontFamily::Name("titre".into());
    polices.families.insert(famille_titre.clone(), secours);
    // Chaque police passe devant les précédentes : la choisie vient donc en dernier.
    for (_, normal, gras) in [defaut, police] {
        for (fichier, famille) in [
            (normal, FontFamily::Proportional),
            (gras, famille_titre.clone()),
        ] {
            if !polices.font_data.contains_key(fichier) {
                let Ok(donnees) = std::fs::read(format!(r"C:\Windows\Fonts\{fichier}")) else {
                    continue;
                };
                polices
                    .font_data
                    .insert(fichier.into(), Arc::new(FontData::from_owned(donnees)));
            }
            let famille = polices.families.entry(famille).or_default();
            famille.retain(|nom| nom != fichier);
            famille.insert(0, fichier.into());
        }
    }
    // Les signes que la police n'a pas (flèches, notes, étoiles…) : ceux de Windows.
    const SIGNES: &str = "seguisym.ttf";
    if let Ok(donnees) = std::fs::read(format!(r"C:\Windows\Fonts\{SIGNES}")) {
        let donnees = Arc::new(FontData::from_owned(donnees));
        polices.font_data.insert(SIGNES.into(), donnees);
        for famille in polices.families.values_mut() {
            famille.insert(1.min(famille.len()), SIGNES.into());
        }
    }
    // Devant les autres : elles servent encore pour les alphabets qu'elle n'a pas.
    if options.theme == Theme::Minecraft && options.pixels {
        for (nom, gras, famille) in [
            ("pixels", false, FontFamily::Proportional),
            ("pixels gras", true, famille_titre),
        ] {
            let donnees = Arc::new(FontData::from_owned(pixels::police(gras)));
            polices.font_data.insert(nom.into(), donnees);
            let famille = polices.families.entry(famille).or_default();
            famille.insert(0, nom.into());
        }
    }
    ctx.set_fonts(polices);
}

fn appliquer_style(ctx: &egui::Context) {
    let (clair, systeme) = if theme::aero() {
        (egui::Theme::Light, egui::SystemTheme::Light)
    } else {
        (egui::Theme::Dark, egui::SystemTheme::Dark)
    };
    ctx.set_theme(clair);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(systeme));
    ctx.global_style_mut(|style| {
        style.spacing.slider_rail_height = 4.0;
        style.spacing.menu_margin = Margin::same(6);
        style.interaction.selectable_labels = false;
        let v = &mut style.visuals;
        v.override_text_color = Some(theme::texte());
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.panel_fill = Color32::TRANSPARENT;
        // Les menus restent opaques, pour bien se lire.
        v.window_fill = theme::menu();
        v.window_stroke = Stroke::new(1.0, filet());
        v.menu_corner_radius = CornerRadius::same(theme::coin(ARRONDI_MENU as u8));
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.selection.bg_fill = accent();
        v.widgets.inactive.bg_fill = theme::rail();
        for etat in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            etat.fg_stroke = Stroke::new(1.0, theme::texte());
        }
    });
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--version") {
        maj::dire_version();
        return Ok(());
    }
    maj::attendre_la_precedente();
    let demo = std::env::args().any(|a| a == "--demo");
    reglages::charger();
    if !demo && installation::necessaire() {
        return installation::ouvrir_assistant();
    }
    // Gardé jusqu'à la fin de `main` : sa disparition arrête Soloist.
    let moteur = (!demo).then(Moteur::demarrer);
    let soloist = moteur.as_ref().map(|m| m.chemin().unwrap_or_default());
    if let Some(chemin) = &soloist {
        sorties::demarrer(chemin.clone());
        egaliseur::demarrer(chemin.clone());
    }
    let memoire = moteur::suivre_memoire(soloist.clone());
    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../assets/ondine.png"));

    let mut fenetre = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_transparent(true)
        // Pour mesurer la fluidité sans le focus, et sans déranger.
        .with_active(std::env::var_os("ONDINE_MESURE").is_none())
        .with_inner_size(mini::FENETRE)
        .with_min_inner_size(mini::MINIMUM);
    if let Ok(icone) = icone {
        fenetre = fenetre.with_icon(icone);
    }
    let options = eframe::NativeOptions {
        viewport: fenetre,
        ..Default::default()
    };
    eframe::run_native(
        "Ondine",
        options,
        Box::new(move |cc| Ok(Box::new(Ondine::new(cc, soloist, memoire)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_les_titres_aimes() {
        let etat = |uri: &str, contexte: &str| {
            let mut etat = Etat::demo();
            etat.contexte = contexte.into();
            etat.morceau = Some(Morceau {
                uri: uri.into(),
                ..Morceau::default()
            });
            etat
        };
        let lances = AimesLances {
            uris: HashSet::from(["a".to_string()]),
            contexte_avant: "spotify:playlist:avant".into(),
        };
        let vus = |uri, contexte| aimes_en_cours(&etat(uri, contexte), Some(&lances));
        assert!(vus("a", "") && vus("a", "spotify:playlist:avant"));
        // La suite automatique, ou une autre playlist lancée depuis le téléphone.
        assert!(!vus("b", "") && !vus("a", "spotify:playlist:autre"));
        // Lancés depuis l'appli Spotify.
        assert!(aimes_en_cours(
            &etat("b", "spotify:user:x:collection"),
            None
        ));
        assert!(!aimes_en_cours(&etat("a", ""), None));
        assert!(!aimes_en_cours(&Etat::default(), Some(&lances)));
    }

    #[test]
    fn le_trait_des_colonnes_attend_une_seconde() {
        let ctx = egui::Context::default();
        let ecran = Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 700.0));
        // Une image à ce moment-là, la souris ici : le trait est-il dessiné ?
        let image = |temps: f64, x: f32| {
            let entree = egui::RawInput {
                screen_rect: Some(ecran),
                time: Some(temps),
                events: vec![egui::Event::PointerMoved(pos2(x, 300.0))],
                ..egui::RawInput::default()
            };
            let mut sortie = ctx.run_ui(entree, |ui| poignees_colonnes(ui, ecran, 246.0, 940.0));
            sortie.textures_delta.clear();
            sortie
                .shapes
                .iter()
                .any(|s| matches!(s.shape, Shape::LineSegment { .. }))
        };
        for temps in [0.0, 0.1, 0.5, 1.0] {
            assert!(!image(temps, 246.0), "trop tôt : {temps}");
        }
        image(1.2, 246.0);
        assert!(image(1.4, 246.0));
        // La souris part : il s'efface, et il faut de nouveau attendre.
        for temps in [1.5, 1.7, 1.9] {
            image(temps, 600.0);
        }
        assert!(!image(2.0, 246.0) && !image(2.5, 246.0));
    }

    #[test]
    fn artistes_soulignes_au_survol() {
        let ctx = egui::Context::default();
        let lien = |nom: &str| Artiste {
            nom: nom.into(),
            uri: format!("spotify:artist:{nom}"),
        };
        let morceau = Morceau {
            artistes: "Premier, Second".into(),
            liens_artistes: vec![lien("Premier"), lien("Second")],
            ..Morceau::default()
        };
        let zone = Rect::from_min_size(pos2(50.0, 50.0), vec2(200.0, 52.0));
        let mut temps = 0.0;
        // Une image avec ces gestes : le trait dessiné, et la page demandée.
        let mut image = |events: Vec<egui::Event>| {
            temps += 0.1;
            let entree = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(temps),
                events,
                ..egui::RawInput::default()
            };
            let mut actions = Vec::new();
            let mut sortie = ctx.run_ui(entree, |ui| {
                sous_titre_artistes(ui, egui::Id::unique("essai"), zone, &morceau, &mut actions);
            });
            sortie.textures_delta.clear();
            let trait_ = sortie.shapes.iter().find_map(|s| match s.shape {
                Shape::LineSegment { points, .. } => Some((points[0].x, points[1].x)),
                _ => None,
            });
            let page = actions.into_iter().find_map(|a| match a {
                Action::Ouvrir(page) => Some(page.nom().to_string()),
                _ => None,
            });
            (trait_, page)
        };
        let aller = |x: f32| vec![egui::Event::PointerMoved(pos2(x, zone.center().y + 10.0))];
        let clic = |pressed, x: f32| {
            vec![egui::Event::PointerButton {
                pos: pos2(x, zone.center().y + 10.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        assert_eq!(image(aller(300.0)).0, None);
        image(aller(55.0));
        let (debut, fin) = image(aller(55.0)).0.expect("le premier est souligné");
        assert_eq!(debut, 50.0);
        // Le second commence après la virgule, et a son propre trait.
        let x = fin + 12.0;
        image(aller(x));
        let second = image(aller(x)).0.expect("le second est souligné");
        assert!(second.0 > fin);
        image(clic(true, x));
        assert_eq!(image(clic(false, x)).1.as_deref(), Some("Second"));
        // Ailleurs : plus de trait.
        image(aller(300.0));
        assert_eq!(image(aller(300.0)).0, None);
    }

    #[test]
    fn titres_trouves() {
        let mut liste = Vec::new();
        for n in (0..25).chain([20]) {
            let uri = format!("spotify:track:{n}");
            noter_trouve(
                &mut liste,
                Morceau {
                    uri,
                    ..Morceau::default()
                },
            );
        }
        let debut: Vec<&str> = liste.iter().take(3).map(|m| m.uri.as_str()).collect();
        assert_eq!(
            debut,
            ["spotify:track:20", "spotify:track:24", "spotify:track:23"]
        );
        assert_eq!(liste.len(), 20);
    }

    #[test]
    fn historique_de_recherche() {
        let mut liste = Vec::new();
        // Tapé d'un trait : une seule recherche reste.
        noter_recherche(&mut liste, "boo", false);
        noter_recherche(&mut liste, "Booba", true);
        assert_eq!(liste, ["Booba"]);
        noter_recherche(&mut liste, "a-ha", true);
        // Plus tard, un mot plus court est une vraie recherche.
        noter_recherche(&mut liste, "boo", false);
        noter_recherche(&mut liste, "A-HA", false);
        assert_eq!(liste, ["A-HA", "boo", "Booba"]);
    }
}
