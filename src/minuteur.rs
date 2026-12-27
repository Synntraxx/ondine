//! Le minuteur de sommeil : la musique baisse doucement, puis s'arrête.

use std::sync::Mutex;
use std::thread;

use windows::Win32::System::SystemInformation::GetLocalTime;

use super::*;
use crate::reglages::Reglages;

/// Temps pour baisser le son, et pour la fin d'un titre.
const FONDU: Duration = Duration::from_secs(20);
const FONDU_COURT: Duration = Duration::from_secs(5);
const JOUR: u32 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Arret {
    /// À ce moment, en millisecondes depuis 1970.
    A(u64),
    FinDuTitre,
}

static ARRET: Mutex<Option<Arret>> = Mutex::new(None);

fn arret() -> Option<Arret> {
    *ARRET.lock().unwrap()
}

fn regler(arret: Option<Arret>) {
    *ARRET.lock().unwrap() = arret;
}

/// Secondes depuis minuit, à l'heure du PC.
fn seconde_du_jour() -> u32 {
    // SAFETY : lit seulement l'heure.
    let t = unsafe { GetLocalTime() };
    u32::from(t.wHour) * 3600 + u32::from(t.wMinute) * 60 + u32::from(t.wSecond)
}

/// Secondes d'ici la prochaine fois qu'il sera `heure`, en minutes depuis minuit.
fn dici(heure: u16, maintenant: u32) -> u32 {
    (u32::from(heure) * 60 + JOUR - maintenant) % JOUR
}

