# Builds the Windows installer from the files of the zip, so both carry the same programs:
#   windows/dist/Squire-<version>[+<build id>]-windows-x64-setup.exe and a .sha256 file (sha256sum's format).
# Runs windows/build-zip.ps1 first (its requirements and BUILD_SUFFIX apply), then compiles windows/setup.iss.
# Not signed: SmartScreen warns once.
#
# Needs Inno Setup 6.7 (https://jrsoftware.org/isdl.php, or: winget install -e --id JRSoftware.InnoSetup). ISCC = the
# path of its ISCC.exe if it is not in the usual folders.
#   powershell -File windows/build-installer.ps1

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Dist = Join-Path $PSScriptRoot 'dist'

$iscc = @(
    $env:ISCC
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 not found: winget install -e --id JRSoftware.InnoSetup, or set ISCC' }

$started = Get-Date
& (Join-Path $PSScriptRoot 'build-zip.ps1')
$zip = Get-ChildItem $Dist -Filter 'Squire-*-windows-x64.zip' | Where-Object { $_.LastWriteTime -ge $started }
if (@($zip).Count -ne 1) { throw 'build-zip.ps1 wrote no zip' }
$Full = $zip.Name -replace '^Squire-(.+)-windows-x64\.zip$', '$1'
$Numeric = $Full -replace '[-+].*$', ''

# the icon squire-win's build.rs assembled (rust/build/windows_resource.rs); cargo's folders below build/ differ by version
$icon = Get-ChildItem (Join-Path $Root 'rust/target/release/build/squire-win*') -Recurse -Filter squire.ico |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $icon) { throw 'no squire.ico from the build of squire-win' }

$Stage = Join-Path $Dist 'stage'
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
try {
    Expand-Archive $zip.FullName $Stage
    & $iscc /Qp "/DFullVersion=$Full" "/DNumericVersion=$Numeric" "/DSource=$(Join-Path $Stage 'Squire')" `
        "/DIcon=$($icon.FullName)" "/O$Dist" (Join-Path $PSScriptRoot 'setup.iss')
    if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }
} finally {
    if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
}

$Name = "Squire-$Full-windows-x64-setup.exe"
$Setup = Join-Path $Dist $Name
$hash = (Get-FileHash -Algorithm SHA256 $Setup).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText("$Setup.sha256", "$hash  $Name`n", (New-Object System.Text.UTF8Encoding($false)))
Write-Host $Setup
Get-Content "$Setup.sha256"
