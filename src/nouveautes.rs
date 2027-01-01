//! « Quoi de neuf ? » : une fenêtre, une seule fois, après une mise à jour.

use super::*;

const FICHIER: &str = "version";

type Nouveaute = (Icone, &'static str, &'static str);

/// Les versions, la plus récente en premier. À compléter à chaque publication.
const VERSIONS: [(&str, &[Nouveaute]); 10] = [
    (
        "0.9.6",
        &[
            (
                Icone::File,
                "Range ta file d'attente",
                "Dans « À suivre », tire un titre pour le monter ou le descendre.",
            ),
            (
                Icone::Corbeille,
                "Retire un titre",
                "La croix au bout de la ligne, ou le clic droit, l'enlève de la file.",
            ),
            (
                Icone::Loupe,
                "Recherche corrigée",
                "Les premiers titres trouvés s'allument de nouveau sous la souris.",
            ),
        ],
    ),
    (
        "0.9.5",
        &[
            (
                Icone::Coche(true),
                "Tes clés restent là",
                "Relancer après une mise à jour, ou réparer Soloist, ne redemande plus les clés.",
            ),
            (
                Icone::Pochette,
                "Grande pochette plus pratique",
                "Le volume se règle à toutes les tailles, et les bords de la fenêtre s'attrapent bien mieux.",
            ),
            (
                Icone::Reglages,
                "Un spectre par vue",
                "Page principale, grande pochette et plein écran : à chacun sa forme, dans Réglages > Lecteur.",
            ),
        ],
    ),
    (
        "0.9.4",
        &[
            (
                Icone::Appareil(true),
                "Change d'appareil",
                "Le bouton des sorties, dans le lecteur, montre tes téléphones, télés et enceintes Spotify. Un clic y envoie la musique, un autre la ramène.",
            ),
            (
                Icone::Compte,
                "Artistes similaires",
                "Sur la page d'un artiste, sous ses titres : douze artistes proches à découvrir.",
            ),
        ],
    ),
    (
        "0.9.3",
        &[
            (
                Icone::Pochette,
                "Grande pochette",
                "Clique sur l'image dans le lecteur, ou appuie sur F9 : la pochette et le spectre prennent toute la fenêtre.",
            ),
            (
                Icone::Mini,
                "Une fenêtre bien plus petite",
                "Dans cette vue, réduis Ondine comme tu veux pour la garder à côté d'un jeu. Elle retient sa taille.",
            ),
        ],
    ),
    (
        "0.9.2",
        &[
            (
                Icone::Oeil(true),
                "Style Minecraft",
                "Des blocs, des boutons de pierre et une police en pixels. Plaine, grotte ou Nether.",
            ),
            (
                Icone::Lune,
                "Style GTA VI",
                "Palmiers, néons et coucher de soleil. Les deux sont dans Réglages > Apparence.",
            ),
        ],
    ),
    (
        "0.9.1",
        &[
            (
                Icone::Oeil(true),
                "Style Frutiger Aero",
                "Ciel, herbe, bulles et boutons brillants, comme en 2007. À choisir dans Réglages > Apparence.",
            ),
            (
                Icone::Reglages,
                "Trois décors",
                "Prairie, océan ou aurore. Le verre liquide reste le style de départ.",
            ),
        ],
    ),
    (
        "0.9.0",
        &[
            (
                Icone::Sorties,
                "HomePod et enceintes AirPlay",
                "Elles sont dans la liste de la multi-sortie, si elles sont sur le même réseau que ton PC.",
            ),
            (
                Icone::Volume(2),
                "Le PC et l'enceinte ensemble",
                "Le son du PC attend l'enceinte pour éviter l'écho. Tu peux aussi le couper.",
            ),
        ],
    ),
    (
        "0.8.0",
        &[
            (
                Icone::Micro,
                "Paroles",
                "Elles défilent avec la musique, aussi en plein écran. Clique sur une ligne pour y aller.",
            ),
            (
                Icone::Mini,
                "Mini lecteur",
                "Une petite plaque de verre, toujours devant tes autres fenêtres.",
            ),
            (
                Icone::Lune,
                "Minuteur de sommeil",
                "Dans 30 minutes, à la fin du titre, ou tous les soirs à 23 h : la lune en haut à droite.",
            ),
            (
                Icone::Eclair,
                "Raccourcis clavier",
                "Ctrl + Alt + P met en pause depuis n'importe où. Tout se règle dans Réglages > Général.",
            ),
        ],
    ),
    (
        "0.7.0",
        &[
            (
                Icone::Reglages,
                "Égaliseur",
                "Six bandes et des modèles tout prêts, dans Réglages > Son. Il corrige aussi la multi-sortie.",
            ),
            (
                Icone::Volume(2),
                "Même volume pour tous les titres",
                "La normalisation se choisit dans Réglages > Son.",
            ),
            (
                Icone::Disque,
                "Qualité du son",
                "Ondine affiche la qualité que Spotify lui envoie en ce moment.",
            ),
            (
                Icone::Loupe,
                "Recherche",
                "Les derniers résultats ne restent plus cachés sous le lecteur.",
            ),
        ],
    ),
    (
        "0.6.0",
        &[
            (
                Icone::Sorties,
                "Multi-sortie",
                "La musique sur quatre appareils à la fois, avec tes favoris.",
            ),
            (
                Icone::Appareil(true),
                "Lecture sur ton téléphone",
                "Ondine montre quand la musique passe ailleurs.",
            ),
            (
                Icone::Oeil(true),
                "Verre à ton goût",
                "Flou et ombres dans Réglages > Apparence.",
            ),
        ],
    ),
];

