//! L'ordre voulu de la file d'attente.
//!
//! Soloist sait seulement ajouter un titre à sa file, ni en déplacer ni en retirer. Ondine garde
//! donc l'ordre choisi ici, et guide Soloist : un peu avant la fin d'un morceau, elle ajoute le
//! bon titre en tête de sa file, qui passe avant le reste. Un titre retiré qui démarre quand même
//! est passé aussitôt.

use crate::soloist::Morceau;

/// Un titre de la file de Soloist. `uid` le distingue d'un autre passage du même morceau.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entree {
    pub uid: String,
    pub morceau: Morceau,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Commande {
    Ajouter(String),
    Suivant,
}

/// Le titre ajouté pour passer ensuite.
#[derive(Clone, Debug)]
struct Pousse {
    uri: String,
    quand: u64,
    /// Soloist l'a bien mis dans sa file.
    vu: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Ordre {
    /// La file de Soloist.
    reelle: Vec<Entree>,
    /// Celle qu'on veut. None : la même.
    voulue: Option<Vec<Entree>>,
    /// Titres de la file de Soloist qu'il ne faut pas jouer : retirés, ou déjà passés autrement.
    ecartes: Vec<Entree>,
    /// Les derniers titres joués, le plus récent à la fin.
    joues: Vec<String>,
    /// Le premier de la file de Soloist, avant son dernier changement.
    tete_avant: String,
    pousse: Option<Pousse>,
    /// Il faut quitter le morceau en cours pour le premier de la file voulue.
    passer: bool,
    /// Moment du dernier saut demandé.
    saut: Option<u64>,
    /// Sauts depuis le dernier bon titre.
    sauts: usize,
}

/// On ajoute le titre suivant quand il reste moins que ça.
const AVANCE: u64 = 20_000;
/// Sans réponse de Soloist après ce temps, on lui rend la main.
const PATIENCE: u64 = 5_000;
/// Jusqu'à ce nombre de titres écartés d'affilée, on les passe un par un.
const PROCHES: usize = 5;
const SAUTS_MAX: usize = 60;

impl Ordre {
    pub fn actif(&self) -> bool {
        self.voulue.is_some()
    }

    /// Ce qu'il faut montrer.
    pub fn file(&self) -> Vec<Morceau> {
        let entrees = self.voulue.as_ref().unwrap_or(&self.reelle);
        entrees.iter().map(|e| e.morceau.clone()).collect()
    }

    /// Soloist reprend son propre ordre.
    pub fn oublier(&mut self) {
        self.voulue = None;
        self.ecartes.clear();
        self.pousse = None;
        self.passer = false;
        self.saut = None;
        self.sauts = 0;
    }

    /// Les deux ordres sont redevenus les mêmes ?
    fn simplifier(&mut self) {
        if let Some(voulue) = &self.voulue
            && !self.passer
            && self.pousse.is_none()
            // Un écarté peut se trouver plus loin que ce que Soloist montre.
            && self.ecartes.is_empty()
            && !self.reelle.is_empty()
            && voulue.len() == self.reelle.len()
            && voulue.iter().zip(&self.reelle).all(|(a, b)| a.uid == b.uid)
        {
            self.oublier();
        }
    }

    /// Déplace un titre. `vers` : sa place une fois retiré de l'ancienne.
    /// `uri` évite de toucher au mauvais, si la file a avancé entre-temps.
    pub fn deplacer(&mut self, de: usize, vers: usize, uri: &str) {
        let voulue = self.voulue.get_or_insert_with(|| self.reelle.clone());
        if voulue.get(de).is_some_and(|e| e.morceau.uri == uri) {
            let entree = voulue.remove(de);
            voulue.insert(vers.min(voulue.len()), entree);
        }
        self.simplifier();
    }

    pub fn retirer(&mut self, i: usize, uri: &str) {
        let voulue = self.voulue.get_or_insert_with(|| self.reelle.clone());
        if voulue.get(i).is_some_and(|e| e.morceau.uri == uri) {
            let entree = voulue.remove(i);
            self.ecartes.push(entree);
        }
        self.simplifier();
    }