/// À lancer une fois. Un fil à part : il doit marcher même quand Ondine est cachée.
pub fn demarrer(client: Client) {
    thread::spawn(move || {
        // Le titre à finir, et le temps qu'il lui restait.
        let mut titre: Option<(String, u64)> = None;
        loop {
            let maintenant = maintenant_ms();
            let fondu = FONDU.as_millis() as u64;
            match arret() {
                Some(Arret::A(quand)) if maintenant + fondu >= quand => {
                    // Le PC dormait : trop tard, on ne coupe pas la musique du matin.
                    let rate = maintenant > quand + 60_000;
                    if !rate {
                        let reste = Duration::from_millis(quand.saturating_sub(maintenant));
                        eteindre(&client, reste, || arret() == Some(Arret::A(quand)));
                    }
                    if arret() == Some(Arret::A(quand)) {
                        regler(None);
                    }
                }
                Some(Arret::FinDuTitre) => suivre_titre(&client, &mut titre),
                _ => titre = None,
            }
            let r = reglages::actuels();
            if r.minuteur_quotidien {
                let reste = dici(r.minuteur_heure, seconde_du_jour());
                if (1..=FONDU.as_secs() as u32).contains(&reste) {
                    let heure = r.minuteur_heure;
                    let voulu = || {
                        let r = reglages::actuels();
                        r.minuteur_quotidien && r.minuteur_heure == heure
                    };
                    eteindre(&client, Duration::from_secs(reste.into()), voulu);
                    // L'heure doit être passée, sinon on recommencerait.
                    while voulu() && dici(heure, seconde_du_jour()) <= FONDU.as_secs() as u32 {
                        thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
}

fn suivre_titre(client: &Client, suivi: &mut Option<(String, u64)>) {
    let (uri, reste, joue) = {
        let etat = client.etat.lock().unwrap();
        let Some(morceau) = &etat.morceau else {
            return;
        };
        let reste = morceau
            .duree_ms
            .saturating_sub(etat.position_ms(maintenant_ms()));
        (morceau.uri.clone(), reste, etat.en_lecture)
    };
    let fini = suivi
        .as_ref()
        .is_some_and(|(avant, reste)| *avant != uri && *reste < 2_000);
    *suivi = Some((uri, reste));
    if fini {
        // Le suivant vient de partir.
        client.envoyer("pause");
        regler(None);
    } else if joue && reste <= FONDU_COURT.as_millis() as u64 {
        let duree = Duration::from_millis(reste.saturating_sub(300));
        eteindre(client, duree, || arret() == Some(Arret::FinDuTitre));
        regler(None);
        *suivi = None;
    }
}

/// Baisse le son pendant `duree`, met en pause, puis remet le volume d'avant pour le lendemain.
fn eteindre(client: &Client, duree: Duration, voulu: impl Fn() -> bool) {
    let lire = || {
        let etat = client.etat.lock().unwrap();
        (etat.en_lecture, etat.volume)
    };
    let (joue, volume) = lire();
    if !joue {
        return;
    }
    let debut = Instant::now();
    let mut continuer = true;
    while debut.elapsed() < duree {
        thread::sleep(Duration::from_millis(200).min(duree));
        continuer = voulu() && lire().0;
        if !continuer {
            break;
        }
        let part = 1.0 - debut.elapsed().as_secs_f32() / duree.as_secs_f32();
        client.regler_volume((f32::from(volume) * part.max(0.0)).round() as u8);
    }
    if continuer {
        client.envoyer("pause");
        let attente = Instant::now();
        while lire().0 && attente.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(50));
        }
        // Ce qui était déjà parti vers les enceintes finit de sortir.
        thread::sleep(Duration::from_millis(500));
        notifs::dire(Icone::Lune, "Bonne nuit", "Le minuteur a coupé la musique.");
    }
    client.regler_volume(volume);
}

fn heure_en_texte(heure: u16) -> String {
    format!("{:02}:{:02}", heure / 60, heure % 60)
}

/// « 45 min », « 1 h 05 », « 30 s »
fn duree_en_texte(secondes: u64) -> String {
    let minutes = secondes.div_ceil(60);
    match (secondes, minutes) {
        (..60, _) => format!("{secondes} s"),
        (_, ..60) => format!("{minutes} min"),
        _ => format!("{} h {:02}", minutes / 60, minutes % 60),
    }
}

fn reste(quand: u64) -> String {
    duree_en_texte(quand.saturating_sub(maintenant_ms()) / 1000)
}

/// Le bouton en forme de lune, en haut de la fenêtre.
pub fn bouton(ui: &mut egui::Ui) {
    let r = reglages::actuels();
    let en_cours = arret();
    let (aide, court) = match en_cours {
        Some(Arret::A(quand)) => {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            (format!("Arrêt dans {}", reste(quand)), reste(quand))
        }
        Some(Arret::FinDuTitre) => ("Arrêt à la fin du titre".into(), "Fin du titre".into()),
        None if r.minuteur_quotidien => {
            let heure = heure_en_texte(r.minuteur_heure);
            (format!("Arrêt tous les soirs à {heure}"), heure)
        }
        None => ("Minuteur de sommeil".into(), String::new()),
    };
    let couleur = if court.is_empty() {
        theme::texte()
    } else {
        accent()
    };
    let reponse = bouton_reponse(ui, Icone::Lune, 30.0, None, couleur, &aide);
    if !court.is_empty() {
        ui.label(RichText::new(court).size(12.0).color(accent()));
    }
    egui::Popup::menu(&reponse)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(flou::style_menu)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(10.0)
        .show(panneau);
}

fn panneau(ui: &mut egui::Ui) {
    let mut r = (*reglages::actuels()).clone();
    flou::sous_menu(ui);
    ui.set_width(320.0);
    Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            // Les menus étirent leurs textes d'un bord à l'autre : pas ici.
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                contenu(ui, &mut r);
            });
        });
    reglages::changer(r);
}

