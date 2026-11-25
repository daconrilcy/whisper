Avancée : le cadrage produit, les exigences et l’architecture candidate sont réunis pour revue.
Blocage : la suppression exhaustive des anciens traitements et la faisabilité du dépôt Windows restent à confirmer.
Décision : DESIGN DRAFT ; aucune implémentation ni campagne n’est autorisée par ce document.

# DESIGN — Interface et gestion des traitements audio

**Date :** 25 novembre 2026  
**Statut :** DRAFT — soumis à revue indépendante  
**Périmètre visé :** évolution de l’application Windows Whisper existante, worktree `C:/wt/ui-transcriber-impl`, branche `codex/ui-transcriber-impl`.  
**Base examinée :** `2771b2afe3394804873439314e560cbef7446bdf` et modifications locales présentes au cadrage.  
**Autorité :** demande et décisions écrites de l’utilisateur dans la session du 25 novembre 2026. Le « ok go » autorise ce cadrage, pas le code.

## 1. Objectif et décisions produit

L’utilisateur importe un WAV/MP3 ou enregistre sa voix, puis retrouve et gère ses traitements depuis l’historique. L’interface doit être utilisable, rendre les moteurs et le calcul compréhensibles, et garder l’audio source et les sorties correctement attribués. Le traitement reste local et conserve les parcours existants de transcription, de capture par blocs confirmés et de publication.

Décisions acquises :

- Les cartes Import et Microphone ont la même hauteur au repos côte à côte ; couleurs plus vives et boutons contrastés. La zone d’import accepte un WAV/MP3 déposé directement ; le déclenchement du traitement reste une action explicite.
- Le chemin d’import est affiché dans un champ plus haut, bleu foncé, sans bordure blanche, avec le libellé à gauche ; Parcourir est vert avec davantage de padding. Le sous-cadre inutile est retiré. Les lignes d’historique n’affichent plus les métadonnées techniques.
- Le nom d’affichage est indépendant du nom de fichier. Il reprend ce dernier par défaut et l’utilisateur peut le modifier. Quand un transcript exploitable existe, afficher un aperçu de sa première phrase.
- Les actions de chaque traitement sont : supprimer, ouvrir l’audio original, ouvrir le dossier TXT/SRT, retraiter avec le moteur et le calcul sélectionnés, dupliquer l’audio dans un dossier géré par Whisper en créant un traitement distinct non traité.
- Supprimer demande toujours confirmation en précisant que l’original sera effacé. La suppression vise tous les traitements qui référencent ce même original et leurs sorties attribuables. Si l’original manque, avertir puis poursuivre le nettoyage des références attribuables. Si plusieurs traitements partagent l’audio, les supprimer tous. Les copies d’octets identiques mais créées comme sources indépendantes ne sont pas les mêmes originaux.
- Le réglage du dossier de sortie quitte l’écran principal et se trouve dans Paramètres. Le bouton Paramètres est agrandi.
- Sans préférence explicite, choisir le calcul Auto et Parakeet s’il est disponible pour le parcours ; sinon choisir Whisper large-v3-turbo s’il est utilisable. Préserver les préférences explicites démontrées. Afficher la disponibilité moteur et le calcul dans des badges colorés avec des noms accessibles. Si aucun moteur n’est utilisable, afficher « Indisponible ». Pour un GPU sélectionné et compatible, afficher son nom. Auto garde la politique existante de choix GPU compatible puis CPU.
- Le microphone est démarrable quand ses prérequis sont réunis ; expliquer le prérequis manquant. La liste et l’actualisation micro reprennent le bleu du contrôle d’import. Les mentions techniques de spectre précisées par la demande sont masquées, mais la mesure reste active.

Les choix visuels exacts et les libellés d’erreur sont laissés à l’implémentation de présentation, sous réserve de respecter la direction et les critères ci-dessous.

## 2. Exigences, parcours et critères d’acceptation

Les identifiants REQ/UC/AC reprennent le même suffixe que BP. Toute validation Windows ou produit indiquée ci-dessous reste **NOT RUN** pendant le cadrage.

