//! Les enceintes AirPlay, comme le HomePod : les trouver sur le réseau, et leur envoyer du son.
//!
//! Apple ne documente pas AirPlay 2. Les étapes et les valeurs viennent de deux projets libres :
//! pyatv (licence MIT, © Pierre Ståhl) et libairptp (licence MIT, © OwnTone). En bref : une
//! connexion chiffrée sert à commander l'enceinte, le son part dans des paquets séparés, et
//! l'enceinte règle son horloge sur celle du PC pour savoir quand les jouer.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use num_bigint::BigUint;
use plist::{Dictionary, Value};
use sha2::{Digest, Sha512};

type Resultat<T> = Result<T, Box<dyn std::error::Error>>;
pub type Son = [f32; 2];

pub const FREQUENCE: usize = 44_100;
/// Sons par paquet : c'est AirPlay qui l'impose.
pub const PAQUET: usize = 352;
/// Le son sort de l'enceinte une seconde et demie après son envoi, en millièmes de seconde.
/// Cela laisse le temps de redemander un paquet perdu en route.
pub const RETARD: f32 = (LATENCE + LATENCE_MIN) as f32 * 1000.0 / FREQUENCE as f32;
const LATENCE: u32 = 55_125;
/// Ce que l'enceinte ajoute d'elle-même : un quart de seconde.
const LATENCE_MIN: u32 = 11_025;
const PLUS_LA: &str = "elle ne répond plus";

// --- Trouver les enceintes ---

#[derive(Clone, Debug, PartialEq)]
pub struct Enceinte {
    /// Ne change pas, même si l'enceinte change d'adresse.
    pub id: String,
    pub nom: String,
    pub adresse: SocketAddr,
    /// Comprend la version longue de « voici ceux qui partagent l'horloge ».
    etendue: bool,
}

const SERVICE: &str = "_airplay._tcp.local";

/// Demande sur le réseau local qui parle AirPlay, et attend les réponses pendant `duree`.
pub fn chercher(duree: Duration) -> Vec<Enceinte> {
    let mut trouvees: Vec<Enceinte> = Vec::new();
    let Ok(prise) = UdpSocket::bind("0.0.0.0:0") else {
        return trouvees;
    };
    let _ = prise.set_read_timeout(Some(Duration::from_millis(100)));
    // Une question, de type PTR, en demandant de répondre directement à nous.
    let mut question = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for morceau in SERVICE.split('.') {
        question.push(morceau.len() as u8);
        question.extend(morceau.as_bytes());
    }
    question.extend([0, 0, 12, 0x80, 1]);
    let debut = Instant::now();
    let mut envoi: Option<Instant> = None;
    let mut tampon = [0; 9000];
    while debut.elapsed() < duree {
        if envoi.is_none_or(|e| e.elapsed() > Duration::from_millis(700)) {
            envoi = Some(Instant::now());
            let _ = prise.send_to(&question, (Ipv4Addr::new(224, 0, 0, 251), 5353));
        }
        if let Ok((taille, de)) = prise.recv_from(&mut tampon) {
            for enceinte in lire_annonce(&tampon[..taille], de.ip()).unwrap_or_default() {
                if !trouvees.iter().any(|e| e.id == enceinte.id) {
                    trouvees.push(enceinte);
                }
            }
        }
    }
    trouvees.sort_by(|a, b| a.nom.cmp(&b.nom));
    trouvees
}

/// Un nom DNS : des morceaux précédés de leur longueur, ou un renvoi plus haut dans le message.
fn lire_nom(message: &[u8], ou: &mut usize) -> Option<Vec<String>> {
    let mut morceaux = Vec::new();
    let mut place = *ou;
    let mut fin = None;
    // La limite évite de tourner en rond sur un message mal formé.
    for _ in 0..64 {
        let taille = usize::from(*message.get(place)?);
        match taille {
            0 => {
                *ou = fin.unwrap_or(place + 1);
                return Some(morceaux);
            }
            0xC0.. => {
                fin.get_or_insert(place + 2);
                place = (taille & 0x3F) << 8 | usize::from(*message.get(place + 1)?);
            }
            _ => {
                let texte = message.get(place + 1..place + 1 + taille)?;
                morceaux.push(String::from_utf8_lossy(texte).into_owned());
                place += 1 + taille;
            }
        }
    }
    None
}

fn lire_annonce(message: &[u8], de: IpAddr) -> Option<Vec<Enceinte>> {
    let nombre = |ou: usize| -> Option<usize> {
        Some(usize::from(*message.get(ou)?) << 8 | usize::from(*message.get(ou + 1)?))
    };
    let mut ou = 12;
    for _ in 0..nombre(4)? {
        lire_nom(message, &mut ou)?;
        ou += 4;
    }
    let mut ports = HashMap::new();
    let mut infos = HashMap::new();
    for _ in 0..nombre(6)? + nombre(8)? + nombre(10)? {
        let nom = lire_nom(message, &mut ou)?;
        let (genre, taille) = (nombre(ou)?, nombre(ou + 8)?);
        let donnees = ou + 10;
        ou = donnees + taille;
        let contenu = message.get(donnees..ou)?;
        if nom.len() < 2 || nom[1..].join(".") != SERVICE {
            continue;
        }
        match genre {
            33 => {
                ports.insert(nom[0].clone(), nombre(donnees + 4)? as u16);
            }
            16 => {
                let mut reste = contenu;
                let (mut id, mut capacites) = (String::new(), 0);
                while let Some((taille, suite)) = reste.split_first() {
                    let fin = usize::from(*taille).min(suite.len());
                    let texte = String::from_utf8_lossy(&suite[..fin]);
                    if let Some(texte) = texte.strip_prefix("deviceid=") {
                        id = texte.to_string();
                    } else if let Some(texte) = texte.strip_prefix("features=") {
                        capacites = lire_capacites(texte);
                    }
                    reste = &suite[fin..];
                }
                infos.insert(nom[0].clone(), (id, capacites));
            }
            _ => {}
        }
    }
    let enceintes = infos.into_iter().filter_map(|(nom, (id, capacites))| {
        let port = *ports.get(&nom)?;
        let sait = |bit: u32| capacites >> bit & 1 == 1;
        // Le son, notre horloge et la connexion sans code : il faut les trois.
        (!id.is_empty() && sait(9) && sait(41) && sait(48)).then(|| Enceinte {
            id,
            nom,
            adresse: SocketAddr::new(de, port),
            etendue: sait(52),
        })
    });
    Some(enceintes.collect())
}

