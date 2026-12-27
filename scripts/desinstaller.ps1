# Retire Cahier pour l'utilisateur courant. Les documents, les récents et les copies de
# récupération (%APPDATA%\Cahier) restent en place.
$ErrorActionPreference = 'Stop'
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Cahier'
$hkcu = [Microsoft.Win32.Registry]::CurrentUser

$k = $hkcu.OpenSubKey('Software\Cahier')
$ancien = $null
if ($k) { $ancien = $k.GetValue('AncienProgIdDpr'); $k.Close() }

$k = $hkcu.OpenSubKey('Software\Classes\.dpr', $true)
if ($k) {
    if ($k.GetValue('') -eq 'Cahier.Document') {
        if ($ancien) { $k.SetValue('', $ancien) } else { $k.DeleteValue('', $false) }
    }
    $k.Close()
}
$k = $hkcu.OpenSubKey('Software\Classes\.dpr\OpenWithProgids', $true)
if ($k) { $k.DeleteValue('Cahier.Document', $false); $k.Close() }
# Des clés .dpr restées vides masqueraient une association posée pour tout le PC.
foreach ($cle in 'Software\Classes\.dpr\OpenWithProgids', 'Software\Classes\.dpr') {
    $k = $hkcu.OpenSubKey($cle)
    if (-not $k) { continue }
    $vide = $k.ValueCount -eq 0 -and $k.SubKeyCount -eq 0
    $k.Close()
    if ($vide) { $hkcu.DeleteSubKey($cle, $false) }
}
$k = $hkcu.OpenSubKey('Software\RegisteredApplications', $true)
if ($k) { $k.DeleteValue('Cahier', $false); $k.Close() }

foreach ($cle in 'Software\Classes\Cahier.Document', 'Software\Classes\Applications\cahier.exe', 'Software\Cahier') {
    $hkcu.DeleteSubKeyTree($cle, $false)
}

$lien = Join-Path ([Environment]::GetFolderPath('Programs')) 'Cahier.lnk'
if (Test-Path -LiteralPath $lien) { Remove-Item -LiteralPath $lien -Force }

Add-Type -Namespace Cahier -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(int evenement, uint drapeaux, System.IntPtr a, System.IntPtr b);'
[Cahier.Shell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)

# Un programme encore ouvert garde son fichier : il est signalé, jamais fermé.
if (Test-Path -LiteralPath $destination) {
    Get-ChildItem -LiteralPath $destination -File | Remove-Item -Force -ErrorAction SilentlyContinue
    if (Get-ChildItem -LiteralPath $destination -Force) {
        Write-Warning "Cahier est encore ouvert : supprimez $destination après l'avoir fermé."
    } else {
        Remove-Item -LiteralPath $destination -Force
    }
}

Write-Host 'Cahier est retiré.'
