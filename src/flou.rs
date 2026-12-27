//! Le verre liquide des grandes surfaces : relit ce qui vient d'être dessiné, le déforme près des
//! bords comme une loupe, l'adoucit, puis ajoute les reflets et l'ombre.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use eframe::egui_glow::CallbackFn;
use eframe::glow::{self, HasContext};

use super::*;

struct Outils {
    programme: glow::Program,
    sommets: glow::VertexArray,
    /// Emplacement des variables du programme, dans l'ordre de `VARIABLES`.
    variables: [Option<glow::UniformLocation>; 14],
    /// Une image par taille de zone, réutilisée : en recréer à chaque fois coûte très cher.
    images: Vec<([i32; 2], glow::Texture)>,
}

enum Preparation {
    AFaire,
    Prete(Outils),
    /// Carte graphique trop ancienne : pas de flou, mais tout le reste marche.
    Impossible,
}

const VARIABLES: [&str; 14] = [
    "image", "taille", "utile", "echelle", "rayon", "marge", "flou", "loupe", "teinte", "eclat",
    "ombre", "centre", "demi", "style",
];

static OUTILS: Mutex<Preparation> = Mutex::new(Preparation::AFaire);

const SOMMETS: &str = "#version 330
out vec2 place;
void main() {
    place = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(place * 2.0 - 1.0, 0.0, 1.0);
}";

const PIXELS: &str = "#version 330
in vec2 place;
out vec4 couleur;
uniform sampler2D image;
uniform vec2 taille;   // zone relue, ombre comprise, en pixels
uniform vec2 utile;    // part de l'image qu'elle occupe
uniform float echelle;
uniform float rayon;
uniform float marge;   // place de l'ombre autour du verre
uniform vec2 centre;   // milieu du verre dans la zone : l'écran peut la couper
uniform vec2 demi;     // moitié de sa taille
uniform float flou;
uniform float loupe;   // de combien le bord tire l'image vers lui
uniform vec4 teinte;
uniform float eclat;
uniform float ombre;
uniform float style;   // 0 : verre, 1 : Frutiger Aero, 2 : Minecraft, 3 : GTA VI

