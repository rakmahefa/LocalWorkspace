# JSON et données brutes

Le modèle dans `src/domain/json.rt` est une représentation de données, pas encore un parseur.

- Le contenu d'un fichier et les sorties de processus restent des octets.
- Le décodage JSON est explicite et ne remplace pas la source.
- Les nombres conservent leur lexème pour éviter les arrondis implicites.
- Les objets sont des listes ordonnées de membres, afin de ne pas supprimer silencieusement les clés répétées.
- Une erreur de décodage conserve la source et une position en octets.

Les chaînes décodées nécessitent une mémoire dont la durée de vie devra être gérée par le futur parseur. Les types actuels sont des vues empruntées. La validation UTF-8, les échappements, l'encodage et la gestion de la mémoire restent à implémenter et à tester.
