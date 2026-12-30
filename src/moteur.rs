//! Démarre Soloist en arrière-plan avec Ondine, et l'arrête avec elle.
//! Mesure aussi la mémoire utilisée par les deux programmes.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::{egaliseur, installation, maj, reglages};
use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Pas de fenêtre de terminal pour Soloist.
pub const SANS_FENETRE: u32 = 0x0800_0000;

/// Code de sortie de Soloist s'il s'est arrêté tout seul.
static ARRET: AtomicI32 = AtomicI32::new(0);

/// Combien de fois Soloist a été lancé : ceux qui l'écoutent savent ainsi qu'il a changé.
static LANCEMENT: AtomicU32 = AtomicU32::new(0);

pub fn lancement() -> u32 {
    LANCEMENT.load(Ordering::SeqCst)
}

/// Combien de fois de suite Soloist peut s'arrêter avant qu'on parle de panne.
const ESSAIS: u32 = 4;

/// S'il s'arrête tout seul, à quel essai en est-on ? None : on abandonne.
fn essai_suivant(essai: u32, code: i32, duree: Duration) -> Option<u32> {
    // Expiré : le relancer ne sert à rien.
    if code == 10 {
        return None;
    }
    // Il a bien marché un moment : on repart de zéro.
    let essai = if duree > Duration::from_secs(60) {
        1
    } else {
        essai + 1
    };
    (essai < ESSAIS).then_some(essai)
}

/// Lance Soloist. En cas d'échec, l'interface affiche qu'il ne démarre pas.
///
/// Un seul Soloist peut tourner à la fois : si le précédent finit de se fermer, celui-ci s'arrête
/// aussitôt. On réessaie donc un peu avant de parler de panne.
fn lancer(chemin: &Path, essai: u32) {
    let numero = LANCEMENT.fetch_add(1, Ordering::SeqCst) + 1;
    ARRET.store(0, Ordering::Relaxed);
    let mut commande = Command::new(chemin);
    commande.args(["--device-name", "Lecteur Rust", "--ws", "127.0.0.1:9090"]);
    if let Some(niveau) = reglages::actuels().normalisation.option() {
        commande.args(["--volume-normalization", niveau]);
    }
    let lance = commande
        .current_dir(chemin.parent().unwrap_or(chemin))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(SANS_FENETRE)
        .spawn();
    if let Ok(mut soloist) = lance {
        let chemin = chemin.to_path_buf();
        let debut = Instant::now();
        thread::spawn(move || {
            let Ok(etat) = soloist.wait() else { return };
            // Arrêté par nous : ce n'est pas une panne.
            if lancement() != numero {
                return;
            }
            let code = etat.code().unwrap_or(0);
            let Some(essai) = essai_suivant(essai, code, debut.elapsed()) else {
                ARRET.store(code, Ordering::Relaxed);
                return;
            };
            thread::sleep(Duration::from_secs(u64::from(essai)));
            if lancement() == numero {
                lancer(&chemin, essai);
            }
        });
    }
}

