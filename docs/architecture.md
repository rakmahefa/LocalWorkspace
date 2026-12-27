# Architecture cible

## Principes

- Le nouveau code applicatif est en Rattle. Le code Python dans `old_reference/` est une archive, pas une dépendance d'exécution.
- Le domaine renvoie des valeurs structurées, jamais des chaînes de présentation contenant des métadonnées implicites.
- Une limite de taille ne doit pas faire disparaître silencieusement des données : indiquer la plage retournée, la taille totale si connue et un curseur de continuation.
- Préserver les octets originaux. Le décodage de texte et le parsing JSON sont des opérations explicites, avec erreurs explicites ; une représentation décodée ne remplace pas les octets.
- Les erreurs sont des variantes structurées, pas des messages à parser.

## Modules prévus

1. `domain` : octets, plages, pages, erreurs, résultats et événements.
2. `workspace` : opérations de fichiers et répertoires, recherche et modifications.
3. `process` : cycle de vie des processus, flux stdout et stderr, positions et fin de processus.
4. `protocol` : valeurs JSON et encodage/décodage explicites, transport MCP JSON-RPC.
5. `app` : orchestration, configuration et point d'entrée.

## Contrats de données

Une page contient le contenu retourné et des métadonnées de progression. Les positions sont exprimées en octets pour les flux binaires ; les positions de lignes sont distinctes. Une fin de page n'est pas nécessairement une fin de flux.

Les sorties de processus conservent séparément stdout, stderr, code de sortie et état. Toute perte liée à une rétention bornée doit être signalée par une plage manquante explicite. Une chaîne JSON dans un fichier reste du contenu ; elle n'est pas automatiquement interprétée comme un objet du protocole.

## Étapes

1. Archiver le projet existant.
2. Définir le domaine et les invariants de pagination.
3. Implémenter les opérations pures et leurs tests.
4. Ajouter les opérations de fichiers et porter les cas de régression.
5. Ajouter les processus et leurs flux.
6. Ajouter JSON-RPC/MCP et le point d'entrée.
7. Valider la compilation, les tests et la documentation d'installation.

Chaque partie est commitée et poussée séparément. Les fonctions non implémentées ne sont pas déclarées opérationnelles.

## Limites de la chaîne

Rattle est une préversion de recherche non maintenue, limitée à Linux x86-64. Sa bibliothèque standard est incomplète. La compilation et les preuves doivent être vérifiées avec la chaîne amont ; les contrats du domaine ne constituent pas à eux seuls des preuves.
