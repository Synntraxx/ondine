//! L'assistant de première installation : copie Ondine, télécharge Soloist chez Spotify,
//! puis demande la clé Soloist et le Client ID. Il sert aussi à réparer ou mettre à jour Soloist.

use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;

use eframe::egui::{TextEdit, ViewportCommand};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    ShellLink,
};
use windows::core::{GUID, HSTRING, Interface};

use super::*;

/// Spotify interdit de redistribuer Soloist : chacun le reçoit directement de chez lui.
const ARCHIVE: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
const PAGE_SOLOIST: &str =
    "https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates";
const PAGE_CLE: &str = "https://developer.spotify.com/dashboard/soloist";
const PAGE_APPLICATIONS: &str = "https://developer.spotify.com/dashboard";
const TAILLE_MAX: usize = 200 * 1024 * 1024;

type Resultat<T> = Result<T, String>;

/// Dossier d'essai, pour tester l'assistant sans toucher à la vraie installation.
pub fn essai() -> Option<PathBuf> {
    std::env::var_os("ONDINE_ESSAI").map(PathBuf::from)
}

/// Faut-il ouvrir l'assistant plutôt que le lecteur ?
pub fn necessaire() -> bool {
    let demande = std::env::args().any(|a| a == "--installer");
    demande || est_installateur() || moteur::trouver_soloist().is_none()
}

/// Le fichier à partager s'appelle « Installer Ondine.exe ».
fn est_installateur() -> bool {
    std::env::current_exe().is_ok_and(|chemin| {
        let nom = chemin.file_stem().unwrap_or_default().to_string_lossy();
        nom.to_lowercase().contains("install")
    })
}

/// Rouvre Ondine sur l'assistant.
pub fn reparer() -> io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg("--installer")
        .spawn()
        .map(drop)
}

