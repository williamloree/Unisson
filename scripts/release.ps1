<#
.SYNOPSIS
  Prépare et publie une nouvelle version d'Unisson.

.DESCRIPTION
  1. Vérifie que la branche est main, à jour et sans modification en cours.
  2. Lance les tests (sauf -SkipTests).
  3. Écrit la version dans Cargo.toml, tauri.conf.json et package.json.
  4. Transforme la section « Non publié » du CHANGELOG en section datée.
  5. Crée le commit « Version X.Y.Z » et le tag vX.Y.Z, puis pousse (sauf -NoPush).

  Le tag déclenche le workflow « Release » : installeurs signés et archives du serveur
  dans une release en brouillon. Une fois le brouillon publié sur GitHub, les clients
  installés proposent la mise à jour.

.EXAMPLE
  ./scripts/release.ps1 0.2.0
  ./scripts/release.ps1 0.2.0 -NoPush      # tout préparer, pousser plus tard
#>
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Version,
    [switch]$SkipTests,
    [switch]$NoPush
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$utf8 = New-Object System.Text.UTF8Encoding $false

function Fail($message) { Write-Host "erreur : $message" -ForegroundColor Red; exit 1 }
function Step($message) { Write-Host "→ $message" -ForegroundColor Cyan }
# PowerShell ne distingue pas la casse : une fonction « Git » masquerait la commande git.
function Invoke-Git { & git.exe @args; if ($LASTEXITCODE -ne 0) { Fail "git $($args -join ' ') a échoué" } }

# --- Vérifications -----------------------------------------------------------------------
$Version = $Version.TrimStart('v')
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') { Fail "version invalide « $Version » (attendu : 1.2.3 ou 1.2.3-beta.1)" }
$tag = "v$Version"

if ((git rev-parse --abbrev-ref HEAD) -ne 'main') { Fail "placez-vous sur la branche main" }
if (git status --porcelain) { Fail "des modifications ne sont pas commitées (git status)" }
if (git tag --list $tag) { Fail "le tag $tag existe déjà" }
Step "Récupération de origin/main"
Invoke-Git fetch --quiet origin main
if ((git rev-list --count HEAD..origin/main) -ne '0') { Fail "main est en retard sur origin/main : faites git pull" }

$changelog = [IO.File]::ReadAllText("$root/CHANGELOG.md", $utf8)
$unreleased = [regex]::Match($changelog, '(?s)## \[Non publié\]\s*(.*?)(?=\n## \[|\n\[Non publié\]:|$)')
if (-not $unreleased.Success -or -not $unreleased.Groups[1].Value.Trim()) {
    Fail "la section « ## [Non publié] » du CHANGELOG est vide : décrivez les changements avant de publier"
}
$notes = $unreleased.Groups[1].Value.Trim()

# --- Tests ---------------------------------------------------------------------------------
if (-not $SkipTests) {
    Step "Tests"
    & cargo test --workspace --quiet
    if ($LASTEXITCODE -ne 0) { Fail "les tests échouent" }
    Push-Location apps/desktop
    & npm run check --silent
    $ok = $LASTEXITCODE -eq 0
    Pop-Location
    if (-not $ok) { Fail "la vérification de l'interface échoue" }
}

# --- Versions ------------------------------------------------------------------------------
Step "Version $Version"
function Replace-InFile($path, $pattern, $replacement) {
    $text = [IO.File]::ReadAllText("$root/$path", $utf8)
    $new = [regex]::Replace($text, $pattern, $replacement, 'Multiline')
    if ($new -eq $text -and -not ($text -match [regex]::Escape($Version))) { Fail "version introuvable dans $path" }
    [IO.File]::WriteAllText("$root/$path", $new, $utf8)
}
# Première occurrence seulement : la section [workspace.package].
$cargo = [IO.File]::ReadAllText("$root/Cargo.toml", $utf8)
$cargo = ([regex]'(?m)^version = "[^"]+"').Replace($cargo, "version = `"$Version`"", 1)
[IO.File]::WriteAllText("$root/Cargo.toml", $cargo, $utf8)
Replace-InFile 'apps/desktop/src-tauri/tauri.conf.json' '^  "version": "[^"]+"' "  `"version`": `"$Version`""
Push-Location apps/desktop
& npm version $Version --no-git-tag-version --allow-same-version | Out-Null
Pop-Location
& cargo update --workspace --offline --quiet

# --- CHANGELOG -----------------------------------------------------------------------------
$date = Get-Date -Format 'yyyy-MM-dd'
$changelog = $changelog.Replace('## [Non publié]', "## [Non publié]`n`n## [$Version] — $date")
$previous = [regex]::Match($changelog, '\[Non publié\]: https://github\.com/williamloree/Unisson/compare/(v[^.]+\.[^.]+\.[^.]+[^.]*?)\.\.\.HEAD')
$links = "[Non publié]: https://github.com/williamloree/Unisson/compare/$tag...HEAD`n"
if ($previous.Success) {
    $links += "[$Version]: https://github.com/williamloree/Unisson/compare/$($previous.Groups[1].Value)...$tag"
} else {
    $links += "[$Version]: https://github.com/williamloree/Unisson/releases/tag/$tag"
}
$changelog = [regex]::Replace($changelog, '(?m)^\[Non publié\]: .*$', $links)
[IO.File]::WriteAllText("$root/CHANGELOG.md", $changelog, $utf8)

# --- Commit, tag, push ---------------------------------------------------------------------
Step "Commit et tag $tag"
Invoke-Git add -A
Invoke-Git commit --quiet -m "Version $Version"
Invoke-Git tag -a $tag --cleanup=verbatim -m "Unisson $Version`n`n$notes"

if ($NoPush) {
    Write-Host "`nPrêt. Pour publier : git push origin main $tag" -ForegroundColor Green
    exit 0
}
Step "Push"
Invoke-Git push --quiet origin main
Invoke-Git push --quiet origin $tag
Write-Host "`n$tag poussé. Suivez la construction : https://github.com/williamloree/Unisson/actions" -ForegroundColor Green
Write-Host "Puis publiez le brouillon : https://github.com/williamloree/Unisson/releases" -ForegroundColor Green
