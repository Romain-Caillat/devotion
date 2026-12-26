# `capture/search-mails` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Un champ de recherche dans l'écran Mails ;
« noel » trouve « Noël », chaque mot doit être présent, les jokers
`%` et `_` sont pris à la lettre, seulement les mails de la personne.
Vérifié au navigateur et par un test d'intégration (MESURÉ). Aucune
recopie nécessaire.

**Pourquoi** — Retrouver un mail (une facture, un rendez-vous) sans
faire défiler des mois de courrier.

**Périmètre**
- Un champ de recherche dans l'écran Mails : chaque mot doit se trouver
  dans l'objet, l'expéditeur, les destinataires ou le texte. Majuscules
  et accents ne comptent pas (« electricite » trouve « Électricité »).
- Les résultats gardent l'ordre du plus récent au plus ancien, le choix
  du dossier et de la boîte, et se chargent par pages.
- Seulement les mails de la personne.

**Fini quand** — Contre la fausse boîte : un mot de l'objet, un nom
d'expéditeur, un mot du texte sans ses accents trouvent le bon mail ;
une autre personne ne trouve rien.

**Hors périmètre** — Les mails dans la recherche globale et dans l'index
sémantique (décision à part) ; les opérateurs (`de:`, `pièce jointe`).

**Origine** — Demande du propriétaire, 2 octobre 2026.
