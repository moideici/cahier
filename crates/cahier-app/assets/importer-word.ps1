# Lit les entrees de correction automatique du Word installe (instance invisible) et les ecrit en JSON.
$ErrorActionPreference = 'Stop'
$sortie = $env:CAHIER_SORTIE
if (-not $sortie) { exit 2 }
$w = $null
try {
    $w = New-Object -ComObject Word.Application
    $w.Visible = $false
    $w.DisplayAlerts = 0
    $liste = New-Object System.Collections.Generic.List[object]
    foreach ($e in $w.AutoCorrect.Entries) {
        if (-not $e.RichText) { $liste.Add(@([string]$e.Name, [string]$e.Value)) }
    }
    $json = ConvertTo-Json -InputObject @{ entries = $liste.ToArray() } -Depth 4 -Compress
    $tmp = "$sortie.tmp"
    [System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination $sortie -Force
    Write-Output $liste.Count
}
finally {
    if ($w) { $w.Quit([ref]0) }
}
