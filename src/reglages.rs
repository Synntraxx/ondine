//! Les réglages d'apparence, et la page qui permet de les changer.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU32};

use serde::{Deserialize, Serialize};

use super::*;
use crate::ondes::{Forme, Place};
use crate::{double, maj};

/// Les entrées du menu de gauche : (clé, nom).
pub const MENU_GAUCHE: [(&str, &str); 5] = [
    ("accueil", "Accueil"),
    ("aimes", "Titres aimés"),
    ("albums", "Albums"),
    ("compte", "Mon compte"),
    ("reglages", "Réglages"),
];
/// Les boutons de la barre de lecture.
const COMMANDES: [(&str, &str); 5] = [
    ("aleatoire", "Lecture aléatoire"),
    ("precedent", "Précédent"),
    ("lecture", "Lecture / pause"),
    ("suivant", "Suivant"),
    ("repeter", "Répéter"),
];
/// (nom, fichier normal, fichier des titres), dans le dossier des polices de Windows.
pub const POLICES: [(&str, &str, &str); 8] = [
    ("Segoe UI", "segoeui.ttf", "seguisb.ttf"),
    ("Bahnschrift", "bahnschrift.ttf", "bahnschrift.ttf"),
    ("Calibri", "calibri.ttf", "calibrib.ttf"),
    ("Verdana", "verdana.ttf", "verdanab.ttf"),
    ("Trebuchet", "trebuc.ttf", "trebucbd.ttf"),
    ("Georgia", "georgia.ttf", "georgiab.ttf"),
    ("Consolas", "consola.ttf", "consolab.ttf"),
    ("Comic Sans", "comic.ttf", "comicbd.ttf"),
];
const COULEURS: [(&str, [u8; 3]); 8] = [
    ("Menthe", [52, 211, 140]),
    ("Bleu", [90, 169, 255]),
    ("Violet", [167, 139, 250]),
    ("Rose", [244, 114, 182]),
    ("Rouge", [248, 113, 113]),
    ("Orange", [251, 146, 60]),
    ("Jaune", [250, 204, 21]),
    ("Blanc", [235, 232, 230]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    pub couleur: [u8; 3],
    /// La progression, le volume et le spectre prennent la couleur de la pochette.
    pub couleur_pochette: bool,
    /// Les boutons, les cœurs et le logo aussi.
    pub boutons_pochette: bool,
    pub police: String,
    pub logo: bool,
    pub leger: bool,
    pub menu: Vec<String>,
    pub menu_cache: Vec<String>,
    pub commandes: Vec<String>,
    pub commandes_cachees: Vec<String>,
    pub spectre_place: Place,
    pub spectre_forme: Forme,
    /// Petites barres à côté de la playlist en cours.
    pub mini_spectre: bool,
    /// Barres de défilement.
    pub barres: bool,
    pub bordures: bool,
    /// Compteurs en haut à droite.
    pub ram: bool,
    pub images: bool,
    pub garder_recherches: bool,
    /// Regarder sur GitHub, au lancement, s'il y a une nouvelle version.
    pub maj_auto: bool,
    /// Largeur des colonnes de gauche et de droite.
    pub largeurs: [f32; 2],
    /// Deuxième appareil où sort la musique ; vide si on n'en veut pas.
    pub sortie2: String,
    pub sortie2_nom: String,
    /// En pour cent.
    pub sortie2_volume: f32,
    /// En millièmes de seconde.
    pub sortie2_retard: f32,
}

const RETARD_MAX: f32 = 500.0;
const LARGEURS: [f32; 2] = [246.0, 300.0];
const LIMITES: [std::ops::RangeInclusive<f32>; 2] = [200.0..=400.0, 240.0..=460.0];
/// Place toujours laissée à la page du milieu.
const MILIEU: f32 = 400.0;

impl Default for Reglages {
    fn default() -> Self {
        let cles = |liste: &[(&str, &str)]| liste.iter().map(|(cle, _)| cle.to_string()).collect();
        Self {
            couleur: COULEURS[0].1,
            couleur_pochette: true,
            boutons_pochette: true,
            police: POLICES[0].0.into(),
            logo: true,
            leger: false,
            menu: cles(&MENU_GAUCHE),
            menu_cache: Vec::new(),
            commandes: cles(&COMMANDES),
            commandes_cachees: Vec::new(),
            spectre_place: Place::default(),
            spectre_forme: Forme::default(),
            mini_spectre: true,
            barres: true,
            bordures: true,
            ram: true,
            images: true,
            garder_recherches: true,
            maj_auto: true,
            largeurs: LARGEURS,
            sortie2: String::new(),
            sortie2_nom: String::new(),
            sortie2_volume: 100.0,
            sortie2_retard: 0.0,
        }
    }
}

static ACTUELS: RwLock<Option<Arc<Reglages>>> = RwLock::new(None);
// Lus à chaque image, partout : plus simples et plus rapides que le verrou.
static COULEUR: AtomicU32 = AtomicU32::new(0x0034_D38C);
/// Celle qu'on voit en ce moment : la principale, ou celle de la pochette.
static AFFICHEE: AtomicU32 = AtomicU32::new(0x0034_D38C);
static LEGER: AtomicBool = AtomicBool::new(false);
static BORDURES: AtomicBool = AtomicBool::new(true);
/// Des changements attendent d'être écrits sur le disque.
static A_ECRIRE: AtomicBool = AtomicBool::new(false);

/// Couleur des boutons, des cœurs et de ce qui est choisi.
pub fn accent() -> Color32 {
    lire_couleur(&AFFICHEE)
}

/// Couleur choisie dans les réglages.
pub fn principale() -> Color32 {
    lire_couleur(&COULEUR)
}

/// Change la couleur affichée, à chaque image : elle suit la pochette en douceur.
pub fn teinter(couleur: Color32) {
    let [r, v, b, _] = couleur.to_array();
    AFFICHEE.store(u32::from_be_bytes([0, r, v, b]), Ordering::Relaxed);
}

fn lire_couleur(ou: &AtomicU32) -> Color32 {
    let [_, r, v, b] = ou.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, v, b)
}

