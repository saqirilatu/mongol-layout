# 打包 Windows C ABI 发布包：mongol_layout_x64.dll / _x86.dll + 导入库 + 头文件 + zip
#
#   .\tools\package-kernel.ps1 -Version 0.1.0
#   .\tools\package-kernel.ps1 -Version 0.1.0 -X86
#
# 需要 MSVC 生成工具（link.exe）。cargo 只负责编译，链接器由 VS 提供。

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [switch]$X86,
    [switch]$NoBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$outRoot = Join-Path $root 'tools\out'
New-Item -ItemType Directory -Force -Path $outRoot | Out-Null

function Get-Sha256([string]$path) {
    # 不依赖 Get-FileHash：从 cmd/vcvars 里起 powershell 时模块自动加载可能失效
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $fs = [System.IO.File]::OpenRead($path)
    try { return ([System.BitConverter]::ToString($sha.ComputeHash($fs)) -replace '-', '') }
    finally { $fs.Dispose(); $sha.Dispose() }
}

function Build-Target([string]$triple, [string]$label) {
    if ($NoBuild) { return }
    if ($triple) {
        & cargo build --release --target $triple
    } else {
        & cargo build --release
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build 失败（$label）" }
}

function Package-Target([string]$dir, [string]$suffix, [string]$zipName) {
    $pkg = Join-Path $outRoot ([System.IO.Path]::GetFileNameWithoutExtension($zipName))
    if (Test-Path $pkg) { Remove-Item $pkg -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $pkg | Out-Null

    $dll = Join-Path $dir 'mongol_layout.dll'
    $dllLib = Join-Path $dir 'mongol_layout.dll.lib'
    $staticLib = Join-Path $dir 'mongol_layout.lib'
    foreach ($f in @($dll, $dllLib)) {
        if (-not (Test-Path $f)) { throw "缺少产物 $f" }
    }

    Copy-Item $dll (Join-Path $pkg "mongol_layout$suffix.dll")
    Copy-Item $dllLib (Join-Path $pkg "mongol_layout$suffix.dll.lib")
    if (Test-Path $staticLib) { Copy-Item $staticLib (Join-Path $pkg 'mongol_layout.lib') }
    Copy-Item (Join-Path $root 'include\mongol_layout.h') $pkg
    foreach ($doc in @('README.md', 'README.zh-CN.md', 'USAGE.md', 'LICENSE', 'NOTICE', 'CHANGELOG.md')) {
        if (Test-Path (Join-Path $root $doc)) { Copy-Item (Join-Path $root $doc) $pkg }
    }
    Copy-Item (Join-Path $root 'docs') (Join-Path $pkg 'docs') -Recurse

    # 版本信息写进包内，便于宿主核对
    @(
        "mongol_layout $Version ($dir)",
        "asset: $zipName",
        "ABI: 2 (mongol_version())",
        "built: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')",
        "host: $([System.Environment]::OSVersion.VersionString)"
    ) | Set-Content (Join-Path $pkg 'VERSION.txt') -Encoding UTF8

    $zip = Join-Path $outRoot $zipName
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $pkg '*') -DestinationPath $zip -CompressionLevel Optimal

    $hash = Get-Sha256 $zip
    $size = (Get-Item $zip).Length
    "  $zipName  $size B  SHA256=$hash"
}

"==> mongol-layout $Version（ABI 2）"

# 64 位
Build-Target '' 'x64'
Package-Target 'target\release' '_x64' "mongol-layout-c-windows-x86_64.zip"

# 32 位
if ($X86) {
    Build-Target 'i686-pc-windows-msvc' 'x86'
    Package-Target 'target\i686-pc-windows-msvc\release' '_x86' "mongol-layout-c-windows-i686.zip"
}

"完成，产物在 tools\out\"