/// Ferme tous les Soloist de ce dossier, et attend qu'ils aient vraiment disparu.
fn arreter(chemin: &Path) {
    LANCEMENT.fetch_add(1, Ordering::SeqCst);
    for _ in 0..50 {
        let Some(systeme) = lister() else { return };
        if processus(&systeme, chemin).map(Process::kill).count() == 0 {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Ferme Soloist et le rouvre, pour qu'il prenne ses nouveaux réglages. La musique s'arrête.
pub fn relancer() {
    thread::spawn(|| {
        let Some(chemin) = trouver_soloist() else {
            return;
        };
        arreter(&chemin);
        lancer(&chemin, 0);
    });
}

/// Pourquoi Soloist ne tourne pas, si on le sait.
pub fn panne() -> Option<&'static str> {
    match ARRET.load(Ordering::Relaxed) {
        0 => None,
        10 => Some("Cette version de Soloist a expiré : il faut la mettre à jour."),
        _ if !installation::cle_presente() => {
            Some("Il manque la clé de Soloist : clique sur « Réparer » pour la mettre.")
        }
        _ => Some("Soloist s'est arrêté. Relance-le ; s'il s'arrête encore, répare-le."),
    }
}

/// Soloist, arrêté automatiquement quand cette valeur disparaît.
/// Il tourne en plusieurs processus : on les reconnaît tous à leur chemin.
pub struct Moteur {
    chemin: Option<PathBuf>,
}

impl Moteur {
    pub fn demarrer() -> Self {
        let Some(chemin) = trouver_soloist() else {
            return Self { chemin: None };
        };
        let tourne = |chemin: &Path| lister().is_some_and(|s| processus(&s, chemin).count() > 0);
        if maj::apres_une_autre() {
            // Celui de l'Ondine précédente est peut-être en train de se fermer : le reprendre
            // laisserait Ondine sans lecteur.
            arreter(&chemin);
            lancer(&chemin, 0);
        } else if !tourne(&chemin) {
            lancer(&chemin, 0);
        } else {
            // Déjà lancé (à la main, ou resté ouvert) : on le reprend au lieu d'en ouvrir un
            // second. Sauf s'il était en train de se fermer.
            let (chemin, numero) = (chemin.clone(), lancement());
            thread::spawn(move || {
                for _ in 0..20 {
                    thread::sleep(Duration::from_millis(500));
                    if lancement() != numero {
                        return;
                    }
                    if !tourne(&chemin) {
                        return lancer(&chemin, 0);
                    }
                }
            });
        }
        Self {
            chemin: Some(chemin),
        }
    }

    pub fn chemin(&self) -> Option<PathBuf> {
        self.chemin.clone()
    }
}

impl Drop for Moteur {
    fn drop(&mut self) {
        egaliseur::quitter();
        // Sa fin est voulue : il ne faut pas le relancer.
        LANCEMENT.fetch_add(1, Ordering::SeqCst);
        if let (Some(chemin), Some(systeme)) = (&self.chemin, lister()) {
            for p in processus(&systeme, chemin) {
                p.kill();
            }
        }
    }
}

/// Cherche `soloist\soloist.exe` dans les dossiers au-dessus d'Ondine.
pub fn trouver_soloist() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .ancestors()
        .skip(1)
        .map(|dossier| dossier.join("soloist").join("soloist.exe"))
        .find(|chemin| chemin.is_file())
}

/// Ferme Ondine et le Soloist installés dans `racine`, pour pouvoir les remplacer.
/// Une autre Ondine, rangée ailleurs, n'est pas touchée.
pub fn fermer(racine: &Path) {
    let Some(systeme) = lister() else { return };
    let moi = sysinfo::get_current_pid().ok();
    for chemin in [
        racine.join("Ondine.exe"),
        racine.join("soloist").join("soloist.exe"),
    ] {
        for p in processus(&systeme, &chemin).filter(|p| Some(p.pid()) != moi) {
            p.kill();
        }
    }
}

fn lister() -> Option<System> {
    let mut systeme = System::new().ok()?;
    actualiser(&mut systeme);
    Some(systeme)
}

fn actualiser(systeme: &mut System) {
    systeme.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_memory()
            .with_exe(UpdateKind::OnlyIfNotSet),
    );
}

fn processus<'a>(systeme: &'a System, chemin: &'a Path) -> impl Iterator<Item = &'a Process> {
    systeme
        .processes()
        .values()
        .filter(move |p| p.exe() == Some(chemin))
}

/// Le processus Soloist qui a lancé les autres : l'écouter, c'est les écouter tous.
pub fn processus_principal(chemin: &Path) -> Option<u32> {
    let systeme = lister()?;
    let pids: Vec<_> = processus(&systeme, chemin).map(Process::pid).collect();
    processus(&systeme, chemin)
        .find(|p| p.parent().is_none_or(|parent| !pids.contains(&parent)))
        .map(|p| p.pid().as_u32())
}

/// Ce processus tourne-t-il encore ?
pub fn existe(pid: u32) -> bool {
    lister().is_some_and(|s| s.process(sysinfo::Pid::from_u32(pid)).is_some())
}

/// Mémoire utilisée par Ondine et Soloist, en octets, mise à jour toutes les trois secondes.
pub fn suivre_memoire(soloist: Option<PathBuf>) -> Arc<AtomicU64> {
    let total = Arc::new(AtomicU64::new(0));
    let partage = total.clone();
    thread::spawn(move || {
        let (Ok(moi), Some(mut systeme)) = (sysinfo::get_current_pid(), lister()) else {
            return;
        };
        loop {
            let ondine = systeme.process(moi).map_or(0, Process::memory);
            let soloist: u64 = soloist
                .iter()
                .flat_map(|chemin| processus(&systeme, chemin))
                .map(Process::memory)
                .sum();
            partage.store(ondine + soloist, Ordering::Relaxed);
            thread::sleep(Duration::from_secs(3));
            actualiser(&mut systeme);
        }
    });
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insiste_avant_de_parler_de_panne() {
        let court = Duration::from_secs(1);
        assert_eq!(essai_suivant(0, 1, court), Some(1));
        assert_eq!(essai_suivant(2, 1, court), Some(3));
        assert_eq!(essai_suivant(3, 1, court), None);
        // Il marchait bien depuis longtemps.
        assert_eq!(essai_suivant(3, 1, Duration::from_secs(600)), Some(1));
        // Expiré.
        assert_eq!(essai_suivant(0, 10, court), None);
    }
}
