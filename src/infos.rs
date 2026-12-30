//! Ce que Spotify ne donne pas : biographie (Wikipédia), fans (Deezer), écoutes (ListenBrainz).
//! Tous ces services sont gratuits et sans clé.
//!
//! Seul le nom ou l'identifiant public de l'artiste est envoyé à ces services.

use std::collections::HashMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::compte::{Collection, encoder};

#[derive(Clone, Debug, Default)]
pub struct Infos {
    pub chargement: bool,
    pub bio: Option<Bio>,
    pub fans: Option<u64>,
    /// Chiffres de ListenBrainz : ceux de ses utilisateurs, pas de Spotify.
    pub auditeurs: Option<u64>,
    pub ecoutes: Option<u64>,
    /// Artistes proches d'après Deezer : un nom et une photo, sans identifiant Spotify.
    /// Vide tant que la réponse n'est pas là.
    pub similaires: Option<Vec<Collection>>,
}

#[derive(Clone, Debug)]
pub struct Bio {
    pub texte: String,
    pub source: &'static str,
    pub lien: String,
}

/// Interroge les trois services en même temps. Ce qui échoue reste simplement vide.
/// Les artistes proches arrivent bien avant le reste : `proches` les reçoit tout de suite.
pub fn chercher(id: &str, nom: &str, proches: impl Fn(Vec<Collection>) + Sync) -> Infos {
    let agent = &agent();
    thread::scope(|s| {
        let bio = s.spawn(|| wikipedia(agent, id));
        let fans = s.spawn(|| {
            let trouve = deezer(agent, nom);
            let similaires = trouve.and_then(|(id, _)| similaires(agent, id));
            let similaires = similaires.unwrap_or_default();
            proches(similaires.clone());
            (trouve.map(|(_, fans)| fans), similaires)
        });
        let (auditeurs, ecoutes) = ecoutes_artiste(agent, id).unwrap_or_default();
        let (fans, similaires) = fans.join().unwrap_or_default();
        Infos {
            chargement: false,
            bio: bio.join().ok().flatten(),
            fans,
            similaires: Some(similaires),
            auditeurs,
            ecoutes,
        }
    })
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent("Ondine/0.1")
        .build()
        .into()
}

pub fn lire(agent: &ureq::Agent, url: &str) -> Option<Value> {
    let texte = agent.get(url).call().ok()?.body_mut().read_to_string();
    serde_json::from_str(&texte.ok()?).ok()
}

/// Wikidata connaît l'identifiant Spotify des artistes : aucun risque d'homonyme.
fn wikipedia(agent: &ureq::Agent, id: &str) -> Option<Bio> {
    const WIKIDATA: &str = "https://www.wikidata.org/w/api.php?format=json";
    let trouve = lire(
        agent,
        &format!(
            "{WIKIDATA}&action=query&list=search&srlimit=1&srsearch=haswbstatement:P1902={}",
            encoder(id)
        ),
    )?;
    let fiche = trouve["query"]["search"][0]["title"].as_str()?;
    let liens = lire(
        agent,
        &format!(
            "{WIKIDATA}&action=wbgetentities&props=sitelinks&sitefilter=frwiki%7Cenwiki&ids={fiche}"
        ),
    )?;
    let liens = &liens["entities"][fiche]["sitelinks"];
    // En français si l'article existe, sinon en anglais.
    ["fr", "en"].into_iter().find_map(|langue| {
        let titre = encoder(liens[format!("{langue}wiki")]["title"].as_str()?);
        let page = lire(
            agent,
            &format!(
                "https://{langue}.wikipedia.org/w/api.php?format=json&formatversion=2\
                 &action=query&prop=extracts&exintro=1&explaintext=1&titles={titre}"
            ),
        )?;
        let texte = page["query"]["pages"][0]["extract"].as_str()?.trim();
        (!texte.is_empty()).then(|| Bio {
            texte: texte.to_string(),
            source: "Wikipédia (CC BY-SA)",
            lien: format!("https://{langue}.wikipedia.org/w/index.php?title={titre}"),
        })
    })
}

