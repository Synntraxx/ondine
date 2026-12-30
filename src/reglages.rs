//! Les réglages d'apparence, et la page qui permet de les changer.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU32};

use serde::{Deserialize, Serialize};

use super::*;
use crate::aero::Decor;
use crate::egaliseur::{self, Egalisation};
use crate::ondes::{Forme, Place, Vue};
use crate::raccourcis::{self, Raccourcis};
use crate::theme::Theme;
use crate::{maj, moteur, sorties};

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
    ("Segoe UI", "seguisb.ttf", "seguisb.ttf"),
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum StyleFond {
    /// La pochette, très floue.
    #[default]
    Pochette,
    /// Un dégradé de sa couleur.
    Couleur,
    /// Toujours le même gris foncé.
    Uni,
}

/// Arrondi du lecteur flottant : de celui des fenêtres de Windows 11 à une pilule.
const ARRONDIS: std::ops::RangeInclusive<f32> = 8.0..=40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum StyleLecteur {
    /// Collé en bas, la progression sur toute la largeur.
    Classique,
    /// Une carte aux coins ronds, détachée des bords.
    Flottant,
    /// La progression sous les boutons, entre les deux temps.
    Centre,
    #[default]
    FlottantCentre,
    /// Plus fin.
    Compact,
}

impl StyleLecteur {
    pub fn flottant(self) -> bool {
        matches!(self, Self::Flottant | Self::FlottantCentre)
    }

    pub fn centre(self) -> bool {
        matches!(self, Self::Centre | Self::FlottantCentre)
    }

    /// Place prise en bas de la fenêtre, marges comprises.
    pub fn hauteur(self) -> f32 {
        match self {
            Self::Classique => 88.0,
            Self::Flottant => 100.0,
            Self::Centre => 96.0,
            Self::FlottantCentre => 112.0,
            Self::Compact => 62.0,
        }
    }

    pub fn arrondi(self) -> f32 {
        if self.flottant() {
            actuels().arrondi
        } else {
            0.0
        }
    }

    /// La pochette suit les coins du lecteur.
    pub fn arrondi_pochette(self) -> u8 {
        (self.arrondi() * 0.55).clamp(8.0, 18.0) as u8
    }

    /// Le lecteur lui-même, dans la place qui lui est réservée.
    pub fn cadre(self, place: Rect) -> Rect {
        if self.flottant() {
            Rect::from_min_max(place.min + vec2(14.0, 4.0), place.max - vec2(14.0, 14.0))
        } else {
            place
        }
    }

    /// Largeur de la ligne de progression quand elle est au milieu.
    pub fn ligne_centrale(largeur: f32) -> f32 {
        (largeur * 0.32).clamp(228.0, 520.0) - 92.0
    }

    /// Où dessiner la progression : la ligne est en haut de cette zone.
    pub fn progression(self, place: Rect) -> Rect {
        let cadre = self.cadre(place);
        let ligne = if self.centre() {
            let largeur = Self::ligne_centrale(cadre.width());
            let milieu = pos2(cadre.center().x, cadre.center().y + 30.0);
            Rect::from_center_size(milieu, vec2(largeur, 0.0))
        } else if self.flottant() {
            let ligne = cadre.shrink2(vec2(22.0, 8.0));
            ligne.with_max_y(ligne.top())
        } else {
            cadre.with_max_y(cadre.top())
        };
        ligne.with_max_y(ligne.top() + 14.0)
    }
}

/// Le même volume pour tous les titres : c'est Soloist qui s'en charge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Normalisation {
    /// Ce qui a été choisi dans l'appli Spotify, ou la dernière fois.
    #[default]
    Spotify,
    Sans,
    Douce,
    Normale,
    Forte,
}

impl Normalisation {
    /// Son nom pour Soloist. Rien : il garde le choix qu'il connaît.
    pub fn option(self) -> Option<&'static str> {
        match self {
            Self::Spotify => None,
            Self::Sans => Some("off"),
            Self::Douce => Some("quiet"),
            Self::Normale => Some("normal"),
            Self::Forte => Some("loud"),
        }
    }
}

/// Un appareil où sort aussi la musique, en plus de la sortie de Windows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sortie {
    pub id: String,
    pub nom: String,
    /// En pour cent.
    pub volume: f32,
    /// En millièmes de seconde.
    pub retard: f32,
}

/// Le son du PC pendant qu'une enceinte AirPlay joue, avec son retard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SonPc {
    /// Il attend l'enceinte.
    #[default]
    Cale,
    Coupe,
    /// Il n'attend pas : on entend un écho.
    Direct,
}

/// Quatre avec celle de Windows : au-delà, le Bluetooth ne suit plus.
const SORTIES_MAX: usize = 3;

/// Force d'un effet du verre pour chaque élément, en pour cent de l'habituelle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Doses {
    pub lecteur: f32,
    pub entete: f32,
    pub menus: f32,
    /// Seulement pour l'ombre : les boutons ne sont jamais flous.
    pub boutons: f32,
}

impl Default for Doses {
    fn default() -> Self {
        Self {
            lecteur: 100.0,
            entete: 100.0,
            menus: 100.0,
            boutons: 100.0,
        }
    }
}

const DOSES: std::ops::RangeInclusive<f32> = 0.0..=200.0;

