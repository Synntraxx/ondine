//! Verre dépoli à l'intérieur de la fenêtre : relit ce qui vient d'être dessiné et le floute.

use std::sync::{Arc, Mutex};

use eframe::egui_glow::CallbackFn;
use eframe::glow::{self, HasContext};

use super::*;

struct Outils {
    programme: glow::Program,
    sommets: glow::VertexArray,
    /// Emplacement des variables du programme : image, taille, echelle, rayon.
    variables: [Option<glow::UniformLocation>; 4],
    /// Une image par taille de zone, réutilisée : en recréer à chaque fois coûte très cher.
    images: Vec<([i32; 2], glow::Texture)>,
}

enum Preparation {
    AFaire,
    Prete(Outils),
    /// Carte graphique trop ancienne : pas de flou, mais tout le reste marche.
    Impossible,
}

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
uniform vec2 taille;
uniform float echelle;
uniform float rayon;
void main() {
    vec4 net = textureLod(image, place, 0.0);
    vec4 somme = vec4(0.0);
    float poids = 0.0;
    for (int x = -4; x <= 4; x++) {
        for (int y = -4; y <= 4; y++) {
            vec2 pas = vec2(x, y);
            float force = exp(-dot(pas, pas) / 9.0);
            somme += textureLod(image, place + pas * 4.5 * echelle / taille, 2.0) * force;
            poids += force;
        }
    }
    vec4 flou = somme / poids;
    vec2 bord = abs(place * taille - taille / 2.0) - (taille / 2.0 - rayon);
    float distance = length(max(bord, 0.0)) + min(max(bord.x, bord.y), 0.0) - rayon;
    float part = 1.0 - smoothstep(-0.7, 0.7, distance);
    couleur = mix(net, flou, part);
}";

/// Floute ce qui est déjà dessiné dans `zone`, une carte aux coins ronds. À appeler après le contenu à flouter.
pub fn poser(ui: &egui::Ui, zone: Rect, rayon: f32) {
    if reglages::leger() {
        // Version légère : une carte opaque.
        ui.painter().rect_filled(zone, rayon, MENU);
        return;
    }
    if zone.width() < 2.0 || zone.height() < 2.0 {
        return;
    }
    ui.painter().add(egui::PaintCallback {
        rect: zone,
        callback: Arc::new(CallbackFn::new(move |infos, peintre| {
            let zone = infos.viewport_in_pixels();
            let mesures = [
                zone.left_px,
                zone.from_bottom_px,
                zone.width_px,
                zone.height_px,
            ];
            if zone.width_px > 0 && zone.height_px > 0 {
                dessiner(peintre.gl(), mesures, infos.pixels_per_point, rayon);
            }
        })),
    });
}

fn dessiner(gl: &glow::Context, [x, y, l, h]: [i32; 4], echelle: f32, rayon: f32) {
    let mut preparation = OUTILS.lock().unwrap();
    if matches!(*preparation, Preparation::AFaire) {
        *preparation = match preparer(gl) {
            Ok(outils) => Preparation::Prete(outils),
            Err(erreur) => {
                eprintln!("Flou indisponible : {erreur}");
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
        let Some(image) = image(gl, &mut outils.images, [l, h]) else {
            return;
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(image));
        gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, l, h);
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.use_program(Some(outils.programme));
        gl.bind_vertex_array(Some(outils.sommets));
        let [v_image, v_taille, v_echelle, v_rayon] = &outils.variables;
        gl.uniform_1_i32(v_image.as_ref(), 0);
        gl.uniform_2_f32(v_taille.as_ref(), l as f32, h as f32);
        gl.uniform_1_f32(v_echelle.as_ref(), echelle);
        gl.uniform_1_f32(v_rayon.as_ref(), rayon * echelle);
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
    const MAXIMUM: usize = 8;
    if let Some((_, image)) = images.iter().find(|(t, _)| *t == taille) {
        return Some(*image);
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
            // Le flou ne lit que les deux premières réductions.
            (glow::TEXTURE_MAX_LEVEL, 2),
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
            variables: ["image", "taille", "echelle", "rayon"]
                .map(|nom| gl.get_uniform_location(programme, nom)),
            images: Vec::new(),
        })
    }
}
