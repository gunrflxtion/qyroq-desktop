$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$request = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::ReadLine())) | ConvertFrom-Json
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$element = [Windows.Automation.AutomationElement]
$scope = [Windows.Automation.TreeScope]::Descendants
function Get-Control($root,$id) {
    $condition = [Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty,$id)
    $node = $root.FindFirst($scope,$condition)
    if (!$node -or !$node.Current.IsEnabled -or $node.Current.IsPassword -or $node.Current.IsOffscreen) {throw 'Control unavailable'}
    return $node
}
function Invoke-Button($node) {
    $node.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Find-Window {
    $windows = @()
    $all = $element::RootElement.FindAll([Windows.Automation.TreeScope]::Children,[Windows.Automation.Condition]::TrueCondition)
    foreach ($candidate in $all) {
        try {
            $process = Get-Process -Id $candidate.Current.ProcessId
            if ($request.app -eq 'Calculator') {
                if ($process.Name -notin @('ApplicationFrameHost','CalculatorApp','Calculator','calc')) {continue}
                if (!$process.Path.StartsWith($env:ProgramFiles+'\WindowsApps\Microsoft.WindowsCalculator_') -and
                    $process.Path -ne ($env:SystemRoot+'\System32\ApplicationFrameHost.exe') -and
                    $process.Path -ne ($env:SystemRoot+'\System32\calc.exe')) {continue}
                $null = Get-Control $candidate 'CalculatorResults'
            } elseif ($process.Path -ne $request.path) {continue}
            if (!$candidate.Current.IsOffscreen) {$windows += $candidate}
        } catch {continue}
    }
    if ($windows.Count -gt 1) {throw 'Select a single window'}
    if ($windows.Count -eq 1) {return $windows[0]}
}
$window = Find-Window
if (!$window -and $request.op -in @('desktop.calculate','desktop.search')) {
    Start-Process -FilePath $request.path
    for ($i=0;$i -lt 25 -and !$window;$i++){Start-Sleep -Milliseconds 200; $window = Find-Window}
}
if (!$window) {throw 'Open the application first'}
if ($request.op -eq 'desktop.calculate') {
    Invoke-Button (Get-Control $window 'clearButton')
    foreach ($digit in $request.expression.ToCharArray()) {
        $key = if ($digit -eq '+') {'plusButton'} else {'num'+$digit+'Button'}
        Invoke-Button (Get-Control $window $key)
    }
    Invoke-Button (Get-Control $window 'equalButton')
    Start-Sleep -Milliseconds 350
    $shown = (Get-Control $window 'CalculatorResults').Current.Name
    if (($shown -replace '[^0-9]','') -ne [string]$request.result) {throw 'Result unconfirmed'}
    [Console]::WriteLine($request.expression+' = '+$request.result)
    exit 0
}
function Visible-Controls {
    $node = [Windows.Automation.TreeWalker]::ControlViewWalker
    $queue = [System.Collections.Queue]::new()
    $queue.Enqueue($window)
    $i = 0
    while ($queue.Count -and $i -lt 180) {
        $parent = $queue.Dequeue()
        $child = $node.GetFirstChild($parent)
        while ($child -and $i -lt 180) {
            $i++
            if (!$child.Current.IsOffscreen -and !$child.Current.IsPassword) {
                $queue.Enqueue($child)
                $child
            }
            $child = $node.GetNextSibling($child)
        }
    }
}
$controls = @(Visible-Controls)
if ($request.op -eq 'desktop.search') {
    $fields = @($controls | Where-Object {$_.Current.ControlType.ProgrammaticName -eq 'ControlType.Edit' -and $_.Current.Name -match '^(Search|Cari)(\.\.\.|…)?$'})
    if ($fields.Count -ne 1) {throw 'Search field unclear'}
    $pattern = $fields[0].GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $pattern.SetValue($request.query)
    Start-Sleep -Milliseconds 500
    if ($pattern.Current.Value -cne $request.query) {throw 'Search unconfirmed'}
    $controls = @(Visible-Controls)
}
$rows = @($controls | Select-Object -First 80 | ForEach-Object {
    $label = [string]$_.Current.Name
    if ($label) { [pscustomobject]@{role=$_.Current.ControlType.ProgrammaticName;name=$label.Substring(0,[Math]::Min($label.Length,96))} }
})
[Console]::WriteLine((ConvertTo-Json -InputObject $rows -Compress))
