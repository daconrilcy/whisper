Avancée : ce successeur ferme DR-09 en désignant toute la carte Import comme cible de dépôt ; les critères visuels sont observables.
Blocage : DR-02 reste bloquant : les trois builds gardés ont échoué sous `--locked` ; aucun EXE ni essai Windows n’a été obtenu.
Décision : nouveau DESIGN DRAFT après le livrable précédent clôturé au cycle 2/2 ; pas de DESIGN READY sans preuve Windows.

# DESIGN — Interface et gestion des traitements audio (successeur)

Ce successeur reprend intégralement [le design révisé](design-interface-traitements-ui-2026-11-25-revision.md), livré avec réserves après deux cycles, et intègre [le plan complémentaire CLEAN](plan-cloture-reserves-ui-2026-11-25-revision.md). Il ferme DR-09 en distinguant la bordure visuelle de la géométrie réelle du hit-test. DR-02 reste ouvert après trois refus Cargo 101 sous `--locked` ; aucun harness n’a été lancé.

**Date :** 25 novembre 2026
**Statut :** DRAFT — successeur distinct, DR-09 corrigé, DR-02 non résolu
**Périmètre visé :** évolution de l’application Windows Whisper existante, worktree `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`.
**Base examinée :** commit `8af02a29` et sources/manifestes présents dans le worktree.
**Autorité :** demande et décisions écrites de l’utilisateur dans la session du 25 novembre 2026. Ce document autorise le cadrage seulement, pas le code produit.

## 1. Objectif et décisions produit

L’utilisateur importe un WAV/MP3 ou enregistre sa voix, puis retrouve et gère ses traitements depuis l’historique. L’interface doit être utilisable, rendre les moteurs et le calcul compréhensibles, et garder l’audio source et les sorties correctement attribués. Le traitement reste local et conserve les parcours existants de transcription, de capture par blocs confirmés et de publication.

Décisions acquises :

- Les cartes Import et Microphone ont la même hauteur au repos côte à côte ; couleurs plus vives et boutons contrastés. La zone d’import accepte un WAV/MP3 déposé directement ; le déclenchement du traitement reste une action explicite.
- Le chemin d’import est affiché dans un champ plus haut, bleu foncé, sans bordure blanche, avec le libellé à gauche ; Parcourir est vert avec davantage de padding. Le sous-cadre inutile est retiré. Les lignes d’historique n’affichent plus les métadonnées techniques.
- Le nom d’affichage est indépendant du nom de fichier. Il reprend ce dernier par défaut et l’utilisateur peut le modifier. Quand un transcript exploitable existe, afficher un aperçu de sa première phrase.
- Les actions de chaque traitement sont : supprimer, ouvrir l’audio original, ouvrir le dossier TXT/SRT, retraiter avec le moteur et le calcul sélectionnés, dupliquer l’audio dans un dossier géré par Whisper en créant un traitement distinct non traité.
- Supprimer demande toujours confirmation en précisant que l’original sera effacé. La suppression vise tous les traitements qui référencent ce même original et leurs sorties attribuables. Si l’original manque, avertir et poursuivre si la portée complète reste attestée ; si l’exhaustivité est incertaine, bloquer sans suppression partielle. Si plusieurs traitements partagent l’audio, les supprimer tous. Les copies d’octets identiques mais créées comme sources indépendantes ne sont pas les mêmes originaux.
- Le réglage du dossier de sortie quitte l’écran principal et se trouve dans Paramètres. Le bouton Paramètres est agrandi.
- Choisir modèle et calcul indépendamment. Sans préférence explicite de calcul, choisir Auto. Sans préférence explicite de modèle, choisir Parakeet s’il est disponible pour le parcours ; sinon Whisper large-v3-turbo s’il est utilisable. Si seul l’un de ces choix manque, appliquer son défaut sans remplacer l’autre choix. Préserver les choix explicites démontrés. Afficher la disponibilité moteur et le calcul dans des badges verts/rouges nommés pour l’accessibilité, sans les anciens libellés visibles. Si aucun moteur n’est utilisable, afficher « Indisponible ». Pour un GPU sélectionné et compatible, afficher son nom. Auto garde la politique existante de choix GPU compatible puis CPU.
- Le microphone est démarrable quand ses prérequis sont réunis ; expliquer le prérequis manquant. La liste et l’actualisation micro reprennent le bleu du contrôle d’import. Masquer « 64 bandes », « −120 à 0 dBFS/Hz », « 0 Hz jusqu’au Nyquist » et « En attente d’une mesure microphone » ; garder la mesure active.