impl Doses {
    fn borner(&mut self) {
        for dose in [
            &mut self.lecteur,
            &mut self.entete,
            &mut self.menus,
            &mut self.boutons,
        ] {
            *dose = dose.clamp(*DOSES.start(), *DOSES.end());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    pub theme: Theme,
    /// Le paysage derrière Ondine, en Frutiger Aero. Chaque style garde le sien.
    pub decor: Decor,
    pub decor_minecraft: Decor,
    pub decor_gta: Decor,
    /// En Minecraft : des lettres en petits carrés, à la place de la police choisie.
    pub pixels: bool,
    pub couleur: [u8; 3],
    /// La progression, le volume et le spectre prennent la couleur de la pochette.
    pub couleur_pochette: bool,
    /// Les boutons, les cœurs et le logo aussi.
    pub boutons_pochette: bool,
    pub police: String,
    pub logo: bool,
    pub leger: bool,
    /// Ne rien dessiner quand on ne voit pas Ondine.
    pub veille: bool,
    pub animations: bool,
    pub fond: StyleFond,
    /// Force de la pochette ou de sa couleur dans le fond, en pour cent.
    pub fond_force: f32,
    /// Laisser voir, en flou, ce qu'il y a derrière la fenêtre.
    pub transparence: bool,
    pub lecteur: StyleLecteur,
    /// Coins du lecteur flottant.
    pub arrondi: f32,
    /// Colonnes de gauche et de droite réduites aux images.
    pub reduites: [bool; 2],
    pub menu: Vec<String>,
    pub menu_cache: Vec<String>,
    pub commandes: Vec<String>,
    pub commandes_cachees: Vec<String>,
    pub spectre_place: Place,
    pub spectre_forme: Forme,
    pub spectre_pochette: Vue,
    pub spectre_plein: Vue,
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
    /// Flou et ombre du verre.
    pub flous: Doses,
    pub ombres: Doses,
    pub egaliseur: Egalisation,
    pub normalisation: Normalisation,
    /// Couper la musique tous les soirs à cette heure, en minutes depuis minuit.
    pub minuteur_quotidien: bool,
    pub minuteur_heure: u16,
    pub raccourcis: Raccourcis,
    pub sorties: Vec<Sortie>,
    /// Appareils marqués d'une étoile : en haut de la liste.
    pub sorties_favorites: Vec<String>,
    /// Appareils décochés : leur volume et leur retard reviendront avec eux.
    sorties_connues: Vec<Sortie>,
    pub favorites_seules: bool,
    pub son_pc: SonPc,
    // L'ancienne double sortie, jusqu'à la 0.5 : reprise au démarrage, plus jamais écrite.
    #[serde(skip_serializing)]
    sortie2: String,
    #[serde(skip_serializing)]
    sortie2_nom: String,
    #[serde(skip_serializing)]
    sortie2_volume: f32,
    #[serde(skip_serializing)]
    sortie2_retard: f32,
}

const RETARD_MAX: f32 = 500.0;
const LARGEURS: [f32; 2] = [246.0, 300.0];
/// Largeur d'une colonne réduite.
pub const REDUITE: f32 = 72.0;
const LIMITES: [std::ops::RangeInclusive<f32>; 2] = [200.0..=400.0, 240.0..=460.0];
/// Place toujours laissée à la page du milieu.
const MILIEU: f32 = 400.0;

impl Default for Reglages {
    fn default() -> Self {
        let cles = |liste: &[(&str, &str)]| liste.iter().map(|(cle, _)| cle.to_string()).collect();
        Self {
            theme: Theme::default(),
            decor: Decor::default(),
            decor_minecraft: Decor::Plaine,
            decor_gta: Decor::Couchant,
            pixels: true,
            couleur: COULEURS[0].1,
            couleur_pochette: true,
            boutons_pochette: true,
            police: POLICES[0].0.into(),
            logo: true,
            leger: false,
            veille: true,
            animations: true,
            fond: StyleFond::default(),
            fond_force: 65.0,
            transparence: true,
            lecteur: StyleLecteur::default(),
            arrondi: 26.0,
            reduites: [false; 2],
            menu: cles(&MENU_GAUCHE),
            menu_cache: Vec::new(),
            commandes: cles(&COMMANDES),
            commandes_cachees: Vec::new(),
            spectre_place: Place::default(),
            spectre_forme: Forme::default(),
            spectre_pochette: Vue::default(),
            spectre_plein: Vue::default(),
            mini_spectre: true,
            barres: true,
            bordures: true,
            ram: true,
            images: true,
            garder_recherches: true,
            maj_auto: true,
            largeurs: LARGEURS,
            flous: Doses::default(),
            ombres: Doses::default(),
            egaliseur: Egalisation::default(),
            normalisation: Normalisation::default(),
            minuteur_quotidien: false,
            minuteur_heure: 23 * 60,
            raccourcis: Raccourcis::default(),
            sorties: Vec::new(),
            sorties_favorites: Vec::new(),
            sorties_connues: Vec::new(),
            favorites_seules: false,
            son_pc: SonPc::default(),
            sortie2: String::new(),
            sortie2_nom: String::new(),
            sortie2_volume: 100.0,
            sortie2_retard: 0.0,
        }
    }
}

impl Reglages {
    /// La forme du spectre dans une vue, ou rien s'il y est caché.
    pub fn forme_du_spectre(&self, vue: Vue) -> Option<Forme> {
        match vue {
            _ if self.leger => None,
            Vue::Cache => None,
            Vue::Forme(forme) => Some(forme),
            Vue::Pareil => (self.spectre_place != Place::Cache).then_some(self.spectre_forme),
        }
    }

    /// Le décor du style choisi.
    pub fn paysage(&self) -> Decor {
        match self.theme {
            Theme::Minecraft => self.decor_minecraft,
            Theme::Gta => self.decor_gta,
            Theme::Verre | Theme::Aero => self.decor,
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
    theme::lisible(Color32::from_rgb(r, v, b))
}

/// Couleur lisible posée sur la couleur principale.
pub fn sur_accent() -> Color32 {
    if theme::aero() {
        return Color32::WHITE;
    }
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
        theme::filet()
    } else {
        Color32::TRANSPARENT
    }
}

pub fn actuels() -> Arc<Reglages> {
    ACTUELS.read().unwrap().clone().unwrap_or_default()
}

/// Les réglages de cet appareil, s'il est choisi.
pub fn sortie(id: &str) -> Option<Sortie> {
    actuels().sorties.iter().find(|s| s.id == id).cloned()
}

#[cfg(test)]
pub fn essayer_egaliseur(egaliseur: Egalisation) {
    let mut r = (*actuels()).clone();
    r.egaliseur = egaliseur;
    retenir(r);
}

/// Une seule sortie, ou aucune si `id` est vide.
#[cfg(test)]
pub fn essayer_sortie(id: &str, volume: f32) {
    let mut r = (*actuels()).clone();
    r.sorties.clear();
    if !id.is_empty() {
        cocher(&mut r, id, "essai");
        r.sorties[0].volume = volume;
    }
    retenir(r);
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
    reglages.fond_force = reglages.fond_force.clamp(10.0, 100.0);
    reglages.arrondi = reglages.arrondi.clamp(*ARRONDIS.start(), *ARRONDIS.end());
    reglages.flous.borner();
    reglages.ombres.borner();
    reglages.egaliseur.borner();
    reglages.minuteur_heure %= 24 * 60;
    reprendre_sorties(&mut reglages);
    retenir(reglages);
}

/// Reprend l'ancienne double sortie, et répare ce qui dépasse.
fn reprendre_sorties(r: &mut Reglages) {
    let ancienne = Sortie {
        id: std::mem::take(&mut r.sortie2),
        nom: std::mem::take(&mut r.sortie2_nom),
        volume: r.sortie2_volume,
        retard: r.sortie2_retard,
    };
    if !ancienne.id.is_empty() && r.sorties.is_empty() {
        r.sorties.push(ancienne);
    }
    let mut vues = HashSet::new();
    r.sorties
        .retain(|s| !s.id.is_empty() && vues.insert(s.id.clone()));
    r.sorties.truncate(SORTIES_MAX);
    for sortie in &mut r.sorties {
        sortie.volume = sortie.volume.clamp(0.0, 100.0);
        sortie.retard = sortie.retard.clamp(0.0, RETARD_MAX);
    }
}

fn retenir(reglages: Reglages) {
    let [r, v, b] = reglages.couleur;
    let nouvelle = u32::from_be_bytes([0, r, v, b]);
    if COULEUR.swap(nouvelle, Ordering::Relaxed) != nouvelle {
        AFFICHEE.store(nouvelle, Ordering::Relaxed);
    }
    theme::choisir(reglages.theme);
    LEGER.store(reglages.leger, Ordering::Relaxed);
    BORDURES.store(reglages.bordures, Ordering::Relaxed);
    *ACTUELS.write().unwrap() = Some(Arc::new(reglages));
}

/// Remplace les réglages, depuis un panneau qui n'est pas sur cette page.
pub fn changer(r: Reglages) {
    if r != *actuels() {
        retenir(r);
        A_ECRIRE.store(true, Ordering::Relaxed);
    }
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
    let r = actuels();
    largeurs(r.largeurs, r.reduites, total)
}

fn largeurs(voulues: [f32; 2], reduites: [bool; 2], total: f32) -> [f32; 2] {
    // Une colonne réduite garde sa largeur ; les autres se partagent le reste.
    let somme = |choisies: bool| -> f32 {
        (0..2)
            .filter(|i| reduites[*i] == choisies)
            .map(|i| if choisies { REDUITE } else { voulues[i] })
            .sum()
    };
    let place = total - MILIEU - somme(true);
    let part = (place / somme(false).max(1.0)).clamp(0.1, 1.0);
    std::array::from_fn(|i| {
        if reduites[i] {
            REDUITE
        } else {
            (voulues[i] * part).round()
        }
    })
}

/// Réduit une colonne à ses images, ou la rouvre.
pub fn replier(a_gauche: bool, reduite: bool) {
    let mut r = (*actuels()).clone();
    r.reduites[usize::from(!a_gauche)] = reduite;
    retenir(r);
    A_ECRIRE.store(true, Ordering::Relaxed);
}

/// Change la largeur d'une colonne ; sans `voulue`, lui rend sa taille d'origine.
pub fn elargir(a_gauche: bool, voulue: Option<f32>, actuelles: [f32; 2], total: f32) {
    let (i, autre) = if a_gauche { (0, 1) } else { (1, 0) };
    let mut r = (*actuels()).clone();
    // Ce qui est affiché fait foi : la fenêtre a pu réduire les colonnes.
    for (j, actuelle) in actuelles.into_iter().enumerate() {
        if !r.reduites[j] {
            r.largeurs[j] = actuelle;
        }
    }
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

#[derive(Clone, Copy, Default, PartialEq)]
enum Categorie {
    #[default]
    Apparence,
    Lecteur,
    Colonnes,
    Son,
    Performances,
    General,
}

const CATEGORIES: [(Categorie, Icone, &str); 6] = [
    (Categorie::Apparence, Icone::Oeil(true), "Apparence"),
    (Categorie::Lecteur, Icone::Lecture, "Lecteur"),
    (Categorie::Colonnes, Icone::Volet(true), "Colonnes"),
    (Categorie::Son, Icone::Volume(2), "Son"),
    (Categorie::Performances, Icone::Eclair, "Performances"),
    (Categorie::General, Icone::Reglages, "Général"),
];

pub fn page(ui: &mut egui::Ui, etat: &Etat, recherches: &[String], actions: &mut Actions) {
    let avant = actuels();
    let mut r = (*avant).clone();
    ui.label(RichText::new("Réglages").font(titre(28.0)));
    ui.add_space(12.0);
    let id = egui::Id::unique("catégorie des réglages");
    let mut categorie: Categorie = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        const ESPACE: f32 = 8.0;
        ui.spacing_mut().item_spacing = vec2(ESPACE, ESPACE);
        // Une rangée de six, ou deux de trois : jamais un bouton tout seul.
        let place = (ui.available_width() - 16.0).min(860.0);
        let nombre = if place < 760.0 { 3.0 } else { 6.0 };
        let largeur = ((place - ESPACE * (nombre - 1.0)) / nombre).floor();
        for (possible, icone, nom) in CATEGORIES {
            if onglet(ui, largeur, icone, nom, categorie == possible) {
                categorie = possible;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, categorie));
    ui.add_space(14.0);
    // Chaque catégorie garde sa place dans le défilement.
    let cle = format!("reglages {}", categorie as u8);
    defilement::vertical(ui, &cle, |ui, zone| {
        zone.show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            match categorie {
                Categorie::Apparence => apparence(ui, &mut r),
                Categorie::Lecteur => lecteur(ui, &mut r),
                Categorie::Colonnes => reglages_colonnes(ui, &mut r),
                Categorie::Son => {
                    son(ui, &mut r, etat, actions);
                    bloc(ui, "Multi-sortie", |ui| {
                        let texte = "La musique sort sur Windows, et sur ce que tu coches.";
                        let texte = RichText::new(texte).size(12.5).color(theme::discret());
                        outils_sorties(ui, &mut r, texte);
                        choix_sorties(ui, &mut r);
                    });
                }
                Categorie::Performances => performances(ui, &mut r),
                Categorie::General => general(ui, &mut r, recherches, actions),
            }
            ui.add_space(defilement::marge_basse(ui));
        })
    });
    // En quittant ces réglages au milieu d'un choix, les raccourcis doivent revenir.
    if categorie != Categorie::General {
        raccourcis::suspendre(false);
    }
    if r != *avant {
        let police = r.police != avant.police || r.pixels != avant.pixels || r.theme != avant.theme;
        let style =
            r.couleur != avant.couleur || r.bordures != avant.bordures || r.theme != avant.theme;
        let touches = r.raccourcis != avant.raccourcis;
        retenir(r);
        if touches {
            raccourcis::appliquer();
        }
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

fn apparence(ui: &mut egui::Ui, r: &mut Reglages) {
    if r.leger {
        aide(
            ui,
            "Le mode ultra léger est allumé : le fond reste uni et les pochettes sont cachées.",
        );
    }
    bloc(ui, "Style", |ui| {
        tuiles(
            ui,
            &mut r.theme,
            &[
                (Theme::Verre, "Verre liquide"),
                (Theme::Aero, "Frutiger Aero"),
                (Theme::Minecraft, "Minecraft"),
                (Theme::Gta, "GTA VI"),
            ],
            apercu_theme,
        );
    });
    let decore = r.theme != Theme::Verre;
    bloc(ui, "Couleur", |ui| {
        couleurs(ui, r);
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
    });
    bloc(ui, "Fond", |ui| {
        let (decor, possibles) = match r.theme {
            Theme::Verre => (None, [(Decor::Prairie, ""); 3]),
            Theme::Aero => (
                Some(&mut r.decor),
                [
                    (Decor::Prairie, "Prairie"),
                    (Decor::Ocean, "Océan"),
                    (Decor::Aurore, "Aurore"),
                ],
            ),
            Theme::Minecraft => (
                Some(&mut r.decor_minecraft),
                [
                    (Decor::Plaine, "Plaine"),
                    (Decor::Grotte, "Grotte"),
                    (Decor::Nether, "Nether"),
                ],
            ),
            Theme::Gta => (
                Some(&mut r.decor_gta),
                [
                    (Decor::Couchant, "Coucher de soleil"),
                    (Decor::Neons, "Nuit de néons"),
                    (Decor::Plage, "Plage"),
                ],
            ),
        };
        if let Some(decor) = decor {
            tuiles(ui, decor, &possibles, aero::apercu);
            return;
        }
        tuiles(
            ui,
            &mut r.fond,
            &[
                (StyleFond::Pochette, "Pochette floue"),
                (StyleFond::Couleur, "Couleur du morceau"),
                (StyleFond::Uni, "Uni"),
            ],
            apercu_fond,
        );
        if r.fond != StyleFond::Uni {
            ligne_curseur(ui, "Intensité", &mut r.fond_force, 10.0..=100.0, "%");
        }
        option(
            ui,
            "Transparence",
            "On devine, en flou, ce qu'il y a derrière la fenêtre.",
            &mut r.transparence,
        );
    });
    bloc(ui, if decore { "Verre" } else { "Verre liquide" }, |ui| {
        if r.leger {
            aide(ui, "Pas de verre en mode ultra léger.");
        }
        let sous_titre = |ui: &mut egui::Ui, texte: &str| {
            ui.add_space(4.0);
            ui.label(RichText::new(texte).font(titre(14.0)));
        };
        const NOMS: [&str; 4] = [
            "Lecteur",
            "En-tête des listes",
            "Menus et bulles",
            "Boutons en verre",
        ];
        let doses = |ui: &mut egui::Ui, d: &mut Doses, nombre: usize| {
            let valeurs = [&mut d.lecteur, &mut d.entete, &mut d.menus, &mut d.boutons];
            for (nom, valeur) in NOMS.into_iter().zip(valeurs).take(nombre) {
                ligne_curseur_de(ui, 140.0, nom, valeur, DOSES, "%");
            }
        };
        sous_titre(ui, "Flou");
        doses(ui, &mut r.flous, 3);
        sous_titre(ui, "Ombre");
        doses(ui, &mut r.ombres, 4);
        if !r.lecteur.flottant() {
            aide(
                ui,
                "Le lecteur n'est en verre que dans les styles flottants.",
            );
        }
        let origine = Doses::default();
        if r.flous != origine || r.ombres != origine {
            ui.add_space(6.0);
            if pages::bouton_texte(ui, "Verre d'origine", false) {
                (r.flous, r.ombres) = (origine, origine);
            }
        }
    });
    bloc(ui, "Police", |ui| {
        if r.theme == Theme::Minecraft {
            option(
                ui,
                "Lettres en pixels",
                "Sans ça, Ondine reprend la police choisie ici.",
                &mut r.pixels,
            );
            if r.pixels {
                return;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (nom, ..) in POLICES {
                if pages::bouton_texte(ui, nom, r.police == nom) {
                    r.police = nom.into();
                }
            }
        });
    });
    bloc(ui, "Affichage", |ui| {
        option(
            ui,
            "Animations",
            if decore {
                "Le décor bouge, et la pochette vole vers la playlist quand tu l'ajoutes."
            } else {
                "La pochette vole vers les titres aimés ou la playlist quand tu l'ajoutes."
            },
            &mut r.animations,
        );
        option(
            ui,
            "Logo",
            "Le nom « Ondine » en haut à gauche.",
            &mut r.logo,
        );
        option(
            ui,
            "Bordures",
            "Les traits fins entre les colonnes, les titres et autour des cartes.",
            &mut r.bordures,
        );
        option(
            ui,
            "Barres de défilement",
            "Sans elles, il reste la molette et les flèches.",
            &mut r.barres,
        );
    });
}

fn lecteur(ui: &mut egui::Ui, r: &mut Reglages) {
    bloc(ui, "Style", |ui| {
        tuiles(
            ui,
            &mut r.lecteur,
            &[
                (StyleLecteur::Classique, "Classique"),
                (StyleLecteur::Flottant, "Flottant"),
                (StyleLecteur::Centre, "Centré"),
                (StyleLecteur::FlottantCentre, "Flottant centré"),
                (StyleLecteur::Compact, "Compact"),
            ],
            apercu_lecteur,
        );
        if r.lecteur.flottant() {
            ligne_curseur(ui, "Arrondi", &mut r.arrondi, ARRONDIS, "px");
        }
    });
    bloc(ui, "Spectre", |ui| {
        aide(ui, "Sur la page principale");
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
        for (nom, vue) in [
            ("Dans la grande pochette (F9)", &mut r.spectre_pochette),
            ("En plein écran (F11)", &mut r.spectre_plein),
        ] {
            ui.add_space(8.0);
            aide(ui, nom);
            choix(
                ui,
                vue,
                &[
                    (Vue::Pareil, "Comme la page principale"),
                    (Vue::Forme(Forme::Barres), "Barres"),
                    (Vue::Forme(Forme::Miroir), "Miroir"),
                    (Vue::Forme(Forme::Vague), "Vague"),
                    (Vue::Forme(Forme::Points), "Points"),
                    (Vue::Cache, "Caché"),
                ],
            );
        }
    });
    bloc(ui, "Boutons de lecture", |ui| {
        aide(ui, "Les flèches changent l'ordre, l'œil affiche ou cache.");
        ordre(ui, &mut r.commandes, &COMMANDES, &mut r.commandes_cachees);
    });
}

fn reglages_colonnes(ui: &mut egui::Ui, r: &mut Reglages) {
    bloc(ui, "Réduire", |ui| {
        let [gauche, droite] = &mut r.reduites;
        option(
            ui,
            "Colonne de gauche réduite",
            "Seulement les icônes du menu et les pochettes des playlists.",
            gauche,
        );
        option(
            ui,
            "Colonne de droite réduite",
            "Seulement la pochette en cours et celles des titres à suivre.",
            droite,
        );
    });
    bloc(ui, "Taille", |ui| {
        aide(
            ui,
            "Tu peux aussi tirer les traits entre les colonnes. Un double-clic remet la taille.",
        );
        for (i, nom) in ["Gauche", "Droite"].into_iter().enumerate() {
            ligne_curseur(ui, nom, &mut r.largeurs[i], LIMITES[i].clone(), "");
        }
    });
    bloc(ui, "Menu de gauche", |ui| {
        aide(ui, "Les flèches changent l'ordre, l'œil affiche ou cache.");
        ordre(ui, &mut r.menu, &MENU_GAUCHE, &mut r.menu_cache);
        option(
            ui,
            "Mini spectre",
            "À côté de la playlist que tu écoutes, et à la place du numéro du titre en cours.",
            &mut r.mini_spectre,
        );
    });
}

fn performances(ui: &mut egui::Ui, r: &mut Reglages) {
    bloc(ui, "Économie", |ui| {
        option(
            ui,
            "Mise en veille automatique",
            "Quand on ne voit pas Ondine (réduite ou derrière une autre fenêtre), elle arrête de dessiner et d'écouter le spectre. La musique continue.",
            &mut r.veille,
        );
        option(
            ui,
            "Mode ultra léger",
            "Tout le temps : fond uni, sans pochettes, flou, spectre ni animations.",
            &mut r.leger,
        );
    });
    bloc(ui, "Compteurs", |ui| {
        option(
            ui,
            "Mémoire",
            "La RAM utilisée, en haut à droite.",
            &mut r.ram,
        );
        option(
            ui,
            "Images par seconde",
            "La fluidité, en haut à droite.",
            &mut r.images,
        );
    });
}

/// Qualité, normalisation et égaliseur.
fn son(ui: &mut egui::Ui, r: &mut Reglages, etat: &Etat, actions: &mut Actions) {
    bloc(ui, "Qualité", |ui| {
        let qualite = match (&etat.qualite, &etat.morceau) {
            (Some((nom, bits)), Some(_)) => nom_qualite(nom, *bits),
            _ => "aucun titre en cours".into(),
        };
        ui.label(RichText::new(format!("En ce moment : {qualite}")).font(titre(14.0)));
        aide(
            ui,
            "La qualité et le fondu enchaîné se choisissent dans l'appli Spotify : Spotify ne laisse pas Ondine les changer. Lance un titre sur « Lecteur Rust », puis ouvre les paramètres de l'appli.",
        );
        ui.add_space(4.0);
        if pages::bouton_texte(ui, "Ouvrir Spotify", false) {
            actions.push(Action::OuvrirSpotify);
        }
    });
    bloc(ui, "Même volume pour tous les titres", |ui| {
        let avant = r.normalisation;
        choix(
            ui,
            &mut r.normalisation,
            &[
                (Normalisation::Spotify, "Comme Spotify"),
                (Normalisation::Sans, "Non"),
                (Normalisation::Douce, "Doux"),
                (Normalisation::Normale, "Normal"),
                (Normalisation::Forte, "Fort"),
            ],
        );
        aide(
            ui,
            "« Comme Spotify » garde le dernier choix connu. « Fort » peut abîmer un peu le son.",
        );
        // Retenu ici, pas dans le fichier : au prochain lancement, c'est déjà appliqué.
        let cle = egui::Id::unique("normalisation à appliquer");
        if r.normalisation != avant {
            ui.data_mut(|d| d.insert_temp(cle, moteur::lancement()));
        }
        let attend = ui.data(|d| d.get_temp::<u32>(cle)) == Some(moteur::lancement());
        if attend {
            aide(
                ui,
                "Pris en compte au prochain lancement, ou tout de suite : la musique s'arrête, et tu la relances.",
            );
            if pages::bouton_texte(ui, "Appliquer maintenant", true) {
                actions.push(Action::RelancerSoloist);
            }
        }
    });
    bloc(ui, "Égaliseur", |ui| {
        option(
            ui,
            "Corriger le son",
            "Le son passe par Ondine, avec un tout petit retard. Si tu utilises la multi-sortie, règle de nouveau ses retards.",
            &mut r.egaliseur.actif,
        );
        if !r.egaliseur.actif {
            return;
        }
        if let Some(probleme) = sorties::probleme(sorties::EGALISEUR) {
            let texte = format!("Pas de correction pour l'instant : {probleme}.");
            ui.label(RichText::new(texte).color(accent()));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (nom, gains) in egaliseur::MODELES {
                if pages::bouton_texte(ui, nom, r.egaliseur.gains == gains) {
                    r.egaliseur.gains = gains;
                }
            }
        });
        ui.add_space(8.0);
        courbe(ui, &mut r.egaliseur.gains);
        aide(
            ui,
            "Tire les boules vers le haut ou le bas. Un double-clic remet à zéro.",
        );
    });
}

/// Les noms et les débits de l'appli Spotify.
fn nom_qualite(nom: &str, bits: Option<u64>) -> String {
    match (nom, bits) {
        ("low", _) => "faible, 24 kbit/s".into(),
        ("normal", _) => "normale, 96 kbit/s".into(),
        ("high", _) => "élevée, 160 kbit/s".into(),
        ("very_high", _) => "très élevée, 320 kbit/s".into(),
        ("lossless", Some(bits)) => format!("Lossless, {bits} bits"),
        ("lossless", None) => "Lossless".into(),
        _ => "inconnue".into(),
    }
}

/// La courbe de l'égaliseur : une boule par bande, à tirer.
fn courbe(ui: &mut egui::Ui, gains: &mut [f32; 6]) {
    use egaliseur::{BANDES, LIMITE};
    let taille = vec2(ui.available_width().min(760.0), 230.0);
    let (zone, _) = ui.allocate_exact_size(taille, Sense::hover());
    let fond = Color32::from_black_alpha(50);
    vitre::poser(ui.painter(), zone, 16.0, fond, 0.6);
    let trace = Rect::from_min_max(zone.min + vec2(78.0, 24.0), zone.max - vec2(44.0, 44.0));
    let hauteur = |gain: f32| egui::remap(gain, -LIMITE..=LIMITE, trace.bottom()..=trace.top());
    let petite = FontId::proportional(12.0);
    for gain in [LIMITE, 0.0, -LIMITE] {
        let y = hauteur(gain);
        let trait_ = Stroke::new(1.0, theme::rail().gamma_multiply(0.5));
        ui.painter().hline(trace.x_range().expand(20.0), y, trait_);
        let texte = format!("{gain:+.0} dB").replace("+0", "0");
        let ou = pos2(zone.left() + 14.0, y);
        ecrire(ui, ou, Align::Min, &texte, petite.clone(), theme::discret());
    }
    let pas = trace.width() / (BANDES.len() - 1) as f32;
    let mut allumees = [false; 6];
    for (i, (_, nom)) in BANDES.iter().enumerate() {
        let x = trace.left() + pas * i as f32;
        let colonne = Rect::from_x_y_ranges(
            x - (pas / 2.0).min(34.0)..=x + (pas / 2.0).min(34.0),
            zone.top() + 6.0..=zone.bottom() - 30.0,
        );
        let id = ui.scope_id().with(("bande", i));
        let reponse = ui
            .interact(colonne, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if reponse.double_clicked() {
            gains[i] = 0.0;
        } else if reponse.dragged()
            && let Some(souris) = reponse.interact_pointer_pos()
        {
            let gain = egui::remap_clamp(souris.y, trace.top()..=trace.bottom(), LIMITE..=-LIMITE);
            gains[i] = (gain * 2.0).round() / 2.0;
        }
        // Au clavier : les flèches.
        if reponse.has_focus() {
            let pousse = ui.input(|e| {
                i32::from(e.key_pressed(egui::Key::ArrowUp))
                    - i32::from(e.key_pressed(egui::Key::ArrowDown))
            });
            gains[i] = (gains[i] + pousse as f32).clamp(-LIMITE, LIMITE);
        }
        let valeur = f64::from(gains[i]);
        reponse.widget_info(|| egui::WidgetInfo::slider(true, valeur, *nom));
        allumees[i] = reponse.hovered() || reponse.dragged() || reponse.has_focus();
        ui.painter().vline(
            x,
            trace.y_range(),
            Stroke::new(1.0, theme::rail().gamma_multiply(0.5)),
        );
        let bas = pos2(x, zone.bottom() - 18.0);
        let (texte, couleur) = if allumees[i] {
            (
                format!("{:+.1} dB", gains[i]).replace('.', ","),
                theme::texte(),
            )
        } else {
            (nom.to_string(), theme::discret())
        };
        ecrire(ui, bas, Align::Center, &texte, petite.clone(), couleur);
    }
    let points: [Pos2; 6] =
        std::array::from_fn(|i| pos2(trace.left() + pas * i as f32, hauteur(gains[i])));
    // Le remplissage s'éteint vers le bas.
    let mut plein = egui::Mesh::default();
    for point in points {
        plein.colored_vertex(point, accent().gamma_multiply(0.35));
        plein.colored_vertex(pos2(point.x, trace.bottom()), Color32::TRANSPARENT);
    }
    for i in 0..points.len() as u32 - 1 {
        let n = i * 2;
        plein.add_triangle(n, n + 1, n + 2);
        plein.add_triangle(n + 1, n + 3, n + 2);
    }
    ui.painter().add(Shape::mesh(plein));
    let trait_ = Stroke::new(3.0, accent());
    ui.painter().add(Shape::line(points.to_vec(), trait_));
    for (point, allumee) in points.into_iter().zip(allumees) {
        boule(
            ui.painter(),
            point,
            Vec2::splat(if allumee { 22.0 } else { 18.0 }),
        );
    }
}

fn general(ui: &mut egui::Ui, r: &mut Reglages, recherches: &[String], actions: &mut Actions) {
    bloc(ui, "Mises à jour", |ui| {
        option(
            ui,
            "Mettre à jour Ondine toute seule",
            "Au lancement, elle prend la dernière version publiée sur GitHub.",
            &mut r.maj_auto,
        );
        mises_a_jour(ui, actions);
        if pages::bouton_texte(ui, "Voir les nouveautés", false) {
            actions.push(Action::Nouveautes);
        }
    });
    bloc(ui, "Raccourcis clavier", |ui| {
        option(
            ui,
            "Commander Ondine depuis n'importe où",
            "Même dans un jeu ou quand Ondine est cachée. Clique sur un raccourci pour le changer.",
            &mut r.raccourcis.actifs,
        );
        if r.raccourcis.actifs {
            raccourcis::choisir(ui, &mut r.raccourcis);
        }
        option(
            ui,
            "Touches multimédia",
            "Les touches lecture, suivant et précédent du clavier commandent toujours Ondine, pas les autres applis.",
            &mut r.raccourcis.multimedia,
        );
    });
    bloc(ui, "Historique de recherche", |ui| {
        option(
            ui,
            "Retenir mes recherches",
            "Seulement sur ce PC. Un clic sur une recherche la relance.",
            &mut r.garder_recherches,
        );
        historique(ui, recherches, actions);
    });
    bloc(ui, "Tout remettre par défaut", |ui| {
        aide(ui, "Tous les réglages de toutes les catégories.");
        if pages::bouton_texte(ui, "Remettre par défaut", false) {
            *r = Reglages::default();
        }
    });
}

/// Un bouton de catégorie : une icône et un nom.
fn onglet(ui: &mut egui::Ui, largeur: f32, icone: Icone, nom: &str, choisi: bool) -> bool {
    let police = titre(14.0);
    let texte = ui
        .painter()
        .layout_no_wrap(nom.into(), police.clone(), theme::texte());
    let (zone, reponse) = ui.allocate_exact_size(vec2(largeur, 42.0), Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, choisi, nom));
    let (fond, couleur) = if choisi {
        (accent(), sur_accent())
    } else {
        (theme::survol(), theme::texte())
    };
    let rayon = zone.height() / 2.0;
    vitre::poser(ui.painter(), zone, rayon, fond, 1.0);
    if !choisi && (reponse.hovered() || reponse.has_focus()) {
        ui.painter()
            .add(vitre::forme(zone, rayon, theme::survol(), 0.0));
    }
    // L'icône et le nom, centrés ensemble.
    let milieu = zone.center().y;
    let debut = zone.center().x - (texte.size().x + 25.0) / 2.0;
    dessiner_icone(ui, icone, pos2(debut + 7.0, milieu), 7.0, couleur);
    let place = pos2(debut + 25.0, milieu);
    ecrire(ui, place, Align::Min, nom, police, couleur);
    reponse.clicked()
}

/// Un groupe de réglages, dans une carte.
fn bloc(ui: &mut egui::Ui, nom: &str, contenu: impl FnOnce(&mut egui::Ui)) {
    // Sa place dans le dessin est réservée : sa taille n'est connue qu'à la fin.
    let fond = ui.painter().add(Shape::Noop);
    let zone = Frame::NONE
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(nom).font(titre(17.0)));
            ui.add_space(4.0);
            contenu(ui);
        })
        .response
        .rect;
    let verre = vitre::forme(zone, 22.0, Color32::from_white_alpha(10), 0.7);
    ui.painter().set(fond, verre);
    ui.add_space(8.0);
}