    /// Soloist envoie sa file.
    pub fn recevoir(&mut self, nouvelle: Vec<Entree>) {
        if let Some(premier) = self.reelle.first() {
            self.tete_avant = premier.morceau.uri.clone();
        }
        let ancienne = std::mem::replace(&mut self.reelle, nouvelle);
        let Some(mut voulue) = self.voulue.take() else {
            return;
        };
        let presents: Vec<&str> = self.reelle.iter().map(|e| e.uid.as_str()).collect();
        let absent = |e: &Entree| !presents.contains(&e.uid.as_str());
        let mut connus = 0;
        let mut dernier: Option<String> = None;
        let mut nouveaux: Vec<(Option<String>, Entree)> = Vec::new();
        for entree in &self.reelle {
            let connue = |e: &&mut Entree| e.uid == entree.uid;
            let meme = |e: &Entree| e.morceau.uri == entree.morceau.uri && absent(e);
            if voulue.iter_mut().find(connue).is_some()
                || self.ecartes.iter_mut().find(connue).is_some()
            {
                connus += 1;
            } else if let Some(pousse) = &mut self.pousse
                && !pousse.vu
                && pousse.uri == entree.morceau.uri
                && let Some(premier) = voulue.first_mut()
                && premier.morceau.uri == pousse.uri
            {
                // Celui qu'on vient d'ajouter : l'original, plus loin, ne servira plus.
                pousse.vu = true;
                let original = std::mem::replace(premier, entree.clone());
                self.ecartes.push(original);
                connus += 1;
            } else if let Some(e) = voulue.iter_mut().find(|e| meme(e)) {
                // Le même titre, renommé par Soloist.
                e.uid = entree.uid.clone();
                connus += 1;
            } else if let Some(e) = self.ecartes.iter_mut().find(|e| meme(e)) {
                e.uid = entree.uid.clone();
                connus += 1;
            } else {
                nouveaux.push((dernier.clone(), entree.clone()));
            }
            dernier = Some(entree.uid.clone());
        }
        if connus == 0 && !self.reelle.is_empty() && !(voulue.is_empty() && self.ecartes.is_empty())
        {
            // Plus rien en commun : autre chose a été lancé.
            return self.oublier();
        }
        for (avant, entree) in nouveaux {
            let ici = self.reelle.iter().position(|e| e.uid == entree.uid);
            let suite = ici.map_or(&[][..], |i| &self.reelle[i + 1..]);
            let connue_apres = suite.iter().any(|e| {
                let egale = |a: &Entree| a.uid == e.uid;
                voulue.iter().any(egale) || self.ecartes.iter().any(egale)
            });
            let place = if connue_apres {
                // Ajouté en tête, ou juste derrière son voisin.
                avant
                    .and_then(|uid| voulue.iter().position(|e| e.uid == uid))
                    .map_or(0, |i| i + 1)
            } else {
                voulue.len()
            };
            voulue.insert(place, entree);
        }
        // Les écartés que Soloist a dépassés ne reviendront plus.
        let rang = |uid: &str| ancienne.iter().position(|e| e.uid == uid);
        if let Some(debut) = self.reelle.first().and_then(|e| rang(&e.uid)) {
            self.ecartes
                .retain(|e| rang(&e.uid).is_none_or(|i| i >= debut));
        }
        self.voulue = Some(voulue);
        self.simplifier();
    }

