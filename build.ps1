$ErrorActionPreference = 'Stop'
$toolchain = 'stable-x86_64-pc-windows-gnu'
$originalPath = $env:Path
Push-Location $PSScriptRoot
try {
    $root = rustc "+$toolchain" --print sysroot
    if ($LASTEXITCODE) { throw 'Install stable-x86_64-pc-windows-gnu with rustup first.' }
    $env:Path = "$root\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$originalPath"
    cargo "+$toolchain" test --locked
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo "+$toolchain" build --locked --release
    if ($LASTEXITCODE) { throw 'Build failed' }
} finally {
    $env:Path = $originalPath
    Pop-Location
}