// Distance au bord du verre : négative dedans, positive dehors.
float bord(vec2 p) {
    vec2 b = abs(p) - (demi - rayon);
    return length(max(b, 0.0)) + min(max(b.x, b.y), 0.0) - rayon;
}
vec4 lire(vec2 px, float niveau) {
    vec2 uv = clamp(px, vec2(1.0), taille - 1.0) / taille * utile;
    return textureLod(image, uv, niveau);
}
vec4 doux(vec2 px) {
    if (flou <= 0.0) return lire(px, 0.0);
    vec4 somme = vec4(0.0);
    float poids = 0.0;
    float niveau = flou < 5.0 ? min(flou, 2.0) : 2.0 + log2(flou / 5.0);
    for (int x = -3; x <= 3; x++) {
        for (int y = -3; y <= 3; y++) {
            // Plus c'est flou, plus on lit une image réduite : sinon des points apparaîtraient.
            vec2 pas = vec2(x, y);
            float force = exp(-dot(pas, pas) / 6.0);
            somme += lire(px + pas * flou * echelle, niveau) * force;
            poids += force;
        }
    }
    return somme / poids;
}
void main() {
    bool aero = style > 0.5 && style < 1.5;
    bool blocs = style > 1.5 && style < 2.5;
    bool vice = style > 2.5;
    vec2 px = place * taille;
    vec2 p = px - centre;
    float d = bord(p);

    // Autour : l'ombre, un peu plus bas que le verre, éteinte avant la limite de la zone.
    vec4 net = lire(px, 0.0);
    float o = ombre * exp(-max(bord(p + vec2(0.0, marge * 0.3)), 0.0) / (marge * 0.4));
    o *= 1.0 - smoothstep(marge * 0.4, marge * 0.95, d);
    // Sur un décor clair, une ombre noire ferait sale : elle est bleue.
    vec3 nuit = aero ? vec3(0.03, 0.25, 0.45) : vice ? vec3(0.30, 0.02, 0.24) : vec3(0.0);
    vec4 dehors = vec4(mix(net.rgb, nuit, o), net.a + (1.0 - net.a) * o);
    if (d > 1.0) { couleur = dehors; return; }

    if (blocs) {
        // Ce qu'il y a derrière devient de gros carrés, sous un bloc en relief.
        float carre = 9.0 * echelle;
        vec4 c = flou > 0.0
            ? lire((floor(p / carre) + 0.5) * carre + centre, 3.0) : lire(px, 0.0);
        c = vec4(c.rgb * (1.0 - teinte.a) + teinte.rgb * teinte.a, c.a + (1.0 - c.a) * teinte.a);
        vec2 b = demi - abs(p);
        float e = 1.5 * echelle;
        float tour = min(b.x, b.y);
        if (tour < e) c = vec4(0.0, 0.0, 0.0, 1.0);
        else if (tour < e * 2.8) {
            bool lumiere = b.x < b.y ? p.x < 0.0 : p.y > 0.0;
            c.rgb = lumiere ? mix(c.rgb, vec3(1.0), 0.42) : c.rgb * 0.5;
        }
        couleur = clamp(mix(dehors, c, 1.0 - smoothstep(-0.5, 0.5, d)), 0.0, 1.0);
        return;
    }

    vec2 n = vec2(bord(p + vec2(1.0, 0.0)) - bord(p - vec2(1.0, 0.0)),
                  bord(p + vec2(0.0, 1.0)) - bord(p - vec2(0.0, 1.0)));
    n /= max(length(n), 1e-4);
    // Un bord bombé : plat au milieu, de plus en plus courbé en approchant du tour.
    float bande = max(rayon * 0.9, 1.0);
    float t = clamp(1.0 + d / bande, 0.0, 1.0);
    vec2 devie = -n * (1.0 - sqrt(max(1.0 - t * t, 0.0))) * loupe * echelle;
    vec4 c = doux(px + devie);
    // Le rouge et le bleu ne sont pas déviés pareil : de là viennent les bords irisés.
    float fin_ = flou > 0.0 ? 1.0 : 0.0;
    vec3 milieu = lire(px + devie, fin_).rgb;
    c.r += (lire(px + devie * 0.85, fin_).r - milieu.r) * t;
    c.b += (lire(px + devie * 1.15, fin_).b - milieu.b) * t;
    float gris = dot(c.rgb, vec3(0.299, 0.587, 0.114));
    c.rgb = mix(vec3(gris), c.rgb, 1.25);
    c = vec4(c.rgb * (1.0 - teinte.a) + teinte.rgb * teinte.a, c.a + (1.0 - c.a) * teinte.a);

    if (aero) {
        // Un reflet en haut, coupé net sur les petites plaques et fondu sur les grandes.
        bool petite = demi.y < 62.0 * echelle;
        float h = (demi.y - p.y) / (petite ? demi.y * 0.96 : 64.0 * echelle);
        float reflet = h < 1.0 ? (petite ? mix(0.62, 0.20, h) : 0.60 * (1.0 - h)) : 0.0;
        float basse = petite ? 0.28 * smoothstep(1.0, 2.0, h) : 0.0;
        float clair = smoothstep(-2.6 * echelle, -1.8 * echelle, d) * 0.55;
        float b = clamp((reflet + basse + clair) * min(eclat, 1.0), 0.0, 1.0);
        c.rgb = mix(c.rgb, vec3(1.0), b);
        // Un trait bleu autour : sur un fond clair, un bord blanc ne se verrait pas.
        float tour = smoothstep(-1.5 * echelle, -0.9 * echelle, d);
        c.rgb = mix(c.rgb, vec3(0.11, 0.42, 0.66), tour * 0.55);
        couleur = clamp(mix(dehors, c, 1.0 - smoothstep(-0.7, 0.7, d)), 0.0, 1.0);
        return;
    }

    // La lumière vient d'en haut à gauche ; le bord opposé la renvoie.
    float face = dot(n, normalize(vec2(-0.55, 0.83)));
    float lisere = smoothstep(-1.9 * echelle, -0.7 * echelle, d);
    float trait_ = lisere * (0.12 + (face > 0.0 ? 0.70 : 0.45) * pow(abs(face), 1.6));
    float lueur = t * t * t * (0.05 + 0.14 * max(face, 0.0) + 0.10 * max(-face, 0.0));
    float blanc = clamp((trait_ + lueur + 0.03 * place.y) * eclat, 0.0, 1.0);
    c = vec4(c.rgb * (1.0 - blanc) + blanc, c.a + (1.0 - c.a) * blanc);
    if (vice) {
        // Le tour passe du rose à l'orange, comme le ciel.
        float avance = clamp((p.x - p.y) / (demi.x + demi.y) * 0.5 + 0.5, 0.0, 1.0);
        vec3 neon = mix(vec3(1.0, 0.24, 0.60), vec3(1.0, 0.65, 0.29), avance);
        c.rgb = mix(c.rgb, neon, clamp(lisere * 0.9 + t * t * t * 0.18, 0.0, 1.0));
    }

    couleur = clamp(mix(dehors, c, 1.0 - smoothstep(-0.7, 0.7, d)), 0.0, 1.0);
}";

