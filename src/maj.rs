//! Mise à jour automatique : au lancement, regarde la dernière version publiée sur GitHub.
//!
//! Le fichier est téléchargé en fond, vérifié, puis mis à la place de l'ancien. Rien n'est coupé :
//! la nouvelle version démarre au prochain lancement, ou avec le bouton « Relancer ».

use std::fs;
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{installation, moteur, reglages};

type Resultat<T> = Result<T, String>;
type Version = [u32; 3];

const API: &str = "https://api.github.com/repos/Synntraxx/ondine/releases/latest";
/// Un fichier rangé ailleurs est refusé.
const FICHIERS: &str = "https://github.com/Synntraxx/ondine/releases/download/";
const NOM: &str = "Installer.Ondine.exe";
pub const ACTUELLE: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub enum Etat {
    /// Désactivée, ou pas encore regardé.
    Repos,
    Recherche,
    AJour,
    /// Version, et avancement entre 0 et 1.
    Telechargement(String, f32),
    /// En place : il ne reste qu'à relancer Ondine.
    Prete(String),
    Erreur(String),
}

static ETAT: Mutex<Etat> = Mutex::new(Etat::Repos);

pub fn etat() -> Etat {
    ETAT.lock().unwrap().clone()
}

/// La version publiée, plus récente que celle-ci.
#[derive(Debug, PartialEq)]
struct Nouvelle {
    version: String,
    adresse: String,
    empreinte: String,
}

/// Où chercher. Un faux GitHub, sur ce PC, sert aux essais ; jamais dans la version installée.
fn sources() -> (String, String) {
    if cfg!(debug_assertions)
        && let Ok(essai) = std::env::var("ONDINE_MAJ")
    {
        return (format!("{essai}/latest"), format!("{essai}/"));
    }
    (API.into(), FICHIERS.into())
}

/// Seule une Ondine installée se met à jour, pas celle qu'on est en train de programmer.
fn programme() -> Option<PathBuf> {
    let chemin = std::env::current_exe().ok()?;
    let installee = chemin.file_name()?.eq_ignore_ascii_case("Ondine.exe");
    let essai = cfg!(debug_assertions) && std::env::var_os("ONDINE_MAJ").is_some();
    let demo = std::env::args().any(|a| a == "--demo");
    (installee && (essai || !(demo || cfg!(debug_assertions)))).then_some(chemin)
}

/// À lancer une fois, au démarrage.
pub fn demarrer(rafraichir: impl Fn() + Send + 'static) {
    let Some(programme) = programme() else { return };
    thread::spawn(move || {
        nettoyer(&programme);
        if !reglages::actuels().maj_auto {
            return;
        }
        let noter = |etat| {
            *ETAT.lock().unwrap() = etat;
            rafraichir();
        };
        noter(Etat::Recherche);
        noter(match chercher_et_poser(&programme, &noter) {
            Ok(Some(version)) => Etat::Prete(version),
            Ok(None) => Etat::AJour,
            Err(erreur) => Etat::Erreur(erreur),
        });
    });
}

fn chercher_et_poser(programme: &Path, noter: &dyn Fn(Etat)) -> Resultat<Option<String>> {
    let (api, fichiers) = sources();
    let reponse = installation::recevoir(&api, &|_| {})?;
    let reponse: Value =
        serde_json::from_slice(&reponse).map_err(|_| "réponse de GitHub illisible")?;
    let Some(nouvelle) = lire_reponse(&reponse, ACTUELLE, &fichiers)? else {
        return Ok(None);
    };
    let version = nouvelle.version.clone();
    noter(Etat::Telechargement(version.clone(), 0.0));
    let contenu = installation::recevoir(&nouvelle.adresse, &|part| {
        noter(Etat::Telechargement(version.clone(), part));
    })?;
    if empreinte(&contenu) != nouvelle.empreinte {
        return Err("le fichier reçu est abîmé".into());
    }
    poser(programme, &contenu, &version)?;
    Ok(Some(version))
}