/// Identifiant Deezer et nombre de fans.
fn deezer(agent: &ureq::Agent, nom: &str) -> Option<(u64, u64)> {
    let url = format!(
        "https://api.deezer.com/search/artist?limit=5&q={}",
        encoder(nom)
    );
    let reponse = lire(agent, &url)?;
    let cherche = simplifier(nom);
    reponse["data"]
        .as_array()?
        .iter()
        // Exactement le même nom, pour ne pas afficher les fans d'un autre.
        .filter(|a| a["name"].as_str().is_some_and(|n| simplifier(n) == cherche))
        .filter_map(|a| Some((a["id"].as_u64()?, a["nb_fan"].as_u64()?)))
        .max_by_key(|(_, fans)| *fans)
}

fn similaires(agent: &ureq::Agent, id: u64) -> Option<Vec<Collection>> {
    let url = format!("https://api.deezer.com/artist/{id}/related?limit=12");
    Some(lire_similaires(&lire(agent, &url)?))
}

fn lire_similaires(reponse: &Value) -> Vec<Collection> {
    let artistes = reponse["data"].as_array().into_iter().flatten();
    artistes
        .filter_map(|a| {
            // Sans photo, Deezer donne une adresse sans numéro d'image : une silhouette grise.
            let image = a["picture_medium"]
                .as_str()
                .filter(|i| i.starts_with("https://") && !i.contains("/artist//"));
            Some(Collection {
                nom: a["name"].as_str().filter(|n| !n.is_empty())?.to_string(),
                detail: "Artiste".into(),
                image: image.map(str::to_string),
                ..Collection::default()
            })
        })
        .collect()
}

// --- Écoutes : MusicBrainz identifie les artistes et les titres, ListenBrainz les compte ---

/// MusicBrainz demande une requête par seconde au plus, et répond souvent « occupé ».
fn musicbrainz(agent: &ureq::Agent, chemin: &str) -> Option<Value> {
    static DERNIERE: Mutex<Option<Instant>> = Mutex::new(None);
    const PAUSE: Duration = Duration::from_millis(1100);
    for _ in 0..6 {
        let mut derniere = DERNIERE.lock().unwrap();
        if let Some(passe) = derniere.map(|d| d.elapsed()) {
            thread::sleep(PAUSE.saturating_sub(passe));
        }
        let reponse = agent
            .get(format!("https://musicbrainz.org/ws/2/{chemin}"))
            .call();
        *derniere = Some(Instant::now());
        drop(derniere);
        match reponse {
            Ok(mut r) if r.status().is_success() => {
                return serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok();
            }
            // Inconnu : inutile d'insister.
            Ok(r) if r.status().as_u16() != 503 => return None,
            _ => {}
        }
    }
    None
}

/// Identifiant MusicBrainz d'un artiste, trouvé par son adresse Spotify : pas d'homonyme possible.
fn identifiant(agent: &ureq::Agent, id: &str) -> Option<String> {
    static CONNUS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    // Gardé pendant la requête : la fiche et les titres le demandent en même temps.
    let mut connus = CONNUS.lock().unwrap();
    let connus = connus.get_or_insert_default();
    if let Some(trouve) = connus.get(id) {
        return Some(trouve.clone());
    }
    let adresse = encoder(&format!("https://open.spotify.com/artist/{id}"));
    let chemin = format!("url?fmt=json&inc=artist-rels&resource={adresse}");
    let reponse = musicbrainz(agent, &chemin)?;
    let trouve = reponse["relations"][0]["artist"]["id"].as_str()?;
    connus.insert(id.to_string(), trouve.to_string());
    Some(trouve.to_string())
}

fn popularite(agent: &ureq::Agent, genre: &str, corps: &Value) -> Option<Value> {
    let texte = agent
        .post(format!("https://api.listenbrainz.org/1/popularity/{genre}"))
        .header("Content-Type", "application/json")
        .send(corps.to_string())
        .ok()?
        .body_mut()
        .read_to_string();
    serde_json::from_str(&texte.ok()?).ok()
}

