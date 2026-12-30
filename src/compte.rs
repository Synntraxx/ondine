//! Bibliothèque Spotify (Web API) : connexion, playlists, titres aimés, recherche.
//!
//! Un thread fait les requêtes une par une ; l'interface lit `Donnees` et envoie des `Demande`.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::infos::{self, Infos};
use crate::soloist::{Artiste, Client, Morceau, noms};
use crate::{Icone, notifs, stockage};

const API: &str = "https://api.spotify.com/v1";
const JETON: &str = "https://accounts.spotify.com/api/token";
/// À déclarer à l'identique dans le tableau de bord Spotify.
pub const RETOUR: &str = "http://127.0.0.1:8898/callback";
const DROITS: &str = "user-library-read user-library-modify playlist-read-private \
     playlist-read-collaborative user-read-playback-state user-modify-playback-state \
     playlist-modify-private playlist-modify-public user-follow-read user-follow-modify";
const PAR_PAGE: usize = 50;

/// D'où vient une liste de morceaux.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Aimes,
    Playlist(String),
    Album(String),
}

/// Une playlist ou un album.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    pub id: String,
    pub uri: String,
    pub nom: String,
    pub detail: String,
    pub image: Option<String>,
    /// Pour une playlist : identifiant de son propriétaire, et si d'autres peuvent la modifier.
    pub proprietaire: String,
    pub collaborative: bool,
    /// Pour une playlist : change à chaque modification de son contenu.
    pub version: String,
    /// Pour un album : est-ce un single ?
    pub single: bool,
    pub liens_artistes: Vec<Artiste>,
}

impl Collection {
    /// Un artiste dont on ne connaît encore que le nom et l'URI.
    pub fn artiste(artiste: &Artiste) -> Option<Self> {
        Some(Self {
            id: artiste.uri.strip_prefix("spotify:artist:")?.to_string(),
            uri: artiste.uri.clone(),
            nom: artiste.nom.clone(),
            ..Self::default()
        })
    }
}

/// Contenu de la page d'un artiste.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FicheArtiste {
    pub chargement: bool,
    pub erreur: Option<String>,
    pub image: Option<String>,
    pub morceaux: Vec<Morceau>,
    pub albums: Vec<Collection>,
    /// Pourquoi la discographie manque, ou n'est pas entière.
    pub erreur_albums: Option<String>,
}

/// Une liste de morceaux, chargée page par page.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Liste {
    pub morceaux: Vec<Morceau>,
    pub total: Option<usize>,
    pub chargement: bool,
    pub erreur: Option<String>,
    /// Position côté Spotify : elle compte aussi les entrées illisibles, qu'on n'affiche pas.
    decalage: usize,
}

impl Liste {
    pub fn complete(&self) -> bool {
        self.total.is_some_and(|total| self.decalage >= total)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Recherche {
    pub texte: String,
    pub chargement: bool,
    pub erreur: Option<String>,
    pub morceaux: Vec<Morceau>,
    pub artistes: Vec<Collection>,
    pub albums: Vec<Collection>,
    pub playlists: Vec<Collection>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Connexion {
    #[default]
    Deconnecte,
    EnCours,
    Connecte,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profil {
    pub id: String,
    pub nom: String,
    pub image: Option<String>,
}

#[derive(Default)]
pub struct Donnees {
    pub profil: Option<Profil>,
    /// Faux tant que les playlists et albums n'ont pas fini de charger.
    pub bibliotheque_prete: bool,
    pub connexion: Connexion,
    pub client_id: String,
    pub playlists: Vec<Collection>,
    /// URI des playlists déjà jouées, la dernière en premier.
    recentes: Vec<String>,
    pub albums: Vec<Collection>,
    pub listes: HashMap<Source, Liste>,
    /// Pour chaque URI connue : est-elle dans la bibliothèque ?
    pub aimes: HashMap<String, bool>,
    pub recherche: Recherche,
    pub artistes: HashMap<String, FicheArtiste>,
    /// Biographies et écoutes, par identifiant d'artiste.
    pub infos: HashMap<String, Infos>,
    /// Écoutes des titres déjà comptés, par URI.
    pub ecoutes: HashMap<String, u64>,
    /// Faux si la connexion date d'avant l'ajout des droits sur les playlists.
    pub peut_modifier: bool,
    pub erreur: Option<String>,
    /// Ce qui passe sur un autre appareil du compte.
    pub ailleurs: Option<Ailleurs>,
    /// Quand redemander à Spotify où ça joue. Vide tant qu'une réponse est attendue.
    pub prochain_ailleurs: Option<Instant>,
    pub appareils: Appareils,
    /// Artiste retrouvé par son nom ; vrai s'il faut le lire plutôt qu'ouvrir sa page.
    pub trouve: Option<(Collection, bool)>,
}

/// Un appareil du compte Spotify, sur lequel on peut envoyer la musique.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Appareil {
    pub id: String,
    pub nom: String,
    /// « Téléphone », « Télé »…
    pub genre: &'static str,
    pub mobile: bool,
    /// La musique est sur celui-là, même en pause.
    pub actif: bool,
    /// Spotify interdit de le commander d'ailleurs.
    pub bloque: bool,
}

#[derive(Default)]
pub struct Appareils {
    pub liste: Vec<Appareil>,
    pub chargement: bool,
    pub erreur: Option<String>,
    /// Identifiant de celui vers lequel la musique est en route.
    pub vers: Option<String>,
    lus: Option<Instant>,
}

/// Une lecture sur un autre appareil : le téléphone, la télé…
#[derive(Clone, Debug, PartialEq)]
pub struct Ailleurs {
    pub appareil: String,
    /// Un téléphone ou une tablette.
    pub mobile: bool,
    /// « Titre · Artistes »
    pub titre: String,
}

impl Donnees {
    /// Spotify ne laisse modifier que ses propres playlists et les collaboratives.
    pub fn modifiable(&self, playlist: &Collection) -> bool {
        playlist.collaborative || self.a_moi(playlist)
    }

    /// Créée par l'utilisateur, et pas seulement ajoutée à sa bibliothèque ?
    pub fn a_moi(&self, playlist: &Collection) -> bool {
        self.profil
            .as_ref()
            .is_some_and(|p| !p.id.is_empty() && p.id == playlist.proprietaire)
    }

    /// Est-elle dans la colonne de gauche ?
    pub fn suivie(&self, playlist: &Collection) -> bool {
        self.playlists.iter().any(|p| p.id == playlist.id)
    }

    /// Les dernières playlists jouées d'abord, puis l'ordre de Spotify.
    fn ranger(&mut self, playlists: Vec<Collection>) {
        self.playlists = playlists;
        let recentes = &self.recentes;
        self.playlists.sort_by_key(|p| {
            let rang = recentes.iter().position(|uri| *uri == p.uri);
            rang.unwrap_or(usize::MAX)
        });
    }

    /// Titres aimés connus (`aimes` contient aussi des albums et des artistes).
    pub fn titres_aimes(&self) -> HashSet<String> {
        let autre = ["spotify:album:", "spotify:artist:", "spotify:playlist:"];
        self.aimes
            .iter()
            .filter(|(uri, aime)| **aime && !autre.iter().any(|a| uri.starts_with(a)))
            .map(|(uri, _)| uri.clone())
            .collect()
    }

    /// Change l'état « aimé » partout où l'élément apparaît.
    fn marquer(&mut self, objet: &Objet, aime: bool) {
        self.aimes.insert(objet.uri().to_string(), aime);
        match objet {
            Objet::Morceau(morceau) => {
                let Some(liste) = self.listes.get_mut(&Source::Aimes) else {
                    return;
                };
                let avant = liste.morceaux.len();
                liste.morceaux.retain(|m| m.uri != morceau.uri);
                let retires = avant - liste.morceaux.len();
                liste.decalage = liste.decalage.saturating_sub(retires);
                if let Some(total) = &mut liste.total {
                    *total = total.saturating_sub(retires);
                    if aime {
                        *total += 1;
                        liste.decalage += 1;
                        let ajoute = stockage::aujourdhui();
                        let morceau = morceau.clone();
                        liste.morceaux.insert(0, Morceau { ajoute, ..morceau });
                    }
                }
            }
            Objet::Artiste(_) => {}
            Objet::Album(album) => {
                self.albums.retain(|a| a.uri != album.uri);
                if aime {
                    self.albums.insert(0, album.clone());
                }
            }
        }
    }
}

/// Ce qu'on peut ajouter à la bibliothèque.
#[derive(Clone, Debug)]
pub enum Objet {
    Morceau(Morceau),
    Album(Collection),
    Artiste(Collection),
}

impl Objet {
    fn uri(&self) -> &str {
        match self {
            Objet::Morceau(m) => &m.uri,
            Objet::Album(c) | Objet::Artiste(c) => &c.uri,
        }
    }
}

enum Demande {
    Connecter(String),
    Deconnecter,
    Actualiser,
    Charger(Source),
    ChargerArtiste(Collection),
    /// Ajoute à une playlist existante, ou à une nouvelle si `playlist` est vide.
    Ajouter {
        playlist: Option<Collection>,
        morceau: Morceau,
    },
    Retirer {
        playlist: Collection,
        morceau: Morceau,
    },
    /// La playlist, et sa place dans la liste pour l'y remettre si Spotify refuse.
    Supprimer(Collection, usize),
    Chercher(String),
    Aimer(Objet, bool),
    Verifier(Vec<String>),
    /// Lit la page des titres aimés qui commence ici.
    LireAimes(usize),
    /// Sur quel appareil ça joue ? Avec le nom du nôtre.
    Ailleurs(String),
    ListerAppareils,
    /// Envoie la musique sur un appareil. Avec le nom du nôtre, et s'il faut la lancer.
    ChangerAppareil(Appareil, String, bool),
    /// Un artiste dont on n'a que le nom ; vrai pour le lire.
    TrouverArtiste(String, bool),
    Lire {
        corps: Value,
        /// Morceau à lancer directement par Soloist si la Web API refuse.
        secours: String,
        appareil: String,
    },
}

/// Playlists et albums, gardés d'un lancement à l'autre.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Bibliotheque {
    date: u64,
    profil: Option<Profil>,
    playlists: Vec<Collection>,
    albums: Vec<Collection>,
}

/// URI des titres aimés, gardées d'un lancement à l'autre.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct AimesGardes {
    total: usize,
    uris: HashSet<String>,
}

/// Contenu d'une playlist ou d'un album, valable tant que la version est la même.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct ListeGardee {
    version: String,
    /// Faux dans les fichiers d'avant les dates d'ajout : la playlist est alors relue.
    dates: bool,
    liste: Liste,
}