/// Où installer, et faut-il y copier Ondine ?
fn destination() -> Resultat<(PathBuf, bool)> {
    if let Some(essai) = essai() {
        return Ok((essai.join("Ondine"), true));
    }
    // Déjà en place : on répare au même endroit.
    if !est_installateur()
        && let Some(soloist) = moteur::trouver_soloist()
        && let Some(racine) = soloist.parent().and_then(Path::parent)
    {
        return Ok((racine.to_path_buf(), false));
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or("dossier utilisateur introuvable")?;
    let racine = PathBuf::from(local).join("Programs").join("Ondine");
    Ok((racine, true))
}

/// Où Soloist range sa clé.
fn donnees_soloist() -> Option<PathBuf> {
    essai().map(|d| d.join("donnees")).or_else(|| {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        Some(local.join("soloist").join("data"))
    })
}

pub fn cle_presente() -> bool {
    donnees_soloist().is_some_and(|d| d.join("credentials").join("api_key").is_file())
}

// --- Le travail, hors de l'interface ---

#[derive(Clone, PartialEq)]
enum Travail {
    Attente,
    /// Ce qui se passe, et l'avancement entre 0 et 1.
    EnCours(&'static str, f32),
    Fini,
    Erreur(String),
}

/// Une Ondine déjà installée ici sera mise à jour.
fn deja_installee(racine: &Path, copier: bool) -> bool {
    copier && racine.join("Ondine.exe").is_file()
}

fn installer(racine: &Path, copier: bool, suivre: &dyn Fn(&'static str, f32)) -> Resultat<()> {
    let mise_a_jour = deja_installee(racine, copier);
    let dossier = racine.join("soloist");
    fs::create_dir_all(&dossier).map_err(|e| format!("impossible de créer le dossier ({e})"))?;

    suivre("Téléchargement de Soloist chez Spotify…", 0.0);
    let archive = telecharger(&|part| {
        suivre("Téléchargement de Soloist chez Spotify…", part * 0.9);
    })?;
    suivre("Installation…", 0.92);
    // Pour réparer aussi : un Soloist resté ouvert ne se laisse pas remplacer.
    if mise_a_jour || !copier {
        moteur::fermer(racine);
    }
    extraire(&archive, &dossier)?;

    if copier {
        let moi = std::env::current_exe().map_err(|e| e.to_string())?;
        let programme = racine.join("Ondine.exe");
        if moi != programme {
            let contenu = fs::read(&moi).map_err(|e| e.to_string())?;
            remplacer(&programme, &contenu)?;
        }
        suivre("Création du raccourci…", 0.97);
        raccourcis(&programme).map_err(|e| format!("impossible de créer le raccourci ({e})"))?;
    }
    Ok(())
}

fn telecharger(avancement: &dyn Fn(f32)) -> Resultat<Vec<u8>> {
    recevoir(ARCHIVE, avancement)
        .map_err(|e| format!("le téléchargement de Soloist a échoué : {e}"))
}

/// Télécharge un fichier en mémoire, en HTTPS seulement.
pub fn recevoir(adresse: &str, avancement: &dyn Fn(f32)) -> Resultat<Vec<u8>> {
    let erreur = |e: &dyn std::fmt::Display| format!("vérifie ta connexion ({e})");
    // Les essais se font avec un petit serveur sur ce PC, sans certificat.
    let local = cfg!(debug_assertions) && adresse.starts_with("http://127.0.0.1:");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!local)
        .user_agent("Ondine")
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    let mut reponse = agent.get(adresse).call().map_err(|e| erreur(&e))?;
    let total = reponse.body().content_length().unwrap_or(0);
    let mut lecteur = reponse.body_mut().as_reader();
    let mut archive = Vec::new();
    let mut bloc = vec![0; 64 * 1024];
    loop {
        let lus = lecteur.read(&mut bloc).map_err(|e| erreur(&e))?;
        if lus == 0 {
            break;
        }
        archive.extend_from_slice(&bloc[..lus]);
        if archive.len() > TAILLE_MAX {
            return Err("le fichier est anormalement gros".into());
        }
        if total > 0 {
            avancement((archive.len() as f32 / total as f32).min(1.0));
        }
    }
    Ok(archive)
}

/// Pose les fichiers de l'archive dans `dossier`, sans jamais écrire ailleurs.
fn extraire(archive: &[u8], dossier: &Path) -> Resultat<()> {
    let illisible = |e: &dyn std::fmt::Display| format!("l'archive de Soloist est illisible ({e})");
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| illisible(&e))?;
    let mut trouve = false;
    for i in 0..zip.len() {
        let mut fichier = zip.by_index(i).map_err(|e| illisible(&e))?;
        // Le nom seul : un chemin piégé (« ..\ ») ne peut pas sortir du dossier.
        let Some(nom) = fichier
            .enclosed_name()
            .and_then(|chemin| Some(chemin.file_name()?.to_os_string()))
        else {
            continue;
        };
        if fichier.is_dir() {
            continue;
        }
        let mut contenu = Vec::new();
        fichier
            .by_ref()
            .take(TAILLE_MAX as u64)
            .read_to_end(&mut contenu)
            .map_err(|e| illisible(&e))?;
        remplacer(&dossier.join(&nom), &contenu)?;
        trouve |= nom == "soloist.exe";
    }
    if trouve {
        Ok(())
    } else {
        Err("soloist.exe manque dans l'archive de Spotify".into())
    }
}

/// Écrit à côté puis remplace d'un coup. Insiste un peu : le programme se ferme peut-être.
fn remplacer(chemin: &Path, contenu: &[u8]) -> Resultat<()> {
    let nom = chemin.file_name().unwrap_or_default().to_string_lossy();
    let provisoire = chemin.with_file_name(format!("{nom}.nouveau"));
    fs::write(&provisoire, contenu).map_err(|e| format!("impossible d'écrire {nom} ({e})"))?;
    for _ in 0..20 {
        if fs::rename(&provisoire, chemin).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(400));
    }
    let _ = fs::remove_file(&provisoire);
    Err(format!(
        "{nom} est en cours d'utilisation : ferme Ondine, puis réessaie"
    ))
}

/// Un raccourci sur le bureau, un autre dans le menu Démarrer.
fn raccourcis(programme: &Path) -> Resultat<()> {
    let dossiers = match essai() {
        Some(essai) => {
            let bureau = essai.join("bureau");
            fs::create_dir_all(&bureau).map_err(|e| e.to_string())?;
            vec![bureau]
        }
        None => vec![
            dossier_windows(&FOLDERID_Desktop)?,
            dossier_windows(&FOLDERID_Programs)?,
        ],
    };
    for dossier in dossiers {
        raccourci(programme, &dossier.join("Ondine.lnk")).map_err(|e| e.message())?;
    }
    Ok(())
}

