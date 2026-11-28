Avancée : le dépôt est passé de 206,73 à 103,63 Gio logiques ; 640 027 fichiers ont été retirés.
Blocage : aucun sur les suppressions autorisées. Les anciens bancs encore référencés demandent un arbitrage avant retrait.
Décision : conserver les ensembles de développement et de validation identifiés ci-dessous.

# Stockage de Whisper après le nettoyage du 28 novembre 2026

| Mesure | Avant | Après |
|---|---:|---:|
| Taille logique | 206,73 Gio | **103,63 Gio** |
| Fichiers ordinaires | 1 153 061 | **513 052** |
| Espace libre du volume C: lors des relevés | 607,21 Gio | environ 710,55 Gio |

Les parcours ont examiné le dépôt entier, `.git/` compris, sans suivre les 931 points de réanalyse Windows. Les suppressions contrôlées totalisent **110 696 714 530 octets logiques**. Le recomptage a précédé le dernier commit documentaire, qui ajoute quelques objets Git. Les autres écritures du poste et les liens physiques NTFS expliquent que les variations de taille du dossier et d’espace libre du volume puissent différer.

| Retrait vérifié | Fichiers | Gio logiques |
|---|---:|---:|
| Copies Cargo des anciens espaces de travail | 407 971 | 49,10 |
| Ancienne archive de temporaires UI, dont 30 090 WAV | 231 920 | 3,88 |
| Anciens ZIP de remise CPU, Dell et Snapdragon | 11 | 23,47 |
| Extraction P5 déjà contenue dans le ZIP P4 | 35 | 1,52 |
| Copies de DLL et de modèles dans cinq recettes anciennes | 90 | 25,12 |

## Ce qui occupe encore le dépôt

| Emplacement | Gio logiques | Rôle |
|---|---:|---|
| `local/wt/` | 37,68 | Les copies des anciens lots hébergent encore les paquets P4/P7, les prototypes MSIX, la dernière recette Windows et d’autres états historiques. |
| `target/` | 40,80 | Inclut 9,67 Gio pour la cible Cargo active et 0,61 Gio pour les dépendances actives. Les lots `parakeet-unified` (8,48 Gio) et `refacto-parakeet-live` (3,73 Gio) mélangent vestiges de campagne et éléments de recette. Des tests natifs référencent explicitement `refacto-parakeet-live/p3-workers`. [Références des tests](../../ci/tests-baseline.txt) |
| `local/wb/` | 9,14 | Dont 7,50 Gio sous `native-qualif/` pour les qualifications natives. |
| `.git/` | 7,08 | Objets et historique des branches. |
| `sound example/` | 6,05 | Sources audio et corpus, dont VoxPopuli. |
| `models/` | 2,18 | Les deux modèles de développement. |
| `docs/`, `native/`, `deliverables/`, `crates/` | 0,70 au total | Documentation, cache et configurations natives, livrables racine et sources Rust. |

## Ressources de développement et de distribution retrouvées

- La [référence de développement](reference-developpement-windows.md) donne le lanceur personnel utilisable, les vingt ressources vérifiées et les chemins effectifs CPU et GPU. La racine de cette recette porte le nom `recette-main-04eacaae` sous `local/wt/clippy-corrections-main-integration/target/parakeet-tests/ui-transcriber-impl/`.
- Les caches opérationnels sont `target/cargo-home-shared/` et `target/parakeet-tests/cargo-shared/`. Les 441 archives de registre nommées dans `Cargo.lock` ont chacune l’empreinte attendue dans le cache opérationnel. Les sources et paramètres de construction native sont sous `native/`, les fixtures PE sous `ci/fixtures/pe/`. Les racines `local/wb/native/`, `local/wb/preserved/` et `local/wb/native-qualif/` ont été retrouvées. [Garde et règles de rétention](../../AGENTS.md)
- Sous `local/wt/distcpu-l2-reprise/deliverables/`, le ZIP du témoin fonctionnel P4 est dans `distribution-duale-p4-20261121/`. Les deux éditions P7 ont leur ZIP et leur manifeste dans les sous-dossiers `cpu/` et `nvidia/` de `distribution-duale-p7-20261122/`. Les SHA-256 de P4 et des deux paires P7 ont été vérifiés. Le script MSIX CPU actuel exige le chemin exact, le ZIP et le manifeste CPU P7 d’origine. La reprise CPU sous `local/wt/whisper-dual-cpu-r1/deliverables/distribution-duale-p7-r1-20261122/cpu/` a une empreinte différente. [Script d’empaquetage](../../ci/package-msix-cpu.ps1) · [Origine des ZIP](raw/distribution-duale-p7-20261122/rapport-p7-20261122.md) · [Origine du MSIX CPU](bilan-prototype-msix-cpu-20261123.md)
- Les prototypes MSIX contrôlés par SHA-256 se trouvent sous `local/wt/whisper-msix-cpu-spike/target/parakeet-tests/`, dans `msix-cpu-prototype-20261122/package/` (2,04 Gio) et `msix-nvidia-prototype-20261123/package/` (3,11 Gio). Ils correspondent aux paquets de test P8 et P9. [Passation Store](reprise-publication-store-whisperturbo-20261123.md)

