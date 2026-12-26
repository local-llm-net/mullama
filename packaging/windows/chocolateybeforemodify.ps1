$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($PSScriptRoot) + '\'
$running = Get-Process -Name mullama -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and $_.Path.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)
}
if ($running) {
    throw 'Run mullama daemon stop and close any remaining Mullama processes before updating or uninstalling.'
}
