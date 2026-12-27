//! Une police faite de petits carrés, pour le style Minecraft. Les lettres sont dessinées ici, et le
//! fichier de police est fabriqué au démarrage : rien n'est copié du jeu.

/// Taille d'un carré : une majuscule en fait 7, comme dans les autres polices (0,7 de la taille).
const CARRE: i16 = 100;
const GRAS: i16 = 45;

/// Une ligne par rangée, à partir du haut des majuscules. Sous la septième, ça descend.
#[rustfmt::skip]
const LETTRES: &[(char, &str)] = &[
    ('A', ".###./#...#/#...#/#####/#...#/#...#/#...#"),
    ('B', "####./#...#/#...#/####./#...#/#...#/####."),
    ('C', ".###./#...#/#..../#..../#..../#...#/.###."),
    ('D', "####./#...#/#...#/#...#/#...#/#...#/####."),
    ('E', "#####/#..../#..../####./#..../#..../#####"),
    ('F', "#####/#..../#..../####./#..../#..../#...."),
    ('G', ".####/#..../#..../#..##/#...#/#...#/.####"),
    ('H', "#...#/#...#/#...#/#####/#...#/#...#/#...#"),
    ('I', "###/.#./.#./.#./.#./.#./###"),
    ('J', "....#/....#/....#/....#/....#/#...#/.###."),
    ('K', "#...#/#..#./#.#../##.../#.#../#..#./#...#"),
    ('L', "#..../#..../#..../#..../#..../#..../#####"),
    ('M', "#...#/##.##/#.#.#/#.#.#/#...#/#...#/#...#"),
    ('N', "#...#/##..#/##..#/#.#.#/#..##/#..##/#...#"),
    ('O', ".###./#...#/#...#/#...#/#...#/#...#/.###."),
    ('P', "####./#...#/#...#/####./#..../#..../#...."),
    ('Q', ".###./#...#/#...#/#...#/#.#.#/#..#./.##.#"),
    ('R', "####./#...#/#...#/####./#.#../#..#./#...#"),
    ('S', ".####/#..../#..../.###./....#/....#/####."),
    ('T', "#####/..#../..#../..#../..#../..#../..#.."),
    ('U', "#...#/#...#/#...#/#...#/#...#/#...#/.###."),
    ('V', "#...#/#...#/#...#/#...#/#...#/.#.#./..#.."),
    ('W', "#...#/#...#/#...#/#.#.#/#.#.#/##.##/#...#"),
    ('X', "#...#/#...#/.#.#./..#../.#.#./#...#/#...#"),
    ('Y', "#...#/#...#/.#.#./..#../..#../..#../..#.."),
    ('Z', "#####/....#/...#./..#../.#.../#..../#####"),
    ('a', "//.###./....#/.####/#...#/.####"),
    ('b', "#..../#..../####./#...#/#...#/#...#/####."),
    ('c', "//.###/#.../#.../#.../.###"),
    ('d', "....#/....#/.####/#...#/#...#/#...#/.####"),
    ('e', "//.###./#...#/#####/#..../.###."),
    ('f', "..##/.#../####/.#../.#../.#../.#.."),
    ('g', "//.####/#...#/#...#/#...#/.####/....#/.###."),
    ('h', "#..../#..../####./#...#/#...#/#...#/#...#"),
    ('i', "#//#/#/#/#/#"),
    ('j', "..#//..#/..#/..#/..#/..#/#.#/.#."),
    ('k', "#.../#.../#..#/#.#./##../#.#./#..#"),
    ('l', "#./#./#./#./#./#./.#"),
    ('m', "//##.#./#.#.#/#.#.#/#.#.#/#.#.#"),
    ('n', "//####./#...#/#...#/#...#/#...#"),
    ('o', "//.###./#...#/#...#/#...#/.###."),
    ('p', "//####./#...#/#...#/#...#/####./#..../#...."),
    ('q', "//.####/#...#/#...#/#...#/.####/....#/....#"),
    ('r', "//#.##/##../#.../#.../#..."),
    ('s', "//.####/#..../.###./....#/####."),
    ('t', ".#./.#./###/.#./.#./.#./..#"),
    ('u', "//#...#/#...#/#...#/#...#/.####"),
    ('v', "//#...#/#...#/#...#/.#.#./..#.."),
    ('w', "//#...#/#.#.#/#.#.#/#.#.#/.#.#."),
    ('x', "//#...#/.#.#./..#../.#.#./#...#"),
    ('y', "//#...#/#...#/#...#/#...#/.####/....#/.###."),
    ('z', "//#####/...#./..#../.#.../#####"),
    ('ı', "//#/#/#/#/#"),
    ('œ', "//.##.##./#..#..#/#..####/#..#.../.##.##."),
    ('Œ', ".######/#..#.../#..#.../#..###./#..#.../#..#.../.######"),
    ('æ', "//##.##./..#..#/.#####/#.#.../.#.##."),
    ('0', ".###./#...#/#..##/#.#.#/##..#/#...#/.###."),
    ('1', "..#../.##../..#../..#../..#../..#../#####"),
    ('2', ".###./#...#/....#/..##./.#.../#..../#####"),
    ('3', ".###./#...#/....#/..##./....#/#...#/.###."),
    ('4', "...##/..#.#/.#..#/#...#/#####/....#/....#"),
    ('5', "#####/#..../####./....#/....#/#...#/.###."),
    ('6', "..##./.#.../#..../####./#...#/#...#/.###."),
    ('7', "#####/....#/....#/...#./..#../..#../..#.."),
    ('8', ".###./#...#/#...#/.###./#...#/#...#/.###."),
    ('9', ".###./#...#/#...#/.####/....#/...#./.##.."),
    ('.', "//////#"),
    (',', "//////#/#"),
    (':', "//#////#"),
    (';', "//#////#/#"),
    ('!', "#/#/#/#/#//#"),
    ('?', ".###./#...#/....#/...#./..#..//..#.."),
    ('\'', "#/#"),
    ('’', "#/#"),
    ('‘', "#/#"),
    ('"', "#.#/#.#"),
    ('«', "//..#.#/.#.#./#.#../.#.#./..#.#"),
    ('»', "//#.#../.#.#./..#.#/.#.#./#.#.."),
    ('“', "#.#/#.#"),
    ('”', "#.#/#.#"),
    ('-', "///####"),
    ('–', "///#####"),
    ('—', "///#######"),
    ('_', "///////#####"),
    ('+', "//..#../..#../#####/..#../..#.."),
    ('=', "//#####///#####"),
    ('*', "/#.#/.#./#.#"),
    ('/', "....#/...#./...#./..#../.#.../.#.../#...."),
    ('\\', "#..../.#.../.#.../..#../...#./...#./....#"),
    ('|', "#/#/#/#/#/#/#/#"),
    ('(', ".##/#../#../#../#../#../.##"),
    (')', "##./..#/..#/..#/..#/..#/##."),
    ('[', "###/#../#../#../#../#../###"),
    (']', "###/..#/..#/..#/..#/..#/###"),
    ('<', "/...#/..#./.#../#.../.#../..#./...#"),
    ('>', "/#.../.#../..#./...#/..#./.#../#..."),
    ('%', "#...#/#..#./...#./..#../.#.../.#..#/#...#"),
    ('&', ".##../#..#./#..#./.##../#..#./#...#/.###."),
    ('#', ".#.#./.#.#./#####/.#.#./#####/.#.#./.#.#."),
    ('@', ".####./#....#/#.##.#/#.##.#/#.####/#...../.####."),
    ('$', "..#../.####/#..../.###./....#/####./..#.."),
    ('€', "..###/.#.../####./.#.../####./.#.../..###"),
    ('·', "///#"),
    ('•', "//##/##"),
    ('…', "//////#.#.#"),
    ('°', "##/##"),
    ('×', "///#.#/.#./#.#"),
    (' ', "..."),
    ('\u{a0}', "..."),
    ('\u{202f}', ".."),
];