/// « 0x4A7FCA00,0x3C354BD0 » : un bit par capacité, les 32 premiers d'abord.
fn lire_capacites(texte: &str) -> u64 {
    let mut moities = texte
        .split(',')
        .map(|m| u64::from_str_radix(m.trim().trim_start_matches("0x"), 16).unwrap_or(0));
    let bas = moities.next().unwrap_or(0);
    bas | moities.next().unwrap_or(0) << 32
}

// --- Chiffrement ---

fn sha(morceaux: &[&[u8]]) -> Vec<u8> {
    let mut h = Sha512::new();
    for m in morceaux {
        h.update(m);
    }
    h.finalize().to_vec()
}

fn hmac(cle: &[u8], message: &[u8]) -> Vec<u8> {
    let mut bloc = [0_u8; 128];
    if cle.len() > 128 {
        bloc[..64].copy_from_slice(&sha(&[cle]));
    } else {
        bloc[..cle.len()].copy_from_slice(cle);
    }
    let dedans = sha(&[&bloc.map(|o| o ^ 0x36), message]);
    sha(&[&bloc.map(|o| o ^ 0x5C), &dedans])
}

/// HKDF : tire une clé de 32 octets du secret partagé.
fn deriver(secret: &[u8], sel: &str, info: &str) -> [u8; 32] {
    let tire = hmac(sel.as_bytes(), secret);
    let cle = hmac(&tire, &[info.as_bytes(), &[1]].concat());
    cle[..32].try_into().unwrap()
}

/// Un sens de la conversation : une clé, et le numéro du prochain message.
struct Chiffre {
    cle: ChaCha20Poly1305,
    numero: u64,
}

impl Chiffre {
    fn new(cle: [u8; 32]) -> Self {
        Self {
            cle: ChaCha20Poly1305::new(&Key::from(cle)),
            numero: 0,
        }
    }

    fn nonce(&mut self) -> [u8; 12] {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.numero.to_le_bytes());
        self.numero += 1;
        nonce
    }

    fn fermer(&mut self, msg: &[u8], aad: &[u8]) -> Resultat<(Vec<u8>, [u8; 12])> {
        let nonce = self.nonce();
        let ferme = self
            .cle
            .encrypt(&Nonce::from(nonce), Payload { msg, aad })
            .map_err(|_| "chiffrement impossible")?;
        Ok((ferme, nonce))
    }

    fn ouvrir(&mut self, msg: &[u8], aad: &[u8]) -> Resultat<Vec<u8>> {
        let nonce = Nonce::from(self.nonce());
        self.cle
            .decrypt(&nonce, Payload { msg, aad })
            .map_err(|_| "réponse illisible".into())
    }
}

/// Le côté client de SRP : prouver qu'on connaît le code, sans jamais l'envoyer.
struct Preuve {
    publique: Vec<u8>,
    preuve: Vec<u8>,
    attendue: Vec<u8>,
    secret: Vec<u8>,
}

/// Le grand nombre premier de 3072 bits de la RFC 3526.
const PREMIER: &str = "\
FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74\
020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437\
4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED\
EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF05\
98DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB\
9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B\
E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF695581718\
3995497CEA956AE515D2261898FA051015728E5A8AAAC42DAD33170D04507A33\
A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7\
ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864\
D87602733EC86A64521F2B18177B200CBBE117577A615D6C770988C0BAD946E2\
08E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF";

fn prouver(prive: &[u8], code: &str, sel: &[u8], serveur: &[u8]) -> Resultat<Preuve> {
    const NOM: &str = "Pair-Setup";
    let n = BigUint::parse_bytes(PREMIER.as_bytes(), 16).unwrap();
    let g = BigUint::from(5_u8);
    let nombre = |octets: &[u8]| BigUint::from_bytes_be(octets);
    let complet = |x: &BigUint| {
        let octets = x.to_bytes_be();
        let mut long = vec![0; 384 - octets.len()];
        long.extend(octets);
        long
    };
    let a = nombre(prive);
    let publique = g.modpow(&a, &n);
    let b = nombre(serveur);
    if &b % &n == BigUint::ZERO {
        return Err("réponse invalide".into());
    }
    let k = nombre(&sha(&[&n.to_bytes_be(), &complet(&g)]));
    let u = nombre(&sha(&[&complet(&publique), &complet(&b)]));
    let x = nombre(&sha(&[sel, &sha(&[format!("{NOM}:{code}").as_bytes()])]));
    // (B - k·g^x)^(a + u·x), en restant positif.
    let base = (&b + &n - (&k * g.modpow(&x, &n)) % &n) % &n;
    let secret = sha(&[&base.modpow(&(&a + &u * &x), &n).to_bytes_be()]);
    let melange: Vec<u8> = sha(&[&n.to_bytes_be()])
        .iter()
        .zip(sha(&[&g.to_bytes_be()]))
        .map(|(x, y)| x ^ y)
        .collect();
    let (a, b) = (publique.to_bytes_be(), b.to_bytes_be());
    let preuve = sha(&[&melange, &sha(&[NOM.as_bytes()]), sel, &a, &b, &secret]);
    let attendue = sha(&[&a, &preuve, &secret]);
    Ok(Preuve {
        publique: a,
        preuve,
        attendue,
        secret,
    })
}

/// TLV : un numéro, une longueur, une valeur ; les longues sont coupées tous les 255 octets.
fn ecrire_tlv(champs: &[(u8, &[u8])]) -> Vec<u8> {
    let mut sortie = Vec::new();
    for (genre, valeur) in champs {
        for morceau in valeur.chunks(255) {
            sortie.extend([*genre, morceau.len() as u8]);
            sortie.extend(morceau);
        }
    }
    sortie
}