## Caches Cargo et temporaires retirés par le propriétaire

La revue automatique de Codex avait refusé la suppression récursive de ces chemins. Le propriétaire a utilisé PowerShell. Le premier essai sur les caches s’est arrêté avant suppression lors du contrôle d’un parent. Après correction du test `DirectoryInfo`, les 22 cibles ont passé le précontrôle. À la clôture, chacune a été vérifiée absente et les deux caches actifs du dépôt ont été retrouvés. Les 441 archives de registre de `Cargo.lock` avaient été vérifiées par SHA-256 dans le cache actif. Les archives de preuve L7 (28 journaux et leur relevé de ressources) et les deux journaux de la recette de main sont à part sous les dossiers `evidence/` des lots rapatriés. [Contrôles du rapatriement](plan-rapatriement.md)

<details>
<summary>Les 22 chemins retirés, relatifs à C:/dev/whisper</summary>

| Chemin | Fichiers | Octets logiques |
|---|---:|---:|
| `local/wt/cadrage-refacto-transcription-clippy/target/cargo-home-shared` | 22 417 | 651 903 927 |
| `local/wt/cadrage-refacto-transcription-clippy/target/parakeet-tests/cargo-shared` | 5 405 | 3 912 295 141 |
| `local/wt/clippy-corrections-main-integration/target/cargo-home-shared` | 22 433 | 652 016 587 |
| `local/wt/clippy-corrections-suivantes/target/cargo-home-shared` | 22 417 | 651 825 324 |
| `local/wt/clippy-corrections-suivantes/target/parakeet-tests/cargo-shared` | 5 403 | 3 915 293 509 |
| `local/wt/clippy-frais-20261113/target/cargo-home-shared` | 22 417 | 651 901 329 |
| `local/wt/clippy-priorites/target/cargo-home-shared` | 22 417 | 651 901 329 |
| `local/wt/clippy-priorites/target/parakeet-tests/cargo-shared` | 6 786 | 5 446 545 732 |
| `local/wt/clippy-structure-parakeet-sessions/target/cargo-home-shared` | 22 417 | 651 825 324 |
| `local/wt/cpu-distribution-design-plan/target/cargo-home-shared` | 22 417 | 651 920 410 |
| `local/wt/cs/target/cargo-home-shared` | 22 417 | 651 825 324 |
| `local/wt/distcpu/target/cargo-home-shared` | 22 417 | 651 920 410 |
| `local/wt/distcpu-l2-reprise/target/cargo-home-shared` | 22 433 | 651 992 348 |
| `local/wt/distcpu-l2-reprise/target/parakeet-tests/cargo-shared` | 8 347 | 6 342 165 877 |
| `local/wt/reduc-adapters-tests/target/cargo-home-shared` | 44 834 | 1 303 650 648 |
| `local/wt/reduc-adapters-tests/target/parakeet-tests/cargo-shared` | 4 537 | 4 973 407 149 |
| `local/wt/refacto-reprise-import/target/cargo-home-shared` | 22 417 | 651 901 329 |
| `local/wt/refacto-reprise-import/target/parakeet-tests/cargo-shared` | 5 405 | 3 913 921 654 |
| `local/wt/ui-transcriber-impl/target/cargo-home-shared` | 22 433 | 652 045 259 |
| `local/wt/ui-transcriber-impl/target/parakeet-tests/cargo-shared` | 13 336 | 13 791 017 500 |
| `local/wt/whisper-dual-cpu-r1/target/cargo-home-shared` | 22 433 | 651 897 262 |
| `local/wt/whisper-msix-cpu-spike/target/cargo-home-shared` | 22 433 | 651 897 262 |

</details>

Le répertoire `local/wt/ui-transcriber-impl/evidence/ui-temp-archive-20261128/fichiers/` a été vérifié absent. Avant retrait, ses 231 920 fichiers concordaient en chemins et en tailles avec `inventaire.tsv`, sans entrée supplémentaire ni point de réanalyse. Le résumé et le manifeste sont toujours présents. Le SHA-256 du manifeste a été revérifié après retrait. Cette décision abandonne les anciens temporaires de test. Les audios sources du projet et la recette Windows sont conservés. [Décision d’archivage précédente](complement-nettoyage-temporaires-ui-2026-11-28.md)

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

**Contrôle après nettoyage.** L’EXE Windows et les vingt ressources de sa recette correspondent aux empreintes attendues. Le lanceur a été contrôlé en mode `--verifier`. Les DLL natives n’ont pas été reconstruites ; la dernière validation dans la fenêtre reste celle du 27 novembre. [Référence de développement Windows](reference-developpement-windows.md)

[Nettoyage complémentaire des anciens builds et recettes CPU/NVIDIA](nettoyage-builds-recettes-2026-11-28.md)

[Retrait autorisé des derniers témoins historiques et commande de mesure](nettoyage-temoins-cpu-nvidia-2026-11-28.md)