/// Côté interface.
pub struct Compte {
    pub donnees: Arc<Mutex<Donnees>>,
    demandes: Sender<Demande>,
    annuler: Arc<AtomicBool>,
    rafraichir: Arc<dyn Fn() + Send + Sync>,
}

impl Compte {
    pub fn demarrer(soloist: Client, rafraichir: impl Fn() + Send + Sync + 'static) -> Self {
        let rafraichir: Arc<dyn Fn() + Send + Sync> = Arc::new(rafraichir);
        let donnees = Arc::new(Mutex::new(Donnees {
            recentes: stockage::lire("recentes").unwrap_or_default(),
            ..Donnees::default()
        }));
        let annuler = Arc::new(AtomicBool::new(false));
        let (demandes, reception) = mpsc::channel();
        let mut ouvrier = Ouvrier {
            donnees: donnees.clone(),
            annuler: annuler.clone(),
            soloist,
            rafraichir: rafraichir.clone(),
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .into(),
            client_id: String::new(),
            acces: String::new(),
            expiration: Instant::now(),
            renouvellement: String::new(),
            appareil: None,
            date_bibliotheque: 0,
            relance: demandes.clone(),
            blocages: stockage::lire("blocages").unwrap_or_default(),
            aimes_vus: HashSet::new(),
            total_aimes: 0,
        };
        thread::spawn(move || ouvrier.travailler(reception));
        Self {
            donnees,
            demandes,
            annuler,
            rafraichir,
        }
    }

    pub fn artiste_demo() -> Collection {
        Collection {
            id: "demo".into(),
            uri: "spotify:artist:demo".into(),
            nom: "Artiste fictif".into(),
            image: std::env::var("ONDINE_POCHETTE").ok(),
            detail: "Artiste".into(),
            ..Collection::default()
        }
    }

    pub fn demo() -> Self {
        let collection = |genre: &str, n: usize| Collection {
            id: format!("{genre}{n}"),
            uri: format!("demo:{genre}:{n}"),
            nom: format!("{genre} fictif {n}"),
            detail: format!("{} titres", n * 12),
            image: None,
            proprietaire: "moi".into(),
            ..Collection::default()
        };
        let morceaux: Vec<Morceau> = (1..=40)
            .map(|n| Morceau {
                uri: format!("demo:aime:{n}"),
                titre: format!("Titre aimé {n}"),
                artistes: format!("Artiste {}", n % 7 + 1),
                album: format!("Album fictif {}", n % 5 + 1),
                duree_ms: 180_000 + n * 1_700,
                ajoute: stockage::date_du_jour(
                    (stockage::maintenant() / 86_400 - (n - 1) * n) as i64,
                ),
                liens_artistes: vec![Artiste {
                    nom: format!("Artiste {}", n % 7 + 1),
                    uri: "spotify:artist:demo".into(),
                }],
                ..Morceau::default()
            })
            .collect();
        let squelettes = std::env::args().any(|a| a == "--squelettes");
        let ailleurs = std::env::args().any(|a| a == "--ailleurs");
        let appareil = |nom: &str, genre, mobile, actif| Appareil {
            id: nom.into(),
            nom: nom.into(),
            genre,
            mobile,
            actif,
            bloque: false,
        };
        let donnees = Donnees {
            connexion: Connexion::Connecte,
            appareils: Appareils {
                liste: vec![
                    appareil("iPhone", "Téléphone", true, ailleurs),
                    // La démo n'a pas de nom dans Spotify.
                    appareil("", "Ordinateur", false, !ailleurs),
                    appareil("Télé du salon", "Télé", false, false),
                    Appareil {
                        bloque: true,
                        ..appareil("Enceinte de la cuisine", "Enceinte", false, false)
                    },
                ],
                ..Appareils::default()
            },
            peut_modifier: true,
            // --demo --ailleurs : comme si le téléphone jouait.
            ailleurs: ailleurs.then(|| Ailleurs {
                appareil: "iPhone".into(),
                mobile: true,
                titre: "Morceau d'essai · Artiste Un".into(),
            }),
            profil: Some(Profil {
                id: "moi".into(),
                nom: "Profil fictif".into(),
                image: None,
            }),
            // --demo --squelettes : montre l'affichage pendant le chargement.
            bibliotheque_prete: !squelettes,
            playlists: (1..=if squelettes { 0 } else { 9 })
                .map(|n| collection("Playlist", n))
                .collect(),
            albums: (1..=7).map(|n| collection("Album", n)).collect(),
            ecoutes: (1..=10)
                .map(|n| (format!("demo:aime:{n}"), n * 43_100))
                .collect(),
            infos: HashMap::from([(
                "demo".to_string(),
                Infos {
                    fans: Some(892_200),
                    auditeurs: Some(1_240_000),
                    ecoutes: Some(48_600_000),
                    similaires: (!squelettes).then(|| {
                        (1..=12)
                            .map(|n| Collection {
                                nom: format!("Artiste proche {n}"),
                                image: std::env::var("ONDINE_POCHETTE").ok(),
                                detail: "Artiste".into(),
                                ..Collection::default()
                            })
                            .collect()
                    }),
                    bio: Some(infos::Bio {
                        texte: "Texte fictif qui raconte la carrière de l'artiste. ".repeat(12),
                        source: "Wikipédia (CC BY-SA)",
                        lien: "https://fr.wikipedia.org".into(),
                    }),
                    ..Infos::default()
                },
            )]),
            artistes: HashMap::from([(
                "demo".to_string(),
                FicheArtiste {
                    morceaux: morceaux[..10].to_vec(),
                    albums: (1..=12).map(|n| collection("Album", n)).collect(),
                    ..FicheArtiste::default()
                },
            )]),
            aimes: morceaux.iter().map(|m| (m.uri.clone(), true)).collect(),
            listes: HashMap::from([(
                Source::Aimes,
                Liste {
                    total: Some(morceaux.len()),
                    decalage: morceaux.len(),
                    morceaux,
                    ..Liste::default()
                },
            )]),
            ..Donnees::default()
        };
        Self {
            donnees: Arc::new(Mutex::new(donnees)),
            demandes: mpsc::channel().0,
            annuler: Arc::default(),
            rafraichir: Arc::new(|| {}),
        }
    }

    fn demander(&self, demande: Demande) {
        // Échoue seulement en mode démo, où aucun thread n'écoute.
        let _ = self.demandes.send(demande);
    }

    pub fn connecter(&self, client_id: &str) {
        self.annuler.store(false, Ordering::Relaxed);
        self.demander(Demande::Connecter(client_id.trim().to_string()));
    }

    pub fn annuler_connexion(&self) {
        self.annuler.store(true, Ordering::Relaxed);
    }

    pub fn deconnecter(&self) {
        self.demander(Demande::Deconnecter);
    }

    /// Demande où ça joue. La réponse arrive dans `ailleurs`.
    pub fn voir_ailleurs(&self, donnees: &mut Donnees, appareil: &str) {
        donnees.prochain_ailleurs = None;
        self.demander(Demande::Ailleurs(appareil.to_string()));
    }

    /// Relit les appareils du compte, sauf si on vient de le faire : Spotify compte les demandes.
    pub fn voir_appareils(&self) {
        {
            let mut donnees = self.donnees.lock().unwrap();
            let connecte = donnees.connexion == Connexion::Connecte;
            let appareils = &mut donnees.appareils;
            let frais = |lus: Instant| lus.elapsed() < Duration::from_secs(3);
            if !connecte || appareils.chargement || appareils.lus.is_some_and(frais) {
                return;
            }
            appareils.chargement = true;
        }
        if self.demandes.send(Demande::ListerAppareils).is_err() {
            self.donnees.lock().unwrap().appareils.chargement = false;
        }
    }

    /// Envoie la musique sur un autre appareil, ou la ramène ici. `nous` : notre nom.
    pub fn changer_appareil(&self, appareil: Appareil, nous: &str, jouer: bool) {
        let id = appareil.id.clone();
        {
            let appareils = &mut self.donnees.lock().unwrap().appareils;
            if appareils.vers.is_some() {
                return;
            }
            appareils.vers = Some(id.clone());
            appareils.erreur = None;
        }
        let demande = Demande::ChangerAppareil(appareil, nous.to_string(), jouer);
        if self.demandes.send(demande).is_err() {
            // En démo, tout réussit.
            self.donnees.lock().unwrap().appareils.arrive(&id);
        }
    }

    /// Cherche sur Spotify un artiste dont on n'a que le nom. La réponse arrive dans `trouve`.
    pub fn trouver_artiste(&self, nom: &str, lire: bool) {
        self.demander(Demande::TrouverArtiste(nom.to_string(), lire));
    }

    pub fn actualiser(&self) {
        self.demander(Demande::Actualiser);
    }

    /// Charge la suite d'une liste, sauf si c'est déjà en cours, fini ou en erreur.
    pub fn charger(&self, source: &Source) {
        {
            let mut donnees = self.donnees.lock().unwrap();
            let liste = donnees.listes.entry(source.clone()).or_default();
            if liste.chargement || liste.complete() || liste.erreur.is_some() {
                return;
            }
            liste.chargement = true;
        }
        self.demander(Demande::Charger(source.clone()));
    }

    pub fn reessayer(&self, source: &Source) {
        if let Some(liste) = self.donnees.lock().unwrap().listes.get_mut(source) {
            liste.erreur = None;
        }
        self.charger(source);
    }

    pub fn chercher(&self, texte: &str) {
        self.donnees.lock().unwrap().recherche = Recherche {
            texte: texte.to_string(),
            chargement: true,
            ..Recherche::default()
        };
        self.demander(Demande::Chercher(texte.to_string()));
    }

    /// Le cœur change tout de suite ; il revient en arrière si Spotify refuse.
    pub fn aimer(&self, objet: Objet, aime: bool) {
        self.donnees.lock().unwrap().marquer(&objet, aime);
        self.demander(Demande::Aimer(objet, aime));
    }

