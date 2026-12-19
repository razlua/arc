# Build a Windows release with local paths remapped in Rust diagnostics.
# Run from the repository root in an x64 Developer PowerShell.
$ErrorActionPreference = 'Stop'
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
$originalStrip = $env:CARGO_PROFILE_RELEASE_STRIP
try {
    $flags = @()
    if ($originalFlags) { $flags += $originalFlags }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split '\s+' }
    foreach ($drive in [System.IO.DriveInfo]::GetDrives()) {
        $prefix = $drive.Name.TrimEnd('\')
        $flags += "--remap-path-prefix=$prefix=/build"
    }
    # The most specific remapping must be last.
    foreach ($prefix in @($env:USERPROFILE, $env:CARGO_HOME, $env:RUSTUP_HOME, $PWD.Path, $env:CARGO_TARGET_DIR)) {
        if ($prefix) { $flags += "--remap-path-prefix=$prefix=/src" }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:CARGO_PROFILE_RELEASE_STRIP = 'debuginfo'
    cargo build --locked --release
    if ($LASTEXITCODE) { throw 'Release build failed.' }
    cargo test --locked --release
    if ($LASTEXITCODE) { throw 'Release tests failed.' }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    $binary = Join-Path $target 'release\Arc.exe'
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $binary).Path)
    foreach ($encoding in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode, [Text.Encoding]::BigEndianUnicode)) {
        foreach ($offset in 0,1) {
            $text = $encoding.GetString($bytes, $offset, $bytes.Length - $offset)
            if ($text -match '(?i)[a-z]:[\\/](?:users|documents and settings)[\\/]') {
                throw 'User profile path found. Do not publish this build.'
            }
        }
    }
    Get-FileHash $binary -Algorithm SHA256
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    $env:CARGO_PROFILE_RELEASE_STRIP = $originalStrip
}
