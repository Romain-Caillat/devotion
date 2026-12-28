# `capture/photograph-documents` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-09-29)** — « Ajouter un document » (menu +, téléphone avec
appareil photo, page de base, glisser-déposer). Mention du modèle avant
l'envoi, proposition de base, titre et valeurs avec « à vérifier »,
écran de validation à côté du document, original joint à la fiche,
corrections gardées comme exemples, réglage par base « Créer seul
quand tout est sûr » (désactivé par défaut).

**Reste** — PDF scanné sans texte refusé (pas de conversion en image) ;
photos envoyées sans réduction (limite de 5 Mo chez Anthropic non
vérifiée) ; essai avec un vrai modèle, surtout local.


Absorbe `capture/score-confidence` (ranger seul quand c'est sûr,
demander sinon).

**Pourquoi** — Saisir une facture à la main est exactement ce que le
produit promet de supprimer.

**Périmètre**
- Photo (téléphone) ou fichier (image, PDF), depuis un bouton « Ajouter
  un document » et par glisser-déposer.
- Le modèle pour les documents (voir `intelligence/configure-models`)
  lit le document, propose la base qui convient et remplit ses
  colonnes ; un écran de validation pré-rempli permet de corriger,
  changer de base ou ignorer.
- Confiance : chaque champ proposé dit s'il est sûr ; rien n'est créé
  sans confirmation par défaut ; un réglage par base permet « créer seul
  quand tout est sûr ». Les corrections de la personne sont retenues
  comme exemples pour les documents suivants de la même base.
- Le document d'origine est joint à la fiche, tel quel, sans
  modification possible.
- Mention du modèle (« reste chez vous » / « envoie à … ») avant
  l'envoi.

**Fini quand** — Une facture photographiée devient une fiche correcte en
une confirmation, en moins d'une minute ; un document ambigu demande au
lieu de créer ; une correction rend le document suivant du même
émetteur plus sûr.

**Hors périmètre** — Import par courriel, rapprochement des doublons,
dictée.