    /// Biographie et écoutes, demandées à d'autres services que Spotify.
    pub fn charger_infos(&self, artiste: &Collection) {
        {
            let mut donnees = self.donnees.lock().unwrap();
            if donnees.infos.contains_key(&artiste.id) {
                return;
            }
            let attente = Infos {
                chargement: true,
                ..Infos::default()
            };
            donnees.infos.insert(artiste.id.clone(), attente);
        }
        let (donnees, rafraichir) = (self.donnees.clone(), self.rafraichir.clone());
        let (id, nom) = (artiste.id.clone(), artiste.nom.clone());
        thread::spawn(move || {
            let infos = infos::chercher(&id, &nom, |similaires| {
                if let Some(infos) = donnees.lock().unwrap().infos.get_mut(&id) {
                    infos.similaires = Some(similaires);
                }
                rafraichir();
            });
            donnees.lock().unwrap().infos.insert(id, infos);
            rafraichir();
        });
    }

    pub fn charger_artiste(&self, artiste: &Collection) {
        {
            let mut donnees = self.donnees.lock().unwrap();
            let fiche = donnees.artistes.entry(artiste.id.clone()).or_default();
            // Sans discographie, on réessaie : le blocage de Spotify est peut-être fini.
            let deja_la = !fiche.albums.is_empty()
                || (!fiche.morceaux.is_empty() && fiche.erreur_albums.is_none());
            if fiche.chargement || deja_la {
                return;
            }
            fiche.chargement = true;
            fiche.erreur = None;
        }
        self.demander(Demande::ChargerArtiste(artiste.clone()));
    }

    pub fn ajouter(&self, playlist: Option<Collection>, morceau: Morceau) {
        self.demander(Demande::Ajouter { playlist, morceau });
    }

    pub fn retirer(&self, playlist: Collection, morceau: Morceau) {
        self.demander(Demande::Retirer { playlist, morceau });
    }

    /// La playlist disparaît tout de suite ; elle revient si Spotify refuse.
    pub fn supprimer(&self, playlist: Collection) {
        let place = {
            let mut donnees = self.donnees.lock().unwrap();
            let Some(place) = donnees.playlists.iter().position(|p| p.id == playlist.id) else {
                return;
            };
            donnees.playlists.remove(place);
            place
        };
        self.demander(Demande::Supprimer(playlist, place));
    }

    /// Lance une playlist, un album ou un artiste depuis le début.
    pub fn lire_tout(&self, contexte: &str, appareil: &str) {
        self.demander(Demande::Lire {
            corps: json!({ "context_uri": contexte }),
            secours: contexte.to_string(),
            appareil: appareil.to_string(),
        });
    }

    /// Remonte une playlist en haut des listes.
    pub fn playlist_jouee(&self, uri: &str) {
        let mut donnees = self.donnees.lock().unwrap();
        if donnees
            .recentes
            .first()
            .is_some_and(|premiere| premiere == uri)
        {
            return;
        }
        donnees.recentes.retain(|autre| autre != uri);
        donnees.recentes.insert(0, uri.to_string());
        donnees.recentes.truncate(200);
        let playlists = std::mem::take(&mut donnees.playlists);
        donnees.ranger(playlists);
        stockage::ecrire("recentes", &donnees.recentes);
    }

    pub fn verifier(&self, uri: &str) {
        self.demander(Demande::Verifier(vec![uri.to_string()]));
    }

    /// Lance une playlist ou un album à partir d'un morceau : la suite s'enchaîne.
    pub fn lire_contexte(&self, contexte: &str, depart: &str, appareil: &str) {
        self.demander(Demande::Lire {
            corps: json!({ "context_uri": contexte, "offset": { "uri": depart } }),
            secours: depart.to_string(),
            appareil: appareil.to_string(),
        });
    }

    /// Lance une suite de morceaux.
    pub fn lire_morceaux(&self, uris: Vec<String>, appareil: &str) {
        let Some(premier) = uris.first().cloned() else {
            return;
        };
        self.demander(Demande::Lire {
            corps: json!({ "uris": uris }),
            secours: premier,
            appareil: appareil.to_string(),
        });
    }
}

type Resultat<T> = Result<T, String>;

struct Ouvrier {
    donnees: Arc<Mutex<Donnees>>,
    annuler: Arc<AtomicBool>,
    soloist: Client,
    rafraichir: Arc<dyn Fn() + Send + Sync>,
    agent: ureq::Agent,
    client_id: String,
    acces: String,
    expiration: Instant,
    renouvellement: String,
    /// Dernier appareil trouvé : (nom, identifiant).
    appareil: Option<(String, String)>,
    /// Dernière lecture des playlists et albums, en secondes depuis 1970.
    date_bibliotheque: u64,
    /// Pour se redonner du travail, étape par étape.
    relance: Sender<Demande>,
    /// Pour chaque famille de demandes que Spotify limite : date de fin.
    blocages: HashMap<String, u64>,
    /// Titres aimés rencontrés pendant la lecture en cours, et leur nombre la dernière fois.
    aimes_vus: HashSet<String>,
    total_aimes: usize,
}

impl Ouvrier {
    fn modifier(&self, action: impl FnOnce(&mut Donnees)) {
        action(&mut self.donnees.lock().unwrap());
        (self.rafraichir)();
    }

    fn travailler(&mut self, demandes: Receiver<Demande>) {
        self.client_id = lire_secret("client_id").unwrap_or_default();
        self.renouvellement = lire_secret("renouvellement").unwrap_or_default();
        let id = self.client_id.clone();
        self.modifier(|d| d.client_id = id);
        self.relire_bibliotheque();
        if !self.client_id.is_empty() && !self.renouvellement.is_empty() {
            self.modifier(|d| d.connexion = Connexion::EnCours);
            let resultat = self.renouveler();
            self.terminer_connexion(resultat);
        }

        for demande in demandes {
            match demande {
                Demande::Connecter(client_id) => {
                    self.client_id = client_id;
                    self.modifier(|d| {
                        d.connexion = Connexion::EnCours;
                        d.erreur = None;
                    });
                    // Peut-être un autre compte : on ne garde rien de l'ancien.
                    let resultat = self.autoriser();
                    if resultat.is_ok() {
                        stockage::oublier_compte();
                        self.date_bibliotheque = 0;
                    }
                    self.terminer_connexion(resultat);
                }
                Demande::Deconnecter => {
                    self.oublier_jetons();
                    stockage::oublier_compte();
                    self.date_bibliotheque = 0;
                    let client_id = self.client_id.clone();
                    self.modifier(|d| {
                        *d = Donnees {
                            client_id,
                            ..Donnees::default()
                        }
                    });
                }
                Demande::Actualiser => {
                    self.modifier(|d| {
                        d.listes.clear();
                        d.erreur = None;
                    });
                    self.date_bibliotheque = 0;
                    self.total_aimes = 0;
                    self.charger_bibliotheque();
                }
                Demande::Charger(source) => self.charger_liste(source),
                Demande::ChargerArtiste(artiste) => self.charger_artiste(&artiste),
                Demande::Ajouter { playlist, morceau } => {
                    let resultat = self.ajouter(playlist, &morceau);
                    self.annoncer(resultat);
                }
                Demande::Retirer { playlist, morceau } => {
                    let chemin = format!("/playlists/{}/items", playlist.id);
                    let corps = json!({ "items": [{ "uri": morceau.uri }] });
                    let resultat = self.api("DELETE", &chemin, Some(&corps)).map(|_| {
                        self.playlist_modifiee(&playlist.id);
                        (format!("Retiré de {}", playlist.nom), morceau.titre)
                    });
                    self.annoncer(resultat);
                }
                Demande::Supprimer(playlist, place) => self.supprimer(playlist, place),
                Demande::Chercher(texte) => self.chercher(texte),
                Demande::Aimer(objet, aime) => {
                    let methode = if aime { "PUT" } else { "DELETE" };
                    let chemin = format!("/me/library?uris={}", encoder(objet.uri()));
                    match self.api(methode, &chemin, None) {
                        Err(erreur) => self.modifier(|d| {
                            d.marquer(&objet, !aime);
                            d.erreur = Some(format!("Le j'aime n'a pas été enregistré : {erreur}"));
                        }),
                        Ok(_) => self.retenir_aime(&objet, aime),
                    }
                }
                Demande::Verifier(uris) => self.verifier(uris),
                Demande::LireAimes(decalage) => self.lire_aimes(decalage),
                Demande::Ailleurs(nous) => self.voir_ailleurs(&nous),
                Demande::ListerAppareils => self.lister_appareils(),
                Demande::ChangerAppareil(appareil, nous, jouer) => {
                    self.changer_appareil(&appareil, &nous, jouer);
                }
                Demande::TrouverArtiste(nom, lire) => self.trouver_artiste(&nom, lire),
                Demande::Lire {
                    corps,
                    secours,
                    appareil,
                } => {
                    if self.lire(&corps, &appareil).is_err() {
                        self.appareil = None;
                        self.soloist.jouer(&secours);
                    }
                }
            }
        }
    }

    // --- Connexion ---

    fn terminer_connexion(&mut self, resultat: Resultat<()>) {
        match resultat {
            Ok(()) => {
                self.modifier(|d| {
                    d.connexion = Connexion::Connecte;
                    d.erreur = None;
                    d.prochain_ailleurs = Some(Instant::now());
                });
                self.charger_bibliotheque();
            }
            Err(erreur) => {
                // Si on était déjà connecté, l'ancienne connexion reste valable.
                let connexion = if self.renouvellement.is_empty() {
                    Connexion::Deconnecte
                } else {
                    Connexion::Connecte
                };
                self.modifier(|d| {
                    d.connexion = connexion;
                    d.erreur = Some(erreur);
                });
            }
        }
    }

