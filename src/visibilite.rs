//! Le mode économie : savoir si on voit Ondine, pour ne rien dessiner quand elle est cachée.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_EXSTYLE, GetSystemMetrics, GetWindow, GetWindowLongW, GetWindowRect, IsIconic,
    IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TRANSPARENT,
};

use crate::{reglages, verre};

static CACHEE: AtomicBool = AtomicBool::new(false);

/// Ondine est cachée et le mode économie est permis : on ne dessine et n'écoute plus rien.
pub fn endormie() -> bool {
    CACHEE.load(Ordering::Relaxed) && reglages::actuels().veille
}

/// Regarde plusieurs fois par seconde si la fenêtre se voit, et réveille l'affichage à son retour.
pub fn surveiller(ctx: egui::Context) {
    const PAS: Duration = Duration::from_millis(300);
    /// Cachée depuis ce temps-là, elle rend à Windows la mémoire dont elle ne se sert pas.
    const LONGTEMPS: Duration = Duration::from_secs(60);
    thread::spawn(move || {
        let mut depuis: Option<Instant> = None;
        let mut rendue = false;
        loop {
            thread::sleep(PAS);
            let cachee = cachee(HWND(verre::fenetre()));
            if CACHEE.swap(cachee, Ordering::Relaxed) != cachee {
                if std::env::var_os("ONDINE_MESURE").is_some() {
                    eprintln!("Ondine {}", if cachee { "cachée" } else { "visible" });
                }
                depuis = cachee.then(Instant::now);
                rendue = false;
                ctx.request_repaint();
            }
            if !rendue && endormie() && depuis.is_some_and(|d| d.elapsed() > LONGTEMPS) {
                rendue = true;
                // SAFETY : ces deux valeurs demandent seulement de rendre la mémoire inactive.
                let _ = unsafe {
                    SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX)
                };
            }
        }
    });
}

/// Réduite, sur un autre bureau, ou entièrement derrière d'autres fenêtres.
fn cachee(fenetre: HWND) -> bool {
    if fenetre.is_invalid() {
        return false;
    }
    // SAFETY : des lectures seulement ; une fenêtre disparue donne une erreur, pas un plantage.
    unsafe {
        if IsIconic(fenetre).as_bool() || masquee(fenetre) {
            return true;
        }
        let mut cadre = RECT::default();
        if !IsWindowVisible(fenetre).as_bool() || GetWindowRect(fenetre, &mut cadre).is_err() {
            return false;
        }
        let ecran = {
            let (x, y) = (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
            );
            RECT {
                left: x,
                top: y,
                right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
                bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        let mut devant = Vec::new();
        let mut autre = fenetre;
        // La limite évite de tourner en rond si l'ordre des fenêtres change en route.
        for _ in 0..1000 {
            let Ok(suivante) = GetWindow(autre, GW_HWNDPREV) else {
                break;
            };
            autre = suivante;
            if let Some(zone) = opaque(autre) {
                devant.push(zone);
            }
        }
        couverte(croiser(cadre, ecran), &devant)
    }
}

/// Windows cache la fenêtre lui-même : autre bureau, application en pause…
unsafe fn masquee(fenetre: HWND) -> bool {
    let mut valeur = 0_u32;
    let lu = unsafe { DwmGetWindowAttribute(fenetre, DWMWA_CLOAKED, (&raw mut valeur).cast(), 4) };
    lu.is_ok() && valeur != 0
}

/// Place d'une fenêtre qui cache vraiment ce qu'il y a derrière.
unsafe fn opaque(fenetre: HWND) -> Option<RECT> {
    // Peut-être transparentes : dans le doute, on considère qu'on voit Ondine à travers.
    let douteuses = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP).0;
    unsafe {
        if !IsWindowVisible(fenetre).as_bool()
            || IsIconic(fenetre).as_bool()
            || GetWindowLongW(fenetre, GWL_EXSTYLE) as u32 & douteuses != 0
            || masquee(fenetre)
        {
            return None;
        }
        let mut zone = RECT::default();
        // Sans l'ombre, que `GetWindowRect` compterait.
        DwmGetWindowAttribute(
            fenetre,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut zone).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
        Some(zone)
    }
}

fn croiser(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

/// `devant`, mises ensemble, cachent-elles toute la zone ?
fn couverte(zone: RECT, devant: &[RECT]) -> bool {
    let vide = |r: &RECT| r.left >= r.right || r.top >= r.bottom;
    // Ce qui se voit encore : chaque fenêtre y découpe un trou.
    let mut restes = vec![zone];
    for fenetre in devant {
        restes = restes
            .into_iter()
            .flat_map(|r| {
                let trou = croiser(r, *fenetre);
                if vide(&trou) {
                    return vec![r];
                }
                [
                    RECT {
                        bottom: trou.top,
                        ..r
                    },
                    RECT {
                        top: trou.bottom,
                        ..r
                    },
                    RECT {
                        top: trou.top,
                        bottom: trou.bottom,
                        right: trou.left,
                        ..r
                    },
                    RECT {
                        top: trou.top,
                        bottom: trou.bottom,
                        left: trou.right,
                        ..r
                    },
                ]
                .into_iter()
                .filter(|r| !vide(r))
                .collect()
            })
            .collect();
    }
    restes.iter().all(vide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fenetre_couverte() {
        let r = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let ondine = r(100, 100, 500, 400);
        assert!(!couverte(ondine, &[]));
        assert!(couverte(ondine, &[r(0, 0, 1000, 1000)]));
        // Deux moitiés d'écran la cachent ensemble, pas séparément.
        assert!(couverte(ondine, &[r(0, 0, 300, 900), r(300, 0, 900, 900)]));
        assert!(!couverte(ondine, &[r(0, 0, 300, 900)]));
        // Un seul trait encore visible suffit pour la garder allumée.
        assert!(!couverte(ondine, &[r(0, 0, 499, 900)]));
        assert!(!couverte(ondine, &[r(150, 150, 450, 350)]));
    }
}