/// Nombre d'auditeurs et d'écoutes d'un artiste.
fn ecoutes_artiste(agent: &ureq::Agent, id: &str) -> Option<(Option<u64>, Option<u64>)> {
    let identifiant = identifiant(agent, id)?;
    let reponse = popularite(agent, "artist", &json!({ "artist_mbids": [identifiant] }))?;
    let artiste = &reponse[0];
    Some((
        artiste["total_user_count"].as_u64(),
        artiste["total_listen_count"].as_u64(),
    ))
}

/// Écoutes de titres d'un artiste. Reçoit et renvoie des couples (URI, titre) et (URI, écoutes).
pub fn ecoutes_titres(id: &str, titres: &[(String, String)]) -> HashMap<String, u64> {
    const PAR_PAGE: usize = 100;
    let agent = &agent();
    let Some(artiste) = identifiant(agent, id) else {
        return HashMap::new();
    };
    let mut comptes = HashMap::new();
    for groupe in titres.chunks(20) {
        let noms: Vec<String> = groupe
            .iter()
            .map(|(_, titre)| format!("\"{}\"", couper(titre).replace(['"', '\\'], " ")))
            .collect();
        let requete = encoder(&format!(
            "arid:{artiste} AND recording:({})",
            noms.join(" OR ")
        ));
        let mut enregistrements = Vec::new();
        for page in 0..3 {
            let chemin = format!(
                "recording?fmt=json&limit={PAR_PAGE}&offset={}&query={requete}",
                page * PAR_PAGE
            );
            let Some(reponse) = musicbrainz(agent, &chemin) else {
                break;
            };
            enregistrements.extend(
                reponse["recordings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| {
                        let (id, titre) = (r["id"].as_str()?, r["title"].as_str()?);
                        Some((id.to_string(), simplifier(titre)))
                    }),
            );
            if (page + 1) * PAR_PAGE >= reponse["count"].as_u64().unwrap_or(0) as usize {
                break;
            }
        }
        if enregistrements.is_empty() {
            continue;
        }
        let ids: Vec<&String> = enregistrements.iter().map(|(id, _)| id).collect();
        let corps = json!({ "recording_mbids": ids });
        let reponse = popularite(agent, "recording", &corps).unwrap_or_default();
        let totaux = additionner(&enregistrements, &reponse);
        for (uri, titre) in groupe {
            if let Some(total) = totaux.get(&simplifier(titre)) {
                comptes.insert(uri.clone(), *total);
            }
        }
    }
    comptes
}

/// Un titre existe souvent en plusieurs versions (album, single, compilation) : on les additionne.
fn additionner(enregistrements: &[(String, String)], reponse: &Value) -> HashMap<String, u64> {
    let noms: HashMap<&str, &String> = enregistrements
        .iter()
        .map(|(id, nom)| (id.as_str(), nom))
        .collect();
    let mut totaux = HashMap::new();
    for compte in reponse.as_array().into_iter().flatten() {
        if let Some(id) = compte["recording_mbid"].as_str()
            && let Some(nom) = noms.get(id)
            && let Some(ecoutes) = compte["total_listen_count"].as_u64()
        {
            *totaux.entry((*nom).clone()).or_insert(0) += ecoutes;
        }
    }
    totaux
}

/// « Hey Baby (feat. T-Pain) » → « hey baby »
fn couper(nom: &str) -> String {
    let nom = nom.to_lowercase();
    let fin = [" (feat", " (ft", " (with", " feat.", " [feat", " - "]
        .iter()
        .filter_map(|coupure| nom.find(coupure))
        .min()
        .unwrap_or(nom.len());
    nom[..fin].to_string()
}

/// Pour comparer deux noms sans tenir compte des invités ni de la ponctuation.
pub fn simplifier(nom: &str) -> String {
    let coupe = couper(nom);
    let simple: String = coupe.chars().filter(|c| c.is_alphanumeric()).collect();
    if simple.is_empty() { coupe } else { simple }
}