    /// Connexion dans le navigateur (OAuth avec PKCE) : pas de mot de passe ni de secret ici.
    fn autoriser(&mut self) -> Resultat<()> {
        let ecoute = TcpListener::bind("127.0.0.1:8898")
            .map_err(|e| format!("le port 8898 est déjà utilisé ({e})"))?;
        ecoute.set_nonblocking(true).map_err(|e| e.to_string())?;

        let preuve = aleatoire()?;
        let etat = aleatoire()?;
        let adresse = Url::parse_with_params(
            "https://accounts.spotify.com/authorize",
            [
                ("client_id", self.client_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", RETOUR),
                ("scope", DROITS),
                ("state", &etat),
                ("code_challenge_method", "S256"),
                ("code_challenge", &empreinte(&preuve)),
            ],
        )
        .map_err(|e| e.to_string())?;
        webbrowser::open(adresse.as_str())
            .map_err(|e| format!("impossible d'ouvrir le navigateur ({e})"))?;

        let limite = Instant::now() + Duration::from_secs(300);
        let code = loop {
            if self.annuler.load(Ordering::Relaxed) {
                return Err("connexion annulée".into());
            }
            if Instant::now() > limite {
                return Err("la connexion a pris trop de temps, réessaie".into());
            }
            match ecoute.accept() {
                Ok((flux, _)) => {
                    if let Some(resultat) = recevoir_code(flux, &etat) {
                        break resultat?;
                    }
                }
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        };

        let client_id = self.client_id.clone();
        self.demander_jeton(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", RETOUR),
            ("client_id", &client_id),
            ("code_verifier", &preuve),
        ])?;
        ecrire_secret("client_id", &client_id)
    }

    fn renouveler(&mut self) -> Resultat<()> {
        // Une autre fenêtre d'Ondine a pu le renouveler : le plus récent est celui enregistré.
        if let Some(jeton) = lire_secret("renouvellement") {
            self.renouvellement = jeton;
        }
        let (jeton, client_id) = (self.renouvellement.clone(), self.client_id.clone());
        self.demander_jeton(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &jeton),
            ("client_id", &client_id),
        ])
    }

    fn demander_jeton(&mut self, champs: &[(&str, &str)]) -> Resultat<()> {
        let mut reponse = self
            .agent
            .post(JETON)
            .send_form(champs.iter().copied())
            .map_err(|e| format!("Spotify est injoignable ({e})"))?;
        let texte = reponse.body_mut().read_to_string().unwrap_or_default();
        let corps: Value = serde_json::from_str(&texte).unwrap_or_default();

        let Some(acces) = corps["access_token"].as_str() else {
            return Err(match corps["error"].as_str() {
                Some("invalid_grant") => {
                    // Autorisation expirée (180 jours) ou retirée.
                    self.oublier_jetons();
                    "la connexion a expiré, reconnecte-toi".into()
                }
                Some("invalid_client") => "l'identifiant client est incorrect".into(),
                _ => format!("connexion refusée (code {})", reponse.status().as_u16()),
            });
        };
        self.acces = acces.to_string();
        if let Some(droits) = corps["scope"].as_str() {
            let peut_modifier = ["playlist-modify-private", "user-follow-modify"]
                .iter()
                .all(|droit| droits.split(' ').any(|d| d == *droit));
            self.modifier(|d| d.peut_modifier = peut_modifier);
        }
        let duree = corps["expires_in"].as_u64().unwrap_or(3600);
        self.expiration = Instant::now() + Duration::from_secs(duree.saturating_sub(60));
        // Spotify ne renvoie pas toujours un nouveau jeton : dans ce cas l'ancien reste valable.
        if let Some(nouveau) = corps["refresh_token"].as_str() {
            self.renouvellement = nouveau.to_string();
            ecrire_secret("renouvellement", nouveau)?;
        }
        Ok(())
    }

    fn oublier_jetons(&mut self) {
        self.acces.clear();
        self.renouvellement.clear();
        if let Ok(entree) = keyring::Entry::new(service(), "renouvellement") {
            let _ = entree.delete_credential();
        }
    }

    // --- Requêtes ---

    fn api(&mut self, methode: &str, chemin: &str, corps: Option<&Value>) -> Resultat<Value> {
        let adresse = format!("{API}{chemin}");
        let famille = famille(chemin);
        // Spotify demande de ne rien envoyer avant la fin du blocage.
        let fin = self.blocages.get(&famille).copied().unwrap_or(0);
        if let Some(reste) = fin.checked_sub(stockage::maintenant()).filter(|r| *r > 0) {
            return Err(limite(reste));
        }
        let mut essais = 0;
        loop {
            essais += 1;
            if self.renouvellement.is_empty() {
                return Err("compte non connecté".into());
            }
            if Instant::now() >= self.expiration
                && let Err(erreur) = self.renouveler()
            {
                if self.renouvellement.is_empty() {
                    self.modifier(|d| d.connexion = Connexion::Deconnecte);
                }
                return Err(erreur);
            }

            let autorisation = format!("Bearer {}", self.acces);
            let envoi = match (methode, corps) {
                ("GET", _) => self
                    .agent
                    .get(&adresse)
                    .header("Authorization", &autorisation)
                    .call(),
                ("DELETE", None) => self
                    .agent
                    .delete(&adresse)
                    .header("Authorization", &autorisation)
                    .call(),
                ("DELETE", Some(corps)) => self
                    .agent
                    .delete(&adresse)
                    .header("Authorization", &autorisation)
                    .header("Content-Type", "application/json")
                    .force_send_body()
                    .send(corps.to_string()),
                (_, Some(corps)) => {
                    let requete = if methode == "POST" {
                        self.agent.post(&adresse)
                    } else {
                        self.agent.put(&adresse)
                    };
                    requete
                        .header("Authorization", &autorisation)
                        .header("Content-Type", "application/json")
                        .send(corps.to_string())
                }
                _ => self
                    .agent
                    .put(&adresse)
                    .header("Authorization", &autorisation)
                    .send_empty(),
            };
            let mut reponse = envoi.map_err(|e| format!("Spotify est injoignable ({e})"))?;
            let code = reponse.status().as_u16();
            let attente = reponse
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let texte = reponse.body_mut().read_to_string().unwrap_or_default();

            match code {
                200..=299 => return Ok(serde_json::from_str(&texte).unwrap_or(Value::Null)),
                401 if essais == 1 => self.expiration = Instant::now(),
                429 => {
                    let secondes = attente.unwrap_or(5);
                    let quota = texte.contains("QUOTA_EXCEEDED");
                    if quota || secondes > 10 || essais >= 3 {
                        let maintenant = stockage::maintenant();
                        self.blocages.retain(|_, fin| *fin > maintenant);
                        self.blocages.insert(famille, maintenant + secondes);
                        stockage::ecrire("blocages", &self.blocages);
                        return Err(limite(secondes));
                    }
                    thread::sleep(Duration::from_secs(secondes));
                }
                403 => return Err("Spotify refuse l'accès (403)".into()),
                404 => return Err("introuvable ou non partagé par Spotify (404)".into()),
                _ => return Err(format!("erreur Spotify {code}")),
            }
        }
    }

    /// Récupère toutes les pages d'une liste de playlists ou d'albums.
    fn tout_lire(
        &mut self,
        chemin: &str,
        lire: impl Fn(&Value) -> Option<Collection>,
    ) -> Resultat<Vec<Collection>> {
        let mut resultat = Vec::new();
        let mut decalage = 0;
        loop {
            let page = self.api(
                "GET",
                &format!("{chemin}?limit={PAR_PAGE}&offset={decalage}"),
                None,
            )?;
            let entrees = tableau(&page["items"]);
            resultat.extend(entrees.iter().filter_map(&lire));
            decalage += entrees.len();
            if entrees.is_empty() || decalage >= entier(&page["total"]) {
                return Ok(resultat);
            }
        }
    }

    /// Affiche tout de suite ce qu'on savait la dernière fois.
    fn relire_bibliotheque(&mut self) {
        if let Some(b) = stockage::lire::<Bibliotheque>("bibliotheque") {
            self.date_bibliotheque = b.date;
            self.modifier(|d| {
                d.aimes
                    .extend(b.albums.iter().map(|a| (a.uri.clone(), true)));
                d.profil = b.profil;
                d.albums = b.albums;
                d.ranger(b.playlists);
            });
        }
        if let Some(gardes) = stockage::lire::<AimesGardes>("aimes") {
            self.total_aimes = gardes.total;
            self.modifier(|d| {
                d.aimes
                    .extend(gardes.uris.into_iter().map(|uri| (uri, true)))
            });
        }
    }

    fn garder_bibliotheque(&self) {
        let donnees = self.donnees.lock().unwrap();
        stockage::ecrire(
            "bibliotheque",
            &Bibliotheque {
                date: self.date_bibliotheque,
                profil: donnees.profil.clone(),
                playlists: donnees.playlists.clone(),
                albums: donnees.albums.clone(),
            },
        );
    }

    fn charger_bibliotheque(&mut self) {
        /// En dessous de cet âge, on ne redemande pas : « Actualiser » le force.
        const FRAICHEUR: u64 = 30 * 60;
        let _ = self.relance.send(Demande::LireAimes(0));
        if stockage::maintenant().saturating_sub(self.date_bibliotheque) < FRAICHEUR {
            self.modifier(|d| d.bibliotheque_prete = true);
            return;
        }
        self.modifier(|d| d.bibliotheque_prete = false);
        if let Ok(moi) = self.api("GET", "/me", None) {
            self.modifier(|d| d.profil = lire_profil(&moi));
        }
        let mut complete = true;
        match self.tout_lire("/me/playlists", lire_playlist) {
            Ok(playlists) => self.modifier(|d| d.ranger(playlists)),
            Err(e) => {
                complete = false;
                // Avec les playlists de la dernière fois, inutile d'alarmer.
                self.modifier(|d| {
                    if d.playlists.is_empty() {
                        d.erreur = Some(format!("Playlists : {e}"));
                    }
                });
            }
        }
        match self.tout_lire("/me/albums", |entree| lire_album(&entree["album"])) {
            Ok(albums) => self.modifier(|d| {
                d.aimes.extend(albums.iter().map(|a| (a.uri.clone(), true)));
                d.albums = albums;
            }),
            Err(e) => {
                complete = false;
                self.modifier(|d| {
                    if d.albums.is_empty() {
                        d.erreur = Some(format!("Albums : {e}"));
                    }
                });
            }
        }
        if complete {
            self.date_bibliotheque = stockage::maintenant();
            self.garder_bibliotheque();
        }
        self.modifier(|d| d.bibliotheque_prete = true);
    }

    // --- Titres aimés ---

    /// Lit les titres aimés page par page, pour connaître tous les cœurs.
    ///
    /// Demander « ce titre est-il aimé ? » coûte un point par titre à Spotify ;
    /// une page de 50 n'en est qu'une demande. Si rien n'a changé, la première suffit.
    fn lire_aimes(&mut self, decalage: usize) {
        if decalage == 0 {
            self.aimes_vus.clear();
        }
        let chemin = format!("/me/tracks?limit={PAR_PAGE}&offset={decalage}");
        let Ok(page) = self.api("GET", &chemin, None) else {
            return;
        };
        let entrees = tableau(&page["items"]);
        let total = entier(&page["total"]);
        let uris: HashSet<String> = entrees
            .iter()
            .filter_map(|e| Some(e["track"]["uri"].as_str()?.to_string()))
            .collect();
        let connus = self.donnees.lock().unwrap().titres_aimes();
        if decalage == 0 && total == self.total_aimes && uris.is_subset(&connus) {
            return;
        }
        self.modifier(|d| d.aimes.extend(uris.iter().map(|uri| (uri.clone(), true))));
        self.aimes_vus.extend(uris);
        let suite = decalage + entrees.len();
        if !entrees.is_empty() && suite < total {
            // Sans se presser, et en laissant passer les demandes de l'utilisateur.
            thread::sleep(Duration::from_millis(150));
            let _ = self.relance.send(Demande::LireAimes(suite));
            return;
        }
        let vus = std::mem::take(&mut self.aimes_vus);
        self.modifier(|d| {
            for uri in connus.difference(&vus) {
                d.aimes.insert(uri.clone(), false);
            }
        });
        self.total_aimes = total;
        self.garder_aimes();
    }

    fn garder_aimes(&self) {
        let gardes = AimesGardes {
            total: self.total_aimes,
            uris: self.donnees.lock().unwrap().titres_aimes(),
        };
        stockage::ecrire("aimes", &gardes);
    }

    /// Spotify a accepté : on met à jour ce qui est gardé.
    fn retenir_aime(&mut self, objet: &Objet, aime: bool) {
        match objet {
            Objet::Morceau(morceau) => {
                if aime {
                    self.aimes_vus.insert(morceau.uri.clone());
                    self.total_aimes += 1;
                } else {
                    self.total_aimes = self.total_aimes.saturating_sub(1);
                }
                self.garder_aimes();
            }
            Objet::Album(_) => self.garder_bibliotheque(),
            Objet::Artiste(_) => {}
        }
    }

    // --- Playlists ---

    /// Dit ce qui vient d'être fait : (quoi, sur quoi).
    fn annoncer(&self, resultat: Resultat<(String, String)>) {
        self.modifier(|d| match resultat {
            Ok((quoi, sur)) => {
                notifs::dire(Icone::Coche(true), quoi, sur);
                d.erreur = None;
            }
            Err(erreur) => d.erreur = Some(format!("Playlist non modifiée : {erreur}")),
        });
    }

    fn ajouter(
        &mut self,
        playlist: Option<Collection>,
        morceau: &Morceau,
    ) -> Resultat<(String, String)> {
        let playlist = match playlist {
            Some(playlist) => playlist,
            None => {
                let corps = json!({ "name": morceau.titre, "public": false });
                let creee = self.api("POST", "/me/playlists", Some(&corps))?;
                lire_playlist(&creee).ok_or("réponse inattendue de Spotify")?
            }
        };
        let chemin = format!("/playlists/{}/items", playlist.id);
        self.api("POST", &chemin, Some(&json!({ "uris": [morceau.uri] })))?;
        self.playlist_modifiee(&playlist.id);
        Ok((format!("Ajouté à {}", playlist.nom), morceau.titre.clone()))
    }

    /// Spotify n'efface pas une playlist : il la retire de la bibliothèque.
    fn supprimer(&mut self, playlist: Collection, place: usize) {
        let chemin = format!("/me/library?uris={}", encoder(&playlist.uri));
        let resultat = self.api("DELETE", &chemin, None);
        self.modifier(|d| {
            if resultat.is_ok() {
                d.recentes.retain(|uri| *uri != playlist.uri);
                d.listes.remove(&Source::Playlist(playlist.id.clone()));
                stockage::ecrire("recentes", &d.recentes);
            } else if !d.suivie(&playlist) {
                let place = place.min(d.playlists.len());
                d.playlists.insert(place, playlist.clone());
            }
        });
        if resultat.is_ok() {
            self.garder_bibliotheque();
        }
        self.annoncer(resultat.map(|_| ("Playlist supprimée".into(), playlist.nom)));
    }

    /// Oublie le contenu connu d'une playlist, et relit la liste (nombre de titres, image…).
    fn playlist_modifiee(&mut self, id: &str) {
        self.modifier(|d| {
            d.listes.remove(&Source::Playlist(id.to_string()));
        });
        if let Ok(playlists) = self.tout_lire("/me/playlists", lire_playlist) {
            self.modifier(|d| d.ranger(playlists));
            self.garder_bibliotheque();
        }
    }

    // --- Artistes ---

    fn charger_artiste(&mut self, artiste: &Collection) {
        /// Une fiche d'artiste change peu : une semaine.
        const FRAICHEUR: u64 = 7 * 24 * 3600;
        /// Une discographie trouvée par la recherche est incomplète : une demi-journée.
        const PROVISOIRE: u64 = 12 * 3600;
        let nom = format!("artistes/{}", artiste.id);
        let gardee = stockage::lire::<(u64, FicheArtiste)>(&nom);
        let fiche = match gardee {
            Some((date, fiche)) if stockage::maintenant().saturating_sub(date) < FRAICHEUR => fiche,
            gardee => {
                let (fiche, complete) = self.lire_artiste(artiste);
                if complete {
                    let mut date = stockage::maintenant();
                    if fiche.erreur_albums.is_some() {
                        date -= FRAICHEUR - PROVISOIRE;
                    }
                    stockage::ecrire(&nom, &(date, &fiche));
                    fiche
                } else {
                    // Spotify limite ou ne répond pas : l'ancienne fiche vaut mieux que rien.
                    gardee.map_or(fiche, |(_, ancienne)| ancienne)
                }
            }
        };
        self.compter_ecoutes(&artiste.id, &fiche.morceaux);
        self.modifier(|d| {
            d.artistes.insert(artiste.id.clone(), fiche);
        });
    }

    /// Compte les écoutes à part : MusicBrainz est lent, il ne doit rien faire attendre.
    fn compter_ecoutes(&self, artiste: &str, morceaux: &[Morceau]) {
        let connues = self.donnees.lock().unwrap();
        let titres: Vec<(String, String)> = morceaux
            .iter()
            .filter(|m| !connues.ecoutes.contains_key(&m.uri))
            .map(|m| (m.uri.clone(), m.titre.clone()))
            .collect();
        drop(connues);
        if titres.is_empty() {
            return;
        }
        let (donnees, rafraichir) = (self.donnees.clone(), self.rafraichir.clone());
        let artiste = artiste.to_string();
        thread::spawn(move || {
            let comptes = infos::ecoutes_titres(&artiste, &titres);
            donnees.lock().unwrap().ecoutes.extend(comptes);
            rafraichir();
        });
    }

    /// La fiche, et vrai si rien ne manque. Chaque partie est affichée même si une autre échoue.
    fn lire_artiste(&mut self, artiste: &Collection) -> (FicheArtiste, bool) {
        let mut erreurs = Vec::new();
        let infos = self
            .api("GET", &format!("/artists/{}", artiste.id), None)
            .unwrap_or_else(|e| {
                erreurs.push(e);
                Value::Null
            });
        // Spotify réserve la liste des « titres populaires » aux entreprises :
        // on passe par la recherche, triée par pertinence.
        let nom = infos["name"]
            .as_str()
            .unwrap_or(&artiste.nom)
            .replace('"', "");
        let q = encoder(&format!("artist:\"{nom}\""));
        let trouves = self
            .api("GET", &format!("/search?type=track&limit=10&q={q}"), None)
            .unwrap_or_else(|e| {
                erreurs.push(e);
                Value::Null
            });
        let morceaux: Vec<Morceau> = tableau(&trouves["tracks"]["items"])
            .iter()
            .filter_map(lire_piste)
            .filter(|m| m.liens_artistes.iter().any(|a| a.uri == artiste.uri))
            .collect();

        let (albums, erreur_albums) = self.lire_discographie(artiste, &nom);
        let complete = erreurs.is_empty() && !(albums.is_empty() && erreur_albums.is_some());
        let vide = morceaux.is_empty() && albums.is_empty();
        let fiche = FicheArtiste {
            image: images(&infos["images"]).0,
            morceaux,
            albums,
            erreur: erreurs.into_iter().next().filter(|_| vide),
            erreur_albums,
            ..FicheArtiste::default()
        };
        (fiche, complete)
    }

    /// Albums et singles d'un artiste, avec l'erreur éventuelle.
    ///
    /// Spotify limite beaucoup la liste officielle. Quand elle est bloquée, la recherche
    /// en donne une bonne partie : elle est comptée à part.
    fn lire_discographie(
        &mut self,
        artiste: &Collection,
        nom: &str,
    ) -> (Vec<Collection>, Option<String>) {
        let mut albums: Vec<Collection> = Vec::new();
        let mut erreur = None;
        // Demandés à part : sinon les albums d'un artiste prolifique cachent ses singles.
        'liste: for groupe in ["album", "single"] {
            for page in 0..2 {
                let chemin = format!(
                    "/artists/{}/albums?include_groups={groupe}&limit=10&offset={}",
                    artiste.id,
                    page * 10
                );
                match self.api("GET", &chemin, None) {
                    Ok(reponse) => {
                        ajouter_albums(&mut albums, &reponse["items"], None);
                        if (page + 1) * 10 >= entier(&reponse["total"]) {
                            break;
                        }
                    }
                    Err(e) => {
                        erreur = Some(e);
                        break 'liste;
                    }
                }
            }
        }
        if erreur.is_none() {
            return (albums, None);
        }
        let q = encoder(&format!("artist:\"{nom}\""));
        for page in 0..3 {
            let chemin = format!("/search?type=album&limit=10&offset={}&q={q}", page * 10);
            let Ok(reponse) = self.api("GET", &chemin, None) else {
                break;
            };
            // La recherche mélange des artistes au nom proche : on ne garde que le bon.
            ajouter_albums(&mut albums, &reponse["albums"]["items"], Some(&artiste.uri));
            if (page + 1) * 10 >= entier(&reponse["albums"]["total"]) {
                break;
            }
        }
        // Les plus récents d'abord, comme dans la liste officielle.
        albums.sort_by(|a, b| b.detail.cmp(&a.detail));
        (albums, erreur)
    }

    fn charger_liste(&mut self, source: Source) {
        let decalage = self
            .donnees
            .lock()
            .unwrap()
            .listes
            .get(&source)
            .map_or(0, |l| l.decalage);
        // Une playlist qui n'a pas changé, ou un album : le contenu gardé suffit.
        let garde = match &source {
            Source::Aimes => None,
            Source::Album(id) => Some((format!("listes/{id}"), "album".to_string())),
            Source::Playlist(id) => {
                let donnees = self.donnees.lock().unwrap();
                let playlist = donnees.playlists.iter().find(|p| p.id == *id);
                playlist
                    .filter(|p| !p.version.is_empty())
                    .map(|p| (format!("listes/{id}"), p.version.clone()))
            }
        };
        if decalage == 0
            && let Some((nom, version)) = &garde
            && let Some(gardee) = stockage::lire::<ListeGardee>(nom)
            && gardee.version == *version
            && (gardee.dates || matches!(source, Source::Album(_)))
            && !gardee.liste.morceaux.is_empty()
        {
            if let Source::Album(_) = source {
                self.compter_ecoutes_album(&gardee.liste.morceaux);
            }
            self.modifier(|d| {
                d.listes.insert(source, gardee.liste);
            });
            return;
        }
        if decalage > 0 {
            // Une recherche charge toute la liste à la suite : sans se presser.
            thread::sleep(Duration::from_millis(100));
        }
        let pages = format!("limit={PAR_PAGE}&offset={decalage}");
        let resultat = match &source {
            Source::Aimes => self.api("GET", &format!("/me/tracks?{pages}"), None),
            Source::Playlist(id) => {
                self.api("GET", &format!("/playlists/{id}/items?{pages}"), None)
            }
            Source::Album(id) => self.api("GET", &format!("/albums/{id}/tracks?{pages}"), None),
        };

        let page = match resultat {
            Ok(page) => page,
            Err(erreur) => {
                self.modifier(|d| {
                    let liste = d.listes.entry(source).or_default();
                    liste.chargement = false;
                    liste.erreur = Some(erreur);
                });
                return;
            }
        };
        let entrees = tableau(&page["items"]);
        let nouveaux: Vec<Morceau> = entrees
            .iter()
            .filter_map(|entree| {
                let piste = match source {
                    Source::Aimes => &entree["track"],
                    Source::Playlist(_) => &entree["item"],
                    Source::Album(_) => entree,
                };
                Some(Morceau {
                    ajoute: texte(&entree["added_at"]),
                    ..lire_piste(piste)?
                })
            })
            .collect();
        let uris: Vec<String> = nouveaux.iter().map(|m| m.uri.clone()).collect();
        let aimes = source == Source::Aimes;
        // Titres aimés : si le nombre et la première page n'ont pas changé, le reste non plus.
        if aimes
            && decalage == 0
            && let Some(gardee) = stockage::lire::<Liste>("listes/aimes")
            && gardee.total == Some(entier(&page["total"]))
            && gardee.morceaux.len() >= uris.len()
            // Gardée avant l'arrivée des dates d'ajout : à relire.
            && gardee.morceaux.iter().all(|m| !m.ajoute.is_empty())
            && gardee
                .morceaux
                .iter()
                .zip(&uris)
                .all(|(m, uri)| m.uri == *uri)
        {
            self.modifier(|d| {
                d.listes.insert(source, gardee);
            });
            return;
        }
        if let Source::Album(_) = source {
            self.compter_ecoutes_album(&nouveaux);
        }
        self.modifier(|d| {
            if aimes {
                d.aimes.extend(uris.iter().map(|uri| (uri.clone(), true)));
            }
            let liste = d.listes.entry(source).or_default();
            liste.decalage += entrees.len();
            // Une page vide signifie la fin, même si le total annonce davantage.
            liste.total = Some(if entrees.is_empty() {
                liste.decalage
            } else {
                entier(&page["total"])
            });
            liste.morceaux.extend(nouveaux);
            liste.chargement = false;
            if aimes && liste.complete() {
                stockage::ecrire("listes/aimes", &*liste);
            }
            // Une très longue liste n'est pas réécrite en entier à chaque page.
            let etape = liste.decalage <= 500 || liste.decalage % 500 == 0;
            if let Some((nom, version)) = garde
                && (liste.complete() || etape)
            {
                let liste = liste.clone();
                let gardee = ListeGardee {
                    version,
                    dates: true,
                    liste,
                };
                stockage::ecrire(&nom, &gardee);
            }
        });
    }

    fn compter_ecoutes_album(&self, morceaux: &[Morceau]) {
        if let Some(artiste) = morceaux.first().and_then(|m| m.liens_artistes.first())
            && let Some(id) = artiste.uri.strip_prefix("spotify:artist:")
        {
            self.compter_ecoutes(id, morceaux);
        }
    }

    fn chercher(&mut self, texte: String) {
        // Une recherche plus récente attend déjà : celle-ci ne sert plus.
        if self.donnees.lock().unwrap().recherche.texte != texte {
            return;
        }
        let chemin = format!(
            "/search?type=track,artist,album,playlist&limit=10&q={}",
            encoder(&texte)
        );
        let resultat = self.api("GET", &chemin, None);
        self.modifier(|d| {
            if d.recherche.texte != texte {
                return;
            }
            d.recherche.chargement = false;
            match resultat {
                Ok(r) => {
                    let lire = |cle: &str| tableau(&r[cle]["items"]);
                    d.recherche.morceaux = lire("tracks").iter().filter_map(lire_piste).collect();
                    d.recherche.artistes =
                        lire("artists").iter().filter_map(lire_artiste).collect();
                    d.recherche.albums = lire("albums").iter().filter_map(lire_album).collect();
                    d.recherche.playlists =
                        lire("playlists").iter().filter_map(lire_playlist).collect();
                }
                Err(erreur) => d.recherche.erreur = Some(erreur),
            }
        });
    }

    /// Demande à Spotify lesquels de ces artistes sont suivis. Coûte un point par élément.
    fn verifier(&mut self, uris: Vec<String>) {
        let inconnues: Vec<String> = {
            let donnees = self.donnees.lock().unwrap();
            uris.into_iter()
                .filter(|uri| uri.starts_with("spotify:") && !donnees.aimes.contains_key(uri))
                .filter(|uri| !uri.starts_with("spotify:local:"))
                .collect()
        };
        for groupe in inconnues.chunks(40) {
            let chemin = format!("/me/library/contains?uris={}", encoder(&groupe.join(",")));
            // En cas d'échec, le cœur reste simplement vide.
            let Ok(reponse) = self.api("GET", &chemin, None) else {
                return;
            };
            self.modifier(|d| {
                for (uri, aime) in groupe.iter().zip(tableau(&reponse)) {
                    // Ne pas écraser un clic fait entre-temps.
                    d.aimes
                        .entry(uri.clone())
                        .or_insert(aime.as_bool().unwrap_or(false));
                }
            });
        }
    }

    /// Regarde si un autre appareil joue. Rarement : Spotify compte chaque demande.
    fn voir_ailleurs(&mut self, nous: &str) {
        let reponse = self.api("GET", "/me/player", None);
        let attente = match &reponse {
            Ok(r) if lire_ailleurs(r, nous).is_some() => 12,
            Ok(_) => 30,
            Err(_) => 300,
        };
        let ailleurs = reponse.ok().and_then(|r| lire_ailleurs(&r, nous));
        self.modifier(|d| {
            let avant = d.ailleurs.as_ref().map(|a| &a.appareil);
            if let Some(a) = ailleurs.as_ref().filter(|a| avant != Some(&a.appareil)) {
                let quoi = format!("Lecture sur {}", a.appareil);
                notifs::dire(Icone::Appareil(a.mobile), quoi, &a.titre);
            }
            d.ailleurs = ailleurs;
            d.prochain_ailleurs = Some(Instant::now() + Duration::from_secs(attente));
        });
    }

    fn lister_appareils(&mut self) {
        let reponse = self.api("GET", "/me/player/devices", None);
        self.modifier(|d| {
            d.appareils.chargement = false;
            d.appareils.lus = Some(Instant::now());
            match reponse {
                Ok(r) => {
                    d.appareils.liste = lire_appareils(&r);
                    d.appareils.erreur = None;
                }
                Err(erreur) => d.appareils.erreur = Some(format!("{erreur}.")),
            }
        });
    }

    fn changer_appareil(&mut self, appareil: &Appareil, nous: &str, jouer: bool) {
        let mut corps = json!({ "device_ids": [appareil.id] });
        // Sans cette ligne, Spotify garde la lecture ou la pause comme elle était.
        if jouer {
            corps["play"] = true.into();
        }
        if let Err(erreur) = self.api("PUT", "/me/player", Some(&corps)) {
            let ici = appareil.nom == nous;
            let nom = if ici { "Ce PC" } else { &appareil.nom };
            let texte = if ici {
                format!("{nom} n'a pas pu reprendre la musique : {erreur}.")
            } else {
                format!("{nom} n'a pas répondu : {erreur}. Ouvre Spotify dessus, puis réessaie.")
            };
            self.modifier(|d| {
                d.appareils.vers = None;
                d.appareils.erreur = Some(texte);
            });
            notifs::dire(Icone::Fermer, "La musique n'a pas bougé", nom);
            return;
        }
        // Spotify met un instant à le savoir lui-même.
        thread::sleep(Duration::from_millis(1500));
        self.voir_ailleurs(nous);
        self.lister_appareils();
        self.modifier(|d| {
            d.appareils.arrive(&appareil.id);
            if appareil.nom != nous && jouer && d.ailleurs.is_none() {
                d.prochain_ailleurs = Some(Instant::now() + Duration::from_secs(4));
            }
        });
        if appareil.nom == nous {
            notifs::dire(Icone::Appareil(false), "Lecture sur ce PC", "");
        }
    }

    fn trouver_artiste(&mut self, nom: &str, lire: bool) {
        let chemin = format!("/search?type=artist&limit=10&q={}", encoder(nom));
        match self.api("GET", &chemin, None) {
            Ok(r) => match artiste_nomme(&r, nom) {
                Some(artiste) => self.modifier(|d| d.trouve = Some((artiste, lire))),
                None => notifs::dire(Icone::Loupe, "Introuvable sur Spotify", nom),
            },
            Err(erreur) => notifs::dire(Icone::Fermer, "Artiste non ouvert", erreur),
        }
        (self.rafraichir)();
    }

    fn lire(&mut self, corps: &Value, nom: &str) -> Resultat<()> {
        let connu = self.appareil.clone().filter(|(n, _)| n == nom);
        let id = match connu {
            Some((_, id)) => id,
            None => {
                let reponse = self.api("GET", "/me/player/devices", None)?;
                let id = tableau(&reponse["devices"])
                    .iter()
                    .find(|a| a["name"] == nom)
                    .and_then(|a| a["id"].as_str())
                    .ok_or("Soloist n'apparaît pas dans les appareils")?
                    .to_string();
                self.appareil = Some((nom.to_string(), id.clone()));
                id
            }
        };
        let chemin = format!("/me/player/play?device_id={}", encoder(&id));
        self.api("PUT", &chemin, Some(corps)).map(|_| ())
    }
}