/// Couleur lisible posée sur la couleur principale.
pub fn sur_accent() -> Color32 {
    let [r, v, b, _] = accent().to_array().map(f32::from);
    if r * 0.299 + v * 0.587 + b * 0.114 > 110.0 {
        NOIR
    } else {
        Color32::WHITE
    }
}

pub fn leger() -> bool {
    LEGER.load(Ordering::Relaxed)
}

/// Couleur des traits fins, invisible si les bordures sont cachées.
pub fn filet() -> Color32 {
    if BORDURES.load(Ordering::Relaxed) {
        FILET
    } else {
        Color32::TRANSPARENT
    }
}

pub fn actuels() -> Arc<Reglages> {
    ACTUELS.read().unwrap().clone().unwrap_or_default()
}

/// À appeler une fois au démarrage.
pub fn charger() {
    let mut reglages: Reglages = stockage::lire("reglages").unwrap_or_default();
    completer(&mut reglages.menu, &MENU_GAUCHE);
    completer(&mut reglages.commandes, &COMMANDES);
    // Sans ce bouton, on ne pourrait plus revenir aux réglages.
    reglages.menu_cache.retain(|cle| cle != "reglages");
    for (largeur, limites) in reglages.largeurs.iter_mut().zip(LIMITES) {
        *largeur = largeur.clamp(*limites.start(), *limites.end());
    }
    reglages.sortie2_volume = reglages.sortie2_volume.clamp(0.0, 100.0);
    reglages.sortie2_retard = reglages.sortie2_retard.clamp(0.0, RETARD_MAX);
    retenir(reglages);
}

fn retenir(reglages: Reglages) {
    let [r, v, b] = reglages.couleur;
    let nouvelle = u32::from_be_bytes([0, r, v, b]);
    if COULEUR.swap(nouvelle, Ordering::Relaxed) != nouvelle {
        AFFICHEE.store(nouvelle, Ordering::Relaxed);
    }
    LEGER.store(reglages.leger, Ordering::Relaxed);
    BORDURES.store(reglages.bordures, Ordering::Relaxed);
    *ACTUELS.write().unwrap() = Some(Arc::new(reglages));
}

