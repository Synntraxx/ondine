//! Multi-sortie : le son de Soloist, rejoué en direct sur d'autres appareils.
//!
//! Soloist joue sur la sortie normale de Windows. On écoute ce qu'il joue, et on l'envoie aussi
//! ailleurs, avec un tout petit retard. Rien n'est enregistré. Chaque appareil a son propre fil :
//! si l'un décroche, les autres continuent.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use crate::egaliseur::{self, Correction};
use crate::{Icone, moteur, notifs, reglages};

type Resultat<T> = Result<T, Box<dyn std::error::Error>>;
/// Un instant de son : gauche et droite.
type Son = [f32; 2];

pub const FREQUENCE: usize = 48_000;
/// Sous quel nom ranger les problèmes de l'égaliseur, à la place d'un appareil.
pub const EGALISEUR: &str = "égaliseur";
const OCTETS: usize = 8;
/// Réserve minimale : Windows livre le son par paquets de 10 ms.
const RESERVE: usize = FREQUENCE / 50;
/// Son déjà confié à l'appareil, d'avance.
const AVANCE: usize = FREQUENCE / 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Appareil {
    pub id: String,
    pub nom: String,
    /// La sortie normale de Windows : Soloist y joue déjà.
    pub principal: bool,
}

struct Connus {
    appareils: Vec<Appareil>,
    date: Option<Instant>,
}

static CONNUS: Mutex<Connus> = Mutex::new(Connus {
    appareils: Vec::new(),
    date: None,
});
/// Ce qui empêche une sortie de marcher : (appareil, raison).
static PROBLEMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Les sorties branchées. La liste est relue de temps en temps, sans faire attendre l'interface.
pub fn appareils(rafraichir: impl FnOnce() + Send + 'static) -> Vec<Appareil> {
    let mut connus = CONNUS.lock().unwrap();
    if connus
        .date
        .is_none_or(|d| d.elapsed() > Duration::from_secs(3))
    {
        connus.date = Some(Instant::now());
        thread::spawn(move || {
            let _ = wasapi::initialize_mta();
            if let Ok(liste) = lister_ou_inventer() {
                CONNUS.lock().unwrap().appareils = liste;
                rafraichir();
            }
        });
    }
    connus.appareils.clone()
}

/// Relit la liste tout de suite, sans attendre.
pub fn actualiser() {
    CONNUS.lock().unwrap().date = None;
}

pub fn probleme(id: &str) -> Option<String> {
    let problemes = PROBLEMES.lock().unwrap();
    problemes.iter().find(|p| p.0 == id).map(|p| p.1.clone())
}

fn noter(id: &str, probleme: Option<String>) {
    let mut problemes = PROBLEMES.lock().unwrap();
    problemes.retain(|p| p.0 != id);
    problemes.extend(probleme.map(|raison| (id.to_string(), raison)));
}

/// En mode démo, des appareils inventés : les vrais n'ont rien à faire sur une capture d'écran.
fn lister_ou_inventer() -> Resultat<Vec<Appareil>> {
    if !std::env::args().any(|a| a == "--demo") {
        return lister();
    }
    let noms = ["Casque", "Enceinte du salon", "Écran"];
    let appareil = |(i, nom): (usize, &str)| Appareil {
        id: format!("demo{i}"),
        nom: nom.into(),
        principal: i == 0,
    };
    Ok(noms.into_iter().enumerate().map(appareil).collect())
}

fn lister() -> Resultat<Vec<Appareil>> {
    let enumerateur = DeviceEnumerator::new()?;
    let principal = enumerateur
        .get_default_device(Direction::Render)
        .and_then(|a| a.get_id())
        .unwrap_or_default();
    let liste = enumerateur.get_device_collection(Direction::Render)?;
    let mut appareils = Vec::new();
    for i in 0..liste.get_nbr_devices()? {
        let appareil = liste.get_device_at_index(i)?;
        let id = appareil.get_id()?;
        appareils.push(Appareil {
            nom: appareil.get_friendlyname()?,
            principal: id == principal,
            id,
        });
    }
    Ok(appareils)
}

/// À lancer une fois. Un fil par sortie choisie, ouvert et fermé au fil des réglages.
pub fn demarrer(soloist: PathBuf) {
    thread::spawn(move || {
        let mut fils: HashMap<String, thread::JoinHandle<()>> = HashMap::new();
        loop {
            fils.retain(|_, fil| !fil.is_finished());
            for sortie in &reglages::actuels().sorties {
                if !fils.contains_key(&sortie.id) {
                    let (soloist, id) = (soloist.clone(), sortie.id.clone());
                    let fil = thread::spawn(move || servir(&soloist, &id));
                    fils.insert(sortie.id.clone(), fil);
                }
            }
            thread::sleep(Duration::from_millis(300));
        }
    });
}