/// 6334745 → « 6,3 M »
pub fn abreger(n: u64) -> String {
    let (valeur, unite) = match n {
        0..1_000 => return n.to_string(),
        1_000..1_000_000 => (n as f64 / 1e3, "k"),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "Md"),
    };
    // Tronqué et non arrondi : 999 999 reste « 999 k ».
    let texte = if valeur < 10.0 {
        format!("{:.1}", (valeur * 10.0).floor() / 10.0).replace('.', ",")
    } else {
        format!("{valeur:.0}", valeur = valeur.floor())
    };
    format!("{} {unite}", texte.trim_end_matches(",0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grands_nombres() {
        assert_eq!(abreger(950), "950");
        assert_eq!(abreger(2_000), "2 k");
        assert_eq!(abreger(892_200), "892 k");
        assert_eq!(abreger(999_999), "999 k");
        assert_eq!(abreger(6_334_745), "6,3 M");
        assert_eq!(abreger(1_200_000_000), "1,2 Md");
    }

    #[test]
    fn titres_reconnus() {
        assert_eq!(simplifier("Ridin\u{2019}"), simplifier("Ridin'"));
        let nom = simplifier("Give Me Everything (feat. Nayer)");
        assert_eq!(nom, simplifier("Give Me Everything"));
        assert_ne!(nom, simplifier("Give Me Everything (live)"));
        // Les versions d'un même titre s'additionnent ; un compte vide est ignoré.
        let versions = ["a", "b", "c"].map(|id| (id.to_string(), nom.clone()));
        let reponse = json!([
            { "recording_mbid": "a", "total_listen_count": 5000 },
            { "recording_mbid": "b", "total_listen_count": 80 },
            { "recording_mbid": "c", "total_listen_count": null },
        ]);
        assert_eq!(additionner(&versions, &reponse)[&nom], 5080);
    }

    #[test]
    fn artistes_similaires() {
        let reponse = json!({ "data": [
            { "name": "Un", "picture_medium": "https://x/images/artist/ab/250x250.jpg" },
            { "name": "Deux", "picture_medium": "https://x/images/artist//250x250.jpg" },
            { "name": "" },
        ]});
        let trouves = lire_similaires(&reponse);
        assert_eq!(trouves.len(), 2);
        assert!(trouves[0].image.is_some() && trouves[1].image.is_none());
        assert!(lire_similaires(&json!({ "error": {} })).is_empty());
    }

    /// Interroge vraiment tous les services : `cargo test -- --ignored vrais_services`
    #[test]
    #[ignore]
    fn vrais_services() {
        let debut = Instant::now();
        let infos = chercher("58wXmynHaAWI5hwlPZP3qL", "Booba", |proches| {
            let noms: Vec<_> = proches.iter().map(|a| a.nom.as_str()).collect();
            println!("{noms:?} en {:.1} s", debut.elapsed().as_secs_f32());
            assert!(proches.len() >= 8 && proches.iter().any(|a| a.image.is_some()));
        });
        let bio = infos.bio.expect("biographie");
        println!(
            "fans {:?}, auditeurs {:?}, écoutes {:?}",
            infos.fans, infos.auditeurs, infos.ecoutes
        );
        assert!(infos.fans.unwrap() > 1_000_000 && bio.texte.contains("Booba"));
        assert!(infos.ecoutes.unwrap() > 100_000);
        for (artiste, titres) in [
            ("58wXmynHaAWI5hwlPZP3qL", ["Scarface", "Ridin'", "Validée"]),
            (
                "0TnOYISbd1XYRBk9myaseg",
                [
                    "Give Me Everything (feat. Nayer)",
                    "Timber (feat. Ke$ha)",
                    "Hotel Room Service",
                ],
            ),
        ] {
            let titres = titres.map(|t| (t.to_string(), t.to_string()));
            let debut = Instant::now();
            let comptes = ecoutes_titres(artiste, &titres);
            println!("{comptes:?} en {:.1} s", debut.elapsed().as_secs_f32());
            assert_eq!(comptes.len(), 3);
        }
    }
}