/// Des choix montrés en image.
fn tuiles<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    valeur: &mut T,
    possibles: &[(T, &str)],
    apercu: fn(&egui::Ui, Rect, T),
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
        for (possible, nom) in possibles {
            let (zone, reponse) = ui.allocate_exact_size(vec2(148.0, 114.0), Sense::click());
            let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
            let choisi = valeur == possible;
            reponse.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, choisi, *nom)
            });
            let image = zone.with_max_y(zone.top() + 86.0);
            let arrondi = theme::coin(10);
            ui.painter().rect_filled(image, arrondi, theme::apercu());
            apercu(ui, image, *possible);
            let tour = if choisi {
                Stroke::new(2.0, accent())
            } else if reponse.hovered() || reponse.has_focus() {
                Stroke::new(1.5, theme::discret())
            } else {
                Stroke::new(1.0, theme::rail())
            };
            ui.painter()
                .rect_stroke(image, arrondi, tour, egui::StrokeKind::Inside);
            let couleur = if choisi {
                theme::texte()
            } else {
                theme::discret()
            };
            let place = pos2(zone.center().x, zone.bottom() - 13.0);
            ecrire(ui, place, Align::Center, nom, titre(13.0), couleur);
            if reponse.clicked() {
                *valeur = *possible;
            }
        }
    });
    ui.add_space(4.0);
}

