Avancée : 125 062 fichiers autorisés et présents, pour 20 261 568 869 octets (18,87 Gio).
Blocage : la revue automatique de l’outil a refusé la suppression avant exécution. Le comptage préalable du dépôt donne 93 582 741 751 octets (87,16 Gio).
Décision : le propriétaire a autorisé le retrait des 11,66 Gio recommandés, du ZIP P4, des sorties audio historiques et des binaires du profil installé P3.

# Nettoyage des anciens témoins CPU et NVIDIA

Le [relevé par chemin](chemins-nettoyage-temoins-2026-11-28.tsv) donne les 28 arborescences temporaires et caches, chaque fichier sélectionné ailleurs, et le chemin à conserver pour chacun des 695 relevés Git identiques. Le [détail compressé](fichiers-nettoyage-temoins-2026-11-28.tsv.gz) contient une ligne par fichier ordinaire, avec sa taille et son chemin relatif. Le précontrôle a exclu deux jonctions Windows sous les anciennes préparations N2. Le [bilan précédent](nettoyage-builds-recettes-2026-11-28.md) décrit les retraits antérieurs.

| Périmètre autorisé | Fichiers | Octets |
|---|---:|---:|
| Sorties R6 et temporaires des tests d’adaptateurs, deux anciens caches Cargo | 124 127 | 6 568 710 840 |
| Binaires des recettes d’octobre et des remises T10 | 45 | 1 203 819 008 |
| Sorties audio N2 et Parakeet, dont 77 copies du corpus et 83 sorties historiques distinctes | 160 | 3 994 858 525 |
| Relevés Git en double, avec 41 contenus conservés | 695 | 1 349 188 389 |
| ZIP P4 et reprise P7-R1 | 2 | 5 512 828 299 |
| DLL et EXE du profil installé P3 | 33 | 1 632 163 808 |

Les ZIP P7 CPU et NVIDIA, les deux MSIX, le desktop personnel et ses vingt ressources, ainsi que les ressources des bancs natifs N2 et `p3-workers`, ont été relus par SHA-256 avant remise. Les corpus maîtres, les manifestes P4 et P7-R1 et les journaux propres au profil installé P3 restent hors inventaire. La suppression du ZIP P4 abandonne la reconstitution à l’identique des anciennes recettes qui s’y référaient. Le dépôt devrait mesurer environ 68,29 Gio après exécution. La dernière ligne de la commande donne la mesure réelle, en incluant Git et les fichiers locaux.

## Commande à exécuter dans PowerShell 7