fn lire_tlv(mut octets: &[u8]) -> HashMap<u8, Vec<u8>> {
    let mut champs: HashMap<u8, Vec<u8>> = HashMap::new();
    while let [genre, taille, reste @ ..] = octets {
        let fin = usize::from(*taille).min(reste.len());
        champs.entry(*genre).or_default().extend(&reste[..fin]);
        octets = &reste[fin..];
    }
    champs
}

// --- Commander l'enceinte ---

/// Une connexion, en clair puis chiffrée, où passent des messages façon HTTP.
struct Ligne {
    flux: TcpStream,
    chiffres: Option<(Chiffre, Chiffre)>,
    /// Reçu et déchiffré, pas encore lu.
    recu: Vec<u8>,
}

struct Message {
    premiere: String,
    entetes: HashMap<String, String>,
    corps: Vec<u8>,
}

impl Ligne {
    fn ouvrir(adresse: SocketAddr, chiffres: Option<(Chiffre, Chiffre)>) -> Resultat<Self> {
        let flux = TcpStream::connect_timeout(&adresse, Duration::from_secs(4))?;
        flux.set_nodelay(true)?;
        flux.set_read_timeout(Some(Duration::from_secs(6)))?;
        flux.set_write_timeout(Some(Duration::from_secs(4)))?;
        Ok(Self {
            flux,
            chiffres,
            recu: Vec::new(),
        })
    }

    fn envoyer(&mut self, message: &[u8]) -> Resultat<()> {
        let Some((sortie, _)) = &mut self.chiffres else {
            return Ok(self.flux.write_all(message)?);
        };
        let mut tout = Vec::new();
        for bloc in message.chunks(1024) {
            let taille = (bloc.len() as u16).to_le_bytes();
            tout.extend(taille);
            tout.extend(sortie.fermer(bloc, &taille)?.0);
        }
        Ok(self.flux.write_all(&tout)?)
    }

    fn remplir(&mut self) -> Resultat<()> {
        if let Some((_, entree)) = &mut self.chiffres {
            let mut taille = [0; 2];
            self.flux.read_exact(&mut taille)?;
            let mut bloc = vec![0; usize::from(u16::from_le_bytes(taille)) + 16];
            self.flux.read_exact(&mut bloc)?;
            self.recu.extend(entree.ouvrir(&bloc, &taille)?);
        } else {
            let mut bloc = [0; 4096];
            let nombre = self.flux.read(&mut bloc)?;
            if nombre == 0 {
                return Err("l'enceinte a coupé la connexion".into());
            }
            self.recu.extend(&bloc[..nombre]);
        }
        Ok(())
    }

    fn lire(&mut self) -> Resultat<Message> {
        const LIMITE: usize = 1 << 20;
        let debut = loop {
            if let Some(fin) = self.recu.windows(4).position(|f| f == b"\r\n\r\n") {
                break fin;
            }
            if self.recu.len() > LIMITE {
                return Err("réponse trop longue".into());
            }
            self.remplir()?;
        };
        let texte = String::from_utf8_lossy(&self.recu[..debut]).into_owned();
        let mut lignes = texte.lines();
        let premiere = lignes.next().unwrap_or_default().to_string();
        let entetes: HashMap<String, String> = lignes
            .filter_map(|l| l.split_once(':'))
            .map(|(nom, valeur)| (nom.trim().to_lowercase(), valeur.trim().to_string()))
            .collect();
        let taille = entetes
            .get("content-length")
            .and_then(|t| t.parse().ok())
            .unwrap_or(0_usize);
        if taille > LIMITE {
            return Err("réponse trop longue".into());
        }
        while self.recu.len() < debut + 4 + taille {
            self.remplir()?;
        }
        let corps = self.recu[debut + 4..debut + 4 + taille].to_vec();
        self.recu.drain(..debut + 4 + taille);
        Ok(Message {
            premiere,
            entetes,
            corps,
        })
    }
}

fn hasard<const N: usize>() -> [u8; N] {
    let mut octets = [0; N];
    getrandom::fill(&mut octets).expect("Windows donne toujours du hasard");
    octets
}

fn uuid() -> String {
    let h: String = hasard::<16>().iter().map(|o| format!("{o:02X}")).collect();
    format!(
        "{}-{}-4{}-A{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..]
    )
}

struct Commandes {
    ligne: Ligne,
    numero: u32,
    session: u32,
    client: String,
    uri: String,
}

impl Commandes {
    fn demander(
        &mut self,
        methode: &str,
        uri: Option<&str>,
        entetes: &[(&str, &str)],
        corps: &[u8],
    ) -> Resultat<Vec<u8>> {
        let mut message = format!(
            "{methode} {} RTSP/1.0\r\nUser-Agent: AirPlay/550.10\r\nCSeq: {}\r\nDACP-ID: {}\r\n\
             Active-Remote: {}\r\nClient-Instance: {}\r\n",
            uri.unwrap_or(&self.uri),
            self.numero,
            self.client,
            self.session,
            self.client,
        );
        self.numero += 1;
        for (nom, valeur) in entetes {
            message += &format!("{nom}: {valeur}\r\n");
        }
        if !corps.is_empty() {
            message += &format!("Content-Length: {}\r\n", corps.len());
        }
        message += "\r\n";
        self.ligne.envoyer(&[message.as_bytes(), corps].concat())?;
        let reponse = self.ligne.lire()?;
        let code = reponse.premiere.split(' ').nth(1).unwrap_or_default();
        match code {
            "200" => Ok(reponse.corps),
            "403" | "470" => Err("elle refuse ce PC : regarde l'accès dans l'app Maison".into()),
            "453" => Err("elle est déjà occupée".into()),
            _ => Err(format!("elle a répondu {code} à {methode}").into()),
        }
    }

    fn plist(&mut self, methode: &str, corps: Value) -> Resultat<Vec<u8>> {
        let mut octets = Vec::new();
        corps.to_writer_binary(&mut octets)?;
        let genre = match methode {
            "SETPEERS" | "SETPEERSX" => "/peer-list-changed",
            _ => "application/x-apple-binary-plist",
        };
        self.demander(methode, None, &[("Content-Type", genre)], &octets)
    }

