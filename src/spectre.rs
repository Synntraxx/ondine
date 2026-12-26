//! Mini spectre : écoute le son de Soloist (et de lui seul) et le découpe en fréquences.
//!
//! Rien n'est enregistré : seuls les derniers millièmes de seconde restent en mémoire.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

use crate::{egaliseur, moteur};

pub const BANDES: usize = 32;
const FENETRE: usize = 2048;
pub type Niveaux = [f32; BANDES];

pub struct Spectre {
    niveaux: Arc<Mutex<Niveaux>>,
    actif: Arc<AtomicBool>,
    demo: bool,
    /// État de la capture, pour ONDINE_MESURE.
    diagnostic: Arc<Mutex<String>>,
    /// Ce qui est dessiné : monte vite, redescend doucement.
    affiche: Niveaux,
}

impl Spectre {
    /// `soloist` : chemin du programme à écouter. Sans lui (mode démo), les barres sont simulées.
    pub fn demarrer(soloist: Option<PathBuf>) -> Self {
        let niveaux = Arc::new(Mutex::new([0.0; BANDES]));
        let actif = Arc::new(AtomicBool::new(false));
        let diagnostic = Arc::new(Mutex::new(String::from("arrêté")));
        let demo = soloist.is_none();
        if let Some(chemin) = soloist {
            let (partage, marche, note) = (niveaux.clone(), actif.clone(), diagnostic.clone());
            thread::spawn(move || ecouter(&chemin, &partage, &marche, &note));
        }
        Self {
            niveaux,
            actif,
            demo,
            diagnostic,
            affiche: [0.0; BANDES],
        }
    }

    pub fn niveau(&self) -> f32 {
        self.affiche.iter().sum::<f32>() / BANDES as f32
    }

    pub fn diagnostic(&self) -> String {
        self.diagnostic.lock().unwrap().clone()
    }

    /// Hauteurs à dessiner, entre 0 et 1. `dt` : temps depuis la dernière image, en secondes.
    pub fn animer(&mut self, en_lecture: bool, temps: f64, dt: f32) -> &Niveaux {
        self.actif.store(en_lecture, Ordering::Relaxed);
        let cible = match (en_lecture, self.demo) {
            (false, _) => [0.0; BANDES],
            (true, false) => *self.niveaux.lock().unwrap(),
            (true, true) => std::array::from_fn(|i| {
                let onde = (temps * 3.0 + i as f64 * 0.7).sin() * (temps * 1.7 + i as f64).cos();
                0.25 + 0.6 * onde.abs() as f32
            }),
        };
        for (valeur, cible) in self.affiche.iter_mut().zip(cible) {
            let vitesse = if cible > *valeur { 30.0 } else { 9.0 };
            *valeur += (cible - *valeur) * (1.0 - (-vitesse * dt).exp());
        }
        &self.affiche
    }
}

