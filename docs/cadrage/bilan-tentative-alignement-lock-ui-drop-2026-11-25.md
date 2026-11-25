Avancée : le manifeste du harness a été aligné sur la feature `accesskit` de l’application et son lock reconstruit depuis le graphe versionné.
Blocage : l’unique build gardé échoue encore sous `--locked`, avant compilation ; aucun EXE ni essai Windows n’existe.
Décision : autorisation d’un build consommée ; arrêt sans retry, téléchargement ou contournement.

# Bilan — tentative d’alignement du lock UI Drop

**Date :** 25 novembre 2026
**Worktree :** `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`
**Références :** [plan complémentaire CLEAN](plan-cloture-reserves-ui-2026-11-25-revision.md), commit `8af02a29` ; [design successeur](design-interface-traitements-ui-2026-11-25-revision2.md), commit `055c63f8`.
**Accord :** l’utilisateur a autorisé la modification limitée du manifeste et du lock autonomes, un seul build offline/locked par la garde dans une fenêtre de 30 minutes, puis l’essai Windows si le build réussissait.

## Actions et résultats

- `spikes/ui-drop-harness/Cargo.toml` active maintenant `accesskit`, comme `crates/whisper-desktop/Cargo.toml`.
- `spikes/ui-drop-harness/Cargo.lock` a été reconstruit uniquement depuis les entrées du lock racine correspondant au graphe eframe/windows, avec l’entrée locale du harness. Contrôle statique : 372 entrées, toutes atteignables, zéro arête non résolue, aucune dépendance externe absente du lock racine, zéro liste de dépendances différente parmi les entrées retenues.
- Le SelfTest de `ci/guard-level1.ps1` a réussi : 149 cas positifs, 159 négatifs, zéro processus Cargo.
- Préflight avant le build : 33 107 210 240 octets libres, aucun processus cargo/rustc/harness actif.
- Commande exécutée : `.\ci\guard-level1.ps1 -LotRoot target/parakeet-tests/ui-transcriber-impl -CargoArgsJson '["build","--manifest-path","spikes/ui-drop-harness/Cargo.toml","-p","ui-drop-harness"]'`.
- Résultat : garde catégorie Compilation, Cargo 101. Cargo demande encore une mise à jour du lock autonome malgré `--locked` et s’arrête avant la compilation. [Log d’erreur](../../target/parakeet-tests/ui-transcriber-impl/scratch/20261125T142631260-2614c0268b64424cb07cb7a5e9a40cdc/cargo-command.stderr.log).

Aucun téléchargement, changement du lock racine, build réussi ou EXE produit. L’essai du dépôt Windows, du redimensionnement/DPI et de la fermeture/réouverture est **NON EXÉCUTÉ**. Aucune modification de code produit n’a été faite. Les modifications locales de `ci/guard-level1.ps1` et les artefacts de `spikes/ui-drop-harness/` sont conservés pour inspection.

## Suite

Le refus persiste après alignement des features et reconstruction statiquement fermée du lock. Sa cause exacte reste inconnue. L’autorisation d’exécution est consommée ; toute autre piste nécessitant une modification, une commande Cargo ou un lancement Windows exige une décision utilisateur distincte compatible avec les gardes du projet. Le design demeure hors `DESIGN READY` tant que DR-02 n’a pas une preuve Windows directe.
