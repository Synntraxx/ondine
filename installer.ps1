# Compile Ondine en version rapide et met un lanceur sur le bureau.
# A relancer apres chaque modification du code.
$ErrorActionPreference = 'Stop'
$projet = $PSScriptRoot
$racine = Split-Path $projet
$programme = Join-Path $racine 'Ondine.exe'

$cargo = Join-Path $HOME '.cargo\bin\cargo.exe'
& $cargo build --release --bin lecteur --manifest-path (Join-Path $projet 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'La compilation a echoue.' }

try {
    Copy-Item (Join-Path $projet 'target\release\lecteur.exe') $programme -Force
} catch {
    # Ondine est ouverte. Windows accepte de renommer un programme ouvert, pas de l'effacer :
    # la nouvelle version demarrera au prochain lancement, et effacera l'ancienne.
    $ancien = Join-Path $racine 'Ondine.ancien.exe'
    if (Test-Path $ancien) { Remove-Item $ancien -Force }
    Rename-Item $programme 'Ondine.ancien.exe'
    try { Copy-Item (Join-Path $projet 'target\release\lecteur.exe') $programme }
    catch { Rename-Item $ancien 'Ondine.exe'; throw }
    Write-Output 'Ondine est ouverte : ferme-la et rouvre-la pour avoir la nouvelle version.'
}

$bureau = [Environment]::GetFolderPath('Desktop')
$raccourci = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $bureau 'Ondine.lnk'))
$raccourci.TargetPath = $programme
$raccourci.WorkingDirectory = $racine
$raccourci.IconLocation = Join-Path $projet 'assets\ondine.ico'
$raccourci.Description = 'Ondine, lecteur de musique'
$raccourci.Save()
Write-Output "Lanceur cree : $(Join-Path $bureau 'Ondine.lnk')"
