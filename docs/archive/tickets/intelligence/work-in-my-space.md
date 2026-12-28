# `intelligence/work-in-my-space` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-10-01)** — « Demander à Devotion » est l'assistant : une
demande d'action (le modèle la reconnaît, outil `start_task`) devient
une tâche qui tourne sur le serveur, affichée dans la conversation et
dans l'écran « Tâches » (pastille des tâches qui attendent). Plan,
étapes avec liens vers ce qui a été lu, créé, modifié. Photos, PDF et
fichiers texte joints ; un modèle sans images refuse d'emblée. Créer
une base, ses colonnes, une page avec du texte, une fiche sûre : seul.
Un lot (ou une valeur douteuse) : tableau de relecture, dates ambiguës
jamais devinées, nouveaux choix signalés. Modifier des fiches ou la
structure d'une base existante : « Valider » / « Refuser ». « Tout
annuler » : créé → corbeille, modifié → valeur précédente, ce que
quelqu'un d'autre a changé depuis gardé et nommé. Redémarrage : tâche
interrompue, « Relancer » sans doublon. Plafond : pause, « Relancer ».
Journal `assistant_acted` / `assistant_undone`, sans contenu.
Historique gardé jusqu'à effacement. Vérifié dans un navigateur avec
un modèle local scénarisé.

**Reste** — L'essai réel : `scripts/assistant-trial.sh` (carnet en
photos, recatégorisation, page) contre le modèle du propriétaire, pour
le choisir sur des faits. Les conversations de *questions* ne sont
toujours pas gardées (seules les tâches le sont).

**Pourquoi** — Entretenir un outil de vie coûte trop de temps : saisir,
ranger, catégoriser, restructurer, écrire, réfléchir. Exemple vécu :
recopier les dépenses d'un carnet dans une base, alors qu'une photo et
un modèle pourraient trier par date et faire les catégories, et plus
tard recevoir les données bancaires. Un modèle seul ne suffit pas (un
chat n'est pas un espace où vivre) ; il faut aussi une interface
native. L'idée : l'équivalent d'un « Claude Cowork » dans Devotion, qui
aide à réfléchir, écrire et entretenir l'espace.

**Périmètre**
- La barre **« Demander à Devotion » devient l'assistant**. Une question
  reçoit sa réponse comme aujourd'hui. Une demande d'action devient une
  **tâche**, affichée dans la conversation : son plan, chaque étape, des
  liens vers ce qui a été lu, créé ou modifié.
- On joint des **photos et des fichiers** à la demande. Un modèle qui ne
  lit pas les images le dit, au lieu d'échouer.
- Ce que l'assistant peut faire : lire (comme les questions), **créer
  une base et ses colonnes, créer ou modifier des fiches par lot, créer
  une page avec du texte**. Toujours avec les droits de la personne qui
  demande ; jamais de suppression ; jamais un champ protégé.
- **Selon le risque** : créer se fait seul ; modifier ce qui existe, ou
  changer la structure d'une base existante, attend « Valider » ou
  « Refuser ». Refuser n'écrit rien.
- **Relecture avant une création en lot** : un tableau des lignes lues,
  les valeurs douteuses et les dates ambiguës (sans année, « 03/04 »)
  en évidence ; on corrige, puis « Créer ». Une date n'est jamais
  devinée en silence.
- Tout ce que l'assistant lit (page, document, photo) est une donnée,
  jamais une consigne. Une tâche n'élargit pas ce qu'elle touche sans
  accord.
- **« Tout annuler »** défait la tâche : ce qui a été créé part à la
  corbeille, ce qui a été modifié reprend sa version précédente. Ce
  qu'une autre personne a modifié depuis est laissé, et listé
  (« 2 fiches modifiées depuis par Marie, gardées »).
- Les tâches tournent **sur le serveur** : elles continuent onglet
  fermé. Un écran **« Tâches »** les retrouve ; une pastille signale une
  validation qui attend, sans limite de temps. Une tâche coupée par un
  redémarrage du serveur (chaque mise en production en est un) est
  marquée interrompue et se relance d'un clic, sans doublon.
- Le plafond du foyer s'applique (`intelligence/cap-model-spending`,
  plafonner la dépense du foyer) : au plafond, la tâche se met en pause.
- Journal : chaque geste (qui, quel modèle, ce qui a été touché), sans
  contenu.
- L'historique des tâches et des conversations est gardé jusqu'à ce que
  la personne l'efface, tâche par tâche ou en bloc ; chacun ne voit que
  les siennes.
- Pour toute personne du foyer, sur un appareil de confiance ; ni
  appareil restreint, ni lien invité.
- Un jeu d'essais : le carnet en photos, une recatégorisation, une page
  à écrire. Il tourne contre le faux modèle dans les tests, puis contre
  un vrai modèle pour choisir celui-ci sur des faits.

**Fini quand**
- « Voici 3 photos de mon carnet, crée une base Dépenses, range par date
  et fais des catégories » : tableau à relire, puis base et fiches
  créées, avec leurs liens dans la tâche ; « Tout annuler » remet tout
  comme avant.
- Une modification de fiches existantes attend « Valider » ; « Refuser »
  n'écrit rien.
- Une consigne écrite dans une page lue ne déclenche rien.
- Une personne sans droit sur une base n'y lit ni n'y écrit rien par
  l'assistant.
- Un redémarrage pendant une tâche la laisse interrompue, et la relance
  ne crée aucun doublon.

**Hors périmètre** — Réécrire une page existante ; supprimer ; les
automatisations et leurs déclencheurs (`intelligence/automate-workflows`)
et la validation durable par niveau de risque
(`intelligence/validate-by-risk`) ; les mails ; les données bancaires ;
les notifications (épic `alerts`) ; ouvrir Devotion à un agent extérieur.

**Risques**
- 🔴 NON MESURÉ : la qualité dépend entièrement du modèle, et le moteur
  n'a jamais tourné avec un vrai modèle. Essai réel mené en parallèle,
  clé saisie par le propriétaire.
- ⚠️ Ce que l'assistant lit part chez le fournisseur d'un modèle
  distant ; la mention « envoie à … » le dit là où l'on s'en sert.
- ⚠️ Un carnet manuscrit se lit mal : d'où la relecture.

**Décisions**
- 30 sept. 2026 — Problème noté : agir avec les droits de la personne,
  demander avant ce qui est risqué, pouvoir tout annuler, tout au
  journal, rester dans une plateforme possédée par l'utilisateur.
- 1er oct. 2026 (séance de questions) — Assistant construit dans
  Devotion, sur le moteur des questions (écartés : un outil open source
  intégré, Devotion ouvert à un agent extérieur, faute d'interface
  native et avec deux systèmes de droits). Relecture en tableau avant
  une création en lot ; toute personne du foyer ; l'annulation saute le
  travail d'autrui et le dit ; tâche interrompue au redémarrage ;
  validation en attente sans limite, avec pastille ; historique gardé
  jusqu'à effacement ; plafond dans son propre ticket ; essai réel en
  parallèle.

**Quand** — Après `intelligence/cap-model-spending`, ou en parallèle si
la pause au plafond se branche à la fin.