/// Spotify limite par famille d'adresses : « /artists/abc/albums?… » → « artists/albums ».
fn famille(chemin: &str) -> String {
    let chemin = chemin.split('?').next().unwrap_or_default();
    let parties: Vec<&str> = chemin.split('/').filter(|p| !p.is_empty()).collect();
    match parties[..] {
        // Regarder où ça joue ne doit jamais bloquer le bouton lecture.
        ["me", "player"] => "me/player (où)".into(),
        ["me", "player", "devices"] => "me/player/devices".into(),
        ["me", suite, ..] => format!("me/{suite}"),
        [nom, _, suite, ..] => format!("{nom}/{suite}"),
        [nom, ..] => nom.to_string(),
        [] => String::new(),
    }
}

fn limite(secondes: u64) -> String {
    let duree = match secondes {
        0..60 => format!("{secondes} s"),
        60..3600 => format!("{} min", secondes.div_ceil(60)),
        _ => format!("{} h {:02}", secondes / 3600, secondes % 3600 / 60),
    };
    format!("Spotify limite les demandes de ton appli, réessaie dans {duree}")
}

// --- Lecture des réponses ---

/// Ce qui joue sur un autre appareil que `nous`. Sans lecture nulle part, la réponse est vide.
fn lire_ailleurs(reponse: &Value, nous: &str) -> Option<Ailleurs> {
    let appareil = &reponse["device"];
    if reponse["is_playing"] != true || appareil["name"] == nous {
        return None;
    }
    let nom = appareil["name"].as_str().filter(|n| !n.is_empty());
    let genre = texte(&appareil["type"]).to_lowercase();
    let titre = match lire_piste(&reponse["item"]) {
        Some(m) if m.artistes.is_empty() => m.titre,
        Some(m) => format!("{} · {}", m.titre, m.artistes),
        None => texte(&reponse["item"]["name"]),
    };
    Some(Ailleurs {
        appareil: nom.unwrap_or("un autre appareil").into(),
        mobile: matches!(genre.as_str(), "smartphone" | "tablet"),
        titre,
    })
}