/// Écrit les changements, une fois la souris relâchée : un curseur en fait des dizaines.
pub fn enregistrer(ctx: &egui::Context) {
    if A_ECRIRE.load(Ordering::Relaxed) && !ctx.input(|i| i.pointer.any_down()) {
        A_ECRIRE.store(false, Ordering::Relaxed);
        stockage::ecrire("reglages", &*actuels());
    }
}

/// Largeurs des deux colonnes, réduites si la fenêtre est trop petite.
pub fn colonnes(total: f32) -> [f32; 2] {
    let [gauche, droite] = actuels().largeurs;
    let part = ((total - MILIEU) / (gauche + droite)).clamp(0.1, 1.0);
    [(gauche * part).round(), (droite * part).round()]
}

/// Change la largeur d'une colonne ; sans `voulue`, lui rend sa taille d'origine.
pub fn elargir(a_gauche: bool, voulue: Option<f32>, actuelles: [f32; 2], total: f32) {
    let (i, autre) = if a_gauche { (0, 1) } else { (1, 0) };
    let mut r = (*actuels()).clone();
    // Ce qui est affiché fait foi : la fenêtre a pu réduire les colonnes.
    r.largeurs = actuelles;
    let place = (total - MILIEU - actuelles[autre]).max(*LIMITES[i].start());
    r.largeurs[i] = voulue
        .unwrap_or(LARGEURS[i])
        .clamp(*LIMITES[i].start(), *LIMITES[i].end())
        .min(place);
    retenir(r);
    A_ECRIRE.store(true, Ordering::Relaxed);
}

/// Un fichier ancien ou modifié à la main : chaque bouton doit être là, une seule fois.
fn completer(ordre: &mut Vec<String>, connus: &[(&str, &str)]) {
    let mut vus = HashSet::new();
    ordre.retain(|cle| connus.iter().any(|(c, _)| c == cle) && vus.insert(cle.clone()));
    for (cle, _) in connus {
        if !vus.contains(*cle) {
            ordre.push(cle.to_string());
        }
    }
}

// --- La page ---

