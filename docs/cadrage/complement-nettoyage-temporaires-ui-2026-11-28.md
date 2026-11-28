Avancée : le dossier des temporaires UI a été supprimé par l’utilisateur après vérification de la copie.
Blocage : aucun écart relevé lors du contrôle de l’archive.
Décision : clôturer le nettoyage du seul dossier temporaire UI.

# Archivage et nettoyage des temporaires UI

Le 28 novembre 2026, l’utilisateur a supprimé `C:/wt/ui-transcriber-impl/target/parakeet-tests/ui-transcriber-impl/temp`. Son absence a été confirmée. Le script a vérifié les 231 920 fichiers côté source et archive avant la suppression.

L’archive locale `C:/wt/ui-transcriber-impl/evidence/ui-temp-archive-20261128` conserve les 231 920 chemins, dont 30 090 WAV. Le manifeste conserve les dates d’origine et les SHA-256. Après suppression, les identités NTFS des chemins archivés et les empreintes des 25 556 fichiers physiques qui les représentent ont été vérifiées. L’archive utilise 206 364 liens physiques. Les groupes nombreux utilisent 149 copies supplémentaires pour respecter la limite de liens par fichier. Le contenu logique total était de 3,88 Gio et le contenu dédupliqué représente 1,14 Gio, hors métadonnées.

Les empreintes de l’EXE final et de son lanceur correspondent aux valeurs de la recette validée. Le terminal de suppression affichait 387,21 Gio libres sur C et la vérification a relevé 387,20 Gio. [Validation Windows de l’EXE final](complement-validation-windows-ui-main-04eacaae-2026-11-27.md)
