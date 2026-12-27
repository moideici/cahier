# Installe Cahier pour l'utilisateur courant : programme, menu Démarrer, association .dpr.
# Usage : .\scripts\installer.ps1 [-SansCompilation]
# Rien ne demande de droits d'administrateur ; rien n'est fermé de force.
param([switch]$SansCompilation)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
$release = Join-Path $racine 'target\release'
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Cahier'
$programmes = 'cahier.exe', 'cahier-mcp.exe'

# Un exe en cours d'usage ne s'écrase pas, mais Windows permet de le renommer.
function Move-LockedFile([string]$Chemin) {
    if (-not (Test-Path -LiteralPath $Chemin)) { return }
    try {
        [IO.File]::Open($Chemin, 'Open', 'ReadWrite', 'None').Close()
    } catch {
        $nom = '{0}.{1:yyyyMMddHHmmssfff}.old' -f (Split-Path -Leaf $Chemin), (Get-Date)
        Rename-Item -LiteralPath $Chemin -NewName $nom
        Write-Host "En cours d'usage, renommé : $Chemin"
    }
}

if (-not $SansCompilation) {
    $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
    if (-not $cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
    # cargo garde un second lien sur chaque exe dans deps : les deux doivent être libres.
    foreach ($p in $programmes) {
        Move-LockedFile (Join-Path $release $p)
        Move-LockedFile (Join-Path $release "deps\$($p -replace '-', '_')")
        Move-LockedFile (Join-Path $release "deps\$p")
    }
    # cargo écrit sa progression sur stderr : redirigé, PowerShell 5.1 l'arrêterait avec 'Stop'.
    $ErrorActionPreference = 'Continue'
    & $cargo build --release --workspace --bins --manifest-path (Join-Path $racine 'Cargo.toml')
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw 'La compilation a échoué.' }
}

if (-not (Test-Path -LiteralPath (Join-Path $release 'cahier.exe'))) {
    throw "cahier.exe est absent de $release."
}

New-Item -ItemType Directory -Force -Path $destination | Out-Null
# Les restes d'installations précédentes, s'ils ne tournent plus.
Get-ChildItem -LiteralPath $destination -Filter '*.old' | Remove-Item -Force -ErrorAction SilentlyContinue

foreach ($p in $programmes) {
    $source = Join-Path $release $p
    if (-not (Test-Path -LiteralPath $source)) {
        Write-Host "Absent, non installé : $p"
        continue
    }
    $cible = Join-Path $destination $p
    Move-LockedFile $cible
    Copy-Item -LiteralPath $source -Destination $cible -Force
}
foreach ($i in 'cahier.ico', 'document.ico') {
    Copy-Item -LiteralPath (Join-Path $racine "design\logo\$i") -Destination $destination -Force
}

$exe = Join-Path $destination 'cahier.exe'
$iconeDocument = Join-Path $destination 'document.ico'

# Raccourci du menu Démarrer.
$lien = Join-Path ([Environment]::GetFolderPath('Programs')) 'Cahier.lnk'
$raccourci = (New-Object -ComObject WScript.Shell).CreateShortcut($lien)
$raccourci.TargetPath = $exe
$raccourci.WorkingDirectory = [Environment]::GetFolderPath('MyDocuments')
$raccourci.IconLocation = "$exe,0"
$raccourci.Description = 'Cahier'
$raccourci.Save()

# Association .dpr, dans HKCU seulement.
function Set-RegistryValue([string]$Cle, [string]$Nom, [string]$Valeur) {
    $k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($Cle)
    try { $k.SetValue($Nom, $Valeur) } finally { $k.Close() }
}

$ouvrir = '"{0}" "%1"' -f $exe
$progid = 'Software\Classes\Cahier.Document'
Set-RegistryValue $progid '' 'Document Cahier'
Set-RegistryValue "$progid\DefaultIcon" '' "$iconeDocument,0"
Set-RegistryValue "$progid\shell\open\command" '' $ouvrir

# L'ancien choix est gardé pour la désinstallation (.dpr est aussi l'extension de Delphi).
$k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Software\Classes\.dpr')
$ancien = $k.GetValue('')
$k.Close()
if ($ancien -and $ancien -ne 'Cahier.Document') {
    Set-RegistryValue 'Software\Cahier' 'AncienProgIdDpr' $ancien
}
Set-RegistryValue 'Software\Classes\.dpr' '' 'Cahier.Document'
Set-RegistryValue 'Software\Classes\.dpr\OpenWithProgids' 'Cahier.Document' ''

# « Ouvrir avec » et Paramètres > Applications par défaut.
Set-RegistryValue 'Software\Classes\Applications\cahier.exe' 'FriendlyAppName' 'Cahier'
Set-RegistryValue 'Software\Classes\Applications\cahier.exe\SupportedTypes' '.dpr' ''
Set-RegistryValue 'Software\Classes\Applications\cahier.exe\shell\open\command' '' $ouvrir
Set-RegistryValue 'Software\Cahier\Capabilities' 'ApplicationName' 'Cahier'
Set-RegistryValue 'Software\Cahier\Capabilities' 'ApplicationDescription' 'Traitement de texte pour les cours'
Set-RegistryValue 'Software\Cahier\Capabilities\FileAssociations' '.dpr' 'Cahier.Document'
Set-RegistryValue 'Software\RegisteredApplications' 'Cahier' 'Software\Cahier\Capabilities'

# L'explorateur relit les associations et les icônes.
Add-Type -Namespace Cahier -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(int evenement, uint drapeaux, System.IntPtr a, System.IntPtr b);'
[Cahier.Shell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)

# Un choix fait à la main dans l'explorateur l'emporte, et Windows interdit de l'écrire par script.
$choix = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.dpr\UserChoice'
$progidChoisi = (Get-ItemProperty -Path $choix -ErrorAction SilentlyContinue).ProgId
if ($progidChoisi -and $progidChoisi -ne 'Cahier.Document') {
    Write-Warning "Windows ouvre encore les .dpr avec « $progidChoisi » : clic droit sur un .dpr > Ouvrir avec > Choisir une autre application > Cahier > Toujours."
}

Write-Host "Cahier est installé dans $destination"
