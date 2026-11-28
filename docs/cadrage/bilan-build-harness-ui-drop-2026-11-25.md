Avancée : l’exception temporaire a permis à Cargo de mettre à jour le lock local et d’atteindre la compilation du harness.
Blocage : compilation échouée (`E0433`, `E0277`) dans l’implémentation OLE ; aucun EXE ni essai Windows.
Décision : l’unique build autorisé est consommé ; pas de correction ni de retry sans nouvelle décision.

# Bilan — compilation du harness UI Drop

**Date :** 25 novembre 2026
**Worktree :** `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`
**Base :** [bilan d’alignement précédent](bilan-tentative-alignement-lock-ui-drop-2026-11-25.md), commit `2cbeb495`.
**Autorité :** l’utilisateur a autorisé une invocation `cargo build --offline` sans `--locked`, limitée au harness autonome, avec mise à jour de son lock, suivie d’un essai Windows uniquement si le build réussissait. Budget maximal annoncé : 30 minutes.

## Résultat

- Le manifeste autonome active `accesskit` comme `crates/whisper-desktop/Cargo.toml`. Cargo a accepté le lock aligné et a commencé à compiler les dépendances et `ui-drop-harness`.
- Une seule commande a été lancée via la garde avec son option temporaire exacte : `ci/guard-level1.ps1 -UiDropOneShotLockUpdate -LotRoot target/parakeet-tests/ui-transcriber-impl -CargoArgsJson '["build","--offline","--manifest-path","spikes/ui-drop-harness/Cargo.toml","-p","ui-drop-harness"]'`.
- Échec Cargo 101, avant production de l’EXE. Le macro `#[implement(IDropTarget)]` ne résout pas `windows_core` comme crate direct (`E0433`) et `ImportDropTarget_Impl` ne satisfait pas `IUnknownImpl` (`E0277`). [Log](../../target/parakeet-tests/ui-transcriber-impl/scratch/20261125T143348957-8431c3e14eb14bb19a1fb3f370f5dbac/cargo-command.stderr.log).
- Aucun lancement du harness ni essai Windows ; dépôt, rejet hors carte, DPI, redimensionnement, fermeture/réouverture : **NON EXÉCUTÉS**.
- Le SHA-256 du `Cargo.lock` racine reste `BC486A8C84803F45A85268910219D8B235E1E3974846345BAA0C52E658589DD9`. Le lock sous `spikes/ui-drop-harness/` a été modifié par Cargo dans le périmètre autorisé ; aucun téléchargement n’a eu lieu.
- L’exception non-locked a été retirée de la garde après cette invocation. L’analyse AST PowerShell et `git diff --check` ont passé. Un nouveau SelfTest n’a pas démarré : l’espace libre C: était passé sous le seuil de 30 Gio. Aucun autre Cargo n’a été lancé.

Le worktree garde le manifeste et le lock autonomes, le code du harness et les modifications antérieures locales de `ci/guard-level1.ps1`. Aucun code produit n’a été modifié. Toute correction des erreurs Rust, modification de dépendance, nouvelle compilation ou essai Windows exige une nouvelle autorisation et le respect du seuil de 30 Gio libres.

## État du design

DR-09 est fermé dans le design successeur au commit `055c63f8`. DR-02 reste bloquant ; le design demeure hors `DESIGN READY`.