    fn preparer(&mut self, corps: Value) -> Resultat<Dictionary> {
        let reponse = self.plist("SETUP", corps)?;
        let valeur = Value::from_reader(std::io::Cursor::new(reponse))?;
        valeur
            .into_dictionary()
            .ok_or_else(|| "réponse inattendue".into())
    }

    /// Se met d'accord sur un secret, avec le code public des enceintes ouvertes à tous.
    fn appairer(&mut self) -> Resultat<Vec<u8>> {
        const CODE: &str = "3939";
        const OCTETS: (&str, &str) = ("Content-Type", "application/octet-stream");
        let entetes = [OCTETS, ("X-Apple-HKP", "4")];
        let verifier = |champs: &HashMap<u8, Vec<u8>>| match champs.get(&7) {
            None => Ok(()),
            Some(_) => Err("elle refuse ce PC : regarde l'accès dans l'app Maison"),
        };
        let demande = ecrire_tlv(&[(0, &[0]), (6, &[1]), (0x13, &[0x10])]);
        let reponse = self.demander("POST", Some("/pair-setup"), &entetes, &demande)?;
        let champs = lire_tlv(&reponse);
        verifier(&champs)?;
        let (Some(sel), Some(cle)) = (champs.get(&2), champs.get(&3)) else {
            return Err("réponse inattendue".into());
        };
        let preuve = prouver(&hasard::<32>(), CODE, sel, cle)?;
        let suite = ecrire_tlv(&[(6, &[3]), (3, &preuve.publique), (4, &preuve.preuve)]);
        let reponse = self.demander("POST", Some("/pair-setup"), &entetes, &suite)?;
        let champs = lire_tlv(&reponse);
        verifier(&champs)?;
        if champs.get(&4) != Some(&preuve.attendue) {
            return Err("réponse inattendue".into());
        }
        Ok(preuve.secret)
    }
}

// --- L'heure et le son ---

/// Le temps du PC, en nanosecondes. Il avance toujours : un réglage de Windows ne le dérange pas.
fn heure() -> u64 {
    static DEPART: OnceLock<Instant> = OnceLock::new();
    // Une base de quelques jours, comme un appareil allumé depuis un moment.
    let base = Duration::from_secs(500_000);
    (base + DEPART.get_or_init(Instant::now).elapsed()).as_nanos() as u64
}

/// Donne l'heure du PC aux enceintes, avec le protocole PTP (IEEE 1588).
///
/// C'est toujours nous qui écrivons en premier, d'un port fixe vers le même port en face : le
/// pare-feu de Windows laisse donc entrer les réponses, sans réglage à faire.
struct Horloge {
    id: u64,
    enceintes: Mutex<Vec<IpAddr>>,
    /// Combien de fois une enceinte a mesuré le trajet : la preuve qu'elle nous suit.
    questions: AtomicU32,
}

const PORT_EXACT: u16 = 319;
const PORT_GENERAL: u16 = 320;

impl Horloge {
    /// Une seule pour toutes les enceintes : les deux ports ne se partagent pas.
    fn commune() -> Resultat<Arc<Self>> {
        static COMMUNE: Mutex<Weak<Horloge>> = Mutex::new(Weak::new());
        let mut commune = COMMUNE.lock().unwrap();
        if let Some(horloge) = commune.upgrade() {
            return Ok(horloge);
        }
        // La précédente finit peut-être de s'arrêter.
        let mut essais = 0;
        let ouvrir = |port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port));
        let (exact, general) = loop {
            match (ouvrir(PORT_EXACT), ouvrir(PORT_GENERAL)) {
                (Ok(exact), Ok(general)) => break (exact, general),
                _ if essais < 10 => {
                    essais += 1;
                    thread::sleep(Duration::from_millis(100));
                }
                _ => return Err("un autre programme utilise déjà AirPlay sur ce PC".into()),
            }
        };
        let horloge = Arc::new(Self {
            id: u64::from_le_bytes(hasard()) | 0xFFFF_0000_0000_0000,
            enceintes: Mutex::default(),
            questions: AtomicU32::new(0),
        });
        // Les fils gardent un lien faible : l'horloge s'arrête avec la dernière enceinte.
        for (prise, reponses) in [
            (exact.try_clone()?, general.try_clone()?),
            (general.try_clone()?, general.try_clone()?),
        ] {
            prise.set_read_timeout(Some(Duration::from_millis(300)))?;
            let horloge = Arc::downgrade(&horloge);
            thread::spawn(move || ecouter(&horloge, &prise, &reponses));
        }
        let lien = Arc::downgrade(&horloge);
        thread::spawn(move || battre(&lien, &exact, &general));
        *commune = Arc::downgrade(&horloge);
        Ok(horloge)
    }

    /// Un message PTP : l'en-tête, la date, puis la suite.
    fn message(
        &self,
        genre: u8,
        drapeaux: u16,
        numero: u16,
        rythme: u8,
        date: u64,
        suite: &[u8],
    ) -> Vec<u8> {
        let mut m = vec![genre | 0x10, 2];
        m.extend((44 + suite.len() as u16).to_be_bytes());
        m.extend([0, 0]);
        m.extend(drapeaux.to_be_bytes());
        m.extend([0; 12]);
        m.extend(self.id.to_be_bytes());
        m.extend([0x80, 5]);
        m.extend(numero.to_be_bytes());
        m.extend([0, rythme]);
        m.extend(&(date / 1_000_000_000).to_be_bytes()[2..]);
        m.extend(((date % 1_000_000_000) as u32).to_be_bytes());
        m.extend(suite);
        m
    }
}

const SEUL: u16 = 0x0408;
const SUIVI: u16 = 0x0608;

