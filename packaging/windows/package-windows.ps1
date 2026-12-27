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
$SetupExePath = Join-Path $OutDir "ArhamDownloadManager-$Version-Setup.exe"

if (Test-Path $StageDir) {
    Remove-Item -Path $StageDir -Recurse -Force
}
if (Test-Path $ZipPath) {
    Remove-Item -Path $ZipPath -Force
}
if (Test-Path $SetupExePath) {
    Remove-Item -Path $SetupExePath -Force
}

New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

foreach ($bin in $Binaries) {
    Copy-Item -Path (Join-Path $TargetDir $bin) -Destination $StageDir -Force
}

Copy-Item -Path (Join-Path $RepoRoot "README.md") -Destination $StageDir -Force
Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination $StageDir -Force
Copy-Item -Path (Join-Path $RepoRoot "NOTICE") -Destination $StageDir -Force
Copy-Item -Path (Join-Path $RepoRoot "browser-extension") -Destination (Join-Path $StageDir "browser-extension") -Recurse -Force

# Bundle a ready-to-register Firefox XPI inside browser-extension/ (excluding any existing .xpi).
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$ExtStage = Join-Path $StageDir "browser-extension"
$XpiOut = Join-Path $ExtStage "arham-download-manager.xpi"
if (Test-Path $XpiOut) { Remove-Item -Path $XpiOut -Force }
$XpiZip = [System.IO.Compression.ZipFile]::Open($XpiOut, [System.IO.Compression.ZipArchiveMode]::Create)
$ExtPrefix = (Resolve-Path $ExtStage).Path.TrimEnd('\') + '\'
Get-ChildItem -Path $ExtStage -Recurse -File | Where-Object { $_.Extension -ne ".xpi" } | Sort-Object FullName | ForEach-Object {
    $entryName = $_.FullName.Substring($ExtPrefix.Length).Replace('\', '/')
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($XpiZip, $_.FullName, $entryName, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
}
$XpiZip.Dispose()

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

foreach ($file in @("adm-gui.exe", "adm.exe", "adm-native-host.exe", "README.md", "LICENSE", "NOTICE")) {
    Copy-Item -Path (Join-Path $SourceDir $file) -Destination $InstallDir -Force
}

$ExtDest = Join-Path $InstallDir "browser-extension"
if (Test-Path $ExtDest) {
    Remove-Item -Path $ExtDest -Recurse -Force
}
Copy-Item -Path (Join-Path $SourceDir "browser-extension") -Destination $ExtDest -Recurse -Force

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($null -eq $UserPath) { $UserPath = "" }
$Parts = $UserPath -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
if ($Parts -notcontains $InstallDir) {
    $NewPath = (@($Parts) + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "Added $InstallDir to user PATH."
}

$ProgramsDir = [Environment]::GetFolderPath("Programs")
$ShortcutPath = Join-Path $ProgramsDir "Arham Download Manager.lnk"
$WshShell = New-Object -ComObject WScript.Shell
$Shortcut = $WshShell.CreateShortcut($ShortcutPath)
$Shortcut.TargetPath = Join-Path $InstallDir "adm-gui.exe"
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.IconLocation = (Join-Path $InstallDir "adm-gui.exe") + ",0"
$Shortcut.Description = "Arham Download Manager"
$Shortcut.Save()
Write-Host "Created Start Menu shortcut: $ShortcutPath"

$HostExe = Join-Path $InstallDir "adm-native-host.exe"
if ([string]::IsNullOrWhiteSpace($ExtensionId)) {
    & $HostExe --install
} else {
    & $HostExe --install --extension-id $ExtensionId
}

Write-Host "Installed Arham Download Manager to $InstallDir"
'@

$UninstallScript = @'
param(
    [switch]$RemoveUserData
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$InstallDir = Join-Path $env:LOCALAPPDATA "ArhamDownloadManager"
$HostExe = Join-Path $InstallDir "adm-native-host.exe"

Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "ArhamDownloadManager" -ErrorAction SilentlyContinue

if (Test-Path $HostExe) {
    & $HostExe --uninstall
}

foreach ($FolderName in @("Programs", "Desktop")) {
    $FolderPath = [Environment]::GetFolderPath($FolderName)
    if (-not [string]::IsNullOrWhiteSpace($FolderPath)) {
        $ShortcutPath = Join-Path $FolderPath "Arham Download Manager.lnk"
        if (Test-Path $ShortcutPath) {
            Remove-Item -Path $ShortcutPath -Force
        }
    }
}

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not [string]::IsNullOrWhiteSpace($UserPath)) {
    $Parts = $UserPath -split ";" | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_) -and ($_ -ne $InstallDir)
    }
    [Environment]::SetEnvironmentVariable("Path", ($Parts -join ";"), "User")
}

if (Test-Path $InstallDir) {
    foreach ($name in @("adm-gui.exe", "adm.exe", "adm-native-host.exe", "README.md", "LICENSE", "NOTICE", "ipc_endpoint.json")) {
        $target = Join-Path $InstallDir $name
        if (Test-Path $target) {
            Remove-Item -Path $target -Force
        }
    }
    $ExtDir = Join-Path $InstallDir "browser-extension"
    if (Test-Path $ExtDir) {
        Remove-Item -Path $ExtDir -Recurse -Force
    }
    if ($RemoveUserData) {
        foreach ($name in @("state.db", "state.db-wal", "state.db-shm", "gui_settings.json")) {
            $target = Join-Path $InstallDir $name
            if (Test-Path $target) {
                Remove-Item -Path $target -Force
            }
        }
    }
    $Remaining = Get-ChildItem -Path $InstallDir -Force -ErrorAction SilentlyContinue
    if (-not $Remaining) {
        Remove-Item -Path $InstallDir -Force
    }
}

if ($RemoveUserData) {
    Write-Host "Uninstalled Arham Download Manager and removed user data."
} else {
    Write-Host "Uninstalled Arham Download Manager. User data was kept."
}
'@

Set-Content -Path (Join-Path $StageDir "install.ps1") -Value $InstallScript -Encoding UTF8
Set-Content -Path (Join-Path $StageDir "uninstall.ps1") -Value $UninstallScript -Encoding UTF8

# Ensure no debug companion files leak into the staged release bundle.
$Leaked = Get-ChildItem -Path $StageDir -Recurse -Include "*.pdb", "*.map", "*.dSYM", "*.debug"
if ($Leaked) {
    throw "Debug companion files detected in staging directory: $($Leaked.FullName -join ', ')"
}

# 1. Build portable .zip archive.
Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath -Force

$Generated = @($ZipPath)

# 2. Build self-extracting graphical Setup.exe when adm-setup.exe is available.
$SetupStub = Join-Path $TargetDir "adm-setup.exe"
if (Test-Path $SetupStub) {
    $PayloadFiles = @(
        Get-ChildItem -Path $StageDir -Recurse -File |
            Where-Object { $_.Name -notin @("install.ps1", "uninstall.ps1") } |
            Sort-Object FullName
    )

    $MemStream = New-Object System.IO.MemoryStream
    $GzipStream = New-Object System.IO.Compression.GZipStream(
        $MemStream,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $true
    )

    $CountBytes = [BitConverter]::GetBytes([UInt32]$PayloadFiles.Count)
    $GzipStream.Write($CountBytes, 0, $CountBytes.Length)

    $StagePrefix = (Resolve-Path $StageDir).Path.TrimEnd('\') + '\'
    foreach ($file in $PayloadFiles) {
        $RelPath = $file.FullName.Substring($StagePrefix.Length).Replace('\', '/')
        $PathBytes = [System.Text.Encoding]::UTF8.GetBytes($RelPath)
        $PathLenBytes = [BitConverter]::GetBytes([UInt32]$PathBytes.Length)
        $DataBytes = [System.IO.File]::ReadAllBytes($file.FullName)
        $DataLenBytes = [BitConverter]::GetBytes([UInt64]$DataBytes.Length)

        $GzipStream.Write($PathLenBytes, 0, $PathLenBytes.Length)
        $GzipStream.Write($PathBytes, 0, $PathBytes.Length)
        $GzipStream.Write($DataLenBytes, 0, $DataLenBytes.Length)
        $GzipStream.Write($DataBytes, 0, $DataBytes.Length)
    }

    $GzipStream.Dispose()
    $PayloadBytes = $MemStream.ToArray()
    $MemStream.Dispose()

    $MagicBytes = [System.Text.Encoding]::ASCII.GetBytes("ADMSETP1")
    $PayloadLenBytes = [BitConverter]::GetBytes([UInt64]$PayloadBytes.Length)

    Copy-Item -Path $SetupStub -Destination $SetupExePath -Force
    $OutStream = [System.IO.File]::Open($SetupExePath, [System.IO.FileMode]::Append)
    $OutStream.Write($PayloadBytes, 0, $PayloadBytes.Length)
    $OutStream.Write($PayloadLenBytes, 0, $PayloadLenBytes.Length)
    $OutStream.Write($MagicBytes, 0, $MagicBytes.Length)
    $OutStream.Dispose()

    $Generated += $SetupExePath
} else {
    Write-Host "adm-setup.exe not found at $SetupStub; skipping Setup.exe generation."
}

# Update dist/SHA256SUMS.txt
$SumsPath = Join-Path $OutDir "SHA256SUMS.txt"
$Existing = @()
if (Test-Path $SumsPath) {
    $Existing = Get-Content $SumsPath | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
}
foreach ($artifact in $Generated) {
    $Leaf = Split-Path $artifact -Leaf
    $Hash = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLower()
    $Existing = @($Existing | Where-Object { $_ -notmatch [regex]::Escape($Leaf) })
    $Existing += "$Hash  $Leaf"
    $Size = (Get-Item $artifact).Length
    Write-Host "Packaged: $artifact ($Size bytes)"
    Write-Host "SHA-256 : $Hash"
}
Set-Content -Path $SumsPath -Value $Existing -Encoding ASCII
