# Builds EchoPad in release mode, stages its files plus the VB-Cable driver
# pack, and compiles installer\Output\EchoPad-Setup.exe with Inno Setup.
#
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1 -CablePack D:\VBCABLE_Driver_Pack46

param(
    [string]$CablePack = (Join-Path ([Environment]::GetFolderPath('UserProfile')) 'Downloads\VBCABLE_Driver_Pack46')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$stage = Join-Path $PSScriptRoot 'stage'

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 nao encontrado. Instale com: winget install JRSoftware.InnoSetup' }

$cableSetup = Join-Path $CablePack 'VBCABLE_Setup_x64.exe'
if (-not (Test-Path $cableSetup)) { throw "Pacote do VB-Cable nao encontrado em $CablePack (descompacte o VBCABLE_Driver_Pack)." }

Write-Host '1/3  Compilando o EchoPad...'
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' }
} finally {
    Pop-Location
}

Write-Host '2/3  Preparando os arquivos...'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force -Confirm:$false }
New-Item -ItemType Directory -Force (Join-Path $stage 'vbcable') | Out-Null
Copy-Item (Join-Path $root 'target\release\echopad.exe') (Join-Path $stage 'EchoPad.exe')
$ico = Get-ChildItem (Join-Path $root 'target\release\build') -Recurse -Filter 'echopad.ico' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $ico) { throw 'Icone echopad.ico nao foi gerado pelo build.rs' }
Copy-Item $ico.FullName (Join-Path $stage 'EchoPad.ico')
Copy-Item (Join-Path $CablePack '*') (Join-Path $stage 'vbcable') -Recurse

$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value

Write-Host "3/3  Gerando o instalador (versao $version)..."
& $iscc "/DAppVersion=$version" (Join-Path $PSScriptRoot 'EchoPad.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup falhou' }

Write-Host ('Pronto: ' + (Join-Path $PSScriptRoot 'Output\EchoPad-Setup.exe'))