/// Une plaque de verre épais : elle déforme et adoucit ce qu'il y a derrière elle.
#[derive(Clone, Copy)]
pub struct Verre {
    pub rayon: f32,
    pub flou: f32,
    /// Force de la déformation au bord.
    pub loupe: f32,
    pub teinte: Color32,
    pub eclat: f32,
    pub ombre: f32,
    /// Largeur de l'ombre.
    pub marge: f32,
    /// Couleur unie si le verre est impossible ou coupé.
    pub secours: Color32,
}

impl Verre {
    /// Le lecteur flottant, avec le flou et l'ombre choisis dans les réglages.
    pub fn lecteur(rayon: f32) -> Self {
        let r = reglages::actuels();
        Self::panneau(rayon).doser(r.flous.lecteur, r.ombres.lecteur)
    }

    /// La bande en haut d'une playlist.
    pub fn entete(rayon: f32) -> Self {
        let r = reglages::actuels();
        Self::panneau(rayon).doser(r.flous.entete, r.ombres.entete)
    }

    /// `flou` et `ombre` : en pour cent de ce qui est prévu.
    fn doser(self, flou: f32, ombre: f32) -> Self {
        Self {
            flou: self.flou * flou / 100.0,
            ombre: (self.ombre * ombre / 100.0).min(1.0),
            ..self
        }
    }

    /// Assez flou pour lire par-dessus.
    fn panneau(rayon: f32) -> Self {
        Self {
            rayon,
            flou: 3.2,
            loupe: 30.0,
            teinte: match theme::actuel() {
                Theme::Verre => Color32::from_black_alpha(82),
                Theme::Aero => Color32::from_white_alpha(150),
                Theme::Minecraft => Color32::from_rgba_unmultiplied(58, 56, 60, 200),
                Theme::Gta => Color32::from_rgba_unmultiplied(34, 8, 50, 165),
            },
            eclat: 1.0,
            ombre: if theme::aero() { 0.26 } else { 0.42 },
            marge: 16.0,
            secours: theme::menu(),
        }
    }

    /// Menus : plus sombre, car ils passent devant n'importe quoi.
    pub fn menu() -> Self {
        let r = reglages::actuels();
        let force = if theme::decore() { 0.84 } else { 0.62 };
        let verre = Self {
            teinte: theme::menu()
                .lerp_to_gamma(accent(), 0.10)
                .gamma_multiply(force),
            flou: 5.0,
            ..Self::panneau(ARRONDI_MENU)
        };
        verre.doser(r.flous.menus, r.ombres.menus)
    }

    /// Boutons ronds et boules des curseurs : presque pas flous, pour voir à travers.
    pub fn goutte(rayon: f32, teinte: Color32) -> Self {
        Self {
            rayon,
            flou: 0.0,
            loupe: rayon * 0.9,
            teinte,
            eclat: 1.25,
            ombre: 0.35,
            marge: 7.0,
            secours: theme::texte(),
        }
        .doser(100.0, reglages::actuels().ombres.boutons)
    }
}

/// La carte graphique sait-elle le faire ? On ne l'apprend qu'au premier dessin.
static POSSIBLE: AtomicBool = AtomicBool::new(true);

pub fn possible() -> bool {
    !reglages::leger() && POSSIBLE.load(Ordering::Relaxed)
}

/// Pose le verre sur ce qui est déjà dessiné dans `zone`. À appeler avant ce qui va dessus.
pub fn poser(dessin: &egui::Painter, zone: Rect, verre: Verre) {
    if zone.width() < 4.0 || zone.height() < 4.0 {
        return;
    }
    let moitie = zone.width().min(zone.height()) / 2.0;
    let rayon = if theme::carre() {
        0.0
    } else {
        verre.rayon.min(moitie)
    };
    if !possible() {
        dessin.rect_filled(zone, rayon, verre.secours);
        if verre.flou > 0.0 {
            let tour = Stroke::new(1.0, filet());
            dessin.rect_stroke(zone, rayon, tour, egui::StrokeKind::Inside);
        }
        return;
    }
    let verre = Verre { rayon, ..verre };
    let entier = zone;
    dessin.add(egui::PaintCallback {
        rect: zone.expand(verre.marge),
        callback: Arc::new(CallbackFn::new(move |infos, peintre| {
            let zone = infos.viewport_in_pixels();
            let mesures = [
                zone.left_px,
                zone.from_bottom_px,
                zone.width_px,
                zone.height_px,
            ];
            if zone.width_px > 0 && zone.height_px > 0 {
                // Le milieu du verre, compté depuis le coin en bas à gauche, comme la carte.
                let echelle = infos.pixels_per_point;
                let milieu = vec2(
                    entier.center().x * echelle - zone.left_px as f32,
                    infos.screen_size_px[1] as f32
                        - entier.center().y * echelle
                        - zone.from_bottom_px as f32,
                );
                let demi = entier.size() * echelle / 2.0;
                dessiner(peintre.gl(), mesures, echelle, &verre, milieu, demi);
            }
        })),
    });
}