    /// Un autre morceau démarre.
    pub fn nouveau_morceau(&mut self, uri: &str) {
        let attendu = self
            .reelle
            .first()
            .is_some_and(|e| e.morceau.uri == uri)
            .then(|| self.reelle.remove(0));
        let naturel = attendu.is_some() || self.tete_avant == uri;
        self.tete_avant.clear();
        let deja_joue = self.joues.iter().rev().take(5).any(|u| u == uri);
        self.saut = None;
        if let Some(voulue) = &mut self.voulue {
            let premier = voulue.first().is_some_and(|e| e.morceau.uri == uri);
            let ecarte = self.ecartes.iter().position(|e| match &attendu {
                Some(a) => a.uid == e.uid,
                None => e.morceau.uri == uri,
            });
            if premier && (ecarte.is_none() || self.pousse.is_some()) {
                let joue = voulue.remove(0);
                // Encore dans la file de Soloist : il ne devra pas y repasser.
                let reste = self.reelle.iter().any(|e| e.uid == joue.uid);
                if reste || self.pousse.as_ref().is_some_and(|p| !p.vu) {
                    self.ecartes.push(joue);
                }
                self.pousse = None;
                self.passer = false;
                self.sauts = 0;
            } else if naturel && (ecarte.is_some() || !voulue.is_empty()) {
                // Pas celui qu'on voulait : on passe. S'il est plus loin dans la file voulue, il y
                // reste, et sera ajouté le moment venu.
                if let Some(i) = ecarte {
                    self.ecartes.remove(i);
                }
                self.sauts += 1;
                self.passer = true;
            } else if !deja_joue {
                // Choisi ailleurs, sur le téléphone par exemple.
                self.oublier();
            } else {
                self.passer = false;
            }
            if self.sauts > SAUTS_MAX {
                self.oublier();
            }
        }
        self.joues.push(uri.to_string());
        if self.joues.len() > 20 {
            self.joues.remove(0);
        }
        self.simplifier();
    }

    /// « Suivant » : vrai si Ondine s'en occupe, faux s'il suffit de le demander à Soloist.
    pub fn suivant(&mut self) -> bool {
        let Some(voulue) = &self.voulue else {
            return false;
        };
        let meme = match (voulue.first(), self.reelle.first()) {
            (Some(a), Some(b)) => a.uid == b.uid,
            _ => false,
        };
        self.passer |= !meme;
        !meme
    }