Les choix visuels exacts et les libellés d’erreur sont laissés à l’implémentation de présentation, sous réserve de respecter la direction et les critères ci-dessous.

## 2. Exigences, parcours et critères d’acceptation

Les identifiants REQ/UC/AC reprennent le même suffixe que BP. Toute validation Windows ou produit indiquée ci-dessous reste **NOT RUN** pendant le cadrage.

| ID | Exigence et parcours | Critère d’acceptation |
|---|---|---|
| 01 | Rendre les couleurs plus lumineuses, renforcer le contraste boutons/fond et égaliser les cartes au repos. Redimensionner, défiler et parcourir les contrôles au clavier. | Dans la fenêtre réelle à 1536×864 unités logiques, comparer la hauteur des cartes et la direction colorée à la référence. Vérifier 1024×720, minimum 960×640 et 100/150/200 % lorsque réalisables, l’empilement sous 1200 unités, le défilement, Tab/Maj+Tab et l’arrêt micro accessible. |
| 02 | Le rectangle extérieur complet de la carte « Importer un fichier audio » est la cible de dépôt : titre, pictogramme, marges, espace vide, champ et commandes. Un dépôt simple WAV/MP3 sélectionne un seul fichier ; le traitement ne commence qu’après l’action explicite existante. Annuler conserve la sélection ; dépôt hors carte, multiple ou format refusé ne remplace pas le choix. Le champ est plus haut, bleu foncé, sans bordure blanche et son libellé est à gauche ; Parcourir est vert et plus rembourré. Supprimer le sous-cadre intérieur à fond foncé autour du chemin et des commandes. | Depuis l’Explorateur, vérifier WAV et MP3 en plusieurs zones de la carte, y compris le titre, l’espace vide, le champ et les commandes ; vérifier un seul événement et la sélection. Vérifier le rejet hors du rectangle complet, le format refusé, le dépôt multiple, l’absence de traitement avant action explicite et la conservation sur rejet. Inspecter la hauteur/fond/bordure/alignement du champ, le vert et le padding de Parcourir, la bordure de carte pointillée et l’absence du sous-cadre sombre intérieur. |
| 03 | Afficher un nom par défaut, persister le nom d’affichage sans renommer l’audio et présenter la première phrase lorsque disponible. Ne pas afficher les métadonnées techniques dans les lignes d’historique. | Renommer, fermer/réouvrir, comparer nom affiché et nom/chemin réels ; vérifier l’aperçu sur transcript à deux phrases. Sans TXT exploitable, aucun aperçu inventé ; garder les statuts d’erreur utiles. Vérifier qu’aucune ligne ne présente les métadonnées techniques masquées. |
| 04 | Ouvrir l’original et le dossier réel des résultats attribués, avec message utile si absent ou inaccessible. | Audio et résultats dans des dossiers séparés : vérifier la cible de chacune des actions. Avec cible absente, aucune ouverture de substitution. |
| 05 | Retraiter uniquement le traitement choisi avec modèle/calcul demandés. Garder l’ancien résultat jusqu’à publication vérifiée du nouveau. | Avec deux traitements du même audio, vérifier le calcul demandé/effectif et le résultat ciblé. Annulation, échec prépublication et nettoyage interrompu conservent des états vrais et consultables. Réutiliser le contrat RTC existant. |
| 06 | Dupliquer vers un dossier géré par Whisper ; la copie devient une source indépendante et une nouvelle ligne non traitée, sans écrasement ni transcript. | Dupliquer deux fois, comparer contenus identiques et chemins distincts après réouverture. Un refus ou une copie interrompue laisse l’original et ses sorties intacts et ne crée pas de ligne disponible. |
| 07 | Confirmer explicitement l’effacement de l’original et la portée ; supprimer tous ses traitements, sorties et traces attribuables. En cas d’original absent, avertir et poursuivre si la portée complète est attestée. Si elle est incertaine, bloquer avant toute mutation. | Avec deux traitements dans plusieurs destinations de l’original externe et un audio indépendant de mêmes octets : annuler (aucun effet), puis confirmer (cibles exactes effacées, copie indépendante intacte). Tester une destination ancienne rattachée sans provenance suffisante : zéro mutation et motif clair. Vérifier scan/redémarrage, original absent avec portée complète, cible verrouillée avant démarrage, chemin remplacé après confirmation et interruption aux frontières intention/effet/ack/journal/compaction/rescan/redémarrage. Exposer la progression réelle et permettre une reprise explicite sans élargir la portée. |
| 08 | Configurer la destination dans Paramètres ; admissions futures l’utilisent sans réattribuer les traitements déjà admis. Le bouton d’accès aux Paramètres est visiblement agrandi par rapport au bouton actuel. | Changer/annuler au clavier et à la souris, rouvrir les réglages, comparer destination nouvelle et destination d’un travail antérieur. Le contrôle n’apparaît plus sur l’accueil ; comparer la taille du bouton Paramètres à la référence actuelle et vérifier son accès clavier. |
| 09 | Sans choix indépendant, Auto pour le calcul et Parakeet utilisable, sinon Turbo utilisable pour le modèle. Préserver séparément les choix explicites et conserver `FollowProbe` historique. Présenter des badges verts/rouges sans « Moteur effectif » ni « Calcul demandé » visible ; conserver des noms accessibles. | Tester les combinaisons modèle/calcul : aucun choix, seul modèle choisi, seul calcul choisi, les deux choisis ; Parakeet, Turbo seul et aucun moteur ; Auto, CPU, GPU compatible nommé. Vérifier que le badge indique le moteur disponible ou « Indisponible » **en rouge**, et que le badge calcul indique Auto, CPU ou le nom du GPU. Vérifier que `FollowProbe` garde le comportement historique, et l’absence des libellés visibles supprimés. Vérifier les résultats d’inspection périmés. |
| 10 | Démarrer le micro si modèle, source et état de l’application le permettent ; exposer une cause discriminante sinon. Le sélecteur de microphone et le bouton d’actualisation ont le même bleu que le contrôle d’import. Garder les mesures et retirer les quatre libellés techniques : « 64 bandes », « −120 à 0 dBFS/Hz », « 0 Hz jusqu’au Nyquist », « En attente d’une mesure microphone ». | Sur le binaire de remise et une combinaison modèle/worker/runtime qualifiée, vérifier source, capture, texte confirmé et sorties. Répéter modèle absent puis source absente ; vérifier le diagnostic, le style, le spectre réactif et l’absence explicite de chacun des quatre libellés. Comparer la teinte du sélecteur et de l’actualisation micro à celle du contrôle d’import. |

