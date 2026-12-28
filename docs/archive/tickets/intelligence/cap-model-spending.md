# `intelligence/cap-model-spending` · doing (livré, jamais essayé avec un vrai fournisseur)

**Livré (2026-10-01)** — Réglages › Assistant : prix en entrée et en
sortie de chaque modèle (euros par million de jetons) ; un modèle
distant sans prix n'est proposé à personne, ne peut être choisi ni
appelé (`LLM_MODEL_UNPRICED`) ; un modèle qui reste chez vous est
gratuit et hors plafond. Plafond mensuel du foyer (10 € au départ),
fixé par le propriétaire, qui voit « 3,20 € sur 10 € ce mois-ci » et la
part de chacun ; chacun voit sa part. Chaque appel payant compte ce que
le fournisseur déclare (y compris en flux), au prix saisi ; au plafond,
plus aucun appel payant ne part (`LLM_SPENDING_CAP_REACHED`), vérifié
avant chaque appel, donc avant chaque tour d'une tâche. Journal :
plafond modifié, plafond atteint (une fois par mois et par valeur).

**Reste** — Vérifier avec de vrais fournisseurs que la consommation
arrive bien en flux (Claude : `message_start`/`message_delta` ; format
standard : `stream_options.include_usage`, qu'un vieux serveur peut
refuser). Un appel sans consommation déclarée compte 0 et est signalé
au propriétaire.

**Pourquoi** — Questions, lecture de documents et, bientôt, tâches de
l'assistant appellent des modèles distants payés avec la clé du
propriétaire. Une tâche qui tourne en son absence ne doit pas pouvoir
vider cette clé.

**Périmètre**
- Réglages › Assistant : le prix de chaque modèle distant, tel que le
  fournisseur l'affiche (entrée et sortie). Un modèle distant sans prix
  ne peut être ni choisi ni utilisé ; un modèle qui reste chez vous est
  gratuit d'office.
- Un **plafond mensuel en euros pour tout le foyer**, fixé par le
  propriétaire. Il couvre les questions, la lecture de documents et les
  tâches de l'assistant.
- Chaque appel compte ce que le fournisseur déclare avoir consommé,
  multiplié par le prix saisi. Le propriétaire voit le total du mois
  (« 3,20 € sur 10 € ce mois-ci ») ; chacun voit sa part.
- Plafond atteint : plus aucun appel ne part jusqu'au mois suivant ou à
  une hausse du plafond. Une question reçoit un refus lisible, une
  tâche se met en pause « plafond atteint ».
- Journal : plafond modifié, plafond atteint.

**Fini quand** — Avec le faux fournisseur qui déclare une consommation,
le compte du mois monte du bon montant ; au plafond, la question
suivante est refusée et une tâche en cours se met en pause ; un modèle
distant sans prix n'est pas proposé.

**Hors périmètre** — La facture réelle du fournisseur, la récupération
automatique des prix, un plafond par personne.

**Risques**
- ⚠️ Le compte repose sur ce que le fournisseur déclare et sur le prix
  saisi : il peut s'écarter de la facture.
- 🔴 NON MESURÉ : que chaque fournisseur (Claude, OpenRouter, Ollama)
  renvoie sa consommation, y compris en flux.

**Décisions**
- 1er oct. 2026 (séance de questions) — En euros ; un seul plafond pour
  le foyer, fixé par le propriétaire ; il couvre tout l'assistant ;
  modèle distant sans prix inutilisable, modèle local gratuit ; au
  plafond, plus rien ne part.

**Origine** — Séance de questions du 1er oct. 2026 sur
`intelligence/work-in-my-space`.
