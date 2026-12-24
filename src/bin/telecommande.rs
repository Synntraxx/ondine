//! Télécommande en ligne de commande pour Spotify Soloist.
//! Soloist joue le son ; ce programme le pilote par WebSocket.

use std::error::Error;
use std::io::{self, ErrorKind};
use std::net::TcpStream;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::Message;

const ADRESSE: &str = "127.0.0.1:9090";

const AIDE: &str = "\
Commandes :
  p          lecture
  s          pause
  n          morceau suivant
  b          morceau précédent
  v 0-100    volume
  i          infos sur la lecture en cours
  q          quitter";

/// Ce que l'utilisateur peut demander au clavier.
#[derive(Debug, PartialEq)]
enum Action {
    Envoyer(Value),
    Quitter,
    Rien,
    Invalide,
}

/// Transforme une ligne tapée au clavier en action.
fn lire_action(ligne: &str) -> Action {
    let mots: Vec<&str> = ligne.split_whitespace().collect();
    let commande = |nom: &str| Action::Envoyer(json!({ "type": "command", "command": nom }));

    match mots.as_slice() {
        [] => Action::Rien,
        ["p"] => commande("play"),
        ["s"] => commande("pause"),
        ["n"] => commande("skip_next"),
        ["b"] => commande("skip_prev"),
        ["i"] => commande("get_state"),
        ["q"] => Action::Quitter,
        ["v", valeur] => match valeur.parse::<u8>() {
            Ok(volume) if volume <= 100 => Action::Envoyer(
                json!({ "type": "command", "command": "set_volume", "volume": volume }),
            ),
            _ => Action::Invalide,
        },
        _ => Action::Invalide,
    }
}

/// « Titre - Artiste 1, Artiste 2 [3:30] », ou None si aucun morceau.
fn decrire_morceau(item: &Value) -> Option<String> {
    let infos = &item["decorations"];
    let mut texte = infos["identity"]["name"].as_str()?.to_string();

    let artistes: Vec<&str> = infos["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["entity"]["decorations"]["identity"]["name"].as_str())
        .collect();
    if !artistes.is_empty() {
        texte += &format!(" - {}", artistes.join(", "));
    }

    if let Some(ms) = infos["playback"]["duration_ms"].as_u64() {
        let secondes = ms / 1000;
        texte += &format!(" [{}:{:02}]", secondes / 60, secondes % 60);
    }
    Some(texte)
}

fn traduire_statut(statut: &str) -> &str {
    match statut {
        "playing" => "Lecture",
        "paused" => "Pause",
        "buffering" => "Chargement",
        "idle" => "Inactif",
        autre => autre,
    }
}

/// Texte à afficher pour un message de Soloist, ou None s'il ne nous intéresse pas.
fn decrire_evenement(evenement: &Value) -> Option<String> {
    match evenement["type"].as_str()? {
        "auth_state" if evenement["logged_in"] == false => Some(
            "Soloist n'est pas encore relié à ton compte : choisis-le dans la liste \
             des appareils de l'appli Spotify."
                .to_string(),
        ),
        "playback_state" => {
            let statut = traduire_statut(evenement["status"].as_str().unwrap_or("?"));
            let morceau =
                decrire_morceau(&evenement["item"]).unwrap_or_else(|| "aucun morceau".to_string());
            let volume = evenement["volume"]
                .as_u64()
                .map(|v| format!(" (volume {v})"))
                .unwrap_or_default();
            Some(format!("{statut} : {morceau}{volume}"))
        }
        "track_changed" => decrire_morceau(&evenement["item"]).map(|m| format!("Morceau : {m}")),
        "playback_changed" => evenement["status"]
            .as_str()
            .map(|s| traduire_statut(s).to_string()),
        "volume_changed" => evenement["volume"]
            .as_u64()
            .map(|v| format!("Volume : {v}")),
        "error" => Some(format!(
            "Erreur de Soloist : {}",
            evenement["message"].as_str().unwrap_or("inconnue")
        )),
        _ => None,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let flux = TcpStream::connect(ADRESSE).map_err(|e| {
        format!(
            "impossible de joindre Soloist sur {ADRESSE} ({e}). Est-il lancé avec --ws {ADRESSE} ?"
        )
    })?;
    let (mut socket, _) = tungstenite::client(format!("ws://{ADRESSE}/"), flux)
        .map_err(|e| format!("connexion WebSocket refusée : {e}"))?;
    // La lecture rend la main régulièrement pour qu'on puisse traiter le clavier.
    socket
        .get_mut()
        .set_read_timeout(Some(Duration::from_millis(100)))?;

    println!("Connecté à Soloist.\n{AIDE}\n");

    // Lire le clavier est bloquant : on le fait dans un thread à part.
    let (envoi, clavier) = mpsc::channel();
    thread::spawn(move || {
        for ligne in io::stdin().lines().map_while(Result::ok) {
            if envoi.send(ligne).is_err() {
                break;
            }
        }
    });

    loop {
        match clavier.try_recv() {
            Ok(ligne) => match lire_action(&ligne) {
                Action::Envoyer(commande) => socket.send(Message::text(commande.to_string()))?,
                Action::Quitter => break,
                Action::Invalide => println!("Commande inconnue.\n{AIDE}"),
                Action::Rien => {}
            },
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => break,
        }

        match socket.read() {
            Ok(Message::Text(texte)) => {
                let evenement: Value = serde_json::from_str(&texte)?;
                if let Some(description) = decrire_evenement(&evenement) {
                    println!("{description}");
                }
            }
            Ok(Message::Close(_)) => {
                println!("Soloist a fermé la connexion.");
                break;
            }
            Ok(_) => {}
            // Rien reçu pendant 100 ms : c'est normal.
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(format!("connexion à Soloist perdue : {e}").into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_valide_et_invalide() {
        assert_eq!(
            lire_action("v 40"),
            Action::Envoyer(json!({ "type": "command", "command": "set_volume", "volume": 40 }))
        );
        assert_eq!(lire_action("v 101"), Action::Invalide);
        assert_eq!(lire_action("v abc"), Action::Invalide);
    }

    #[test]
    fn decrit_un_morceau_complet() {
        let item = json!({ "decorations": {
            "identity": { "name": "Titre" },
            "creators": [
                { "entity": { "decorations": { "identity": { "name": "A" } } } },
                { "entity": { "decorations": { "identity": { "name": "B" } } } }
            ],
            "playback": { "duration_ms": 185000 }
        }});
        assert_eq!(decrire_morceau(&item).unwrap(), "Titre - A, B [3:05]");
    }

    #[test]
    fn aucun_morceau() {
        let etat = json!({ "type": "playback_state", "status": "idle" });
        assert_eq!(decrire_evenement(&etat).unwrap(), "Inactif : aucun morceau");
    }
}