## 3. Modèle du domaine et frontières

### Entités

- **Source audio** : référence durable vers l’original et preuves de provenance/identité. Un chemin est une localisation, pas une identité durable ; un SHA établit le contenu lu, mais ne prouve pas que deux copies sont le même original.
- **Traitement** : source, destination attribuée à l’admission, nom d’affichage facultatif et générations de traitement. La ligne d’historique représente l’état métier ; les diagnostics d’opération restent séparés.
- **Génération** : tentative identifiable. Une publication relie la génération à des sorties vérifiées et à leur provenance. Les lignes importées non traitées conservent source et destination sans publication.
- **Opération destructive** : intention explicite contenant une portée de cibles figée, des preuves, un état de confirmation et une progression durable. Les cibles ont des états distincts : vérifiées, absentes, supprimées, encore présentes, inaccessibles ou identité divergente.

### Responsabilités par couche

| Couche | Responsabilité proposée |
|---|---|
| **A-01 — Présentation desktop** `whisper-desktop/src/ui` | Présenter les états, mesurer la géométrie de la carte et traduire un geste en intention. Aucun accès disque ou commande système depuis la vue. Un événement de dépôt admis ne déclenche pas de seconde tâche par réentrée UI. |
| **A-02 — Domaine/application** `whisper-core` | Domaine, politiques, admission, génération, portée et confirmation. Types/ports indépendants d’egui, Win32 et stockage concret. Chaque résultat d’effet est corrélé à l’opération et à la génération concernées. |
| **A-03 — Adaptateurs** `whisper-adapters` | Persistance structurée, archives, index de destinations, lecture bornée du TXT publié, copies vérifiées et effets fichiers. La première phrase est rattachée à la génération publiée lue. |
| **A-04 — Composition/Windows** desktop et adaptateurs Windows privés | Injecter catalogue et effets OS ; ouvrir une cible vérifiée via son chemin, sans assembler une commande libre. Les workers gardent leur protocole. |