| ID | Exigence et parcours | Critère d’acceptation |
|---|---|---|
| 01 | Rendre les couleurs plus lumineuses, renforcer le contraste boutons/fond et égaliser les cartes au repos. Redimensionner, défiler et parcourir les contrôles au clavier. | Dans la fenêtre réelle à 1536×864 unités logiques, comparer la hauteur des cartes et la direction colorée à la référence. Vérifier 1024×720, minimum 960×640 et 100/150/200 % lorsque réalisables, l’empilement sous 1200 unités, le défilement, Tab/Maj+Tab et l’arrêt micro accessible. |
| 02 | Déposer ou parcourir sélectionne un seul WAV/MP3 ; le traitement ne commence qu’après l’action existante. Annuler conserve la sélection ; dépôt hors zone, multiple ou format refusé ne remplace pas le choix. | Depuis l’Explorateur, vérifier WAV et MP3 sur la carte, puis hors carte, format refusé et dépôt multiple. Vérifier la sélection, l’absence de tâche avant action et la conservation sur rejet. Vérifier les dimensions/styles demandés du champ et du bouton. |
| 03 | Afficher un nom par défaut, persister le nom d’affichage sans renommer l’audio et présenter la première phrase lorsque disponible. | Renommer, fermer/réouvrir, comparer nom affiché et nom/chemin réels ; vérifier l’aperçu sur transcript à deux phrases. Sans TXT exploitable, aucun aperçu inventé ; garder les statuts d’erreur utiles. |
| 04 | Ouvrir l’original et le dossier réel des résultats attribués, avec message utile si absent ou inaccessible. | Audio et résultats dans des dossiers séparés : vérifier la cible de chacune des actions. Avec cible absente, aucune ouverture de substitution. |
| 05 | Retraiter uniquement le traitement choisi avec modèle/calcul demandés. Garder l’ancien résultat jusqu’à publication vérifiée du nouveau. | Avec deux traitements du même audio, vérifier le calcul demandé/effectif et le résultat ciblé. Annulation, échec prépublication et nettoyage interrompu conservent des états vrais et consultables. Réutiliser le contrat RTC existant. |
| 06 | Dupliquer vers un dossier géré par Whisper ; la copie devient une source indépendante et une nouvelle ligne non traitée, sans écrasement ni transcript. | Dupliquer deux fois, comparer contenus identiques et chemins distincts après réouverture. Un refus ou une copie interrompue laisse l’original et ses sorties intacts et ne crée pas de ligne disponible. |
| 07 | Confirmer explicitement l’effacement de l’original et la portée ; supprimer tous ses traitements, sorties et traces attribuables. En cas d’original absent, avertir et poursuivre sur les éléments prouvés. | Avec deux traitements de l’original externe et un audio indépendant de mêmes octets : annuler (aucun effet), puis confirmer (cibles exactes effacées, copie indépendante intacte). Vérifier scan/redémarrage, original absent, résultat verrouillé, chemin remplacé après confirmation et interruption après une première suppression. Exposer la progression réelle et permettre une reprise explicite sans élargir la portée. |
| 08 | Configurer la destination dans Paramètres ; admissions futures l’utilisent sans réattribuer les traitements déjà admis. | Changer/annuler au clavier et à la souris, rouvrir les réglages, comparer destination nouvelle et destination d’un travail antérieur. Le contrôle n’apparaît plus sur l’accueil. |
| 09 | Sans choix, Auto+Parakeet utilisable, sinon Turbo utilisable. Préserver choix explicite et distinguer disponibilité, calcul demandé et moteur effectif. | Profils sans choix avec Parakeet, Turbo seul et aucun moteur ; profils avec choix explicite ; Auto, CPU, GPU compatible nommé. Le cas sans moteur montre le badge rouge « Indisponible ». Vérifier que les résultats d’inspection périmés ne remplacent pas un choix plus récent. |
| 10 | Démarrer le micro si modèle, source et état de l’application le permettent ; exposer une cause discriminante sinon. Garder les mesures et retirer les textes techniques demandés. | Sur le binaire de remise et une combinaison modèle/worker/runtime qualifiée, vérifier source, capture, texte confirmé et sorties. Répéter modèle absent puis source absente ; vérifier le diagnostic, le style, le spectre réactif et l’absence des mentions demandées. |

## 3. Modèle du domaine et frontières

### Entités

- **Source audio** : référence durable vers l’original et preuves de provenance/identité. Un chemin est une localisation, pas une identité durable ; un SHA établit le contenu lu, mais ne prouve pas que deux copies sont le même original.
- **Traitement** : source, destination attribuée à l’admission, nom d’affichage facultatif et générations de traitement. La ligne d’historique représente l’état métier ; les diagnostics d’opération restent séparés.
- **Génération** : tentative identifiable. Une publication relie la génération à des sorties vérifiées et à leur provenance. Les lignes importées non traitées conservent source et destination sans publication.
- **Opération destructive** : intention explicite contenant une portée de cibles figée, des preuves, un état de confirmation et une progression durable. Les cibles ont des états distincts : vérifiées, absentes, supprimées, encore présentes, inaccessibles ou identité divergente.