/// S'occupe d'un appareil tant qu'il est choisi : après un problème, réessaie.
fn servir(soloist: &Path, id: &str) {
    let _ = wasapi::initialize_mta();
    while reglages::sortie(id).is_some() {
        let mut jouait = false;
        let resultat = rejouer(soloist, id, &mut jouait);
        let probleme = resultat.err().map(resumer);
        noter(id, probleme.clone());
        if let Some(raison) = probleme {
            // Il marchait et il décroche : on le dit une fois, pas à chaque essai.
            if jouait && let Some(sortie) = reglages::sortie(id) {
                notifs::dire(Icone::Sorties, format!("{} a décroché", sortie.nom), raison);
            }
            thread::sleep(Duration::from_secs(2));
        }
    }
    noter(id, None);
}

/// Les erreurs de Windows sont en anglais, avec un code : on les résume.
fn resumer(erreur: Box<dyn std::error::Error>) -> String {
    if format!("{erreur:?}").contains("8889000A") {
        "une autre application garde cet appareil pour elle seule".into()
    } else if erreur.is::<wasapi::WasapiError>() {
        "Windows refuse cet appareil, ou il vient d'être débranché".into()
    } else {
        erreur.to_string()
    }
}

/// Rejoue le son corrigé par l'égaliseur sur la sortie de Windows, tant qu'il est allumé.
pub fn servir_corrige(soloist: &Path) {
    servir_corrige_pid(|| moteur::processus_principal(soloist));
}