fn dossier_windows(id: &GUID) -> Resultat<PathBuf> {
    // SAFETY : Windows rend un texte valide, qu'on libère après l'avoir copié.
    unsafe {
        let texte = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| e.message())?;
        let chemin = texte.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(texte.0.cast()));
        chemin.map(PathBuf::from)
    }
}

fn raccourci(programme: &Path, lien: &Path) -> windows::core::Result<()> {
    // SAFETY : appels COM ordinaires ; tous les textes vivent jusqu'à la fin de la fonction.
    unsafe {
        // Déjà initialisé sur ce fil : sans importance.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let objet: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        objet.SetPath(&HSTRING::from(programme))?;
        if let Some(dossier) = programme.parent() {
            objet.SetWorkingDirectory(&HSTRING::from(dossier))?;
        }
        objet.SetDescription(&HSTRING::from("Ondine, lecteur de musique"))?;
        objet
            .cast::<IPersistFile>()?
            .Save(&HSTRING::from(lien), true)
    }
}

/// Confie la clé à Soloist par son entrée standard : elle n'apparaît nulle part ailleurs.
fn enregistrer_cle(racine: &Path, cle: &str) -> Resultat<()> {
    let mut commande = Command::new(racine.join("soloist").join("soloist.exe"));
    commande.arg("setup-api-key");
    if let (Some(_), Some(donnees)) = (essai(), donnees_soloist()) {
        commande.arg("--data-dir").arg(donnees);
    }
    let mut enfant = commande
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(moteur::SANS_FENETRE)
        .spawn()
        .map_err(|e| format!("Soloist ne démarre pas ({e})"))?;
    if let Some(mut entree) = enfant.stdin.take() {
        // Une erreur ici se verra au code de sortie.
        let _ = writeln!(entree, "{cle}");
    }
    match enfant.wait() {
        Ok(etat) if etat.success() => Ok(()),
        _ => Err("Soloist n'a pas pu enregistrer cette clé : vérifie-la".into()),
    }
}

// --- L'interface ---

#[derive(Clone, Copy, Debug, PartialEq)]
enum Etape {
    Installation,
    Cle,
    Identifiant,
    Fini,
}

/// Une fois Soloist en place, on ne demande que ce qui manque.
fn apres_installation(cle: bool, client_id: bool) -> Etape {
    match (cle, client_id) {
        (false, _) => Etape::Cle,
        (true, false) => Etape::Identifiant,
        (true, true) => Etape::Fini,
    }
}

pub struct Assistant {
    fond: verre::Fond,
    etape: Etape,
    travail: Arc<Mutex<Travail>>,
    racine: PathBuf,
    copier: bool,
    mise_a_jour: bool,
    cle: String,
    client_id: String,
    erreur: Option<String>,
}