/// Le verre d'un menu, à poser en premier dans son contenu.
pub fn sous_menu(ui: &egui::Ui) {
    // La taille qu'il avait à l'image d'avant : celle-ci n'est pas encore connue.
    let zone = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id));
    if let Some(zone) = zone {
        let ecran = ui.ctx().content_rect();
        poser(&ui.painter().with_clip_rect(ecran), zone, Verre::menu());
    }
}

/// Le texte d'aide d'un élément, dans une petite bulle de verre.
pub fn bulle(reponse: egui::Response, texte: &str) -> egui::Response {
    let mut bulle = egui::Tooltip::for_enabled(&reponse).gap(8.0);
    let cadre = Frame::NONE.inner_margin(Margin::symmetric(12, 7));
    bulle.popup = bulle.popup.frame(cadre);
    bulle.show(|ui| {
        let zone = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id));
        if let Some(zone) = zone {
            let ecran = ui.ctx().content_rect();
            let verre = Verre {
                rayon: 13.0,
                loupe: 12.0,
                marge: 10.0,
                ..Verre::menu()
            };
            poser(&ui.painter().with_clip_rect(ecran), zone, verre);
        }
        ui.set_max_width(ui.spacing().tooltip_width.min(320.0));
        ui.add(Label::new(RichText::new(texte).font(titre(12.5))));
    });
    reponse
}

/// Style des menus : leur cadre disparaît, le verre prend sa place.
pub fn style_menu(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    style.visuals.window_fill = Color32::TRANSPARENT;
    style.visuals.window_stroke = Stroke::NONE;
    style.visuals.popup_shadow = egui::Shadow::NONE;
}

fn dessiner(
    gl: &glow::Context,
    [x, y, l, h]: [i32; 4],
    echelle: f32,
    verre: &Verre,
    milieu: Vec2,
    demi: Vec2,
) {
    // Tailles arrondies au-dessus : bien moins d'images différentes à garder.
    let cote = |n: i32| (n + 63) / 64 * 64;
    let grande = [cote(l), cote(h)];
    let mut preparation = OUTILS.lock().unwrap();
    if matches!(*preparation, Preparation::AFaire) {
        *preparation = match preparer(gl) {
            Ok(outils) => Preparation::Prete(outils),
            Err(erreur) => {
                eprintln!("Verre indisponible : {erreur}");
                POSSIBLE.store(false, Ordering::Relaxed);
                Preparation::Impossible
            }
        };
    }
    let Preparation::Prete(outils) = &mut *preparation else {
        return;
    };
    // SAFETY : egui appelle ceci sur le fil du dessin, avec le contexte actif, et remet
    // ensuite son propre état en place.
    unsafe {
        gl.active_texture(glow::TEXTURE0);
        let Some(image) = image(gl, &mut outils.images, grande) else {
            return;
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(image));
        gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, l, h);
        // Même sans flou : une image sans ses réductions se lirait toute noire.
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.use_program(Some(outils.programme));
        gl.bind_vertex_array(Some(outils.sommets));
        let v = &outils.variables;
        gl.uniform_1_i32(v[0].as_ref(), 0);
        gl.uniform_2_f32(v[1].as_ref(), l as f32, h as f32);
        gl.uniform_2_f32(v[11].as_ref(), milieu.x, milieu.y);
        gl.uniform_2_f32(v[12].as_ref(), demi.x, demi.y);
        let part = |i: usize, n: i32| n as f32 / grande[i] as f32;
        gl.uniform_2_f32(v[2].as_ref(), part(0, l), part(1, h));
        for (i, valeur) in [
            (3, echelle),
            (4, verre.rayon * echelle),
            (5, verre.marge * echelle),
            (6, verre.flou),
            (7, verre.loupe),
            (9, verre.eclat),
            (10, verre.ombre),
        ] {
            gl.uniform_1_f32(v[i].as_ref(), valeur);
        }
        let [r, g, b, a] = verre
            .teinte
            .to_srgba_unmultiplied()
            .map(|c| f32::from(c) / 255.0);
        gl.uniform_4_f32(v[8].as_ref(), r, g, b, a);
        gl.uniform_1_f32(v[13].as_ref(), theme::actuel() as u8 as f32);
        // On remplace les pixels au lieu de les mélanger : la transparence est déjà comprise.
        gl.disable(glow::BLEND);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.enable(glow::BLEND);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        gl.bind_texture(glow::TEXTURE_2D, None);
    }
}

