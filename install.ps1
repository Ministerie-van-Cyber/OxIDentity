# OxIDentity installer for Windows 10 and 11.
# Run it from the unzipped download or from the cloned repository:
#   powershell -ExecutionPolicy Bypass -File .\install.ps1
#   -NoDesktop   no shortcut on the desktop
#   -Uninstall   remove OxIDentity; your designs and settings are kept
# Everything goes in your own account; no administrator rights are needed.
# Keep this file plain ASCII: Windows PowerShell 5.1 misreads anything else.
param([switch]$NoDesktop, [switch]$Uninstall)
$ErrorActionPreference = "Stop"

$dir = Join-Path $env:LOCALAPPDATA "Programs\OxIDentity"
$exe = Join-Path $dir "oxidentity.exe"
$icon = Join-Path $dir "oxidentity.ico"
$links = @(
    (Join-Path ([Environment]::GetFolderPath("Programs")) "OxIDentity.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "OxIDentity.lnk")
)
$classes = "HKCU:\Software\Classes"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\OxIDentity"
$dutch = (Get-UICulture).TwoLetterISOLanguageName -eq "nl"
function T($nl, $en) { if ($dutch) { $nl } else { $en } }

function Set-UserPath([scriptblock]$change) {
    # Read without expanding, so entries such as %USERPROFILE%\bin stay as they are.
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Environment")
    $old = [string]$key.GetValue("Path", "", "DoNotExpandEnvironmentNames")
    $new = (& $change @($old -split ";" | Where-Object { $_ -and $_ -ne $dir })) -join ";"
    if ($new -ne $old) { $key.SetValue("Path", $new, "ExpandString") }
    $key.Close()
}

if (Get-Process oxidentity -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    Write-Host (T "Sluit OxIDentity eerst af." "Close OxIDentity first.") -ForegroundColor Yellow
    exit 1
}

if ($Uninstall) {
    Set-Location $env:TEMP
    foreach ($p in $links + "$classes\.roest" + "$classes\OxIDentity.Design" + $entry + $dir) {
        if (Test-Path $p) { Remove-Item $p -Recurse -Force }
    }
    Set-UserPath { param($p) $p }
    Write-Host (T "OxIDentity is verwijderd. Uw ontwerpen en instellingen zijn er nog." "OxIDentity has been removed. Your designs and settings are still there.")
    exit 0
}

Set-Location $PSScriptRoot
Write-Host (T "OxIDentity installeren" "Installing OxIDentity") -ForegroundColor Cyan
if ((Test-Path "oxidentity.exe") -and (Test-Path "oxidentity-cli.exe")) {
    $from = $PSScriptRoot
} elseif (Test-Path "crates\app\Cargo.toml") {
    $cargo = Join-Path $env:USERPROFILE ".cargo\bin"
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:Path = "$cargo;$env:Path" }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host (T "Rust is nodig om te bouwen:" "Rust is needed to build:") -ForegroundColor Yellow
        Write-Host "  winget install Rustlang.Rustup"
        Write-Host "  winget install Microsoft.VisualStudio.2022.BuildTools --override `"--passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended`""
        Write-Host (T "Open daarna een nieuw venster en start dit script opnieuw." "Then open a new window and run this script again.")
        exit 1
    }
    Write-Host (T "Bouwen; de eerste keer duurt dat enkele minuten..." "Building; the first time takes a few minutes...")
    # cargo reports progress on stderr, which must not count as an error.
    $ErrorActionPreference = "Continue"
    cargo build --release --locked -p oxidentity
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) { Write-Host (T "Bouwen is mislukt." "The build failed.") -ForegroundColor Red; exit 1 }
    $from = Join-Path $PSScriptRoot "target\release"
} else {
    Write-Host (T "Zet dit script in de map met oxidentity.exe en oxidentity-cli.exe, of in de broncode." "Put this script in the folder with oxidentity.exe and oxidentity-cli.exe, or in the source code.") -ForegroundColor Red
    exit 1
}

New-Item -ItemType Directory -Force $dir | Out-Null
foreach ($f in "oxidentity.exe", "oxidentity-cli.exe") {
    Copy-Item (Join-Path $from $f) $dir -Force
    # Files from a downloaded zip are marked as coming from the internet.
    Unblock-File (Join-Path $dir $f)
}
Copy-Item $PSCommandPath (Join-Path $dir "install.ps1") -Force
$p = Start-Process $exe -ArgumentList "--write-icon `"$icon`"" -Wait -PassThru
if ($p.ExitCode -ne 0 -or -not (Test-Path $icon)) {
    Write-Host (T "OxIDentity start niet op deze computer." "OxIDentity does not start on this computer.") -ForegroundColor Red
    exit 1
}

$shell = New-Object -ComObject WScript.Shell
foreach ($path in $(if ($NoDesktop) { $links[0] } else { $links })) {
    $l = $shell.CreateShortcut($path)
    $l.TargetPath = $exe
    $l.IconLocation = $icon
    $l.Description = "OxIDentity"
    $l.Save()
}

# Open .roest files with a double click.
New-Item "$classes\.roest" -Force -Value "OxIDentity.Design" | Out-Null
New-Item "$classes\OxIDentity.Design" -Force -Value (T "OxIDentity-ontwerp" "OxIDentity design") | Out-Null
New-Item "$classes\OxIDentity.Design\DefaultIcon" -Force -Value $icon | Out-Null
New-Item "$classes\OxIDentity.Design\shell\open\command" -Force -Value "`"$exe`" `"%1`"" | Out-Null

# Show up in the list of installed apps.
New-Item $entry -Force | Out-Null
$props = @{
    DisplayName     = "OxIDentity"
    DisplayIcon     = $icon
    InstallLocation = $dir
    UninstallString = "powershell -ExecutionPolicy Bypass -File `"$(Join-Path $dir 'install.ps1')`" -Uninstall"
}
foreach ($k in $props.Keys) { Set-ItemProperty $entry $k $props[$k] }
foreach ($k in "NoModify", "NoRepair") { Set-ItemProperty $entry $k 1 -Type DWord }

Set-UserPath { param($p) @($p) + $dir }

Write-Host (T "Klaar. OxIDentity staat in het Startmenu." "Done. OxIDentity is in the Start menu.") -ForegroundColor Green
Write-Host (T "Printer: installeer ook de Windows-driver van de fabrikant." "Printer: also install the manufacturer's Windows driver.")