/// Une petite fenêtre, avec la barre de lecture dans ce style.
fn apercu_lecteur(ui: &egui::Ui, zone: Rect, style: StyleLecteur) {
    let dessin = ui.painter();
    let ligne = |x: f32, y: f32, l: f32| {
        let place = Rect::from_min_size(zone.min + vec2(x, y), vec2(l, 4.0));
        dessin.rect_filled(place, 2, theme::survol());
    };
    for i in 0..3 {
        ligne(12.0, 14.0 + i as f32 * 11.0, 22.0);
        ligne(46.0, 14.0 + i as f32 * 11.0, 60.0);
    }
    let haut = if style == StyleLecteur::Compact {
        15.0
    } else {
        24.0
    };
    let (barre, arrondi) = if style.flottant() {
        let bas = zone.shrink(8.0);
        (bas.with_min_y(bas.bottom() - haut), CornerRadius::same(4))
    } else {
        let bas = zone.with_min_y(zone.bottom() - haut);
        let coins = CornerRadius {
            sw: 10,
            se: 10,
            ..CornerRadius::ZERO
        };
        (bas, coins)
    };
    dessin.rect_filled(barre, arrondi, theme::rail());
    let image = pos2(barre.left() + 12.0, barre.center().y);
    let image = Rect::from_center_size(image, Vec2::splat(haut * 0.5));
    dessin.rect_filled(image, 2, theme::discret());
    let milieu = barre.center() - vec2(0.0, if style.centre() { 4.0 } else { 0.0 });
    dessin.circle_filled(milieu, 4.0, theme::texte());
    for cote in [-10.0, 10.0] {
        dessin.circle_filled(milieu + vec2(cote, 0.0), 1.8, theme::discret());
    }
    let (gauche, droite, y) = if style.centre() {
        (milieu.x - 26.0, milieu.x + 26.0, barre.bottom() - 6.0)
    } else if style.flottant() {
        (barre.left() + 7.0, barre.right() - 7.0, barre.top() + 2.5)
    } else {
        (barre.left(), barre.right(), barre.top())
    };
    let trait_ = |a: f32, b: f32, couleur| dessin.hline(a..=b, y, Stroke::new(2.0, couleur));
    trait_(gauche, droite, theme::discret().gamma_multiply(0.5));
    trait_(gauche, egui::lerp(gauche..=droite, 0.45), accent());
}