/// L'image de cette taille, créée si besoin. Les plus anciennes sont libérées.
unsafe fn image(
    gl: &glow::Context,
    images: &mut Vec<([i32; 2], glow::Texture)>,
    taille: [i32; 2],
) -> Option<glow::Texture> {
    const MAXIMUM: usize = 16;
    if let Some(place) = images.iter().position(|(t, _)| *t == taille) {
        // Remise à la fin : on libère celles qui n'ont pas servi depuis longtemps.
        let connue = images.remove(place);
        images.push(connue);
        return Some(connue.1);
    }
    // SAFETY : appelée par `dessiner`, avec le même contexte actif.
    unsafe {
        if images.len() >= MAXIMUM {
            gl.delete_texture(images.remove(0).1);
        }
        let image = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(image));
        for (reglage, valeur) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32),
            // Le flou ne lit que les trois premières réductions.
            (glow::TEXTURE_MAX_LEVEL, 3),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, reglage, valeur);
        }
        let [l, h] = taille;
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            l,
            h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        images.push((taille, image));
        Some(image)
    }
}

fn preparer(gl: &glow::Context) -> Result<Outils, String> {
    // SAFETY : même contexte que `dessiner` ; chaque objet créé est gardé jusqu'à la fin.
    unsafe {
        let programme = gl.create_program()?;
        for (genre, source) in [
            (glow::VERTEX_SHADER, SOMMETS),
            (glow::FRAGMENT_SHADER, PIXELS),
        ] {
            let partie = gl.create_shader(genre)?;
            gl.shader_source(partie, source);
            gl.compile_shader(partie);
            if !gl.get_shader_compile_status(partie) {
                return Err(gl.get_shader_info_log(partie));
            }
            gl.attach_shader(programme, partie);
        }
        gl.link_program(programme);
        if !gl.get_program_link_status(programme) {
            return Err(gl.get_program_info_log(programme));
        }
        Ok(Outils {
            programme,
            sommets: gl.create_vertex_array()?,
            variables: VARIABLES.map(|nom| gl.get_uniform_location(programme, nom)),
            images: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La souris posée sur un bouton montre son nom, sur une plaque de verre à sa taille.
    #[test]
    fn bulle_en_verre() {
        let ctx = egui::Context::default();
        let ici = pos2(100.0, 100.0);
        let mut temps = 0.0;
        let mut image = |events: Vec<egui::Event>| {
            temps += 0.3;
            let entree = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                time: Some(temps),
                events,
                ..egui::RawInput::default()
            };
            let mut sortie = ctx.run_ui(entree, |ui| {
                let zone = Rect::from_center_size(ici, Vec2::splat(32.0));
                let reponse = ui.interact(zone, egui::Id::unique("bouton"), Sense::click());
                bulle(reponse, "Actualiser");
            });
            sortie.textures_delta.clear();
            sortie.shapes.iter().find_map(|s| match &s.shape {
                Shape::Callback(verre) => Some(verre.rect),
                _ => None,
            })
        };
        assert_eq!(image(vec![egui::Event::PointerMoved(ici)]), None);
        let verre = (0..8).find_map(|_| image(vec![])).expect("la bulle");
        // Sous le bouton, sans le toucher, ombre à part.
        assert!(verre.top() + 10.0 >= ici.y + 16.0 + 6.0, "{verre:?}");
        assert!((60.0..200.0).contains(&verre.width()), "{verre:?}");
    }

    #[test]
    fn doses_du_verre() {
        let verre = Verre::panneau(20.0);
        assert_eq!(verre.doser(100.0, 100.0).flou, verre.flou);
        assert_eq!(verre.doser(0.0, 0.0).flou, 0.0);
        assert!(verre.doser(200.0, 900.0).ombre <= 1.0);
    }
}
