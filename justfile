set shell := ["pwsh.exe", "-NoProfile", "-c", "$ErrorActionPreference = 'Stop'; $PSNativeCommandUseErrorActionPreference = $true;"]
set unstable

supreme_folder := env('SUPREME_FOLDER', '')
export SUPREME_FOLDER := supreme_folder
dc_profile := 'release'

all: display_config

display_config:
    cd Display_Config && just --set dc_profile {{dc_profile}} all

display_config_helper:
    cd Display_Config && just display_config_helper

[parallel]
tas: tas_dll tas_rust

[parallel]
tas_package: tas_dll tas_ui_bin

final recipe="tas":
    $env:CARGO_PROFILE_RELEASE_LTO = 'fat'; $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'; $env:CARGO_PROFILE_RELEASE_STRIP = 'symbols'; just --set supreme_folder '{{supreme_folder}}' --set dc_profile '{{dc_profile}}' {{recipe}}

tas_dll:
    $vsPath = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath; \
    & "$vsPath\MSBuild\Current\Bin\MSBuild.exe" .\TAS\TAS_Helper\TAS_Helper.vcxproj /v:minimal /p:Configuration=Release /p:Platform=Win32 /m

tas_rust:
    cd TAS && cargo build --release --locked

tas_ui_bin:
    cd TAS && cargo build --release --locked --bin tas_ui

test_dll:
    & .\TAS\tools\test_dll_hidden.ps1

[private]
[no-exit-message]
stop_game:
    $ErrorActionPreference = 'Stop'; \
    $running = @( \
        'Supreme','Supreme_v1.035','Display_Config','display-config','tas_ui','tas_test' | \
        ForEach-Object { Get-Process -Name $_ -ErrorAction SilentlyContinue } | \
        Where-Object { $_.Name -ne 'supreme-service' } | \
        Sort-Object Id -Unique \
    ); \
    if ($running.Count -gt 0) { \
        $names = ($running | ForEach-Object { "$($_.ProcessName) [$($_.Id)]" }) -join ', '; \
        Write-Host "Stopping for deploy: $names"; \
        $running | Stop-Process -Force; \
        Start-Sleep -Milliseconds 500; \
    }; \
    exit 0

[private]
require_supreme_folder:
    @if ('{{supreme_folder}}' -eq '') { Write-Error 'SUPREME_FOLDER is not set. Point it at the game folder, e.g. $env:SUPREME_FOLDER = "D:\Games\Supreme", or run just --set supreme_folder D:\Games\Supreme <recipe>.'; exit 1 }; \
    if (!(Test-Path '{{supreme_folder}}\Supreme.exe')) { Write-Error 'SUPREME_FOLDER is "{{supreme_folder}}" but it does not contain Supreme.exe.'; exit 1 }

[private]
stage_tas: require_supreme_folder
    $dest = '{{supreme_folder}}\Display_Config_Resources\TAS'; \
    if (!(Test-Path $dest)) { New-Item -ItemType Directory -Path $dest | Out-Null }; \
    Copy-Item .\TAS\TAS_Helper\Release\TAS_Helper.dll $dest\ -Force; \
    Copy-Item .\TAS\target\release\tas_ui.exe $dest\ -Force; \
    Copy-Item .\TAS\target\release\tas_test.exe $dest\ -Force; \
    Copy-Item .\Display_Config\Display_Config_Resources\Injector\Release\Injector.exe '{{supreme_folder}}\Display_Config_Resources\' -Force; \
    Write-Host "Deployed TAS and Injector.exe to $dest"

deploy: require_supreme_folder tas display_config_helper stop_game stage_tas

relaunch: require_supreme_folder
    Start-Process -FilePath '{{supreme_folder}}\Supreme.exe' -WorkingDirectory '{{supreme_folder}}'; \
    Start-Sleep -Seconds 4; \
    $dest = '{{supreme_folder}}\Display_Config_Resources\TAS'; \
    & '{{supreme_folder}}\Display_Config_Resources\Injector.exe' "$dest\TAS_Helper.dll"; \
    Start-Process -FilePath "$dest\tas_ui.exe" -WorkingDirectory $dest; \
    Write-Host "Relaunched game with TAS_Helper + tas_ui (navigate into the race manually)"

