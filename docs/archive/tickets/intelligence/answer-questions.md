# `intelligence/answer-questions` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-09-29)** — Barre « Demander à Devotion » à la place des
Vues (aussi Ctrl/⌘+Maj+K), réponse au fil de l'eau avec liens vers les
fiches réellement lues, arrêt, question de suite, épinglage de la
question en widget (reposée avec les droits de chaque lecteur). Les
vues enregistrées s'ouvrent depuis la recherche. Étiquetage
automatique des colonnes date, montant, lieu.

**Reste** — ⚠️ toutes les colonnes date entrent désormais au calendrier
global (une date de naissance comprise) : à trancher. Essai avec un
vrai modèle ; widget question sans dialogue de réglage.


Remplace `intelligence/answer-questions-locally` (le modèle se
configure, voir `intelligence/configure-models`) et absorbe
`intelligence/correlate-across-databases` (recouper les bases, c'est la
même fonction). Remplace aussi la section « Vues » de la barre latérale.

**Pourquoi** — Poser une question à ses propres données, en français,
au lieu de construire une vue colonne par colonne.

**Périmètre**
- Une barre « Demander à Devotion » en haut de la barre latérale, aussi
  au clavier ; la réponse s'affiche au fil de l'eau, avec des liens vers
  les fiches et les bases citées.
- Le modèle ne lit pas toute la base : il interroge le moteur de
  recherche existant (toutes les bases, par date, montant, lieu, texte),
  lit une fiche ou une base, avec strictement les droits de la personne
  qui demande ; lecture seule, jamais un champ protégé.
- La mention du modèle (« reste chez vous » / « envoie à … ») sous la
  barre.
- Une réponse utile s'épingle en widget de tableau de bord.
- La section « Vues » disparaît ; une vue existante reste ouvrable et
  peut devenir un widget. Les colonnes évidentes (une date est une date,
  un montant en euros est un montant) se marquent seules pour que la
  recherche les trouve.

**Fini quand** — « Quelles factures sont en retard ? » rend une réponse
avec des liens vers les bonnes fiches ; une personne sans droit sur une
base n'en voit rien dans la réponse ; une question croisant trois bases
les cite toutes les trois.

**Hors périmètre** — Écrire ou modifier des données ; la dictée
(`capture/dictate-entries`) ; le résumé du matin
(`alerts/generate-daily-briefing`).