Conserver le graphe existant : `desktop → adapters + core`, `adapters → core`, `worker-cpu → worker-common + core`, `worker-gpu → worker-common + core`, `worker-parakeet-cpu → core`, `worker-common → core`, `bootstrap → adapters + core`. Toute dépendance interne/externe nouvelle, changement de manifeste, code système ou étape de qualification doit avoir une autorisation précise avant implémentation. Le dépôt ciblé peut nécessiter du code système Windows, proposé séparément à la section 6 ; cette proposition n’est pas une autorisation. Les manifestes actuels et `Cargo.lock` sont la source de vérité pour la revue et la planification.

Les E/S disque restent hors du fil UI ; les canaux de commande/résultat restent bornés, leur saturation visible, et le canal d’arrêt micro est préservé. Toute réponse asynchrone porte l’identité d’opération/génération afin qu’un résultat obsolète ne modifie pas une sélection ou génération plus récente.

Preuves statiques de départ : historique et chemins optionnels (`crates/whisper-core/src/application/contracts.rs`, `crates/whisper-adapters/src/worker_ipc/runtime/import.rs`, `runtime/support.rs`, `archive/recovery.rs`), journal append-only (`crates/whisper-adapters/src/queue_store.rs`), identité et suppression via handle (`crates/whisper-adapters/src/windows_file_identity.rs`), politique de remplacement (`crates/whisper-adapters/src/worker_ipc/runtime/duplicates.rs`, [design de retraitement ciblé](design-retraitement-cible.md)), préférences (`crates/whisper-core/src/path_settings.rs`, `crates/whisper-desktop/src/ui/model/view/settings.rs`), catalogue et prérequis micro (`crates/whisper-desktop/src/root.rs`, `src/ui/model/view/microphone.rs`). Versions déclarées : `rust-toolchain.toml`, `Cargo.toml` et `Cargo.lock` (Rust 1.98.1, édition 2024, eframe/egui 0.35.0, winit 0.30.13, windows 0.62.2 selon l’inspection statique). Le design visuel existant est [cadré ici](plan-corrections-visuelles-ui-transcripteur-2026-11-24.md).

En cas de conflit, les demandes UI explicites acceptées dans cette session prévalent sur les formulations antérieures du brief visuel. Ainsi, VIS-C03 n’impose plus le bouton de dossier de sortie dans l’en-tête ; VIS-C02/04 conserve la bordure pointillée, qui suit le rectangle extérieur complet de la carte et ne crée pas une sous-zone ; le sous-cadre intérieur sombre autour du chemin et des commandes est supprimé. Le bouton Parcourir vert demandé prévaut sur une couleur historique générique. Les détails VIS compatibles (cartes bleues arrondies, CTA « Importer et transcrire », identité et ordre des éléments restants) continuent de s’appliquer. Le sélecteur et l’actualisation microphone reprennent explicitement le bleu visuel du bouton « Importer et transcrire ».

