Avancée : la suppression des huit ZIP intermédiaires a été vérifiée.
Blocage : aucun constat après le nettoyage.
Décision : clôturer le tri avec neuf ZIP conservés dans le périmètre des dix-sept.

# Nettoyage des archives de distribution

Le 28 novembre 2026, la vérification après exécution par l’utilisateur confirme l’absence des huit ZIP marqués `Supprimer` dans `zip-inventaire.csv`, sous `C:/wt/distcpu-l2-reprise/deliverables`.

- `Kit-T42-Snapdragon.zip`
- `WhisperTurbo-ARM64-diagnostic-20261118.zip`
- `WhisperTurbo-ARM64-diagnostic-OpenGL.zip`
- `WhisperTurbo-recette-ARM64-20261118.zip`
- `WhisperTurbo-Snapdragon-bootstrap-graphique.zip`
- `WhisperTurbo-Snapdragon-L4-pret-a-lancer.zip`
- `WhisperTurbo-T33-Dell-revise.zip`
- `WhisperTurbo-T33-PC-Intel-complet.zip`

Les neuf ZIP conservés, le ZIP P4 exact et les dix fichiers témoins directs, dont les six entrées uniques archivées, ont conservé leurs SHA-256. Les inventaires des 17 ZIP et des 169 entrées sont dans `C:/wt/ui-transcriber-impl/evidence/tri-zip-distribution-20261127`. Les empreintes de l’EXE final et de son lanceur correspondent aux valeurs attendues. [Validation Windows de l’EXE final](complement-validation-windows-ui-main-04eacaae-2026-11-27.md)

Les huit ZIP retirés représentaient 18,10 Gio de contenu. Le volume C affichait 384,93 Gio libres à la vérification.
