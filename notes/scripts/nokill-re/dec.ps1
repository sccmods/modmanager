# usage: dec.ps1 <outname> <hexaddr>...   (prefix an address with + to also decompile its callees)
# Uses the fully analysed Ghidra project "full" unless $env:GPROJ is set (e.g. "quick").
# Needs $env:GHIDRA_HOME (Ghidra install) and $env:GHIDRA_PROJECTS (folder holding the "full" / "quick" projects with Conviction_game.exe imported).
# Output goes to $env:SCC_DEC_OUT, default ConvictionModding-work\dec next to the repo: decompiled game code never goes in the repo.
param([string]$out, [Parameter(ValueFromRemainingArguments = $true)][string[]]$addrs)
$proj = if ($env:GPROJ) { $env:GPROJ } else { "full" }
$g = Join-Path $env:GHIDRA_HOME "support\analyzeHeadless.bat"
$re = $PSScriptRoot
$dir = if ($env:SCC_DEC_OUT) { $env:SCC_DEC_OUT } else { Join-Path $re "..\..\..\..\ConvictionModding-work\dec" }
New-Item -ItemType Directory -Force $dir | Out-Null
$o = Join-Path (Resolve-Path $dir) "$out.c"
if (Test-Path $o) { Remove-Item $o }
& $g $env:GHIDRA_PROJECTS $proj -process Conviction_game.exe -noanalysis -scriptPath "$re" -postScript Decomp.java $o @addrs 2>&1 | Select-String -Pattern "ERROR|Exception" | Select-Object -First 5
Get-Content $o