/// Annonce l'horloge chaque seconde, et envoie l'heure huit fois par seconde.
fn battre(horloge: &Weak<Horloge>, exact: &UdpSocket, general: &UdpSocket) {
    let mut numero = 0_u16;
    while let Some(horloge) = horloge.upgrade() {
        let enceintes = horloge.enceintes.lock().unwrap().clone();
        let envoyer = |prise: &UdpSocket, port, message: &[u8]| {
            for enceinte in &enceintes {
                let _ = prise.send_to(message, (*enceinte, port));
            }
        };
        let id = horloge.id.to_be_bytes();
        if numero.is_multiple_of(8) {
            // Une horloge très précise, pour que l'enceinte choisisse la nôtre.
            let mut annonce = vec![0, 0, 0, 128, 6, 0x21, 0x43, 0x6A, 128];
            annonce.extend(id);
            annonce.extend([0, 0, 0x20, 0, 8, 0, 8]);
            annonce.extend(id);
            let message = horloge.message(0x0B, SEUL, numero / 8, 0, 0, &annonce);
            envoyer(general, PORT_GENERAL, &message);
            // La même chose que les iPhone, sans signification connue. Ce message n'a pas de
            // date : ses dix octets désignent « tout le monde ».
            let mut signal = vec![0, 3, 0, 22, 0, 0x0D, 0x93, 0, 0, 1, 0, 0, 3, 1];
            signal.resize(26, 0);
            signal.extend([0, 3, 0, 32, 0, 0x0D, 0x93, 0, 0, 5, 0, 0, 3, 1]);
            signal.resize(62, 0);
            let mut message = horloge.message(0x0C, SEUL, numero / 8, 0x80, 0, &signal);
            message[32] = 5;
            envoyer(general, PORT_GENERAL, &message);
        }
        // Un top, puis l'heure exacte à laquelle il est parti.
        let top = horloge.message(0, SUIVI, numero, 0xFD, 0, &[]);
        let date = heure();
        envoyer(exact, PORT_EXACT, &top);
        let mut suite = vec![0, 3, 0, 28, 0, 0x80, 0xC2, 0, 0, 1];
        suite.resize(32, 0);
        suite.extend([0, 3, 0, 16, 0, 0x0D, 0x93, 0, 0, 4]);
        suite.extend(id);
        suite.extend([0, 0]);
        let message = horloge.message(8, SEUL, numero, 0xFD, date, &suite);
        envoyer(general, PORT_GENERAL, &message);
        numero = numero.wrapping_add(1);
        drop(horloge);
        thread::sleep(Duration::from_millis(125));
    }
}

/// L'enceinte mesure le temps du trajet : on lui dit quand sa question est arrivée.
fn ecouter(horloge: &Weak<Horloge>, prise: &UdpSocket, general: &UdpSocket) {
    let mut recu = [0; 512];
    loop {
        let lu = prise.recv_from(&mut recu);
        let date = heure();
        let Some(horloge) = horloge.upgrade() else {
            return;
        };
        let Ok((44.., de)) = lu else {
            continue;
        };
        if !horloge.enceintes.lock().unwrap().contains(&de.ip()) {
            continue;
        }

        let numero = u16::from_be_bytes([recu[30], recu[31]]);
        let demandeur = &recu[20..30];
        match recu[0] & 0x0F {
            1 => {
                horloge.questions.fetch_add(1, Ordering::Relaxed);
                let message = horloge.message(9, SUIVI, numero, 0xFD, date, demandeur);
                let _ = general.send_to(&message, (de.ip(), PORT_GENERAL));
            }
            2 => {
                let message = horloge.message(3, SUIVI, numero, 0xFD, date, demandeur);
                let _ = prise.send_to(&message, (de.ip(), PORT_EXACT));
                let message = horloge.message(10, SEUL, numero, 0xFD, heure(), demandeur);
                let _ = general.send_to(&message, (de.ip(), PORT_GENERAL));
            }
            _ => {}
        }
    }
}

/// Les derniers paquets envoyés : l'enceinte redemande ceux que le Wi-Fi a perdus.
type Gardes = Arc<Mutex<VecDeque<(u16, Vec<u8>)>>>;

/// Une enceinte qui suit notre horloge ; elle est retirée quand on l'oublie.
struct Inscription(Arc<Horloge>, IpAddr);

impl Drop for Inscription {
    fn drop(&mut self) {
        let mut enceintes = self.0.enceintes.lock().unwrap();
        if let Some(place) = enceintes.iter().position(|e| *e == self.1) {
            enceintes.remove(place);
        }
    }
}

fn dictionnaire<const N: usize>(champs: [(&str, Value); N]) -> Value {
    let champs = champs.map(|(nom, valeur)| (nom.to_string(), valeur));
    Value::Dictionary(champs.into_iter().collect())
}

/// Une enceinte à qui l'on envoie du son.
pub struct Diffusion {
    /// Les volumes à régler, envoyés par un fil à part : le son ne doit jamais attendre.
    ordres: Option<mpsc::Sender<f32>>,
    fil: Option<thread::JoinHandle<()>>,
    probleme: Arc<Mutex<Option<String>>>,
    session: u32,
    /// Le compte des questions à l'ouverture, et si l'enceinte en a posé une depuis.
    questions: u32,
    suivie: bool,
    horloge: Inscription,
    chiffre: Chiffre,
    son: UdpSocket,
    controle: UdpSocket,
    adresse_controle: SocketAddr,
    gardes: Gardes,
    fini: Arc<AtomicBool>,
    paquet: u16,
    /// Numéro du prochain son, dans le compte de l'enceinte.
    temps: u32,
    debut: Instant,
    envoyes: u64,
    synchro: Option<Instant>,
    volume: Option<f32>,
}

