# Domaine de données

`src/domain/bytes.rt` définit une pagination sur une séquence déjà en mémoire. Les tranches sont empruntées : aucune conversion en texte ni copie implicite. Ce n'est pas encore une lecture de fichier.

- Les offsets sont en octets, à partir de zéro.
- `offset > total_bytes` produit `InvalidOffset`.
- `limit == 0` produit `ZeroLimit`.
- `offset == total_bytes` produit une page vide finale.
- `next_offset` est absent uniquement lorsque la fin est atteinte.
- La page conserve exactement les octets de l'intervalle demandé, même si le contenu est du JSON ou du texte invalide.

`src/domain/events.rt` décrit les événements de flux, séparant stdout et stderr. Une lacune de rétention est un événement explicite `Gap` avec intervalle semi-ouvert [start, end). Les événements ne sont pas encore reliés à un gestionnaire de processus.

Ces fichiers sont du code Rattle en cours d'intégration. Ils n'ont pas encore été compilés ni prouvés avec la chaîne Rattle. Les invariants décrits sont des objectifs à tester et à formaliser.