impl Appareils {
    /// La musique est maintenant sur celui-là.
    fn arrive(&mut self, id: &str) {
        self.vers = None;
        for appareil in &mut self.liste {
            appareil.actif = appareil.id == id;
        }
    }
}

fn lire_appareils(reponse: &Value) -> Vec<Appareil> {
    tableau(&reponse["devices"])
        .iter()
        .filter_map(|a| {
            let nom = a["name"].as_str().filter(|n| !n.is_empty())?;
            let id = texte(&a["id"]);
            let genre = match texte(&a["type"]).to_lowercase().as_str() {
                "computer" => "Ordinateur",
                "smartphone" => "Téléphone",
                "tablet" => "Tablette",
                "speaker" | "castaudio" | "audiodongle" => "Enceinte",
                "tv" | "castvideo" | "stb" => "Télé",
                "avr" => "Ampli",
                "gameconsole" => "Console",
                "automobile" => "Voiture",
                _ => "Appareil",
            };
            Some(Appareil {
                nom: nom.to_string(),
                genre,
                mobile: matches!(genre, "Téléphone" | "Tablette"),
                actif: a["is_active"] == true,
                bloque: id.is_empty() || a["is_restricted"] == true,
                id,
            })
        })
        .collect()
}

/// Le premier artiste trouvé qui porte exactement ce nom.
fn artiste_nomme(reponse: &Value, nom: &str) -> Option<Collection> {
    let cherche = infos::simplifier(nom);
    tableau(&reponse["artists"]["items"])
        .iter()
        .filter_map(lire_artiste)
        .find(|a| infos::simplifier(&a.nom) == cherche)
}

