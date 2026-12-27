//! Les paroles, données par LRCLIB : un service gratuit, sans clé et sans compte.
//!
//! Rien n'est demandé tant qu'on n'affiche pas les paroles. Seuls le titre, l'artiste, l'album et
//! la durée du morceau sont alors envoyés.

use std::sync::Mutex;

use serde_json::Value;

use super::*;
use crate::compte::encoder;
use crate::{infos, sorties};

/// Une ligne et, si on le sait, le moment où elle est chantée.
pub type Ligne = (Option<u64>, String);

#[derive(Debug, PartialEq)]
pub enum Paroles {
    Cherche,
    Inconnues,
    Instrumental,
    /// Le service n'a pas répondu.
    Panne,
    Texte(Vec<Ligne>),
}

/// Les derniers morceaux demandés, le plus récent à la fin.
static CONNUES: Mutex<Vec<(String, Arc<Paroles>)>> = Mutex::new(Vec::new());
const GARDEES: usize = 40;

fn retenir(uri: &str, paroles: Paroles) -> Arc<Paroles> {
    let paroles = Arc::new(paroles);
    let mut connues = CONNUES.lock().unwrap();
    connues.retain(|(u, _)| u != uri);
    connues.push((uri.to_string(), paroles.clone()));
    let trop = connues.len().saturating_sub(GARDEES);
    connues.drain(..trop);
    paroles
}

/// Les paroles de ce morceau. La première fois, les demande sans attendre la réponse.
pub fn obtenir(ctx: &egui::Context, morceau: &Morceau) -> Arc<Paroles> {
    let connue = |(uri, p): &(String, Arc<Paroles>)| (*uri == morceau.uri).then(|| p.clone());
    let trouvees = CONNUES.lock().unwrap().iter().find_map(connue);
    if let Some(paroles) = trouvees {
        return paroles;
    }
    // Le mode démo n'a pas de vrais morceaux.
    if morceau.uri.is_empty() {
        return retenir("", demo());
    }
    let attente = retenir(&morceau.uri, Paroles::Cherche);
    let (morceau, ctx) = (morceau.clone(), ctx.clone());
    std::thread::spawn(move || {
        retenir(&morceau.uri, chercher(&morceau));
        ctx.request_repaint();
    });
    attente
}

fn oublier(uri: &str) {
    CONNUES.lock().unwrap().retain(|(u, _)| u != uri);
}

fn demo() -> Paroles {
    let lignes = [
        "Voici une ligne d'essai",
        "Elle ne vient d'aucune chanson",
        "Une autre un peu plus longue, pour voir comment elle passe à la ligne",
        "",
        "Clique sur une ligne",
        "La musique saute à cet endroit",
    ];
    let ligne = |i: usize| (Some(60_000 + i as u64 * 5_000), lignes[i % 6].to_string());
    Paroles::Texte((0..24).map(ligne).collect())
}

fn chercher(morceau: &Morceau) -> Paroles {
    const SERVICE: &str = "https://lrclib.net/api";
    let agent = infos::agent();
    let artiste = morceau
        .liens_artistes
        .first()
        .map_or(morceau.artistes.as_str(), |a| a.nom.as_str());
    let secondes = morceau.duree_ms.div_ceil(1000);
    let exacte = infos::lire(
        &agent,
        &format!(
            "{SERVICE}/get?artist_name={}&track_name={}&album_name={}&duration={secondes}",
            encoder(artiste),
            encoder(&morceau.titre),
            encoder(&morceau.album),
        ),
    );
    if let Some(reponse) = &exacte
        && let Some(paroles) = synchronisees(reponse)
    {
        return Paroles::Texte(paroles);
    }
    // Un autre album, un autre pressage : souvent la même chanson, à la seconde près.
    let liste = infos::lire(
        &agent,
        &format!(
            "{SERVICE}/search?artist_name={}&track_name={}",
            encoder(artiste),
            encoder(titre_simple(&morceau.titre)),
        ),
    );
    if exacte.is_none() && liste.is_none() {
        return Paroles::Panne;
    }
    let liste = liste.unwrap_or_default();
    choisir(&exacte.unwrap_or_default(), &liste, artiste, morceau)
}