/// Une petite Ondine dans ce style, quel que soit celui qui est affiché.
fn apercu_theme(ui: &egui::Ui, zone: Rect, theme: Theme) {
    let dessin = ui.painter();
    let plaque =
        |x: f32, y: f32, l: f32, h: f32| Rect::from_min_size(zone.min + vec2(x, y), vec2(l, h));
    let places = [
        plaque(10.0, 10.0, 30.0, 48.0),
        plaque(45.0, 10.0, 93.0, 48.0),
        plaque(10.0, 63.0, 128.0, 14.0),
    ];
    let bille = places[2].center();
    if theme == Theme::Aero {
        aero::apercu(ui, zone, Decor::Prairie);
        for place in places {
            dessin.rect_filled(place, 4, Color32::from_white_alpha(170));
            let haut = place.with_max_y(place.top() + place.height().min(20.0) / 2.0);
            dessin.rect_filled(haut, 4, Color32::from_white_alpha(120));
            let bord = Stroke::new(1.0, Color32::from_rgb(120, 180, 215));
            dessin.rect_stroke(place, 4, bord, egui::StrokeKind::Inside);
        }
        dessin.circle_filled(bille, 6.0, Color32::from_rgb(18, 116, 190));
        dessin.circle_filled(bille - vec2(0.0, 2.0), 3.6, Color32::from_white_alpha(120));
        return;
    }
    if theme == Theme::Minecraft {
        aero::apercu(ui, zone, Decor::Plaine);
        for place in places {
            dessin.add(blocs::plaque(place, theme.panneau(), 1.0));
        }
        let bouton = Rect::from_center_size(bille, Vec2::splat(12.0));
        dessin.add(blocs::plaque(bouton, Color32::from_rgb(96, 168, 58), 1.0));
        return;
    }
    if theme == Theme::Gta {
        aero::apercu(ui, zone, Decor::Couchant);
        for place in places {
            dessin.add(vice::plaque(place, 5.0, theme.panneau(), 1.0));
        }
        vice::bouton(dessin, bille, 5.0, false);
        return;
    }
    let [a, b, c, d] = [(92, 52, 78), (44, 62, 104), (22, 26, 40), (38, 74, 66)]
        .map(|(r, v, b)| Color32::from_rgb(r, v, b));
    dessin.rect_filled(zone, 10, Color32::from_rgb(20, 19, 22));
    verre::quatre_coins(dessin, zone.shrink(3.0), [a, b, c, d]);
    for place in places {
        dessin.rect_filled(place, 6, Color32::from_white_alpha(22));
        let bord = Stroke::new(1.0, Color32::from_white_alpha(70));
        dessin.rect_stroke(place, 6, bord, egui::StrokeKind::Inside);
    }
    dessin.circle_filled(bille, 5.0, Color32::from_white_alpha(150));
}

