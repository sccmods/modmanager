param([Parameter(Mandatory)][string]$Script)
$ErrorActionPreference = 'Stop'
$root='C:\SCC-Test'
if (-not (Test-Path -LiteralPath ($root+'\sandbox.marker'))) { throw 'Run only in the marked disposable Sandbox' }
$path=[IO.Path]::GetFullPath((Join-Path $root $Script))
if (-not $path.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Test script escapes its scratch folder' }
Start-Transcript -Path ($root+'\'+[IO.Path]::GetFileNameWithoutExtension($path)+'.log') -Force | Out-Null
try { & $path; if (-not $?) { throw 'Test script failed' }; exit 0 }
catch { $_ | Format-List * -Force | Out-String | Write-Output; exit 1 }
finally { Stop-Transcript | Out-Null }