    /// Ce qu'il faut dire à Soloist maintenant. `reste` : la fin du morceau, si elle approche.
    pub fn guider(&mut self, maintenant: u64, reste: Option<u64>) -> Option<Commande> {
        let voulue = self.voulue.as_ref()?;
        let passe = |quand: u64| maintenant.saturating_sub(quand);
        if let Some(pousse) = &self.pousse
            && !pousse.vu
            && passe(pousse.quand) > PATIENCE
        {
            // Refusé, un fichier local par exemple : mieux vaut l'ordre de Soloist qu'un blocage.
            self.oublier();
            return None;
        }
        if self.saut.is_some_and(|quand| passe(quand) < PATIENCE) {
            return None;
        }
        let Some(premier) = voulue.first() else {
            // Il ne reste que des titres écartés.
            return (self.passer && !self.reelle.is_empty()).then(|| {
                self.saut = Some(maintenant);
                Commande::Suivant
            });
        };
        // Combien d'écartés avant lui dans la file de Soloist ?
        let avant = self
            .reelle
            .iter()
            .take_while(|e| self.ecartes.iter().any(|x| x.uid == e.uid))
            .count();
        let suit = self.reelle.get(avant).is_some_and(|e| e.uid == premier.uid);
        let pret = self
            .pousse
            .as_ref()
            .is_some_and(|p| p.vu && p.uri == premier.morceau.uri);
        if self.passer {
            if suit && (avant <= PROCHES || pret) {
                self.saut = Some(maintenant);
                return Some(Commande::Suivant);
            }
        } else if (suit && avant == 0) || reste.is_none_or(|r| r > AVANCE) {
            return None;
        }
        if self
            .pousse
            .as_ref()
            .is_some_and(|p| p.uri == premier.morceau.uri)
        {
            return None;
        }
        let uri = premier.morceau.uri.clone();
        self.pousse = Some(Pousse {
            uri: uri.clone(),
            quand: maintenant,
            vu: false,
        });
        Some(Commande::Ajouter(uri))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un faux Soloist : une file prioritaire, puis la playlist.
    struct Faux {
        ajoutes: Vec<Entree>,
        playlist: Vec<Entree>,
        ordre: Ordre,
        /// Tout ce qui a démarré, et ce qui a été écouté plus qu'un instant.
        demarres: Vec<String>,
        ecoutes: Vec<String>,
        heure: u64,
        /// La file arrive avant le nouveau morceau, ou après.
        file_avant: bool,
        numero: usize,
    }

    fn entree(uid: &str, uri: &str) -> Entree {
        Entree {
            uid: uid.into(),
            morceau: Morceau {
                uri: uri.into(),
                ..Morceau::default()
            },
        }
    }

    impl Faux {
        fn new(titres: &str, file_avant: bool) -> Self {
            let playlist = titres.chars().enumerate();
            let mut faux = Self {
                ajoutes: Vec::new(),
                playlist: playlist
                    .map(|(i, c)| entree(&format!("p{i}"), &c.to_string()))
                    .collect(),
                ordre: Ordre::default(),
                demarres: Vec::new(),
                ecoutes: Vec::new(),
                heure: 0,
                file_avant,
                numero: 0,
            };
            faux.avancer();
            faux
        }

        /// Soloist ne montre que les huit premiers.
        fn envoyer_file(&mut self) {
            let file = self.ajoutes.iter().chain(&self.playlist).take(8);
            self.ordre.recevoir(file.cloned().collect());
        }

        fn avancer(&mut self) {
            let source = if self.ajoutes.is_empty() {
                &mut self.playlist
            } else {
                &mut self.ajoutes
            };
            if source.is_empty() {
                return;
            }
            let titre = source.remove(0).morceau.uri;
            self.demarres.push(titre.clone());
            if self.file_avant {
                self.envoyer_file();
            }
            self.ordre.nouveau_morceau(&titre);
            if !self.file_avant {
                self.envoyer_file();
            }
        }

        /// Laisse Ondine guider, avec ce qu'il reste du morceau.
        fn laisser_faire(&mut self, reste: u64) {
            for _ in 0..40 {
                self.heure += 50;
                match self.ordre.guider(self.heure, Some(reste)) {
                    Some(Commande::Suivant) => self.avancer(),
                    Some(Commande::Ajouter(uri)) => {
                        self.numero += 1;
                        self.ajoutes
                            .push(entree(&format!("q{}", self.numero), &uri));
                        self.envoyer_file();
                    }
                    None => {}
                }
            }
        }

        /// Écoute `n` morceaux jusqu'au bout.
        fn ecouter(&mut self, n: usize) {
            for _ in 0..n {
                self.laisser_faire(200_000);
                self.ecoutes.push(self.demarres.last().unwrap().clone());
                self.laisser_faire(10_000);
                self.avancer();
            }
            self.laisser_faire(200_000);
        }

        fn suivant(&mut self) {
            if !self.ordre.suivant() {
                self.avancer();
            }
            self.laisser_faire(200_000);
        }

        fn montre(&self) -> String {
            self.ordre.file().iter().map(|m| m.uri.as_str()).collect()
        }
    }

    #[test]
    fn deplacer_sans_rien_entendre_d_autre() {
        for file_avant in [true, false] {
            let mut s = Faux::new("abcdef", file_avant);
            assert_eq!(s.montre(), "bcdef");
            s.ordre.deplacer(3, 0, "e");
            assert_eq!(s.montre(), "ebcdf");
            s.ecouter(6);
            assert_eq!(s.ecoutes.concat(), "aebcdf");
            // Jusqu'à la fin de la file, aucun mauvais titre n'a démarré.
            assert_eq!(s.demarres[..6].concat(), "aebcdf");
        }
    }

    #[test]
    fn retirer() {
        for file_avant in [true, false] {
            let mut s = Faux::new("abcdef", file_avant);
            s.ordre.retirer(0, "b");
            s.ordre.retirer(1, "d");
            assert_eq!(s.montre(), "cef");
            s.ecouter(4);
            assert_eq!(s.ecoutes.concat(), "acef");
            assert_eq!(s.demarres[..4].concat(), "acef");
        }
    }

    #[test]
    fn suivant_respecte_l_ordre() {
        for file_avant in [true, false] {
            let mut s = Faux::new("abcdefgh", file_avant);
            s.ordre.retirer(0, "b");
            s.suivant();
            assert_eq!(s.demarres.last().unwrap(), "c");
            // Revenu au même point que Soloist : plus rien à guider.
            assert!(!s.ordre.actif());
            s.ordre.deplacer(4, 0, "h");
            s.suivant();
            assert_eq!(s.demarres.last().unwrap(), "h");
            assert_eq!(s.montre(), "defg");
            s.suivant();
            s.suivant();
            assert_eq!(s.demarres.last().unwrap(), "e");
        }
    }

    #[test]
    fn la_suite_de_la_playlist_revient() {
        for file_avant in [true, false] {
            // Plus longue que ce que Soloist montre.
            let mut s = Faux::new("abcdefghijklmnop", file_avant);
            s.ordre.deplacer(2, 0, "d");
            s.ordre.retirer(1, "b");
            s.ecouter(15);
            assert_eq!(s.ecoutes.concat(), "adcefghijklmnop");
        }
    }

    /// Des gestes au hasard : on entend toujours le premier titre affiché.
    #[test]
    fn mille_files_au_hasard() {
        let mut graine = 7u64;
        let mut hasard = |n: usize| {
            graine = graine
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (graine >> 33) as usize % n
        };
        for partie in 0..1000 {
            let mut s = Faux::new("abcdefghijklmnopqrstuvwxyz", partie % 2 == 0);
            let mut gestes = String::new();
            for _ in 0..30 {
                let file = s.montre();
                if file.is_empty() {
                    break;
                }
                let i = hasard(file.len());
                let uri = file[i..=i].to_string();
                match hasard(6) {
                    0 | 1 => {
                        let vers = hasard(file.len());
                        gestes += &format!(" {uri}>{vers}");
                        s.ordre.deplacer(i, vers, &uri);
                    }
                    2 => {
                        gestes += &format!(" -{uri}");
                        s.ordre.retirer(i, &uri);
                    }
                    suite => {
                        gestes += if suite == 3 { " suivant" } else { " fin" };
                        if suite == 3 {
                            s.suivant();
                        } else {
                            s.ecouter(1);
                        }
                        let entendu = s.demarres.last().unwrap();
                        assert_eq!(*entendu, file[..1], "partie {partie} :{gestes}");
                        assert_eq!(s.montre().find(&file[..1]), None, "{partie} :{gestes}");
                    }
                }
            }
        }
    }

    #[test]
    fn changer_d_avis() {
        let mut s = Faux::new("abcde", true);
        s.ordre.deplacer(0, 1, "b");
        assert!(s.ordre.actif());
        s.ordre.deplacer(1, 0, "b");
        assert!(!s.ordre.actif());
        // La file a avancé pendant le geste : on ne touche à rien.
        s.ordre.retirer(0, "x");
        assert_eq!(s.montre(), "bcde");
    }

    #[test]
    fn un_titre_ajoute_passe_devant() {
        let mut s = Faux::new("abcde", true);
        s.ordre.retirer(0, "b");
        s.ajoutes.push(entree("q-a", "x"));
        s.ajoutes.push(entree("q-b", "y"));
        s.envoyer_file();
        assert_eq!(s.montre(), "xycde");
        s.ecouter(6);
        assert_eq!(s.ecoutes.concat(), "axycde");
    }

    #[test]
    fn autre_chose_est_lance() {
        let mut s = Faux::new("abcde", true);
        s.ordre.deplacer(3, 0, "e");
        s.playlist = vec![entree("z1", "u"), entree("z2", "v")];
        s.avancer();
        assert!(!s.ordre.actif());
        assert_eq!(s.montre(), "v");
    }

    #[test]
    fn soloist_refuse_un_titre() {
        let mut s = Faux::new("abcde", true);
        s.ordre.deplacer(3, 0, "e");
        let demande = s.ordre.guider(1000, Some(5_000));
        assert_eq!(demande, Some(Commande::Ajouter("e".into())));
        assert_eq!(s.ordre.guider(2000, Some(4_000)), None);
        assert_eq!(s.ordre.guider(7000, Some(1_000)), None);
        assert!(!s.ordre.actif());
    }
}
