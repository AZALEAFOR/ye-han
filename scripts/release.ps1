<#
.SYNOPSIS
  夜函发布脚本（仅供开发者使用，不随应用分发）。

.DESCRIPTION
  核对版本号 → 检查与测试 → 重新生成第三方声明 → Tauri 构建 → 核验产物 → 收集到 release\<版本>\。
  任何一步失败都会停止并以非零退出码结束，不留下不完整的版本目录。
  其他版本的目录不受影响。遵循 CARGO_TARGET_DIR。

.PARAMETER SkipChecks
  跳过 fmt、clippy、测试和类型检查。版本核对与产物核验始终执行。

.PARAMETER NoPatches
  不生成补丁。新版的安装包除了换文件还要做别的事时使用，例如多装了文件或改了注册表。

.PARAMETER Force
  允许替换已存在的 release\<版本>\。旧目录在新产物全部就绪后才被替换。

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\release.ps1
#>
[CmdletBinding()]
param(
    [switch]$SkipChecks,
    [switch]$NoPatches,
    [switch]$Force
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$RustToolchain = '1.100.1-x86_64-pc-windows-msvc'
$Root = Split-Path -Parent $PSScriptRoot
# Versions before it cannot use patches.
$FirstPatchable = [version]'0.1.5'
# Each patch takes about half a minute and one more file to upload.
$PatchedVersions = 3
$Utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Step([string]$Text) {
    Write-Host ''
    Write-Host "==> $Text" -ForegroundColor Cyan
}

# Runs a native command, shows its output, throws on a non-zero exit code.
function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    Write-Host "> $Exe $($Arguments -join ' ')" -ForegroundColor DarkGray
    $global:LASTEXITCODE = 0
    & $Exe @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "命令失败（退出码 $LASTEXITCODE）：$Exe $($Arguments -join ' ')" }
}

# Same, but returns stdout as text.
function Get-Native([string]$Exe, [string[]]$Arguments) {
    $global:LASTEXITCODE = 0
    $out = & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "命令失败（退出码 $LASTEXITCODE）：$Exe $($Arguments -join ' ')" }
    return (@($out) -join "`n").Trim()
}

function Read-Json([string]$Path) {
    return [System.IO.File]::ReadAllText($Path, $Utf8) | ConvertFrom-Json
}

# The newest release folders the new version can be patched from.
function Get-OlderReleases([string]$Dir, [string]$Version) {
    $older = @(Get-ChildItem -LiteralPath $Dir -Directory |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } |
            Where-Object { [version]$_.Name -ge $FirstPatchable -and [version]$_.Name -lt [version]$Version } |
            Sort-Object { [version]$_.Name } -Descending | Select-Object -First $PatchedVersions)
    foreach ($o in $older) {
        $info = Read-Json (Join-Path $o.FullName 'build-info.json')
        if ($info.dirty -or $info.checksSkipped) { throw "release\$($o.Name) 不是正式构建，不能用来做补丁。" }
        $o.FullName
    }
}

# The updater inside the app only accepts installers whose product name is 夜函.
function Assert-VersionInfo([string]$Path, [string]$Product, [string]$Version) {
    $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    if ("$($info.ProductName)".Trim() -ne $Product) { throw "产品名不符（$($info.ProductName)）：$Path" }
    if ("$($info.ProductVersion)".Trim() -ne $Version) { throw "版本信息不符（$($info.ProductVersion)，应为 $Version）：$Path" }
}