fn apercu_fond(ui: &egui::Ui, zone: Rect, style: StyleFond) {
    let dedans = zone.shrink(2.0);
    let couleur = |c: Color32, force: f32| Color32::from_rgb(20, 19, 22).lerp_to_gamma(c, force);
    match style {
        StyleFond::Pochette => {
            // Des taches de plusieurs couleurs, comme une image très floue.
            let [a, b, c, d] = [
                accent(),
                Color32::from_rgb(214, 120, 90),
                Color32::from_rgb(70, 90, 170),
                Color32::from_rgb(150, 80, 150),
            ]
            .map(|c| couleur(c, 0.6));
            verre::quatre_coins(ui.painter(), dedans, [a, b, c, d]);
        }
        StyleFond::Couleur => {
            let (haut, bas) = (couleur(accent(), 0.6), couleur(accent(), 0.12));
            verre::quatre_coins(ui.painter(), dedans, [haut, haut, bas, bas]);
        }
        StyleFond::Uni => {}
    }
    for i in 0..3 {
        let place = zone.min + vec2(16.0, 24.0 + i as f32 * 14.0);
        let place = Rect::from_min_size(place, vec2(70.0 - i as f32 * 14.0, 5.0));
        ui.painter().rect_filled(place, 2, theme::rail());
    }
}

fn aide(ui: &mut egui::Ui, texte: &str) {
    ui.label(RichText::new(texte).size(12.5).color(theme::discret()));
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
    ligne_curseur_de(ui, 72.0, nom, valeur, plage, unite);
}

/// La même, avec cette largeur pour le nom.
fn ligne_curseur_de(
    ui: &mut egui::Ui,
    largeur: f32,
    nom: &str,
    valeur: &mut f32,
    plage: std::ops::RangeInclusive<f32>,
    unite: &str,
) {
    ui.horizontal(|ui| {
        let (place, _) = ui.allocate_exact_size(vec2(largeur, 24.0), Sense::hover());
        let police = FontId::proportional(14.0);
        ecrire(
            ui,
            place.left_center(),
            Align::Min,
            nom,
            police.clone(),
            theme::texte(),
        );
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 260.0);
        curseur(ui, valeur, plage, true, accent());
        if !unite.is_empty() {
            let (place, _) = ui.allocate_exact_size(vec2(54.0, 24.0), Sense::hover());
            let texte = format!("{valeur:.0} {unite}");
            ecrire(
                ui,
                place.left_center(),
                Align::Min,
                &texte,
                police,
                theme::discret(),
            );
        }
    });
}

