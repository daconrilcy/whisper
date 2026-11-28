Avancée : plan proposé en six tâches, chacune rattachée aux écarts et critères visuels du cadrage.
Blocage : la base du worktree comporte des modifications non commitées ; elles devront être comparées avant tout lot de code.
Décision : plan livré avec réserves après deux cycles de revue/correction ; aucun code, test, campagne Cargo ou changement de garde n’est autorisé.

# Plan — corrections visuelles de l’interface Whisper

## 1. Base, portée et autorité

Ce plan met en œuvre le [cadrage visuel](cadrage-corrections-visuelles-ui-transcripteur-2026-11-24.md) fondé sur l’[audit du 24 novembre](audit-visuel-whisper-maquette-2026-11-24.md). Il est limité à la couche de présentation de `whisper-desktop` et aux comportements déjà définis par le brief/design UI. Il ne réautorise pas les éléments fonctionnels des plans historiques de refonte.

La base documentaire antérieure est le brief `540aebf7` et le design historique `e5affab5`, livré avec réserves. Le présent cadrage et le présent plan sont des propositions issues du commit de départ `9256f8fd`, non des décisions produit acceptées ni un GO d’implémentation. La référence HD nommée dans l’audit reste hors Git.

La branche observée est `codex/ui-transcriber-impl`, basée sur `9256f8fd`. De nombreuses modifications Rust suivies et non suivies sont déjà présentes dans ce worktree, notamment dans `crates/whisper-desktop`, ainsi que dans core et adapters. Elles ne sont ni attribuées à ce plan ni considérées comme base propre. Avant un éventuel lot, relever l’état Git complet, comparer les vues courantes à l’audit, confirmer les propriétaires des modifications et choisir un worktree/commit de départ autorisé. Ne pas écraser, réinitialiser, réordonner ou inclure ces changements par supposition.

## 2. Lots et tâches

Un seul lot de présentation est prévu ; six tâches au maximum. Les chemins sont indicatifs au niveau des modules, et devront être resserrés après préflight. Tout besoin de toucher core, adapters, stockage, workers, dépendances, `Cargo.lock` ou scripts de garde constitue un écart nécessitant un cadrage et accord distincts.