pub fn page(ui: &mut egui::Ui, recherches: &[String], actions: &mut Actions) {
    let avant = actuels();
    let mut r = (*avant).clone();
    ui.label(RichText::new("Réglages").font(titre(28.0)));
    ui.add_space(12.0);
    defilement::vertical(ui, "reglages", |ui, zone| {
        zone.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            section(ui, "Couleur");
            couleurs(ui, &mut r);
            option(
                ui,
                "Accorder les barres à la pochette",
                "Progression, volume et spectre prennent la couleur du morceau.",
                &mut r.couleur_pochette,
            );
            option(
                ui,
                "Accorder les boutons à la pochette",
                "J'aime, lecture, logo… Sans ça, ils gardent la couleur choisie au-dessus.",
                &mut r.boutons_pochette,
            );

            section(ui, "Police");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (nom, ..) in POLICES {
                    if pages::bouton_texte(ui, nom, r.police == nom) {
                        r.police = nom.into();
                    }
                }
            });

            section(ui, "Spectre");
            choix(
                ui,
                &mut r.spectre_place,
                &[
                    (Place::Petit, "À côté du temps"),
                    (Place::Entier, "Dans tout le lecteur"),
                    (Place::Cache, "Caché"),
                ],
            );
            if r.spectre_place != Place::Cache {
                choix(
                    ui,
                    &mut r.spectre_forme,
                    &[
                        (Forme::Barres, "Barres"),
                        (Forme::Miroir, "Miroir"),
                        (Forme::Vague, "Vague"),
                        (Forme::Points, "Points"),
                    ],
                );
            }
            option(
                ui,
                "Mini spectre des playlists",
                "À gauche, à côté de la playlist ou des titres aimés que tu écoutes.",
                &mut r.mini_spectre,
            );

            section(ui, "Double sortie");
            double_sortie(ui, &mut r);

            section(ui, "Affichage");
            option(
                ui,
                "Afficher le logo",
                "Le nom « Ondine » en haut à gauche.",
                &mut r.logo,
            );
            option(
                ui,
                "Afficher les bordures",
                "Les traits fins entre les colonnes, les titres et autour des cartes.",
                &mut r.bordures,
            );
            option(
                ui,
                "Afficher les barres de défilement",
                "Sans elles, il reste la molette et les flèches.",
                &mut r.barres,
            );
            option(
                ui,
                "Afficher la mémoire",
                "Le compteur de RAM, en haut à droite.",
                &mut r.ram,
            );
            option(
                ui,
                "Afficher les images par seconde",
                "La fluidité, en haut à droite.",
                &mut r.images,
            );
            option(
                ui,
                "Thème ultra léger",
                "Fond uni, sans flou ni spectre : moins de mémoire et de processeur.",
                &mut r.leger,
            );

            section(ui, "Taille des colonnes");
            aide(ui, "Tu peux aussi tirer les traits entre les colonnes. Un double-clic remet la taille.");
            for (i, nom) in ["Gauche", "Droite"].into_iter().enumerate() {
                ligne_curseur(ui, nom, &mut r.largeurs[i], LIMITES[i].clone(), "");
            }

            section(ui, "Menu de gauche");
            aide(ui, "Les flèches changent l'ordre, l'œil affiche ou cache.");
            ordre(ui, &mut r.menu, &MENU_GAUCHE, &mut r.menu_cache);
            section(ui, "Boutons de lecture");
            ordre(ui, &mut r.commandes, &COMMANDES, &mut r.commandes_cachees);

            section(ui, "Historique de recherche");
            option(
                ui,
                "Retenir mes recherches",
                "Seulement sur ce PC. Un clic sur une recherche la relance.",
                &mut r.garder_recherches,
            );
            historique(ui, recherches, actions);

            section(ui, "Mises à jour");
            option(
                ui,
                "Mettre à jour Ondine toute seule",
                "Au lancement, elle prend la dernière version publiée sur GitHub.",
                &mut r.maj_auto,
            );
            mises_a_jour(ui, actions);

            ui.add_space(18.0);
            if pages::bouton_texte(ui, "Tout remettre par défaut", false) {
                r = Reglages::default();
            }
            ui.add_space(defilement::MARGE_BASSE);
        })
    });
    if r != *avant {
        let police = r.police != avant.police;
        let style = r.couleur != avant.couleur || r.bordures != avant.bordures;
        retenir(r);
        A_ECRIRE.store(true, Ordering::Relaxed);
        if police {
            charger_polices(ui.ctx());
        }
        if style {
            appliquer_style(ui.ctx());
        }
        ui.ctx().request_repaint();
    }
}

fn section(ui: &mut egui::Ui, nom: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(nom).font(titre(18.0)));
    ui.add_space(4.0);
}

fn aide(ui: &mut egui::Ui, texte: &str) {
    ui.label(RichText::new(texte).size(12.5).color(DISCRET));
    ui.add_space(2.0);
}

/// La version actuelle, et où en est la mise à jour.
fn mises_a_jour(ui: &mut egui::Ui, actions: &mut Actions) {
    let etat = maj::etat();
    let suite = match &etat {
        maj::Etat::Repos => String::new(),
        maj::Etat::Recherche => "recherche d'une nouvelle version…".into(),
        maj::Etat::AJour => "c'est la dernière.".into(),
        maj::Etat::Telechargement(version, part) => {
            format!("téléchargement de la {version}, {:.0} %", part * 100.0)
        }
        maj::Etat::Prete(version) => format!("la {version} est prête."),
        maj::Etat::Erreur(erreur) => format!("mise à jour impossible : {erreur}."),
    };
    let lien = if suite.is_empty() { "" } else { " : " };
    aide(ui, &format!("Version {}{lien}{suite}", maj::ACTUELLE));
    if matches!(etat, maj::Etat::Prete(_)) && pages::bouton_texte(ui, "Relancer Ondine", true) {
        actions.push(Action::Relancer);
    }
}

