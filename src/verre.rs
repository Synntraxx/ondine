//! Le fond en verre : Windows floute ce qui est derrière la fenêtre,
//! et la pochette du morceau en cours, très floue elle aussi, donne la teinte.

use std::ffi::c_void;
use std::sync::atomic::AtomicIsize;

use eframe::egui::{Mesh, TextureId};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::*;
use crate::reglages::StyleFond;

const FONDU: f32 = 0.8;

/// La fenêtre d'Ondine, pour les réglages que seul Windows propose.
static FENETRE: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
struct Accent {
    etat: i32,
    options: i32,
    /// Teinte du verre : alpha, bleu, vert, rouge.
    couleur: u32,
    animation: i32,
}

#[repr(C)]
struct Attribut {
    attribut: i32,
    donnees: *mut c_void,
    taille: usize,
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    // Sans documentation officielle, mais elle garde le flou quand la fenêtre n'a pas le focus.
    fn SetWindowCompositionAttribute(fenetre: *mut c_void, attribut: *mut Attribut) -> i32;
    fn SendMessageW(fenetre: *mut c_void, message: u32, w: usize, l: isize) -> isize;
}

#[link(name = "dwmapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        fenetre: *mut c_void,
        attribut: u32,
        valeur: *const c_void,
        taille: u32,
    ) -> i32;
}

/// La fenêtre, ou un pointeur nul si on ne la connaît pas.
pub fn fenetre() -> *mut c_void {
    FENETRE.load(Ordering::Relaxed) as *mut c_void
}

/// Coins ronds, ou carrés en plein écran.
pub fn arrondir(rond: bool) {
    const PREFERENCE_COINS: u32 = 33;
    let fenetre = FENETRE.load(Ordering::Relaxed) as *mut c_void;
    let preference: u32 = if rond { 2 } else { 1 };
    if !fenetre.is_null() {
        // SAFETY : la fenêtre vit aussi longtemps que le programme.
        unsafe {
            DwmSetWindowAttribute(fenetre, PREFERENCE_COINS, (&raw const preference).cast(), 4);
        }
    }
}

/// À appeler avant de déplacer ou redimensionner la fenêtre.
///
/// Si on lâche le bouton très vite, winit croit le déplacement précédent toujours en cours et
/// refuse tous les suivants. Ce message, « déplacement fini », le remet d'aplomb.
pub fn debloquer_deplacement() {
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    let fenetre = FENETRE.load(Ordering::Relaxed) as *mut c_void;
    if !fenetre.is_null() {
        // SAFETY : message sans données, envoyé à notre propre fenêtre depuis son fil.
        unsafe {
            SendMessageW(fenetre, WM_EXITSIZEMOVE, 0, 0);
        }
    }
}

/// Demande à Windows le flou derrière la fenêtre et des coins ronds. Faux s'il refuse.
fn activer(cc: &eframe::CreationContext<'_>) -> bool {
    let Ok(poignee) = cc.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(poignee) = poignee.as_raw() else {
        return false;
    };
    FENETRE.store(poignee.hwnd.get(), Ordering::Relaxed);
    arrondir(true);
    acrylique(transparente())
}

/// Voit-on ce qu'il y a derrière la fenêtre ?
fn transparente() -> bool {
    !reglages::leger() && !theme::aero() && reglages::actuels().transparence
}

/// Allume ou éteint le flou de Windows. Faux s'il refuse.
fn acrylique(allume: bool) -> bool {
    const ACRYLIQUE: i32 = 4;
    const ATTRIBUT_ACCENT: i32 = 19;
    let fenetre = FENETRE.load(Ordering::Relaxed) as *mut c_void;
    if fenetre.is_null() {
        return false;
    }
    let mut accent = Accent {
        etat: if allume { ACRYLIQUE } else { 0 },
        options: 0,
        couleur: 0x6612_1012,
        animation: 0,
    };
    let mut attribut = Attribut {
        attribut: ATTRIBUT_ACCENT,
        donnees: (&raw mut accent).cast(),
        taille: size_of::<Accent>(),
    };
    // SAFETY : la fenêtre existe, et les structures vivent jusqu'à la fin de l'appel.
    unsafe { SetWindowCompositionAttribute(fenetre, &raw mut attribut) != 0 }
}