### Décisions techniques proposées

- **DEC-T01 — Persistance des traitements :** étendre le stockage structuré existant avec nom d’affichage, provenance de source, destination par admission et générations. Tenir un index versionné des destinations connues ; conserver un état préparé pour réconcilier une duplication interrompue.
- **DEC-T02 — Retraitement et suppression :** réutiliser admission et remplacement ciblé RTC pour le retraitement. La suppression en cascade est une opération distincte, confirmée et reprenable, sans successeur.
- **DEC-T03 — Dépôt ciblé :** si le point de dépôt n’est pas exposé à egui, étudier un adaptateur privé `IDropTarget` sur le HWND, avec hit-test depuis la géométrie courante. Suspendu à RISK-T02 et à l’autorisation requise.
- **DEC-T04 — Préférences :** ajouter l’origine explicite/défaut aux préférences nouvelles. Choisir les défauts modèle et calcul indépendamment. Préserver `FollowProbe` dans les profils anciens, car il peut représenter un choix manuel CPU ou GPU sans enregistrer lequel ; ne pas lui attribuer rétroactivement Auto, CPU ou GPU. Pour un Turbo ancien sans provenance, appliquer le nouveau défaut Parakeet s’il est disponible, sinon Turbo ; la décision utilisateur accepte le risque de remplacer un choix Turbo explicite impossible à distinguer d’un défaut matérialisé. Les profils sans modèle enregistré reçoivent aussi Parakeet puis Turbo. Auto s’applique au calcul seulement si l’absence d’une préférence calcul est établie.

## 4. Transitions et invariants

### Import et sélection (01–02)

Un dépôt simple dans la carte ou une sélection Parcourir choisit un fichier WAV/MP3. Dépôt hors carte, annulation de Parcourir, format refusé ou dépôt multiple conserve la sélection précédente. La file et l’admission actuelles gardent leurs règles ; l’utilisateur déclenche le traitement séparément. Une seule intention est consommée par geste.

### Nom et aperçu (03)

Enregistrer le nom modifie seulement les métadonnées d’affichage de ce traitement. En cas d’échec, conserver le dernier nom durable et l’indiquer. L’aperçu vient du TXT de la publication active ; fichier absent, vide, illisible ou d’une génération périmée ne fournit aucun extrait. La règle de frontière de phrase reste à trancher sous Q-BP-02.

### Ouverture (04)

Résoudre séparément la source audio originale et le dossier réel des résultats TXT/SRT de la publication demandée. Ne pas substituer une autre source, un ancien résultat ni un chemin par défaut en cas de cible absente ou ambiguë. Montrer un message actionnable sans texte technique superflu.

### Retraitement (05)

Capturer le traitement, la génération courante, le modèle et le calcul au moment de la demande. Réutiliser l’admission existante et le remplacement ciblé RTC. Préserver tous les résultats précédents jusqu’à publication vérifiée du successeur ; nettoyer seulement les sorties antérieures attribuées à la ligne. Une demande périmée, annulation ou erreur avant publication garde l’ancien. Après publication, le nouveau est consultable même si le nettoyage ancien reste incomplet ; montrer les restants et reprendre seulement sur action explicite, après revalidation. Si le traitement est une capture micro dont WAV source et résultats sont co-localisés, préserver l’original lors du retraitement.

### Duplication (06)

Créer la copie audio dans le stockage géré, sans collision et avec vérification de complétude ; ensuite seulement enregistrer une nouvelle source et une ligne non traitée. Un état préparé/réconciliable identifie une copie interrompue sans la présenter comme valide. Un rejeu de la même opération ne crée pas un second doublon ; une demande distincte le peut. La ligne dupliquée n’hérite ni du transcript ni de l’identité de source de l’original.

