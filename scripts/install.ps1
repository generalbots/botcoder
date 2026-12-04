# Install the General Bots Vibe CLI on Windows.
param(
  [string]$Version = "latest",
  [string]$Dir = "$env:LOCALAPPDATA\vibe\bin"
)

$ErrorActionPreference = "Stop"
$Repo = if ($env:VIBE_REPO) { $env:VIBE_REPO } else { "generalbots/botcoder" }

$asset = "vibe-$Version-x86_64-pc-windows-msvc.zip"
if ($Version -eq "latest") {
  $base = "https://github.com/$Repo/releases/latest/download"
} else {
  $base = "https://github.com/$Repo/releases/download/v$Version"
}

$work = Join-Path $env:TEMP ("vibe-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null

Write-Host "downloading $asset"
Invoke-WebRequest -Uri "$base/$asset" -OutFile (Join-Path $work $asset)
Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile (Join-Path $work "SHA256SUMS")

$expected = (Select-String -Path (Join-Path $work "SHA256SUMS") -Pattern " $asset$").Line.Split(" ")[0]
if (-not $expected) { throw "checksum entry for $asset not found" }
$actual = (Get-FileHash -Algorithm SHA256 (Join-Path $work $asset)).Hash.ToLower()
if ($expected.ToLower() -ne $actual) { throw "checksum mismatch for $asset" }

Expand-Archive -Path (Join-Path $work $asset) -DestinationPath $work -Force
New-Item -ItemType Directory -Path $Dir -Force | Out-Null
Copy-Item (Join-Path $work "vibe.exe") (Join-Path $Dir "vibe.exe") -Force

Remove-Item -Recurse -Force $work
Write-Host "installed $(& (Join-Path $Dir 'vibe.exe') --version) to $Dir"
Write-Host "add $Dir to PATH to run 'vibe'"
