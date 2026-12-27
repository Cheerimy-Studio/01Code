# Builds the Windows release package.
#
# The package ships the binary plus local runtime helpers only:
#   fai/       FreeAIControl 01Code edition (Capy / Ptero gateway)
#   plugins/   NOT shipped: official manifests live in GitHub repo plugins/ and are
#              installed from the in-app "官方市场"
#   skills/    NOT shipped: same, from GitHub repo skills/
#   data/      NOT shipped: created on first run (config, history, secrets)
#
# Usage (from apps/client):
#   powershell -ExecutionPolicy Bypass -File scripts/package.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/package.ps1 -SkipBuild

param(
    [switch]$SkipBuild,
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $here
Set-Location $root

if (-not $SkipBuild) {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}

$ver = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$binary = (Resolve-Path -LiteralPath (Join-Path $target "release/coding01.exe")).Path
$bytes = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($binary))
if (-not $bytes.Contains("01Code:edition=Opensource:") -or -not $bytes.Contains("$ver-Opensource")) {
    throw "Expected 01Code $ver-Opensource"
}
$name = "01Code-$ver-Opensource-windows-x86_64"
# 只从新建目录打包。已有解压目录可能包含用户数据和工作区，不能清空、挪动或打入安装包。
$out = (New-Item -ItemType Directory -Path $OutDir -Force).FullName
$pkg = Join-Path $out (".stage-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $pkg | Out-Null
try {
    Copy-Item -LiteralPath $binary -Destination $pkg
    $files = @(
        "fai/FreeAIControl.exe", "fai/FAI-README.txt", "fai/capy.yml.example",
        "fai/plugins/capy2api.dll", "fai/plugins/ptero.dll"
    )
    foreach ($file in $files) {
        $dest = Join-Path $pkg $file
        New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
        Copy-Item -LiteralPath $file -Destination $dest
    }
    Copy-Item -LiteralPath "../../README.md", "../../LICENSE" -Destination $pkg
    $licenses = New-Item -ItemType Directory -Path (Join-Path $pkg "licenses")
    Copy-Item -LiteralPath "assets/fonts/OFL-NotoCJK.txt", "assets/fonts/OFL-JetBrainsMono.txt" -Destination $licenses.FullName
    $zip = Join-Path $out "$name.zip"
    Compress-Archive -Path (Join-Path $pkg "*") -DestinationPath $zip -Force
    Write-Output "package: $zip"

    # 双击即装的 NSIS 安装包：安装前静默卸载旧版，保留用户数据
    $makensis = Get-Command makensis -ErrorAction SilentlyContinue
    if ($makensis) {
        $makensisExe = $makensis.Source
    } else {
        $makensisExe = $null
        foreach ($cand in @("C:\Program Files (x86)\NSIS\makensis.exe", "C:\Program Files\NSIS\makensis.exe")) {
            if (Test-Path $cand) { $makensisExe = $cand; break }
        }
    }
    if ($makensisExe) {
        $stageAbs = (Resolve-Path $pkg).Path
        $installerAbs = Join-Path (Split-Path -Parent $stageAbs) "01Code-Setup-$ver-Opensource.exe"
        $stageArg = "/DSTAGE_DIR=" + ($stageAbs -replace '\\', '/')
        $outArg = "/DOUTFILE=" + ($installerAbs -replace '\\', '/')
        & $makensisExe "/DAPPVERSION=$ver" $stageArg $outArg (Join-Path $here "installer.nsi")
        if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
        Write-Output ("installer: {0}" -f (Resolve-Path $installerAbs).Path)
    } else {
        Write-Output "makensis not found; skipped NSIS installer"
    }
    $unpacked = Join-Path $out $name
    if (-not (Test-Path -LiteralPath $unpacked)) {
        Rename-Item -LiteralPath $pkg -NewName $name
    }
} finally {
    if (Test-Path -LiteralPath $pkg) {
        $staging = Get-Item -LiteralPath $pkg -Force
        if ($staging.Parent.FullName -ne $out -or $staging.Name -notmatch '^\.stage-[0-9a-f]{32}$' -or $staging.LinkType) {
            throw "Unexpected staging directory: $pkg"
        }
        Remove-Item -LiteralPath $staging.FullName -Recurse -Force
    }
}
