Avancée : onze anciens ZIP, 35 fichiers d’une extraction et 90 copies de DLL et modèles ont été retirés sur les 206,73 Gio logiques initiaux.
Blocage : la revue automatique de Codex a refusé les suppressions récursives des 22 caches et du dossier de temporaires avant exécution par l’agent.
Décision : le propriétaire a autorisé ces deux retraits ; les commandes et leur périmètre exact figurent ci-dessous.

# Stockage local de Whisper au 28 novembre 2026

Les trois suppressions effectuées par l’agent représentent **50,11 Gio logiques** (53 808 914 144 octets, 136 fichiers). Les deux retraits récursifs autorisés représentent **52,98 Gio logiques** supplémentaires. En les appliquant tous au relevé initial, le dossier atteindrait environ **103,63 Gio logiques**. Cette projection exclut les variations dues aux autres écritures. Après les suppressions de l’agent, les empreintes de l’EXE Windows, de ses vingt ressources et des deux modèles du dépôt ont été revérifiées ; le lanceur a résolu ses chemins en mode `--verifier`.

Le relevé initial compte **1 153 061 fichiers**, dont 7 345 chemins suivis par Git au début du relevé. Le parcours a ignoré 931 points de réanalyse Windows et n’a rencontré aucune erreur de lecture. Les tailles sont les longueurs logiques des fichiers. Plusieurs noms peuvent désigner le même contenu physique sur NTFS. L’espace libre sur C: au premier relevé était de 607,21 Gio.

| Emplacement | Fichiers | Gio logiques | Contenu |
|---|---:|---:|---|
| `local/wt/` | 852 239 | 136,13 | Copies des anciens espaces de travail, dont la recette Windows utilisée et des paquets de distribution |
| `target/` | 245 436 | 45,44 | Sorties et campagnes accumulées, dont les deux caches actifs (9,67 et 0,61 Gio) |
| `local/wb/` | 5 903 | 9,14 | Banc et références natives, archives de travail et preuves de qualification |
| `.git/` | 3 306 | 7,08 | Historique Git et objets des branches |
| `sound example/` | 18 580 | 6,05 | Audios sources et corpus |
| `models/` | 2 | 2,18 | Modèles Turbo et Parakeet vérifiés |
| `docs/` | 6 707 | 0,30 | Documentation courante et historique |
| `native/` | 18 661 | 0,28 | Configuration, références, correctifs et cache pour les builds natifs |
| `deliverables/` à la racine | 10 | 0,11 | Livrables locaux supplémentaires |
| `crates/` | 580 | 0,01 | Code des huit crates et tests |

## Ressources de développement et de distribution retrouvées

- La [référence de développement](reference-developpement-windows.md) donne le lanceur personnel utilisable, les vingt ressources vérifiées et les chemins effectifs CPU et GPU. La racine de cette recette porte le nom `recette-main-04eacaae` sous `local/wt/clippy-corrections-main-integration/target/parakeet-tests/ui-transcriber-impl/`.
- Les caches opérationnels sont `target/cargo-home-shared/` et `target/parakeet-tests/cargo-shared/`. Les 441 archives de registre nommées dans `Cargo.lock` ont chacune l’empreinte attendue dans le cache opérationnel. Les sources et paramètres de construction native sont sous `native/`, les fixtures PE sous `ci/fixtures/pe/`. Les racines `local/wb/native/`, `local/wb/preserved/` et `local/wb/native-qualif/` ont été retrouvées. [Garde et règles de rétention](../../AGENTS.md)
- Sous `local/wt/distcpu-l2-reprise/deliverables/`, le ZIP du témoin fonctionnel P4 est dans `distribution-duale-p4-20261121/`. Les deux éditions P7 ont leur ZIP et leur manifeste dans les sous-dossiers `cpu/` et `nvidia/` de `distribution-duale-p7-20261122/`. Les SHA-256 de P4 et des deux paires P7 ont été vérifiés. Le script MSIX CPU actuel exige le chemin exact, le ZIP et le manifeste CPU P7 d’origine. La reprise CPU sous `local/wt/whisper-dual-cpu-r1/deliverables/distribution-duale-p7-r1-20261122/cpu/` a une empreinte différente. [Script d’empaquetage](../../ci/package-msix-cpu.ps1) · [Origine des ZIP](raw/distribution-duale-p7-20261122/rapport-p7-20261122.md) · [Origine du MSIX CPU](bilan-prototype-msix-cpu-20261123.md)
- Les prototypes MSIX contrôlés par SHA-256 se trouvent sous `local/wt/whisper-msix-cpu-spike/target/parakeet-tests/`, dans `msix-cpu-prototype-20261122/package/` (2,04 Gio) et `msix-nvidia-prototype-20261123/package/` (3,11 Gio). Ils correspondent aux paquets de test P8 et P9. [Passation Store](reprise-publication-store-whisperturbo-20261123.md)

