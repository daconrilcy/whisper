Avancée : les écarts visuels V01–V07 et les constats bouton par bouton sont traduits en exigences vérifiables.
Blocage : la mesure du DPI de la capture source est inconnue ; la validation du rendu final reste à faire dans la fenêtre Windows.
Décision : cadrage livré avec réserves après deux cycles de revue/correction ; il reste limité à la présentation et n’autorise pas le code.

# Cadrage — corrections visuelles de l’interface Whisper

## 1. Autorité et sources

Ce cadrage complète le brief et le design UI existants avec les écarts visuels observés le 24 novembre 2026. Il ne remplace pas leurs décisions fonctionnelles. Sources, par ordre d’autorité :

- [Audit visuel et revue des boutons](audit-visuel-whisper-maquette-2026-11-24.md), qui compare la capture actuelle à la maquette HD.
- [Brief de la maquette](brief-ui-transcripteur-maquette.md) et [design UI](design-ui-transcripteur-maquette.md), pour les parcours et contraintes produit déjà acceptés.
- `AGENTS.md` racine et `crates/whisper-desktop/AGENTS.md`, pour les règles d’architecture, les accès et la validation.

L’audit distingue mesures approximatives, pixels échantillonnés et propositions visuelles. Ses tailles ne sont pas des dimensions logiques imposées ; ses couleurs ne sont pas des critères WCAG. En particulier, les accents violet et corail échantillonnés avec du texte blanc ne garantissent pas à eux seuls un contraste suffisant : préserver la lisibilité avant la correspondance exacte à ces valeurs, en ajustant la teinte sous le texte ou la couleur de texte si nécessaire. La capture Whisper est recadrée et son DPI n’est pas connu. La comparaison portera donc sur la structure, la hiérarchie, la lisibilité, les proportions et l’usage à plusieurs tailles, sans exiger une copie pixel à pixel. La maquette HD désignée par l’audit est `C:\Users\cyril\Downloads\whisper\UI\maquette_whisper_accueil_dark.png` (1980×1114), hors Git. Si elle n’est plus disponible avant la recette, confirmer la référence visuelle avec l’utilisateur.

## 2. Objectif et portée

Réorganiser et restyler l’accueil pour que les parcours fichier et microphone, les messages, la file et l’historique reprennent la composition de la maquette HD tout en conservant les commandes et états réellement pris en charge.

Cette évolution porte sur la présentation et l’ergonomie des vues existantes : grille et marges, surfaces et typographie, regroupement et taille des boutons, ordre des commandes, densité de la file vide et organisation horizontale de l’historique. Les commandes gardent leurs effets, libellés sémantiques et conditions d’activation définis par le produit.

Le plan futur est limité aux vues et présentations du desktop. Il ne modifie ni le cœur, ni les adaptateurs, ni les données persistées, ni le protocole des workers. Si une correction visuelle exige une nouvelle capacité ou un changement de contrat, le lot s’arrête sur ce point et demande un cadrage distinct.

## 3. Exigences et critères d’acceptation

| ID | Exigence vérifiable | Source |
|---|---|---|
| VIS-C01 | Un cadre commun aligne l’en-tête, les cartes, la file, les avis et l’historique. À 1536×864 unités logiques, les retraits latéraux et l’espace entre cartes reprennent comme repères environ 36 et 20–22 unités ; sous 1200 unités, les cartes s’empilent. Au repos elles ont le même gabarit ; l’historique vide commence à environ 15 unités de la base des cartes, sauf si un avis ou du contenu réel de file demande plus d’espace. | Audit V01/V06 ; brief UI-01/REQ-12 |
| VIS-C02 | Les cartes ont un contour discret, surface bleue distincte et coins arrondis (repère HD ≈14 unités à échelle comparable). La carte Import contient une enceinte de sélection arrondie à contour discontinu. Les rayons diffèrent selon carte, champ, bouton et badge ; le fond peut s’éclaircir légèrement vers le haut. | Audit V02/V04 |
| VIS-C03 | Marque et sous-titre restent à gauche. À droite, l’ordre est moteur/statut effectif, dossier de sortie avec icône, puis l’engrenage de configuration existant. Préférence et moteur effectif restent distincts ; les icônes ont un nom accessible. Aucun bandeau vide n’est réservé. | Audit V03 et boutons d’en-tête ; brief UI-02 |
| VIS-C04 | La carte Import regroupe pictogramme, titre et aide ; champ et sélection restent dans une enceinte intérieure visible. Le CTA violet avec icône est centré vers le bas de cette enceinte (repère ≈244×37 unités à largeur comparable) et le chevron « Importer seulement » lui est adjacent comme commande distincte. Le contenu n’est pas tassé en haut ; l’import conserve ses commandes actuelles. | Audit V04 et boutons Import ; brief UI-04 |
| VIS-C05 | Le sélecteur micro occupe la largeur et l’actualisation s’aligne à sa droite (repères ≈625×43 et 42×43). Les réglages secondaires sont regroupés. Le spectre conserve les 64 bandes fréquentielles réelles mais utilise des capsules plus fines. Le CTA de capture est une pilule corail haute (repère ≈232×53), avec icône et halo limité à l’état disponible. Test, source, mesure, gain et arrêt conservent leurs effets. L’arrêt normal du test reste neutre, l’erreur est distinguée selon son état réel. | Audit V05 et boutons Micro ; brief UI-05 |
| VIS-C06 | Quand la file est vide, son compteur est compact et ne crée pas une carte/rangée de pleine hauteur ; l’historique reste proche des cartes. File remplie : conserver ses lignes, positions, états et commandes réelles. | Audit V06 ; brief UI-04/07 |
| VIS-C07 | L’historique comporte un en-tête puis des lignes horizontales compactes séparées par un trait fin (repère ≈55 unités). Chaque ligne distribue les données disponibles sur la largeur : nom/source, badge textuel et actions existantes alignées à droite. Le type n’est rendu que si la donnée existe ; aucune donnée n’est déduite du suffixe. Noms longs restent consultables ; les deux liens conservent leur destination. | Audit V07 et boutons Historique ; brief UI-07 |
| VIS-C08 | Les contrôles à icône ont un nom accessible, une cible utilisable au clavier et un focus visible. Les états disponible, indisponible, actif, erreur et focus restent distinguables autrement que par la couleur seule. L’ordre de tabulation suit l’ordre visuel et fonctionnel. | Audit boutons ; brief ACC-01 |
| VIS-C09 | Les mêmes parcours sont comparés au repos, avec fichier sélectionné, micro actif et états de message réellement déclenchés. Les contenus et actions ne sont pas ajoutés au seul motif qu’ils apparaissent dans la maquette. | Audit « Écarts d’état ou de périmètre » |
| VIS-C10 | Un avis réel apparaît entre en-tête et cartes uniquement lorsqu’il existe. Icône et texte sont groupés ; seules les actions offertes par ce scénario sont montrées, avec poids visuel principal/secondaire. Le style d’incident ne s’applique jamais à un arrêt normal et aucune action de récupération n’est déplacée hors de son opération. | Audit composition et boutons « Reprendre / Ignorer » ; brief UI-08/09 |

