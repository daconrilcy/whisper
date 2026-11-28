Avancée : la suppression en cascade a été validée dans la fenêtre Windows le 27 novembre 2026.
Blocage : aucun pour L6 sur la version testée.
Décision : l’utilisateur accepte la recette et clôture L6.

# L6 — Suppression d’un audio et de ses traitements

Avec le nouveau lanceur, l’utilisateur a confirmé la suppression depuis l’historique. Il a constaté que l’original et sa ligne avaient disparu et que la copie indépendante restait visible. Cette observation lève la dernière réserve de recette sur le bouton **Supprimer**.

La vérification automatique couvre aussi la suppression des traitements d’un même original dans deux destinations, la conservation d’une copie de contenu identique après redémarrage et la reprise d’une capture micro segmentée. Les deux passages N1, Clippy et les tests du profil personnel ont réussi. La revue indépendante du correctif est **CLEAN**. La règle de protection reste applicable aux anciens profils dont l’index ne permet pas de recenser tous les traitements. [Critère AC-07 du plan](plan-implementation-interface-traitements-ui-2026-11-25.md) · [Résultats du dernier passage N1](../../evidence/ui-transcriber-l6-suppression-profil-20261127/scratch/20261127T215741394-0ddae584cef7456986361a19d8b3d4e6/cargo-command.stdout.log)

Le lanceur de la recette est `target/parakeet-tests/ui-transcriber-impl/recette-l6-suppression/Lancer-Whisper.cmd`. Il ouvre `app/whisper-desktop-l6-suppression.exe` dans le profil isolé. L’empreinte SHA-256 vérifiée à la clôture est `ad6e06d3b7772886cca8d5bc0546d35daaf971b5c08101933eb0c73ffc4727e0`.

Aucun chemin supprimé à la clôture. Le volume C: disposait de 356 Gio libres.