## Retrait autorisé des copies Cargo

Les 15 copies du cache de dépendances et les 7 copies de la cible de compilation totalisent **407 971 fichiers, 52 725 070 634 octets, soit 49,10 Gio logiques**. L’espace réellement libéré par ce retrait se mesurera après exécution. Le lot conserve les répertoires parents de chaque copie.

Le [rapport de rapatriement](plan-rapatriement.md) documente la comparaison SHA-256 des copies d’origine et la sauvegarde séparée des preuves. Le recompte des 22 caches retrouve exactement le total de fichiers et d’octets de ce rapport. Les 28 journaux L7 et leur relevé de ressources se trouvent toujours dans `local/wt/ui-transcriber-impl/evidence/ui-transcriber-l7-20261127/`. Les deux journaux de compilation de l’EXE validé se trouvent dans `local/wt/clippy-corrections-main-integration/evidence/ui-transcriber-recette-main-04eacaae/`. Ces preuves sont hors des caches retirés. Git enregistre un seul espace de travail. La vérification des cibles et de leurs parents a relevé zéro point de réanalyse, et aucun lien symbolique ni jonction du dépôt résolu vers ces cibles. Aucun processus de compilation ou worker utilisateur de ces chemins n’a été identifié.

### Commande PowerShell 7 pour le propriétaire

Exécuter le bloc dans PowerShell 7, avec les compilations et recettes arrêtées. La première colonne énumère les chemins exacts relatifs à `C:\dev\whisper`, la deuxième le nombre de fichiers et la troisième la taille en octets. Le bloc contrôle **toute la liste avant la première suppression**, refuse un lien ou une jonction dans les arbres examinés et affiche chaque retrait. En cas de différence avec le relevé, il s’arrête pour permettre la vérification du chemin signalé. Le premier essai du propriétaire s’est arrêté avant suppression sur le test du répertoire parent. Le test corrigé utilise le type .NET `DirectoryInfo`. Toute la partie de contrôle du bloc corrigé a été exécutée avec succès pour les 22 cibles.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $repo = (Resolve-Path -LiteralPath 'C:\dev\whisper').ProviderPath
    $archiveRoot = Join-Path $repo 'local\wt'
    $rows = @'