impl Assistant {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        charger_polices(&cc.egui_ctx);
        appliquer_style(&cc.egui_ctx);
        let (racine, copier, erreur) = match destination() {
            Ok((racine, copier)) => (racine, copier, None),
            Err(e) => (PathBuf::new(), false, Some(e)),
        };
        Self {
            fond: verre::Fond::new(cc),
            etape: Etape::Installation,
            travail: Arc::new(Mutex::new(Travail::Attente)),
            mise_a_jour: deja_installee(&racine, copier),
            racine,
            copier,
            cle: String::new(),
            client_id: compte::client_id_enregistre().unwrap_or_default(),
            erreur,
        }
    }

    fn lancer(&self, ctx: &egui::Context) {
        let (travail, ctx) = (self.travail.clone(), ctx.clone());
        let (racine, copier) = (self.racine.clone(), self.copier);
        *travail.lock().unwrap() = Travail::EnCours("Préparation…", 0.0);
        thread::spawn(move || {
            let suivre = |texte, part| {
                *travail.lock().unwrap() = Travail::EnCours(texte, part);
                ctx.request_repaint();
            };
            let resultat = installer(&racine, copier, &suivre);
            *travail.lock().unwrap() = match resultat {
                Ok(()) => Travail::Fini,
                Err(erreur) => Travail::Erreur(erreur),
            };
            ctx.request_repaint();
        });
    }

    fn installation(&mut self, ui: &mut egui::Ui) {
        let travail = self.travail.lock().unwrap().clone();
        if travail == Travail::Fini {
            let client_id = compte::client_id_enregistre().is_some_and(|id| !id.is_empty());
            self.etape = apres_installation(cle_presente(), client_id);
            // Le travail est fini : « Changer mes clés » ne doit pas y revenir.
            *self.travail.lock().unwrap() = Travail::Attente;
            ui.ctx().request_repaint();
            return;
        }
        if self.mise_a_jour {
            entete(
                ui,
                "Mettre à jour Ondine",
                "Ondine est déjà installée sur ce PC.",
            );
        } else if !self.copier {
            entete(
                ui,
                "Réparer Ondine",
                "Soloist, le lecteur, va être remis à neuf.",
            );
        } else {
            entete(
                ui,
                "Bienvenue dans Ondine",
                "Il te faut juste un compte Spotify Premium.",
            );
        }
        ui.label("Ondine va :");
        ui.add_space(4.0);
        if self.mise_a_jour {
            ui.label("•  se fermer si elle est ouverte, puis passer à la nouvelle version ;");
        } else if self.copier {
            ui.label("•  s'installer et ajouter un raccourci sur ton bureau ;");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("•  télécharger");
            lien(ui, "Soloist", PAGE_SOLOIST);
            ui.label("(le lecteur officiel) directement chez Spotify ;");
        });
        ui.label(if self.mise_a_jour || !self.copier {
            "•  garder tes clés, tes réglages et ta connexion."
        } else {
            "•  te demander ta clé Soloist, puis ton Client ID."
        });
        ui.add_space(10.0);
        let dossier = format!("Dossier : {}", self.racine.display());
        ui.label(RichText::new(dossier).size(12.0).color(theme::discret()));
        ui.add_space(24.0);

        match travail {
            Travail::EnCours(texte, part) => {
                ui.label(texte);
                ui.add_space(8.0);
                let (zone, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                ui.painter().rect_filled(zone, 3, theme::rail());
                let fait = zone.with_max_x(zone.left() + zone.width() * part);
                ui.painter().rect_filled(fait, 3, accent());
            }
            Travail::Erreur(erreur) => {
                alerte(ui, &erreur);
                if pages::bouton_texte(ui, "Réessayer", true) {
                    self.lancer(ui.ctx());
                }
            }
            _ if self.erreur.is_none() => {
                let texte = if self.mise_a_jour {
                    "Mettre à jour"
                } else if !self.copier {
                    "Réparer"
                } else {
                    "Installer"
                };
                if pages::bouton_texte(ui, texte, true) {
                    self.lancer(ui.ctx());
                }
            }
            _ => {}
        }
    }

    fn cle(&mut self, ui: &mut egui::Ui) {
        entete(
            ui,
            "Ta clé Soloist",
            "C'est elle qui autorise le lecteur. Ne la donne à personne : chacun a la sienne.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("1.  Ouvre");
            lien(ui, "ta page Soloist", PAGE_CLE);
            ui.label("et connecte-toi avec ton compte Premium.");
        });
        ui.label("2.  Génère une clé (« API key ») et copie-la.");
        ui.label("3.  Colle-la ici :");
        ui.add_space(12.0);
        champ(ui, &mut self.cle, "Clé Soloist", true);
        ui.add_space(14.0);
        let cle = self.cle.trim().to_string();
        // La même règle que Soloist : une ligne, sans espace.
        let valide = !cle.is_empty() && cle.len() <= 4096 && !cle.contains(char::is_whitespace);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(valide, |ui| {
                if pages::bouton_texte(ui, "Continuer", true) {
                    match enregistrer_cle(&self.racine, &cle) {
                        Ok(()) => {
                            self.cle.clear();
                            self.aller(Etape::Identifiant);
                        }
                        Err(erreur) => self.erreur = Some(erreur),
                    }
                }
            });
            if cle_presente() && pages::bouton_texte(ui, "Garder ma clé actuelle", false) {
                self.cle.clear();
                self.aller(Etape::Identifiant);
            }
        });
        if !valide && !cle.is_empty() {
            note(ui, "Une clé ne contient pas d'espace.");
        }
    }

    fn identifiant(&mut self, ui: &mut egui::Ui) {
        entete(
            ui,
            "Ton Client ID",
            "Il donne accès à ta bibliothèque : playlists, titres aimés, recherche.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("1.  Ouvre");
            lien(ui, "ton tableau de bord Spotify", PAGE_APPLICATIONS);
            ui.label("et crée une application.");
        });
        ui.label("2.  Mets le nom que tu veux, et coche « Web API ».");
        ui.horizontal_wrapped(|ui| {
            ui.label("3.  « Redirect URI » :");
            ui.label(RichText::new(compte::RETOUR).color(accent()));
            if ui.button("Copier").clicked() {
                ui.ctx().copy_text(compte::RETOUR.to_string());
            }
        });
        ui.label("4.  Enregistre, copie le « Client ID » et colle-le ici :");
        ui.add_space(12.0);
        champ(ui, &mut self.client_id, "Client ID", false);
        ui.add_space(14.0);
        let id = self.client_id.trim().to_string();
        let valide = pages::client_id_valide(&id);
        ui.add_enabled_ui(valide, |ui| {
            if pages::bouton_texte(ui, "Continuer", true) {
                match compte::enregistrer_client_id(&id) {
                    Ok(()) => self.aller(Etape::Fini),
                    Err(erreur) => self.erreur = Some(erreur),
                }
            }
        });
        if !valide && !id.is_empty() {
            note(ui, "Le Client ID fait 32 caractères.");
        }
        note(
            ui,
            "Le « Client secret » ne sert pas : ne le colle nulle part.",
        );
    }

    fn fini(&mut self, ui: &mut egui::Ui) {
        if (self.mise_a_jour || !self.copier) && compte::deja_connecte() {
            let titre = if self.mise_a_jour {
                "Ondine est à jour !"
            } else {
                "C'est réparé !"
            };
            let bas = "Tes clés, tes réglages et ta connexion sont toujours là.";
            entete(ui, titre, bas);
            self.boutons_fin(ui);
            return;
        }
        entete(
            ui,
            "C'est prêt !",
            "Encore deux petites choses à l'ouverture :",
        );
        ui.label("1.  Ton navigateur va s'ouvrir : accepte la connexion à Spotify.");
        ui.label("2.  Dans l'appli Spotify, sur le même réseau, choisis « Lecteur Rust »");
        ui.label("     dans la liste des appareils.");
        ui.add_space(8.0);
        note(
            ui,
            "Si Windows demande d'autoriser Soloist sur le réseau, accepte pour les réseaux \
             privés : sinon l'appli Spotify ne le verra pas.",
        );
        ui.add_space(20.0);
        self.boutons_fin(ui);
    }

    fn boutons_fin(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            self.bouton_ouvrir(ui);
            if pages::bouton_texte(ui, "Changer mes clés", false) {
                self.aller(Etape::Cle);
            }
        });
    }

    fn bouton_ouvrir(&mut self, ui: &mut egui::Ui) {
        if pages::bouton_texte(ui, "Ouvrir Ondine", true) {
            match self.ouvrir() {
                Ok(()) => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                Err(e) => self.erreur = Some(format!("Ondine ne s'ouvre pas ({e})")),
            }
        }
    }

    fn ouvrir(&self) -> io::Result<()> {
        let programme = if self.copier {
            self.racine.join("Ondine.exe")
        } else {
            std::env::current_exe()?
        };
        let mut commande = Command::new(programme);
        if essai().is_some() {
            commande.arg("--demo");
        } else if !compte::deja_connecte() {
            commande.arg("--connexion");
        }
        commande.current_dir(&self.racine).spawn().map(drop)
    }

    fn aller(&mut self, etape: Etape) {
        self.erreur = None;
        self.etape = etape;
    }
}

