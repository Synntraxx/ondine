//! Les boutons sous la miniature d'Ondine, quand la souris reste sur son icône dans la barre des tâches.

use std::io::Cursor;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP,
    THBF_DISABLED, THBF_ENABLED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, HICON, LR_DEFAULTCOLOR, RegisterWindowMessageW, WM_COMMAND,
};
use windows::core::w;

use crate::soloist::Client;
use crate::verre;

const PRECEDENT: u32 = 1;
const LECTURE: u32 = 2;
const SUIVANT: u32 = 3;
/// Dans WM_COMMAND : le clic vient d'un de ces boutons.
const CLIC: usize = 0x1800;

/// Ce dont a besoin la fonction appelée par Windows.
struct Commun {
    client: Client,
    ctx: egui::Context,
    /// Message envoyé quand l'icône apparaît dans la barre des tâches.
    creation: u32,
}
static COMMUN: OnceLock<Commun> = OnceLock::new();
/// L'icône vient d'apparaître : ses boutons sont à poser.
static A_POSER: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct Boutons {
    barre: Option<ITaskbarList3>,
    /// Précédent, lecture, pause, suivant.
    icones: Vec<HICON>,
    /// Ce qui est affiché : (en lecture, un morceau est là).
    affiche: Option<(bool, bool)>,
}

impl Boutons {
    pub fn preparer(client: &Client, ctx: &egui::Context) -> Self {
        let fenetre = HWND(verre::fenetre());
        if fenetre.is_invalid() {
            return Self::default();
        }
        // SAFETY : la fenêtre est à nous, sur ce fil, et vit aussi longtemps que le programme.
        unsafe {
            let creation = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
            let _ = COMMUN.set(Commun {
                client: client.clone(),
                ctx: ctx.clone(),
                creation,
            });
            let _ = SetWindowSubclass(fenetre, Some(messages), 1, 0);
        }
        let couleur = if barre_claire() { 30 } else { 255 };
        let icones = [
            Forme::Precedent,
            Forme::Lecture,
            Forme::Pause,
            Forme::Suivant,
        ]
        .into_iter()
        .filter_map(|forme| icone(forme, couleur))
        .collect();
        Self {
            icones,
            ..Self::default()
        }
    }

    /// Accorde les boutons à la lecture. À appeler souvent : ne fait rien si rien n'a changé.
    pub fn suivre(&mut self, en_lecture: bool, morceau: bool) {
        let voulu = (en_lecture, morceau);
        let poser = A_POSER.swap(false, Ordering::Relaxed);
        if self.icones.len() != 4 || (!poser && self.affiche.is_none_or(|a| a == voulu)) {
            return;
        }
        if let Err(erreur) = self.montrer(voulu, poser) {
            eprintln!("Boutons de la barre des tâches : {erreur}");
        }
    }

    fn montrer(
        &mut self,
        (en_lecture, morceau): (bool, bool),
        poser: bool,
    ) -> windows::core::Result<()> {
        let bouton = |id: u32, icone: usize, aide: &str| {
            let mut bouton = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                hIcon: self.icones[icone],
                dwFlags: if morceau { THBF_ENABLED } else { THBF_DISABLED },
                ..Default::default()
            };
            // Le dernier caractère reste à zéro : c'est la fin du texte.
            for (place, lettre) in bouton.szTip[..259].iter_mut().zip(aide.encode_utf16()) {
                *place = lettre;
            }
            bouton
        };
        let (icone, aide) = if en_lecture {
            (2, "Pause")
        } else {
            (1, "Lecture")
        };
        let boutons = [
            bouton(PRECEDENT, 0, "Précédent"),
            bouton(LECTURE, icone, aide),
            bouton(SUIVANT, 3, "Suivant"),
        ];
        let fenetre = HWND(verre::fenetre());
        // SAFETY : appels sur le fil de la fenêtre, avec des données valables pendant l'appel.
        unsafe {
            if poser {
                // L'Explorateur a pu redémarrer : on repart d'un objet neuf.
                let barre: ITaskbarList3 =
                    CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
                barre.HrInit()?;
                barre.ThumbBarAddButtons(fenetre, &boutons)?;
                self.barre = Some(barre);
                if std::env::var_os("ONDINE_MESURE").is_some() {
                    eprintln!("Boutons de la barre des tâches posés");
                }
            } else if let Some(barre) = &self.barre {
                barre.ThumbBarUpdateButtons(fenetre, &boutons)?;
            }
        }
        self.affiche = Some((en_lecture, morceau));
        Ok(())
    }
}

