<#
.SYNOPSIS
    Install fpm-monitor on Windows.

.DESCRIPTION
    Downloads the release binary matching the current architecture (or uses a
    local file with -Bin) and installs it as fpm-monitor.exe.

    The default destination is:
        %LOCALAPPDATA%\Programs\fpm-monitor\bin

    That directory is added to the user PATH, so no administrator rights are
    needed. Use -InstallDir to choose another directory.

.PARAMETER Version
    Release to download: "latest" (default), "1.10.0" or "v1.10.0".

.PARAMETER Bin
    Install this local executable instead of downloading a release.

.PARAMETER InstallDir
    Destination directory. Defaults to
    %LOCALAPPDATA%\Programs\fpm-monitor\bin.

.PARAMETER Uninstall
    Remove fpm-monitor.exe and its entry from the user PATH.

.PARAMETER NoPathUpdate
    Do not modify the user PATH.

.EXAMPLE
    .\install.ps1

.EXAMPLE
    .\install.ps1 -Bin .\target\release\fpm-monitor.exe

.EXAMPLE
    .\install.ps1 -Version 1.10.0 -InstallDir "$env:LOCALAPPDATA\bin"

.EXAMPLE
    .\install.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [string]$Bin,
    [string]$InstallDir,
    [switch]$Uninstall,
    [switch]$NoPathUpdate
)

$ErrorActionPreference = "Stop"

$Repo = "filoucrackeur/fpm-monitor"
$Program = "fpm-monitor"

function Get-ReleaseTarget {
    $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    switch ($arch) {
        "X64" { return "x86_64-pc-windows-msvc" }
        "X86" { return "i686-pc-windows-msvc" }
        "Arm64" { return "aarch64-pc-windows-msvc" }
        default { throw "Unsupported Windows architecture: $arch" }
    }
}

function Get-NormalizedPath {
    param([string]$Path)
    return $Path.TrimEnd('\')
}

function Remove-FromUserPath {
    param([string]$Directory)

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $userPath) { return }

    $wanted = Get-NormalizedPath $Directory
    $kept = $userPath -split ';' |
        Where-Object { $_ -and ((Get-NormalizedPath $_) -ne $wanted) }

    [Environment]::SetEnvironmentVariable("Path", ($kept -join ';'), "User")
}

function Add-ToUserPath {
    param([string]$Directory)

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = @()
    if ($userPath) {
        $entries = @($userPath -split ';' | Where-Object { $_ })
    }

    $wanted = Get-NormalizedPath $Directory
    $present = $entries | Where-Object { (Get-NormalizedPath $_) -eq $wanted }
    if (-not $present) {
        [Environment]::SetEnvironmentVariable("Path", ((@($entries) + $Directory) -join ';'), "User")
        Write-Host "Added $Directory to the user PATH (open a new terminal to use it)."
    }

    if (($env:Path -split ';') -notcontains $Directory) {
        $env:Path = "$env:Path;$Directory"
    }
}

if (-not $InstallDir) {
    $InstallDir = Join-Path $env:LOCALAPPDATA "Programs\$Program\bin"
}
$InstallDir = [System.IO.Path]::GetFullPath($InstallDir)
$TargetPath = Join-Path $InstallDir "$Program.exe"

if ($Uninstall) {
    if (Test-Path -LiteralPath $TargetPath) {
        Remove-Item -LiteralPath $TargetPath -Force
        Write-Host "Removed $TargetPath"
    } else {
        Write-Host "$TargetPath is not installed"
    }
    if (-not $NoPathUpdate) {
        Remove-FromUserPath $InstallDir
    }
    exit 0
}

$TempDir = $null
try {
    if ($Bin) {
        $Source = (Resolve-Path -LiteralPath $Bin).Path
        Write-Host "Using local binary: $Source"
    } else {
        $Target = Get-ReleaseTarget
        $Asset = "$Program-$Target.exe"

        if (-not $Version -or $Version -eq "latest") {
            $Base = "https://github.com/$Repo/releases/latest/download"
        } else {
            $Tag = $Version.TrimStart('v')
            $Base = "https://github.com/$Repo/releases/download/v$Tag"
        }

        $TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("$Program-" + [guid]::NewGuid().ToString("N"))
        New-Item -ItemType Directory -Path $TempDir | Out-Null

        $Source = Join-Path $TempDir $Asset
        Write-Host "Downloading $Asset ..."
        Invoke-WebRequest -Uri "$Base/$Asset" -OutFile $Source -UseBasicParsing

        $SumsPath = Join-Path $TempDir "SHA256SUMS"
        $SumsAvailable = $true
        try {
            Invoke-WebRequest -Uri "$Base/SHA256SUMS" -OutFile $SumsPath -UseBasicParsing
        } catch {
            $SumsAvailable = $false
            Write-Warning "Could not download SHA256SUMS, skipping verification."
        }

        if ($SumsAvailable) {
            $Line = Get-Content -LiteralPath $SumsPath | Where-Object {
                $Parts = $_ -split '\s+'
                if ($Parts.Length -lt 2) { return $false }
                $Name = $Parts[1].TrimStart('*') -replace '^\./', ''
                $Name -eq $Asset
            } | Select-Object -First 1

            if ($Line) {
                $Expected = (($Line -split '\s+')[0]).ToLowerInvariant()
                $Actual = (Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($Actual -ne $Expected) {
                    throw "Checksum mismatch for $Asset"
                }
                Write-Host "Checksum verified"
            } else {
                Write-Warning "$Asset is not listed in SHA256SUMS, skipping verification."
            }
        }
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -LiteralPath $Source -Destination $TargetPath -Force
} finally {
    if ($TempDir) {
        Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if (-not $NoPathUpdate) {
    Add-ToUserPath $InstallDir
}

Write-Host "Installed $TargetPath"
try {
    & $TargetPath --version
} catch {
    # A successful copy is what matters; --version is only a sanity check.
}