impl eframe::App for Assistant {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.fond.dessiner(ui, None, None);
        let tout = ui.max_rect();
        let haut = tout.with_max_y(tout.top() + 60.0);
        fenetre::poignee(ui, haut, "barre de l'assistant", 0.0);
        let mut barre = ui.new_child(
            UiBuilder::new()
                .max_rect(haut.shrink2(vec2(20.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if bouton(
            &mut barre,
            Icone::Fermer,
            30.0,
            None,
            theme::texte(),
            "Fermer",
        ) {
            barre.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        let logo = pos2(haut.left() + 36.0, haut.center().y);
        ui.painter()
            .text(logo, Align2::LEFT_CENTER, "Ondine", titre(22.0), accent());

        let zone = Rect::from_min_max(
            pos2(tout.left() + 36.0, haut.bottom() + 10.0),
            tout.max - vec2(36.0, 28.0),
        );
        let mut contenu = ui.new_child(UiBuilder::new().max_rect(zone));
        let ui = &mut contenu;
        ui.spacing_mut().item_spacing.y = 6.0;
        if !self.mise_a_jour && self.copier {
            progression(ui, self.etape);
        }
        ui.add_space(20.0);
        match self.etape {
            Etape::Installation => self.installation(ui),
            Etape::Cle => self.cle(ui),
            Etape::Identifiant => self.identifiant(ui),
            Etape::Fini => self.fini(ui),
        }
        if let Some(erreur) = &self.erreur {
            ui.add_space(12.0);
            alerte(ui, erreur);
        }
    }
}

/// Quatre traits : ceux des étapes atteintes sont verts.
fn progression(ui: &mut egui::Ui, etape: Etape) {
    const ESPACE: f32 = 8.0;
    let (zone, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    let largeur = (zone.width() - 3.0 * ESPACE) / 4.0;
    for i in 0..4 {
        let gauche = zone.left() + i as f32 * (largeur + ESPACE);
        let trait_ = Rect::from_min_size(pos2(gauche, zone.top()), vec2(largeur, 4.0));
        let couleur = if i <= etape as usize {
            accent()
        } else {
            theme::rail()
        };
        ui.painter().rect_filled(trait_, 2, couleur);
    }
}

fn entete(ui: &mut egui::Ui, haut: &str, bas: &str) {
    ui.label(RichText::new(haut).font(titre(28.0)));
    ui.label(RichText::new(bas).color(theme::discret()));
    ui.add_space(18.0);
}

fn lien(ui: &mut egui::Ui, texte: &str, adresse: &str) {
    ui.hyperlink_to(RichText::new(texte).color(accent()), adresse);
}

fn note(ui: &mut egui::Ui, texte: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(texte).size(12.5).color(theme::discret()));
}

fn alerte(ui: &mut egui::Ui, erreur: &str) {
    const ROUGE: Color32 = Color32::from_rgb(255, 140, 130);
    ui.label(RichText::new(format!("Problème : {erreur}.")).color(ROUGE));
    ui.add_space(8.0);
}

fn champ(ui: &mut egui::Ui, texte: &mut String, indice: &str, cache: bool) {
    ui.add(
        TextEdit::singleline(texte)
            .hint_text(indice)
            .password(cache)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(12, 9)),
    );
}

pub fn ouvrir_assistant() -> eframe::Result {
    let mut fenetre = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_inner_size([600.0, 520.0]);
    if let Ok(icone) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/ondine.png")) {
        fenetre = fenetre.with_icon(icone);
    }
    let options = eframe::NativeOptions {
        viewport: fenetre,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Installer Ondine",
        options,
        Box::new(|cc| Ok(Box::new(Assistant::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(fichiers: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (nom, contenu) in fichiers {
            zip.start_file(*nom, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(contenu.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn reconnait_une_mise_a_jour() {
        let racine = std::env::temp_dir().join(format!("ondine-maj-{}", std::process::id()));
        fs::create_dir_all(&racine).unwrap();
        assert!(!deja_installee(&racine, true));
        fs::write(racine.join("Ondine.exe"), "ancien").unwrap();
        assert!(deja_installee(&racine, true));
        // Réparer sur place n'est pas une mise à jour.
        assert!(!deja_installee(&racine, false));
        fs::remove_dir_all(&racine).unwrap();
    }

    #[test]
    fn ne_redemande_pas_les_cles() {
        assert_eq!(apres_installation(true, true), Etape::Fini);
        assert_eq!(apres_installation(true, false), Etape::Identifiant);
        assert_eq!(apres_installation(false, true), Etape::Cle);
    }

    #[test]
    fn archive_de_soloist() {
        let racine = std::env::temp_dir().join(format!("ondine-test-{}", std::process::id()));
        let dossier = racine.join("soloist");
        fs::create_dir_all(&dossier).unwrap();
        // Une ancienne version est bien remplacée.
        fs::write(dossier.join("soloist.exe"), "ancien").unwrap();
        let bonne = archive(&[("soloist.exe", "neuf"), ("../piege.txt", "x")]);
        extraire(&bonne, &dossier).unwrap();
        assert_eq!(fs::read(dossier.join("soloist.exe")).unwrap(), b"neuf");
        // Rien n'est écrit hors du dossier.
        assert!(!racine.join("piege.txt").exists());
        // Une archive sans Soloist, ou abîmée, est refusée.
        assert!(extraire(&archive(&[("autre.txt", "x")]), &dossier).is_err());
        assert!(extraire(b"pas un zip", &dossier).is_err());
        fs::remove_dir_all(&racine).unwrap();
    }
}
