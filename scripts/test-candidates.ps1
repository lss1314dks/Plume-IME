# Before packaging: run tests and exercise verify.exe with the actual staged DLL.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
$oldHome, $oldData, $oldPath = $env:SUYAN_HOME, $env:SUYAN_DATA, $env:Path
$stage = Join-Path $PWD ".cache/qa-$([guid]::NewGuid())"
try {
    foreach ($file in 'build/rime.dll', 'build/data/build/suyan.prism.bin') {
        if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing QA input: $file" }
    }
    $env:SUYAN_HOME = Join-Path $stage 'home'
    $env:SUYAN_DATA = Join-Path $PWD 'build/data'
    $env:Path = (Join-Path $PWD 'build') + [IO.Path]::PathSeparator + $oldPath
    New-Item -ItemType Directory -Path $env:SUYAN_HOME -Force | Out-Null
    cargo test --locked --release --workspace --lib --bins -- --test-threads=1
    if ($LASTEXITCODE) { throw 'Rust tests failed' }

    # Only public, held-out text. Never pass --personal or use an existing profile.
    $cases = Get-Content -Encoding utf8 -LiteralPath 'docs/sentences.tsv','docs/sentences-extra.tsv'
    $tsv = Join-Path $stage 'cases.tsv'
    [IO.File]::WriteAllLines($tsv, [string[]]$cases, [Text.UTF8Encoding]::new($false))
    # Compile this checkout's verifier even when build/ still contains a previous release.
    $result = cargo run --locked --release --bin verify -- --bench $tsv
    if ($LASTEXITCODE) { throw 'Candidate verification failed' }
    $summary = @($result | Where-Object { $_ -like 'total=*' })
    if ($summary.Count -ne 1 -or $summary[0] -notmatch '^total=(\d+) first=(\d+) ') {
        throw 'Invalid candidate benchmark summary'
    }
    $summary[0]
    # See docs/performance-optimization-0.1.6.md. Review changes to the corpus and floor together.
    if ([int]$Matches[1] -ne 120 -or [int]$Matches[2] -lt 100) {
        throw 'Expected at least 100 first choices on the 120 public sentences'
    }
} finally {
    $env:SUYAN_HOME, $env:SUYAN_DATA, $env:Path = $oldHome, $oldData, $oldPath
    Pop-Location
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
