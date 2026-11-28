Avancée : les trois liens physiques du profil historique P3 ont été vérifiés.
Blocage : aucun signalé sur cette opération.
Décision : conserver les chemins historiques et les références NTFS relevées ci-dessous.

# Déduplication du profil historique p3-workers

Le 27 novembre 2026, l’utilisateur a remplacé trois copies indépendantes sous `C:/dev/whisper/target/parakeet-tests/refacto-parakeet-live/p3-workers/localappdata/Whisper` par des liens physiques NTFS.

| Chemin dans le profil historique | Référence sous C:/dev/whisper | Identité NTFS vérifiée |
|---|---|---|
| `models/ggml-large-v3-turbo.bin` | `models/ggml-large-v3-turbo.bin` | `0x000000000000000000280000000104a3` |
| `models/parakeet-tdt-0.6b-v3.q8_0.gguf` | `models/parakeet-tdt-0.6b-v3.q8_0.gguf` | `0x0000000000000000002200000051bc80` |
| `native/gpu/cublasLt64_12.dll` | `target/parakeet-tests/r11/previous-test-package-20261020/native/gpu/cublasLt64_12.dll` | `0x000000000000000000b3000000465693` |

Les cinq lanceurs historiques ont réussi leur contrôle `--check` avant et après l’opération, selon le terminal communiqué par l’utilisateur. Ce contrôle vérifie la présence des ressources. Les SHA-256 des trois ressources, de l’EXE final et de son lanceur correspondent aux valeurs attendues. Les identités des ressources de la recette finale sont distinctes de celles des trois nouveaux liens. Aucun fichier temporaire ou original de réserve créé par le script ne subsiste dans le profil.

Les trois allocations indépendantes retirées représentaient 2,80 Gio de contenu. Le volume C affichait 367,53 Gio libres à la vérification. [Validation Windows de l’EXE final](complement-validation-windows-ui-main-04eacaae-2026-11-27.md)