/// Le panneau du bouton « Appareils », dans la barre de lecture : d'abord `dessus`,
/// puis la multi-sortie.
pub fn panneau_sortie(ui: &mut egui::Ui, dessus: impl FnOnce(&mut egui::Ui)) {
    let avant = actuels();
    let mut r = (*avant).clone();
    flou::sous_menu(ui);
    let ecran = ui.ctx().content_rect().size();
    ui.set_width((ecran.x - 40.0).min(340.0));
    Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            // Les menus étirent leurs textes d'un bord à l'autre : pas ici.
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                // Certains PC ont dix appareils : la liste défile.
                let hauteur = (ecran.y - 150.0).clamp(200.0, 480.0);
                ScrollArea::vertical()
                    .max_height(hauteur)
                    // Sinon le panneau garde la taille qu'il avait avant de connaître les appareils.
                    .min_scrolled_height(hauteur)
                    .show(ui, |ui| {
                        // Les étoiles ne doivent pas toucher la barre de défilement.
                        ui.set_max_width(ui.available_width() - 16.0);
                        dessus(ui);
                        let texte = RichText::new("Multi-sortie").font(titre(16.0));
                        outils_sorties(ui, &mut r, texte);
                        choix_sorties(ui, &mut r);
                    });
            });
        });
    if r != *avant {
        retenir(r);
        A_ECRIRE.store(true, Ordering::Relaxed);
    }
}

/// Un texte à gauche ; à droite, relire la liste et ne garder que les favoris.
fn outils_sorties(ui: &mut egui::Ui, r: &mut Reglages, texte: RichText) {
    const TOUR: f32 = 0.7;
    let taille = vec2(ui.available_width().min(560.0), 34.0);
    let (zone, _) = ui.allocate_exact_size(taille, Sense::hover());
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt("outils des sorties")
            .max_rect(zone)
            .layout(Layout::right_to_left(Align::Center)),
    );
    ui.spacing_mut().item_spacing.x = 4.0;
    // La flèche fait un tour après le clic.
    let cle = egui::Id::unique("sorties relues");
    let maintenant = ui.input(|i| i.time);
    let depuis = ui
        .data(|d| d.get_temp::<f64>(cle))
        .map_or(TOUR, |t| (maintenant - t) as f32);
    let angle = (depuis / TOUR).clamp(0.0, 1.0) * std::f32::consts::TAU;
    if depuis < TOUR {
        ui.ctx().request_repaint_after(IMAGE);
    }
    let icone = Icone::Actualiser(angle);
    if bouton(
        &mut ui,
        icone,
        30.0,
        None,
        theme::discret(),
        "Actualiser la liste",
    ) {
        sorties::actualiser();
        ui.data_mut(|d| d.insert_temp(cle, maintenant));
        ui.ctx().request_repaint();
    }
    let (couleur, aide) = if r.favorites_seules {
        (accent(), "Montrer tous les appareils")
    } else {
        (theme::discret(), "Seulement les favoris")
    };
    let icone = Icone::Etoile(r.favorites_seules);
    if bouton(&mut ui, icone, 30.0, None, couleur, aide) {
        r.favorites_seules = !r.favorites_seules;
    }
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.add(Label::new(texte).truncate());
    });
}

/// Les appareils à cocher, chacun avec son volume et son décalage.
fn choix_sorties(ui: &mut egui::Ui, r: &mut Reglages) {
    let ctx = ui.ctx().clone();
    let appareils = sorties::appareils(move || ctx.request_repaint());
    // Un appareil qu'on vient de brancher doit apparaître tout seul.
    ui.ctx().request_repaint_after(Duration::from_secs(3));
    if let Some(principal) = appareils.iter().find(|a| a.principal) {
        aide(ui, &format!("Sortie de Windows : {}", principal.nom));
    }
    let cochee = |r: &Reglages, id: &str| r.sorties.iter().any(|s| s.id == id);
    let favorite = |r: &Reglages, id: &str| r.sorties_favorites.iter().any(|f| f == id);
    // (identifiant, nom, branché)
    let mut lignes: Vec<(String, String, bool)> = appareils
        .iter()
        .filter(|a| cochee(r, &a.id) || !a.principal)
        .filter(|a| cochee(r, &a.id) || !r.favorites_seules || favorite(r, &a.id))
        .map(|a| (a.id.clone(), a.nom.clone(), true))
        .collect();
    if !appareils.is_empty() {
        // Débranché : il reprendra tout seul à son retour.
        let absents = r
            .sorties
            .iter()
            .filter(|s| !appareils.iter().any(|a| a.id == s.id));
        lignes.extend(absents.map(|s| (s.id.clone(), s.nom.clone(), false)));
    }
    lignes.sort_by_key(|(id, ..)| !favorite(r, id));
    if lignes.is_empty() && r.favorites_seules && !appareils.is_empty() {
        aide(
            ui,
            "Aucun favori branché. Montre tous les appareils, puis clique sur leur étoile.",
        );
    }
    for (id, nom, branche) in lignes {
        let airplay = sorties::est_airplay(&id);
        let affiche = match (airplay, branche) {
            (true, true) => format!("{nom} · AirPlay"),
            (true, false) => format!("{nom} (introuvable)"),
            (false, true) => nom.clone(),
            (false, false) => format!("{nom} (débranché)"),
        };
        let (clic, etoile) = ligne_appareil(ui, &affiche, cochee(r, &id), favorite(r, &id));
        if etoile {
            if favorite(r, &id) {
                r.sorties_favorites.retain(|f| *f != id);
            } else {
                r.sorties_favorites.push(id.clone());
            }
        } else if clic {
            cocher(r, &id, &nom);
        }
        let Some(sortie) = r.sorties.iter_mut().find(|s| s.id == id) else {
            continue;
        };
        let decale = Margin {
            left: 40,
            bottom: 6,
            ..Margin::ZERO
        };
        Frame::NONE.inner_margin(decale).show(ui, |ui| {
            ui.push_id(&id, |ui| {
                if let Some(probleme) = sorties::probleme(&id).filter(|_| branche || airplay) {
                    let texte = format!("Ça ne joue pas : {probleme}.");
                    ui.label(RichText::new(texte).size(12.5).color(accent()));
                }
                ligne_curseur(ui, "Volume", &mut sortie.volume, 0.0..=100.0, "%");
                ligne_curseur(ui, "Retard", &mut sortie.retard, 0.0..=RETARD_MAX, "ms");
            });
        });
    }
    if r.sorties.iter().any(|s| sorties::est_airplay(&s.id)) {
        ui.add_space(4.0);
        ui.label(RichText::new("Le son du PC").font(titre(14.0)));
        choix(
            ui,
            &mut r.son_pc,
            &[
                (SonPc::Cale, "Calé"),
                (SonPc::Coupe, "Coupé"),
                (SonPc::Direct, "Direct"),
            ],
        );
        aide(
            ui,
            "Une enceinte AirPlay joue avec une seconde et demie de retard : une pause ou un nouveau titre s'y entendent un peu après le clic. « Calé » fait attendre le PC pour jouer ensemble. « Direct » non : tu entendras un écho.",
        );
    } else if !r.sorties.is_empty() {
        aide(
            ui,
            "Un écho ? Mets l'appareil le plus en retard, souvent un Bluetooth, en sortie de Windows, puis monte le retard des autres jusqu'à ce que l'écho disparaisse.",
        );
    }
}

/// Coche ou décoche un appareil. Son volume et son retard sont retenus pour la prochaine fois.
fn cocher(r: &mut Reglages, id: &str, nom: &str) {
    if let Some(i) = r.sorties.iter().position(|s| s.id == id) {
        let sortie = r.sorties.remove(i);
        r.sorties_connues.retain(|s| s.id != id);
        r.sorties_connues.push(sortie);
    } else if r.sorties.len() >= SORTIES_MAX {
        notifs::dire(
            Icone::Sorties,
            "Quatre sorties au plus",
            "Décoche un appareil avant d'en ajouter un autre.",
        );
    } else {
        let connue = r.sorties_connues.iter().find(|s| s.id == id).cloned();
        r.sorties.push(connue.unwrap_or(Sortie {
            id: id.into(),
            nom: nom.into(),
            // Une enceinte AirPlay à fond surprendrait tout le monde.
            volume: if sorties::est_airplay(id) {
                30.0
            } else {
                100.0
            },
            retard: 0.0,
        }));
    }
}

