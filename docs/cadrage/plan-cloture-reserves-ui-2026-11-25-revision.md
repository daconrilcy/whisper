Avancée : PC-02 est corrigé ; le graphe statique du lock est complet (317/317 entrées atteignables, aucune arête non résolue).
Blocage : l’unique build gardé de ce lot échoue encore sous `--locked` ; aucun EXE ni preuve Windows n’existe.
Décision : **LIVRÉ AVEC RÉSERVES** ; arrêt après le build unique autorisé, sans retry ni contournement.

# Plan complémentaire — clôture des réserves UI (révision)

**Date :** 25 novembre 2026
**Statut :** DRAFT — PC-02 corrigé, tentative de faisabilité terminée avec échec Cargo
**Base :** [plan complémentaire précédent](plan-cloture-reserves-ui-2026-11-25.md), commit `58faf980`, et design révisé livré avec réserves.
**Autorité :** accord utilisateur du 25 novembre 2026 pour ce successeur, une analyse statique du lock, une éventuelle correction démontrée du lock autonome, un build gardé unique et l’essai Windows si le build réussit ; budget global de 30 minutes.

## 1. DR-09 — comportement et visuel du dépôt

Faire du rectangle extérieur de la carte « Importer un fichier audio » la zone de dépôt. Le hit-test couvre toute la carte, y compris son titre, son pictogramme, ses marges intérieures, l’espace vide, le champ et les commandes. Un dépôt valide sélectionne le fichier sans lancer le traitement ni déclencher l’action d’un bouton. Tout point à l’extérieur de ce rectangle est rejeté et conserve la sélection précédente.

Supprimer le sous-cadre intérieur sombre autour du chemin et des commandes. La bordure en pointillés demeure un traitement visuel de la carte entière ; elle ne forme pas une seconde zone de dépôt. Le chemin, Parcourir et « Importer et transcrire » restent visibles dans la carte selon la composition du design visuel compatible.

Le critère micro nomme la référence : sélecteur et actualisation utilisent le même bleu visuel que le bouton « Importer et transcrire ». Vérifier le rendu côte à côte dans la même capture, puis vérifier clavier et focus pour les trois contrôles. Ces contrôles visuels appartiennent à la recette de l’application après implémentation ; le harness de dépôt n’inclut ni le champ audio ni ce bouton.

### Vérifications d’acceptation DR-09

- Dans la preuve harness autorisée, déposer le WAV synthétique existant sur plusieurs points du rectangle de carte mesuré, incluant le haut, le centre, le bas et les zones représentant l’emplacement prévu des commandes : chaque dépôt unique incrémente le compteur d’acceptation et affiche le chemin. Le harness ne contient ni boutons d’action ni pipeline de transcription ; les résultats d’action et le test MP3 sont réservés à la recette produit AC-02 après implémentation.
- Déposer hors du rectangle de la carte : aucune sélection ni tâche nouvelle.
- La carte n’a pas de sous-cadre intérieur sombre ; la bordure pointillée visible correspond au bord extérieur de la carte.
- L’UI montre explicitement les quatre résultats manquants signalés en revue : sous-cadre retiré, métadonnées techniques d’historique absentes, accès Paramètres agrandi, sélecteur et actualisation micro dans le bleu de « Importer et transcrire ».

## 2. DR-02 — prochaine tentative de preuve, sans contournement

### Éléments établis

- Deux commandes précédentes `build --manifest-path spikes/ui-drop-harness/Cargo.toml -p ui-drop-harness` via `ci/guard-level1.ps1` ont échoué avec Cargo 101 avant la compilation. Cargo indique qu’il veut mettre à jour le lock autonome alors que `--locked` l’interdit.
- Le lock autonome contient 317 clés uniques ; les 317 sont atteignables depuis le package local et aucune référence de dépendance n’est non résolue. Aucune entrée externe n’est absente du lock racine. Les seules deux listes de dépendances différentes de leurs équivalents racine sont `egui 0.35.0` et `egui-winit 0.35.0` : le lock racine contient `accesskit`/`accesskit_winit`, absents du harness dont la déclaration eframe n’active pas `accesskit`. Ce relevé ne révèle pas l’opération exacte attendue par Cargo et ne justifie aucune correction du lock.
- L’unique troisième build autorisé a été lancé après SelfTest gardé réussi (`PASS`, 149 positifs/159 négatifs, zéro processus Cargo) et préflight (34 687 397 888 octets libres, soit environ 32,3 Gio ; aucun processus cargo/rustc/harness actif). La commande était `.\ci\guard-level1.ps1 -LotRoot target/parakeet-tests/ui-transcriber-impl -CargoArgsJson '["build","--manifest-path","spikes/ui-drop-harness/Cargo.toml","-p","ui-drop-harness"]'`. Elle s’est arrêtée avec Cargo 101 et le même message de mise à jour du lock, avant compilation ; log : `target/parakeet-tests/ui-transcriber-impl/scratch/20261125T131558284-2bcd058e21fd4cbbbe2206d23c67c26a/cargo-command.stderr.log`.
- Les commandes étaient offline/locked ; aucun téléchargement et aucune modification du lock n’ont eu lieu. Aucun exécutable n’existe ; toutes les observations Windows restent **NON EXÉCUTÉES**. L’unique build de la nouvelle autorisation est consommé ; aucun retry ou autre commande Cargo n’est autorisé par elle.