/// Ce que dit GitHub. Rien si on a déjà la dernière version.
fn lire_reponse(reponse: &Value, actuelle: &str, fichiers: &str) -> Resultat<Option<Nouvelle>> {
    let nom = reponse["tag_name"].as_str().unwrap_or_default();
    let version = nom.trim_start_matches('v');
    let publiee = numeros(version).ok_or("numéro de version illisible")?;
    if Some(publiee) <= numeros(actuelle) {
        return Ok(None);
    }
    let fichier = reponse["assets"]
        .as_array()
        .and_then(|liste| liste.iter().find(|f| f["name"] == NOM))
        .ok_or("la nouvelle version n'a pas d'installateur")?;
    let adresse = fichier["browser_download_url"].as_str().unwrap_or_default();
    if !adresse.starts_with(fichiers) {
        return Err("adresse de téléchargement inattendue".into());
    }
    let empreinte = fichier["digest"]
        .as_str()
        .and_then(|e| e.strip_prefix("sha256:"))
        .filter(|e| e.len() == 64)
        .ok_or("la nouvelle version n'a pas d'empreinte")?;
    Ok(Some(Nouvelle {
        version: version.into(),
        adresse: adresse.into(),
        empreinte: empreinte.to_lowercase(),
    }))
}

/// « 1.12.3 » : comparés comme des nombres, sinon 0.10 passerait avant 0.9.
pub fn numeros(version: &str) -> Option<Version> {
    let nombres: Vec<u32> = version
        .split('.')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    nombres.try_into().ok()
}

fn empreinte(contenu: &[u8]) -> String {
    Sha256::digest(contenu)
        .iter()
        .map(|octet| format!("{octet:02x}"))
        .collect()
}

fn a_cote(programme: &Path) -> (PathBuf, PathBuf) {
    (
        programme.with_file_name("Ondine.nouveau.exe"),
        programme.with_file_name("Ondine.ancien.exe"),
    )
}

/// Essaie le nouveau programme, puis le met à la place de l'ancien.
fn poser(programme: &Path, contenu: &[u8], version: &str) -> Resultat<()> {
    let (nouveau, ancien) = a_cote(programme);
    let pose = (|| {
        fs::write(&nouveau, contenu)
            .map_err(|e| format!("impossible d'écrire le fichier ({e})"))?;
        // Il doit démarrer, et être bien la version annoncée : sinon elle reviendrait sans fin.
        if version_de(&nouveau).as_deref() != Some(version) {
            return Err("la nouvelle version ne démarre pas".to_string());
        }
        echanger(programme, &nouveau, &ancien)
    })();
    if pose.is_err() {
        let _ = fs::remove_file(&nouveau);
    }
    pose
}

/// Windows interdit d'effacer un programme ouvert, mais accepte de le renommer.
fn echanger(programme: &Path, nouveau: &Path, ancien: &Path) -> Resultat<()> {
    let rate = |e: io::Error| format!("impossible de remplacer Ondine ({e})");
    let _ = fs::remove_file(ancien);
    fs::rename(programme, ancien).map_err(rate)?;
    fs::rename(nouveau, programme).map_err(|e| {
        // On remet l'ancienne : Ondine doit toujours pouvoir s'ouvrir.
        let _ = fs::rename(ancien, programme);
        rate(e)
    })
}