/// Un nom, un curseur, et sa valeur. Le curseur rétrécit avec la fenêtre.
fn ligne_curseur(
    ui: &mut egui::Ui,
    nom: &str,
    valeur: &mut f32,
    plage: std::ops::RangeInclusive<f32>,
    unite: &str,
) {
    ui.horizontal(|ui| {
        let (place, _) = ui.allocate_exact_size(vec2(66.0, 24.0), Sense::hover());
        let police = FontId::proportional(14.0);
        ecrire(
            ui,
            place.left_center(),
            Align::Min,
            nom,
            police.clone(),
            TEXTE,
        );
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 260.0);
        curseur(ui, valeur, plage, true, accent());
        if !unite.is_empty() {
            let (place, _) = ui.allocate_exact_size(vec2(54.0, 24.0), Sense::hover());
            let texte = format!("{valeur:.0} {unite}");
            ecrire(ui, place.left_center(), Align::Min, &texte, police, DISCRET);
        }
    });
}

/// Le panneau du bouton « Double sortie », dans la barre de lecture.
pub fn panneau_sortie(ui: &mut egui::Ui) {
    let avant = actuels();
    let mut r = (*avant).clone();
    ui.set_width(340.0);
    Frame::NONE
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            // Les menus étirent leurs textes d'un bord à l'autre : pas ici.
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Double sortie").font(titre(16.0)));
                // Certains PC ont dix appareils : la liste défile, les curseurs restent visibles.
                ScrollArea::vertical()
                    .max_height(230.0)
                    // Sinon le panneau garde la taille qu'il avait avant de connaître les appareils.
                    .min_scrolled_height(230.0)
                    .show(ui, |ui| choix_appareil(ui, &mut r));
                reglages_sortie(ui, &mut r);
            });
        });
    if r != *avant {
        retenir(r);
        A_ECRIRE.store(true, Ordering::Relaxed);
    }
}

/// Choix du deuxième appareil, de son volume et de son décalage.
fn double_sortie(ui: &mut egui::Ui, r: &mut Reglages) {
    aide(
        ui,
        "La musique sort sur la sortie de Windows, et aussi sur l'appareil choisi ici.",
    );
    choix_appareil(ui, r);
    reglages_sortie(ui, r);
}

fn choix_appareil(ui: &mut egui::Ui, r: &mut Reglages) {
    let ctx = ui.ctx().clone();
    let appareils = double::appareils(move || ctx.request_repaint());
    // Un appareil qu'on vient de brancher doit apparaître tout seul.
    ui.ctx().request_repaint_after(Duration::from_secs(3));
    if let Some(principal) = appareils.iter().find(|a| a.principal) {
        aide(ui, &format!("Sortie de Windows : {}", principal.nom));
    }
    if ligne_appareil(ui, "Aucune", r.sortie2.is_empty()) {
        r.sortie2.clear();
        r.sortie2_nom.clear();
    }
    for appareil in appareils.iter().filter(|a| !a.principal) {
        if ligne_appareil(ui, &appareil.nom, r.sortie2 == appareil.id) {
            r.sortie2 = appareil.id.clone();
            r.sortie2_nom = appareil.nom.clone();
        }
    }
    let connu = appareils.is_empty() || appareils.iter().any(|a| a.id == r.sortie2);
    if !r.sortie2.is_empty() && !connu {
        // Débranché : il reprendra tout seul à son retour.
        ligne_appareil(ui, &format!("{} (débranché)", r.sortie2_nom), true);
    }
}

fn reglages_sortie(ui: &mut egui::Ui, r: &mut Reglages) {
    if r.sortie2.is_empty() {
        return;
    }
    if let Some(probleme) = double::probleme() {
        ui.label(RichText::new(format!("Ça ne joue pas : {probleme}.")).color(accent()));
    }
    ui.add_space(4.0);
    ligne_curseur(ui, "Volume", &mut r.sortie2_volume, 0.0..=100.0, "%");
    ligne_curseur(ui, "Retard", &mut r.sortie2_retard, 0.0..=RETARD_MAX, "ms");
    aide(
        ui,
        "Un écho entre les deux ? Mets l'appareil Bluetooth en sortie de Windows, puis monte le retard jusqu'à ce que l'écho disparaisse.",
    );
}

