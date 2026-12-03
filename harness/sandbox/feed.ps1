# Guest-only HTTPS fixture feed. No production endpoints or host trust stores are changed.
param([switch]$Configure)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath 'C:\SCC-Test\sandbox.marker')) { throw 'Run only in the marked disposable Sandbox' }
if ($Configure) {
    if (Test-Path -LiteralPath 'C:\SCC-Test\feed-ready.txt') { throw 'Fixture feed is already configured; do not configure it twice' }
    $cert = New-SelfSignedCertificate -DnsName api.github.com -CertStoreLocation Cert:\LocalMachine\My
    $store = New-Object Security.Cryptography.X509Certificates.X509Store('Root','LocalMachine')
    $store.Open('ReadWrite'); $store.Add($cert); $store.Close()
    & netsh.exe http add sslcert ipport=0.0.0.0:443 certhash=$($cert.Thumbprint) 'appid={2A3A358A-347E-40E9-AC22-8EA71DAB3D1B}' | Out-File C:\SCC-Test\feed-ssl.txt
    if ($LASTEXITCODE) { throw 'Cannot bind fixture HTTPS certificate' }
    Add-Content -LiteralPath C:\Windows\System32\drivers\etc\hosts -Value "`r`n127.0.0.1 api.github.com # disposable SCC fixture feed"
    & ipconfig.exe /flushdns | Out-Null
}
$listener = New-Object Net.HttpListener
$listener.Prefixes.Add('https://+:443/')
$listener.Start()
'ready' | Set-Content C:\SCC-Test\feed-ready.txt
try {
    while (-not (Test-Path -LiteralPath 'C:\SCC-Test\feed.stop')) {
        $pending = $listener.BeginGetContext($null,$null)
        while (-not $pending.AsyncWaitHandle.WaitOne(200)) {
            if (Test-Path -LiteralPath 'C:\SCC-Test\feed.stop') { return }
        }
        $context = $listener.EndGetContext($pending)
        $request = $context.Request
        $response = $context.Response
        try {
            $generation = (Get-Content -LiteralPath C:\SCC-Test\feed-generation.txt -Raw).Trim()
            if ($generation -notin @('1','2')) { throw 'Invalid fixture generation' }
            $base = 'C:\SCC-Test\feed\' + $generation
            $routes = Get-Content -LiteralPath ($base+'\routes.json') -Raw | ConvertFrom-Json
            $route = $routes.PSObject.Properties[$request.Url.AbsolutePath]
            $fault = if (Test-Path -LiteralPath 'C:\SCC-Test\feed-fault.json') { Get-Content C:\SCC-Test\feed-fault.json -Raw | ConvertFrom-Json } else { $null }
            $authenticated = -not [string]::IsNullOrEmpty($request.Headers['Authorization'])
            $status = 200
            if ($fault.Mode -eq 'Authentication' -and $authenticated) {
                $status = 401; $bytes = [Text.Encoding]::UTF8.GetBytes('{"message":"Fixture invalid token"}')
            } elseif ($null -eq $route) {
                $status = 404; $bytes = [Text.Encoding]::UTF8.GetBytes('{"message":"Fixture route not found"}')
            } else {
                $file = [IO.Path]::GetFullPath((Join-Path $base ([string]$route.Value)))
                if (-not $file.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Fixture route escapes its root' }
                $bytes = [IO.File]::ReadAllBytes($file)
            }
            $response.StatusCode = $status
            $response.ContentType = 'application/octet-stream'
            $response.ContentLength64 = $bytes.Length
            $inject = $null -ne $route -and [string]$route.Value -eq [string]$fault.Asset
            $length = if ($inject -and $fault.Mode -eq 'Truncate') { [Math]::Max(0,$bytes.Length-100) } else { $bytes.Length }
            if ($inject -and $fault.Mode -eq 'Slow') {
                for ($at=0;$at -lt $length;$at+=64) {
                    $response.OutputStream.Write($bytes,$at,[Math]::Min(64,$length-$at))
                    $response.OutputStream.Flush()
                    Start-Sleep -Milliseconds 300
                }
            } else { $response.OutputStream.Write($bytes,0,$length) }
            [ordered]@{At=(Get-Date).ToString('o');Method=$request.HttpMethod;Path=$request.Url.AbsolutePath;Status=$status;Bytes=$length;Generation=$generation;Authenticated=$authenticated;Fault=if($inject){$fault.Mode}else{$null}} | ConvertTo-Json -Compress | Add-Content -Encoding UTF8 C:\SCC-Test\feed-requests.jsonl
        } catch {
            $_ | Out-String | Add-Content C:\SCC-Test\feed-errors.txt
            try {$response.StatusCode=500} catch {}
        } finally {
            try { $response.Close() } catch { $response.Abort() }
        }
    }
} finally { $listener.Stop(); $listener.Close() }
