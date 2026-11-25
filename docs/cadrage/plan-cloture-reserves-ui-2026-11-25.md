Avancée : DR-09 est converti en critères testables ; le diagnostic de DR-02 est cadré après deux échecs `--locked`.
Blocage : aucune preuve Windows de dépôt n’existe et le lock autonome n’est pas accepté par Cargo.
Décision : plan complémentaire prêt pour revue ; aucune nouvelle commande Cargo ni modification produit n’est autorisée par ce plan.

# Plan complémentaire — clôture des réserves UI

**Date :** 25 novembre 2026  
**Statut :** proposition de qualification et de correction du design  
**Base :** design révisé [livré avec réserves au cycle 2/2](design-interface-traitements-ui-2026-11-25-revision.md), commit `3c5098d3`.  
**Autorité :** accord utilisateur du 25 novembre 2026 pour créer ce livrable distinct, traiter DR-09 et cadrer une nouvelle tentative de fermeture de DR-02. Cet accord ne vaut pas autorisation d’exécuter une nouvelle campagne Cargo ou de modifier le code produit.

## 1. DR-09 — comportement et visuel du dépôt

Faire du rectangle extérieur de la carte « Importer un fichier audio » la zone de dépôt. Le hit-test couvre toute la carte, y compris son titre, son pictogramme, ses marges intérieures, l’espace vide, le champ et les commandes. Un dépôt valide sélectionne le fichier sans lancer le traitement ni déclencher l’action d’un bouton. Tout point à l’extérieur de ce rectangle est rejeté et conserve la sélection précédente.

Supprimer le sous-cadre intérieur sombre autour du chemin et des commandes. La bordure en pointillés demeure un traitement visuel de la carte entière ; elle ne forme pas une seconde zone de dépôt. Le chemin, Parcourir et « Importer et transcrire » restent visibles dans la carte selon la composition du design visuel compatible.

Le critère micro nomme la référence : sélecteur et actualisation utilisent le même bleu visuel que le bouton « Importer et transcrire ». Vérifier le rendu côte à côte dans la même capture, puis vérifier clavier et focus pour les trois contrôles.

### Vérifications d’acceptation DR-09

- Déposer un WAV puis un MP3 dans le titre, dans l’espace vide, sur le champ et sur une commande : chaque dépôt sélectionne un fichier, ne lance aucune transcription et ne déclenche pas le bouton sous-jacent.
- Déposer hors du rectangle de la carte : aucune sélection ni tâche nouvelle.
- La carte n’a pas de sous-cadre intérieur sombre ; la bordure pointillée visible correspond au bord extérieur de la carte.
- L’UI montre explicitement les quatre résultats manquants signalés en revue : sous-cadre retiré, métadonnées techniques d’historique absentes, accès Paramètres agrandi, sélecteur et actualisation micro dans le bleu de « Importer et transcrire ».

## 2. DR-02 — prochaine tentative de preuve, sans contournement

### Éléments établis

- Deux commandes `build --manifest-path spikes/ui-drop-harness/Cargo.toml -p ui-drop-harness` via `ci/guard-level1.ps1` ont échoué avec Cargo 101 avant la compilation. Dans les deux cas, Cargo indique qu’il veut mettre à jour le lock autonome alors que `--locked` l’interdit.
- Le second essai suivait une réduction manuelle du lock à 316 paquets transitifs et la correction de deux incompatibilités d’API du harness. Le même diagnostic est réapparu ; il ne nomme aucun paquet ou arête à ajouter.
- Les appels étaient offline/locked et aucun téléchargement n’a eu lieu. Aucun exécutable n’existe ; toutes les observations Windows restent **NON EXÉCUTÉES**.
- L’autorisation d’un second bloc de 30 minutes et d’un retry est consommée. Le présent accord autorise à cadrer le prochain travail, pas à exécuter une troisième tentative.

### Gate avant toute nouvelle commande

1. Relire à froid le manifeste autonome, son `Cargo.lock`, les entrées correspondantes du lock racine et les manifests des versions déjà présentes localement. Produire un relevé des dépendances activées par cible et des entrées exactes attendues ; ne pas affirmer une cause tant que le relevé ne réconcilie pas le message Cargo.
2. Si une arête ou entrée exacte est démontrée, préparer un diff limité au seul lock du harness, tiré exclusivement de versions et checksums déjà verrouillés. Si l’exactitude ne peut pas être démontrée statiquement, arrêter et demander une décision sur une voie de diagnostic compatible avec les gardes ; ne pas enlever `--locked`, télécharger, générer le lock, modifier le lock racine ou élargir la garde par supposition.
3. Après examen et autorisation explicite de la commande résultante, effectuer au plus un build par la signature déjà enregistrée dans la garde. Respecter le préflight du worktree, le seuil d’espace disque, les racines d’écriture, `--offline --locked` et l’arrêt sur échec. Aucun retry n’est implicite.
4. Si le build réussit, lancer l’EXE du harness autorisé et capturer les observations : dépôt accepté une fois dans la carte, rejet sans effet à l’extérieur, test WAV/MP3, conservation de sélection sur rejet, redimensionnement, DPI, révocation à la fermeture et enregistrement après réouverture. Si un de ces contrôles échoue ou ne peut être observé, DR-02 reste ouvert.

### Critère de fermeture DR-02

Un build gardé réussi et une observation Windows directe montrant le hit-test sur toute la carte, le rejet hors carte, une seule sélection par dépôt et un cycle fermeture/réouverture propre sont requis. Une compilation seule, une lecture statique, un test Cargo sans fenêtre ou une capture sans interaction réelle ne ferme pas DR-02.

## 3. Priorité visuelle et traçabilité

Les décisions UI explicites de la session priment sur les éléments incompatibles de VIS-C02/03/04. VIS-C03 ne réintroduit pas le bouton de dossier de sortie dans l’en-tête. VIS-C02/04 conserve une bordure pointillée, mais celle-ci suit la carte entière et ne réintroduit pas l’enceinte intérieure sombre. Le bouton « Importer et transcrire » sert de référence de couleur pour les contrôles micro ; Parcourir garde le vert demandé. Les autres détails historiques restent applicables s’ils ne contredisent pas ces décisions.

| Réserve | État après ce plan | Preuve de fermeture |
|---|---|---|
| DR-02 — cible de dépôt Windows | Ouverte | Un build gardé et les observations Windows prévues à la section 2 |
| DR-09 — cohérence des critères visuels | Cadrée, à intégrer au prochain candidat de design | AC explicites et revue des critères |

Ce plan ne rend pas le design `DESIGN READY` et n’autorise aucune implémentation produit. Il ne change pas le verdict du design au commit `3c5098d3`.