### Responsabilités par couche

| Couche | Responsabilité proposée |
|---|---|
| `whisper-desktop/src/ui` | Présenter les états, mesurer la géométrie de la carte et traduire un geste en intention. Aucun accès disque ou commande système depuis la vue. Un événement de dépôt admis ne déclenche pas de seconde tâche par réentrée UI. |
| `whisper-core` | Domaine, politiques, admission, génération, portée et confirmation. Types/ports indépendants d’egui, Win32 et stockage concret. Chaque résultat d’effet est corrélé à l’opération et à la génération concernées. |
| `whisper-adapters` | Persistance structurée, archives, index de destinations, lecture bornée du TXT publié, copies vérifiées et effets fichiers. La première phrase est rattachée à la génération publiée lue. |
| Composition desktop et adaptateurs Windows privés | Injecter catalogue et effets OS ; ouvrir une cible vérifiée via son chemin, sans assembler une commande libre. Les workers gardent leur protocole. |

Conserver le graphe de dépendances existant (`desktop → core + adapters`, `adapters → core`, workers → `worker-common + core`). Toute dépendance interne/externe nouvelle, changement de manifeste, code système ou étape de qualification doit avoir une autorisation précise avant implémentation. Le dépôt ciblé peut nécessiter du code système Windows, proposé séparément à la section 6 ; cette proposition n’est pas une autorisation.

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

1. Résoudre l’original, les traitements le référençant, leurs générations, les destinations connues, états récupérables et copies appartenant à cette source. Ne pas utiliser l’égalité SHA seule.
2. Vérifier qu’aucun traitement actif ou admission concurrente ne change la portée. Figer les chemins et identités attestés, puis afficher la portée et demander confirmation explicite « l’audio original sera effacé », même si son chemin est hors stockage Whisper.
3. Après confirmation, revalider les identités et la provenance et sérialiser avec admissions/publications/reprises. Un fichier remplacé au même chemin, une destination incertaine, une cible verrouillée ou un conflit d’identité arrête la passe avant la mutation concernée et oblige à présenter le nouvel état/confirmation nécessaire.
4. Effacer l’objet vérifié via la primitive Windows d’identité fichier disponible. Distinguer absence, refus d’accès et cible disparue. Si l’original est absent, avertir et poursuivre uniquement pour les sorties et historiques attestés.
5. Persister progression et restants. Après erreur partielle, ne pas prétendre à une suppression complète ni inventer la restauration des éléments déjà effacés. Proposer reprise explicite, nouvelle confirmation et revalidation bornée aux restants de la portée initiale.
6. À la clôture, purger les références d’historique, index, file, réservations, snapshot et récupération attribuables, tout en préservant les éléments non ciblés. Une simple entrée Remove dans le journal append-only ne suffit pas. Rescan et redémarrage doivent laisser les lignes supprimées absentes.

La cascade multi-fichiers n’est pas transactionnelle. Toute erreur conserve un état consultable exact. Si l’exhaustivité historique ne peut pas être prouvée, le comportement reste soumis à Q-BP-01 ; aucun effacement partiel silencieux.

### Destination, modèle et microphone (08–10)

- Le changement de sortie ne modifie que les admissions futures ; chaque traitement garde sa destination déjà attribuée.
- Distinguer origine de préférence, disponibilité par parcours, calcul demandé et backend effectif. Les inspections asynchrones périmées sont ignorées. Si le choix Parakeet/Turbo par défaut est réellement absent, appliquer Auto+Parakeet utilisable, puis Turbo utilisable. Préserver prudemment les préférences anciennes ambiguës et ne pas réinterpréter `FollowProbe` comme CPU ou GPU choisi par l’utilisateur.
- Le bouton micro vérifie indépendamment modèle/artefact, source choisie, destination et état d’activité. Une cause non disponible est exposée au lieu d’un simple bouton gris. Le calcul visuel du spectre reste en marche même si ses annotations sont cachées. La qualification dans la fenêtre et sur la remise reste à l’utilisateur.

## 5. Diagnostic statique de disponibilité des moteurs