impl Diffusion {
    pub fn ouvrir(enceinte: &Enceinte) -> Resultat<Self> {
        let ligne = Ligne::ouvrir(enceinte.adresse, None)?;
        let ici = ligne.flux.local_addr()?.ip();
        let labas = enceinte.adresse.ip();
        let session = u32::from_le_bytes(hasard());
        let mut commandes = Commandes {
            ligne,
            numero: 0,
            session,
            client: format!("{:X}", u64::from_le_bytes(hasard())),
            uri: format!("rtsp://{ici}/{session}"),
        };
        // Sans cette première question, un HomePod ne répond pas à la suite.
        commandes.demander("GET", Some("/info"), &[], &[])?;
        let secret = commandes.appairer()?;
        let cle = |sel, info| Chiffre::new(deriver(&secret, sel, info));
        commandes.ligne.chiffres = Some((
            cle("Control-Salt", "Control-Write-Encryption-Key"),
            cle("Control-Salt", "Control-Read-Encryption-Key"),
        ));

        let fini = Arc::new(AtomicBool::new(false));
        let gardes = Gardes::default();
        let horloge = Horloge::commune()?;
        horloge.enceintes.lock().unwrap().push(labas);
        // Dès maintenant dans la structure : en cas d'erreur, elle retirera l'enceinte.
        let horloge = Inscription(horloge, labas);
        let controle = UdpSocket::bind((ici, 0))?;
        let mac = "AA:BB:CC:DD:EE:FF";
        let pair = |id: String, horloge: u64, adresse: IpAddr| {
            dictionnaire([
                ("ID", id.into()),
                ("DeviceType", 0.into()),
                ("ClockID", (horloge as i64).into()),
                ("SupportsClockPortMatchingOverride", false.into()),
                ("Addresses", Value::Array(vec![adresse.to_string().into()])),
            ])
        };
        let nous = pair(uuid(), horloge.0.id, ici);
        let demande = dictionnaire([
            ("deviceID", Value::from(mac)),
            ("sessionUUID", uuid().into()),
            ("groupUUID", uuid().into()),
            ("timingProtocol", "PTP".into()),
            ("timingPeerInfo", nous.clone()),
            ("timingPeerList", Value::Array(vec![nous.clone()])),
            ("isMultiSelectAirPlay", true.into()),
            ("groupContainsGroupLeader", false.into()),
            ("macAddress", mac.into()),
            ("model", "iPhone14,3".into()),
            ("name", "Ondine".into()),
            ("osBuildVersion", "20F66".into()),
            ("osName", "iPhone OS".into()),
            ("osVersion", "16.5".into()),
            ("senderSupportsRelay", false.into()),
            ("sourceVersion", "690.7.1".into()),
            ("statsCollectionEnabled", false.into()),
        ]);
        let reponse = commandes.preparer(demande)?;

        let port = |d: &Dictionary, nom: &str| {
            d.get(nom)
                .and_then(Value::as_unsigned_integer)
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p != 0)
        };

        if let Some(port) = port(&reponse, "eventPort") {
            let chiffres = (
                cle("Events-Salt", "Events-Read-Encryption-Key"),
                cle("Events-Salt", "Events-Write-Encryption-Key"),
            );
            let ligne = Ligne::ouvrir(SocketAddr::new(labas, port), Some(chiffres))?;
            repondre(ligne, fini.clone());
        }

        commandes.demander("RECORD", None, &[], &[])?;
        let (methode, liste) = if enceinte.etendue {
            ("SETPEERSX", vec![nous, pair(uuid(), 0, labas)])
        } else {
            let adresses = [labas, ici].map(|a| a.to_string().into());
            ("SETPEERS", adresses.to_vec())
        };
        commandes.plist(methode, Value::Array(liste))?;

        let cle_son: [u8; 32] = hasard();
        let flux = dictionnaire([
            ("audioFormat", Value::from(0x800)),
            ("audioMode", "default".into()),
            ("controlPort", controle.local_addr()?.port().into()),
            ("ct", 1.into()),
            ("isMedia", true.into()),
            ("latencyMax", 88_200.into()),
            ("latencyMin", LATENCE_MIN.into()),
            ("shk", Value::Data(cle_son.to_vec())),
            ("spf", (PAQUET as u64).into()),
            ("sr", (FREQUENCE as u64).into()),
            ("type", 0x60.into()),
            ("supportsDynamicStreamID", false.into()),
            ("streamConnectionID", session.into()),
        ]);
        let demande = dictionnaire([("streams", Value::Array(vec![flux]))]);
        let reponse = commandes.preparer(demande)?;
        let flux = reponse
            .get("streams")
            .and_then(Value::as_array)
            .and_then(|s| s.first())
            .and_then(Value::as_dictionary)
            .ok_or("réponse inattendue")?;
        let (Some(port_son), Some(port_controle)) =
            (port(flux, "dataPort"), port(flux, "controlPort"))
        else {
            return Err("réponse inattendue".into());
        };
        let son = UdpSocket::bind((ici, 0))?;
        son.connect((labas, port_son))?;
        renvoyer(controle.try_clone()?, labas, gardes.clone(), fini.clone());

