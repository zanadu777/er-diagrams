param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^v?[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?$')]
    [string] $Version,

    [string] $BuildDirectory = (Join-Path $PSScriptRoot '..\target\release'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\dist')
)

$ErrorActionPreference = 'Stop'
$build = (Resolve-Path -LiteralPath $BuildDirectory).Path
$executable = Join-Path $build 'er-diagrams.exe'
foreach ($required in @($executable, (Join-Path $build 'spatialite'), (Join-Path $build 'firebird\2.5'), (Join-Path $build 'firebird\5'))) {
    if (-not (Test-Path -LiteralPath $required)) {
        throw "Missing release component: $required"
    }
}

$output = [System.IO.Path]::GetFullPath($OutputDirectory)
[System.IO.Directory]::CreateDirectory($output) | Out-Null
$archive = Join-Path $output "er-diagrams-$Version-windows-x64.zip"
if (Test-Path -LiteralPath $archive) {
    throw "Package already exists: $archive"
}

$staging = Join-Path ([System.IO.Path]::GetTempPath()) ("er-diagrams-package-" + [guid]::NewGuid().ToString('N'))
try {
    [System.IO.Directory]::CreateDirectory($staging) | Out-Null
    Copy-Item -LiteralPath $executable -Destination $staging
    Copy-Item -LiteralPath (Join-Path $build 'spatialite') -Destination $staging -Recurse
    Copy-Item -LiteralPath (Join-Path $build 'firebird') -Destination $staging -Recurse
    Compress-Archive -Path (Join-Path $staging '*') -DestinationPath $archive -CompressionLevel Optimal
    Write-Output $archive
} finally {
    if (Test-Path -LiteralPath $staging) {
        Remove-Item -LiteralPath $staging -Recurse -Force
    }
}
