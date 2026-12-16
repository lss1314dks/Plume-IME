param(
    [string]$OutDir = ".cache\dev-input-baseline"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\env.ps1"

$root = (Resolve-Path "$PSScriptRoot\..").Path
$out = Join-Path $root $OutDir
New-Item -ItemType Directory -Force $out | Out-Null

# Collect fixed environment metadata without touching user dictionary or OS default IME.
$os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$gitCommit = (git rev-parse --short HEAD)
$gitBranch = (git rev-parse --abbrev-ref HEAD)
$version = (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).packages |
    Where-Object name -eq 'suyan' | Select-Object -ExpandProperty version

$msPinyinDll = "$env:SystemRoot\System32\InputMethod\CHS\ChsIME.exe"
$msPinyinVer = if (Test-Path $msPinyinDll) { (Get-Item $msPinyinDll).VersionInfo.FileVersion } else { 'unknown' }
$layouts = (Get-WinUserLanguageList | ForEach-Object { "$($_.LanguageTag):$($_.InputMethodTips -join ',')" }) -join ' ; '

$apps = [ordered]@{
    VSCode = (Get-Command code -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
    WindowsTerminal = (Get-Command wt -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
    Chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    WeChat = @("$env:ProgramFiles\Tencent\WeChat\WeChat.exe", "${env:ProgramFiles(x86)}\Tencent\WeChat\WeChat.exe", "$env:ProgramFiles\Tencent\Weixin\Weixin.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
}

$envLines = @(
    "Timestamp: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')",
    "PlumeVersion: $version ($gitBranch @ $gitCommit)",
    "Windows: $($os.ProductName) $($os.DisplayVersion) Build $($os.CurrentBuild).$($os.UBR)",
    "MicrosoftPinyin: $msPinyinVer",
    "KeyboardLayouts: $layouts",
    "LearningIsolation: fresh temporary SUYAN_HOME per run (user dictionary untouched)",
    "DetectedApps:"
)
foreach ($kv in $apps.GetEnumerator()) {
    $envLines += "  - $($kv.Key): $(if ($kv.Value) { $kv.Value } else { 'not found' })"
}
[IO.File]::WriteAllLines((Join-Path $out 'environment.txt'), [string[]]$envLines, [Text.UTF8Encoding]::new($false))
$envLines | ForEach-Object { Write-Host $_ }

cargo build --release --locked -p suyan-engine --bin dev_baseline
if ($LASTEXITCODE) { throw 'Failed to build dev_baseline' }

$bin = Join-Path $root 'target\release\dev_baseline.exe'
$rimeDir = if (Test-Path (Join-Path $root '.cache\rime-patched\dist\lib\rime.dll')) {
    Join-Path $root '.cache\rime-patched\dist\lib'
} else {
    Join-Path $root '.cache\rime\dist\lib'
}

$oldPath = $env:PATH
$oldData = $env:SUYAN_DATA
$oldHome = $env:SUYAN_HOME
try {
    $env:PATH = "$rimeDir;$env:PATH"
    $env:SUYAN_DATA = Join-Path $root 'build\data'

    foreach ($cfg in @(
        @{ Name = 'm0-default'; Profile = 'default'; Literal = 'off' },
        @{ Name = 'm0-offline'; Profile = 'offline'; Literal = 'off' },
        @{ Name = 'm1-default'; Profile = 'default'; Literal = 'on'  },
        @{ Name = 'm1-offline'; Profile = 'offline'; Literal = 'on'  }
    )) {
        $runHome = Join-Path $out "home-$($cfg.Name)"
        if (Test-Path $runHome) { Remove-Item -Recurse -Force $runHome }
        New-Item -ItemType Directory -Force $runHome | Out-Null
        $env:SUYAN_HOME = $runHome
        $runOut = Join-Path $out $cfg.Name
        Write-Host "`n=== Running $($cfg.Name) (profile=$($cfg.Profile), literal=$($cfg.Literal)) ==="
        & $bin --profile $cfg.Profile --literal $cfg.Literal --out-dir $runOut
        if ($LASTEXITCODE) { throw "dev_baseline failed for $($cfg.Name)" }
    }
} finally {
    $env:PATH = $oldPath
    $env:SUYAN_DATA = $oldData
    $env:SUYAN_HOME = $oldHome
}

Write-Host "`nBaseline artifacts written to $out"
