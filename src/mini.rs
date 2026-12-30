//! Le mini lecteur : la fenêtre devient une petite plaque de verre, toujours devant les autres.

use eframe::egui::{ViewportCommand, WindowLevel};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};

use super::*;

const TAILLE: Vec2 = vec2(384.0, 152.0);
pub const FENETRE: Vec2 = vec2(1240.0, 760.0);
pub const MINIMUM: Vec2 = vec2(960.0, 600.0);

/// La grande fenêtre, pour la retrouver.
#[derive(Clone, Copy)]
pub struct Avant {
    pub taille: Vec2,
    pub coin: Option<Pos2>,
    pub agrandie: bool,
}

/// En bas à droite de l'écran où se trouve Ondine, au-dessus de la barre des tâches.
fn coin_ecran(echelle: f32) -> Option<Pos2> {
    let mut infos = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY : lit seulement la taille de l'écran ; une fenêtre nulle donne l'écran principal.
    let lu = unsafe {
        let ecran = MonitorFromWindow(HWND(verre::fenetre()), MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(ecran, &mut infos).as_bool()
    };
    let bas = pos2(infos.rcWork.right as f32, infos.rcWork.bottom as f32) / echelle;
    lu.then(|| bas - TAILLE - Vec2::splat(16.0))
}

impl Ondine {
    pub fn basculer_mini(&mut self, ctx: &egui::Context) {
        let coin = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        let envoyer = |commande| ctx.send_viewport_cmd(commande);
        // La grande pochette tient dans une fenêtre plus petite que les pages.
        let minimum = if self.pochette.is_some() {
            pochette::MINIMUM
        } else {
            MINIMUM
        };
        if let Some(avant) = self.mini.take() {
            self.coin_mini = coin;
            envoyer(ViewportCommand::WindowLevel(WindowLevel::Normal));
            envoyer(ViewportCommand::InnerSize(avant.taille));
            envoyer(ViewportCommand::MinInnerSize(minimum));
            if let Some(coin) = avant.coin {
                envoyer(ViewportCommand::OuterPosition(coin));
            }
            if avant.agrandie {
                envoyer(ViewportCommand::Maximized(true));
            }
            return;
        }
        if self.plein_ecran {
            self.basculer_plein_ecran(ctx);
        }
        let agrandie = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if agrandie {
            envoyer(ViewportCommand::Maximized(false));
        }
        self.mini = Some(Avant {
            // Agrandie ou en plein écran, sa taille normale n'est pas connue.
            taille: if agrandie || self.agrandie_avant {
                FENETRE
            } else {
                ctx.content_rect().size().max(minimum).min(FENETRE * 2.0)
            },
            coin: coin.filter(|_| !agrandie),
            agrandie,
        });
        self.agrandie_avant = false;
        envoyer(ViewportCommand::MinInnerSize(TAILLE));
        envoyer(ViewportCommand::InnerSize(TAILLE));
        if let Some(coin) = self
            .coin_mini
            .or_else(|| coin_ecran(ctx.pixels_per_point()))
        {
            envoyer(ViewportCommand::OuterPosition(coin));
        }
        envoyer(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
    }

    pub fn vue_mini(
        &mut self,
        ui: &mut egui::Ui,
        etat: &Etat,
        donnees: &Donnees,
        actions: &mut Actions,
    ) {
        let fenetre = ui.max_rect();
        // Toute la plaque sert à la déplacer ; les boutons, posés après, passent devant.
        let plaque = ui.interact(
            fenetre,
            egui::Id::unique("mini lecteur"),
            Sense::click_and_drag(),
        );
        if plaque.double_clicked() {
            self.basculer_mini(ui.ctx());
        } else if plaque.drag_started() {
            verre::debloquer_deplacement();
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let morceau = etat.morceau.as_ref();
        // La pochette en grand derrière le verre, qui la floute et la déforme sur ses bords.
        if let Some(url) = morceau.and_then(|m| m.pochette.as_deref())
            && let images::Etat::Prete(texture) =
                images::obtenir(ui.ctx(), url, fenetre.width() / 2.0)
        {
            let part = fenetre.height() / fenetre.width();
            let milieu = Rect::from_center_size(pos2(0.5, 0.5), vec2(1.0, part));
            Image::from_texture((texture, fenetre.size()))
                .uv(milieu)
                .tint(Color32::from_gray(if theme::aero() { 255 } else { 190 }))
                .paint_at(ui, fenetre);
        }
        let zone = fenetre.shrink(8.0);
        flou::poser(ui.painter(), zone, flou::Verre::lecteur(24.0));

        self.molette_volume(ui, etat, fenetre);
        let image = Rect::from_min_size(zone.min + vec2(14.0, 14.0), Vec2::splat(84.0));
        peindre_pochette(ui, morceau.and_then(|m| m.vignette.as_deref()), image, 14);
        let gauche = image.right() + 14.0;
        let textes = Rect::from_min_max(
            pos2(gauche, image.top() - 2.0),
            pos2(zone.right() - 46.0, image.top() + 38.0),
        );
        match morceau {
            Some(m) => deux_lignes(ui, textes, &m.titre, &m.artistes, theme::texte()),
            None => deux_lignes(ui, textes, "Rien en lecture", "", theme::discret()),
        }
        let mettre = |ui: &mut egui::Ui, x: f32, y: f32, cote: f32| {
            let place = Rect::from_center_size(pos2(x, y), Vec2::splat(cote));
            ui.new_child(UiBuilder::new().max_rect(place))
        };
        let mut coin = mettre(ui, zone.right() - 24.0, zone.top() + 26.0, 30.0);
        let aide = "Retrouver la grande fenêtre";
        if bouton(
            &mut coin,
            Icone::PleinEcran,
            30.0,
            None,
            theme::texte(),
            aide,
        ) {
            self.basculer_mini(ui.ctx());
        }

        let y = image.bottom() - 19.0;
        let (icone, commande, aide) = if etat.en_lecture {
            (Icone::Pause, "pause", "Pause")
        } else {
            (Icone::Lecture, "play", "Lecture")
        };
        for (i, (icone, cote, fond, commande, aide)) in [
            (
                Icone::Precedent,
                34.0,
                None,
                "skip_prev",
                "Morceau précédent",
            ),
            (icone, 44.0, Some(theme::goutte()), commande, aide),
            (Icone::Suivant, 34.0, None, "skip_next", "Morceau suivant"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut place = mettre(ui, gauche + 17.0 + i as f32 * 50.0, y, cote);
            place.add_enabled_ui(morceau.is_some(), |ui| {
                if bouton(ui, icone, cote, fond, theme::texte(), aide) {
                    self.client.envoyer(commande);
                }
            });
        }
        if let Some(morceau) = morceau
            && donnees.connexion == Connexion::Connecte
        {
            let aime = donnees.aimes.get(&morceau.uri).copied().unwrap_or(false);
            let mut place = mettre(ui, gauche + 167.0, y, 34.0);
            if coeur(&mut place, aime) {
                actions.push(Action::Aimer(Objet::Morceau(morceau.clone()), !aime));
            }
        }
        let ligne = Rect::from_min_max(
            pos2(zone.left() + 16.0, image.bottom() + 16.0),
            pos2(zone.right() - 16.0, image.bottom() + 28.0),
        );
        self.progression(ui, etat, ligne, 3);
    }
}
