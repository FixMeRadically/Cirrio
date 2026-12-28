param([switch]$LocalMicrophone)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$tools="C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake"
$env:PATH="$tools\CMake\bin;$tools\Ninja;$env:PATH"
cargo build --locked --release --lib --features vault-fixture
if($LASTEXITCODE){throw 'Test DLL build failed'}
$profile=Join-Path $PWD (".local\media-test-"+[guid]::NewGuid())
$bin=Join-Path $profile 'app'
$process=$null
New-Item $profile -ItemType Directory|Out-Null
try {
    Copy-Item dist/Core $bin -Recurse
    $targetDir=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{'target'}
    Copy-Item (Join-Path $targetDir 'release/cirrio.dll') (Join-Path $bin 'Cirrio.dll') -Force
    . "$PSScriptRoot/core-ui-visual.ps1" -WindowHelpersOnly -Executable (Join-Path $bin 'Cirrio.exe')
    $data="$profile/Cirrio/CoreProfile"
    New-Item $data -ItemType Directory -Force | Out-Null
    [IO.File]::WriteAllText("$data/settings.json",'{"restore":false,"ask_each_time":false}')
    $env:CIRRIO_TEST_LOCAL_MIC_ONCE=$null
    $kinds=if($LocalMicrophone){'audio'}else{'audio','video'}
    foreach($kind in $kinds){
        $mask=if($kind -eq 'audio'){1}else{2}
        foreach($allowed in $true,$false){
            $permissions=@{}
            $permissions["https://login-a.test|v2-media|$mask"]=$allowed
            [IO.File]::WriteAllText("$data/permissions.json",($permissions|ConvertTo-Json))
            if($LocalMicrophone -and $allowed){$env:CIRRIO_TEST_LOCAL_MIC_ONCE='1'}
            try { Start-Core "https://login-a.test/$kind" }
            finally { $env:CIRRIO_TEST_LOCAL_MIC_ONCE=$null }
            if($process.MainWindowTitle -notlike '*VaultFixture*'){throw 'Not a fixture'}
            Wait-Until { (Read-Control 200) -match '^(TrackStopped|InvalidTrack|\w+Error)$' } "Media $kind did not finish in foreground"
            $expected=if($allowed){'TrackStopped'}else{'NotAllowedError'}
            if ((Read-Control 200) -ne $expected){throw "Unexpected $kind outcome: $(Read-Control 200)"}
            $source=if($LocalMicrophone -and $allowed){'Local device'}else{'Virtual'}
            Write-Output "$source $kind $expected"
            Close-Core
        }
    }
} finally {
    if ($process) {Close-Core}
    $item=Get-Item -LiteralPath $profile
    if ($item.Parent.FullName -eq "$PWD\.local" -and $item.Name -match '^media-test-[a-f0-9-]{36}$' -and !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        Remove-Item -LiteralPath $item.FullName -Recurse -Force
    }
}
