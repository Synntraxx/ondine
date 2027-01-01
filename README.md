<div align="center">

<img src="assets/ondine.png" width="80" alt="">

# Ondine

**Un lecteur de musique léger pour Windows, écrit en Rust, qui utilise ton compte Spotify Premium.**

[Télécharger](../../releases/latest) · [Installer](#installer) · [Compiler](#compiler-le-projet) · [Questions fréquentes](#questions-fréquentes)

<img src="captures/accueil.png" width="850" alt="Page d'accueil d'Ondine : playlists, titres récents et lecture en cours">

</div>

> Ondine est un projet personnel. Il n'est ni fait, ni approuvé, ni soutenu par Spotify.
> Les captures montrent le mode démo, avec des titres inventés.

## Ce que fait Ondine

- **Ta bibliothèque** : playlists, titres aimés, albums, écoutes récentes, recherche.
- **Tes listes** : chercher dans une playlist, la trier, la lire en aléatoire.
- **Les artistes** : titres, discographie, artistes similaires, biographie et chiffres d'écoute.
- **Le lecteur** : file d'attente, aléatoire, répétition, volume, vue plein écran.
- **La recherche** retient tes derniers mots et les titres que tu as lancés depuis elle.
- **Changer d'appareil** : envoyer la musique sur ton téléphone, ta télé ou ton enceinte Spotify, et la ramener.
- **La multi-sortie** : la même musique sur quatre appareils à la fois, chacun avec son volume.
- **AirPlay** : un HomePod ou une autre enceinte AirPlay 2 du même réseau, directement depuis Windows.
- **L'égaliseur** : six bandes et des modèles tout prêts, et le même volume pour tous les titres.
- **Les paroles** : elles défilent avec la musique, aussi en plein écran.
- **La grande pochette** : l'image et le spectre dans toute la fenêtre, qui peut devenir toute petite à côté d'un jeu (F9). Le volume y reste sous la main.
- **Le mini lecteur** : une petite plaque de verre, toujours devant les autres fenêtres.
- **Le minuteur de sommeil** : dans 30 minutes, à la fin du titre ou tous les soirs à 23 h.
- **Les raccourcis clavier** : ils marchent depuis n'importe quelle application.
- **Une file d'attente à ta main** : tire un titre pour le déplacer, une croix pour le retirer.
- **Un spectre animé** qui suit vraiment le son, avec sa propre forme sur la page principale, la grande pochette et le plein écran.
- **Le verre liquide** : lecteur, menus et boutons laissent voir ce qui passe dessous.
- **Quatre styles** : le verre liquide, Frutiger Aero, Minecraft et GTA VI, avec trois décors animés pour chacun des trois derniers.
- **Ton style** : couleur, fond, police, cinq barres de lecture, forme du spectre, colonnes à réduire.
- **La barre des tâches** : précédent, pause et suivant sous la miniature d'Ondine.
- **Les économies** : Ondine arrête de dessiner quand on ne la voit pas, et un mode ultra léger existe.

| Titres aimés | Artiste |
|---|---|
| ![Liste des titres aimés, avec recherche et tri](captures/aimes.png) | ![Page d'un artiste avec sa discographie](captures/artiste.png) |
| **Plein écran** | **Réglages** |
| ![Vue plein écran avec le spectre](captures/lecture.png) | ![Réglages : choix du style de la barre de lecture](captures/reglages.png) |
| **Recherche** | **Multi-sortie** |
| ![Derniers titres lancés et derniers mots cherchés](captures/recherche.png) | ![Choix des appareils, de leur volume et de leur retard](captures/double.png) |
| **Changer d'appareil** | **Artistes similaires** |
| ![Liste des appareils du compte Spotify](captures/appareils.png) | ![Rangée d'artistes proches sur la page d'un artiste](captures/similaires.png) |

**Grande pochette** : un clic sur l'image dans le lecteur, ou F9

<img src="captures/pochette.png" width="420" alt="La pochette et le spectre dans une petite fenêtre, avec le titre et les commandes dessous">

**Style Frutiger Aero** (Réglages > Apparence)

<img src="captures/aero.png" width="850" alt="Accueil d'Ondine en style Frutiger Aero : ciel, herbe, bulles et panneaux brillants">

**Style Minecraft** : plaine, grotte ou Nether

<img src="captures/minecraft.png" width="850" alt="Accueil d'Ondine en style Minecraft : paysage en blocs, boutons de pierre et lettres en pixels">

**Style GTA VI** : coucher de soleil, nuit de néons ou plage

<img src="captures/gta.png" width="850" alt="Accueil d'Ondine en style GTA VI : coucher de soleil, palmiers et bords roses et orange">

Ces deux styles sont des hommages faits par un fan. Leurs décors et leurs lettres sont dessinés par Ondine, sans aucune image des jeux. Ondine n'est lié ni à Mojang, ni à Microsoft, ni à Rockstar Games.

**Lecteur flottant et colonnes réduites**

<img src="captures/reduit.png" width="850" alt="Titres aimés avec le lecteur flottant et les deux colonnes réduites">

## Installer

Il te faut **Windows 10 ou 11 (64 bits)** et un compte **Spotify Premium**.

1. Télécharge l'installateur dans la [dernière version](../../releases/latest) et lance-le.
2. Clique sur **Installer**. Ondine télécharge Soloist, le lecteur officiel, directement chez Spotify.
3. Colle ta **clé Soloist**, créée sur [ta page Soloist](https://developer.spotify.com/dashboard/soloist).
4. Colle ton **Client ID**. Pour l'obtenir, crée une application sur ton
   [tableau de bord Spotify](https://developer.spotify.com/dashboard), coche « Web API » et mets
   cette « Redirect URI » : `http://127.0.0.1:8898/callback`
5. Ouvre Ondine et accepte la connexion dans ton navigateur.
6. Dans l'appli Spotify, sur le même réseau, choisis **Lecteur Rust** dans la liste des appareils.

L'assistant te guide à chaque étape.

<img src="captures/installation.png" width="420" alt="Premier écran de l'assistant d'installation">

**Windows affiche un avertissement ?** C'est normal, le fichier n'est pas signé. Si tu l'as bien
téléchargé ici, clique sur « Informations complémentaires », puis « Exécuter quand même ».

**Mettre à jour :** à partir de la version 0.3, Ondine le fait toute seule. Au lancement, elle
télécharge la dernière version publiée ici, la vérifie et te propose de relancer. Ça se coupe dans
**Réglages > Général**. Avec une version plus ancienne, lance le nouvel installateur et clique
sur **Mettre à jour**. Dans les deux cas, tes clés, tes réglages et ta connexion sont gardés.

## Tes clés et tes données

- Chacun utilise **ses propres clés**. Ne les partage pas et ne les publie jamais.
- Le Client ID et la connexion sont rangés dans le Gestionnaire d'identification de Windows.
- La clé Soloist est confiée à Soloist, qui la garde sur ton PC.
- Ondine n'a pas besoin de ton mot de passe ni de ton « Client secret ».
- Pour les pages d'artistes, Ondine envoie le nom ou l'identifiant public de l'artiste à
  Wikipédia, Wikidata, Deezer, MusicBrainz et ListenBrainz. Rien sur toi.
- Quand tu ouvres les paroles, le titre, l'artiste, l'album et la durée du morceau partent chez
  LRCLIB, qui les donne gratuitement.
- Au lancement, Ondine demande à GitHub le numéro de la dernière version. Rien d'autre n'est envoyé.

## Comment ça marche

```mermaid
flowchart LR
    O[Ondine] -- commandes en local --> S[Soloist]
    S -- musique --> H[Haut-parleurs]
    O -- bibliothèque --> A[API de Spotify]
    O -- infos des artistes --> W[Wikipédia, Deezer, ListenBrainz]
```

Ondine dessine l'interface et envoie les commandes. C'est
[Spotify Soloist](https://developer.spotify.com/documentation/soloist) qui lit la musique.
Soloist n'est pas dans ce dépôt : Spotify ne permet pas de le redistribuer.

## Compiler le projet

Installe [Rust](https://rustup.rs), télécharge le code, puis lance dans son dossier :

```powershell
cargo run --release
```

La première fois, l'assistant d'installation s'ouvre. Pour voir l'interface sans compte ni clé :

```powershell
cargo run -- --demo
```

Pour lancer les tests :

```powershell
cargo test
```

`partager.ps1` fabrique l'installateur, dans le dossier au-dessus du projet.

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Fenêtre principale et barre de lecture |
| `src/pages.rs` | Accueil, listes, artistes, compte |
| `src/compte.rs` | Connexion et bibliothèque Spotify |
| `src/soloist.rs` | Dialogue avec Soloist |
| `src/ordre.rs` | Ordre choisi de la file d'attente |
| `src/file_attente.rs` | La file à l'écran : tirer, retirer |
| `src/spectre.rs` | Analyse du son pour le spectre |
| `src/appareils.rs` | Appareils du compte Spotify |
| `src/sorties.rs` | Multi-sortie |
| `src/airplay.rs` | Trouver les enceintes AirPlay et leur envoyer du son |
| `src/egaliseur.rs` | Égaliseur |
| `src/nouveautes.rs` | Fenêtre des nouveautés après une mise à jour |
| `src/paroles.rs` | Paroles |
| `src/mini.rs` | Mini lecteur |
| `src/minuteur.rs` | Minuteur de sommeil |
| `src/raccourcis.rs` | Raccourcis clavier |
| `src/notifs.rs` | Notifications |
| `src/reglages.rs` | Page des réglages |
| `src/barre_taches.rs` | Boutons dans la barre des tâches |
| `src/visibilite.rs` | Mise en veille quand Ondine est cachée |
| `src/vol.rs` | Animation des pochettes |
| `src/installation.rs` | Installation et mise à jour |
| `src/maj.rs` | Mise à jour automatique |

## Questions fréquentes

**Un titre s'arrête après quelques secondes, ou affiche « Titre bloqué ».**
C'est un problème connu, surtout avec des titres jamais écoutés : la suite n'arrive pas. La cause
exacte n'est pas connue. Attends un peu ou lance un autre titre.

**Mon téléphone ou ma télé n'est pas dans la liste « Écouter sur ».**
Spotify ne montre que les appareils allumés et vus récemment : ouvre Spotify dessus, puis clique sur
la flèche. Quand la musique sort d'un autre appareil, le spectre, l'égaliseur et la multi-sortie
d'Ondine ne servent plus.

**La multi-sortie ne joue pas, ou fait un écho.**
Les appareils se cochent dans **Réglages > Son**, ou avec le bouton aux deux enceintes. Si l'un d'eux
est réservé par un autre logiciel, Ondine le dit. Pour l'écho, mets l'appareil le plus en retard,
souvent un Bluetooth, en sortie de Windows, puis monte le retard des autres dans Ondine.

**Mon HomePod ou mon enceinte AirPlay n'apparaît pas, ou ne joue pas.**
Le PC et l'enceinte doivent être sur le même réseau, et l'enceinte doit connaître AirPlay 2. Dans
l'app Maison de l'iPhone, l'accès aux enceintes doit être ouvert à toutes les personnes du même
réseau, sans mot de passe. Le son y arrive une seconde et demie après le clic : c'est normal. Si
un iPhone prend l'enceinte, mets la musique en pause dans Ondine puis relance-la pour la reprendre.

**La discographie d'un artiste est vide.**
Spotify limite le nombre de demandes. Ondine s'arrête d'insister et réessaie plus tard.

**Ondine dit que Soloist a expiré.**
Chaque version de Soloist marche 90 jours. Mets-la à jour avec le bouton proposé par Ondine.

**Ça marche sans Premium, ou sur Mac et Linux ?**
Non. Il faut un compte Premium, et Ondine n'existe que pour Windows.

## Mentions

AirPlay et HomePod sont des marques d'Apple, qui n'a rien à voir avec Ondine. Le fonctionnement
d'AirPlay a été compris grâce à [pyatv](https://github.com/postlund/pyatv) et à
[OwnTone](https://github.com/owntone/owntone-server).

Spotify est une marque de Spotify AB. L'usage de Soloist et de l'API est soumis aux
[conditions de Spotify](https://developer.spotify.com/terms).