/// Un appareil, avec un rond plein s'il est choisi.
fn ligne_appareil(ui: &mut egui::Ui, nom: &str, choisi: bool) -> bool {
    let taille = vec2(ui.available_width().min(560.0), 38.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, choisi, nom));
    if choisi || reponse.hovered() || reponse.has_focus() {
        ui.painter().rect_filled(zone, ARRONDI_BOUTON, SURVOL);
    }
    let rond = pos2(zone.left() + 20.0, zone.center().y);
    let couleur = if choisi { accent() } else { DISCRET };
    ui.painter()
        .circle_stroke(rond, 7.5, Stroke::new(1.7, couleur));
    if choisi {
        ui.painter().circle_filled(rond, 4.0, couleur);
    }
    // La ligne du haut de `deux_lignes`, descendue au milieu : elle sait couper un nom trop long.
    let texte = Rect::from_min_max(zone.min + vec2(40.0, 0.0), zone.max - vec2(12.0, 0.0));
    deux_lignes(ui, texte.translate(vec2(0.0, 9.0)), nom, "", TEXTE);
    reponse.clicked()
}

/// Des boutons dont un seul est choisi.
fn choix<T: Copy + PartialEq>(ui: &mut egui::Ui, valeur: &mut T, possibles: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (possible, nom) in possibles {
            if pages::bouton_texte(ui, nom, valeur == possible) {
                *valeur = *possible;
            }
        }
    });
    ui.add_space(2.0);
}

/// Les recherches passées : un clic relance, la croix oublie.
fn historique(ui: &mut egui::Ui, recherches: &[String], actions: &mut Actions) {
    if recherches.is_empty() {
        aide(ui, "Aucune recherche pour l'instant.");
        return;
    }
    lignes_recherches(ui, recherches, actions);
    ui.add_space(6.0);
    if pages::bouton_texte(ui, "Effacer l'historique", false) {
        actions.push(Action::OublierRecherches);
    }
}

/// Une ligne par recherche.
fn lignes_recherches(ui: &mut egui::Ui, recherches: &[String], actions: &mut Actions) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for texte in recherches {
        let taille = vec2(ui.available_width().min(360.0), 36.0);
        let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
        let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
        reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texte));
        ui.painter().rect_filled(zone, ARRONDI_BOUTON, SURVOL);
        if reponse.contains_pointer() || reponse.has_focus() {
            ui.painter().rect_filled(zone, ARRONDI_BOUTON, SURVOL);
        }
        let loupe = pos2(zone.left() + 18.0, zone.center().y);
        dessiner_icone(ui, Icone::Loupe, loupe, 6.0, DISCRET);
        let place = zone.with_min_x(zone.left() + 36.0);
        let mut dedans = ui.new_child(
            UiBuilder::new()
                .id_salt(("recherche", texte))
                .max_rect(place.with_max_x(zone.right() - 6.0))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let croix = bouton(&mut dedans, Icone::Fermer, 26.0, None, DISCRET, "Oublier");
        dedans.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let nom = RichText::new(texte).font(titre(13.5));
            ui.add(Label::new(nom).truncate().sense(Sense::hover()));
        });
        if croix {
            actions.push(Action::OublierRecherche(texte.clone()));
        } else if reponse.clicked() {
            actions.push(Action::Rechercher(texte.clone()));
        }
    }
}

fn couleurs(ui: &mut egui::Ui, r: &mut Reglages) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (nom, valeur) in COULEURS {
            let (zone, reponse) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
            let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
            reponse.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nom));
            let [rouge, vert, bleu] = valeur;
            let couleur = Color32::from_rgb(rouge, vert, bleu);
            ui.painter().circle_filled(zone.center(), 12.0, couleur);
            if r.couleur == valeur || reponse.hovered() {
                ui.painter()
                    .circle_stroke(zone.center(), 16.0, Stroke::new(2.0, couleur));
            }
            if reponse.on_hover_text(nom).clicked() {
                r.couleur = valeur;
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("La tienne :").color(DISCRET));
        ui.color_edit_button_srgb(&mut r.couleur);
    });
    ui.add_space(4.0);
}