/// La meilleure réponse : synchronisée si possible, et de la bonne durée.
fn choisir(exacte: &Value, liste: &Value, artiste: &str, morceau: &Morceau) -> Paroles {
    let cherche = infos::simplifier(titre_simple(&morceau.titre));
    let ecart = |r: &Value| {
        let duree = r["duration"].as_f64().unwrap_or(0.0);
        (duree - morceau.duree_ms as f64 / 1000.0).abs()
    };
    let mut proches: Vec<&Value> = liste
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            let texte = |cle: &str| r[cle].as_str().unwrap_or_default();
            // Une reprise ou un homonyme n'a pas les mêmes paroles.
            infos::simplifier(texte("artistName")).contains(&infos::simplifier(artiste))
                && infos::simplifier(titre_simple(texte("trackName"))) == cherche
        })
        .collect();
    proches.sort_by(|a, b| ecart(a).total_cmp(&ecart(b)));
    // Au-delà, les lignes tomberaient à côté de la musique.
    let synchro = proches.iter().filter(|r| ecart(r) <= 2.5);
    if let Some(lignes) = synchro.copied().find_map(synchronisees) {
        return Paroles::Texte(lignes);
    }
    let candidats = || std::iter::once(exacte).chain(proches.iter().copied());
    if candidats().any(|r| r["instrumental"] == true) {
        return Paroles::Instrumental;
    }
    candidats()
        .find_map(|r| r["plainLyrics"].as_str().filter(|t| !t.trim().is_empty()))
        .map_or(Paroles::Inconnues, |texte| {
            Paroles::Texte(texte.lines().map(|l| (None, l.trim().into())).collect())
        })
}

/// « Titre - Remastered 2011 (feat. Untel) » → « Titre »
fn titre_simple(titre: &str) -> &str {
    let fin = [" - ", " (", " ["]
        .iter()
        .filter_map(|coupe| titre.find(coupe))
        .filter(|fin| *fin > 0)
        .min();
    titre[..fin.unwrap_or(titre.len())].trim()
}

fn synchronisees(reponse: &Value) -> Option<Vec<Ligne>> {
    let lignes = lire_lrc(reponse["syncedLyrics"].as_str()?);
    (!lignes.is_empty()).then_some(lignes)
}

/// Le format LRC : « [01:23.45] Une ligne », parfois avec plusieurs moments pour la même.
fn lire_lrc(texte: &str) -> Vec<Ligne> {
    let mut lignes = Vec::new();
    for ligne in texte.lines() {
        let mut reste = ligne.trim();
        let mut moments = Vec::new();
        while let Some((moment, suite)) = reste.strip_prefix('[').and_then(|r| r.split_once(']'))
            && let Some(ms) = lire_moment(moment)
        {
            moments.push(ms);
            reste = suite.trim();
        }
        lignes.extend(moments.into_iter().map(|ms| (Some(ms), reste.to_string())));
    }
    lignes.sort_by_key(|(ms, _)| *ms);
    lignes
}

fn lire_moment(texte: &str) -> Option<u64> {
    let (minutes, secondes) = texte.split_once(':')?;
    let secondes: f64 = secondes.parse().ok()?;
    let minutes: u64 = minutes.parse().ok()?;
    ((0.0..60.0).contains(&secondes) && minutes < 600)
        .then(|| minutes * 60_000 + (secondes * 1000.0).round() as u64)
}

/// La ligne chantée à ce moment-là.
fn ligne_en_cours(lignes: &[Ligne], position: u64) -> Option<usize> {
    // L'œil a besoin d'un peu d'avance sur l'oreille.
    const AVANCE: u64 = 150;
    let passee = |(moment, _): &Ligne| moment.is_some_and(|m| m <= position + AVANCE);
    lignes.iter().rposition(passee)
}

/// Où en est le défilement d'un morceau.
#[derive(Clone, Default)]
struct Defilement {
    uri: String,
    haut: f32,
    /// Après un coup de molette, on laisse lire jusqu'à ce moment-là.
    libre: f64,
    pose: bool,
}