pub struct Fond {
    verre: bool,
    /// Image floue affichée, et celle qu'elle remplace en fondu.
    actuelle: Option<TextureId>,
    precedente: Option<TextureId>,
    changement: Instant,
    /// Couleur des barres : celle de la pochette, et la précédente pendant le fondu.
    couleur: Color32,
    ancienne_couleur: Color32,
    teinte_menus: Color32,
    /// Ce qui est affiché en ce moment.
    transparente: bool,
    leger: bool,
    /// Barres de la couleur principale, au lieu de celle de la pochette.
    fixe: bool,
    /// L'horloge des bulles : elle n'avance que lorsqu'on redessine, sans jamais sauter.
    bulles: f32,
    aero: bool,
}

impl Fond {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            verre: activer(cc),
            actuelle: None,
            precedente: None,
            changement: Instant::now(),
            couleur: reglages::principale(),
            ancienne_couleur: reglages::principale(),
            teinte_menus: Color32::TRANSPARENT,
            transparente: transparente(),
            leger: reglages::leger(),
            fixe: false,
            bulles: 0.0,
            aero: theme::aero(),
        }
    }

    /// Les menus prennent un peu de la couleur de la pochette, comme le reste.
    fn teinter_menus(&mut self, ctx: &egui::Context) {
        let couleur = theme::menu().lerp_to_gamma(self.couleur(), 0.09);
        if self.teinte_menus != couleur {
            self.teinte_menus = couleur;
            ctx.global_style_mut(|style| {
                style.visuals.window_fill = couleur;
                style.visuals.selection.bg_fill = accent();
            });
        }
    }

    fn avance(&self) -> f32 {
        (self.changement.elapsed().as_secs_f32() / FONDU).min(1.0)
    }

    /// Couleur du spectre et des barres, accordée à la pochette.
    pub fn couleur(&self) -> Color32 {
        if self.fixe {
            reglages::principale()
        } else {
            theme::lisible(self.couleur_pochette())
        }
    }

    /// Couleur de la pochette en cours, ou la couleur principale s'il n'y en a pas.
    fn couleur_pochette(&self) -> Color32 {
        if self.actuelle.is_none() {
            return reglages::principale();
        }
        self.ancienne_couleur
            .lerp_to_gamma(self.couleur, self.avance())
    }

    /// `lecteur` : la barre de lecture à assombrir un peu. Le lecteur flottant, lui, est en verre.
    pub fn dessiner(&mut self, ui: &egui::Ui, pochette: Option<&str>, lecteur: Option<Rect>) {
        let zone = ui.ctx().content_rect();
        let leger = reglages::leger();
        if leger != self.leger {
            self.leger = leger;
            if leger {
                images::vider();
            }
        }
        if self.aero != theme::aero() {
            self.aero = theme::aero();
            if !self.aero {
                aero::oublier();
            }
        }
        let transparente = transparente();
        if transparente != self.transparente {
            self.transparente = transparente;
            acrylique(transparente);
        }
        let options = reglages::actuels();
        self.fixe = leger || !options.couleur_pochette;
        reglages::teinter(if leger || !options.boutons_pochette {
            reglages::principale()
        } else {
            self.couleur_pochette()
        });
        // Pas d'image floue à préparer ni à garder si rien n'en dépend.
        let inutile = leger
            || ((options.fond == StyleFond::Uni || self.aero)
                && !options.couleur_pochette
                && !options.boutons_pochette);
        let pochette = pochette.filter(|_| !inutile);
        if inutile {
            self.actuelle = None;
            self.precedente = None;
        }
        self.teinter_menus(ui.ctx());
        let dessin = ui.painter();
        // Sans le flou de Windows, un fond opaque : sinon le texte serait illisible.
        let base = if self.verre && transparente { 70 } else { 255 };
        let sombre = Color32::from_rgba_unmultiplied(12, 11, 13, base);
        let uni = if self.aero { theme::apercu() } else { sombre };
        dessin.rect_filled(zone, 0, uni);

        if let Some(url) = pochette
            && let Some((texture, couleur)) = images::obtenir_floue(ui.ctx(), url)
            && self.actuelle != Some(texture)
        {
            self.ancienne_couleur = self.couleur_pochette();
            self.couleur = couleur;
            self.precedente = self.actuelle.replace(texture);
            self.changement = Instant::now();
        }
        let avance = self.avance();
        if avance < 1.0 {
            ui.ctx().request_repaint_after(IMAGE);
        }
        if self.aero {
            if !leger {
                if options.animations {
                    self.bulles += ui.input(|i| i.stable_dt).min(0.05);
                }
                aero::dessiner(dessin, zone, options.decor, self.bulles);
            }
            if let Some(barre) = lecteur {
                let verre = Color32::from_white_alpha(185);
                vitre::poser(dessin, barre, 0.0, verre, 1.0);
            }
            return;
        }
        let force = options.fond_force / 100.0;
        match (options.fond, self.actuelle) {
            _ if leger => {}
            (StyleFond::Uni, _) => {}
            (StyleFond::Couleur, _) => {
                // Plus clair en haut, et assez sombre pour lire partout.
                let couleur = self.couleur_pochette();
                let teinte = |part: f32| NOIR.lerp_to_gamma(couleur, part).gamma_multiply(force);
                let [haut, coin, bas] = [0.55, 0.4, 0.14].map(teinte);
                quatre_coins(dessin, zone, [haut, coin, bas, bas]);
            }
            (StyleFond::Pochette, Some(texture)) => {
                if let Some(ancienne) = self.precedente.filter(|_| avance < 1.0) {
                    peindre(dessin, zone, ancienne, (1.0 - avance) * force);
                }
                peindre(dessin, zone, texture, avance * force);
            }
            (StyleFond::Pochette, None) => {
                let coins = [(54, 46, 62), (26, 58, 50), (48, 38, 42), (24, 26, 36)];
                let coins = coins.map(|(r, v, b)| Color32::from_rgba_unmultiplied(r, v, b, 150));
                quatre_coins(dessin, zone, coins);
            }
        }
        // La barre de lecture, un peu plus sombre que le reste.
        if let Some(barre) = lecteur {
            dessin.rect_filled(barre, 0, Color32::from_black_alpha(70));
        }
    }
}

/// Étire l'image pour couvrir toute la fenêtre, sans la déformer.
fn peindre(dessin: &egui::Painter, zone: Rect, texture: TextureId, opacite: f32) {
    let (l, h) = (zone.width(), zone.height());
    let visible = vec2((l / h).min(1.0), (h / l).min(1.0));
    let uv = Rect::from_center_size(pos2(0.5, 0.5), visible);
    let teinte = Color32::from_white_alpha((255.0 * opacite) as u8);
    dessin.image(texture, zone, uv, teinte);
}

/// Un dégradé entre quatre couleurs : haut gauche, haut droite, bas droite, bas gauche.
pub fn quatre_coins(dessin: &egui::Painter, zone: Rect, couleurs: [Color32; 4]) {
    let mut forme = Mesh::default();
    let coins = [
        zone.left_top(),
        zone.right_top(),
        zone.right_bottom(),
        zone.left_bottom(),
    ];
    for (coin, couleur) in coins.into_iter().zip(couleurs) {
        forme.colored_vertex(coin, couleur);
    }
    forme.add_triangle(0, 1, 2);
    forme.add_triangle(0, 2, 3);
    dessin.add(forme);
}
