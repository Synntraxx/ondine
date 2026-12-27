//! Les raccourcis clavier qui marchent partout, même quand Ondine est cachée.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::thread;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Geste {
    Lecture,
    Suivant,
    Precedent,
    PlusFort,
    MoinsFort,
    Aimer,
    Mini,
}

pub const GESTES: [(Geste, &str); 7] = [
    (Geste::Lecture, "Lecture / pause"),
    (Geste::Suivant, "Titre suivant"),
    (Geste::Precedent, "Titre précédent"),
    (Geste::PlusFort, "Plus fort"),
    (Geste::MoinsFort, "Moins fort"),
    (Geste::Aimer, "J'aime"),
    (Geste::Mini, "Mini lecteur"),
];

/// Une touche, avec son numéro chez Windows, et celles à tenir en même temps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Raccourci {
    pub ctrl: bool,
    pub alt: bool,
    pub maj: bool,
    pub touche: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Raccourcis {
    pub actifs: bool,
    /// Dans l'ordre de `GESTES`.
    pub touches: [Raccourci; 7],
    /// Prendre aussi les touches lecture, suivant et précédent du clavier.
    pub multimedia: bool,
}

impl Default for Raccourcis {
    fn default() -> Self {
        // P, N, B, page haut, page bas, J, M.
        let touches = [0x50, 0x4E, 0x42, 0x21, 0x22, 0x4A, 0x4D].map(|touche| Raccourci {
            ctrl: true,
            alt: true,
            maj: false,
            touche,
        });
        Self {
            actifs: true,
            touches,
            multimedia: false,
        }
    }
}

/// Lecture, suivant, précédent : les touches spéciales de certains claviers.
const MULTIMEDIA: [(u16, Geste); 3] = [
    (0xB3, Geste::Lecture),
    (0xB0, Geste::Suivant),
    (0xB1, Geste::Precedent),
];

fn nom_touche(touche: u16) -> Option<String> {
    Some(match touche {
        0x30..=0x39 | 0x41..=0x5A => char::from(touche as u8).to_string(),
        0x60..=0x69 => format!("Pavé {}", touche - 0x60),
        0x70..=0x7B => format!("F{}", touche - 0x6F),
        0x20 => "Espace".into(),
        0x21 => "Page haut".into(),
        0x22 => "Page bas".into(),
        0x23 => "Fin".into(),
        0x24 => "Début".into(),
        0x25 => "Gauche".into(),
        0x26 => "Haut".into(),
        0x27 => "Droite".into(),
        0x28 => "Bas".into(),
        0x2D => "Inser".into(),
        0x2E => "Suppr".into(),
        _ => return None,
    })
}

impl Raccourci {
    /// « Ctrl + Alt + N »
    pub fn nom(self) -> String {
        let Some(touche) = nom_touche(self.touche) else {
            return "Aucun".into();
        };
        let mut texte = String::new();
        for (tenue, nom) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.maj, "Maj")] {
            if tenue {
                texte += nom;
                texte += " + ";
            }
        }
        texte + &touche
    }

    /// Sans Ctrl ni Alt, on ne pourrait plus taper cette touche nulle part.
    fn permis(self) -> bool {
        let fonction = (0x70..=0x7B).contains(&self.touche);
        nom_touche(self.touche).is_some() && (self.ctrl || self.alt || fonction)
    }
}

/// Le fil qui reçoit les touches, zéro s'il n'existe pas.
static FIL: AtomicU32 = AtomicU32::new(0);
/// On choisit une touche : les raccourcis se taisent.
static PAUSE: AtomicBool = AtomicBool::new(false);
/// Raccourcis refusés par Windows : une autre application les a déjà.
static PRIS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// Gestes que seule la fenêtre sait faire.
static A_FAIRE: Mutex<Vec<Geste>> = Mutex::new(Vec::new());

/// Les gestes en attente, à vider à chaque image.
pub fn a_faire() -> Vec<Geste> {
    std::mem::take(&mut A_FAIRE.lock().unwrap())
}

fn pris(i: usize) -> bool {
    PRIS.lock().unwrap().contains(&i)
}