function Invoke-Release {
    # ---- tools
    if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) {
        $rustBin = Join-Path $env:LOCALAPPDATA "Programs\Rust\$RustToolchain\bin"
        if (-not (Test-Path -LiteralPath (Join-Path $rustBin 'cargo.exe'))) {
            throw "找不到 cargo：PATH 与 $rustBin 中都没有。"
        }
        $env:Path = "$rustBin;$env:Path"
    }
    foreach ($tool in 'cargo.exe', 'rustc.exe', 'node.exe', 'npm.cmd', 'git.exe') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "找不到 $tool。" }
    }
    if (-not (Test-Path -LiteralPath (Join-Path $Root 'node_modules\@tauri-apps\cli\package.json'))) {
        throw '依赖未安装，请先运行 npm.cmd ci。'
    }
    if ($env:CARGO_BUILD_TARGET) { throw '设置了 CARGO_BUILD_TARGET，产物位置会改变；请先清除该变量。' }
    # Cargo resolves a relative value against the directory it is started in; pin it to one place.
    if ($env:CARGO_TARGET_DIR -and -not [System.IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR = [System.IO.Path]::GetFullPath((Join-Path $Root $env:CARGO_TARGET_DIR))
    }

    # ---- version and destination
    Write-Step '核对版本号'
    Invoke-Native 'node.exe' @('scripts/check-version.mjs')
    $conf = Read-Json (Join-Path $Root 'src-tauri\tauri.conf.json')
    $version = $conf.version
    $product = $conf.productName
    $releaseDir = Join-Path $Root 'release'
    $dest = Join-Path $releaseDir $version
    if ((Test-Path -LiteralPath $dest) -and -not $Force) {
        throw "release\$version 已存在。请提升版本号，或用 -Force 替换它。"
    }

    $metadata = Get-Native 'cargo.exe' @('metadata', '--format-version', '1', '--no-deps', '--locked') | ConvertFrom-Json
    $targetDir = $metadata.target_directory
    Write-Host "版本 $version，构建目录 $targetDir"

    # ---- checks
    if ($SkipChecks) {
        Write-Warning '已跳过格式、静态检查与测试（-SkipChecks）。不要发布这样的构建。'
    }
    else {
        Write-Step '检查与测试'
        Invoke-Native 'cargo.exe' @('fmt', '--all', '--', '--check')
        # tauri-build and the embedded assets need dist\ to exist.
        Invoke-Native 'npm.cmd' @('run', 'build')
        Invoke-Native 'cargo.exe' @('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings')
        Invoke-Native 'cargo.exe' @('test', '--workspace', '--locked')
        Invoke-Native 'npm.cmd' @('run', 'typecheck')
        Invoke-Native 'npm.cmd' @('run', 'test:ui')
    }

    Write-Step '生成第三方声明'
    Invoke-Native 'node.exe' @('scripts/third-party.mjs')

    # ---- build
    $commit = Get-Native 'git.exe' @('rev-parse', 'HEAD')
    $dirty = (Get-Native 'git.exe' @('status', '--porcelain')) -ne ''
    if ($dirty) { Write-Warning '工作区有未提交的改动，build-info.json 会标记 dirty = true。' }

    Write-Step 'Tauri 构建'
    $exe = Join-Path $targetDir 'release\yehan.exe'
    $setupName = "${product}_${version}_x64-setup.exe"
    $setup = Join-Path $targetDir "release\bundle\nsis\$setupName"
    # Never pick up results of an earlier build. Rebuilding the app package also refreshes the
    # embedded commit hash, which cargo alone does not notice after a new commit.
    Invoke-Native 'cargo.exe' @('clean', '--release', '--locked', '-p', 'yehan')
    foreach ($old in $exe, $setup) {
        if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Force }
    }
    Invoke-Native 'npm.cmd' @('run', 'tauri', '--', 'build', '--ci', '--', '--locked')
    foreach ($made in $exe, $setup) {
        if (-not (Test-Path -LiteralPath $made)) { throw "构建结束但缺少产物：$made" }
    }
    if ((Get-Native 'git.exe' @('rev-parse', 'HEAD')) -ne $commit) { throw '构建期间 Git 提交发生变化，请重新运行。' }

    # ---- verify
    Write-Step '核验产物'
    Assert-VersionInfo $exe $product $version
    Assert-VersionInfo $setup $product $version
    $sentinelTarget = Join-Path $targetDir 'window-sentinel'
    Invoke-Native 'cargo.exe' @('build', '--release', '--locked', '--bin', 'window-sentinel',
        '--manifest-path', 'tools/window-sentinel/Cargo.toml', '--target-dir', $sentinelTarget)
    Invoke-Native (Join-Path $sentinelTarget 'release\window-sentinel.exe') @('subsystem', $exe)

    # ---- collect
    Write-Step "收集到 release\$version"
    $staging = Join-Path $releaseDir ".staging-$version-$PID"
    $retired = Join-Path $releaseDir ".replaced-$version-$PID"
    try {
        New-Item -ItemType Directory -Path $staging -Force | Out-Null
        Copy-Item -LiteralPath $exe -Destination $staging
        # A plain name: GitHub drops other letters, and the updater looks for this ending
        # (src-tauri/src/update.rs). It reads size and checksum from build-info.json.
        Copy-Item -LiteralPath $setup -Destination (Join-Path $staging "yehan_${version}_x64-setup.exe")
        Copy-Item -LiteralPath (Join-Path $Root 'LICENSE') -Destination $staging
        Copy-Item -LiteralPath (Join-Path $Root 'docs\THIRD-PARTY-NOTICES.md') -Destination $staging

        $patches = @()
        $older = @(if (-not $NoPatches) { Get-OlderReleases $releaseDir $version })
        if ($older.Count) {
            Write-Step "生成补丁（$(($older | Split-Path -Leaf) -join '、')，约半分钟）"
            Invoke-Native 'cargo.exe' @('build', '--release', '--locked', '-p', 'yehan-patch', '--bin', 'make-patch')
            $made = Get-Native (Join-Path $targetDir 'release\make-patch.exe') (@($staging, $version) + $older)
            # Two steps: Windows PowerShell passes a JSON list on as one object.
            $patches = ConvertFrom-Json $made
            $patches = @($patches | ForEach-Object { $_ })
            if ($patches.Count -ne $older.Count) { throw '补丁数量不符。' }
        }
        else { Write-Host '没有可以做补丁的旧版本，或指定了 -NoPatches。' }

        $files = @(Get-ChildItem -LiteralPath $staging -File | Sort-Object Name | ForEach-Object {
                [ordered]@{
                    name   = $_.Name
                    size   = $_.Length
                    sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
                }
            })
        $info = [ordered]@{
            product       = $product
            version       = $version
            commit        = $commit
            dirty         = $dirty
            checksSkipped = [bool]$SkipChecks
            builtAt       = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
            toolchain     = [ordered]@{
                rustc = Get-Native 'rustc.exe' @('--version')
                cargo = Get-Native 'cargo.exe' @('--version')
                node  = Get-Native 'node.exe' @('--version')
                npm   = Get-Native 'npm.cmd' @('--version')
                tauri = Get-Native 'npm.cmd' @('run', '--silent', 'tauri', '--', '--version')
            }
            files         = $files
            patches       = $patches
        }
        $infoPath = Join-Path $staging 'build-info.json'
        [System.IO.File]::WriteAllText($infoPath, (($info | ConvertTo-Json -Depth 8) + "`n"), $Utf8)

        $sums = @($files | ForEach-Object { "$($_.sha256) *$($_.name)" })
        $sums += "$((Get-FileHash -LiteralPath $infoPath -Algorithm SHA256).Hash.ToLowerInvariant()) *build-info.json"
        [System.IO.File]::WriteAllText((Join-Path $staging 'SHA256SUMS.txt'), (($sums -join "`n") + "`n"), $Utf8)

        if (Test-Path -LiteralPath $dest) { Move-Item -LiteralPath $dest -Destination $retired }
        try { Move-Item -LiteralPath $staging -Destination $dest }
        catch {
            if (Test-Path -LiteralPath $retired) { Move-Item -LiteralPath $retired -Destination $dest }
            throw
        }
        if (Test-Path -LiteralPath $retired) { Remove-Item -LiteralPath $retired -Recurse -Force }
    }
    finally {
        if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
    }

    Get-ChildItem -LiteralPath $dest -File | Sort-Object Name | ForEach-Object {
        Write-Host ('  {0,12:N0}  {1}' -f $_.Length, $_.Name)
    }
    Write-Host "完成：$dest" -ForegroundColor Green
}

$savedPath = $env:Path
$savedTarget = $env:CARGO_TARGET_DIR
$savedEncoding = [Console]::OutputEncoding
$code = 0
Push-Location -LiteralPath $Root
try {
    # cargo, node and git write UTF-8; the project path itself contains Chinese characters.
    [Console]::OutputEncoding = $Utf8
    Invoke-Release
}
catch {
    Write-Host ''
    Write-Host "发布失败：$($_.Exception.Message)" -ForegroundColor Red
    Write-Host $_.ScriptStackTrace -ForegroundColor DarkGray
    $code = 1
}
finally {
    [Console]::OutputEncoding = $savedEncoding
    Pop-Location
    $env:Path = $savedPath
    $env:CARGO_TARGET_DIR = $savedTarget
}
exit $code
