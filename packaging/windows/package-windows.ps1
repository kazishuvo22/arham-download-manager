param(
    [string]$Version = "",
    [string]$TargetDir = "target\release",
    [string]$OutDir = "dist"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $RepoRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        $Version = "0.1.0"
    }
}

$Binaries = @("adm-gui.exe", "adm.exe", "adm-native-host.exe")
foreach ($bin in $Binaries) {
    $binPath = Join-Path $TargetDir $bin
    if (-not (Test-Path $binPath)) {
        throw "Required release binary not found: $binPath. Run 'cargo build --release --workspace' first."
    }
}

$PackageName = "arham-download-manager-$Version-windows-x64"
$StageDir = Join-Path $OutDir $PackageName
$ZipPath = Join-Path $OutDir "$PackageName.zip"

if (Test-Path $StageDir) {
    Remove-Item -Path $StageDir -Recurse -Force
}
if (Test-Path $ZipPath) {
    Remove-Item -Path $ZipPath -Force
}

New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

foreach ($bin in $Binaries) {
    Copy-Item -Path (Join-Path $TargetDir $bin) -Destination $StageDir -Force
}

Copy-Item -Path (Join-Path $RepoRoot "README.md") -Destination $StageDir -Force
Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination $StageDir -Force
Copy-Item -Path (Join-Path $RepoRoot "browser-extension") -Destination (Join-Path $StageDir "browser-extension") -Recurse -Force

$InstallScript = @'
param(
    [string]$ExtensionId = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$InstallDir = Join-Path $env:LOCALAPPDATA "ArhamDownloadManager"
$SourceDir = $PSScriptRoot

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

foreach ($file in @("adm-gui.exe", "adm.exe", "adm-native-host.exe", "README.md", "LICENSE")) {
    Copy-Item -Path (Join-Path $SourceDir $file) -Destination $InstallDir -Force
}

$ExtDest = Join-Path $InstallDir "browser-extension"
if (Test-Path $ExtDest) {
    Remove-Item -Path $ExtDest -Recurse -Force
}
Copy-Item -Path (Join-Path $SourceDir "browser-extension") -Destination $ExtDest -Recurse -Force

# Add install directory to user PATH idempotently.
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($null -eq $UserPath) { $UserPath = "" }
$Parts = $UserPath -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
if ($Parts -notcontains $InstallDir) {
    $NewPath = (@($Parts) + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "Added $InstallDir to user PATH."
}

# Create Start Menu shortcut for adm-gui.exe.
$ProgramsDir = [Environment]::GetFolderPath("Programs")
$ShortcutPath = Join-Path $ProgramsDir "Arham Download Manager.lnk"
$WshShell = New-Object -ComObject WScript.Shell
$Shortcut = $WshShell.CreateShortcut($ShortcutPath)
$Shortcut.TargetPath = Join-Path $InstallDir "adm-gui.exe"
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.Description = "Arham Download Manager"
$Shortcut.Save()
Write-Host "Created Start Menu shortcut: $ShortcutPath"

# Register WebExtensions Native Messaging host.
$HostExe = Join-Path $InstallDir "adm-native-host.exe"
if ([string]::IsNullOrWhiteSpace($ExtensionId)) {
    & $HostExe --install
} else {
    & $HostExe --install --extension-id $ExtensionId
}

Write-Host "Installed Arham Download Manager to $InstallDir"
'@

$UninstallScript = @'
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$InstallDir = Join-Path $env:LOCALAPPDATA "ArhamDownloadManager"
$HostExe = Join-Path $InstallDir "adm-native-host.exe"

if (Test-Path $HostExe) {
    & $HostExe --uninstall
}

$ProgramsDir = [Environment]::GetFolderPath("Programs")
$ShortcutPath = Join-Path $ProgramsDir "Arham Download Manager.lnk"
if (Test-Path $ShortcutPath) {
    Remove-Item -Path $ShortcutPath -Force
}

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not [string]::IsNullOrWhiteSpace($UserPath)) {
    $Parts = $UserPath -split ";" | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_) -and ($_ -ne $InstallDir)
    }
    [Environment]::SetEnvironmentVariable("Path", ($Parts -join ";"), "User")
}

if (Test-Path $InstallDir) {
    Remove-Item -Path $InstallDir -Recurse -Force
}

Write-Host "Uninstalled Arham Download Manager."
'@

Set-Content -Path (Join-Path $StageDir "install.ps1") -Value $InstallScript -Encoding UTF8
Set-Content -Path (Join-Path $StageDir "uninstall.ps1") -Value $UninstallScript -Encoding UTF8

# Ensure no debug companion files leak into the staged release bundle.
$Leaked = Get-ChildItem -Path $StageDir -Recurse -Include "*.pdb", "*.map", "*.dSYM", "*.debug"
if ($Leaked) {
    throw "Debug companion files detected in staging directory: $($Leaked.FullName -join ', ')"
}

Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath -Force

$SumsPath = Join-Path $OutDir "SHA256SUMS.txt"
$ZipHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLower()
$Entry = "$ZipHash  $(Split-Path $ZipPath -Leaf)"

$Existing = @()
if (Test-Path $SumsPath) {
    $Existing = Get-Content $SumsPath | Where-Object {
        $_ -notmatch [regex]::Escape((Split-Path $ZipPath -Leaf)) -and -not [string]::IsNullOrWhiteSpace($_)
    }
}
Set-Content -Path $SumsPath -Value (@($Existing) + $Entry) -Encoding ASCII

$ZipSize = (Get-Item $ZipPath).Length
Write-Host "Packaged: $ZipPath ($ZipSize bytes)"
Write-Host "SHA-256 : $ZipHash"
