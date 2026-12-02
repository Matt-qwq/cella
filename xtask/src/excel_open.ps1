# cargo xtask corpus --excel: does an independent spreadsheet application accept what Cella wrote?
#
# Every workbook is opened twice: the original (the control) and the copy Cella saved. A file Excel
# refuses *before* Cella touched it proves nothing about our writer, so it is reported and does not
# fail the run; a file Excel accepts as published and refuses after Cella saved it is a defect and
# does. With DisplayAlerts off Excel raises a COM error instead of showing a repair prompt
# (measured 2026-12-02), which is what "refused" means here.
#
# Prints one line per workbook: <result> TAB <source name> TAB <detail>. Exit code 1 when a file
# Cella wrote is refused, 2 when the application is not installed.
param(
    [Parameter(Mandatory=$true)][string]$Manifest,
    [Parameter(Mandatory=$true)][string]$Out,
    [string]$ProgId = 'Excel.Application'
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path $Out)) { New-Item -ItemType Directory -Path $Out | Out-Null }
try { $app = New-Object -ComObject $ProgId } catch { [Console]::Error.WriteLine("the application is not installed (no $ProgId)"); exit 2 }
$app.Visible = $false
$app.DisplayAlerts = $false
try { $app.AskToUpdateLinks = $false } catch { }
$sep = [string][char]9
$bad = 0
function Opens([string]$Path) {
    if ($null -eq $Path -or $Path -eq '' -or -not (Test-Path $Path)) { return 'missing' }
    try {
        $wb = $app.Workbooks.Open($Path, 0, $false)
        $n = $wb.Sheets.Count
        $wb.Close($false)
        return "ok:$n"
    } catch {
        return 'refused'
    }
}
try {
    $lines = Get-Content $Manifest
    $first = $true
    foreach ($line in $lines) {
        if ($first) { $first = $false; continue }
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $parts = $line.Split([char]9)
        if ($parts.Count -lt 2) { continue }
        $src = $parts[0]; $saved = $parts[1]
        $name = Split-Path $src -Leaf
        $before = Opens $src
        $after = Opens $saved
        if ($after.StartsWith('ok')) { $result = 'opened' }
        elseif ($before -eq 'refused') { $result = 'refused-before' }
        else { $result = 'REFUSED-AFTER'; $bad++ }
        $detail = "before=$before after=$after"
        $result + $sep + $name + $sep + $detail
    }
} finally {
    $app.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($app)
}
if ($bad -gt 0) { exit 1 }
exit 0
