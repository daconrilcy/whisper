Avancée : assemblage Windows L7 prêt pour la recette manuelle.
Blocage : résultats dans la fenêtre Windows à renseigner par l’utilisateur.
Décision : exécuter les dix contrôles sur le même EXE, identifié à la fin de cette fiche.

# Recette Windows L7 — Interface Whisper

Ouvre [Lancer-Whisper.cmd](../../target/parakeet-tests/ui-transcriber-impl/recette-l7/Lancer-Whisper.cmd). Les réglages, l’historique et les destinations sont isolés dans `recette-l7`. Utilise exclusivement les [audios fournis](../../target/parakeet-tests/ui-transcriber-impl/recette-l7/audios-test) pour les manipulations sur les fichiers. Garde la cascade pour la fin. Pour chaque ligne, note **OK**, **KO** ou **non testé**, avec le symptôme ou une capture si nécessaire.

| Critère | Essai et résultat attendu |
|---|---|
| AC-01 · Fenêtre et clavier | À 1536×864 unités logiques, les cartes au repos ont la même hauteur. Essaie ensuite 1024×720 puis 960×640, avec l’échelle Windows à 100, 150 et 200 % selon l’écran. Sous 1200 unités les cartes s’empilent. Vérifie le défilement, Tab/Maj+Tab et l’accès à l’arrêt micro. |
| AC-02 · Import | Dépose `voix-fr.mp3` et un WAV successivement sur le titre, une marge, le champ et les boutons de la carte. Chaque dépôt sélectionne un seul fichier et attend le clic **Importer et transcrire**. Hors carte, en dépôt multiple ou avec `format-refuse.txt`, la sélection reste inchangée. Même résultat en annulant **Parcourir**. Vérifie le champ bleu foncé sans bordure blanche, son libellé à gauche, le bouton vert et l’absence de sous-cadre sombre. |
| AC-03 · Historique | Importe `voix-fr.mp3` et renomme sa ligne. Ferme et relance Whisper. Le libellé reste et le nom réel du fichier ne change pas. Vérifie que l’aperçu s’arrête à la première phrase du TXT et que les métadonnées techniques ne figurent pas sur la ligne. |
| AC-04 · Ouverture | Sur la ligne MP3, ouvre l’original et les résultats. L’audio se trouve dans `audios-test` et les sorties dans la destination d’admission. Pour le cas audio absent, ferme le lecteur puis renomme temporairement le MP3 de ce bac hors de Whisper. Vérifie le message à l’ouverture depuis l’historique, puis rétablis son nom. |
| AC-05 · Retraitement | Transcris `audio-a-retraiter.wav` dans deux destinations, puis retraite une seule ligne avec l’autre moteur ou un autre mode de calcul. Vérifie le calcul effectif, le remplacement de la bonne publication et la conservation de l’autre. Annule un essai en cours et vérifie que la publication précédente reste lisible. |
| AC-06 · Duplication | Duplique deux fois une ligne publiée. Après relance, les deux nouvelles lignes restent non traitées, sans TXT/SRT. Leurs audios ont des chemins distincts et le même contenu que l’original. |
| AC-07 · Suppression | Transcris `original-a-supprimer.wav` dans deux destinations sous le bac, puis transcris `copie-a-conserver.wav`. Sur l’original, annule une première confirmation et vérifie l’absence d’effet. Confirme ensuite l’effacement annoncé. Les deux traitements, leurs sorties et l’original disparaissent. La copie et sa ligne restent visibles après relance. |
| AC-08 · Destination | Dans **Paramètres**, vérifie l’accès au dossier de sortie au clavier et à la souris. Crée au besoin `sorties-b` dans le dossier L7 pour AC-05 et AC-07. Annule un premier changement, puis enregistre le second. Les prochaines admissions utilisent la nouvelle destination. Les anciens traitements ouvrent leurs résultats dans leur destination d’origine. |
| AC-09 · Moteur et calcul | Au premier lancement, relève le modèle proposé et le choix Auto. Essaie Parakeet et Turbo, CPU et GPU, puis referme et rouvre. Les choix explicites persistent. En GPU, vérifie le nom de la carte dans le badge de calcul. Les libellés « Moteur effectif » et « Calcul demandé » sont absents. |
| AC-10 · Micro | Choisis ta source, actualise puis vérifie le spectre. Dicte deux phrases et arrête la capture. Vérifie le texte, le passage de **Démarrer** à **Arrêter** puis le retour à **Démarrer**, la publication dans l’historique et les sorties WAV/TXT/SRT. Vérifie les commandes bleues et l’absence des quatre libellés techniques du spectre. |

Les variantes d’interruption de la cascade et les contrôles de compatibilité des anciens réglages sont suivis dans la validation automatique. Pour les cas matériels négatifs, relève le diagnostic si une source sélectionnée devient indisponible. Le scénario sans moteur utilise uniquement un profil de test distinct s’il est exécuté. [Critères détaillés AC-01 à AC-10](design-interface-traitements-ui-2026-11-25-revision2.md#2-exigences-parcours-et-critères-dacceptation)

## Assemblage vérifié

Profil Cargo `personal-install`, branche `codex/ui-transcriber-impl` à partir de `4aac6f89` avec les changements UI présents dans le worktree. Le lanceur résout les deux workers Turbo à côté de l’EXE et les deux workers Parakeet, quatorze DLL et deux modèles sous le LOCALAPPDATA isolé. Les empreintes des vingt ressources correspondent à la référence locale. [Empreintes des fichiers remis](../../evidence/ui-transcriber-l7-20261127/ressources-sha256.tsv)

EXE `app/whisper-desktop-l7.exe`, SHA-256 `5c692911a74a544f2b28fa4644fd607e2c136f4f477851579cf3cb35c1867f4f`.

La garde, le format, la suite N1 (1 115 réussites, 0 échec, 129 ignorés), les tests du desktop personnel, les trois suites workers CPU, Clippy structurel et le contrôle des imports PE du desktop sont passés. Ces résultats portent sur les contrôles automatisés. Les observations dans la fenêtre et sur le matériel restent à renseigner. [Journal N1](../../evidence/ui-transcriber-l7-20261127/scratch/20261127T220329206-406f2dbe9e664ad7871bf0674daeae0e/cargo-command.stdout.log)
