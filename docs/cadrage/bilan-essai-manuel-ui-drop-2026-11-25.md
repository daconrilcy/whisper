Avancée : le build gardé du harness passe et l’utilisateur confirme les dépôts acceptés/rejetés, après redimensionnement et jusqu’à 175 % d’échelle Windows, ainsi que la fermeture/réouverture.
Blocage : la valeur affichée `Pixels per point` est restée à 1,00 ; la capture fournie documente le dépôt positif initial, tandis que les autres essais sont rapportés par l’utilisateur.
Décision : transmettre ces éléments à la revue indépendante pour statuer sur DR-02 ; aucun verdict `CLEAN` n’est émis par ce bilan.

# Bilan — essai manuel Windows du harness UI Drop

**Date :** 25 novembre 2026  
**Worktree :** `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`  
**Build :** `target/parakeet-tests/cargo-shared/debug/ui-drop-harness.exe`, compilé par `ci/guard-level1.ps1` avec `--offline --locked`. SelfTest de la garde : 149 cas positifs, 159 négatifs. Le `Cargo.lock` racine est inchangé.

## Observations rapportées et capture

- La capture transmise montre `Accepted: 1`, `Rejected: 0`, l’acceptation d’un seul chemin, et `Selected` égal à `\\?\C:\wt\ui-transcriber-impl\spikes\ui-drop-harness\synthetic.wav`.
- L’utilisateur confirme qu’un dépôt sur `Outside Import` n’accepte aucun chemin et est rejeté.
- L’utilisateur confirme que le dépôt sur la carte et le rejet hors carte restent corrects après redimensionnement et à différentes résolutions.
- L’utilisateur confirme des essais jusqu’à 175 % d’échelle Windows, avec les comportements attendus, et une fermeture/réouverture sans problème.
- `Pixels per point` est resté affiché à `1.00` selon l’utilisateur. La capture disponible montre cette valeur, mais aucune capture après le changement à 175 % n’a été fournie.

## Portée

Ces essais portent sur le harness temporaire et démontrent le comportement rapporté de sa cible OLE dans les conditions observées. Ils ne constituent pas une recette de l’application Whisper intégrée ni une validation de ses autres contrôles UI. Le détail de ces preuves est présenté au relecteur du design pour qu’il statue sur la fermeture de DR-02.