/// Lettres à accent : la lettre, puis son accent.
#[rustfmt::skip]
const ACCENTS: &[(&str, &str, &str)] = &[
    // accent, lettres nues, lettres accentuées
    ("..#/.#.", "aeıouyAEIOUYcnCN", "áéíóúýÁÉÍÓÚÝćńĆŃ"),
    ("#../.#.", "aeıouAEIOU", "àèìòùÀÈÌÒÙ"),
    (".#./#.#", "aeıouAEIOU", "âêîôûÂÊÎÔÛ"),
    ("/#.#", "aeıouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
    (".#.#/#.#.", "anoANO", "ãñõÃÑÕ"),
];

#[derive(Clone, Default)]
struct Lettre {
    largeur: i16,
    /// Colonne, puis rangée à partir du haut des majuscules.
    carres: Vec<(i16, i16)>,
}

fn lire(dessin: &str, haut: i16) -> Lettre {
    let mut lettre = Lettre::default();
    for (y, rangee) in dessin.split('/').enumerate() {
        lettre.largeur = lettre.largeur.max(rangee.len() as i16);
        for (x, _) in rangee.match_indices('#') {
            lettre.carres.push((x as i16, y as i16 + haut));
        }
    }
    lettre
}

fn poser(lettre: &Lettre, accent: &Lettre) -> Lettre {
    let largeur = lettre.largeur.max(accent.largeur);
    let mut carres = Vec::new();
    for morceau in [lettre, accent] {
        let ecart = (largeur - morceau.largeur) / 2;
        carres.extend(morceau.carres.iter().map(|(x, y)| (x + ecart, *y)));
    }
    Lettre { largeur, carres }
}

fn alphabet() -> Vec<(char, Lettre)> {
    let mut tout: Vec<_> = LETTRES.iter().map(|(c, d)| (*c, lire(d, 0))).collect();
    let trouver = |tout: &[(char, Lettre)], c: char| {
        let lettre = tout.iter().find(|(nom, _)| *nom == c);
        lettre.map(|(_, l)| l.clone()).unwrap_or_default()
    };
    for (accent, nues, accentuees) in ACCENTS {
        for (nue, accentuee) in nues.chars().zip(accentuees.chars()) {
            let haut = if nue.is_uppercase() { -3 } else { -1 };
            let lettre = poser(&trouver(&tout, nue), &lire(accent, haut));
            tout.push((accentuee, lettre));
        }
    }
    for (nue, accentuee) in [('c', 'ç'), ('C', 'Ç')] {
        let lettre = poser(&trouver(&tout, nue), &lire(".#/#.", 7));
        tout.push((accentuee, lettre));
    }
    // La table des caractères doit être dans l'ordre.
    tout.sort_by_key(|(c, _)| *c);
    tout
}

/// Les rectangles d'une lettre : [gauche, bas, droite, haut], en unités de la police.
fn rectangles(lettre: &Lettre, gras: i16) -> Vec<[i16; 4]> {
    let mut carres = lettre.carres.clone();
    carres.sort_by_key(|(x, y)| (*y, *x));
    let mut resultat: Vec<[i16; 4]> = Vec::new();
    for (x, y) in carres {
        let (g, h) = (x * CARRE, (7 - y) * CARRE);
        match resultat.last_mut() {
            // Le carré d'à côté, sur la même rangée : un seul rectangle.
            Some([_, _, droite, haut]) if *haut == h && *droite == g + gras => *droite += CARRE,
            _ => resultat.push([g, h - CARRE, g + CARRE + gras, h]),
        }
    }
    resultat
}

fn ecrire(sortie: &mut Vec<u8>, valeurs: &[i16]) {
    for v in valeurs {
        sortie.extend(v.to_be_bytes());
    }
}

fn long(sortie: &mut Vec<u8>, valeurs: &[u32]) {
    for v in valeurs {
        sortie.extend(v.to_be_bytes());
    }
}

/// Le contour d'une lettre, dans le format TrueType.
fn contour(formes: &[[i16; 4]]) -> Vec<u8> {
    let mut sortie = Vec::new();
    if formes.is_empty() {
        return sortie;
    }
    let borne = |i: usize, grand: bool| {
        let valeurs = formes.iter().map(|f| f[i]);
        let trouvee = if grand { valeurs.max() } else { valeurs.min() };
        trouvee.unwrap_or(0)
    };
    ecrire(&mut sortie, &[formes.len() as i16]);
    let bornes = [
        borne(0, false),
        borne(1, false),
        borne(2, true),
        borne(3, true),
    ];
    ecrire(&mut sortie, &bornes);
    for i in 0..formes.len() as i16 {
        ecrire(&mut sortie, &[i * 4 + 3]);
    }
    ecrire(&mut sortie, &[0]);
    // Tous les points sont des coins.
    sortie.extend(std::iter::repeat_n(1, formes.len() * 4));
    let points = formes
        .iter()
        .flat_map(|[g, b, d, h]| [(*g, *b), (*g, *h), (*d, *h), (*d, *b)]);
    let (xs, ys): (Vec<i16>, Vec<i16>) = points.unzip();
    for axe in [xs, ys] {
        let mut avant = 0;
        for v in axe {
            ecrire(&mut sortie, &[v - avant]);
            avant = v;
        }
    }
    while sortie.len() % 4 != 0 {
        sortie.push(0);
    }
    sortie
}

/// Le fichier de police entier.
pub fn police(gras: bool) -> Vec<u8> {
    let gras = if gras { GRAS } else { 0 };
    let alphabet = alphabet();
    // La première est celle des signes inconnus.
    let vide = lire("#####/#...#/#...#/#...#/#...#/#...#/#####", 0);
    let lettres = std::iter::once(&vide).chain(alphabet.iter().map(|(_, l)| l));
    let (mut glyf, mut loca, mut hmtx) = (Vec::new(), Vec::new(), Vec::new());
    for lettre in lettres {
        let formes = rectangles(lettre, gras);
        long(&mut loca, &[glyf.len() as u32]);
        glyf.extend(contour(&formes));
        let gauche = formes.iter().map(|f| f[0]).min().unwrap_or(0);
        ecrire(&mut hmtx, &[(lettre.largeur + 1) * CARRE + gras, gauche]);
    }
    long(&mut loca, &[glyf.len() as u32]);
    let nombre = alphabet.len() as i16 + 1;

    let mut cmap = Vec::new();
    ecrire(&mut cmap, &[0, 1, 3, 10]);
    long(&mut cmap, &[12]);
    ecrire(&mut cmap, &[12, 0]);
    let groupes = alphabet.len() as u32;
    long(&mut cmap, &[16 + groupes * 12, 0, groupes]);
    for (i, (c, _)) in alphabet.iter().enumerate() {
        long(&mut cmap, &[*c as u32, *c as u32, i as u32 + 1]);
    }

    let mut head = Vec::new();
    long(&mut head, &[0x0001_0000, 0x0001_0000, 0, 0x5F0F_3CF5]);
    ecrire(&mut head, &[0, 1000]);
    long(&mut head, &[0; 4]);
    ecrire(&mut head, &[0, -300, 900, 1000, 0, 8, 2, 1, 0]);

    // La même hauteur de ligne que Segoe UI : rien ne bouge dans les pages.
    let mut hhea = Vec::new();
    long(&mut hhea, &[0x0001_0000]);
    ecrire(&mut hhea, &[1079, -251, 0, 900, 0, 0, 900, 1]);
    ecrire(&mut hhea, &[0; 7]);
    ecrire(&mut hhea, &[nombre]);

    let mut maxp = Vec::new();
    long(&mut maxp, &[0x0001_0000]);
    ecrire(&mut maxp, &[nombre, 256, 64, 0, 0, 2]);
    ecrire(&mut maxp, &[0, 0, 0, 0, 8, 0, 0, 0]);
    // Un programme qui ne fait rien (poser 0, l'enlever). Sans lui, les traits seraient ajustés
    // comme ceux d'une police normale, et les carrés déformés.
    let fpgm = vec![0xB0, 0x00, 0x21];

    let tables: [(&[u8; 4], Vec<u8>); 8] = [
        (b"cmap", cmap),
        (b"fpgm", fpgm),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let mut fichier = Vec::new();
    long(&mut fichier, &[0x0001_0000]);
    ecrire(&mut fichier, &[tables.len() as i16, 128, 3, 0]);
    let mut ou = fichier.len() + tables.len() * 16;
    for (nom, table) in &tables {
        fichier.extend_from_slice(*nom);
        long(&mut fichier, &[0, ou as u32, table.len() as u32]);
        ou += table.len().next_multiple_of(4);
    }
    for (_, table) in tables {
        fichier.extend(table);
        while fichier.len() % 4 != 0 {
            fichier.push(0);
        }
    }
    fichier
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_lettre_est_bien_dessinee() {
        for (c, dessin) in LETTRES {
            let rangees: Vec<_> = dessin.split('/').filter(|r| !r.is_empty()).collect();
            assert!(rangees.iter().all(|r| r.len() == rangees[0].len()), "{c}");
        }
        for (_, nues, accentuees) in ACCENTS {
            assert_eq!(nues.chars().count(), accentuees.chars().count());
        }
        let alphabet = alphabet();
        assert!(alphabet.windows(2).all(|deux| deux[0].0 < deux[1].0));
        for c in "àâçéèêëîïôùûüœÀÂÇÉÈÊŒ’«»…".chars() {
            assert!(alphabet.iter().any(|(nom, _)| *nom == c), "{c}");
        }
    }

    /// La police doit être acceptée par egui, et avoir les bonnes mesures.
    #[test]
    fn la_police_se_charge() {
        use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};
        for gras in [false, true] {
            let mut polices = FontDefinitions::empty();
            polices
                .font_data
                .insert("p".into(), FontData::from_owned(police(gras)).into());
            for famille in [FontFamily::Proportional, FontFamily::Monospace] {
                polices.families.insert(famille, vec!["p".into()]);
            }
            let ctx = egui::Context::default();
            ctx.set_fonts(polices);
            let mut largeurs = Vec::new();
            let mut sortie = ctx.run_ui(egui::RawInput::default(), |ui| {
                largeurs = ["A", "i", "é"]
                    .map(|t| {
                        let police = FontId::proportional(100.0);
                        let blanc = egui::Color32::WHITE;
                        ui.painter()
                            .layout_no_wrap(t.into(), police, blanc)
                            .size()
                            .x
                    })
                    .to_vec();
            });
            sortie.textures_delta.clear();
            let plus = if gras { 4.5 } else { 0.0 };
            for (largeur, voulue) in largeurs.iter().zip([60.0, 20.0, 60.0]) {
                assert!((largeur - voulue - plus).abs() < 1.5, "{largeurs:?}");
            }
        }
    }
}