| Tâche | Travail futur | Critères / preuve attendue |
|---|---|---|
| T1 — Préflight et relevé | Sur une base Git explicitement retenue, lire les consignes racine/desktop, inspecter le diff courant et les vues réellement responsables. Rejouer l’audit au regard des changements UI déjà présents, distinguer écarts ouverts/fermés et identifier les fonctions de rendu. Choisir un worktree court autorisé et une racine de lot sous ce worktree ; relever leurs chemins résolus ainsi que TEMP/TMP/LOCALAPPDATA, CARGO_HOME et cible Cargo permis par la garde. Vérifier que la garde versionnée reconnaît cette racine, les membres et chaque commande de la matrice §4. | Table V01–V07 : ouvert, fermé ou non comparable, avec chemin et preuve. Arrêt avant Cargo si base, propriété des changements, chemins canoniques ou garde sont ambigus/inadaptés ; aucun changement produit. |
| T2 — Grille, styles et avis | Dans `view.rs` et `view/notices.rs`, appliquer cadre, marges, surfaces, contours, rayons et typographie. Garder cartes équilibrées, actions principales dans leur zone basse et en-tête dans l’ordre état/moteur → dossier → engrenage. Aménager le créneau d’avis après l’en-tête, uniquement pour un avis réel, avec icône/texte et styles des actions existantes. Ne pas déplacer une récupération hors de son opération. | VIS-C01–03/10 ; vérifier lisibilité/contraste ; aucune nouvelle dépendance ou modification de politique/données. |
| T3 — Carte Import et boutons | Dans `view.rs`, `view/actions.rs` ou module identifié au préflight, composer pictogramme/titre/aide, enceinte pointillée, champ/sélection et CTA violet à icône en partie basse ; chevron adjacent « Importer seulement » en cible distincte. Aligner les boutons d’en-tête. Toucher `view/dialogs.rs` seulement pour le style d’une action/dialogue existant en scope. | VIS-C03–04/10 ; mêmes commandes, activation, dialogue et résultats ; nom et focus clavier. |
| T4 — Carte Microphone | Réorganiser source/actualisation attenante, contrôles secondaires, spectre et CTA dans `view/microphone.rs`, en réutilisant mesure et actions existantes. CTA haut et arrondi, halo uniquement disponible ; capsules affinées sans remplacer les 64 bandes réelles. | VIS-C05/08 ; test/gain/source/start/stop gardent leurs transitions ; arrêt normal distinct de l’erreur à partir de l’état réel, jamais d’un préfixe générique. |
| T5 — File et historique | Compacter la file vide et redistribuer les données/actions disponibles dans `view/queue.rs` et `view/history.rs` : badge textuel, trait séparateur, actions alignées à droite et historique rapproché. Préserver statuts et liens. Examiner le rendu des mentions `Publiée` et `Traité` selon les états réellement projetés. Ne pas déduire type/date/durée/aperçu ; rendre neutre `Export: …` lorsqu’il s’agit de métadonnée, sans masquer une erreur. | VIS-C06–08 ; file remplie lisible ; noms longs accessibles ; aucune capacité illustrative. |
| T6 — Vérification de présentation | Couvrir repos/file vide et remplie, fichier choisi/import actif, micro actif/texte confirmé, demande d’arrêt, finalisation/résultat, avis pris en charge, clavier et noms longs. En mode compact, confirmer que la commande d’arrêt demeure visible hors de la zone défilante jusqu’à acquittement. Captures à 1536×864 (100 %), 1024×720, 960×640 et 150/200 % si atteignables. La base retenue doit inclure le candidat UI et une garde versionnée applicable. Au commit 36d19685, `ui-transcriber-impl` n’existe pas dans la garde versionnée ; sa présence dans un diff local ne permet pas la campagne. Si la garde refuse un argument/membre, STOP ; toute modification de garde requiert un accord précis. | VIS-C01–10 ; validations automatiques NOT RUN ; recette Windows NOT RUN jusqu’à essai utilisateur. |

### Dépendances

`T1 → T2 → (T3, T4, T5) → T6`. T3–T5 peuvent être réparties uniquement après confirmation d’une propriété de fichiers non chevauchante. L’implémentation Rust, si elle est autorisée ensuite, est confiée à `rust_implementer` conformément à `AGENTS.md` ; la revue est coordonnée après production d’un candidat concret.

## 3. Carte exigences / tâches / chemins

| Critère | Tâches | Chemins candidats |
|---|---|---|
| VIS-C01–03, VIS-C10 | T1–T2, T6 | `crates/whisper-desktop/src/ui/model/view.rs`, `view/notices.rs`, présentation desktop si extraction requise |
| VIS-C03–04 | T1, T3, T6 | `view.rs`, vue d’import/actions identifiée au préflight |
| VIS-C05, VIS-C08 | T1, T4, T6 | `crates/whisper-desktop/src/ui/model/view/microphone.rs` |
| VIS-C06–08 | T1, T5, T6 | `view/queue.rs`, `view/history.rs` |
| VIS-C09 | T1–T6 | vues de cartes, messages et états correspondants |
| VIS-C10 | T2–T3, T6 | `view.rs`, `view/notices.rs`, `view/dialogs.rs` uniquement pour les styles visés |

## 4. Vérifications proposées pour le futur lot

Toutes ces vérifications sont **NOT RUN** par le présent plan. La base actuelle ne versionne pas de profil de garde `ui-transcriber-impl` ; les changements non commités de `ci/guard-level1.ps1` ne sont pas une autorisation. T1 doit retenir une révision intégrée du candidat UI et de la politique de campagne applicable. La racine proposée est `target/parakeet-tests/ui-transcriber-visual-corrections` sous le worktree retenu ; T1 vérifie qu’elle est autorisée, résolue canoniquement et sans lien/jonction sortant. Utiliser les racines CARGO_HOME, TEMP/TMP/LOCALAPPDATA et la cible Cargo permises par la garde courante (N1 obligatoire sans variable via `-WithoutCargoTargetDir`). Si cette base ne permet pas les contrôles ci-dessous, arrêter avant Cargo. Toute modification de garde ou de liste de paquets demande un accord précis.