### Suppression en cascade (07)

1. Résoudre l’original, les traitements le référençant, leurs générations, les destinations connues, états récupérables et copies appartenant à cette source. Ne pas utiliser l’égalité SHA seule. Si une classe de destinations ou références peut manquer, ou si sa provenance est incertaine, bloquer avant confirmation et avant toute mutation. Un ancien dossier peut être rattaché pour examen, mais un chemin seul n’est pas une preuve.
2. Verrouiller dans un ordre déterministe les destinations visées et réserver la source contre toute admission, publication ou récupération concurrente. Préparer le plan complet avec chemins, identités et destinations attestés, puis le persister comme `AwaitingConfirmation` avant de présenter la confirmation explicite « l’audio original sera effacé », même si son chemin est hors stockage Whisper. La confirmation n’est proposée qu’après persistance réussie. Cette réservation n’autorise aucun effet destructif.
3. Si l’utilisateur annule, ferme le dialogue ou ne confirme pas, persister `Cancelled`/`Abandoned`, libérer toutes les réservations et supprimer le plan provisoire ; ne déclencher aucune mutation. Au démarrage, tout `AwaitingConfirmation` sans confirmation durable est automatiquement abandonné avant l’admission d’autres opérations, sans rejeu ni dialogue implicite, puis ses réservations sont libérées. Si cette clôture durable échoue, bloquer les opérations concurrentes sur cette source et afficher une erreur récupérable ; ne jamais transformer l’intention en confirmation.
4. Après confirmation, refaire un préflight de toutes les cibles et de la portée avant le premier effet. Un fichier remplacé au même chemin, une destination devenue incertaine, une cible verrouillée ou un conflit d’identité interdit le démarrage de toute la passe. Persister ensuite l’intention par cible et la portée confirmée avant l’effet correspondant ; ne jamais continuer vers d’autres cibles si une divergence pré-effet est connue.
5. Effacer l’objet vérifié via la primitive Windows d’identité fichier disponible. Distinguer absence confirmée, refus d’accès et identité divergente. Si l’original est absent, avertir et poursuivre uniquement si la portée complète reste attestée.
6. Enregistrer durablement l’intention avant chaque effet et l’observation après. Au redémarrage, réconcilier toute intention confirmée sans accusé : cible absente = absence constatée, sans prétendre que l’application l’a effacée ; même identité encore présente = arrêt jusqu’à action explicite et nouvelle confirmation ; identité différente = blocage sans toucher la cible. Reprise limitée aux cibles confirmées initialement puis revalidées.
7. Pendant l’opération, projeter l’état durable par cible : les cibles terminées ne sont plus présentées comme traitements actifs, et les cibles restantes gardent leur statut d’échec/reprise visible. Ne pas poser un tombstone global qui cacherait ces restants. Une fois toutes les cibles clôturées, écrire durablement les tombstones de clôture, puis compacter journaux/index sans les éléments ciblés. Commuter vers la nouvelle version par un protocole récupérable laissant toujours disponible l’ancienne version ou la nouvelle complète. Au redémarrage, lire l’état d’opération avant les archives et masquer seulement les cibles clôturées ; celles en cours restent visibles. Ne retirer l’état d’opération qu’après rescan concluant et preuve que la version active ne contient plus les références ciblées. Préserver toutes les entrées non ciblées.

La cascade multi-fichiers n’est pas transactionnelle. Toute erreur conserve un état consultable exact. La portée incertaine, y compris lorsque l’original est déjà absent, bloque avant la première mutation ; aucun effacement partiel silencieux. Une interruption après mutation conserve l’état de l’opération et rend les éléments restants visibles. Si l’original manque et que la portée complète est attestée, avertir puis poursuivre la purge complète des références prouvées.

### Destination, modèle et microphone (08–10)

