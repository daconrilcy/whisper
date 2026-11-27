Avancée : le retrait des trois DLL CUDA des copies de test T32 est confirmé.
Blocage : aucun écart constaté dans les contrôles après retrait.
Décision : clôturer le nettoyage sur les trois chemins ci-dessous.

# Retrait des copies CUDA T32

Le 28 novembre 2026, la vérification après exécution par l’utilisateur confirme l’absence de `cublasLt64_12.dll` aux trois chemins suivants, sous `C:/wt/distcpu-l2-reprise/target/parakeet-tests/cpu-distribution-x64-20261115`.

- `recette-t32-message-fix-20261117/copie/app/cublasLt64_12.dll`
- `recette-t32-cpu-fix-20261117/copy/app/cublasLt64_12.dll`
- `recette-l3-20261117/t32-copy/app/cublasLt64_12.dll`

Les 37 DLL réelles conservées ont gardé leur identité NTFS, leur nombre de liens et leur empreinte SHA-256. Les 49 chemins restants de l’inventaire ont été contrôlés, y compris les liens supplémentaires et les fixtures synthétiques. Les trois ZIP de preuve T32 préservant les journaux et les deux inventaires ont gardé leurs empreintes. Ils sont conservés sous `C:/wt/ui-transcriber-impl/evidence/tri-dll-cuda-t32-20261128`.

Les empreintes de l’EXE final, de son lanceur et de sa DLL CUDA correspondent à celles de la recette validée. Les trois copies retirées représentaient 1,87 Gio de contenu. Le volume C affichait 386,76 Gio libres lors du contrôle. [Validation Windows de l’EXE final](complement-validation-windows-ui-main-04eacaae-2026-11-27.md)