fn contenu(ui: &mut egui::Ui, r: &mut Reglages) {
    let discret = |texte: String| RichText::new(texte).size(12.5).color(theme::discret());
    ui.label(RichText::new("Minuteur de sommeil").font(titre(16.0)));
    let en_cours = arret();
    let texte = match en_cours {
        Some(Arret::A(quand)) => format!("La musique s'arrête dans {}.", reste(quand)),
        Some(Arret::FinDuTitre) => "La musique s'arrête à la fin du titre.".into(),
        None => "Le son baisse doucement, puis la musique s'arrête.".into(),
    };
    ui.label(discret(texte));
    if en_cours.is_some() && pages::bouton_texte(ui, "Annuler", true) {
        regler(None);
    }
    ui.horizontal_wrapped(|ui| {
        for (nom, minutes) in [
            ("15 min", 15),
            ("30 min", 30),
            ("45 min", 45),
            ("1 h", 60),
            ("1 h 30", 90),
            ("2 h", 120),
        ] {
            if pages::bouton_texte(ui, nom, false) {
                regler(Some(Arret::A(maintenant_ms() + minutes * 60_000)));
            }
        }
        let choisi = en_cours == Some(Arret::FinDuTitre);
        if pages::bouton_texte(ui, "Fin du titre", choisi) {
            regler((!choisi).then_some(Arret::FinDuTitre));
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new("À une heure précise").font(titre(14.0)));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        choisir_heure(ui, &mut r.minuteur_heure);
        ui.add_space(10.0);
        if pages::bouton_texte(ui, "Cette fois", false) {
            let secondes = dici(r.minuteur_heure, seconde_du_jour());
            regler(Some(Arret::A(maintenant_ms() + u64::from(secondes) * 1000)));
        }
    });
    reglages::option(
        ui,
        "Tous les soirs",
        &format!("Ondine coupe à {}.", heure_en_texte(r.minuteur_heure)),
        &mut r.minuteur_quotidien,
    );
}

/// Les heures et les minutes, chacune entre deux flèches.
fn choisir_heure(ui: &mut egui::Ui, heure: &mut u16) {
    const MINUTES: u16 = 24 * 60;
    for (nom, pas, valeur) in [("heure", 60, *heure / 60), ("minutes", 5, *heure % 60)] {
        let moins = super::bouton(
            ui,
            Icone::Gauche,
            26.0,
            None,
            theme::discret(),
            &format!("Moins ({nom})"),
        );
        let (zone, _) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::hover());
        let texte = format!("{valeur:02}");
        ecrire(
            ui,
            zone.center(),
            Align::Center,
            &texte,
            titre(17.0),
            theme::texte(),
        );
        let plus = super::bouton(
            ui,
            Icone::Droite,
            26.0,
            None,
            theme::discret(),
            &format!("Plus ({nom})"),
        );
        // Les minutes tournent sans changer l'heure.
        let changer = |sens: u16| match pas {
            60 => (*heure + sens * 60) % MINUTES,
            _ => *heure / 60 * 60 + (*heure % 60 + sens * 5) % 60,
        };
        let tours = if pas == 60 { 23 } else { 11 };

        if moins {
            *heure = changer(tours);
        } else if plus {
            *heure = changer(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calcule_le_temps_qui_reste() {
        assert_eq!(dici(23 * 60, 22 * 3600), 3600);
        // Il est 23 h 30 : ce sera demain soir.
        assert_eq!(dici(23 * 60, 23 * 3600 + 1800), JOUR - 1800);
        assert_eq!(dici(0, 23 * 3600), 3600);
        assert_eq!(dici(0, 0), 0);
        assert_eq!(duree_en_texte(45), "45 s");
        assert_eq!(duree_en_texte(1_790), "30 min");
        assert_eq!(duree_en_texte(3_900), "1 h 05");
        assert_eq!(duree_en_texte(3_599), "1 h 00");
    }

    #[test]
    fn baisse_met_en_pause_et_remet_le_volume() {
        let (client, recues) = Client::essai();
        eteindre(&client, Duration::from_millis(900), || true);
        let commandes: Vec<_> = recues.try_iter().collect();
        let volumes: Vec<u64> = commandes
            .iter()
            .filter_map(|c| c["volume"].as_u64())
            .collect();
        let (dernier, baisse) = volumes.split_last().unwrap();
        assert_eq!(*dernier, 60);
        assert!(baisse.len() >= 3 && baisse.is_sorted_by(|a, b| a >= b));
        assert!(*baisse.last().unwrap() < 20);
        let pause = commandes.iter().position(|c| c["command"] == "pause");
        assert_eq!(pause, Some(commandes.len() - 2));

        // Annulé en route : pas de pause, et le volume revient.
        let (client, recues) = Client::essai();
        eteindre(&client, Duration::from_secs(5), || false);
        let commandes: Vec<_> = recues.try_iter().collect();
        assert_eq!(commandes.len(), 1);
        assert_eq!(commandes[0]["volume"], 60);
    }
}