/// Demande sa version à un programme, sans l'attendre plus de quinze secondes.
fn version_de(programme: &Path) -> Option<String> {
    let mut enfant = Command::new(programme)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(moteur::SANS_FENETRE)
        .spawn()
        .ok()?;
    let debut = Instant::now();
    while enfant.try_wait().ok()?.is_none() {
        if debut.elapsed() > Duration::from_secs(15) {
            let _ = enfant.kill();
            let _ = enfant.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let sortie = enfant.wait_with_output().ok()?;
    let texte = String::from_utf8(sortie.stdout).ok()?;
    sortie.status.success().then(|| texte.trim().to_string())
}

/// Réponse à `--version`.
pub fn dire_version() {
    let _ = writeln!(io::stdout(), "{ACTUELLE}");
}

/// Efface l'ancienne version. Elle est peut-être encore en train de se fermer.
fn nettoyer(programme: &Path) {
    let (nouveau, ancien) = a_cote(programme);
    for reste in [nouveau, ancien] {
        for _ in 0..10 {
            if !reste.exists() || fs::remove_file(&reste).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Ouvre la nouvelle version. Elle attend que celle-ci soit fermée.
pub fn relancer() -> io::Result<()> {
    let programme = std::env::current_exe()?;
    let arguments = std::env::args()
        .skip(1)
        .filter(|a| a == "--demo" || a == "--aimes");
    Command::new(&programme)
        .args(arguments)
        .arg(format!("--apres={}", std::process::id()))
        .current_dir(programme.parent().unwrap_or(&programme))
        .spawn()
        .map(drop)
}

/// L'Ondine qui a ouvert celle-ci avec « Relancer ».
fn precedente() -> Option<u32> {
    std::env::args().find_map(|a| a.strip_prefix("--apres=")?.parse().ok())
}

pub fn apres_une_autre() -> bool {
    precedente().is_some()
}

/// Attend la fin de l'Ondine précédente : en se fermant, elle arrête Soloist.
pub fn attendre_la_precedente() {
    let Some(pid) = precedente() else { return };
    let debut = Instant::now();
    while moteur::existe(pid) && debut.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reponse(version: &str, adresse: &str) -> Value {
        json!({
            "tag_name": version,
            "assets": [
                { "name": "autre.zip" },
                {
                    "name": NOM,
                    "browser_download_url": adresse,
                    "digest": format!("sha256:{}", "AB".repeat(32)),
                },
            ],
        })
    }

    #[test]
    fn reconnait_une_nouvelle_version() {
        let bonne = format!("{FICHIERS}v0.10.0/{NOM}");
        let lire = |v: &str, a: &str| lire_reponse(&reponse(v, a), "0.9.4", FICHIERS);
        let nouvelle = lire("v0.10.0", &bonne).unwrap().unwrap();
        assert_eq!(nouvelle.version, "0.10.0");
        assert_eq!(nouvelle.empreinte, "ab".repeat(32));
        // La même, ou une plus vieille : rien à faire.
        assert_eq!(lire("v0.9.4", &bonne), Ok(None));
        assert_eq!(lire("v0.8.9", &bonne), Ok(None));
        // Tout ce qui est bizarre est refusé.
        assert!(lire("v0.10.0", "https://ailleurs.example/x.exe").is_err());
        assert!(lire("demain", &bonne).is_err());
        assert!(lire_reponse(&json!({ "tag_name": "v9.0.0" }), "0.9.4", FICHIERS).is_err());
        let mut sans = reponse("v0.10.0", &bonne);
        sans["assets"][1]["digest"] = Value::Null;
        assert!(lire_reponse(&sans, "0.9.4", FICHIERS).is_err());
    }

    #[test]
    fn un_mauvais_fichier_ne_remplace_rien() {
        let dossier = std::env::temp_dir().join(format!("ondine-auto-{}", std::process::id()));
        fs::create_dir_all(&dossier).unwrap();
        let programme = dossier.join("Ondine.exe");
        fs::write(&programme, "ancienne").unwrap();
        assert!(poser(&programme, b"pas un programme", "9.0.0").is_err());
        assert_eq!(fs::read(&programme).unwrap(), b"ancienne");
        let (nouveau, ancien) = a_cote(&programme);
        assert!(!nouveau.exists() && !ancien.exists());
        // L'échange qui échoue au milieu remet l'ancienne.
        assert!(echanger(&programme, &nouveau, &ancien).is_err());
        assert_eq!(fs::read(&programme).unwrap(), b"ancienne");
        // Celui qui marche garde l'ancienne à côté, puis le ménage l'efface.
        fs::write(&nouveau, "nouvelle").unwrap();
        echanger(&programme, &nouveau, &ancien).unwrap();
        assert_eq!(fs::read(&programme).unwrap(), b"nouvelle");
        nettoyer(&programme);
        assert!(!ancien.exists());
        fs::remove_dir_all(&dossier).unwrap();
    }

    /// Interroge le vrai GitHub, et télécharge vraiment la version publiée.
    #[test]
    #[ignore = "a besoin d'internet"]
    fn vraie_version_publiee() {
        let recu = installation::recevoir(API, &|_| {}).unwrap();
        let recu: Value = serde_json::from_slice(&recu).unwrap();
        let publiee = lire_reponse(&recu, "0.0.1", FICHIERS).unwrap().unwrap();
        let contenu = installation::recevoir(&publiee.adresse, &|_| {}).unwrap();
        println!("version {}, {} octets", publiee.version, contenu.len());
        assert_eq!(empreinte(&contenu), publiee.empreinte);
        assert!(contenu.starts_with(b"MZ"));
    }
}