L’exécutable de recette rapporté ne proposait aucun moteur. L’inspection statique fournie par l’architecture indique que ce binaire a le profil `default` seul ; son catalogue pointe vers `<worktree>\models`, absent au relevé, alors que `C:\dev\whisper\models` contient les noms de modèles attendus. L’UI du microphone requiert un artefact modèle sélectionné. Parakeet hors profil `personal-install` dépend aussi de `PARAKEET_L2_RUNTIME_ROOT` et des ressources effectives. Le profil personnel n’a pas ses ressources sous `%LOCALAPPDATA%\Whisper` au relevé. Ces faits rendent plausible le lien entre catalogue vide et bouton micro inactif ; ils ne prouvent pas la cause complète, les chemins de runtime du binaire remis ni le fonctionnement après correction.

Avant toute remise, le profil doit être choisi explicitement dans un lot autorisé. Vérifier les chemins réellement consommés, modèle(s), workers et DLL attendus pour ce profil, et remettre un lanceur si nécessaire. **Qualification de remise et fenêtre Windows : NOT RUN.**

## 6. Risques, inconnues et décisions nécessaires

### Q-BP-01 — couverture des anciennes références à l’audio (STRUCTURING)

Les historiques actuels sont scannés par racine de destination ; certaines entrées exposent des chemins optionnels. Une archive peut prouver un chemin et le SHA observé sans prouver l’objet source initial. Un index futur couvrirait les destinations enregistrées, mais ne retrouve pas automatiquement les anciennes destinations non connues ni la provenance manquante. Le SHA, le nom voisin et l’absence dans la vue courante ne prouvent pas la cascade exhaustive.

**Question à l’autorité produit :** pour une ancienne classe d’entrées dont l’application ne peut pas prouver qu’elle a retrouvé toutes les références, bloquer la suppression jusqu’à vérification (avec rattachement possible des anciennes destinations) ou autoriser l’effacement partiel des seuls éléments prouvés avec avertissement explicite ? **Recommandation : bloquer la suppression complète et permettre d’abord le rattachement/vérification ; ne jamais présenter une cascade partielle comme complète.** La réponse utilisateur est attendue.

### RISK-T02 — dépôt ciblé dans la carte (PARTIAL)

Winit reçoit le point OLE mais `egui-winit` ne le restitue pas à la vue et la configuration actuelle peut désactiver le gestionnaire générique. Les bindings locaux comprennent OLE/COM, mais le branchement au HWND, thread STA, intégration eframe/Glow, DPI et révocation ne sont pas qualifiés ensemble. Architecture candidate : désactiver le gestionnaire générique et utiliser un `IDropTarget` privé sur le HWND, convertir le point en coordonnées client et comparer avec la géométrie courante de la carte ; refuser si la géométrie est périmée ou indisponible. Risque de callback après destruction et traitement multiple à contrôler.

Proposition d’étape de faisabilité isolée : au plus 30 minutes sur WAV synthétique, après autorisation précise couvrant exécution, APIs Windows et artefacts. Essayer dépôt dedans/dehors, changement d’échelle/fenêtre et fermeture/réouverture ; observer un seul événement et la bonne cible. **NOT RUN.** Cette proposition n’autorise ni spike ni code système.

### Q-BP-02 — détails réversibles (DETAIL)

Fixer la règle de segmentation de la première phrase (ponctuation absente, abréviation et extrait long) avant AC-03 final. Fixer les couleurs exactes ou leur seuil seulement si la revue visuelle l’exige ; ne pas inventer de seuil d’acceptation. Ces choix restent réversibles.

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
| BP-09 | REQ/UC/AC-09 | D-09 | A-01, A-02, A-04, DEC-T04 |
| BP-10 | REQ/UC/AC-10 | D-10 | A-01, A-02, A-04, RISK-T03 |

## 8. Limites de preuve et suite

Les sources statiques établissent les points d’extension proposés, mais pas le fonctionnement, la sûreté du cycle de vie Windows, les résultats de suppression, les moteurs de la remise ni la conformité visuelle. Tests produit, tests de fenêtre, campagne Cargo et spike Windows : **NOT RUN**. Ce design ne change aucune préférence existante et n’autorise aucune écriture de code, modification de manifestes, téléchargement, compilation, exécution de spike ou remise d’un nouvel EXE.

Suite : fermer Q-BP-01 et Q-BP-02 selon les décisions produit utiles, corriger le candidat après revue indépendante, puis demander une revue de design. Le statut READY et tout plan d’implémentation dépendront de la fermeture des réserves et d’une autorisation distincte d’élaborer le plan. Toute implémentation nécessitera ensuite son propre accord écrit précis et le routage prévu vers `rust_implementer`.