/// Ajoute des albums à une discographie, sans doublon. `artiste` : ne garder que les siens.
fn ajouter_albums(albums: &mut Vec<Collection>, entrees: &Value, artiste: Option<&str>) {
    for entree in tableau(entrees) {
        let Some(mut album) = lire_album(entree) else {
            continue;
        };
        let autre = artiste.is_some_and(|uri| album.liens_artistes.iter().all(|a| a.uri != uri));
        if autre || albums.iter().any(|a| a.uri == album.uri) {
            continue;
        }
        // Sur sa propre page, l'année est plus utile que son nom.
        let annee: String = texte(&entree["release_date"]).chars().take(4).collect();
        album.single = entree["album_type"] == "single";
        let genre = if album.single { "Single" } else { "Album" };
        album.detail = format!("{annee} · {genre}");
        albums.push(album);
    }
}

fn tableau(valeur: &Value) -> &[Value] {
    valeur.as_array().map_or(&[], Vec::as_slice)
}

fn entier(valeur: &Value) -> usize {
    valeur.as_u64().unwrap_or(0) as usize
}

fn texte(valeur: &Value) -> String {
    valeur.as_str().unwrap_or_default().to_string()
}

fn liens_artistes(valeur: &Value) -> Vec<Artiste> {
    tableau(&valeur["artists"])
        .iter()
        .filter_map(|a| {
            Some(Artiste {
                nom: a["name"].as_str()?.to_string(),
                uri: texte(&a["uri"]),
            })
        })
        .collect()
}

fn lire_artiste(valeur: &Value) -> Option<Collection> {
    Some(Collection {
        id: valeur["id"].as_str()?.to_string(),
        uri: valeur["uri"].as_str()?.to_string(),
        nom: valeur["name"].as_str()?.to_string(),
        detail: "Artiste".into(),
        image: images(&valeur["images"]).1,
        ..Collection::default()
    })
}
/// (grande image, vignette). La vignette est la plus petite qui reste nette sur une carte.
fn images(valeur: &Value) -> (Option<String>, Option<String>) {
    let liste = tableau(valeur);
    let largeur = |i: &&Value| i["width"].as_u64().unwrap_or(0);
    let adresse = |i: Option<&Value>| i.and_then(|i| i["url"].as_str()).map(str::to_string);
    let grande = liste.iter().max_by_key(largeur);
    let vignette = liste
        .iter()
        .filter(|i| largeur(i) >= 200)
        .min_by_key(largeur);
    (adresse(grande), adresse(vignette.or(liste.first())))
}

fn lire_piste(piste: &Value) -> Option<Morceau> {
    let album = &piste["album"];
    let (pochette, vignette) = images(&album["images"]);
    let liens_artistes = liens_artistes(piste);
    Some(Morceau {
        uri: piste["uri"].as_str()?.to_string(),
        titre: piste["name"].as_str()?.to_string(),
        artistes: noms(&liens_artistes),
        liens_artistes,
        album: texte(&album["name"]),
        album_uri: texte(&album["uri"]),
        pochette,
        vignette,
        duree_ms: piste["duration_ms"].as_u64().unwrap_or(0),
        ajoute: String::new(),
    })
}

fn lire_profil(moi: &Value) -> Option<Profil> {
    Some(Profil {
        id: texte(&moi["id"]),
        nom: moi["display_name"]
            .as_str()
            .or(moi["id"].as_str())?
            .to_string(),
        image: images(&moi["images"]).1,
    })
}

fn lire_playlist(valeur: &Value) -> Option<Collection> {
    let total = &valeur["items"]["total"];
    Some(Collection {
        id: valeur["id"].as_str()?.to_string(),
        uri: valeur["uri"].as_str()?.to_string(),
        nom: valeur["name"].as_str()?.to_string(),
        detail: match total.as_u64() {
            Some(1) => "1 titre".into(),
            Some(n) => format!("{n} titres"),
            None => texte(&valeur["owner"]["display_name"]),
        },
        image: images(&valeur["images"]).1,
        proprietaire: texte(&valeur["owner"]["id"]),
        version: texte(&valeur["snapshot_id"]),
        collaborative: valeur["collaborative"].as_bool().unwrap_or(false),
        ..Collection::default()
    })
}

fn lire_album(valeur: &Value) -> Option<Collection> {
    Some(Collection {
        id: valeur["id"].as_str()?.to_string(),
        uri: valeur["uri"].as_str()?.to_string(),
        nom: valeur["name"].as_str()?.to_string(),
        detail: noms(&liens_artistes(valeur)),
        image: images(&valeur["images"]).1,
        liens_artistes: liens_artistes(valeur),
        ..Collection::default()
    })
}

// --- Outils ---

pub fn encoder(texte: &str) -> String {
    url::form_urlencoded::byte_serialize(texte.as_bytes()).collect()
}

fn aleatoire() -> Resultat<String> {
    let mut octets = [0u8; 48];
    getrandom::fill(&mut octets).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(octets))
}

fn empreinte(preuve: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(preuve.as_bytes()))
}

/// Nom des secrets d'Ondine dans Windows ; à part pendant les essais de l'assistant.
fn service() -> &'static str {
    if crate::installation::essai().is_some() {
        "Ondine-essai"
    } else {
        "Ondine"
    }
}

pub fn client_id_enregistre() -> Option<String> {
    lire_secret("client_id")
}

pub fn enregistrer_client_id(id: &str) -> Resultat<()> {
    // Une autre application : l'ancienne connexion ne vaut plus rien.
    if client_id_enregistre().is_some_and(|ancien| ancien != id) && deja_connecte() {
        ecrire_secret("renouvellement", "")?;
    }
    ecrire_secret("client_id", id)
}

pub fn deja_connecte() -> bool {
    lire_secret("renouvellement").is_some_and(|jeton| !jeton.is_empty())
}

