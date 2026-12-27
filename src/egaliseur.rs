//! L'égaliseur. Soloist n'en propose pas à Ondine : elle le fait elle-même.
//!
//! Elle baisse Soloist presque à zéro dans le mélangeur de Windows, écoute ce qu'il joue, lui rend
//! sa force, le corrige et le rejoue sur la même sortie. `sorties` fait la partie « rejouer ».
//!
//! Le danger serait de rendre sa force à un son que Windows n'a pas baissé : il sortirait bien
//! trop fort. On vérifie donc le mélangeur sans arrêt, et au moindre doute on se tait.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::Interface;

use crate::soloist::maintenant_ms;
use crate::{reglages, sorties};

pub const BANDES: [(f32, &str); 6] = [
    (60.0, "60 Hz"),
    (150.0, "150 Hz"),
    (400.0, "400 Hz"),
    (1_000.0, "1 kHz"),
    (2_400.0, "2,4 kHz"),
    (15_000.0, "15 kHz"),
];
/// Correction la plus forte, en décibels.
pub const LIMITE: f32 = 12.0;

pub const MODELES: [(&str, [f32; 6]); 8] = [
    ("Aucune correction", [0.0; 6]),
    ("Plus de basses", [6.0, 4.0, 1.0, 0.0, 0.0, 0.0]),
    ("Moins de basses", [-6.0, -4.0, -1.0, 0.0, 0.0, 0.0]),
    ("Plus d'aigus", [0.0, 0.0, 0.0, 1.0, 3.0, 6.0]),
    ("Voix", [-3.0, -1.0, 1.0, 3.0, 3.0, 0.0]),
    ("Hip-hop", [5.0, 4.0, 0.0, -1.0, 1.0, 3.0]),
    ("Rock", [4.0, 2.0, -1.0, 0.0, 2.0, 4.0]),
    ("Électro", [5.0, 3.0, 0.0, -1.0, 2.0, 5.0]),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Egalisation {
    pub actif: bool,
    /// Correction de chaque bande, en décibels.
    pub gains: [f32; 6],
}

impl Egalisation {
    pub fn borner(&mut self) {
        for gain in &mut self.gains {
            *gain = if gain.is_finite() {
                gain.clamp(-LIMITE, LIMITE)
            } else {
                0.0
            };
        }
    }
}

/// Volume de Soloist dans le mélangeur pendant qu'on le corrige : 50 décibels de moins.
const BAISSE: f32 = 0.003;
/// Au-dessus, ce qu'on entend n'a pas pu être baissé.
const TROP_FORT: f32 = BAISSE * 1.5;

/// Soloist est-il baissé, ou en train de l'être ?
static DETOURNE: AtomicBool = AtomicBool::new(false);
/// De combien remonter le son capté. Zéro tant qu'on n'est pas certain qu'il est baissé.
static GAIN: AtomicU32 = AtomicU32::new(0);
/// Ondine se ferme : on ne touche plus à rien.
static FIN: AtomicBool = AtomicBool::new(false);
/// Son volume d'avant, à lui rendre.
static AVANT: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// Dernier signe de vie du fil qui rejoue le son corrigé.
static BATTEMENT: AtomicU64 = AtomicU64::new(0);

fn lire(ou: &AtomicU32) -> f32 {
    f32::from_bits(ou.load(Ordering::SeqCst))
}

fn ecrire(ou: &AtomicU32, valeur: f32) {
    ou.store(valeur.to_bits(), Ordering::SeqCst);
}

/// Le son du PC doit-il passer par Ondine ? Pour le corriger, ou pour attendre une enceinte AirPlay.
pub fn voulu() -> bool {
    reglages::actuels().egaliseur.actif || sorties::son_pc() != reglages::SonPc::Direct
}

/// Le fil du son corrigé est prêt à jouer. Sans ce signe, Soloist retrouve son volume.
pub fn battre() {
    BATTEMENT.store(maintenant_ms(), Ordering::SeqCst);
}

pub fn arreter_battement() {
    BATTEMENT.store(0, Ordering::SeqCst);
}

fn vivant() -> bool {
    maintenant_ms().saturating_sub(BATTEMENT.load(Ordering::SeqCst)) < 700
}

/// Pour le spectre : il écoute le même son, baissé lui aussi.
pub fn compensation() -> f32 {
    let gain = lire(&GAIN);
    if DETOURNE.load(Ordering::SeqCst) && gain > 0.0 {
        gain
    } else {
        1.0
    }
}

/// À lancer une fois.
pub fn demarrer(soloist: PathBuf) {
    thread::spawn(surveiller);
    thread::spawn(move || sorties::servir_corrige(&soloist));
}

fn surveiller() {
    let _ = wasapi::initialize_mta();
    let mut tour = 0_u32;
    while !FIN.load(Ordering::SeqCst) {
        if voulu() && vivant() {
            if !DETOURNE.load(Ordering::SeqCst) {
                ecrire(&GAIN, 0.0);
                DETOURNE.store(true, Ordering::SeqCst);
            }
            let (mut vues, mut baissees) = (0, 0);
            visiter(false, &mut |volume| {
                vues += 1;
                if proche(volume, BAISSE) {
                    baissees += 1;
                    return None;
                }
                // Touché dans le mélangeur de Windows : ce sera son nouveau volume.
                ecrire(&AVANT, volume.max(0.02));
                Some(BAISSE)
            });
            if vues > 0 {
                let sur = vues == baissees;
                ecrire(&GAIN, if sur { lire(&AVANT) / BAISSE } else { 0.0 });
            }
            thread::sleep(Duration::from_millis(100));
        } else {
            if DETOURNE.load(Ordering::SeqCst) {
                rendre();
            } else if tour.is_multiple_of(4) {
                // Un reste d'une fois où Ondine s'est fermée d'un coup.
                visiter(false, &mut |v| proche(v, BAISSE).then(|| lire(&AVANT)));
            }
            tour = tour.wrapping_add(1);
            thread::sleep(Duration::from_millis(250));
        }
    }
}

/// À faire en quittant : Windows retient le volume de chaque programme.
pub fn quitter() {
    FIN.store(true, Ordering::SeqCst);
    if DETOURNE.load(Ordering::SeqCst) {
        // Le temps que `surveiller` finisse son tour.
        thread::sleep(Duration::from_millis(150));
        let _ = wasapi::initialize_mta();
        rendre();
    }
}

/// Rend son volume à Soloist, sur toutes les sorties.
fn rendre() {
    if !DETOURNE.load(Ordering::SeqCst) {
        return;
    }
    ecrire(&GAIN, 0.0);
    visiter(true, &mut |v| proche(v, BAISSE).then(|| lire(&AVANT)));
    // Le son déjà capté est encore faible : il doit passer avant de croire au direct.
    thread::sleep(Duration::from_millis(60));
    DETOURNE.store(false, Ordering::SeqCst);
}

fn proche(volume: f32, voulu: f32) -> bool {
    (volume - voulu).abs() < voulu * 0.05
}

/// Passe en revue le volume de Soloist dans le mélangeur, et le change si `choisir` le demande.
fn visiter(partout: bool, choisir: &mut dyn FnMut(f32) -> Option<f32>) {
    // Pour l'essai : surtout ne pas toucher au vrai Soloist, qui joue peut-être.
    #[cfg(test)]
    let programme = std::env::var("ONDINE_PROGRAMME").unwrap_or("aucun".into());
    #[cfg(not(test))]
    let programme = "\\soloist.exe";
    let _ = visiter_programme(&programme.to_string(), partout, choisir);
}

fn visiter_programme(
    programme: &str,
    partout: bool,
    choisir: &mut dyn FnMut(f32) -> Option<f32>,
) -> windows::core::Result<()> {
    // SAFETY : appels COM ordinaires, sur un fil où COM est prêt ; chaque objet se libère seul.
    unsafe {
        let enumerateur: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mut appareils = Vec::new();
        if partout {
            let liste = enumerateur.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..liste.GetCount()? {
                appareils.extend(liste.Item(i));
            }
        } else {
            appareils.push(enumerateur.GetDefaultAudioEndpoint(eRender, eConsole)?);
        }
        for appareil in appareils {
            // Un appareil qui disparaît ne doit pas empêcher de voir les autres.
            let _ = visiter_appareil(&appareil, programme, choisir);
        }
    }
    Ok(())
}

unsafe fn visiter_appareil(
    appareil: &IMMDevice,
    programme: &str,
    choisir: &mut dyn FnMut(f32) -> Option<f32>,
) -> windows::core::Result<()> {
    // SAFETY : appelée par `visiter_programme`, dans les mêmes conditions.
    unsafe {
        let gestion: IAudioSessionManager2 = appareil.Activate(CLSCTX_ALL, None)?;
        let sessions = gestion.GetSessionEnumerator()?;
        for i in 0..sessions.GetCount()? {
            let session: IAudioSessionControl2 = sessions.GetSession(i)?.cast()?;
            let Ok(nom) = session.GetSessionIdentifier() else {
                continue;
            };
            let texte = nom.to_string().unwrap_or_default().to_lowercase();
            CoTaskMemFree(Some(nom.0 as *const _));
            if !texte.contains(programme) {
                continue;
            }
            let volume: ISimpleAudioVolume = session.cast()?;
            if let Some(nouveau) = choisir(volume.GetMasterVolume()?) {
                volume.SetMasterVolume(nouveau, std::ptr::null())?;
            }
        }
    }
    Ok(())
}

/// Un instant de son : gauche et droite.
type Son = [f32; 2];

/// Corrige un flux. Chaque sortie a la sienne : les filtres se souviennent du son passé.
pub struct Correction {
    /// Pour la sortie de Windows, où Soloist s'entend déjà quand il n'est pas baissé.
    principale: bool,
    gains: [f32; 6],
    filtres: [Filtre; 6],
    limiteur: f32,
}

impl Correction {
    pub fn new(principale: bool) -> Self {
        Self {
            principale,
            gains: [0.0; 6],
            filtres: Default::default(),
            limiteur: 1.0,
        }
    }

    /// Transforme un paquet de son capté en ce qu'il faut jouer.
    pub fn traiter(&mut self, sons: &mut [Son]) {
        if !DETOURNE.load(Ordering::SeqCst) {
            if self.principale {
                sons.fill([0.0; 2]);
            }
            return;
        }
        let gain = lire(&GAIN);
        let pic = sons.iter().flatten().fold(0.0_f32, |m, v| m.max(v.abs()));
        if gain <= 0.0 || pic > TROP_FORT {
            ecrire(&GAIN, 0.0);
            sons.fill([0.0; 2]);
            return;
        }
        let voulus = reglages::actuels().egaliseur;
        self.regler(if voulus.actif { voulus.gains } else { [0.0; 6] });
        for son in sons {
            *son = self.corriger(son.map(|v| v * gain));
        }
    }

    fn regler(&mut self, gains: [f32; 6]) {
        if gains != self.gains {
            self.gains = gains;
            for (i, filtre) in self.filtres.iter_mut().enumerate() {
                filtre.regler(i, gains[i]);
            }
        }
    }

    fn corriger(&mut self, mut son: Son) -> Son {
        for (filtre, gain) in self.filtres.iter_mut().zip(self.gains) {
            if gain != 0.0 {
                son = filtre.passer(son);
            }
        }
        // Des basses poussées pourraient dépasser le maximum et grésiller : on baisse juste assez.
        let pic = son[0].abs().max(son[1].abs());
        self.limiteur += (1.0 - self.limiteur) * 0.0001;
        if pic * self.limiteur > 0.99 {
            self.limiteur = 0.99 / pic;
        }
        son.map(|v| (v * self.limiteur).clamp(-1.0, 1.0))
    }
}

/// Un filtre du second ordre (formules de Robert Bristow-Johnson).
#[derive(Clone, Copy, Default)]
struct Filtre {
    b: [f64; 3],
    a: [f64; 2],
    memoire: [[f64; 2]; 2],
}

impl Filtre {
    fn regler(&mut self, bande: usize, decibels: f32) {
        let force = 10_f64.powf(f64::from(decibels) / 40.0);
        let tour = std::f64::consts::TAU * f64::from(BANDES[bande].0) / sorties::FREQUENCE as f64;
        let (sinus, cosinus) = tour.sin_cos();
        let (b, a) = if bande == 0 || bande == BANDES.len() - 1 {
            // Les deux bouts : tout ce qui est plus grave, ou plus aigu.
            let sens = if bande == 0 { 1.0 } else { -1.0 };
            let c = cosinus * sens;
            let pente = 2.0 * force.sqrt() * sinus / 2.0 * std::f64::consts::SQRT_2;
            let (plus, moins) = (force + 1.0, force - 1.0);
            (
                [
                    force * (plus - moins * c + pente),
                    2.0 * sens * force * (moins - plus * c),
                    force * (plus - moins * c - pente),
                ],
                [
                    plus + moins * c + pente,
                    -2.0 * sens * (moins + plus * c),
                    plus + moins * c - pente,
                ],
            )
        } else {
            const LARGEUR: f64 = 0.9;
            let alpha = sinus / (2.0 * LARGEUR);
            (
                [1.0 + alpha * force, -2.0 * cosinus, 1.0 - alpha * force],
                [1.0 + alpha / force, -2.0 * cosinus, 1.0 - alpha / force],
            )
        };
        self.b = b.map(|v| v / a[0]);
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    fn passer(&mut self, son: Son) -> Son {
        std::array::from_fn(|voie| {
            let entree = f64::from(son[voie]);
            let m = &mut self.memoire[voie];
            let sortie = self.b[0] * entree + m[0];
            m[0] = self.b[1] * entree - self.a[0] * sortie + m[1];
            m[1] = self.b[2] * entree - self.a[1] * sortie;
            sortie as f32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Force, en décibels, que cette correction donne à une note.
    fn mesurer(gains: [f32; 6], note: f32) -> f32 {
        let mut correction = Correction::new(true);
        correction.regler(gains);
        let mut pic = 0.0_f32;
        for i in 0..48_000 {
            let phase = i as f32 * note / sorties::FREQUENCE as f32 * std::f32::consts::TAU;
            let son = correction.corriger([phase.sin() * 0.05; 2]);
            assert_eq!(son[0], son[1]);
            if i > 24_000 {
                pic = pic.max(son[0].abs());
            }
        }
        20.0 * (pic / 0.05).log10()
    }

    #[test]
    fn chaque_bande_agit_a_sa_place() {
        for i in 0..6 {
            for force in [-12.0, 6.0, 12.0] {
                let mut gains = [0.0; 6];
                gains[i] = force;
                // Les deux bouts donnent toute leur force au-delà de leur note.
                let note = [20.0, 150.0, 400.0, 1_000.0, 2_400.0, 21_000.0][i];
                let mesure = mesurer(gains, note);
                assert!(
                    (mesure - force).abs() < 1.5,
                    "bande {i} : {mesure} pour {force}"
                );
                // Loin d'elle, presque rien.
                let loin = mesurer(gains, if i < 3 { 12_000.0 } else { 40.0 });
                assert!(loin.abs() < 1.0, "bande {i}, au loin : {loin}");
            }
        }
        assert!(mesurer([0.0; 6], 1_000.0).abs() < 0.01);
    }

    #[test]
    fn ne_depasse_jamais_le_maximum() {
        let mut correction = Correction::new(true);
        correction.regler([LIMITE; 6]);
        for i in 0..96_000 {
            let phase = i as f32 * 60.0 / 48_000.0 * std::f32::consts::TAU;
            let son = correction.corriger([phase.sin(); 2]);
            assert!(son[0].abs() <= 1.0 && son[0].is_finite());
        }
    }

    /// Corrige pour de vrai le son du programme ONDINE_PID, nommé ONDINE_PROGRAMME.
    #[test]
    #[ignore = "joue du son"]
    fn corrige_un_vrai_son() {
        use std::collections::VecDeque;
        use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
        let pid: u32 = std::env::var("ONDINE_PID").unwrap().parse().unwrap();
        let _ = wasapi::initialize_mta();
        let volume = || {
            let mut vus = Vec::new();
            visiter(false, &mut |v| {
                vus.push(v);
                None
            });
            vus
        };
        let format = WaveFormat::new(32, 32, SampleType::Float, sorties::FREQUENCE, 2, None);
        // Le plus fort de ce qu'un programme joue pendant une seconde.
        let pic = |pid: u32| {
            let mut client = AudioClient::new_application_loopback_client(pid, true).unwrap();
            let mode = StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            };
            client
                .initialize_client(&format, Direction::Capture, mode, None)
                .unwrap();
            let evenement = client.set_get_eventhandle().unwrap();
            let entree = client.get_audiocaptureclient().unwrap();
            client.start_stream().unwrap();
            let mut octets = VecDeque::new();
            let debut = std::time::Instant::now();
            while debut.elapsed() < Duration::from_secs(1) {
                let _ = evenement.wait_for_event(50);
                while entree.get_next_packet_size().unwrap().unwrap_or(0) > 0 {
                    entree.read_from_device_to_deque(&mut octets).unwrap();
                }
            }
            let octets: Vec<u8> = octets.into();
            octets
                .chunks_exact(4)
                .map(|o| f32::from_le_bytes(o.try_into().unwrap()).abs())
                .fold(0.0, f32::max)
        };
        let direct = pic(pid);
        println!("sans correction : {direct}, volumes {:?}", volume());
        assert!(direct > 0.0);
        reglages::essayer_egaliseur(Egalisation {
            actif: true,
            gains: [0.0; 6],
        });
        thread::spawn(surveiller);
        thread::spawn(move || sorties::servir_corrige_pid(move || Some(pid)));
        thread::sleep(Duration::from_secs(2));
        let (plat, reste) = (pic(std::process::id()), pic(pid));
        println!(
            "corrigé à plat : {plat}, reste du direct : {reste}, {:?}",
            volume()
        );
        assert!((plat / direct - 1.0).abs() < 0.1);
        assert!(reste < direct * 0.01);
        reglages::essayer_egaliseur(Egalisation {
            actif: true,
            gains: [LIMITE; 6],
        });
        thread::sleep(Duration::from_millis(500));
        let fort = pic(std::process::id());
        println!("tout à +12 dB : {fort}, soit x{}", fort / direct);
        assert!(fort > plat * 2.0);
        reglages::essayer_egaliseur(Egalisation::default());
        thread::sleep(Duration::from_millis(1500));
        let (rendu, nous) = (pic(pid), pic(std::process::id()));
        println!("éteint : {rendu}, Ondine {nous}, {:?}", volume());
        assert!((rendu / direct - 1.0).abs() < 0.1);
        assert_eq!(nous, 0.0);
    }

    /// Un seul test pour l'état partagé : deux en même temps se gêneraient.
    #[test]
    fn se_tait_au_moindre_doute() {
        let mut principale = Correction::new(true);
        let mut autre = Correction::new(false);
        // Soloist n'est pas baissé : on l'entend déjà sur la sortie de Windows.
        let mut sons = [[0.5; 2]; 4];
        principale.traiter(&mut sons);
        assert_eq!(sons, [[0.0; 2]; 4]);
        let mut sons = [[0.5; 2]; 4];
        autre.traiter(&mut sons);
        assert_eq!(sons, [[0.5; 2]; 4]);
        // En train de le baisser : silence, on ne sait pas encore.
        DETOURNE.store(true, Ordering::SeqCst);
        autre.traiter(&mut sons);
        assert_eq!(sons, [[0.0; 2]; 4]);
        // Baissé : il retrouve sa force.
        ecrire(&GAIN, 1.0 / BAISSE);
        let mut sons = [[0.5 * BAISSE; 2]; 4];
        principale.traiter(&mut sons);
        assert!((sons[0][0] - 0.5).abs() < 0.001);
        // Trop fort pour avoir été baissé : surtout pas multiplié, et on attend une vérification.
        let mut sons = [[0.0, 0.2]; 4];
        principale.traiter(&mut sons);
        assert_eq!(sons, [[0.0; 2]; 4]);
        assert_eq!(lire(&GAIN), 0.0);
        DETOURNE.store(false, Ordering::SeqCst);
    }
}
