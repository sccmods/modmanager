param(
    [Parameter(Mandatory)][string]$TestRoot,
    [Parameter(Mandatory)][string]$Username,
    [Parameter(Mandatory)][guid]$AccountId,
    [Parameter(Mandatory)][string]$BindIP
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath($TestRoot).TrimEnd('\')
if (-not (Test-Path -LiteralPath (Join-Path $root 'scc-coop-test.marker'))) { throw 'Not a marked co-op test copy' }
$system=Join-Path $root 'src\system'
if (-not (Test-Path -LiteralPath (Join-Path $system 'scripts\000CoopTestIsolation.asi'))) { throw 'Missing settings isolation module' }
if (-not (Test-Path -LiteralPath (Join-Path $system 'scripts\ConvictionNoConnect.asi'))) { throw 'Missing offline profile adapter' }
$saves=Join-Path $root "TestSaves\$AccountId\2"
if (-not (Test-Path -LiteralPath $saves)) {
    New-Item -ItemType Directory -Path $saves -Force | Out-Null
    Copy-Item -Path (Join-Path $root 'seed-saves\*.save') -Destination $saves
}
$env:SCC_COOP_TEST_ROOT=$root
$env:SCC_PROGRAMDATA=Join-Path $root 'ProgramData'
$env:SCC_NOCONNECT_SAVE_DIR=$saves
$env:SCC_PLAYER_NAME=$Username
$env:SCC_BIND_IP=$BindIP
$process=Start-Process -FilePath (Join-Path $system 'Conviction_game.exe') -WorkingDirectory $system -PassThru
[pscustomobject]@{ProcessId=$process.Id;Root=$root;User=$Username;SaveDirectory=$saves;BindIP=$BindIP} | ConvertTo-Json
