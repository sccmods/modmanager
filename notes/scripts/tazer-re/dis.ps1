# usage: dis.ps1 <outname> <start> <end> [<start> <end>...]   (hex, no 0x)
# Needs $env:GHIDRA_HOME (Ghidra install) and $env:GHIDRA_PROJECTS (folder holding the "full" project).
param([string]$out, [Parameter(ValueFromRemainingArguments = $true)][string[]]$ranges)
$g = Join-Path $env:GHIDRA_HOME "support\analyzeHeadless.bat"
$o = Join-Path $PSScriptRoot "$out.asm"
if (Test-Path $o) { Remove-Item $o }
& $g $env:GHIDRA_PROJECTS full -process Conviction_game.exe -noanalysis -scriptPath "$PSScriptRoot" -postScript Disasm.java $o @ranges 2>&1 | Select-String -Pattern "ERROR|Exception" | Select-Object -First 5
