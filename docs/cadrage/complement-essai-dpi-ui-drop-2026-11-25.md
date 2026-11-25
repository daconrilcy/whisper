Avancée : l’utilisateur précise que les essais ont couvert 125 %, 150 % et 175 % ; le facteur affiché atteint 1,75 à 175 %, avec les comportements de dépôt attendus.
Blocage : les mesures et compteurs détaillés à ces échelles ne figurent pas dans une capture ; ils sont confirmés directement par l’utilisateur.
Décision : soumettre cette précision au relecteur indépendant pour réévaluation de DR-02 ; aucun nouveau build n’est requis.

# Complément — échelles DPI du harness UI Drop

**Date :** 25 novembre 2026  
**Worktree :** `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`  
**Rapport complété :** [bilan de l’essai manuel](bilan-essai-manuel-ui-drop-2026-11-25.md), commit `8d423bfa`.

Après ce bilan, l’utilisateur précise que les échelles Windows 125 %, 150 % et 175 % ont toutes été testées. Le facteur `Pixels per point` a effectivement varié et atteignait `1.75` à 175 %. Le dépôt sur la carte, le rejet hors carte et les autres comportements vérifiés sont rapportés corrects à ces échelles. L’essai positif initial à l’échelle de base reste visible dans la capture du bilan ; les résultats aux trois échelles sont rapportés directement par l’utilisateur, sans captures supplémentaires.

Cette précision remplace le constat provisoire du bilan selon lequel le facteur était toujours à `1.00` : cette valeur était celle de la capture initiale, avant les essais multi-échelles. Aucun code produit ni harness n’a été modifié pour ce complément.