/// Les secrets vont dans le Gestionnaire d'identification de Windows, pas dans un fichier.
fn lire_secret(nom: &str) -> Option<String> {
    keyring::Entry::new(service(), nom)
        .ok()?
        .get_password()
        .ok()
}

fn ecrire_secret(nom: &str, valeur: &str) -> Resultat<()> {
    keyring::Entry::new(service(), nom)
        .and_then(|entree| entree.set_password(valeur))
        .map_err(|e| format!("impossible d'enregistrer la connexion ({e})"))
}

/// Lit le retour du navigateur. None si la requête ne nous concerne pas (icône du site…).
fn recevoir_code(mut flux: TcpStream, etat: &str) -> Option<Resultat<String>> {
    flux.set_nonblocking(false).ok()?;
    flux.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut tampon = [0u8; 8192];
    let mut recu = 0;
    while recu < tampon.len() && !tampon[..recu].windows(2).any(|w| w == b"\r\n") {
        match flux.read(&mut tampon[recu..]) {
            Ok(n) if n > 0 => recu += n,
            _ => break,
        }
    }
    let requete = String::from_utf8_lossy(&tampon[..recu]);
    let resultat = analyser_retour(requete.lines().next()?, etat);
    let (statut, message) = match &resultat {
        Some(Ok(_)) => (
            "200 OK",
            "C'est bon ! Tu peux fermer cet onglet et revenir sur Ondine.",
        ),
        Some(Err(_)) => (
            "400 Bad Request",
            "La connexion a échoué. Reviens sur Ondine et réessaie.",
        ),
        None => ("404 Not Found", ""),
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Ondine</title>\
         <body style='background:#000;color:#f5f1ee;font:20px Segoe UI;text-align:center;\
         padding-top:30vh'>{message}"
    );
    let _ = write!(
        flux,
        "HTTP/1.1 {statut}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    resultat
}

/// Analyse « GET /callback?code=…&state=… HTTP/1.1 ».
fn analyser_retour(ligne: &str, etat: &str) -> Option<Resultat<String>> {
    let chemin = ligne.strip_prefix("GET ")?.split(' ').next()?;
    let adresse = Url::parse("http://127.0.0.1").ok()?.join(chemin).ok()?;
    if adresse.path() != "/callback" {
        return None;
    }
    let champs: HashMap<_, _> = adresse.query_pairs().into_owned().collect();
    // Un état différent ne vient pas de notre demande : on l'ignore et on continue d'attendre.
    if champs.get("state").map(String::as_str) != Some(etat) {
        return None;
    }
    Some(match champs.get("code") {
        Some(code) => Ok(code.clone()),
        None => Err("tu as refusé l'accès, ou Spotify l'a refusé".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn morceau(uri: &str) -> Morceau {
        Morceau {
            uri: uri.into(),
            ..Morceau::default()
        }
    }

    #[test]
    fn empreinte_pkce_de_la_norme() {
        // Exemple de la RFC 7636, annexe B.
        assert_eq!(
            empreinte("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn discographie_par_la_recherche() {
        let album = |id: &str, genre: &str, artiste: &str| {
            json!({
                "id": id, "uri": format!("spotify:album:{id}"), "name": id, "album_type": genre,
                "release_date": "2021-05-01", "artists": [{ "name": "X", "uri": artiste }]
            })
        };
        let entrees = json!([
            album("1", "album", "a"),
            album("2", "single", "a"),
            album("3", "album", "un autre"),
            album("1", "album", "a"),
            null,
        ]);
        let mut albums = Vec::new();
        ajouter_albums(&mut albums, &entrees, Some("a"));
        let vus: Vec<(&str, &str, bool)> = albums
            .iter()
            .map(|a| (a.id.as_str(), a.detail.as_str(), a.single))
            .collect();
        assert_eq!(
            vus,
            [("1", "2021 · Album", false), ("2", "2021 · Single", true)]
        );
    }

    #[test]
    fn limites_de_spotify() {
        assert_eq!(famille("/artists/abc/albums?limit=10"), "artists/albums");
        assert_eq!(famille("/artists/abc"), "artists");
        assert_eq!(famille("/me/player/play?device_id=1"), "me/player");
        assert_ne!(famille("/me/player"), "me/player");
        assert_ne!(famille("/me/player/devices"), "me/player");
        assert_eq!(famille("/search?q=a/b/c"), "search");
        assert!(limite(46903).ends_with("dans 13 h 01"));
    }

    #[test]
    fn appareils_du_compte() {
        let reponse = json!({ "devices": [
            { "id": "a", "name": "Ondine", "type": "Computer", "is_active": true },
            { "id": "b", "name": "iPhone", "type": "Smartphone", "is_active": false },
            { "id": null, "name": "Ampli", "type": "AVR", "is_restricted": true },
            { "id": "d", "name": "", "type": "Speaker" },
        ]});
        let liste = lire_appareils(&reponse);
        assert_eq!(liste.len(), 3);
        assert!(liste[0].actif && !liste[0].mobile && !liste[0].bloque);
        assert!(liste[1].mobile && liste[1].genre == "Téléphone");
        assert!(liste[2].bloque);
        assert!(lire_appareils(&Value::Null).is_empty());

        // Une fois la musique partie, un seul appareil est en cours.
        let mut appareils = Appareils {
            vers: Some("b".into()),
            liste,
            ..Appareils::default()
        };
        appareils.arrive("b");
        assert_eq!(appareils.vers, None);
        let actifs: Vec<bool> = appareils.liste.iter().map(|a| a.actif).collect();
        assert_eq!(actifs, [false, true, false]);
    }

    #[test]
    fn artiste_retrouve_par_son_nom() {
        let artiste = |id: &str, nom: &str| json!({ "id": id, "uri": format!("spotify:artist:{id}"), "name": nom });
        let reponse = json!({ "artists": { "items": [
            artiste("1", "Kaaris Karaoké"), artiste("2", "KAARIS"), artiste("3", "Kaaris"),
        ]}});
        assert_eq!(artiste_nomme(&reponse, "Kaaris").unwrap().id, "2");
        assert_eq!(artiste_nomme(&reponse, "La Fouine"), None);
    }

    #[test]
    fn lecture_sur_le_telephone() {
        let mut reponse = json!({
            "is_playing": true,
            "device": { "name": "iPhone", "type": "Smartphone" },
            "item": { "uri": "spotify:track:a", "name": "Essai", "artists": [{ "name": "Un" }] },
        });
        let ailleurs = lire_ailleurs(&reponse, "Lecteur Rust").unwrap();
        assert_eq!(ailleurs.appareil, "iPhone");
        assert_eq!(ailleurs.titre, "Essai · Un");
        assert!(ailleurs.mobile);
        // Nous, en pause, ou rien du tout : pas d'annonce.
        assert_eq!(lire_ailleurs(&reponse, "iPhone"), None);
        reponse["is_playing"] = false.into();
        assert_eq!(lire_ailleurs(&reponse, "Lecteur Rust"), None);
        assert_eq!(lire_ailleurs(&Value::Null, "Lecteur Rust"), None);
    }

    #[test]
    fn playlists_recentes_en_premier() {
        let mut d = Donnees {
            recentes: vec!["c".into(), "absente".into(), "b".into()],
            ..Donnees::default()
        };
        let playlist = |uri: &str| Collection {
            uri: uri.into(),
            ..Collection::default()
        };
        d.ranger(["a", "b", "c", "d"].map(playlist).to_vec());
        let ordre: Vec<&str> = d.playlists.iter().map(|p| p.uri.as_str()).collect();
        assert_eq!(ordre, ["c", "b", "a", "d"]);
    }

    #[test]
    fn retour_du_navigateur() {
        let lire = |ligne| analyser_retour(ligne, "abc");
        assert_eq!(
            lire("GET /callback?code=x%2Fy&state=abc HTTP/1.1"),
            Some(Ok("x/y".into()))
        );
        assert!(
            lire("GET /callback?error=access_denied&state=abc HTTP/1.1")
                .unwrap()
                .is_err()
        );
        assert_eq!(lire("GET /callback?code=x&state=autre HTTP/1.1"), None);
        assert_eq!(lire("GET /favicon.ico HTTP/1.1"), None);
    }

    #[test]
    fn aimer_puis_retirer_garde_les_comptes_justes() {
        let mut d = Donnees::default();
        d.listes.insert(
            Source::Aimes,
            Liste {
                morceaux: vec![morceau("a"), morceau("b")],
                total: Some(10),
                decalage: 2,
                ..Liste::default()
            },
        );
        let c = Objet::Morceau(morceau("c"));
        d.marquer(&c, true);
        let liste = &d.listes[&Source::Aimes];
        assert_eq!(liste.morceaux[0].uri, "c");
        assert_eq!((liste.total, liste.decalage), (Some(11), 3));
        d.marquer(&c, false);
        let liste = &d.listes[&Source::Aimes];
        assert_eq!(liste.morceaux.len(), 2);
        assert_eq!((liste.total, liste.decalage), (Some(10), 2));
        assert_eq!(d.aimes["c"], false);
    }

    #[test]
    fn lit_piste_et_playlist() {
        let piste = lire_piste(&json!({
            "uri": "spotify:track:1", "name": "Titre", "duration_ms": 1000,
            "artists": [{ "name": "A" }, { "name": "B" }],
            "album": { "name": "Album", "uri": "spotify:album:1", "images": [
                { "url": "640", "width": 640 }, { "url": "300", "width": 300 },
                { "url": "64", "width": 64 }
            ]}
        }))
        .unwrap();
        assert_eq!(piste.artistes, "A, B");
        assert_eq!(piste.pochette.as_deref(), Some("640"));
        assert_eq!(piste.vignette.as_deref(), Some("300"));
        assert!(lire_piste(&Value::Null).is_none());

        let playlist = lire_playlist(&json!({
            "id": "1", "uri": "spotify:playlist:1", "name": "P",
            "images": null, "items": { "total": 12 }
        }))
        .unwrap();
        assert_eq!(playlist.detail, "12 titres");
        assert_eq!(playlist.image, None);

        let profil = lire_profil(&json!({
            "id": "x", "display_name": "Moi", "images": [{ "url": "photo", "width": null }]
        }));
        assert_eq!(profil.unwrap().image.as_deref(), Some("photo"));
    }
}