**Acceptation visuelle future.** Sur les scénarios et tailles ci-dessus, aucun contrôle n’est coupé, superposé ou perdu au clavier ; alignements, densité, hiérarchie et surfaces correspondent à la direction de la maquette ; les parcours existants restent utilisables. Les mesures du rapport restent des repères et seront ajustées aux unités egui et au DPI effectif.

## 4. Scénarios d’observation

1. Accueil au repos, file vide et quelques entrées réelles dans l’historique, puis fichier sélectionné pour comparer le CTA.
2. Fichier choisi, CTA disponible puis indisponible selon les conditions réelles ; menu d’import ouvert et fermé.
3. Source micro disponible, test arrêté puis actif, capture active et message de source indisponible si ce scénario existe.
4. File contenant des éléments et historique avec noms longs, résultats disponibles ou absents.
5. Import actif, capture, blocs confirmés, demande d’arrêt, finalisation et résultat ; en mode compact, la commande d’arrêt reste visible hors de la zone défilante jusqu’à son acquittement.
6. Avis uniquement dans un scénario pris en charge ; vérifier son rendu et l’effet des actions existantes, puis confirmer son absence au repos.
7. Clavier seul : navigation, ouverture du sélecteur, actionnement, focus et annonce accessible des icônes.

Comparer à 1536×864 unités logiques à 100 %, puis 1024×720 et le minimum 960×640, ensuite à 150 % et 200 % si ces combinaisons sont atteignables. Enregistrer taille logique et échelle ; ne pas confondre pixels de capture et unités logiques.

## 5. Éléments explicitement hors portée

- Glisser-déposer, import multiple et réglage de langue : la maquette ne les autorise pas.
- Actions « Copier », « Voir tout », menu de ligne ou deuxième engrenage : leur présence visuelle n’établit ni parcours ni capacité produit.
- Champs de date, durée, extrait, modèle ou GPU qui ne sont pas fournis par le produit.
- Reprise générique de microphone, nouveau parcours d’incident ou modification de la sémantique des statuts.
- Changement du spectre mesuré : conserver les données et calculs existants, ne modifier que leur représentation.
- Refonte de la file, persistance, préférences, ouverture système de dossiers, worker, moteur ou politique CPU/GPU/Auto.

## 6. Responsabilités et readiness

La vue egui compose les contrôles et émet les commandes existantes. Les conversions et styles de présentation restent dans le desktop ; les règles d’admission, de traitement, d’état et de fichier restent dans leurs propriétaires actuels. La vue historique ne doit pas déduire un type de traitement d’un suffixe audio si les données ne le portent pas. Les messages sont stylés à partir de leur état contractuel, pas d’un préfixe textuel partagé : l’arrêt normal du test micro reste distinct d’un arrêt accompagné d’une erreur. Le plan doit commencer par comparer le présent état Git aux vues réellement modifiées dans le worktree, car l’audit est un constat daté et ce worktree contient des changements de code non commités.

| Point | Statut |
|---|---|
| Base visuelle | Audit du 24 novembre ; référence HD désignée dans l’audit |
| Besoin et portée visuelle | Définis par VIS-C01–10 |
| Effets fonctionnels nouveaux | Exclus |
| Validation fenêtre Windows | À exécuter après implémentation, réservée à l’utilisateur selon les consignes du projet |
| Autorisation d’implémenter | Non accordée par ce cadrage |

**Revue.** Deux cycles ont été effectués. Au cycle 2, la revue a signalé une précision attendue sur l’arrêt fixe en mode compact et les états actifs ; l’auteur l’a ajoutée après le retour. Cette dernière modification n’a pas eu de troisième revue, conformément à la limite du projet. Cadrage livré avec réserves ; l’utilisateur décide de la suite.
