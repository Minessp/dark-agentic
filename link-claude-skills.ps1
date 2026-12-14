# Cria junctions em ~/.agents/skills para as skills de ~/.claude (skills + plugins).
# Nao copia, nao move, nao apaga. Pula nomes que ja existem. Exclui claude-mem (thedotmack).
# Uso:  .\link-claude-skills.ps1 -DryRun   (so mostra)    |    .\link-claude-skills.ps1   (executa)
param([switch]$DryRun)
$ErrorActionPreference = 'Continue'
$c    = Join-Path $HOME '.claude'
$dest = Join-Path $HOME '.agents\skills'
$log  = Join-Path $PSScriptRoot 'link-claude-skills.log'
New-Item -ItemType Directory -Force $dest | Out-Null

$exclude = '\\(tests?|fixtures|node_modules|\.trash|templates?|examples?|openclaw|integrations|assets|\.git)\\|\\thedotmack\\|claude-mem'

# 1) skills do usuario (ignora as que ja sao links)
$items = @()
Get-ChildItem "$c\skills" -Directory -Force | Where-Object { -not $_.LinkType -and $_.Name -ne '.trash' -and (Test-Path "$($_.FullName)\SKILL.md") } |
  ForEach-Object { $items += [pscustomobject]@{ Name = $_.Name; Path = $_.FullName } }

# 2) skills de plugins: 1 por nome, preferindo plugins\cache
$plug = Get-ChildItem "$c\plugins" -Recurse -Filter SKILL.md -Force -ErrorAction SilentlyContinue |
  ForEach-Object { $_.Directory.FullName } | Where-Object { $_ -notmatch $exclude } |
  ForEach-Object { [pscustomobject]@{ Name = Split-Path $_ -Leaf; Path = $_; Cache = [int]($_ -match '\\plugins\\cache\\') } }
$plug | Group-Object Name | ForEach-Object {
  $p = $_.Group | Sort-Object @{e={-$_.Cache}}, Path | Select-Object -First 1
  $items += [pscustomobject]@{ Name = $p.Name; Path = $p.Path }
}

$ok = 0; $skip = 0; $fail = 0
foreach ($i in $items | Sort-Object Name -Unique) {
  $link = Join-Path $dest $i.Name
  if (Test-Path -LiteralPath $link) { $skip++; "SKIP  $($i.Name) (ja existe)" | Add-Content $log; continue }
  if ($DryRun) { "DRY   mklink /J `"$link`" `"$($i.Path)`""; $ok++; continue }
  cmd /c mklink /J "$link" "$($i.Path)" | Out-Null
  if ($LASTEXITCODE -eq 0) { $ok++; "OK    $($i.Name) -> $($i.Path)" | Add-Content $log } else { $fail++; "FAIL  $($i.Name)" | Add-Content $log }
}
"linkadas: $ok | puladas: $skip | falhas: $fail  (log: $log)"

# --- CLAUDE.md (opcional, rode manualmente se quiser) ---
# Codex (hard link, mesmo volume, sem copiar):
#   cmd /c mklink /H "$HOME\.codex\AGENTS.md" "$HOME\.claude\CLAUDE.md"
# Gemini CLI: em ~/.gemini/settings.json adicione  "context": { "fileName": ["GEMINI.md", "CLAUDE.md"] }
