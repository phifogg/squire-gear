# Builds squire.exe (the CLI), squire-tray.exe (the tray) and squire-settings.exe (the settings window) and zips them for Windows (x64):
#   windows/dist/Squire-<version>[+<build id>]-windows-x64.zip and a .sha256 file (sha256sum's format).
# The zip holds one folder "Squire" with the three exes, LICENSE and README.txt. Not signed: SmartScreen warns once.
# The Windows App Runtime the settings window needs is not in it (docs/windows.md).
#
# The build id (squire --version, the tray's About, the exes' product version and the file name) is BUILD_SUFFIX if
# set (CI: pr<N>.<date>.<sha7> for pull requests; set but empty on a release tag = none), else tools/build-id.sh
# (<branch>.<date>.<sha7>[.dirty]; nothing at the release tag), like linux/build-packages.sh.
#
# Needs: the MSVC Rust toolchain (rust/rust-toolchain.toml), the Visual Studio Build Tools (C++, Windows SDK: the
# resource compiler) and Git for Windows (its sh runs tools/build-id.sh). Windows PowerShell 5.1 or PowerShell 7.
#   powershell -File windows/build-zip.ps1

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot

# the product version, stated first in rust/Cargo.toml's [workspace.package] (tools/version.sh)
$toml = Get-Content -Raw (Join-Path $Root 'rust/Cargo.toml')
if ($toml -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { throw 'no version in rust/Cargo.toml' }
$Version = $Matches[1]

if (Test-Path Env:BUILD_SUFFIX) {
    $BuildId = $env:BUILD_SUFFIX
} else {
    $sh = Get-Command sh -ErrorAction SilentlyContinue
    if (-not $sh) {
        $git = (Get-Command git -ErrorAction Stop).Source
        $sh = Join-Path (Split-Path -Parent (Split-Path -Parent $git)) 'bin/sh.exe'
        if (-not (Test-Path $sh)) { throw 'tools/build-id.sh needs sh (Git for Windows), or set BUILD_SUFFIX' }
    }
    $BuildId = (& $sh (Join-Path $Root 'tools/build-id.sh') | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'tools/build-id.sh failed' }
}
$Full = if ($BuildId) { "$Version+$BuildId" } else { $Version }
Write-Host "Squire $Full"

Push-Location (Join-Path $Root 'rust')
try {
    $env:SQUIRE_BUILD = $BuildId
    cargo build --locked --release -p squire-cli -p squire-win -p squire-winui
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
} finally {
    Pop-Location
}
$Bin = Join-Path $Root 'rust/target/release'
$shown = (& (Join-Path $Bin 'squire.exe') --version | Out-String).Trim()
if ($shown -ne "squire $Full") { throw "squire --version says '$shown', expected 'squire $Full'" }

$Dist = Join-Path $PSScriptRoot 'dist'
$Name = "Squire-$Full-windows-x64.zip"
$Stage = Join-Path $Dist 'stage/Squire'
if (Test-Path (Join-Path $Dist 'stage')) { Remove-Item -Recurse -Force (Join-Path $Dist 'stage') }
New-Item -ItemType Directory -Force $Stage | Out-Null
foreach ($exe in 'squire.exe', 'squire-tray.exe', 'squire-settings.exe') { Copy-Item (Join-Path $Bin $exe) $Stage }
Copy-Item (Join-Path $Root 'LICENSE') (Join-Path $Stage 'LICENSE.txt')
Copy-Item (Join-Path $PSScriptRoot 'README.txt') $Stage

$Zip = Join-Path $Dist $Name
Remove-Item -Force -ErrorAction SilentlyContinue $Zip, "$Zip.sha256"
# Each entry named "Squire/<file>" here: Compress-Archive and ZipFile.CreateFromDirectory in Windows PowerShell 5.1
# write "Squire\README.txt", which unzip on Linux / macOS takes as one file name with a backslash in it
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::Open($Zip, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in Get-ChildItem $Stage | Sort-Object Name) {
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $file.FullName, "Squire/$($file.Name)", [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
    }
} finally {
    $archive.Dispose()
}
Remove-Item -Recurse -Force (Join-Path $Dist 'stage')

# "<hash>  <name>\n" like sha256sum / shasum, so `sha256sum -c` checks it too
$hash = (Get-FileHash -Algorithm SHA256 $Zip).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText("$Zip.sha256", "$hash  $Name`n", (New-Object System.Text.UTF8Encoding($false)))
Write-Host $Zip
Get-Content "$Zip.sha256"