/// Relit les réglages.
pub fn appliquer() {
    let fil = FIL.load(Ordering::SeqCst);
    if fil != 0 {
        // SAFETY : un message sans données ; un fil disparu donne une erreur, pas un plantage.
        let _ = unsafe { PostThreadMessageW(fil, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

/// À lancer une fois.
pub fn demarrer(client: Client, ctx: egui::Context) {
    thread::spawn(move || ecouter(&|geste| faire(&client, &ctx, geste)));
}

fn faire(client: &Client, ctx: &egui::Context, geste: Geste) {
    let (joue, volume) = {
        let etat = client.etat.lock().unwrap();
        if !etat.connecte {
            return;
        }
        (etat.en_lecture, etat.volume)
    };
    match geste {
        Geste::Lecture => client.envoyer(if joue { "pause" } else { "play" }),
        Geste::Suivant => client.envoyer("skip_next"),
        Geste::Precedent => client.envoyer("skip_prev"),
        Geste::PlusFort => client.regler_volume(volume.saturating_add(5).min(100)),
        Geste::MoinsFort => client.regler_volume(volume.saturating_sub(5)),
        Geste::Aimer | Geste::Mini => {
            A_FAIRE.lock().unwrap().push(geste);
            ctx.request_repaint();
        }
    }
}

fn ecouter(faire: &dyn Fn(Geste)) {
    let mut message = MSG::default();
    // SAFETY : tout se passe sur ce fil, avec des valeurs à nous.
    unsafe {
        // Crée la file de messages du fil, avant de dire qu'il est prêt.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        FIL.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut prises = prendre();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match message.message {
                WM_APP => {
                    for id in prises.drain(..) {
                        let _ = UnregisterHotKey(None, id);
                    }
                    prises = prendre();
                }
                WM_HOTKEY => {
                    if let Some(geste) = geste(message.wParam.0) {
                        faire(geste);
                    }
                }
                _ => {}
            }
        }
    }
}

fn geste(id: usize) -> Option<Geste> {
    let multimedia = MULTIMEDIA.iter().map(|(_, geste)| *geste);
    let mut tous = GESTES.iter().map(|(geste, _)| *geste).chain(multimedia);
    tous.nth(id)
}

/// Réserve les touches auprès de Windows. Renvoie les numéros obtenus.
unsafe fn prendre() -> Vec<i32> {
    let r = reglages::actuels().raccourcis.clone();
    let mut prises = Vec::new();
    let mut refuses = Vec::new();
    if !PAUSE.load(Ordering::SeqCst) {
        let choisies = r.touches.iter().enumerate();
        let mut voulues: Vec<(usize, Raccourci)> = choisies
            .filter(|(_, t)| r.actifs && t.permis())
            .map(|(i, t)| (i, *t))
            .collect();
        if r.multimedia {
            voulues.extend(MULTIMEDIA.iter().enumerate().map(|(i, (touche, _))| {
                let touche = Raccourci {
                    touche: *touche,
                    ..Raccourci::default()
                };
                (GESTES.len() + i, touche)
            }));
        }
        for (i, touche) in voulues {
            let mut tenues = HOT_KEY_MODIFIERS(0);
            for (tenue, valeur) in [
                (touche.ctrl, MOD_CONTROL),
                (touche.alt, MOD_ALT),
                (touche.maj, MOD_SHIFT),
                // Garder le volume enfoncé doit continuer à le changer.
                (!matches!(i, 3 | 4), MOD_NOREPEAT),
            ] {
                if tenue {
                    tenues |= valeur;
                }
            }
            // SAFETY : appelée par `ecouter`, sur le fil qui lira les messages.
            let pris = unsafe { RegisterHotKey(None, i as i32, tenues, touche.touche.into()) };
            match pris {
                Ok(()) => prises.push(i as i32),
                Err(_) => refuses.push(i),
            }
        }
    }
    *PRIS.lock().unwrap() = refuses;
    prises
}

/// Ce que l'utilisateur tient enfoncé en ce moment.
fn touche_enfoncee() -> Option<Raccourci> {
    // SAFETY : lit seulement l'état d'une touche.
    let tenue = |touche: u16| unsafe { GetAsyncKeyState(touche.into()) } < 0;
    let touche = (0x20..=0x7B_u16).find(|t| nom_touche(*t).is_some() && tenue(*t))?;
    Some(Raccourci {
        ctrl: tenue(VK_CONTROL.0),
        alt: tenue(VK_MENU.0),
        maj: tenue(VK_SHIFT.0),
        touche,
    })
}

/// Le bloc des réglages.
pub fn choisir(ui: &mut egui::Ui, r: &mut Raccourcis) {
    let id = egui::Id::unique("raccourci à choisir");
    let mut attendu: Option<usize> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if let Some(i) = attendu {
        ui.ctx().request_repaint_after(IMAGE);
        // SAFETY : lit seulement l'état d'une touche.
        let echap = unsafe { GetAsyncKeyState(VK_ESCAPE.0.into()) } < 0;
        let ailleurs = !ui.input(|e| e.focused);
        if echap || ailleurs || !r.actifs {
            attendu = None;
        } else if let Some(touche) = touche_enfoncee().filter(|t| t.permis()) {
            // Deux gestes ne peuvent pas partager les mêmes touches.
            for autre in &mut r.touches {
                if *autre == touche {
                    *autre = Raccourci::default();
                }
            }
            r.touches[i] = touche;
            attendu = None;
        }
    }
    for (i, (_, nom)) in GESTES.iter().enumerate() {
        ui.horizontal(|ui| {
            let (place, _) = ui.allocate_exact_size(vec2(150.0, 34.0), Sense::hover());
            let police = FontId::proportional(14.0);
            ecrire(
                ui,
                place.left_center(),
                Align::Min,
                nom,
                police,
                theme::texte(),
            );
            let choisi = attendu == Some(i);
            let texte = if choisi {
                "Appuie sur les touches…".into()
            } else {
                r.touches[i].nom()
            };
            if pages::bouton_texte(ui, &texte, choisi) {
                attendu = (!choisi).then_some(i);
            }
            if pris(i) && !choisi {
                let texte = "Déjà pris par une autre application";
                ui.label(RichText::new(texte).size(12.5).color(accent()));
            }
        });
    }
    suspendre(attendu.is_some());
    ui.data_mut(|d| d.insert_temp(id, attendu));
}

/// Pendant qu'on choisit, les raccourcis ne doivent rien déclencher.
pub fn suspendre(pause: bool) {
    if PAUSE.swap(pause, Ordering::SeqCst) != pause {
        appliquer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_touches_permises() {
        let r = Raccourcis::default();
        assert_eq!(r.touches[1].nom(), "Ctrl + Alt + N");
        assert_eq!(r.touches[0].nom(), "Ctrl + Alt + P");
        assert!(r.touches.iter().all(|t| t.permis()));
        // N tout seul empêcherait d'écrire ; F8 non.
        let seule = |touche| Raccourci {
            touche,
            ..Raccourci::default()
        };
        assert!(!seule(0x4E).permis());
        assert!(seule(0x77).permis());
        assert_eq!(Raccourci::default().nom(), "Aucun");
        assert_eq!(geste(1), Some(Geste::Suivant));
        assert_eq!(geste(7), Some(Geste::Lecture));
        assert_eq!(geste(10), None);
    }

    /// Réserve de vraies touches un instant, et fait comme si on appuyait dessus.
    #[test]
    #[ignore = "réserve des touches"]
    fn windows_accepte_les_raccourcis() {
        let (envoi, recus) = std::sync::mpsc::channel();
        thread::spawn(move || {
            ecouter(&|geste| {
                let _ = envoi.send(geste);
            });
        });
        thread::sleep(Duration::from_millis(300));
        println!("déjà pris : {:?}", PRIS.lock().unwrap());
        let fil = FIL.load(Ordering::SeqCst);
        let appuyer = |id: usize| unsafe {
            PostThreadMessageW(fil, WM_HOTKEY, WPARAM(id), LPARAM(0)).unwrap();
        };
        appuyer(1);
        let attente = Duration::from_secs(2);
        assert_eq!(recus.recv_timeout(attente), Ok(Geste::Suivant));
        // Une deuxième demande de la même touche est refusée : la première la tient bien.
        let double =
            unsafe { RegisterHotKey(None, 99, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x4E) };
        assert!(double.is_err());
        suspendre(true);
        thread::sleep(Duration::from_millis(300));
        let libre = unsafe { RegisterHotKey(None, 99, MOD_CONTROL | MOD_ALT, 0x4E) };
        assert!(libre.is_ok());
        let _ = unsafe { UnregisterHotKey(None, 99) };
    }
}
