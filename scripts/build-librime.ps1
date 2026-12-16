param(
    [ValidateSet('AB', 'B', 'None')][string]$PatchSet = 'AB',
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\env.ps1"

$root = $PWD.Path
$cacheDir = Join-Path $root '.cache\librime-src'
$outDist = Join-Path $root '.cache\rime-patched\dist'
$marker = Join-Path $outDist 'patchset.txt'

if (!$Force -and (Test-Path "$outDist\lib\rime.dll") -and (Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $PatchSet)) {
    Write-Output "Patched librime ($PatchSet) is already up to date: $outDist\lib\rime.dll"
    return
}

New-Item -ItemType Directory -Force $cacheDir | Out-Null

function Get-PinnedFile([string]$File, [string]$Url, [string]$Hash) {
    if (!(Test-Path -LiteralPath $File)) {
        & curl.exe -fLsS --retry 3 --max-time 300 -o "$File.partial" $Url
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$File.partial").Hash -ne $Hash) {
            throw "Invalid download $File"
        }
        Move-Item -LiteralPath "$File.partial" -Destination $File
    }
    if ((Get-FileHash -LiteralPath $File).Hash -ne $Hash) {
        throw "Digest mismatch: $File"
    }
}

$srcTar = Join-Path $cacheDir 'librime-1.18.0.tar.gz'
$deps7z = Join-Path $cacheDir 'rime-deps-1.18.0-Windows-msvc-x64.7z'
$boost7z = Join-Path $cacheDir 'boost_1_92_0.7z'
$spdlogTar = Join-Path $cacheDir 'spdlog-79524ddd.tar.gz'

Get-PinnedFile $srcTar 'https://github.com/rime/librime/archive/refs/tags/1.18.0.tar.gz' '5768B3AC14B9B033891771D48D78FDB399860672CB864A937C5A1050068AB72C'
Get-PinnedFile $deps7z 'https://github.com/rime/librime/releases/download/1.18.0/rime-deps-1.18.0-Windows-msvc-x64.7z' '902C07599443AC77B45247E8F08E336C4FB2FCAD0F6705C894F717D9CDEDD547'
Get-PinnedFile $boost7z 'https://archives.boost.io/release/1.92.0/source/boost_1_92_0.7z' '57F2DED2390068A44D88748425067E01A8C285257A4D9611D04ADE9D8EC68615'
Get-PinnedFile $spdlogTar 'https://github.com/gabime/spdlog/archive/79524ddd08a4ec981b7fea76afd08ee05f83755d.tar.gz' 'C6DEE844E35A54CC80E3AB76AAE2310763E0B49C7397549DFA4D4657D9737138'

# Locate MSVC BuildTools / Visual Studio + CMake + Ninja
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (!(Test-Path $vswhere)) { throw 'vswhere.exe not found (Visual Studio / BuildTools required)' }
$vsRoot = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vsRoot) { throw 'Visual Studio C++ x64 build tools not found' }
$vcvars = Join-Path $vsRoot 'VC\Auxiliary\Build\vcvars64.bat'
$cmake = Get-ChildItem -Path $vsRoot -Recurse -Filter cmake.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
$ninja = Get-ChildItem -Path $vsRoot -Recurse -Filter ninja.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
if (!$cmake) { $cmake = (Get-Command cmake.exe).Source }
if (!$ninja) { $ninja = (Get-Command ninja.exe).Source }

# Extract Boost headers once
$boostRoot = Join-Path $cacheDir 'boost_1_92_0'
if (!(Test-Path "$boostRoot\boost\version.hpp")) {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    cmd /c "tar.exe -xf `"$boost7z`" -C `"$cacheDir`" boost_1_92_0/boost 2>nul"
    $ErrorActionPreference = $prevEap
    if (!(Test-Path "$boostRoot\boost\version.hpp")) { throw 'Failed to extract Boost headers' }
}

# Extract prebuilt rime-deps once
$depsDir = Join-Path $cacheDir 'deps_extracted'
if (!(Test-Path "$depsDir\lib\marisa.lib")) {
    New-Item -ItemType Directory -Force $depsDir | Out-Null
    tar.exe -xf $deps7z -C $depsDir
    if ($LASTEXITCODE) { throw 'Failed to extract rime-deps' }
}

# Prepare fresh patched source tree
$workDir = Join-Path $cacheDir 'work'
$srcDir = Join-Path $workDir 'librime-1.18.0'
if (Test-Path $workDir) { Remove-Item -Recurse -Force $workDir }
New-Item -ItemType Directory -Force $workDir | Out-Null
tar.exe -xf $srcTar -C $workDir
if ($LASTEXITCODE) { throw 'Failed to extract librime source' }

# Populate bundled spdlog
$spdTmp = Join-Path $workDir 'spdtmp'
New-Item -ItemType Directory -Force $spdTmp | Out-Null
tar.exe -xf $spdlogTar -C $spdTmp
if ($LASTEXITCODE) { throw 'Failed to extract spdlog' }
$spdExtracted = Get-ChildItem $spdTmp -Directory | Select-Object -First 1 -ExpandProperty FullName
if (Test-Path "$srcDir\deps\spdlog") { Remove-Item -Recurse -Force "$srcDir\deps\spdlog" }
Move-Item $spdExtracted "$srcDir\deps\spdlog"
Remove-Item -Recurse -Force $spdTmp

# Copy prebuilt deps into librime root
Copy-Item "$depsDir\include" "$srcDir\" -Recurse -Force
Copy-Item "$depsDir\lib" "$srcDir\" -Recurse -Force
Copy-Item "$depsDir\share" "$srcDir\" -Recurse -Force