/// Dessine les paroles dans `zone`. Renvoie le moment choisi d'un clic.
pub fn dessiner(
    ui: &egui::Ui,
    zone: Rect,
    morceau: Option<&Morceau>,
    position: u64,
    taille: f32,
) -> Option<u64> {
    let message = |texte: &str| {
        let police = titre(taille.min(20.0));
        let milieu = zone.center();
        ui.painter().text(
            milieu,
            Align2::CENTER_CENTER,
            texte,
            police,
            theme::discret(),
        );
    };
    let Some(morceau) = morceau else {
        message("Lance un titre pour voir ses paroles.");
        return None;
    };
    let paroles = obtenir(ui.ctx(), morceau);
    let lignes = match &*paroles {
        Paroles::Texte(lignes) => lignes,
        Paroles::Cherche => {
            for i in 0..5 {
                let largeur = zone.width().min(520.0) * [0.8, 0.55, 0.9, 0.45, 0.7][i];
                let coin = zone.min + vec2(0.0, zone.height() * 0.2 + i as f32 * taille * 2.1);
                squelette(
                    ui,
                    Rect::from_min_size(coin, vec2(largeur, taille * 0.8)),
                    8,
                );
            }
            return None;
        }
        Paroles::Inconnues => {
            message("Pas de paroles connues pour ce titre.");
            return None;
        }
        Paroles::Instrumental => {
            message("Ce titre est instrumental.");
            return None;
        }
        Paroles::Panne => {
            message("Le service de paroles ne répond pas. Clique ici pour réessayer.");
            let id = egui::Id::unique("réessayer les paroles");
            if ui.interact(zone, id, Sense::click()).clicked() {
                oublier(&morceau.uri);
            }
            return None;
        }
    };
    defiler(ui, zone, &morceau.uri, lignes, position, taille)
}

