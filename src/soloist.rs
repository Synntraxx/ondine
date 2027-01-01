//! Connexion à Soloist : un thread reçoit les événements et met à jour l'état partagé.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tungstenite::Message;

use crate::ordre::{Commande, Entree, Ordre};

const ADRESSE: &str = "127.0.0.1:9090";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Artiste {
    pub nom: String,
    pub uri: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Morceau {
    pub liens_artistes: Vec<Artiste>,
    pub uri: String,
    pub titre: String,
    pub artistes: String,
    pub album: String,
    pub album_uri: String,
    /// Grande image, pour le panneau « En lecture ».
    pub pochette: Option<String>,
    /// Image plus légère, pour les listes et les cartes.
    pub vignette: Option<String>,
    pub duree_ms: u64,
    /// Date d'ajout à la playlist ou aux titres aimés : « 2024-03-12T… ». Vide si inconnue.
    pub ajoute: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repetition {
    #[default]
    Non,
    Contexte,
    Morceau,
}

#[derive(Clone, Debug, Default)]
pub struct Etat {
    pub connecte: bool,
    pub compte_relie: bool,
    /// Nom sous lequel Soloist apparaît dans Spotify.
    pub nom_appareil: String,
    pub en_lecture: bool,
    pub morceau: Option<Morceau>,
    pub volume: u8,
    /// La file d'attente, dans l'ordre voulu.
    pub file: Vec<Morceau>,
    /// Partagé : l'état est copié à chaque image.
    ordre: Arc<Ordre>,
    /// Morceaux déjà passés, du plus récent au plus ancien.
    pub historique: Vec<Morceau>,
    pub aleatoire: bool,
    pub repetition: Repetition,
    /// URI de la playlist ou de l'album en cours, vide si on ne sait pas.
    pub contexte: String,
    pub erreur: Option<String>,
    /// Qualité du morceau en cours : son nom chez Spotify, et ses bits s'il est sans perte.
    pub qualite: Option<(String, Option<u64>)>,
    position_ms: u64,
    position_date_ms: u64,
    vitesse: f64,
    /// Depuis quand Soloist attend la suite du morceau.
    attente: Option<u64>,
}

impl Etat {
    /// Le son attend depuis assez longtemps pour le dire.
    pub fn charge(&self, maintenant_ms: u64) -> bool {
        self.attente
            .is_some_and(|depuis| maintenant_ms.saturating_sub(depuis) > 800)
    }

    /// Bien trop long pour un simple chargement. Vu avec Soloist 2.1.1 : le fichier est reçu,
    /// mais la clé qui ouvre la suite du morceau n'arrive pas. Seul un autre titre repart.
    pub fn bloque(&self, maintenant_ms: u64) -> bool {
        self.attente
            .is_some_and(|depuis| maintenant_ms.saturating_sub(depuis) > 6000)
    }

    /// Soloist n'envoie la position que lorsqu'elle change de rythme :
    /// entre deux messages, on la calcule avec l'horloge.
    pub fn position_ms(&self, maintenant_ms: u64) -> u64 {
        let ecoule = maintenant_ms.saturating_sub(self.position_date_ms) as f64 * self.vitesse;
        let duree = self.morceau.as_ref().map_or(0, |m| m.duree_ms);
        (self.position_ms + ecoule.max(0.0) as u64).min(duree)
    }

    /// Change l'ordre de la file, et ce qu'on en montre.
    fn ordonner<T>(&mut self, geste: impl FnOnce(&mut Ordre) -> T) -> T {
        let resultat = geste(Arc::make_mut(&mut self.ordre));
        self.file = self.ordre.file();
        resultat
    }

    fn changer_morceau(&mut self, morceau: Option<Morceau>) {
        let uri = |m: &Option<Morceau>| m.as_ref().map(|m| m.uri.clone()).unwrap_or_default();
        let (avant, apres) = (uri(&self.morceau), uri(&morceau));
        self.morceau = morceau;
        if !apres.is_empty() && avant != apres {
            self.ordonner(|o| o.nouveau_morceau(&apres));
        }
    }

    /// Ce qu'il faut demander à Soloist pour qu'il suive l'ordre voulu.
    fn guider(&mut self, maintenant_ms: u64) -> Option<Value> {
        if !self.ordre.actif() {
            return None;
        }
        let duree = self.morceau.as_ref().map_or(0, |m| m.duree_ms);
        let reste = (self.en_lecture && duree > 0)
            .then(|| duree.saturating_sub(self.position_ms(maintenant_ms)));
        let commande = Arc::make_mut(&mut self.ordre).guider(maintenant_ms, reste);
        if !self.ordre.actif() {
            self.file = self.ordre.file();
        }
        Some(match commande? {
            Commande::Ajouter(uri) => {
                json!({ "type": "command", "command": "add_to_queue", "uri": uri })
            }
            Commande::Suivant => json!({ "type": "command", "command": "skip_next" }),
        })
    }

    fn lire_position(&mut self, position: &Value) {
        if let Some(ms) = position["position_ms"].as_f64() {
            self.position_ms = ms.max(0.0) as u64;
            self.position_date_ms = position["timestamp_ms"]
                .as_u64()
                .unwrap_or_else(maintenant_ms);
            self.vitesse = position["speed"].as_f64().unwrap_or(0.0);
            // La position avance : la musique joue, même si le statut a tardé à le dire.
            if self.vitesse > 0.0 {
                self.en_lecture = true;
                self.attente = None;
            }
        }
    }

    fn lire_statut(&mut self, evenement: &Value) {
        if evenement["status"] == "buffering" {
            self.attente.get_or_insert_with(maintenant_ms);
        } else {
            self.attente = None;
        }
        match evenement["status"].as_str() {
            Some("playing") => self.en_lecture = true,
            // Une courte attente du réseau n'est pas une pause : on ne change rien.
            Some("buffering") => {}
            _ => self.en_lecture = false,
        }
    }

    /// Met l'état à jour à partir d'un message de Soloist.
    pub fn appliquer(&mut self, evenement: &Value) {
        match evenement["type"].as_str().unwrap_or_default() {
            "auth_state" => {
                self.compte_relie = evenement["logged_in"].as_bool().unwrap_or(false);
                if let Some(nom) = evenement["device_name"].as_str() {
                    self.nom_appareil = nom.to_string();
                }
            }
            "playback_state" => {
                self.compte_relie = true;
                self.lire_statut(evenement);
                self.lire_contexte(evenement);
                self.changer_morceau(lire_morceau(&evenement["item"]));
                let qualite = &evenement["audio_quality"];
                self.qualite = qualite["tier"]
                    .as_str()
                    .map(|nom| (nom.to_string(), qualite["source_bit_depth"].as_u64()));
                self.lire_position(&evenement["position"]);
                self.lire_volume(evenement);
                self.lire_options(&evenement["options"]);
            }
            "options_changed" => self.lire_options(&evenement["options"]),
            "context_changed" => self.lire_contexte(evenement),
            "track_changed" => {
                self.changer_morceau(lire_morceau(&evenement["item"]));
                // La position de l'ancien morceau ne dit rien de la fin de celui-ci.
                self.position_ms = 0;
                self.position_date_ms = maintenant_ms();
                // Le statut suit juste après : d'ici là, le nouveau morceau n'est pas parti.
                self.attente = Some(maintenant_ms());
            }
            "playback_changed" => self.lire_statut(evenement),
            "position_sync" => self.lire_position(&evenement["position"]),
            "volume_changed" => self.lire_volume(evenement),
            "queue_changed" => {
                let file = lire_file(&evenement["upcoming"]);
                self.ordonner(|o| o.recevoir(file));
                self.historique = lire_liste(&evenement["previous"]);
            }
            "command_result" => self.erreur = None,
            "error" => self.erreur = evenement["message"].as_str().map(str::to_string),
            _ => {}
        }
    }

    fn lire_contexte(&mut self, evenement: &Value) {
        self.contexte = evenement["context"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
    }

    fn lire_volume(&mut self, evenement: &Value) {
        if let Some(volume) = evenement["volume"].as_f64() {
            self.volume = volume.clamp(0.0, 100.0) as u8;
        }
    }

    fn lire_options(&mut self, options: &Value) {
        if let Some(aleatoire) = options["shuffle"].as_bool() {
            if aleatoire != self.aleatoire {
                // Toute la file change.
                self.ordonner(Ordre::oublier);
            }
            self.aleatoire = aleatoire;
        }
        match options["repeat"].as_str() {
            Some("off") => self.repetition = Repetition::Non,
            Some("context") => self.repetition = Repetition::Contexte,
            Some("track") => self.repetition = Repetition::Morceau,
            _ => {}
        }
    }

    /// Données fictives pour travailler sur l'interface sans Soloist (`cargo run -- --demo`).
    pub fn demo() -> Self {
        let morceau = |titre: String, n: usize| Morceau {
            titre,
            artistes: format!("Artiste {}", ["Un", "Deux", "Trois"][n % 3]),
            album: format!("Album fictif {}", n % 5 + 1),
            album_uri: format!("demo:album:{}", n % 5),
            duree_ms: 214_000,
            uri: format!("demo:titre:{n}"),
            ..Morceau::default()
        };
        let file: Vec<Morceau> = (1..=10)
            .map(|n| morceau(format!("Prochain morceau {n}"), n))
            .collect();
        let mut ordre = Ordre::default();
        ordre.recevoir(
            file.iter()
                .map(|m| Entree {
                    uid: m.uri.clone(),
                    morceau: m.clone(),
                })
                .collect(),
        );
        Self {
            ordre: Arc::new(ordre),
            connecte: true,
            compte_relie: true,
            en_lecture: true,
            // Titre et artistes très longs, pour vérifier que rien ne déborde.
            morceau: Some(Morceau {
                liens_artistes: ["Triangle fictif", "MC Exemple", "Mauvais essai", "Une voix"]
                    .map(|nom| Artiste {
                        nom: nom.into(),
                        uri: "spotify:artist:demo".into(),
                    })
                    .to_vec(),
                // Une vraie image, pour voir les couleurs suivre la pochette.
                pochette: std::env::var("ONDINE_POCHETTE").ok(),
                vignette: std::env::var("ONDINE_POCHETTE").ok(),
                ..morceau("Morceau d'essai au titre vraiment très long".into(), 0)
            }),
            volume: 60,
            qualite: Some(("very_high".into(), None)),
            contexte: "demo:Playlist:2".into(),
            file,
            historique: (1..=8)
                .map(|n| morceau(format!("Morceau écouté {n}"), n + 1))
                .collect(),
            aleatoire: true,
            position_ms: 83_000,
            ..Self::default()
        }
    }
}
pub fn maintenant_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// « Artiste 1, Artiste 2 »
pub fn noms(artistes: &[Artiste]) -> String {
    let noms: Vec<&str> = artistes.iter().map(|a| a.nom.as_str()).collect();
    noms.join(", ")
}

fn lire_liste(entrees: &Value) -> Vec<Morceau> {
    entrees
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entree| lire_morceau(&entree["item"]))
        .collect()
}

/// La file, avec l'identifiant de chaque titre. Sans lui, sa place en tient lieu.
fn lire_file(entrees: &Value) -> Vec<Entree> {
    let entrees = entrees.as_array().into_iter().flatten().enumerate();
    entrees
        .filter_map(|(i, entree)| {
            let morceau = lire_morceau(&entree["item"])?;
            let uid = match entree["uid"].as_str() {
                Some(uid) if !uid.is_empty() => uid.to_string(),
                _ => format!("{i} {}", morceau.uri),
            };
            Some(Entree { uid, morceau })
        })
        .collect()
}

fn lire_morceau(item: &Value) -> Option<Morceau> {
    let infos = &item["decorations"];
    let liens_artistes: Vec<Artiste> = infos["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let artiste = &c["entity"];
            Some(Artiste {
                nom: artiste["decorations"]["identity"]["name"]
                    .as_str()?
                    .to_string(),
                uri: artiste["uri"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect();
    let pochettes = infos["visual_identity"]["cover"].as_array();
    // Première taille disponible dans l'ordre demandé, sinon n'importe quelle image.
    let image = |tailles: [&str; 3]| {
        let liste = pochettes?;
        tailles
            .iter()
            .find_map(|taille| liste.iter().find(|p| p["size"] == *taille))
            .or(liste.first())
            .and_then(|p| p["url"].as_str())
            .map(str::to_string)
    };
    let album = &infos["parent"]["entity"];
    Some(Morceau {
        titre: infos["identity"]["name"].as_str()?.to_string(),
        artistes: noms(&liens_artistes),
        liens_artistes,
        uri: item["uri"].as_str().unwrap_or_default().to_string(),
        album_uri: album["uri"].as_str().unwrap_or_default().to_string(),
        album: album["decorations"]["identity"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        pochette: image(["xlarge", "large", "default"]),
        vignette: image(["default", "large", "small"]),
        duree_ms: infos["playback"]["duration_ms"].as_f64().unwrap_or(0.0) as u64,
        ajoute: String::new(),
    })
}

/// Côté interface : lire l'état et envoyer des commandes.
#[derive(Clone)]
pub struct Client {
    pub etat: Arc<Mutex<Etat>>,
    commandes: Sender<Value>,
}

impl Client {
    /// Démarre la connexion. `rafraichir` est appelé à chaque changement d'état.
    pub fn demarrer(rafraichir: impl Fn() + Send + 'static) -> Self {
        let etat = Arc::new(Mutex::new(Etat::default()));
        let (commandes, reception) = mpsc::channel();
        let partage = etat.clone();
        thread::spawn(move || {
            loop {
                let resultat = session(&partage, &reception, &rafraichir);
                // On repart d'un état vide : les anciennes infos ne sont plus fiables.
                *partage.lock().unwrap() = Etat::default();
                rafraichir();
                if resultat.is_ok() {
                    return; // l'interface est fermée
                }
                thread::sleep(Duration::from_millis(500));
                // Ne pas rejouer les clics faits pendant la coupure.
                while reception.try_recv().is_ok() {}
            }
        });
        Self { etat, commandes }
    }

    pub fn demo() -> Self {
        Self {
            etat: Arc::new(Mutex::new(Etat::demo())),
            commandes: mpsc::channel().0,
        }
    }

    /// Pour les tests : un état de démo, et les commandes qui partiraient vers Soloist.
    #[cfg(test)]
    pub fn essai() -> (Self, Receiver<Value>) {
        let (commandes, recues) = mpsc::channel();
        let etat = Arc::new(Mutex::new(Etat::demo()));
        (Self { etat, commandes }, recues)
    }

    pub fn envoyer(&self, nom: &str) {
        let commande = json!({ "type": "command", "command": nom });
        // En démo, personne ne répond : on montre au moins la pause.
        if self.commandes.send(commande).is_err() && matches!(nom, "play" | "pause") {
            self.etat.lock().unwrap().en_lecture = nom == "play";
        }
    }

    /// Lance un morceau ou un album à partir de son URI Spotify.
    pub fn jouer(&self, uri: &str) {
        self.envoyer_json(json!({ "type": "command", "command": "play", "uri": uri }));
    }

    pub fn mettre_en_file(&self, uri: &str) {
        self.envoyer_json(json!({ "type": "command", "command": "add_to_queue", "uri": uri }));
    }

    pub fn deplacer_file(&self, de: usize, vers: usize, uri: &str) {
        let mut etat = self.etat.lock().unwrap();
        etat.ordonner(|o| o.deplacer(de, vers, uri));
    }

    pub fn retirer_file(&self, rang: usize, uri: &str) {
        let mut etat = self.etat.lock().unwrap();
        etat.ordonner(|o| o.retirer(rang, uri));
    }

    /// Autre chose va être lancé : l'ordre choisi ne vaut plus.
    pub fn oublier_ordre(&self) {
        self.etat.lock().unwrap().ordonner(Ordre::oublier);
    }

    fn activer(&self, commande: &str, actif: bool) {
        self.envoyer_json(json!({
            "type": "command", "command": commande, "enabled": actif
        }));
    }

    pub fn regler_aleatoire(&self, actif: bool) {
        self.activer("set_shuffle", actif);
    }

    /// La doc impose cet ordre : désactiver un mode avant d'activer l'autre.
    pub fn regler_repetition(&self, mode: Repetition) {
        if mode == Repetition::Morceau {
            self.activer("set_repeat_context", false);
            self.activer("set_repeat_track", true);
        } else {
            self.activer("set_repeat_track", false);
            self.activer("set_repeat_context", mode == Repetition::Contexte);
        }
    }

    pub fn aller_a(&self, position_ms: u64) {
        self.envoyer_json(json!({
            "type": "command", "command": "seek", "position_ms": position_ms
        }));
    }

    pub fn regler_volume(&self, volume: u8) {
        self.envoyer_json(json!({
            "type": "command", "command": "set_volume", "volume": volume
        }));
    }

    fn envoyer_json(&self, commande: Value) {
        // Échoue seulement si le thread est arrêté (mode démo) : rien à faire.
        let _ = self.commandes.send(commande);
    }
}

/// Une connexion, de l'ouverture à la coupure. Ok(()) signifie que l'interface est fermée.
fn session(
    etat: &Mutex<Etat>,
    commandes: &Receiver<Value>,
    rafraichir: &impl Fn(),
) -> Result<(), Box<dyn std::error::Error>> {
    let flux = TcpStream::connect(ADRESSE)?;
    flux.set_read_timeout(Some(Duration::from_secs(5)))?;
    let (mut socket, _) =
        tungstenite::client(format!("ws://{ADRESSE}/"), flux).map_err(|e| e.to_string())?;
    socket
        .get_mut()
        .set_read_timeout(Some(Duration::from_millis(50)))?;
    etat.lock().unwrap().connecte = true;
    rafraichir();

    let mut file_demandee = false;
    loop {
        loop {
            match commandes.try_recv() {
                Ok(commande) => {
                    // Le titre suivant n'est peut-être pas celui que Soloist croit.
                    let suivant = commande["command"] == "skip_next"
                        && etat.lock().unwrap().ordonner(Ordre::suivant);
                    if !suivant {
                        socket.send(Message::text(commande.to_string()))?;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        let guide = etat.lock().unwrap().guider(maintenant_ms());
        if let Some(commande) = guide {
            socket.send(Message::text(commande.to_string()))?;
        }

        match socket.read() {
            Ok(Message::Text(texte)) => {
                let evenement: Value = serde_json::from_str(&texte)?;
                let compte_relie = {
                    let mut etat = etat.lock().unwrap();
                    etat.appliquer(&evenement);
                    etat.compte_relie
                };
                rafraichir();
                // La file n'est pas envoyée à la connexion : on la demande une fois.
                if compte_relie && !file_demandee {
                    let demande = json!({ "type": "command", "command": "get_queue", "limit": 50 });
                    socket.send(Message::text(demande.to_string()))?;
                }
                file_demandee = compte_relie;
            }
            Ok(Message::Close(_)) => return Err("connexion fermée par Soloist".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat_en_lecture() -> Etat {
        let mut etat = Etat::default();
        etat.appliquer(&json!({
            "type": "playback_state", "status": "playing", "volume": 65,
            "position": { "position_ms": 45000, "timestamp_ms": 1_000_000, "speed": 1.0 },
            "item": { "decorations": {
                "identity": { "name": "Titre" },
                "visual_identity": { "cover": [
                    { "url": "petite", "size": "small" }, { "url": "grande", "size": "large" }
                ]},
                "parent": { "entity": { "decorations": { "identity": { "name": "Album" } } } },
                "creators": [{ "entity": { "decorations": { "identity": { "name": "A" } } } }],
                "playback": { "duration_ms": 50000 }
            }}
        }));
        etat
    }

    #[test]
    fn lit_un_etat_complet() {
        let etat = etat_en_lecture();
        let morceau = etat.morceau.unwrap();
        assert!(etat.en_lecture && etat.compte_relie);
        assert_eq!(etat.volume, 65);
        assert_eq!(
            (morceau.titre.as_str(), morceau.album.as_str()),
            ("Titre", "Album")
        );
        assert_eq!(morceau.pochette.as_deref(), Some("grande"));
    }

    #[test]
    fn position_avance_et_s_arrete_a_la_fin() {
        let mut etat = etat_en_lecture();
        assert_eq!(etat.position_ms(1_002_000), 47_000);
        assert_eq!(etat.position_ms(9_000_000), 50_000);
        etat.appliquer(&json!({ "type": "position_sync",
            "position": { "position_ms": 10, "timestamp_ms": 1_000_000, "speed": 0.0 } }));
        assert_eq!(etat.position_ms(1_002_000), 10);
    }

    #[test]
    fn lit_la_file() {
        let mut etat = Etat::default();
        etat.appliquer(
            &json!({ "type": "queue_changed", "previous": [], "upcoming": [
                { "item": { "decorations": { "identity": { "name": "Suivant" } } } },
                { "item": { "decorations": {} } }
            ]}),
        );
        assert_eq!(etat.file.len(), 1);
        assert_eq!(etat.file[0].titre, "Suivant");
    }

    /// De la file reçue jusqu'aux commandes : on retire le titre suivant, le bon est ajouté.
    #[test]
    fn suit_l_ordre_choisi() {
        let titre = |n: &str| {
            json!({ "uri": n, "decorations": {
                "identity": { "name": n }, "playback": { "duration_ms": 100_000 }
            }})
        };
        let mut etat = Etat::default();
        etat.appliquer(&json!({
            "type": "playback_state", "status": "playing", "item": titre("a"),
            "position": { "position_ms": 0, "timestamp_ms": 1_000_000, "speed": 1.0 }
        }));
        etat.appliquer(
            &json!({ "type": "queue_changed", "previous": [], "upcoming": [
                { "uid": "1", "item": titre("b") }, { "uid": "2", "item": titre("c") }
            ]}),
        );
        assert_eq!(etat.guider(1_095_000), None);
        etat.ordonner(|o| o.retirer(0, "b"));
        assert_eq!(etat.file.len(), 1);
        // Trop tôt, puis juste avant la fin.
        assert_eq!(etat.guider(1_050_000), None);
        let commande = etat.guider(1_095_000).unwrap();
        assert_eq!(
            (&commande["command"], &commande["uri"]),
            (&json!("add_to_queue"), &json!("c"))
        );
        etat.appliquer(
            &json!({ "type": "queue_changed", "previous": [], "upcoming": [
                { "uid": "9", "item": titre("c") },
                { "uid": "1", "item": titre("b") }, { "uid": "2", "item": titre("c") }
            ]}),
        );
        assert_eq!(etat.guider(1_096_000), None);
        etat.appliquer(&json!({ "type": "track_changed", "item": titre("c") }));
        assert_eq!(etat.morceau.as_ref().unwrap().titre, "c");
        assert!(etat.file.is_empty());
    }

    #[test]
    fn lit_les_options() {
        let mut etat = Etat::default();
        etat.appliquer(&json!({ "type": "options_changed",
            "options": { "shuffle": true, "repeat": "track" } }));
        assert!(etat.aleatoire);
        assert_eq!(etat.repetition, Repetition::Morceau);
    }

    #[test]
    fn dit_quand_le_son_attend() {
        let mut etat = etat_en_lecture();
        assert!(!etat.charge(u64::MAX) && !etat.bloque(u64::MAX));
        etat.appliquer(&json!({ "type": "playback_changed", "status": "buffering" }));
        let debut = etat.attente.unwrap();
        assert!(!etat.charge(debut) && etat.charge(debut + 1000));
        assert!(!etat.bloque(debut + 1000) && etat.bloque(debut + 7000));
        // Une pause n'est pas un blocage.
        etat.appliquer(&json!({ "type": "playback_changed", "status": "paused" }));
        assert!(!etat.charge(u64::MAX));
    }

    #[test]
    fn le_chargement_n_est_pas_une_pause() {
        let mut etat = etat_en_lecture();
        etat.appliquer(&json!({ "type": "playback_changed", "status": "buffering" }));
        assert!(etat.en_lecture);
        etat.appliquer(&json!({ "type": "playback_changed", "status": "paused" }));
        assert!(!etat.en_lecture);
        etat.appliquer(&json!({
            "type": "position_sync",
            "position": { "position_ms": 0, "timestamp_ms": 0, "speed": 1.0 }
        }));
        assert!(etat.en_lecture);
        etat.appliquer(
            &json!({ "type": "playback_state", "status": "paused", "position": {
                "position_ms": 0, "timestamp_ms": 0, "speed": 0.0
            }}),
        );
        assert!(!etat.en_lecture);
    }
}
