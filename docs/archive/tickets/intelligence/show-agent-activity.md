# `intelligence/show-agent-activity` · doing (livré sur la branche, essai réel restant)

**Fait (24 nov. 2026)** — journal des lectures (`agent_reads`, migration
059 : les blocs renvoyés par chaque outil de lecture, jamais leur
contenu, gardés 90 jours). `GET /api/agent-tokens/{id}/activity` :
compteurs (à valider, faites, lectures sur 7 jours), alertes (adresse
jamais vue depuis 48 h à côté d'autres, plus de 150 éléments lus en une
heure), tâches de l'agent avec une ligne par changement, lectures.
Annulation d'un seul changement (`POST /api/assistant/tasks/{id}/undo-change`,
mêmes règles que « Tout annuler », qui saute ensuite la ligne).
Panneau « Activité » depuis chaque jeton de Réglages › Agents :
compteurs, alerte, Ouvrir, Voir le changement, Annuler la ligne,
Valider ou Refuser sur place (Relire mène à l'écran Tâches), Annuler la
tâche, lectures repliées, Révoquer. Badge « Créé par … » / « Modifié
par … » en tête des pages et des bases, qui ouvre ce panneau
(`/settings?agent=<jeton>#agents`). Reste : l'essai réel.

**Pourquoi** — Ce que fait un agent est éparpillé entre l'écran Tâches,
le journal et les Réglages, et ses lectures ne sont enregistrées nulle
part. Le propriétaire veut voir d'un coup d'œil ce que Claude a lu, fait
et attend (conversation du 24 nov. 2026).

**Périmètre**
- **Journal des lectures** : chaque appel de lecture d'un agent garde ce
  qu'il a ouvert (blocs, pas leur contenu). Les écritures sont déjà
  dans `assistant_task_changes`.
- **Panneau « Activité » par agent** (Réglages › Agents ou écran
  propre) : en tête, les compteurs « à valider », « faites »,
  « lectures » et le dernier usage ; puis les tâches, une ligne par
  changement (verbe et objet), avec Voir le diff, Valider ou Refuser,
  Ouvrir, Annuler cette ligne ; les lectures repliées ; « Annuler la
  tâche » ; Révoquer l'accès.
- **Badge « par Claude »** sur ce qu'un agent a créé ou modifié, qui
  mène à sa ligne dans le panneau.
- **Alerte d'usage inhabituel** : un jeton utilisé depuis une adresse
  jamais vue, ou un pic de lectures, s'affiche en tête du panneau.
- Hors périmètre : les propositions affichées dans le contenu, avec
  Accepter et Refuser sur place.

**Fini quand** — Après une conversation avec Claude, le panneau montre
sans chercher ce qu'il a lu, créé et modifié, ce qui attend une
décision, et chaque ligne s'ouvre, se valide ou s'annule sur place.

**Origine** — Conversation du 24 nov. 2026 ; retour 5 du 1er nov. 2026.