fn defiler(
    ui: &egui::Ui,
    zone: Rect,
    uri: &str,
    lignes: &[Ligne],
    position: u64,
    taille: f32,
) -> Option<u64> {
    /// Temps laissé pour lire après un coup de molette, en secondes.
    const LIBRE: f64 = 4.0;
    let ctx = ui.ctx();
    let id = ui.scope_id().with("paroles");
    let mut suivi: Defilement = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if suivi.uri != uri {
        suivi = Defilement {
            uri: uri.into(),
            ..Default::default()
        };
    }
    let dessin = ui.painter().with_clip_rect(zone.intersect(ui.clip_rect()));
    let (police, ecart) = (titre(taille), taille * 0.75);
    let mut y = 0.0;
    let places: Vec<_> = lignes
        .iter()
        .map(|(moment, texte)| {
            // Une ligne vide au milieu d'un texte synchronisé : la musique joue seule.
            let texte = match (moment, texte.is_empty()) {
                (Some(_), true) => "♪",
                _ => texte,
            };
            let galerie = dessin.layout(
                texte.into(),
                police.clone(),
                theme::texte(),
                zone.width() - 8.0,
            );
            let haut = y;
            y += galerie.size().y + ecart;
            (haut, galerie)
        })
        .collect();
    let synchro = lignes.iter().any(|(moment, _)| moment.is_some());
    // Les paroles attendent, comme le son, l'enceinte AirPlay.
    let entendu = position.saturating_sub(sorties::attente() as u64);
    let en_cours = ligne_en_cours(lignes, entendu);
    let milieu = |i: usize| places[i].0 + places[i].1.size().y / 2.0;
    // La ligne chantée reste un peu au-dessus du milieu.
    let ancre = zone.height() * 0.42;
    let (debut, fin) = if synchro {
        (milieu(0) - ancre, milieu(places.len() - 1) - ancre)
    } else {
        (0.0, (y - zone.height()).max(0.0))
    };

    let (temps, dt, molette) =
        ui.input(|i| (i.time, i.stable_dt.min(0.1), i.smooth_scroll_delta().y));
    if molette != 0.0 && ui.rect_contains_pointer(zone) {
        suivi.haut -= molette;
        suivi.libre = temps + LIBRE;
    } else if synchro && temps >= suivi.libre {
        let cible = en_cours.map_or(debut, |i| milieu(i) - ancre);
        let part = if suivi.pose && reglages::actuels().animations {
            1.0 - (-dt * 7.0).exp()
        } else {
            1.0
        };
        suivi.haut += (cible - suivi.haut) * part;
        if (cible - suivi.haut).abs() > 0.5 {
            ctx.request_repaint_after(IMAGE);
        }
    } else if synchro {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
    suivi.pose = true;
    suivi.haut = suivi.haut.clamp(debut, fin.max(debut));

    let mut choisi = None;
    for (i, (haut, galerie)) in places.into_iter().enumerate() {
        let place = Rect::from_min_size(
            zone.min + vec2(0.0, haut - suivi.haut),
            vec2(zone.width(), galerie.size().y),
        );
        if !place.intersects(zone) {
            continue;
        }
        let id = id.with(i);
        let allumee = ctx.animate_bool_with_time(id, en_cours == Some(i), 0.25);
        let mut force = if synchro {
            // Du foncé sur du clair s'efface plus vite que l'inverse.
            let eteinte = if theme::aero() { 0.55 } else { 0.36 };
            egui::lerp(eteinte..=1.0, allumee)
        } else {
            0.9
        };
        if let Some(moment) = lignes[i].0 {
            let sensible = place.expand2(vec2(0.0, ecart / 2.0)).intersect(zone);
            let reponse = ui
                .interact(sensible, id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if reponse.hovered() {
                force = force.max(0.7);
            }
            if reponse.clicked() {
                choisi = Some(moment);
                suivi.libre = 0.0;
            }
        }
        // Le haut et le bas s'effacent au lieu d'être coupés net.
        let bord = (place.center().y - zone.top()).min(zone.bottom() - place.center().y);
        force *= (bord / (zone.height() * 0.16).max(1.0)).clamp(0.0, 1.0);
        dessin.galley_with_override_text_color(
            place.min,
            galerie,
            theme::texte().gamma_multiply(force),
        );
    }
    ui.data_mut(|d| d.insert_temp(id, suivi));
    choisi
}

/// La page du milieu.
pub fn page(ui: &mut egui::Ui, etat: &Etat, position: u64) -> Option<u64> {
    let tout = ui.available_rect_before_wrap();
    let bas = tout.bottom() - defilement::sous_lecteur(ui, tout.bottom());
    let zone = Rect::from_min_max(tout.min, pos2(tout.right() - 14.0, bas - 30.0));
    let taille = (zone.width() * 0.043).clamp(20.0, 34.0);
    let choisi = dessiner(ui, zone, etat.morceau.as_ref(), position, taille);
    let ou = pos2(zone.left(), bas - 14.0);
    let police = FontId::proportional(11.5);
    ecrire(
        ui,
        ou,
        Align::Min,
        "Paroles : LRCLIB",
        police,
        theme::discret(),
    );
    choisi
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn morceau(titre: &str, artiste: &str, secondes: u64) -> Morceau {
        Morceau {
            titre: titre.into(),
            artistes: artiste.into(),
            duree_ms: secondes * 1000,
            ..Morceau::default()
        }
    }

    #[test]
    fn lit_le_format_lrc() {
        let lignes =
            lire_lrc("[ar:Untel]\n[00:12.50] Deux\n[00:01.00][01:02.345] Un\n\n[00:20.00]");
        let attendues = [
            (Some(1_000), "Un"),
            (Some(12_500), "Deux"),
            (Some(20_000), ""),
            (Some(62_345), "Un"),
        ]
        .map(|(ms, texte)| (ms, texte.to_string()));
        assert_eq!(lignes, attendues);
        assert_eq!(ligne_en_cours(&lignes, 0), None);
        assert_eq!(ligne_en_cours(&lignes, 12_400), Some(1));
        assert_eq!(ligne_en_cours(&lignes, 999_999), Some(3));
    }

    #[test]
    fn choisit_la_bonne_version() {
        let reponse = |artiste: &str, duree: f64, texte: &str| {
            json!({"artistName": artiste, "trackName": "Essai (Live)", "duration": duree,
                   "syncedLyrics": format!("[00:01.00]{texte}"), "plainLyrics": texte})
        };
        let titre = morceau("Essai - Remastered 2011", "Nous", 200);
        let liste = json!([
            reponse("Eux", 200.0, "reprise"),
            reponse("Nous", 230.0, "longue"),
            reponse("Nous", 201.0, "bonne"),
        ]);
        let trouvee = choisir(&Value::Null, &liste, "Nous", &titre);
        assert_eq!(trouvee, Paroles::Texte(vec![(Some(1000), "bonne".into())]));
        // Pas la bonne durée : le texte reste juste, pas les moments.
        let liste = json!([reponse("Nous", 230.0, "longue")]);
        let trouvee = choisir(&Value::Null, &liste, "Nous", &titre);
        assert_eq!(trouvee, Paroles::Texte(vec![(None, "longue".into())]));
        let rien = choisir(&Value::Null, &json!([]), "Nous", &titre);
        assert_eq!(rien, Paroles::Inconnues);
    }

    #[test]
    #[ignore = "utilise internet"]
    fn vraies_paroles() {
        for (titre, artiste, secondes) in [
            (
                "Get Lucky (feat. Pharrell Williams and Nile Rodgers)",
                "Daft Punk",
                369,
            ),
            ("Papaoutai", "Stromae", 232),
            ("Dancing Queen - Remastered", "ABBA", 230),
            ("Zzqq introuvable", "Zzqq", 100),
        ] {
            match chercher(&morceau(titre, artiste, secondes)) {
                Paroles::Texte(l) => {
                    println!("{titre} : {} lignes, synchro {}", l.len(), l[0].0.is_some());
                }
                autre => println!("{titre} : {autre:?}"),
            }
        }
    }
}