Fermer les compilations et Whisper. Copier **uniquement le bloc de code** dans PowerShell 7. Le bloc compare les listes aux empreintes vérifiées, contrôle les chemins et leurs parents, conserve les références des relevés Git et retire uniquement les fichiers nommés. Il accepte une reprise si des fichiers du lot ont déjà été retirés. Il affiche ensuite la taille logique du dépôt sans suivre les points de réanalyse, ainsi que la variation d’espace libre sur C:.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $repo = (Resolve-Path -LiteralPath 'C:\dev\whisper').ProviderPath
    $liste = Join-Path $repo 'docs\cadrage\fichiers-nettoyage-temoins-2026-11-28.tsv.gz'
    $index = Join-Path $repo 'docs\cadrage\chemins-nettoyage-temoins-2026-11-28.tsv'
    function Empreinte($p, $h) {
        if ((Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $h) { throw "Fichier modifié : $p" }
    }
    Empreinte $liste '90A513974F1D6F9ED5D3BEC7B6E6C35725B35B6E634A91261B6C2B8467434B89'
    Empreinte $index '6CBB2CCB273B28C93079ECD8FF8AC6517ED3E2CCB8BDEF6E64AC423364E28AB2'
    function Chemin($rel) {
        $p = [IO.Path]::GetFullPath((Join-Path $repo $rel))
        if (!$p.StartsWith("$repo\target\", [StringComparison]::OrdinalIgnoreCase) -and
            !$p.StartsWith("$repo\local\wt\", [StringComparison]::OrdinalIgnoreCase)) { throw "Hors périmètre : $p" }
        return $p
    }
    $parents = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    function Verifier-Parents($p) {
        while ($p -and $parents.Add($p)) {
            $d = [IO.DirectoryInfo]::new($p)
            if ($d.Exists -and ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Lien : $p" }
            if ([IO.File]::Exists($p)) { throw "Parent remplacé : $p" }
            if ($p -eq $repo) { break }
            $p = [IO.Path]::GetDirectoryName($p)
        }
    }
    if (Get-Process -Name cargo,rustc,whisper*,ninja -ErrorAction SilentlyContinue) { throw 'Une compilation ou Whisper est actif.' }
    $rows = @(Import-Csv -LiteralPath $index -Delimiter ([char]9))
    $arbres = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($r in $rows) {
        $p = Chemin $r.chemin
        if ($r.type -eq 'arbre') { [void]$arbres.Add($p) }
        if ($r.type -eq 'releve-git') {
            $ref = Chemin $r.reference
            Verifier-Parents ([IO.Path]::GetDirectoryName($ref))
            if (![IO.File]::Exists($ref) -or ([IO.File]::GetAttributes($ref) -band [IO.FileAttributes]::ReparsePoint)) { throw "Référence absente ou liée : $ref" }
            if ([IO.File]::Exists($p)) { Verifier-Parents ([IO.Path]::GetDirectoryName($p)); Empreinte $p (Get-FileHash -LiteralPath $ref).Hash }
        }
        if ($r.type -eq 'zip' -and [IO.File]::Exists($p)) {
            Verifier-Parents ([IO.Path]::GetDirectoryName($p))
            if ($p -like '*-P4-*') { Empreinte $p 'b7580b7067d421dc88c665c61262261a6cf723ee28a7239671da5f0847fba848' }
            else { Empreinte $p '7247d7e04ce051af1d1e08830ca701fc3efa9062d1894c57fbfe42ef517e7437' }
        }
    }
    $raw = [IO.File]::OpenRead($liste)
    $gz = [IO.Compression.GZipStream]::new($raw, [IO.Compression.CompressionMode]::Decompress)
    $reader = [IO.StreamReader]::new($gz)
    $attendus = [Collections.Generic.Dictionary[string,long]]::new([StringComparer]::OrdinalIgnoreCase)
    [long]$octets = 0
    try {
        while ($null -ne ($ligne = $reader.ReadLine())) {
            $champs = $ligne.Split([char]9, 2)
            $p = Chemin $champs[1]
            $attendus.Add($p, [long]$champs[0])
            $octets += [long]$champs[0]
        }
    } finally { $reader.Dispose(); $gz.Dispose(); $raw.Dispose() }
    if ($attendus.Count -ne 125062 -or $octets -ne 20261568869) { throw 'Inventaire incomplet' }

    $limite = (Get-Item -LiteralPath $liste).LastWriteTimeUtc
    function Verifier-Fichier($p, $taille) {
        Verifier-Parents ([IO.Path]::GetDirectoryName($p))
        try { $a = [IO.File]::GetAttributes($p) }
        catch [IO.FileNotFoundException] { return $false }
        catch [IO.DirectoryNotFoundException] { return $false }
        if ($a -band ([IO.FileAttributes]::Directory -bor [IO.FileAttributes]::ReparsePoint)) { throw "Type modifié : $p" }
        $f = [IO.FileInfo]::new($p)
        if ($f.Length -ne $taille -or $f.LastWriteTimeUtc -gt $limite) { throw "Contenu modifié depuis le relevé : $p" }
        return $true
    }
    foreach ($e in $attendus.GetEnumerator()) { $null = Verifier-Fichier $e.Key $e.Value }
    $libre = (Get-PSDrive C).Free
    $parents.Clear()
    $n = 0
    foreach ($e in $attendus.GetEnumerator()) {
        if (Verifier-Fichier $e.Key $e.Value) {
            Remove-Item -LiteralPath $e.Key -Force
            $n++
            if ($n % 25000 -eq 0) { Write-Host "$n fichiers retirés" }
        }
    }
    # Retirer uniquement les répertoires vides à l’intérieur des 28 arbres du lot.
    $dossiers = @($parents | Where-Object {
        $d = $_
        while ($d -and !$arbres.Contains($d) -and $d -ne $repo) { $d = [IO.Path]::GetDirectoryName($d) }
        $d -and $arbres.Contains($d)
    } | Sort-Object Length -Descending)
    $parents.Clear()
    foreach ($p in $dossiers) {
        Verifier-Parents $p
        if ([IO.Directory]::Exists($p) -and [IO.Directory]::GetFileSystemEntries($p).Length -eq 0) { [IO.Directory]::Delete($p, $false) }
    }
    foreach ($p in $attendus.Keys) { if (Test-Path -LiteralPath $p) { throw "Chemin encore présent : $p" } }
    $libreApres = (Get-PSDrive C).Free
    $pile = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
    $pile.Push([IO.DirectoryInfo]::new($repo))
    [long]$total = 0
    while ($pile.Count) {
        foreach ($item in $pile.Pop().GetFileSystemInfos()) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
            if ($item -is [IO.DirectoryInfo]) { $pile.Push($item) } else { $total += $item.Length }
        }
    }
    '{0} fichiers retirés pendant cet appel. Dépôt après nettoyage : {1:N2} Gio ({2} octets). C: libre : {3:N2} Gio (variation {4:N2} Gio).' -f $n, ($total / 1GB), $total, ($libreApres / 1GB), (($libreApres - $libre) / 1GB)
}
```

[Résultat du retrait et taille vérifiée du dépôt](cloture-nettoyage-temoins-2026-11-28.md)
