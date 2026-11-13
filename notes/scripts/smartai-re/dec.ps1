# usage: dec.ps1 <outname> <hexaddr>...   (prefix an address with + to also decompile its callees)
# Uses the fully analysed Ghidra project "full" unless $env:GPROJ is set (e.g. "quick").
# Needs $env:GHIDRA_HOME (Ghidra install) and $env:GHIDRA_PROJECTS (folder holding the "full" / "quick" projects with Conviction_game.exe imported).
param([string]$out, [Parameter(ValueFromRemainingArguments = $true)][string[]]$addrs)
$proj = if ($env:GPROJ) { $env:GPROJ } else { "full" }
$g = Join-Path $env:GHIDRA_HOME "support\analyzeHeadless.bat"
$re = $PSScriptRoot
$o = Join-Path $re "dec\$out.c"
New-Item -ItemType Directory -Force (Join-Path $re "dec") | Out-Null
if (Test-Path $o) { Remove-Item $o }
& $g $env:GHIDRA_PROJECTS $proj -process Conviction_game.exe -noanalysis -scriptPath "$re\ghidra" -postScript Decomp.java $o @addrs 2>&1 | Select-String -Pattern "ERROR|Exception" | Select-Object -First 5
Get-Content $o