/// Les versions à montrer, dans leur fenêtre. Vide : elle est fermée.
#[derive(Default)]
pub struct Nouveautes {
    nombre: usize,
}

impl Nouveautes {
    /// Au lancement : ce qui est arrivé depuis la dernière version vue.
    pub fn au_lancement() -> Self {
        let vue: Option<String> = stockage::lire(FICHIER);
        // Avant la 0.7, on ne notait rien : un ancien se reconnaît à ses autres fichiers.
        let ancien = ["reglages", "bibliotheque"]
            .iter()
            .any(|nom| stockage::lire::<serde_json::Value>(nom).is_some());
        let nombre = a_montrer(vue.as_deref(), ancien);
        if nombre == 0 && vue.as_deref() != Some(maj::ACTUELLE) {
            stockage::ecrire(FICHIER, &maj::ACTUELLE);
        }
        Self { nombre }
    }

    /// Depuis les réglages, ou pour les captures : la dernière version.
    pub fn ouvrir(&mut self) {
        self.nombre = 1;
    }

    pub fn dessiner(&mut self, ctx: &egui::Context) {
        if self.nombre == 0 {
            return;
        }
        let mut fini = false;
        let fenetre = egui::Modal::new(egui::Id::unique("nouveautés"))
            .frame(Frame::NONE.inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                flou::sous_menu(ui);
                ui.set_width(430.0);
                ui.label(RichText::new("Quoi de neuf ?").font(titre(22.0)));
                ui.add_space(4.0);
                let hauteur = (ctx.content_rect().height() - 220.0).min(440.0);
                ScrollArea::vertical().max_height(hauteur).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 14.0);
                    for (version, nouveautes) in &VERSIONS[..self.nombre] {
                        ui.label(RichText::new(format!("Ondine {version}")).color(accent()));
                        ui.add_space(8.0);
                        for nouveaute in *nouveautes {
                            ligne_nouveaute(ui, nouveaute);
                        }
                    }
                });
                ui.add_space(6.0);
                fini = pages::bouton_texte(ui, "C'est parti", true);
            });
        if fini || fenetre.should_close() {
            self.nombre = 0;
            stockage::ecrire(FICHIER, &maj::ACTUELLE);
        }
    }
}

fn ligne_nouveaute(ui: &mut egui::Ui, (icone, nom, detail): &Nouveaute) {
    ui.horizontal_top(|ui| {
        let (zone, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
        vitre::rond(ui.painter(), zone.center(), 18.0, theme::survol(), 1.0);
        dessiner_icone(ui, *icone, zone.center(), 7.5, accent());
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(*nom).font(titre(14.5)));
            ui.label(RichText::new(*detail).size(12.5).color(theme::discret()));
        });
    });
    ui.add_space(10.0);
}

/// Combien de versions montrer. `vue` : la dernière connue, si on l'avait notée.
fn a_montrer(vue: Option<&str>, ancien: bool) -> usize {
    match vue.and_then(maj::numeros) {
        Some(vue) => VERSIONS
            .iter()
            .take_while(|(v, _)| maj::numeros(v) > Some(vue))
            .count(),
        None => usize::from(ancien),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_seule_fois_par_version() {
        assert_eq!(a_montrer(Some(VERSIONS[0].0), true), 0);
        assert_eq!(a_montrer(Some(VERSIONS[1].0), true), 1);
        // Deux mises à jour d'un coup : on montre les deux.
        assert_eq!(a_montrer(Some(VERSIONS[2].0), true), 2);
        assert_eq!(a_montrer(None, true), 1);
        // Première installation : rien n'est nouveau.
        assert_eq!(a_montrer(None, false), 0);
    }

    #[test]
    fn la_derniere_version_est_racontee() {
        assert!(maj::numeros(maj::ACTUELLE) <= maj::numeros(VERSIONS[0].0));
        assert!(VERSIONS.is_sorted_by(|a, b| maj::numeros(a.0) > maj::numeros(b.0)));
    }
}