        let (ordres, recus) = mpsc::channel();
        let probleme = Arc::new(Mutex::new(None));
        let noter = probleme.clone();
        let fil = thread::spawn(move || {
            if let Err(erreur) = garder_le_contact(commandes, &recus) {
                // Un problème de réseau : le détail de Windows, long et en anglais, n'aide pas.
                let muet = erreur.is::<std::io::Error>();
                let texte = if muet {
                    PLUS_LA.into()
                } else {
                    erreur.to_string()
                };
                *noter.lock().unwrap() = Some(texte);
            }
        });
        Ok(Self {
            ordres: Some(ordres),
            fil: Some(fil),
            probleme,
            session,
            questions: horloge.0.questions.load(Ordering::Relaxed),
            suivie: false,
            horloge,
            chiffre: Chiffre::new(cle_son),
            son,
            controle,
            adresse_controle: SocketAddr::new(labas, port_controle),
            gardes,
            fini,
            paquet: u16::from_le_bytes(hasard()),
            temps: u32::from_le_bytes(hasard()),
            debut: Instant::now(),
            envoyes: 0,
            synchro: None,
            volume: None,
        })
    }

    /// Le volume de l'enceinte elle-même, de 0 à 1.
    pub fn regler_volume(&mut self, volume: f32) {
        if self.volume.is_none_or(|v| (v - volume).abs() > 0.004) {
            self.volume = Some(volume);
            let _ = self.ordres.as_ref().map(|o| o.send(volume));
        }
    }

    /// Tout va bien ? À demander de temps en temps.
    pub fn verifier(&mut self) -> Resultat<()> {
        if let Some(probleme) = self.probleme.lock().unwrap().clone() {
            return Err(probleme.into());
        }
        self.suivie |= self.horloge.0.questions.load(Ordering::Relaxed) != self.questions;
        if !self.suivie && self.debut.elapsed() > Duration::from_secs(12) {
            return Err("ses messages n'arrivent pas, sûrement à cause d'un pare-feu".into());
        }
        // Le PC sort de veille : tout est à refaire.
        if self.manquants() > 1000 {
            return Err(PLUS_LA.into());
        }
        Ok(())
    }

    /// Combien de paquets il faudrait avoir envoyés en plus à cet instant.
    pub fn manquants(&self) -> usize {
        let voulus = self.debut.elapsed().as_secs_f64() * FREQUENCE as f64;
        ((voulus as u64).saturating_sub(self.envoyes) / PAQUET as u64) as usize
    }

    /// Envoie un paquet de `PAQUET` sons.
    pub fn envoyer(&mut self, sons: &[Son]) -> Resultat<()> {
        debug_assert_eq!(sons.len(), PAQUET);
        let premier = self.synchro.is_none();
        if self
            .synchro
            .is_none_or(|s| s.elapsed() > Duration::from_secs(1))
        {
            self.synchro = Some(Instant::now());
            // « Tel son doit sortir à telle heure » : ce qui part maintenant attendra la latence.
            let du = self.envoyes as f64 / FREQUENCE as f64 - self.debut.elapsed().as_secs_f64();
            let quand = heure().saturating_add_signed((du * 1e9) as i64);
            let mut message = vec![if premier { 0x90 } else { 0x80 }, 0xD7, 0, 6];
            message.extend(self.temps.wrapping_sub(LATENCE).to_be_bytes());
            message.extend(quand.to_be_bytes());
            message.extend(self.temps.wrapping_sub(LATENCE_MIN).to_be_bytes());
            message.extend(self.horloge.0.id.to_be_bytes());
            self.controle.send_to(&message, self.adresse_controle)?;
        }
        let mut entete = [0; 12];
        entete[..2].copy_from_slice(&[0x80, if premier { 0xE0 } else { 0x60 }]);
        entete[2..4].copy_from_slice(&self.paquet.to_be_bytes());
        entete[4..8].copy_from_slice(&self.temps.to_be_bytes());
        entete[8..].copy_from_slice(&self.session.to_be_bytes());
        let pcm: Vec<u8> = sons
            .iter()
            .flatten()
            .flat_map(|v| ((v.clamp(-1.0, 1.0) * 32_767.0).round() as i16).to_be_bytes())
            .collect();
        let (ferme, nonce) = self.chiffre.fermer(&pcm, &entete[4..])?;
        let message = [&entete[..], &ferme, &nonce[4..]].concat();
        // Un paquet perdu en route sera redemandé.
        let _ = self.son.send(&message);
        {
            let mut gardes = self.gardes.lock().unwrap();
            gardes.push_back((self.paquet, message));
            if gardes.len() > 1000 {
                gardes.pop_front();
            }
        }
        self.paquet = self.paquet.wrapping_add(1);
        self.temps = self.temps.wrapping_add(PAQUET as u32);
        self.envoyes += PAQUET as u64;
        Ok(())
    }
}

impl Drop for Diffusion {
    fn drop(&mut self) {
        // Le fil dit au revoir à l'enceinte, puis s'arrête.
        self.ordres = None;
        if let Some(fil) = self.fil.take() {
            let _ = fil.join();
        }
        self.fini.store(true, Ordering::SeqCst);
    }
}

/// Règle le volume, et donne des nouvelles : sans elles, l'enceinte finirait par couper.
fn garder_le_contact(mut commandes: Commandes, ordres: &mpsc::Receiver<f32>) -> Resultat<()> {
    loop {
        match ordres.recv_timeout(Duration::from_secs(2)) {
            Ok(volume) => {
                // Pendant qu'on tire le curseur, seul le dernier compte.
                let volume = ordres.try_iter().last().unwrap_or(volume);
                // De -30 à 0 décibels ; -144 coupe le son.
                let decibels = if volume < 0.005 {
                    -144.0
                } else {
                    volume.min(1.0) * 30.0 - 30.0
                };
                let corps = format!("volume: {decibels:.2}\r\n");
                let genre = ("Content-Type", "text/parameters");
                commandes.demander("SET_PARAMETER", None, &[genre], corps.as_bytes())?;
            }
            Err(RecvTimeoutError::Timeout) => {
                commandes.demander("POST", Some("/feedback"), &[], &[])?;
            }
            Err(RecvTimeoutError::Disconnected) => {
                let court = Some(Duration::from_secs(1));
                let _ = commandes.ligne.flux.set_read_timeout(court);
                let session = commandes.session.to_string();
                let entetes = [("Session", session.as_str())];
                let _ = commandes.demander("TEARDOWN", None, &entetes, &[]);
                return Ok(());
            }
        }
    }
}

/// Renvoie les paquets que l'enceinte n'a pas reçus.
fn renvoyer(prise: UdpSocket, labas: IpAddr, gardes: Gardes, fini: Arc<AtomicBool>) {
    let _ = prise.set_read_timeout(Some(Duration::from_millis(500)));
    thread::spawn(move || {
        let mut recu = [0; 128];
        while !fini.load(Ordering::SeqCst) {
            let Ok((8.., de)) = prise.recv_from(&mut recu) else {
                continue;
            };
            if de.ip() != labas || recu[1] & 0x7F != 0x55 {
                continue;
            }
            let premier = u16::from_be_bytes([recu[4], recu[5]]);
            let nombre = u16::from_be_bytes([recu[6], recu[7]]);

            let gardes = gardes.lock().unwrap();
            for (numero, paquet) in gardes.iter() {
                if numero.wrapping_sub(premier) < nombre {
                    let message = [&[0x80, 0xD6], &paquet[2..4], paquet].concat();
                    let _ = prise.send_to(&message, de);
                }
            }
        }
    });
}

