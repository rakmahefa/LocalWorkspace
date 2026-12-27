# Préparer la chaîne Rattle

Le socle de compilation est une proposition à valider : aucun build n'a encore été exécuté sur ce dépôt.

## Prérequis amont

Rattle est un projet de recherche non maintenu. La documentation amont indique Linux x86-64 avec AVX2, rustup, Bazel/Bazelisk, GCC, Bash et les outils GNU. Le bootstrap complet demande environ 32 Gio de RAM et quatre à six heures sur 12 cœurs. Prévoir de l'espace disque important ; les tests amont complets peuvent nécessiter environ 100 Go.

Révision amont de référence : `3237c1496bb7566637d2bacf51c67d8c984d4e56` (anthropics/rattle).

## Bootstrap

Dans un environnement Linux dédié :

```sh
git clone https://github.com/anthropics/rattle.git
cd rattle
git checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
(cd antt && rustup target add x86_64-unknown-linux-musl)
cd rattle
./bootstrap.sh
bazel run //tests/programs/cat
```

Consulter le README amont pour les dépendances et versions exactes. Le bootstrap exécute du code de l'outil amont ; l'isoler dans un environnement dédié. Ne pas confondre un build sans preuves et un build vérifié.

## Projet

Depuis LocalWorkspace, en remplaçant le chemin par celui du dossier `rattle/` contenant le MODULE.bazel amont :

```sh
bazel build --override_module=rattle=/chemin/absolu/rattle/rattle //:domain
bazel test --override_module=rattle=/chemin/absolu/rattle/rattle //:domain.tests
```

Ces commandes et les déclarations Bazel sont à valider avec la révision amont. En cas d'échec, corriger d'abord les règles et la syntaxe, puis les obligations de preuve. Les tests écrits ne sont pas encore des tests réussis.

## Critère de passage

- Compiler le domaine avec la chaîne épinglée.
- Exécuter les tests et vérifier les résultats.
- Vérifier les preuves et signaler les hypothèses ou modules non prouvés.
- Ensuite seulement poursuivre l'intégration des entrées/sorties.
