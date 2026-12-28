# `intelligence/let-agents-continue-their-work` · doing

**Fait (13 nov. 2026)** — ce que les agents d'une personne ont créé
reste modifiable sans validation, d'une tâche et d'un jeton à l'autre,
tant que personne d'autre n'y a touché (`store::agent_owned`) ; ajouter
des fiches à sa propre base reste libre. Tâches implicites : `taskId`
facultatif, la première écriture ouvre la tâche, 30 min d'inactivité la
ferment. Chaque écriture renvoie ses liens. **Non fait, en attente du
propriétaire** : `update_page`, déplacer, retirer ses créations (revient
sur « jamais de suppression » et « pas de réécriture » du 28 oct.).

**Pourquoi** — Un programme bouge : sur place, « le musée est fermé,
décale ». Aujourd'hui l'agent ne peut que créer, et une nouvelle
conversation voit ses propres créations comme de l'existant (retours 4
et 5 du 1er nov. 2026).

**Périmètre**
- Ce qu'un agent a créé reste modifiable par les agents de la même
  personne, d'une conversation et d'un appareil à l'autre : attaché à
  la personne, ni à la tâche ni au jeton. Une fiche ou une page que la
  personne a retouchée redevient « existante » : y toucher passe par
  une proposition. Ajouter une fiche à sa propre base reste libre.
- Outils : `update_page` (ajouter, remplacer une section, réécrire),
  modifier les colonnes, déplacer, retirer ce que l'agent a créé
  (annulable). Cela revient, pour ses seules créations, sur « jamais de
  suppression » et « pas de réécriture de page » du 28 oct. 2026 : à
  confirmer par le propriétaire.
- Tâches implicites : la première écriture ouvre la tâche, l'inactivité
  la ferme ; `start_task` et `finish_task` disparaissent.
- Chaque résultat porte le lien de ce qui a été fait ou de ce qui
  attend une décision.
- Hors périmètre : les propositions affichées dans le contenu, avec
  Accepter et Refuser sur place.

**Fini quand** — Dans une nouvelle conversation, sur un autre
appareil : « décale le musée à demain et enlève la croisière »
s'applique sans validation au programme ; la même demande sur une
fiche que la personne a retouchée arrive en proposition, avec son lien.

**Origine** — Retours 3, 4 et 5 du 1er nov. 2026 ; conversation du
12 nov. 2026.
