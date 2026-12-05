[CmdletBinding()]
param([Parameter(Mandatory)][string] $IgnatiusExe)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$binary = (Resolve-Path -LiteralPath $IgnatiusExe).ProviderPath
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw 'Expected the built Ignatius executable.' }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$instances = @(& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if ($LASTEXITCODE -ne 0 -or $instances.Count -ne 1) { throw 'One installed x64 MSVC toolset is required.' }
$devShell = Join-Path ($instances[0].Trim()) 'Common7/Tools/Launch-VsDevShell.ps1'
& $devShell -Arch amd64 -HostArch amd64 -SkipAutomaticLocation

$root = Join-Path ([IO.Path]::GetTempPath()) ('ignatius-guided-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
try {
    $bridge = Join-Path $root 'conpty-bridge.exe'
    $driver = Join-Path $root 'guided-driver.exe'
    $fixture = Join-Path $root 'fixture'
    New-Item -ItemType Directory -Path $fixture | Out-Null

    Push-Location -LiteralPath $root
    try {
        & cl.exe /nologo /std:c++17 /EHsc /utf-8 /W4 /WX /D_WIN32_WINNT=0x0A00 "/Fe:$bridge" (Join-Path $PSScriptRoot 'bridge.cpp')
        if ($LASTEXITCODE -ne 0) { throw "ConPTY bridge compilation failed with exit $LASTEXITCODE." }
    } finally {
        Pop-Location
    }

    # Resolve rust-toolchain.toml from the checkout when Rust is managed by rustup.
    Push-Location -LiteralPath (Join-Path $PSScriptRoot '../../..')
    try {
        & rustc.exe --edition=2024 --crate-name ignatius_guided_conpty_driver -D warnings -o $driver (Join-Path $PSScriptRoot 'driver.rs')
        if ($LASTEXITCODE -ne 0) { throw "Guided driver compilation failed with exit $LASTEXITCODE." }
    } finally {
        Pop-Location
    }

    & $driver $bridge $binary $fixture
    if ($LASTEXITCODE -ne 0) { throw "The Windows guided command journey failed with exit $LASTEXITCODE." }
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