/// Reçoit les messages de la fenêtre avant elle, et lui laisse tous les autres.
unsafe extern "system" fn messages(
    fenetre: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if let Some(commun) = COMMUN.get() {
        if message == commun.creation && message != 0 {
            A_POSER.store(true, Ordering::Relaxed);
            commun.ctx.request_repaint();
        } else if message == WM_COMMAND && (w.0 >> 16) & 0xFFFF == CLIC {
            let commande = match (w.0 & 0xFFFF) as u32 {
                PRECEDENT => "skip_prev",
                SUIVANT => "skip_next",
                _ if commun.client.etat.lock().unwrap().en_lecture => "pause",
                _ => "play",
            };
            // Directement au lecteur : ça marche même fenêtre réduite, sans rien dessiner.
            commun.client.envoyer(commande);
            commun.ctx.request_repaint();
            return LRESULT(0);
        }
    }
    // SAFETY : les mêmes valeurs que celles reçues de Windows.
    unsafe { DefSubclassProc(fenetre, message, w, l) }
}

/// La barre des tâches est-elle claire ? Les icônes doivent alors être sombres.
fn barre_claire() -> bool {
    let mut valeur = 0_u32;
    let mut taille = size_of::<u32>() as u32;
    // SAFETY : `valeur` et `taille` vivent pendant l'appel, et la taille est la bonne.
    let lu = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut valeur).cast()),
            Some(&raw mut taille),
        )
    };
    lu.is_ok() && valeur == 1
}

#[derive(Clone, Copy)]
enum Forme {
    Precedent,
    Lecture,
    Pause,
    Suivant,
}

impl Forme {
    /// Ce point est-il dans le dessin ? `x` et `y` vont de -1 à 1.
    fn contient(self, x: f32, y: f32) -> bool {
        let triangle = |x: f32, gauche: f32, droite: f32, haut: f32| {
            (gauche..=droite).contains(&x) && y.abs() <= haut * (droite - x) / (droite - gauche)
        };
        match self {
            Forme::Lecture => triangle(x, -0.55, 0.8, 0.8),
            Forme::Pause => y.abs() <= 0.72 && (0.18..=0.58).contains(&x.abs()),
            Forme::Suivant => {
                triangle(x, -0.7, 0.45, 0.68) || (y.abs() <= 0.68 && (0.45..=0.68).contains(&x))
            }
            Forme::Precedent => Forme::Suivant.contient(-x, y),
        }
    }
}

fn dessin(forme: Forme, couleur: u8) -> image::RgbaImage {
    const COTE: u32 = 32;
    /// Points essayés par pixel, dans chaque sens : des bords bien lisses.
    const FINESSE: u32 = 4;
    image::RgbaImage::from_fn(COTE, COTE, |x, y| {
        let place = |pixel: u32, i: u32| {
            let pas = (pixel * FINESSE + i) as f32 + 0.5;
            pas / (COTE * FINESSE) as f32 * 2.0 - 1.0
        };
        let dedans = (0..FINESSE * FINESSE)
            .filter(|i| forme.contient(place(x, i % FINESSE), place(y, i / FINESSE)))
            .count() as u32;
        let alpha = (dedans * 255 / (FINESSE * FINESSE)) as u8;
        image::Rgba([couleur, couleur, couleur, alpha])
    })
}

fn icone(forme: Forme, couleur: u8) -> Option<HICON> {
    const VERSION: u32 = 0x0003_0000;
    let mut png = Vec::new();
    dessin(forme, couleur)
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    // SAFETY : Windows copie l'image pendant l'appel.
    unsafe { CreateIconFromResourceEx(&png, true, VERSION, 32, 32, LR_DEFAULTCOLOR) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icones_dessinees() {
        let plein = |forme, x, y| dessin(forme, 255).get_pixel(x, y).0[3] == 255;
        // Deux barres et un vide au milieu.
        assert!(plein(Forme::Pause, 10, 16) && plein(Forme::Pause, 21, 16));
        assert!(!plein(Forme::Pause, 16, 16));
        assert!(plein(Forme::Lecture, 14, 16) && !plein(Forme::Lecture, 28, 6));
        // Précédent est le miroir de suivant.
        assert!(plein(Forme::Suivant, 24, 16) && plein(Forme::Precedent, 7, 16));
        assert!(!plein(Forme::Suivant, 2, 16) && !plein(Forme::Precedent, 29, 16));
        // Windows accepte bien ces images comme icônes.
        assert!(icone(Forme::Lecture, 255).is_some());
    }
}
