# Installs the newest windows/dist/*-setup.exe silently into a folder of its own, checks what it leaves, installs it again
# over a running tray and uninstalls it. Run by release.yml; locally it refuses when Squire is already installed. The tray
# it starts reads the batteries of connected devices, nothing else.
#   powershell -File windows/test-installer.ps1

$ErrorActionPreference = 'Stop'
$setup = Get-ChildItem (Join-Path $PSScriptRoot 'dist/Squire-*-windows-x64-setup.exe') |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $setup) { throw 'no installer in windows/dist: run windows/build-installer.ps1' }
$dir = Join-Path ([System.IO.Path]::GetTempPath()) 'squire-installer-test'
$log = "$dir.log"
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\io.github.phifogg.Squire_is1'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Squire.lnk'
$tray = Join-Path $dir 'squire-tray.exe'

function Assert-That($condition, $what) {
    if (-not $condition) { throw "failed: $what (log: $log)" }
    Write-Host "ok: $what"
}
function Get-RunEntry { (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).Squire }
function Invoke-Setup($exe, $arguments) {
    $p = Start-Process $exe $arguments -Wait -PassThru
    Assert-That ($p.ExitCode -eq 0) "$(Split-Path -Leaf $exe) exit code 0"
}

if ((Test-Path $uninstallKey) -or (Get-RunEntry)) { throw 'Squire is installed or launches at login here: not touching it' }
if (Get-Process squire-tray -ErrorAction SilentlyContinue) { throw 'a Squire tray is running: quit it first' }

$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Invoke-Setup $setup.FullName ($quiet + "/DIR=`"$dir`"", "/LOG=`"$log`"", '/TASKS=login')
foreach ($file in 'squire.exe', 'squire-tray.exe', 'squire-settings.exe', 'LICENSE.txt', 'README.txt') {
    Assert-That (Test-Path (Join-Path $dir $file)) "$file installed"
}
$version = (& (Join-Path $dir 'squire.exe') --version | Out-String).Trim()
Assert-That ($version -eq "squire $((Get-ItemProperty $uninstallKey).DisplayVersion)") "$version in Windows' app list"
Assert-That (Test-Path $shortcut) 'Start menu entry'
Assert-That ((Get-RunEntry) -eq "`"$tray`"") 'launch at login points at the installed tray'
Assert-That (Select-String -Quiet -SimpleMatch 'Windows App Runtime: ' $log) 'looked for the Windows App Runtime'

$running = Start-Process $tray -PassThru
Start-Sleep 3
Assert-That (-not $running.HasExited) 'the tray runs'
Invoke-Setup $setup.FullName ($quiet + "/DIR=`"$dir`"", "/LOG=`"$log`"")
Assert-That $running.WaitForExit(5000) 'an update ends the running tray'

$running = Start-Process $tray -PassThru
Start-Sleep 3
Invoke-Setup (Join-Path $dir 'unins000.exe') $quiet
Assert-That $running.WaitForExit(5000) 'the uninstaller ends the running tray'
# the uninstaller deletes itself from a copy that outlives it for a moment
for ($i = 0; $i -lt 50 -and (Test-Path $dir); $i++) { Start-Sleep -Milliseconds 200 }
Assert-That (-not (Test-Path $dir)) 'the folder is gone'
Assert-That (-not (Test-Path $uninstallKey)) "gone from Windows' app list"
Assert-That (-not (Test-Path $shortcut)) 'Start menu entry gone'
Assert-That (-not (Get-RunEntry)) 'launch at login gone'
Remove-Item -Force $log
