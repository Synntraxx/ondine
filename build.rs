//! Donne au fichier .exe son icône et son nom dans Windows.

fn main() {
    println!("cargo::rerun-if-changed=assets/ondine.ico");
    let mut ressources = winresource::WindowsResource::new();
    ressources
        .set_icon("assets/ondine.ico")
        .set("ProductName", "Ondine")
        .set("FileDescription", "Ondine, lecteur de musique");
    if let Err(erreur) = ressources.compile() {
        // Sans icône, Ondine marche quand même.
        println!("cargo::warning=icône non ajoutée : {erreur}");
    }
}