chemin,fichiers,octets
local/wt/cadrage-refacto-transcription-clippy/target/cargo-home-shared,22417,651903927
local/wt/cadrage-refacto-transcription-clippy/target/parakeet-tests/cargo-shared,5405,3912295141
local/wt/clippy-corrections-main-integration/target/cargo-home-shared,22433,652016587
local/wt/clippy-corrections-suivantes/target/cargo-home-shared,22417,651825324
local/wt/clippy-corrections-suivantes/target/parakeet-tests/cargo-shared,5403,3915293509
local/wt/clippy-frais-20261113/target/cargo-home-shared,22417,651901329
local/wt/clippy-priorites/target/cargo-home-shared,22417,651901329
local/wt/clippy-priorites/target/parakeet-tests/cargo-shared,6786,5446545732
local/wt/clippy-structure-parakeet-sessions/target/cargo-home-shared,22417,651825324
local/wt/cpu-distribution-design-plan/target/cargo-home-shared,22417,651920410
local/wt/cs/target/cargo-home-shared,22417,651825324
local/wt/distcpu/target/cargo-home-shared,22417,651920410
local/wt/distcpu-l2-reprise/target/cargo-home-shared,22433,651992348
local/wt/distcpu-l2-reprise/target/parakeet-tests/cargo-shared,8347,6342165877
local/wt/reduc-adapters-tests/target/cargo-home-shared,44834,1303650648
local/wt/reduc-adapters-tests/target/parakeet-tests/cargo-shared,4537,4973407149
local/wt/refacto-reprise-import/target/cargo-home-shared,22417,651901329
local/wt/refacto-reprise-import/target/parakeet-tests/cargo-shared,5405,3913921654
local/wt/ui-transcriber-impl/target/cargo-home-shared,22433,652045259
local/wt/ui-transcriber-impl/target/parakeet-tests/cargo-shared,13336,13791017500
local/wt/whisper-dual-cpu-r1/target/cargo-home-shared,22433,651897262
local/wt/whisper-msix-cpu-spike/target/cargo-home-shared,22433,651897262
'@ | ConvertFrom-Csv
    if ($rows.Count -ne 22) { throw 'Liste de caches incomplète.' }
    $targets = foreach ($row in $rows) {
        if ($row.chemin -notmatch '^local/wt/[a-z0-9-]+/target/(cargo-home-shared|parakeet-tests/cargo-shared)$') {
            throw "Chemin inattendu : $($row.chemin)"
        }
        $path = (Resolve-Path -LiteralPath (Join-Path $repo $row.chemin)).ProviderPath
        if (!$path.StartsWith($archiveRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
            throw "Hors des archives : $path"
        }
        $dir = Get-Item -LiteralPath $path -Force
        while ($true) {
            if ($dir -isnot [IO.DirectoryInfo] -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "Dossier ou parent inattendu : $dir"
            }
            if ($dir.FullName -eq $repo) { break }
            $dir = $dir.Parent
            if (!$dir) { throw "Racine introuvable : $path" }
        }
        [long]$count = 0
        [long]$bytes = 0
        Get-ChildItem -LiteralPath $path -Recurse -Force | ForEach-Object {
            if ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Lien : $($_.FullName)" }
            if (!$_.PSIsContainer) { $count++; $bytes += $_.Length }
        }
        if ($count -ne [long]$row.fichiers -or $bytes -ne [long]$row.octets) {
            throw "Contenu différent du relevé : $path ($count fichiers, $bytes octets)"
        }
        $path
    }
    $freeBefore = (Get-PSDrive C).Free
    foreach ($path in $targets) {
        Remove-Item -LiteralPath $path -Recurse -Force
        if (Test-Path -LiteralPath $path) { throw "Suppression incomplète : $path" }
        Write-Host "Retiré : $path"
    }
    $freeAfter = (Get-PSDrive C).Free
    'C: libre {0:N2} Gio ; variation {1:N2} Gio' -f ($freeAfter / 1GB), (($freeAfter - $freeBefore) / 1GB)
}
```

## Suppressions effectuées le 28 novembre

| Fichiers retirés | Contrôles et gain observé sur C: |
|---|---|
| Les deux `Whisper-CPU-Windows-x64.zip` de `target/remise-cpu-sans-cuda-20261102/` et `target/remise-cpu-actualisee-20261102/` | Empreintes vérifiées avant retrait et absence vérifiée après. Leurs deux rapports `verification/archive.json` ont été conservés. Espace libre en hausse de 4,65 Gio pendant l’opération. |
| Les neuf ZIP ci-dessous et les 35 fichiers sous `local/wt/distcpu-l2-reprise/target/p5gtx-20261121/package/` | Les neuf empreintes correspondaient à l’inventaire du tri précédent. Chaque fichier de l’extraction P5 a été comparé au contenu décompressé du ZIP P4, puis à son manifeste avant retrait. Absence des 44 chemins vérifiée, espace libre en hausse de 20,35 Gio pendant l’opération. Le profil P5 voisin, ses journaux et les six entrées uniques archivées séparément ont été conservés. |
| Les 90 copies détaillées ci-dessous dans les recettes antérieures | 82 DLL et huit fichiers de modèles identiques par SHA-256 aux références conservées. Les 90 fichiers avaient chacun un seul lien NTFS. Leur absence a été vérifiée. Espace libre en hausse de 25,12 Gio pendant l’opération. Les anciennes recettes concernées demandent de rétablir ces ressources pour rejouer leurs binaires. |

Sous `local/wt/distcpu-l2-reprise/deliverables/`, les neuf archives retirées sont :

- `QDC-T42-Snapdragon.zip`
- `QDC-Whisper-Snapdragon-complet.zip`
- `WhisperTurbo-candidat-public-B7-tg7-modele.zip`
- `WhisperTurbo-candidat-public-B7-tg7.zip`
- `WhisperTurbo-L4-Final-B7-tg7-rev2.zip`
- `WhisperTurbo-L4-Final-B7-tg7.zip`
- `WhisperTurbo-P5-Dell-20261121.zip`
- `WhisperTurbo-Snapdragon-Store-ARM64.zip`
- `WhisperTurbo-T33-Dell-SHA256.zip`

La décision du propriétaire dans cette session remplace la mention historique « Conserver » pour ces neuf ZIP. Les inventaires historiques décrivent toujours les décisions datées à leur origine. [Tri précédent](complement-nettoyage-zip-distribution-2026-11-28.md)

<details>
<summary>Chemins des 90 copies retirées sous local/wt/distcpu-l2-reprise/</summary>

| Dossier | Fichiers retirés |
|---|---|
| `target/parakeet-tests/cpu-distribution-x64-20261115/arm64-remise-preflight-20261118/local/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/boot-dell-249fd0/profil-essai/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/boot-dell-249fd0/test é & (50%)` | `ggml-large-v3-turbo.bin` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/bootstrap-recette-7ab533a9d1904a46924ea1580135b866/profil/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/diagnostic-arm64-fixture-20261118/paquet/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/obs-auto-l4/profil-complet/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/recette-cpu-fix/LocalAppData/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/recette-l3-20261117/t32-copy/app` | `cublas64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/recette-l3-20261117/t33-profile/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/recette-t32-cpu-fix-20261117/copy/app` | `cublas64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/recette-t32-message-fix-20261117/copie/app` | `cublas64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/T33-verif-bb3fd3/profil-essai/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/T33-verif-bb3fd3/test é & (50%)` | `ggml-large-v3-turbo.bin` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-candidate/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-cpu-fix/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-gpu-fix/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-gui/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-gui-arm64/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-l3-candidate/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `target/parakeet-tests/cpu-distribution-x64-20261115/turbo-package-message-fix/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `deliverables/L4-final/L4-70098fe0eb484cfcbe8bfde196ebdf2d/profil/WhisperTurbo/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `deliverables/L4-final/L4-70098fe0eb484cfcbe8bfde196ebdf2d/profil/WhisperTurbo/models` | `ggml-large-v3-turbo.bin` |
| `deliverables/L4-final/modele` | `ggml-large-v3-turbo.bin` |
| `deliverables/L4-final/paquet/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `deliverables/parakeet-faisabilite/076a63c097ca49d881fd1534b093c685/profil/Whisper/models` | `parakeet-tdt-0.6b-v3.q8_0.gguf` |
| `deliverables/parakeet-faisabilite/076a63c097ca49d881fd1534b093c685/profil/Whisper/native/cpu` | `ggml-base.dll`, `ggml-cpu.dll`, `ggml.dll`, `nemo_speech_asr.dll`, `nemo_speech_asr_c.dll` |
| `deliverables/parakeet-faisabilite/assets/models` | `parakeet-tdt-0.6b-v3.q8_0.gguf` |
| `deliverables/parakeet-faisabilite/assets/native/cpu` | `ggml-base.dll`, `ggml-cpu.dll`, `ggml.dll`, `nemo_speech_asr.dll`, `nemo_speech_asr_c.dll` |
| `deliverables/parakeet-faisabilite/assets/native/gpu` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll`, `ggml-base.dll`, `ggml-cpu.dll`, `ggml-cuda.dll`, `ggml.dll`, `nemo_speech_asr.dll`, `nemo_speech_asr_c.dll` |
| `deliverables/recette-arm64-20261118/modele` | `ggml-large-v3-turbo.bin` |
| `deliverables/recette-arm64-20261118/paquet/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |
| `deliverables/recette-arm64-diagnostic-20261118/modele` | `ggml-large-v3-turbo.bin` |
| `deliverables/recette-arm64-diagnostic-20261118/paquet/app` | `cublas64_12.dll`, `cublasLt64_12.dll`, `cudart64_12.dll` |

</details>

## Archive des temporaires UI

Le propriétaire a autorisé le retrait de `local/wt/ui-transcriber-impl/evidence/ui-temp-archive-20261128/fichiers/`, y compris les 30 090 WAV de test. Le contenu a été comparé à `inventaire.tsv` (231 920 chemins et 4 162 729 752 octets, sans écart de taille, chemin manquant, fichier supplémentaire ni point de réanalyse). L’empreinte du manifeste correspond au résumé d’origine. Les audios sources du dépôt, la recette Windows, le manifeste, le résumé et les diagnostics séparés restent hors de ce retrait. L’abandon de ces temporaires remplace la [décision d’archivage précédente](complement-nettoyage-temporaires-ui-2026-11-28.md).

### Commande PowerShell 7 pour les temporaires UI

La revue automatique de Codex a refusé la suppression récursive avant exécution. Le bloc ci-dessous recontrôle la racine et le contenu du manifeste avant de supprimer le seul dossier `fichiers`. Toute sa partie en lecture seule a été exécutée avec succès sur les 231 920 fichiers. Les liens physiques et les autres activités sur le volume influent sur l’espace effectivement récupéré.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $repo = (Resolve-Path -LiteralPath 'C:\dev\whisper').ProviderPath
    $archive = Join-Path $repo 'local\wt\ui-transcriber-impl\evidence\ui-temp-archive-20261128'
    $path = (Resolve-Path -LiteralPath (Join-Path $archive 'fichiers')).ProviderPath
    if ($path -ne 'C:\dev\whisper\local\wt\ui-transcriber-impl\evidence\ui-temp-archive-20261128\fichiers') {
        throw "Racine inattendue : $path"
    }
    $dir = Get-Item -LiteralPath $path -Force
    while ($true) {
        if ($dir -isnot [IO.DirectoryInfo] -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw $dir.FullName }
        if ($dir.FullName -eq $repo) { break }
        $dir = $dir.Parent
        if (!$dir) { throw "Racine introuvable : $path" }
    }
    $manifest = Join-Path $archive 'inventaire.tsv'
    if ((Get-FileHash -LiteralPath $manifest).Hash -ne 'E29924BB75DE8E31E14182C617B5881E2F98434D7377B0CD35C4DA2615B0EAF3') {
        throw 'Le manifeste des temporaires a changé.'
    }
    $expected = [Collections.Generic.Dictionary[string,long]]::new([StringComparer]::OrdinalIgnoreCase)
    Import-Csv -LiteralPath $manifest -Delimiter "`t" | ForEach-Object { $expected.Add($_.Chemin, [long]$_.Octets) }
    if ($expected.Count -ne 231920) { throw 'Manifeste incomplet.' }
    Get-ChildItem -LiteralPath $path -Recurse -Force | ForEach-Object {
        if ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Lien : $($_.FullName)" }
        if (!$_.PSIsContainer) {
            $rel = [IO.Path]::GetRelativePath($path, $_.FullName)
            if (!$expected.ContainsKey($rel) -or $expected[$rel] -ne $_.Length) { throw "Fichier inattendu : $rel" }
            $null = $expected.Remove($rel)
        }
    }
    if ($expected.Count) { throw "Fichiers manquants : $($expected.Count)" }
    $freeBefore = (Get-PSDrive C).Free
    Remove-Item -LiteralPath $path -Recurse -Force
    if (Test-Path -LiteralPath $path) { throw "Suppression incomplète : $path" }
    $freeAfter = (Get-PSDrive C).Free
    'C: libre {0:N2} Gio ; variation {1:N2} Gio' -f ($freeAfter / 1GB), (($freeAfter - $freeBefore) / 1GB)
}
```

Une purge globale de `local/` ou de `target/` atteindrait des ressources de la recette Windows, des témoins de distribution et les caches de travail actifs.
