# `intelligence/cache-model-calls` · doing (livré, essai réel restant)

**Livré (2026-10-07)** — Une question épinglée garde sa réponse du jour
sur l'appareil, dans le coffre chiffré de la personne : rouvrir
l'application l'affiche avec son heure, sans nouvel appel ; le premier
affichage d'un nouveau jour ou « Actualiser » la repose. Réglages ›
Assistant : prix « Lecture en cache » et « Écriture en cache » par
modèle ; le compteur sépare la part en cache (format standard et Claude
direct) et le propriétaire voit « 90 % des jetons envoyés ce mois-ci ont
été lus en cache ». Claude direct : consignes, outils et conversation
marqués réutilisables. Vérifié au navigateur avec un modèle local
scénarisé : rechargement sans appel, « Actualiser » rappelle, 230 µ€
comptés par appel (100 jetons au prix d'entrée, 900 au prix du cache,
20 en sortie).

**Reste** — Essai réel sur OpenRouter (Mistral) pour voir la vraie part
lue en cache, et un essai Claude direct. Un test du format Claude pour
l'écriture en cache. Suite serveur complète au vert le 7 oct. 2026
(1480/0), interface 1386/0.

**Pourquoi** — Le propriétaire veut payer le moins possible ses modèles
distants (Mistral sur OpenRouter : lecture en cache à 0,07 $ le million
au lieu de 0,68 $). Deux fuites : une question épinglée au tableau de
bord est reposée au modèle à chaque ouverture de l'application, et le
compteur du plafond compte au prix plein ce que le fournisseur facture
au prix du cache.

**Périmètre**
- Une question épinglée garde sa dernière réponse sur l'appareil, dans
  le coffre local chiffré de la personne, et l'affiche avec son heure.
  Elle n'est reposée qu'au premier affichage d'une nouvelle journée ou
  sur « Actualiser ». Rien n'est gardé si une base citée est réglée sur
  « ne rien garder sur cet appareil », ni sur un écran mural, ni sans
  coffre (fenêtre privée) : on retombe sur la mémoire de l'onglet.
- Réglages › Assistant : chaque modèle reçoit un prix « lecture en
  cache » et un prix « écriture en cache », facultatifs. Vides : la
  lecture compte au prix d'entrée, l'écriture à 1,25 fois ce prix.
- Le compteur sépare ce qui a été lu et écrit en cache, pour les deux
  formats (standard et Claude direct), et le propriétaire voit la part
  lue en cache dans le mois.
- Claude en accès direct : Devotion marque les consignes, les outils et
  la conversation comme réutilisables, pour que chaque tour d'une tâche
  relise le précédent au prix du cache.

**Étapes** — Compteur et prix côté serveur · marquage Claude · écran
des prix et part en cache · réponse épinglée gardée · tests · essai au
navigateur avec le modèle local scénarisé.

**Fini quand** — Avec le faux fournisseur qui déclare une part en cache,
le mois monte du bon montant dans les deux formats ; un tableau de bord
rechargé affiche « répondu à … » sans nouvel appel ; « Actualiser »
repose la question.

**Risques**
- 🔴 NON MESURÉ : que Mistral via OpenRouter mette en cache tout seul,
  et que Claude n'ignore pas une marque posée sur un préfixe trop court
  (il le fait sans erreur sous un minimum de longueur).
- ⚠️ Le dernier tour d'une question part sans outils (règle « un seul
  done ») : il ne profite pas du cache des outils. Assumé.
- ⚠️ Une réponse gardée peut survivre un jour à un droit retiré, comme
  le reste du coffre local ; la déconnexion l'efface.
- ✅ Fermé le 7 oct. 2026 : le refus « ne rien garder sur cet appareil »
  voit désormais tout ce qui a été lu pour la réponse, cité ou non (le
  serveur en envoie la liste, identifiants seulement). Reste : le titre
  d'une fiche liée, affiché dans une fiche lue, n'est pas compté.

**Décisions**
- 7 oct. 2026 — Go du propriétaire. Hypothèse retenue : une
  actualisation automatique par jour au plus, réglable plus tard.

**Origine** — Question du propriétaire, 7 oct. 2026, sur le prix de
Mistral chez OpenRouter.
