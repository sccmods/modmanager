param(
    [Parameter(Mandatory)][string]$TestRoot,
    [Parameter(Mandatory)][ipaddress]$GuestIP,
    [Parameter(Mandatory)][string]$StatePath,
    [string]$InterfaceAlias = 'vEthernet (Default Switch)',
    [ValidateRange(1,60)][int]$Minutes = 20
)
# Run elevated once. Only this marked copy's automatic block rules are suspended.
# A single-peer, single-adapter UDP rule expires when stop is requested or the lease ends.
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath($TestRoot).TrimEnd('\')
$exe=Join-Path $root 'src\system\Conviction_game.exe'
if (-not (Test-Path -LiteralPath (Join-Path $root 'scc-coop-test.marker'))) { throw 'Not a marked test installation' }
if ($GuestIP.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork) { throw 'Expected a guest IPv4 address' }
Get-NetAdapter -Name $InterfaceAlias -ErrorAction Stop | Out-Null
$principal=New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Windows administrator consent is required for the temporary firewall rule' }
$stateFile=[IO.Path]::GetFullPath($StatePath)
$stopFile=$stateFile+'.stop'
if ((Test-Path -LiteralPath $stateFile) -or (Test-Path -LiteralPath $stopFile)) { throw 'Use a new state file for each lease' }
$state=[ordered]@{
    Executable=$exe
    GuestIP=$GuestIP.ToString()
    InterfaceAlias=$InterfaceAlias
    RuleName=('SCC-Coop-VM-Test-'+[guid]::NewGuid().ToString())
    DisabledRules=@()
    Status='Preparing'
    Deadline=(Get-Date).AddMinutes($Minutes).ToString('o')
    Error=$null
}
function Save-State {
    $json=$state | ConvertTo-Json -Depth 4
    [IO.File]::WriteAllText($stateFile,$json,(New-Object Text.UTF8Encoding($false)))
}
try {
    Save-State
    $blocks=@(Get-NetFirewallRule -Enabled True -Direction Inbound -Action Block | Where-Object {
        @($_ | Get-NetFirewallApplicationFilter | Where-Object {$_.Program -eq $exe}).Count -gt 0
    })
    foreach($rule in $blocks) {
        # Record before mutation, so the finally block can restore a partial setup too.
        $state.DisabledRules+= $rule.Name
        Save-State
        $rule | Disable-NetFirewallRule | Out-Null
    }
    New-NetFirewallRule -Name $state.RuleName -DisplayName 'SCC disposable VM co-op test' -Direction Inbound `
        -Program $exe -RemoteAddress $GuestIP.ToString() -InterfaceAlias $InterfaceAlias `
        -Protocol UDP -LocalPort 9100,9103,9113,26000,46000 -Profile Any -Action Allow | Out-Null
    $state.Status='Applied'
    Save-State
    $deadline=Get-Date $state.Deadline
    while ((Get-Date) -lt $deadline -and -not (Test-Path -LiteralPath $stopFile)) { Start-Sleep -Milliseconds 500 }
} catch {
    $state.Error=$_.Exception.Message
} finally {
    Remove-NetFirewallRule -Name $state.RuleName -ErrorAction SilentlyContinue
    $failures=@()
    foreach($name in $state.DisabledRules) {
        try { Enable-NetFirewallRule -Name $name -ErrorAction Stop | Out-Null } catch { $failures+=$_.Exception.Message }
    }
    $state.Status=if($failures.Count) {'RestoreFailed'} else {'Restored'}
    if($failures.Count) {$state.Error=($failures -join '; ')}
    Save-State
}
