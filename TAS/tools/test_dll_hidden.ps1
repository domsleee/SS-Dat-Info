$ErrorActionPreference = 'Stop'

function Invoke-Hidden {
    param([string]$File, [string[]]$ArgList)
    $out = [System.IO.Path]::GetTempFileName()
    $err = [System.IO.Path]::GetTempFileName()
    $params = @{
        FilePath               = $File
        WindowStyle            = 'Hidden'
        PassThru               = $true
        RedirectStandardOutput = $out
        RedirectStandardError  = $err
    }
    if ($ArgList -and $ArgList.Count -gt 0) { $params.ArgumentList = $ArgList }
    $p = Start-Process @params
    $p.WaitForExit()
    Get-Content $out | ForEach-Object { Write-Host $_ }
    Get-Content $err | ForEach-Object { Write-Host $_ }
    Remove-Item $out, $err -Force -ErrorAction SilentlyContinue
    return $p.ExitCode
}

$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsOut = [System.IO.Path]::GetTempFileName()
$p = Start-Process -FilePath $vsWhere -ArgumentList '-latest', '-property', 'installationPath' `
    -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $vsOut
if ($p.ExitCode -ne 0) { throw 'vswhere failed' }
$vsPath = (Get-Content $vsOut | Select-Object -First 1).Trim()
Remove-Item $vsOut -Force -ErrorAction SilentlyContinue
if (-not $vsPath) { throw 'vswhere returned no installation path' }

$suites = Get-ChildItem -Path (Join-Path $PSScriptRoot '..\TAS_Helper\src\tests') -Filter 'test_*.cpp' |
    Sort-Object Name
if (-not $suites) { throw 'no test_*.cpp suites found' }

$work = Join-Path $env:TEMP ('tas_test_dll_' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    $i = 0
    foreach ($src in $suites) {
        $name = $src.BaseName -replace '^test_', ''
        $exe = Join-Path $work ('suite{0:D2}.exe' -f $i++)
        $batch = Join-Path $work "build_$name.cmd"
        @(
            '@set NoDefaultCurrentDirectoryInExePath='
            "@call `"$vsPath\Common7\Tools\VsDevCmd.bat`" -arch=x86 -no_logo"
            "@cl /nologo /EHsc /std:c++17 /Fe:`"$exe`" /Fo:`"$work\\`" `"$($src.FullName)`""
            "@exit /b %errorlevel%"
        ) | Set-Content -Path $batch -Encoding ascii
        if ((Invoke-Hidden 'cmd.exe' @('/c', $batch)) -ne 0) { throw "compile failed ($name)" }
        if ((Invoke-Hidden $exe @()) -ne 0) { throw "$name tests failed" }
    }
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "test_dll: all $($suites.Count) C++ suites PASS (x86, all children ran hidden)"