- Le changement de sortie ne modifie que les admissions futures ; chaque traitement garde sa destination déjà attribuée.
- Distinguer les origines modèle/calcul, disponibilité par parcours, calcul demandé et backend effectif. Les inspections asynchrones périmées sont ignorées. Appliquer les défauts indépendamment : Auto si préférence de calcul absente ; Parakeet utilisable, puis Turbo utilisable, si préférence modèle absente. Appliquer aussi le défaut Parakeet aux Turbo enregistrés sans provenance, conformément à DEC-T04. Conserver `FollowProbe` historique sans le remapper ; seuls les profils dont l’absence de préférence de calcul est démontrée reçoivent Auto.
- Le bouton micro vérifie indépendamment modèle/artefact, source choisie, destination et état d’activité. Une cause non disponible est exposée au lieu d’un simple bouton gris. Le calcul visuel du spectre reste en marche même si ses annotations sont cachées. La qualification dans la fenêtre et sur la remise reste à l’utilisateur.

## 5. Diagnostic statique de disponibilité des moteurs

L’utilisateur a rapporté que l’exécutable lancé ne proposait aucun moteur. Le corpus ne rattache pas cet EXE à un profil Cargo déterminé ; `crates/whisper-desktop/Cargo.toml` déclare `default = []` et une feature distincte `personal-install`, tandis que `crates/whisper-desktop/src/root.rs` choisit conditionnellement la racine de modèles selon cette feature. Les sources établissent donc des chemins possibles, pas le profil ou les ressources du binaire remis. Le catalogue exige un modèle présent ; le chemin du runtime Parakeet dépend lui aussi du profil et de ses ressources. Un catalogue vide est une hypothèse plausible pour l’état observé, pas une cause démontrée.

Avant toute remise, le profil doit être choisi explicitement dans un lot autorisé. Vérifier les chemins réellement consommés, modèle(s), workers et DLL attendus pour ce profil, et remettre un lanceur si nécessaire. **Qualification de remise et fenêtre Windows : NOT RUN.**

## 6. Risques, inconnues et décisions nécessaires

### Décision Q-BP-01 — couverture des anciennes références à l’audio (STRUCTURING, résolue)

Les historiques actuels sont scannés par racine de destination ; certaines entrées exposent des chemins optionnels. Une archive peut prouver un chemin et le SHA observé sans prouver l’objet source initial. Un index futur couvrirait les destinations enregistrées, mais ne retrouve pas automatiquement les anciennes destinations non connues ni la provenance manquante. Le SHA, le nom voisin et l’absence dans la vue courante ne prouvent pas la cascade exhaustive.

**Décision utilisateur du 25 novembre 2026 :** bloquer la suppression si la cascade est incertaine. Un ancien dossier peut être rattaché puis examiné ; le rattachement du chemin seul ne suffit pas. Tant que les références complètes ne sont pas attestées, ne pas confirmer ni effectuer de suppression partielle. Si l’original est réellement absent mais que la portée complète est attestée, avertir puis poursuivre la purge complète.

### RISK-T02 — dépôt ciblé dans la carte (PARTIAL, BLOQUANT)

Winit reçoit le point OLE mais `egui-winit` ne le restitue pas à la vue et la configuration actuelle peut désactiver le gestionnaire générique. Les bindings locaux comprennent OLE/COM, mais le branchement au HWND, thread STA, intégration eframe/Glow, DPI et révocation ne sont pas qualifiés ensemble. Architecture candidate : désactiver le gestionnaire générique et utiliser un `IDropTarget` privé sur le HWND, convertir le point en coordonnées client et comparer avec la géométrie courante de la carte ; refuser si la géométrie est périmée ou indisponible. Risque de callback après destruction et traitement multiple à contrôler.

Trois builds de faisabilité gardés ont échoué avec Cargo 101 avant compilation : Cargo demande une mise à jour de `spikes/ui-drop-harness/Cargo.lock` malgré `--locked`. L’analyse statique du troisième essai trouve 317 entrées uniques toutes atteignables, aucune arête non résolue et aucune dépendance externe absente du lock racine ; les seules différences d’arêtes sont `accesskit` et `accesskit_winit`, absents du manifeste harness. Aucune correction du lock n’a été démontrée. Aucun téléchargement n’a eu lieu ; aucun exécutable n’a été produit ou lancé. Dépôt intérieur/extérieur, unicité d’événement, redimensionnement/DPI et fermeture/réouverture : **NOT RUN**. La faisabilité et le cycle de vie OLE restent non démontrés.

