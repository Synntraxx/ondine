# Fabrique "Installer Ondine.exe" : le seul fichier a envoyer a un ami.
# Il ne contient ni tes cles, ni Soloist (telecharge chez Spotify), ni ton nom d'utilisateur.
$ErrorActionPreference = 'Stop'
$projet = $PSScriptRoot
$resultat = Join-Path (Split-Path $projet) 'Installer Ondine.exe'
$cible = Join-Path $projet 'target\partage'

# crt-static : aucun composant Microsoft a installer. remap : efface les chemins de ce PC.
$options = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$projet=ondine", "--remap-path-prefix=$HOME=pc"
$env:CARGO_ENCODED_RUSTFLAGS = $options -join [char]0x1f
# Pareil pour les bibliotheques en C.
$env:CL = "/d1trimfile:$HOME\"
try {
    & (Join-Path $HOME '.cargo\bin\cargo.exe') build --release --bin lecteur --manifest-path (Join-Path $projet 'Cargo.toml') --target-dir $cible
    if ($LASTEXITCODE -ne 0) { throw 'La compilation a echoue.' }
} finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS, Env:CL
}
Copy-Item (Join-Path $cible 'release\lecteur.exe') $resultat -Force
Write-Output "Fichier a envoyer : $resultat"
