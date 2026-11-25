Avancée : le build gardé et la recette Windows du harness ont été validés par la revue indépendante.
Blocage : aucun pour la faisabilité du dépôt ciblé. La recette dans Whisper relève du lot produit.
Décision : fermer DR-02 au stade du design et conserver les critères de recette AC-02.

# Complément au design de l’interface et des traitements audio

Ce complément actualise le statut de DR-02, RISK-T02 et DEC-T03 du [design successeur](design-interface-traitements-ui-2026-11-25-revision2.md). Les échecs Cargo relatés dans ce design décrivent les premières tentatives. DR-09 reste fermé, avec la carte Import entière comme cible.

- Build du harness via `ci/guard-level1.ps1`, profil autonome offline/locked, sortie 0. EXE testé : `ui-drop-harness.exe`, SHA-256 `59E3FF54EDCD2B510BD54D91FEE12C5758E97125AA9A048E7A6582C3D9F9460D`.
- Essai Windows par l’utilisateur : acceptation unique dans les zones de la carte, rejet hors carte sans modifier la sélection, comportement correct après redimensionnement et aux échelles essayées jusqu’à 175 %. La capture à 175 % montre `Accepted: 5`, `Rejected: 5` et `hit=false` après un dépôt extérieur.
- Deux cycles PowerShell ont produit `RegisterDragDrop succeeded`, `RevokeDragDrop succeeded` sur le même HWND dans chaque cycle, puis `OleUninitialize balanced`. HWND : `0x88277A` et `0x2B069E`.
- Revue indépendante du harness : **CLEAN**, avec R-DROP-01 fermé et V-DROP-01 validé.

DEC-T03 peut utiliser l’approche OLE testée : convertir le point écran vers le client, l’associer à la géométrie égale à la carte affichée et statuer au relâchement. Le plan produit doit traiter le routage unique des événements, la négociation de l’effet OLE, le cycle de vie du HWND et les restrictions de dépendances et d’unsafe. Le harness démontre la faisabilité. La recette Whisper doit vérifier WAV et MP3, les dépôts sur les commandes sans action secondaire, le rejet extérieur, les variations de taille et de DPI et la fermeture/réouverture dans la fenêtre intégrée.

Périmètre de ce complément : le design et ses preuves. Les autorisations d’implémentation produit se vérifient pour chaque lot.