### Q-BP-02 — détails réversibles (DETAIL)

La première phrase est le premier segment non vide se terminant par `.`, `?` ou `!` ; si aucun signe terminal n’existe, utiliser la première ligne non vide. Limiter l’extrait à la largeur disponible avec ellipse sans modifier le transcript. Les abréviations peuvent donc écourter l’aperçu ; c’est un détail de présentation réversible. Fixer les couleurs exactes lors du choix visuel, sans inventer de seuil d’acceptation.

### Décision Q-BP-03 — migration de `FollowProbe` (STRUCTURING, résolue)

Un ancien `FollowProbe` peut provenir d’un choix CPU ou GPU, mais l’enregistrement ne précise pas lequel. **Décision utilisateur du 25 novembre 2026 :** préserver `FollowProbe` pour ne pas remplacer un choix manuel potentiellement perdu. Auto est appliqué uniquement lorsque l’absence d’une préférence calcul est démontrée.

### RISK-T03 — exécutable et ressources moteur

Le diagnostic de la section 5 est statique et compatible avec le symptôme, mais ne constitue ni diagnostic complet ni qualification de recette. Le modèle/worker/runtime réellement consommés, la disponibilité Parakeet et l’état microphone dans la fenêtre restent à confirmer sur l’exécutable destiné à l’utilisateur.

## 7. Traçabilité

| Produit | Exigence | Domaine | Architecture / risque |
|---|---|---|---|
| BP-01 | REQ/UC/AC-01 | D-01 | A-01 |
| BP-02 | REQ/UC/AC-02 | D-02 | A-01, A-04, RISK-T02 |
| BP-03 | REQ/UC/AC-03 | D-03 | A-02, A-03, Q-BP-02 |
| BP-04 | REQ/UC/AC-04 | D-04 | A-02, A-03, A-04 |
| BP-05 | REQ/UC/AC-05 | D-05 | A-02, A-03, DEC-T02 |
| BP-06 | REQ/UC/AC-06 | D-06 | A-02, A-03, DEC-T01 |
| BP-07 | REQ/UC/AC-07 | D-07 | A-02, A-03, DEC-T01/02, Q-BP-01 |
| BP-08 | REQ/UC/AC-08 | D-08 | A-01, A-02 |
| BP-09 | REQ/UC/AC-09 | D-09 | A-01, A-02, A-04, DEC-T04, Q-BP-03 |
| BP-10 | REQ/UC/AC-10 | D-10 | A-01, A-02, A-04, RISK-T03 |

## 8. Limites de preuve et suite

Les sources statiques établissent les points d’extension proposés, mais pas le fonctionnement, la sûreté du cycle de vie Windows, les résultats de suppression, les moteurs de la remise ni la conformité visuelle. Les trois builds de faisabilité du harness sont **FAILED** sous `--locked` ; les tests produit, tests de fenêtre et preuve de dépôt restent **NOT RUN**. Ce design n’autorise aucune écriture de code produit, téléchargement, nouvelle campagne Cargo ou remise d’un nouvel EXE.

Suite : DR-09 est spécifié dans AC-02 et les priorités visuelles ci-dessus ; DR-02 demeure PARTIAL et bloque DESIGN READY jusqu’à un build guardé et une preuve d’intégration du dépôt dans la fenêtre. Le diagnostic Cargo requiert une nouvelle décision si une voie compatible doit changer. Tout plan d’implémentation dépendra d’un design READY et de l’autorisation d’élaborer le plan. Toute implémentation nécessitera ensuite son propre accord écrit précis et le routage prévu vers `rust_implementer`.