/// `trouver` : le programme à corriger.
pub fn servir_corrige_pid(trouver: impl Fn() -> Option<u32>) {
    let _ = wasapi::initialize_mta();
    loop {
        if !egaliseur::voulu() {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let consigne = || Consigne {
            continuer: egaliseur::voulu(),
            volume: 1.0,
            retard: 0.0,
        };
        let resultat = trouver()
            .ok_or_else(|| "Soloist ne tourne pas".into())
            .and_then(|pid| rejouer_programme(pid, None, consigne, &mut false));
        // Soloist retrouve son volume : mieux vaut un son sans correction que pas de son.
        egaliseur::arreter_battement();
        let probleme = resultat.err().map(resumer);
        let rate = probleme.is_some();
        noter(EGALISEUR, probleme);
        if rate {
            thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Rejoue le son de Soloist sur l'appareil `id`, tant qu'il est choisi. `jouait` : a-t-il démarré ?
fn rejouer(soloist: &Path, id: &str, jouait: &mut bool) -> Resultat<()> {
    let pid = moteur::processus_principal(soloist).ok_or("Soloist ne tourne pas")?;
    let consigne = || {
        let sortie = reglages::sortie(id);
        Consigne {
            continuer: sortie.is_some(),
            volume: sortie.as_ref().map_or(0.0, |s| s.volume / 100.0),
            retard: sortie.as_ref().map_or(0.0, |s| s.retard),
        }
    };
    rejouer_programme(pid, Some(id), consigne, jouait)
}

struct Consigne {
    continuer: bool,
    volume: f32,
    /// En millièmes de seconde.
    retard: f32,
}

/// `voulu` : l'appareil. Sans lui, la sortie de Windows, avec le son corrigé.
fn rejouer_programme(
    pid: u32,
    voulu: Option<&str>,
    consigne: impl Fn() -> Consigne,
    jouait: &mut bool,
) -> Resultat<()> {
    /// Sans son pendant ce temps, on laisse l'appareil se reposer.
    const SILENCE: Duration = Duration::from_secs(10);
    let lancement = moteur::lancement();
    let enumerateur = DeviceEnumerator::new()?;
    let principal = || {
        enumerateur
            .get_default_device(Direction::Render)
            .and_then(|a| a.get_id())
    };
    let id = match voulu {
        Some(id) => id.to_string(),
        None => principal()?,
    };
    let est_principal = || principal().is_ok_and(|p| p == id);
    if voulu.is_some() && est_principal() {
        return Err("cet appareil est déjà la sortie principale de Windows".into());
    }
    let format = WaveFormat::new(32, 32, SampleType::Float, FREQUENCE, 2, None);

    let mut ecoute = AudioClient::new_application_loopback_client(pid, true)?;
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    ecoute.initialize_client(&format, Direction::Capture, mode, None)?;
    let evenement = ecoute.set_get_eventhandle()?;
    let entree = ecoute.get_audiocaptureclient()?;

    let mut sortie = enumerateur
        .get_device(&id)
        .and_then(|a| a.get_iaudioclient())
        .map_err(|_| "appareil débranché ou éteint")?;
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 500_000,
    };
    sortie.initialize_client(&format, Direction::Render, mode, None)?;
    let rendu = sortie.get_audiorenderclient()?;
    ecoute.start_stream()?;
    noter(voulu.unwrap_or(EGALISEUR), None);
    *jouait = true;
    let mut correction = Correction::new(voulu.is_none());

    let mut tampon = Tampon::default();
    let mut octets = VecDeque::new();
    let mut volume = consigne().volume;
    let mut joue = false;
    let (mut dernier_son, mut verification) = (Instant::now(), Instant::now());
    loop {
        let consigne = consigne();
        // Soloist vient d'être relancé : il faut écouter le nouveau.
        if !consigne.continuer || moteur::lancement() != lancement {
            break;
        }
        if voulu.is_none() {
            egaliseur::battre();
        }
        let _ = evenement.wait_for_event(if joue { 10 } else { 200 });
        while entree.get_next_packet_size()?.unwrap_or(0) > 0 {
            let infos = entree.read_from_device_to_deque(&mut octets)?;
            let muet = infos.flags.silent;
            let complet = octets.len() / OCTETS * OCTETS;
            let recu: Vec<u8> = octets.drain(..complet).collect();
            let lire = |o: &[u8]| {
                let gauche = f32::from_le_bytes([o[0], o[1], o[2], o[3]]);
                let droite = f32::from_le_bytes([o[4], o[5], o[6], o[7]]);
                if muet { [0.0; 2] } else { [gauche, droite] }
            };
            let mut sons: Vec<Son> = recu.chunks_exact(OCTETS).map(lire).collect();
            if sons.iter().any(|son| *son != [0.0; 2]) {
                dernier_son = Instant::now();
            }
            correction.traiter(&mut sons);
            tampon.file.extend(sons);
        }

        // Plus souvent pour l'égaliseur : changer de casque ne doit pas laisser un long silence.
        let pause = if voulu.is_some() { 2000 } else { 400 };
        if verification.elapsed() > Duration::from_millis(pause) {
            verification = Instant::now();
            match (voulu.is_some(), est_principal()) {
                (true, true) => {
                    return Err("cet appareil est déjà la sortie principale de Windows".into());
                }
                (false, false) => break,
                _ => {}
            }
            // Soloist a pu redémarrer : son ancien numéro ne donnerait plus que du silence.
            if dernier_son.elapsed() > SILENCE && !moteur::existe(pid) {
                break;
            }
        }

        if dernier_son.elapsed() > SILENCE {
            if joue {
                sortie.stop_stream()?;
                joue = false;
            }
            tampon = Tampon::default();
            continue;
        }
        let avance = sortie.get_current_padding()? as usize;
        let place = sortie.get_available_space_in_frames()? as usize;
        let nombre = AVANCE.saturating_sub(avance).min(place);
        if nombre > 0 {
            let retard = (consigne.retard.max(0.0) * FREQUENCE as f32 / 1000.0) as usize;
            let mut envoi = Vec::with_capacity(nombre * OCTETS);
            for son in tampon.produire(nombre, RESERVE + retard) {
                // Le volume glisse : un saut ferait un « clic ».
                volume += (consigne.volume - volume) * 0.002;
                for voie in son {
                    envoi.extend_from_slice(&(voie * volume).to_le_bytes());
                }
            }
            rendu.write_to_device(&envoi, None)?;
        }
        if !joue {
            sortie.start_stream()?;
            joue = true;
        }
    }
    if joue {
        sortie.stop_stream()?;
    }
    ecoute.stop_stream()?;
    Ok(())
}

/// Le son en attente entre les deux appareils.
///
/// Leurs horloges ne vont jamais exactement à la même vitesse : on lit un tout petit peu plus
/// vite ou plus lentement (0,2 % au plus, inaudible) pour garder toujours la même réserve.
#[derive(Default)]
struct Tampon {
    file: VecDeque<Son>,
    /// Réserve voulue.
    cible: usize,
    /// Écart moyen avec elle.
    ecart: f64,
    /// Place entre deux échantillons.
    phase: f64,
    /// Assez de réserve pour jouer ?
    pret: bool,
}

impl Tampon {
    fn produire(&mut self, nombre: usize, cible: usize) -> Vec<Son> {
        const TROP: usize = FREQUENCE / 10;
        if cible != self.cible {
            self.cible = cible;
            self.pret = false;
        }
        if !self.pret && self.file.len() >= cible + nombre + 4 {
            self.pret = true;
            self.raccourcir(cible + nombre);
        }
        if !self.pret {
            return vec![[0.0; 2]; nombre];
        }
        if self.file.len() > cible + nombre + TROP {
            self.raccourcir(cible + nombre);
        }
        let ecart = self.file.len() as f64 - (cible + nombre) as f64;
        self.ecart += (ecart - self.ecart) * 0.02;
        let vitesse = 1.0 + (self.ecart / FREQUENCE as f64 * 0.1).clamp(-0.002, 0.002);
        (0..nombre)
            .map(|_| {
                if self.file.len() < 4 {
                    // Plus rien à jouer : on refait une réserve avant de reprendre.
                    self.pret = false;
                    return [0.0; 2];
                }
                let t = self.phase as f32;
                let son = std::array::from_fn(|voie| {
                    entre(std::array::from_fn(|i| self.file[i][voie]), t)
                });
                self.phase += vitesse;
                while self.phase >= 1.0 {
                    self.phase -= 1.0;
                    self.file.pop_front();
                }
                son
            })
            .collect()
    }

    fn raccourcir(&mut self, taille: usize) {
        let trop = self.file.len().saturating_sub(taille);
        self.file.drain(..trop);
        self.ecart = 0.0;
    }
}

/// Courbe douce entre le deuxième et le troisième point.
fn entre([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garde_la_meme_reserve() {
        // Le premier appareil va 0,05 % plus vite que le deuxième, pendant cinq minutes.
        let mut tampon = Tampon::default();
        let (mut recu, mut n) = (0.0, 0_u64);
        let (mut coupures, mut saut, mut avant) = (0, 0.0_f32, 0.0);
        for tour in 0..30_000 {
            recu += 480.0 * 1.0005;
            while (n as f64) < recu {
                let v = (n as f32 % 480.0 / 480.0 * std::f32::consts::TAU).sin();
                tampon.file.push_back([v, -v]);
                n += 1;
            }
            for [g, d] in tampon.produire(480, RESERVE) {
                assert_eq!(g, -d);
                if tour > 10 {
                    saut = saut.max((g - avant).abs());
                }
                avant = g;
            }
            coupures += usize::from(tour > 10 && !tampon.pret);
        }
        assert_eq!(coupures, 0);
        // Une onde continue : aucun « clic ».
        assert!(saut < 0.02, "saut de {saut}");
        assert!(tampon.file.len() < RESERVE + 3000);
    }

    #[test]
    fn le_retard_se_regle() {
        let mut tampon = Tampon::default();
        let mut silence = 0;
        // Un son constant : on compte le silence du début.
        for _ in 0..100 {
            tampon.file.extend([[1.0; 2]; 480]);
            let sons = tampon.produire(480, RESERVE + 4800);
            silence += sons.iter().filter(|s| s[0] == 0.0).count();
        }
        assert!((4800..7200).contains(&silence), "{silence}");
    }

    /// Joue vraiment, sur tous les autres appareils à la fois, le son d'un autre programme.
    /// $env:ONDINE_PID = '1234'; cargo test rejoue_ailleurs -- --ignored --nocapture
    #[test]
    #[ignore = "a besoin d'un programme qui joue du son et de deux sorties"]
    fn rejoue_ailleurs() {
        let pid = std::env::var("ONDINE_PID").unwrap().parse().unwrap();
        let _ = wasapi::initialize_mta();
        let autres = lister().unwrap().into_iter().filter(|a| !a.principal);
        let essayer = |appareil: Appareil| {
            let id = appareil.id.clone();
            let mesure = thread::spawn(move || {
                let _ = wasapi::initialize_mta();
                let appareil = DeviceEnumerator::new().unwrap().get_device(&id).unwrap();
                let compteur = appareil.get_audiometerinformation().unwrap();
                let lire = |_| {
                    thread::sleep(Duration::from_millis(50));
                    usize::from(compteur.get_peak_value().unwrap() > 0.0)
                };
                (0..40).map(lire).sum::<usize>()
            });
            thread::spawn(move || {
                let _ = wasapi::initialize_mta();
                let debut = Instant::now();
                let consigne = || Consigne {
                    continuer: debut.elapsed() < Duration::from_secs(2),
                    volume: 1.0,
                    retard: 0.0,
                };
                let resultat = rejouer_programme(pid, Some(&appareil.id), consigne, &mut false)
                    .map_err(|e| e.to_string());
                let vus = mesure.join().unwrap();
                println!("{} : {resultat:?}, son {vus} fois sur 40", appareil.nom);
                usize::from(resultat.is_ok() && vus > 25)
            })
        };
        let essais: Vec<_> = autres.map(essayer).collect();
        let reussis: usize = essais.into_iter().map(|e| e.join().unwrap()).sum();
        println!("{reussis} sorties en même temps");
        assert!(reussis > 1);
    }
}