- SelfTest de la garde avant Cargo, puis uniquement depuis PowerShell dans le worktree retenu via `ci/guard-level1.ps1 -Mode Run -LotRoot target/parakeet-tests/ui-transcriber-visual-corrections -CargoArgsJson ...`. Chaque ligne suivante est proposée, NOT RUN, et seulement exécutable si la garde versionnée l’autorise exactement.
- Format : `fmt --check` ; résultat attendu : format conforme.
- N1 obligatoire : `test --no-fail-fast` avec `-WithoutCargoTargetDir` ; résultat attendu : suite N1 sans échec.
- Suites workers CPU de référence : `test --offline --locked -p whisper-worker-cpu`, puis `whisper-worker-parakeet-cpu` et `whisper-worker-common`, avec contrôle PE avant chaque worker ; résultat attendu : suites concernées vertes.
- GPU : `test --offline --locked -p whisper-worker-gpu -- --list` seulement ; résultat attendu : inventaire, aucun corps GPU exécuté.
- UI : `test --offline --locked -p whisper-desktop --lib --tests` ; résultat attendu : assertions UI rattachées à VIS-C01–10 et non-régression des interactions existantes. Ajouter core/adapters seulement si T1 prouve leur nécessité et si la garde l’autorise.
- Clippy : commande structurelle de référence `clippy --offline --locked --workspace --all-targets --message-format=json -- -W clippy::too_many_lines -W clippy::cognitive_complexity -W clippy::too_many_arguments -W clippy::type_complexity`, référencée par la [matrice historique §6](plan-ui-transcripteur-maquette.md). Résultat attendu : aucune nouvelle alerte au cliquet. Si la garde rejette workspace, package-set, arguments ou racine, STOP et demander l’accord précis requis ; aucun Cargo direct et aucune modification implicite de garde.
- `git diff --check` sur le delta exact du futur lot.
- Vérifier le comportement des interactions au clavier et la sémantique des commandes, pas seulement l’image.
- Validation finale dans la fenêtre Windows par l’utilisateur aux tailles/échelles du cadrage ; les tests de rendu automatisés ne la remplacent pas.

La maquette HD de 1980×1114 (`C:\Users\cyril\Downloads\whisper\UI\maquette_whisper_accueil_dark.png`, hors Git) et les captures doivent être comparées à la même échelle logique quand c’est possible. Consigner taille logique, DPI effectif, scénario, état des contrôles et zones observées. Si la référence devient indisponible, confirmer la source visuelle avant validation. Ne pas utiliser les pixels échantillonnés comme seuil de contraste.

## 5. Conditions d’arrêt et autorisations

Arrêter le lot proposé et soumettre l’écart si :

- la correction nécessite un changement de comportement, d’état, de contrat, de stockage ou de données ;
- la seule façon d’imiter un élément de la maquette est d’inventer une capacité ou une donnée ;
- l’audit et le rendu courant ne concordent plus du fait d’une modification concurrente ;
- un fichier requis sort du périmètre desktop autorisé ou un nouveau seuil/gate est nécessaire.

Le cadrage et ce plan n’autorisent pas l’implémentation. Le démarrage d’un lot de code demandera une décision explicite de l’utilisateur dans la session en cours, portant sur sa base Git, ses chemins, ses critères et ses vérifications. Les commandes Cargo, les modifications de garde et la validation Windows restent soumises aux règles de l’AGENTS ; aucun push n’est prévu.

**Clôture de revue.** Au cycle 2, VIS-R03 et VIS-R04 ont été fermés. VIS-R01 restait partiellement ouvert sur l’arrêt visible hors défilement jusqu’à acquittement en mode compact ; VIS-R02 restait partiellement ouvert sur la racine et la matrice Clippy/UI. L’auteur a complété ces précisions après la seconde revue. Aucune troisième revue n’est lancée ; ces corrections finales ne sont donc pas certifiées CLEAN. Livraison avec réserves et décision de l’utilisateur requise.