### Gate avant toute nouvelle commande

1. Relire à froid le manifeste autonome, son `Cargo.lock`, les entrées correspondantes du lock racine et les manifests des versions déjà présentes localement. Produire un relevé des dépendances activées par cible et des entrées exactes attendues ; ne pas affirmer une cause tant que le relevé ne réconcilie pas le message Cargo.
2. Si une arête ou entrée exacte est démontrée, préparer un diff limité au seul lock du harness, tiré exclusivement de versions et checksums déjà verrouillés. Si l’exactitude ne peut pas être démontrée statiquement, arrêter et demander une décision sur une voie de diagnostic compatible avec les gardes ; ne pas enlever `--locked`, télécharger, générer le lock, modifier le lock racine ou élargir la garde par supposition.
3. La seule allowlist de ce package se trouve actuellement dans la modification locale non commitée de `ci/guard-level1.ps1`, worktree `C:\wt\ui-transcriber-impl`, lot `target/parakeet-tests/ui-transcriber-impl`. Avant toute exécution, examiner le diff ciblé et confirmer que la politique autorise exclusivement le manifeste et le package listés ci-dessus ; refaire la vérification `git diff --check -- ci/guard-level1.ps1` et exécuter le SelfTest via `.\ci\guard-level1.ps1 -SelfTest -LotRoot 'target/parakeet-tests/ui-transcriber-impl'`. Un changement absent, différent ou invalide de cette garde arrête le travail jusqu’à versionnement autorisé de la politique.
4. Le prochain travail éventuel exige une nouvelle décision utilisateur couvrant explicitement tout changement d’artefact, commande Cargo et lancement Windows envisagés. Cette décision doit traiter l’écart du lock sans affaiblir `--locked`, contourner la garde, télécharger, modifier le lock racine ou extrapoler la fermeture statique. Refaire les contrôles et préflight décrits ci-dessus ; aucune autorisation de retry n’est implicite.
5. Si le build réussit, lancer l’EXE seulement sous l’autorisation ci-dessus avec le WAV synthétique local. Observer l’acceptation unique dans tout le rectangle de carte (haut, centre, bas et zones correspondant aux commandes prévues), le compteur et le chemin sélectionné ; rejeter un dépôt hors carte sans changement. Répéter après redimensionnement et changement d’échelle DPI ; vérifier révocation à la fermeture et réinscription après réouverture. Les contrôles des actions, du traitement, du champ, de Parcourir, du CTA, des couleurs, de l’historique et du MP3 restent des vérifications distinctes de l’application après implémentation. Si un contrôle de faisabilité observable échoue ou ne peut être observé, DR-02 reste ouvert.

### Critère de fermeture DR-02

Un build gardé réussi et une observation Windows directe montrant le hit-test sur toute la carte, le rejet hors carte, une seule sélection par dépôt, le redimensionnement, un changement d’échelle DPI et un cycle fermeture/réouverture propre sont requis. Une compilation seule, une lecture statique, un test Cargo sans fenêtre ou une capture sans interaction réelle ne ferme pas DR-02.

## 3. Priorité visuelle et traçabilité

Les décisions UI explicites de la session priment sur les éléments incompatibles de VIS-C02/03/04. VIS-C03 ne réintroduit pas le bouton de dossier de sortie dans l’en-tête. VIS-C02/04 conserve une bordure pointillée, mais celle-ci suit la carte entière et ne réintroduit pas l’enceinte intérieure sombre. Le bouton « Importer et transcrire » sert de référence de couleur pour les contrôles micro ; Parcourir garde le vert demandé. Les autres détails historiques restent applicables s’ils ne contredisent pas ces décisions.

| Réserve | État après ce plan | Preuve de fermeture |
|---|---|---|
| DR-02 — cible de dépôt Windows | Ouverte | Un build gardé et les observations Windows prévues à la section 2 |
| DR-09 — cohérence des critères visuels | Cadrée, à intégrer au prochain candidat de design | AC explicites et revue des critères |

Ce plan ne rend pas le design `DESIGN READY` et n’autorise aucune implémentation produit. Il ne change pas le verdict du design au commit `3c5098d3`. Le critère PC-02 est corrigé ; les réserves produit DR-02 et DR-09 du design restent ouvertes jusqu’à preuve Windows et intégration/revue des critères précisés ici.