# Avoid mspdbsrv.exe IPC issues in sandboxed/parallel builds by using /Z7
foreach ($f in @("$srcDir\cmake\c_flag_overrides.cmake", "$srcDir\cmake\cxx_flag_overrides.cmake")) {
    (Get-Content -Raw $f).Replace('/Zi', '/Z7') | Set-Content -NoNewline $f
}

# MSVC <= 19.44 compat shim for newer STL vectorized helpers referenced by prebuilt 19.45 rime-deps
$compat = @'
#if defined(_MSC_VER) && _MSC_VER <= 1944
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>

extern "C" {
size_t __stdcall __std_find_last_not_ch_pos_1(const void* first, const void* last, uint8_t val) {
  const auto* p = static_cast<const uint8_t*>(first);
  const auto* e = static_cast<const uint8_t*>(last);
  for (const auto* cur = e; cur != p;) {
    --cur;
    if (*cur != val) return static_cast<size_t>(cur - p);
  }
  return static_cast<size_t>(-1);
}
size_t __stdcall __std_find_last_not_of_trivial_pos_1(const void* haystack, size_t hay_len,
                                                      const void* needle, size_t needle_len) {
  const auto* h = static_cast<const uint8_t*>(haystack);
  const auto* n = static_cast<const uint8_t*>(needle);
  for (size_t i = hay_len; i > 0; --i) {
    uint8_t c = h[i - 1];
    if (needle_len == 0 || std::memchr(n, c, needle_len) == nullptr) return i - 1;
  }
  return static_cast<size_t>(-1);
}
void __stdcall __std_rotate(void* first, void* mid, void* last) {
  std::rotate(static_cast<uint8_t*>(first), static_cast<uint8_t*>(mid), static_cast<uint8_t*>(last));
}
}
#endif
'@
[IO.File]::WriteAllText("$srcDir\src\rime\stl_compat.cc", $compat, [Text.UTF8Encoding]::new($false))

# Apply selected patches from patches/librime-1.18.0/
$patchDir = Join-Path $root 'patches\librime-1.18.0'
$patches = @()
if ($PatchSet -in @('B', 'AB')) { $patches += Join-Path $patchDir '0001-table-query-zero-alloc-dfs.patch' }
if ($PatchSet -eq 'AB') {
    $patches += Join-Path $patchDir '0002-syllabifier-per-vertex-dominance.patch'
    $patches += Join-Path $patchDir '0003-user-dict-cache-fast-lookup.patch'
}
foreach ($p in $patches) {
    Write-Output "Applying patch: $(Split-Path -Leaf $p)"
    Push-Location $srcDir
    $prevCeiling = $env:GIT_CEILING_DIRECTORIES
    $env:GIT_CEILING_DIRECTORIES = $workDir
    try {
        & git apply --ignore-whitespace --whitespace=nowarn -p1 "$p"
        if ($LASTEXITCODE -ne 0) { throw "Failed to apply patch $p" }
    } finally {
        $env:GIT_CEILING_DIRECTORIES = $prevCeiling
        Pop-Location
    }
}

$buildDir = Join-Path $cacheDir 'build'
if (Test-Path $buildDir) { Remove-Item -Recurse -Force $buildDir }

$ignorePaths = @()
if ($env:CONDA_PREFIX) { $ignorePaths += "$($env:CONDA_PREFIX)\Library" }
$pyCmd = Get-Command python.exe -ErrorAction SilentlyContinue
if ($pyCmd) {
    $pyLib = Join-Path (Split-Path -Parent $pyCmd.Source) 'Library'
    if (Test-Path $pyLib) { $ignorePaths += $pyLib }
}
$ignoreArg = if ($ignorePaths.Count -gt 0) { "-DCMAKE_IGNORE_PREFIX_PATH=`"$(($ignorePaths | Select-Object -Unique) -join ';')`"" } else { '' }

$cmd = "`"$vcvars`" >nul && `"$cmake`" -S `"$srcDir`" -B `"$buildDir`" -G Ninja -DCMAKE_MAKE_PROGRAM=`"$ninja`" -DCMAKE_BUILD_TYPE=Release -DCMAKE_MSVC_DEBUG_INFORMATION_FORMAT=Embedded -DBUILD_SHARED_LIBS=ON -DBUILD_STATIC=ON -DBUILD_TEST=OFF -DENABLE_LOGGING=ON $ignoreArg -DBOOST_ROOT=`"$boostRoot`" -DBoost_INCLUDE_DIR=`"$boostRoot`" -DCMAKE_CXX_FLAGS=`"/DWIN32 /D_WINDOWS /EHsc /utf-8`" -DCMAKE_C_FLAGS=`"/DWIN32 /D_WINDOWS /utf-8`" -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded && `"$cmake`" --build `"$buildDir`" --target rime rime_deployer rime_dict_manager -j 8"
cmd /c $cmd
if ($LASTEXITCODE -ne 0) { throw 'librime build failed' }

New-Item -ItemType Directory -Force "$outDist\bin", "$outDist\lib", "$outDist\include" | Out-Null
Copy-Item "$buildDir\bin\rime.dll" "$outDist\lib\rime.dll" -Force
Copy-Item "$buildDir\src\rime.lib" "$outDist\lib\rime.lib" -Force
Copy-Item "$buildDir\bin\rime_deployer.exe" "$outDist\bin\rime_deployer.exe" -Force
Copy-Item "$buildDir\bin\rime_dict_manager.exe" "$outDist\bin\rime_dict_manager.exe" -Force
Copy-Item "$srcDir\src\rime_api*.h" "$outDist\include\" -Force
[IO.File]::WriteAllText($marker, "$PatchSet`n", [Text.UTF8Encoding]::new($false))

Get-FileHash "$outDist\lib\rime.dll", "$outDist\bin\rime_dict_manager.exe" | Format-Table Algorithm, Hash, Path -AutoSize