deploy_run: deploy relaunch

[private]
stage_display_config profile: require_supreme_folder
    Copy-Item .\Display_Config\output\Display_Config.exe '{{supreme_folder}}\' -Force; \
    $dest = '{{supreme_folder}}\Display_Config_Resources'; \
    if (!(Test-Path $dest)) { New-Item -ItemType Directory -Path $dest | Out-Null }; \
    Copy-Item .\Display_Config\output\Display_Config_Resources\* $dest\ -Recurse -Force; \
    Write-Host "Deployed Display_Config ({{profile}}) to {{supreme_folder}}"

[private]
stage_display_config_core profile: require_supreme_folder
    Copy-Item .\Display_Config\output\Display_Config.exe '{{supreme_folder}}\' -Force; \
    $dest = '{{supreme_folder}}\Display_Config_Resources'; \
    if (!(Test-Path $dest)) { New-Item -ItemType Directory -Path $dest | Out-Null }; \
    Copy-Item .\Display_Config\output\Display_Config_Resources\Display_Config_Helper.dll $dest\ -Force; \
    Copy-Item .\Display_Config\output\Display_Config_Resources\Injector.exe $dest\ -Force; \
    Write-Host "Deployed Display_Config ({{profile}}) to {{supreme_folder}}"

deploy_display_config: require_supreme_folder display_config stop_game (stage_display_config dc_profile)

[private]
display_config_debug:
    cd Display_Config && just --set dc_profile debug display_config display_config_helper

deploy_all: require_supreme_folder display_config tas_rust stop_game (stage_display_config dc_profile)
    Copy-Item .\TAS\target\release\tas_test.exe '{{supreme_folder}}\Display_Config_Resources\TAS\' -Force

deploy_all_fast: require_supreme_folder display_config_debug tas stop_game (stage_display_config_core "debug") stage_tas

test:
    cd TAS && cargo test --release --workspace --locked

test_all: test test_tools test_dll

check_all: test_all
    cd TAS && cargo fmt --all --check
    cd TAS && cargo clippy --workspace --all-targets --locked -- -D warnings

test_tools:
    python TAS/tools/check_no_comments.py
    python TAS/tools/check_no_comments.py --git-added-since origin/main
    python -m unittest discover -s TAS/tools -p test_tools.py -v
    python -m unittest discover -s TAS/pico -p test_firmware.py -v
    pwsh -NoProfile -File TAS/pico/test_device.ps1

test_acceptance: tas_rust
    cd TAS && cargo run --release --bin tas_test -- acceptance

test_regression: tas_rust
    cd TAS && cargo run --release --bin tas_test -- regression

test_cont_ui_left_spam splice="4500" iterations="5": tas_rust
    cd TAS && cargo run --release --bin tas_test -- cont-ui-left-spam --splice {{splice}} --iterations {{iterations}}

test_replay file iterations="5":
    cd TAS && cargo run --release --bin tas_test -- replay {{file}} --iterations {{iterations}} --verbose

test_live splice="4500" iterations="2": tas_rust
    cd TAS && cargo run --release --bin tas_test -- live --splice {{splice}} --iterations {{iterations}}

test_live_full: tas_rust
    cd TAS && cargo run --release --bin tas_test -- live-full

test_live_soak: tas_rust
    cd TAS && cargo run --release --bin tas_test -- live-soak

clean:
    just --justfile Display_Config/justfile clean; \
    if (Test-Path .\TAS\TAS_Helper\Release) { Remove-Item .\TAS\TAS_Helper\Release -Recurse -Force }; \
    if (Test-Path .\TAS\target) { Remove-Item .\TAS\target -Recurse -Force }
