Avancée : 649 fichiers retirés de `target/` et `local/wt/`, pour 16,48 Gio. Le dépôt mesure désormais 87,16 Gio.
Blocage : aucun pour le périmètre autorisé.
Décision : conserver les bancs CPU et NVIDIA utilisés par les tests, les entrées de distribution et la dernière recette Windows validée.

# Nettoyage des anciens builds et recettes du 28 novembre 2026

| Emplacement | Avant | Après | Fichiers retirés |
|---|---:|---:|---:|
| `target/` | 40,80 Gio | 35,72 Gio | 204 |
| `local/wt/` | 37,68 Gio | 26,28 Gio | 445 |
| Dépôt entier | 103,63 Gio | **87,16 Gio** | **649** |

L’autorisation du propriétaire couvre les 649 chemins de la [liste des fichiers retirés](chemins-nettoyage-builds-recettes-2026-11-28.tsv). Le total exact est de 17 690 773 009 octets logiques. Le volume C: a gagné 16,48 Gio pendant la suppression et affichait 726,36 Gio libres juste après. Le recomptage du dépôt, effectué sans suivre les 931 points de réanalyse, a relevé 512 409 fichiers ordinaires avant le commit documentaire.

## Fichiers retirés et conséquences

| Origine | Retrait | Gio logiques |
|---|---|---:|
| Candidats P3, profils de travail P3 et profil d’essai P5 sous `local/wt/distcpu-l2-reprise/target/` | 324 copies de binaires. Chaque fichier a son équivalent exact dans le ZIP P4 conservé ou dans le jeu de référence N2. Les réglages et journaux propres aux profils P5 restent disponibles. | 6,63 |
| Huit anciennes exécutions GPU sous `target/n2-native/runs/` | 144 copies de binaires de leurs profils isolés. La référence native de staging et les résultats d’exécution sont conservés. | 1,41 |
| `target/parakeet-tests/parakeet-unified/lot-04/native-attempts/` | 32 copies exactes de trois WAV maîtres. Le répertoire `lot-04/fixtures/` conserve les fichiers anglais de 40 minutes, français de 35 minutes et de rotation physique. | 3,08 |
| Anciens dossiers de journaux et de compilation | 118 journaux identiques à des fichiers conservés ou à des entrées d’archives. La dernière colonne de la liste indique où lire chaque contenu. | 1,67 |
| Six dossiers `release-local-*` sous `target/parakeet-tests/refacto-parakeet-live/` et trois PDB sous `target/debug/` | 18 EXE, six lanceurs et trois fichiers de symboles. Ces six anciennes remises ne peuvent plus être lancées en place. | 0,59 |
| `local/wt/distcpu-l2-reprise/deliverables/parakeet-faisabilite/` | Quatre ZIP historiques de faisabilité CPU, Z790, Dell et Snapdragon. Leurs distributions à l’identique ont été abandonnées. Les scripts et le ZIP de résultat F4 Snapdragon sont conservés ; l’empreinte du retour F4 correspond au bilan d’origine. [Essai F4](bilan-parakeet-snapdragon-x2-f4.md) | 3,10 |

## Ce qui reste nécessaire

- **Développement hors ligne.** La cible active est `target/parakeet-tests/cargo-shared/`. Les 441 archives de dépendances du registre dans `target/cargo-home-shared/` correspondent aux sommes de contrôle de `Cargo.lock`.
- **Tests natifs CPU et NVIDIA.** La racine `target/n2-native/qualification-gpu/inputs/personal-runtime/` conserve ses 21 ressources conformes au catalogue. Sous `target/parakeet-tests/refacto-parakeet-live/p3-workers/localappdata/Whisper/`, les deux workers Parakeet, leurs quatorze DLL et les deux modèles ont été contrôlés avant et après retrait. Les deux DLL CUDA du profil témoin `scratch/install-p3-final-20261120` correspondent toujours à la référence. [Catalogue natif](../../native/runtime-pins/reference.json) · [Tests référençant p3-workers](../../crates/whisper-adapters/src/worker_ipc/tests/unified_restart_and_pages.rs)
- **Tests audio.** Certains résultats occupent encore beaucoup de place. Dans le cas de rotation, le WAV maître fait 1 073 901 868 octets et le premier `source.wav` publié en fait 1 073 741 868. Le nettoyage conserve cette sortie distincte ainsi que les sources et les annotations des essais. [Test de rotation](../../crates/whisper-adapters/tests/parakeet_unified_native.rs)
- **Recette Windows et distribution.** Le desktop personnel issu de `04eacaae` et ses vingt ressources ont gardé leurs empreintes. Le lanceur a résolu ses chemins en mode `--verifier`. Le ZIP P4, les deux ZIP P7 et les deux prototypes MSIX CPU/NVIDIA ont été contrôlés. Le script MSIX CPU exige le chemin et l’empreinte exacts du ZIP P7 CPU. [Référence de développement](reference-developpement-windows.md) · [Assemblage MSIX CPU](../../ci/package-msix-cpu.ps1)

**Vérification après retrait.** Les 649 chemins sont absents. Pour les 618 copies, le contenu de chaque référence conservée a été relu, y compris les entrées compressées des ZIP, et comparé aux empreintes vérifiées avant suppression. Les 31 autres fichiers correspondent aux anciennes versions explicitement abandonnées. Aucun code source, modèle de développement ou binaire de la recette de référence n’a été modifié. Aucune compilation, inférence CPU/GPU ni recette graphique n’a été exécutée dans ce lot.