fn ecouter(chemin: &PathBuf, niveaux: &Mutex<Niveaux>, actif: &AtomicBool, note: &Mutex<String>) {
    // Nécessaire une fois par thread pour utiliser l'audio de Windows.
    let _ = wasapi::initialize_mta();
    let mut analyse = Analyse::new();
    loop {
        if !actif.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let resultat = moteur::processus_principal(chemin)
            .ok_or_else(|| "Soloist introuvable".into())
            .and_then(|pid| capter(pid, &mut analyse, niveaux, actif, note));
        *niveaux.lock().unwrap() = [0.0; BANDES];
        if let Err(erreur) = resultat {
            *note.lock().unwrap() = format!("capture impossible : {erreur}");
            thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Capte le son d'un programme jusqu'à la pause, ou jusqu'à un long silence.
fn capter(
    pid: u32,
    analyse: &mut Analyse,
    niveaux: &Mutex<Niveaux>,
    actif: &AtomicBool,
    note: &Mutex<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    const FREQUENCE: usize = 48_000;
    const OCTETS: usize = 8; // deux canaux de 4 octets
    let format = WaveFormat::new(32, 32, SampleType::Float, FREQUENCE, 2, None);
    let mut client = AudioClient::new_application_loopback_client(pid, true)?;
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let evenement = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;

    let lancement = moteur::lancement();
    let mut octets: VecDeque<u8> = VecDeque::new();
    let mut son = vec![0.0_f32; FENETRE];
    let (mut dernier_son, mut derniere_analyse) = (Instant::now(), Instant::now());
    while actif.load(Ordering::Relaxed) && moteur::lancement() == lancement {
        let _ = evenement.wait_for_event(100);
        while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            capture.read_from_device_to_deque(&mut octets)?;
        }
        let complet = octets.len() / OCTETS * OCTETS;
        let recu: Vec<u8> = octets.drain(..complet).collect();
        let force = egaliseur::compensation();
        son.extend(recu.chunks_exact(OCTETS).map(|o| {
            let gauche = f32::from_le_bytes([o[0], o[1], o[2], o[3]]);
            let droite = f32::from_le_bytes([o[4], o[5], o[6], o[7]]);
            (gauche + droite) / 2.0 * force
        }));
        son.drain(..son.len() - FENETRE);

        if derniere_analyse.elapsed() < Duration::from_millis(15) {
            continue;
        }
        derniere_analyse = Instant::now();
        let crete = son.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        *note.lock().unwrap() = format!("capture active, crête {crete:.5}");
        *niveaux.lock().unwrap() = analyse.bandes(&son, FREQUENCE as f32);
        if crete > 1e-6 {
            dernier_son = Instant::now();
        } else if dernier_son.elapsed() > Duration::from_secs(8) {
            // Soloist a peut-être redémarré : on se raccroche à lui.
            break;
        }
    }
    client.stop_stream()?;
    Ok(())
}

struct Analyse {
    fft: Arc<dyn Fft<f32>>,
    /// Niveau récent le plus fort : le spectre reste lisible même à faible volume.
    maximum: f32,
}

impl Analyse {
    fn new() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_forward(FENETRE),
            maximum: 0.0,
        }
    }

    fn bandes(&mut self, echantillons: &[f32], frequence: f32) -> Niveaux {
        let mut points: Vec<Complex<f32>> = echantillons
            .iter()
            .enumerate()
            .map(|(i, v)| {
                // Fenêtre de Hann : évite que les bords du découpage créent de fausses fréquences.
                let phase = std::f32::consts::TAU * i as f32 / FENETRE as f32;
                Complex::new(v * (0.5 - 0.5 * phase.cos()), 0.0)
            })
            .collect();
        points.resize(FENETRE, Complex::default());
        self.fft.process(&mut points);

        let mut niveaux: Niveaux = std::array::from_fn(|i| {
            let case = |f: f32| (f * FENETRE as f32 / frequence) as usize;
            let debut = case(limite(i)).clamp(1, FENETRE / 2 - 1);
            let fin = case(limite(i + 1)).clamp(debut + 1, FENETRE / 2);
            let pic = points[debut..fin]
                .iter()
                .map(|c| c.norm())
                .fold(0.0, f32::max);
            // Les aigus sont naturellement plus faibles : on les relève un peu.
            pic * (limite(i) / 200.0).sqrt() * 4.0 / FENETRE as f32
        });
        let pic = niveaux.iter().copied().fold(0.0, f32::max);
        self.maximum = (self.maximum * 0.995).max(pic);
        if self.maximum < 1e-5 {
            return [0.0; BANDES];
        }
        for n in &mut niveaux {
            *n = (*n / self.maximum).powf(0.6);
        }
        niveaux
    }
}

/// Fréquence où commence la bande `i`, de 50 Hz à 14 kHz, comme l'oreille l'entend.
fn limite(i: usize) -> f32 {
    50.0 * (14_000.0_f32 / 50.0).powf(i as f32 / BANDES as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_note_allume_la_bonne_bande() {
        let note: Vec<f32> = (0..FENETRE)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * 0.1)
            .collect();
        let niveaux = Analyse::new().bandes(&note, 48_000.0);
        let forte = (0..BANDES)
            .max_by(|a, b| niveaux[*a].total_cmp(&niveaux[*b]))
            .unwrap();
        assert!((limite(forte) * 0.9..limite(forte + 1) * 1.1).contains(&1000.0));
        assert_eq!(
            Analyse::new().bandes(&[0.0; FENETRE], 48_000.0),
            [0.0; BANDES]
        );
    }

    /// Capte vraiment un programme : il doit jouer un son pendant le test.
    /// $env:ONDINE_PID = '1234'; cargo test capte_un_programme -- --ignored
    #[test]
    #[ignore = "a besoin d'un programme qui joue du son"]
    fn capte_un_programme() {
        let pid = std::env::var("ONDINE_PID").unwrap().parse().unwrap();
        let niveaux = Arc::new(Mutex::new([0.0; BANDES]));
        let actif = Arc::new(AtomicBool::new(true));
        let (partage, marche) = (niveaux.clone(), actif.clone());
        let ecoute = thread::spawn(move || {
            let _ = wasapi::initialize_mta();
            capter(
                pid,
                &mut Analyse::new(),
                &partage,
                &marche,
                &Mutex::default(),
            )
            .map_err(|e| e.to_string())
        });
        thread::sleep(Duration::from_secs(1));
        let vus = *niveaux.lock().unwrap();
        actif.store(false, Ordering::Relaxed);
        ecoute.join().unwrap().unwrap();
        assert!(vus.iter().any(|n| *n > 0.5), "niveaux captés : {vus:?}");
    }
}