/// Un appareil, sa case et son étoile. Renvoie : (clic sur la ligne, clic sur l'étoile).
fn ligne_appareil(ui: &mut egui::Ui, nom: &str, choisi: bool, favori: bool) -> (bool, bool) {
    let taille = vec2(ui.available_width().min(560.0), 38.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let reponse = reponse.on_hover_cursor(egui::CursorIcon::PointingHand);
    reponse.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, choisi, nom));
    if choisi || reponse.contains_pointer() || reponse.has_focus() {
        ui.painter()
            .rect_filled(zone, theme::coin(ARRONDI_BOUTON), theme::survol());
    }
    let milieu = pos2(zone.left() + 20.0, zone.center().y);
    let case = Rect::from_center_size(milieu, Vec2::splat(17.0));
    if choisi {
        ui.painter().rect_filled(case, theme::coin(5), accent());
        dessiner_icone(ui, Icone::Coche(true), milieu, 5.0, sur_accent());
    } else {
        let tour = Stroke::new(1.7, theme::discret());
        ui.painter()
            .rect_stroke(case, theme::coin(5), tour, egui::StrokeKind::Inside);
    }
    let place = Rect::from_center_size(
        pos2(zone.right() - 20.0, zone.center().y),
        Vec2::splat(28.0),
    );
    let mut enfant = ui.new_child(UiBuilder::new().max_rect(place));
    let (couleur, aide) = if favori {
        (accent(), "Retirer des favoris")
    } else {
        (theme::discret(), "Mettre en favori")
    };
    let etoile = bouton(
        &mut enfant,
        Icone::Etoile(favori),
        28.0,
        None,
        couleur,
        aide,
    );
    // La ligne du haut de `deux_lignes`, descendue au milieu : elle sait couper un nom trop long.
    let texte = Rect::from_min_max(zone.min + vec2(40.0, 0.0), zone.max - vec2(40.0, 0.0));
    deux_lignes(ui, texte.translate(vec2(0.0, 9.0)), nom, "", theme::texte());
    (reponse.clicked(), etoile)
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
        ui.painter()
            .rect_filled(zone, theme::coin(ARRONDI_BOUTON), theme::survol());
        if reponse.contains_pointer() || reponse.has_focus() {
            ui.painter()
                .rect_filled(zone, theme::coin(ARRONDI_BOUTON), theme::survol());
        }
        let loupe = pos2(zone.left() + 18.0, zone.center().y);
        dessiner_icone(ui, Icone::Loupe, loupe, 6.0, theme::discret());
        let place = zone.with_min_x(zone.left() + 36.0);
        let mut dedans = ui.new_child(
            UiBuilder::new()
                .id_salt(("recherche", texte))
                .max_rect(place.with_max_x(zone.right() - 6.0))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let croix = bouton(
            &mut dedans,
            Icone::Fermer,
            26.0,
            None,
            theme::discret(),
            "Oublier",
        );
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
            if flou::bulle(reponse, nom).clicked() {
                r.couleur = valeur;
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("La tienne :").color(theme::discret()));
        ui.color_edit_button_srgb(&mut r.couleur);
    });
    ui.add_space(4.0);
}

/// Une option avec son interrupteur. Toute la ligne est cliquable.
pub fn option(ui: &mut egui::Ui, nom: &str, aide: &str, valeur: &mut bool) {
    let largeur = ui.available_width();
    // Dans une petite fenêtre, l'explication passe sur deux lignes.
    let petite = FontId::proportional(12.0);
    let explication = ui.painter().layout(
        aide.to_string(),
        petite.clone(),
        theme::discret(),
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
    ecrire(ui, haut, Align::Min, nom, titre(14.0), theme::texte());
    let sous = haut + vec2(0.0, 19.0 - milieu_majuscules(ui, &petite));
    ui.painter().galley(sous, explication, theme::discret());
    let part = ui.ctx().animate_bool(reponse.id, *valeur);
    let rail = Rect::from_center_size(pos2(zone.right() - 26.0, zone.center().y), vec2(46.0, 24.0));
    let fond = theme::rail().lerp_to_gamma(accent(), part);
    vitre::poser(ui.painter(), rail, 12.0, fond, 0.5);
    let x = egui::lerp(rail.left() + 15.0..=rail.right() - 15.0, part);
    boule(ui.painter(), pos2(x, rail.center().y), vec2(28.0, 19.0));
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
        ui.painter()
            .rect_filled(zone, theme::coin(ARRONDI_BOUTON), theme::survol());
        let cache = caches.contains(cle);
        let couleur = if cache { theme::rail() } else { theme::texte() };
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
                if bouton(ui, icone, 28.0, None, theme::texte(), aide) {
                    echange = Some((i, autre));
                }
            });
        };
        fleche(Icone::Bas, i + 1 < liste.len(), "Descendre", i + 1);
        fleche(Icone::Haut, i > 0, "Monter", i.saturating_sub(1));
        // Les réglages restent toujours accessibles.
        let aide = if cache { "Afficher" } else { "Cacher" };
        if cle != "reglages"
            && bouton(
                &mut boutons,
                Icone::Oeil(!cache),
                28.0,
                None,
                theme::discret(),
                aide,
            )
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
    fn colonnes_reduites() {
        let voulues = [246.0, 300.0];
        assert_eq!(largeurs(voulues, [false, false], 1240.0), voulues);
        assert_eq!(largeurs(voulues, [true, false], 1240.0), [REDUITE, 300.0]);
        assert_eq!(largeurs(voulues, [true, true], 960.0), [REDUITE, REDUITE]);
        // Réduire l'une rend de la place à l'autre, dans une petite fenêtre.
        assert!(largeurs(voulues, [false, false], 800.0)[1] < 300.0);
        assert_eq!(largeurs(voulues, [true, false], 800.0)[1], 300.0);
    }

    #[test]
    fn lecteur_dans_sa_place() {
        for style in [
            StyleLecteur::Classique,
            StyleLecteur::Flottant,
            StyleLecteur::Centre,
            StyleLecteur::FlottantCentre,
            StyleLecteur::Compact,
        ] {
            for largeur in [960.0, 1240.0, 2560.0] {
                let place = Rect::from_min_size(pos2(0.0, 600.0), vec2(largeur, style.hauteur()));
                assert!(place.contains_rect(style.cadre(place)));
                let ligne = style.progression(place);
                assert!(place.contains_rect(ligne), "{style:?} {ligne:?}");
                assert!(ligne.width() > 130.0);
            }
        }
    }

    #[test]
    fn reprend_l_ancienne_double_sortie() {
        let ancien = r#"{"sortie2":"abc","sortie2_nom":"Casque","sortie2_volume":70.0,"sortie2_retard":900.0}"#;
        let mut r: Reglages = serde_json::from_str(ancien).unwrap();
        reprendre_sorties(&mut r);
        assert_eq!(r.sorties.len(), 1);
        assert_eq!(
            (r.sorties[0].volume, r.sorties[0].retard),
            (70.0, RETARD_MAX)
        );
        // Décochée puis enregistrée : elle ne revient pas toute seule.
        cocher(&mut r, "abc", "Casque");
        let texte = serde_json::to_string(&r).unwrap();
        let mut r: Reglages = serde_json::from_str(&texte).unwrap();
        reprendre_sorties(&mut r);
        assert!(r.sorties.is_empty());
        // Recochée, elle retrouve son volume. Et jamais plus de trois en plus de Windows.
        for id in ["abc", "b", "c", "d"] {
            cocher(&mut r, id, id);
        }
        assert_eq!(r.sorties.len(), SORTIES_MAX);
        assert_eq!(r.sorties[0].volume, 70.0);
    }

    #[test]
    fn un_spectre_par_vue() {
        // Sans rien toucher, tout suit la page principale.
        let texte = r#"{"spectre_forme":"Vague","spectre_place":"Petit"}"#;
        let mut r: Reglages = serde_json::from_str(texte).unwrap();
        assert_eq!(r.forme_du_spectre(r.spectre_plein), Some(Forme::Vague));
        r.spectre_plein = Vue::Forme(Forme::Points);
        r.spectre_place = Place::Cache;
        let r: Reglages = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(r.forme_du_spectre(r.spectre_plein), Some(Forme::Points));
        assert_eq!(r.forme_du_spectre(r.spectre_pochette), None);
    }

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
