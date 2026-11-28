Avancée : le dépôt mesure 68,29 Gio après suppression des 125 062 fichiers autorisés.
Blocage : aucun. Le contrôle après retrait a retrouvé zéro chemin de l’inventaire.
Décision : le ZIP P4, la reprise P7-R1, les binaires du profil installé P3 et les sorties historiques désignées ont été retirés. P7 CPU et NVIDIA, les deux MSIX et les bancs actifs sont conservés.

# Taille du dépôt après nettoyage

La commande exécutée par le propriétaire sous PowerShell 7.7.0 a mesuré 73 323 237 704 octets dans le dépôt et 743,95 Gio libres sur C:. Les fichiers retirés représentaient 18,87 Gio logiques. L’espace libre sur le volume a augmenté de 18,96 Gio pendant l’opération. [Périmètre et inventaire du retrait](nettoyage-temoins-cpu-nvidia-2026-11-28.md)

| Emplacement | Taille logique après retrait |
|---|---:|
| `target/` | 26,52 Gio |
| `local/wt/` | 16,61 Gio |
| Autres chemins du dépôt, Git compris | 25,15 Gio |
| **Dépôt entier** | **68,29 Gio** |

Le recomptage indépendant avant rédaction a relevé 73 323 237 745 octets, sans suivre les 931 points de réanalyse. Les valeurs du tableau sont arrondies séparément.

Les SHA-256 de 64 fichiers conservés correspondent aux références attendues : le desktop Windows et ses vingt ressources, les 21 fichiers du banc N2, les 18 ressources Parakeet du banc `p3-workers`, les deux ZIP P7 et les deux MSIX. Les 41 relevés Git servant de référence aux doublons retirés sont présents. Le contrôle a porté sur les fichiers. Aucune transcription CPU ou NVIDIA n’a été relancée. [Référence de développement Windows](reference-developpement-windows.md)