/// L'enceinte envoie aussi des messages (un appui dessus, par exemple) : on dit « bien reçu ».
fn repondre(mut ligne: Ligne, fini: Arc<AtomicBool>) {
    // Fermer cette ligne débloque la lecture en attente.
    let arret = ligne.flux.try_clone();
    let _ = ligne.flux.set_read_timeout(None);
    let fin = fini.clone();
    thread::spawn(move || {
        while let Ok(message) = ligne.lire() {
            let mut reponse =
                String::from("RTSP/1.0 200 OK\r\nContent-Length: 0\r\nAudio-Latency: 0\r\n");
            for nom in ["CSeq", "Server"] {
                if let Some(valeur) = message.entetes.get(&nom.to_lowercase()) {
                    reponse += &format!("{nom}: {valeur}\r\n");
                }
            }
            if ligne.envoyer((reponse + "\r\n").as_bytes()).is_err() {
                break;
            }
        }
    });
    if let Ok(flux) = arret {
        thread::spawn(move || {
            while !fin.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(500));
            }
            let _ = flux.shutdown(std::net::Shutdown::Both);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'exemple de la RFC 5869 n'existe qu'en SHA-256 : on vérifie HMAC avec la RFC 4231.
    #[test]
    fn hmac_de_la_rfc() {
        let resultat = hmac(b"Jefe", b"what do ya want for nothing?");
        let texte: String = resultat[..8].iter().map(|o| format!("{o:02x}")).collect();
        assert_eq!(texte, "164b7a7bfcf819e2");
    }

    #[test]
    fn tlv_long() {
        let long = vec![7; 384];
        let octets = ecrire_tlv(&[(6, &[3]), (3, &long)]);
        assert_eq!(octets.len(), 3 + 384 + 4);
        let champs = lire_tlv(&octets);
        assert_eq!(champs[&6], [3]);
        assert_eq!(champs[&3], long);
    }

    /// Joue le rôle de l'enceinte : les deux doivent trouver le même secret.
    #[test]
    fn le_secret_est_le_meme_des_deux_cotes() {
        let n = BigUint::parse_bytes(PREMIER.as_bytes(), 16).unwrap();
        let g = BigUint::from(5_u8);
        let sel = [9; 16];
        let nombre = |o: &[u8]| BigUint::from_bytes_be(o);
        let x = nombre(&sha(&[&sel, &sha(&[b"Pair-Setup:3939"])]));
        let v = g.modpow(&x, &n);
        let mut g_long = vec![0; 383];
        g_long.push(5);
        let k = nombre(&sha(&[&n.to_bytes_be(), &g_long]));
        let b = nombre(&[3; 32]);
        let publique = (&k * &v + g.modpow(&b, &n)) % &n;
        let publique = publique.to_bytes_be();
        let client = prouver(&[5; 32], "3939", &sel, &publique).unwrap();
        let long = |o: &[u8]| [vec![0; 384 - o.len()], o.to_vec()].concat();
        let u = nombre(&sha(&[&long(&client.publique), &long(&publique)]));
        let s = (nombre(&client.publique) * v.modpow(&u, &n)).modpow(&b, &n);
        assert_eq!(client.secret, sha(&[&s.to_bytes_be()]));
    }

    #[test]
    fn lit_une_annonce() {
        let mut m = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 2];
        let nom = |m: &mut Vec<u8>, texte: &str| {
            m.push(texte.len() as u8);
            m.extend(texte.as_bytes());
        };
        // PTR : le nom du service, en position 12, puis « Salon » suivi d'un renvoi.
        for morceau in SERVICE.split('.') {
            nom(&mut m, morceau);
        }
        m.extend([0, 0, 12, 0, 1, 0, 0, 0, 9, 0, 8]);
        let salon = m.len() as u8;
        nom(&mut m, "Salon");
        m.extend([0xC0, 12]);
        m.extend([
            0xC0, salon, 0, 33, 0, 1, 0, 0, 0, 9, 0, 7, 0, 0, 0, 0, 0x1B, 0x58, 0,
        ]);
        m.extend([0xC0, salon, 0, 16, 0, 1, 0, 0, 0, 9, 0, 46]);
        nom(&mut m, "deviceid=AA:BB");
        nom(&mut m, "features=0x4A7FCA00,0x3C354BD0");
        let de: IpAddr = [192, 168, 1, 9].into();
        let trouvees = lire_annonce(&m, de).unwrap();
        assert_eq!(trouvees.len(), 1);
        assert_eq!(trouvees[0].nom, "Salon");
        assert_eq!(trouvees[0].id, "AA:BB");
        assert!(trouvees[0].etendue);
        // Une vieille enceinte, sans notre horloge : on ne la propose pas.
        let place = m.len() - 8;
        m[place..].copy_from_slice(b"00000000");
        assert!(lire_annonce(&m, de).unwrap().is_empty());

        assert_eq!(trouvees[0].adresse, SocketAddr::new(de, 7000));
        // Coupé n'importe où, un message ne doit rien casser.
        for fin in 0..m.len() {
            let _ = lire_annonce(&m[..fin], de);
        }
    }

    /// Joue quatre secondes de son doux sur la première enceinte trouvée.
    #[test]
    #[ignore = "joue du son sur une enceinte"]
    fn essai_enceinte() {
        let enceintes = chercher(Duration::from_secs(3));
        println!("trouvées : {enceintes:?}");
        let mut d = Diffusion::ouvrir(&enceintes[0]).unwrap();
        println!("connectée");
        d.regler_volume(0.25);
        let mut n = 0_usize;
        while n < FREQUENCE * 6 {
            for _ in 0..d.manquants() {
                let sons: Vec<Son> = (0..PAQUET)
                    .map(|i| {
                        let t = (n + i) as f32 / FREQUENCE as f32;
                        let force = (t / 0.5).min((4.0 - t) / 0.5).clamp(0.0, 1.0) * 0.06;
                        let note = |f: f32| (t * f * std::f32::consts::TAU).sin();
                        [(note(440.0) + note(554.37) + note(659.25)) * force; 2]
                    })
                    .collect();
                d.envoyer(&sons).unwrap();
                n += PAQUET;
            }
            thread::sleep(Duration::from_millis(5));
        }
        println!("{} paquets envoyés sans erreur", d.envoyes / PAQUET as u64);
        d.verifier().unwrap();
        let questions = d.horloge.0.questions.load(Ordering::Relaxed);
        println!("elle a suivi notre horloge {questions} fois");
        assert!(questions > 5);
    }
}