/// Une option avec son interrupteur. Toute la ligne est cliquable.
fn option(ui: &mut egui::Ui, nom: &str, aide: &str, valeur: &mut bool) {
    let largeur = ui.available_width().min(560.0);
    // Dans une petite fenêtre, l'explication passe sur deux lignes.
    let petite = FontId::proportional(12.0);
    let explication = ui.painter().layout(
        aide.to_string(),
        petite.clone(),
        DISCRET,
        (largeur - 64.0).max(80.0),
    );
    let taille = vec2(largeur, 36.0 + explication.size().y);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *valeur, nom));
    if reponse.clicked() {
        *valeur = !*valeur;
    }
    let haut = zone.left_top() + vec2(0.0, 17.0);
    ecrire(ui, haut, Align::Min, nom, titre(14.0), TEXTE);
    let sous = haut + vec2(0.0, 19.0 - milieu_majuscules(ui, &petite));
    ui.painter().galley(sous, explication, DISCRET);
    let part = ui.ctx().animate_bool(reponse.id, *valeur);
    let rail = Rect::from_center_size(pos2(zone.right() - 22.0, zone.center().y), vec2(42.0, 24.0));
    let fond = RAIL.lerp_to_gamma(accent(), part);
    ui.painter().rect_filled(rail, 12, fond);
    let x = egui::lerp(rail.left() + 12.0..=rail.right() - 12.0, part);
    ui.painter()
        .circle_filled(pos2(x, rail.center().y), 9.0, TEXTE);
}

/// Une liste dont chaque ligne peut monter, descendre ou être cachée.
fn ordre(
    ui: &mut egui::Ui,
    liste: &mut Vec<String>,
    connus: &[(&str, &str)],
    caches: &mut Vec<String>,
) {
    let mut echange = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    for (i, cle) in liste.iter().enumerate() {
        let nom = connus.iter().find(|(c, _)| c == cle).map_or("", |c| c.1);
        let taille = vec2(ui.available_width().min(360.0), 38.0);
        let (zone, _) = ui.allocate_exact_size(taille, Sense::hover());
        ui.painter().rect_filled(zone, ARRONDI_BOUTON, SURVOL);
        let cache = caches.contains(cle);
        let couleur = if cache { RAIL } else { TEXTE };
        let place = pos2(zone.left() + 14.0, zone.center().y);
        ecrire(ui, place, Align::Min, nom, titre(13.5), couleur);
        let mut boutons = ui.new_child(
            UiBuilder::new()
                .id_salt(("ordre", cle))
                .max_rect(zone.shrink2(vec2(6.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        boutons.spacing_mut().item_spacing.x = 2.0;
        let mut fleche = |icone, possible, aide, autre: usize| {
            boutons.add_enabled_ui(possible, |ui| {
                if bouton(ui, icone, 28.0, None, TEXTE, aide) {
                    echange = Some((i, autre));
                }
            });
        };
        fleche(Icone::Bas, i + 1 < liste.len(), "Descendre", i + 1);
        fleche(Icone::Haut, i > 0, "Monter", i.saturating_sub(1));
        // Les réglages restent toujours accessibles.
        let aide = if cache { "Afficher" } else { "Cacher" };
        if cle != "reglages" && bouton(&mut boutons, Icone::Oeil(!cache), 28.0, None, DISCRET, aide)
        {
            if cache {
                caches.retain(|c| c != cle);
            } else {
                caches.push(cle.clone());
            }
        }
    }
    if let Some((a, b)) = echange {
        liste.swap(a, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordre_repare() {
        // Un bouton inconnu, un doublon et des oublis : tout est remis d'aplomb.
        let mut ordre: Vec<String> = ["suivant", "inconnu", "suivant", "lecture"]
            .map(String::from)
            .to_vec();
        completer(&mut ordre, &COMMANDES);
        assert_eq!(
            ordre,
            ["suivant", "lecture", "aleatoire", "precedent", "repeter"]
        );
        // Un vieux fichier, sans tous les réglages, reste lisible.
        let r: Reglages = serde_json::from_str(r#"{"leger":true}"#).unwrap();
        assert!(r.leger && r.logo && r.bordures && r.commandes.len() == 5);
    }
}
