# `intelligence/configure-models` · doing (livré, jamais essayé avec un vrai fournisseur)

**Livré (2026-09-29)** — Réglages › Assistant : le propriétaire ajoute,
teste et retire des fournisseurs (format standard ou Claude direct),
déclare leurs modèles et ce qu'ils savent faire ; chaque personne
choisit son modèle pour les questions et pour les documents, ou aucun.
Clé chiffrée, jamais réaffichée (quatre derniers caractères). « Reste
chez vous » se déduit de l'adresse, corrigeable par modèle. Chaque
appel au modèle entre au journal, sans contenu. Un champ protégé ne
part que sous forme d'aperçu.

**Reste** — Premier essai avec un vrai fournisseur (clé saisie par le
propriétaire) : les formats n'ont été vérifiés que contre des exemples
écrits à la main.


**Pourquoi** — Le propriétaire veut pouvoir passer d'un modèle local à
OpenRouter ou à un autre fournisseur sans rien réécrire, et chaque
personne du foyer doit pouvoir choisir son modèle, ou n'en vouloir
aucun.

**Périmètre**
- Réglages › Assistant, pour le propriétaire : des fournisseurs
  (adresse, clé, nom), au format standard que partagent Ollama, LM
  Studio, OpenRouter et les services compatibles, plus Claude en accès
  direct ; pour chacun, les modèles proposés et ce qu'ils savent faire
  (texte, images).
- Clés gardées chiffrées sur le serveur, jamais renvoyées à l'écran
  (« •••• se termine par 4f2a »), saisies par le propriétaire.
- Chaque modèle dit s'il reste chez vous ou à qui il envoie des
  extraits ; la mention s'affiche là où l'on s'en sert.
- Pour chaque personne : son modèle pour les questions, son modèle pour
  les documents, ou « aucun ». Aucun modèle actif tant que rien n'est
  configuré.
- Un seul moteur partagé côté serveur : conversation en flux, appel
  d'outils, images en entrée, et un faux fournisseur pour les tests.
- Le moteur ne reçoit jamais un champ protégé (Secret, YubiKey) en
  clair : seulement son aperçu.

**Fini quand** — Le propriétaire ajoute un fournisseur, une personne
choisit un modèle, et une question de test reçoit une réponse en flux ;
une clé n'est jamais relue à l'écran.

**Hors périmètre** — Facturation, quotas par personne, choix
automatique du modèle.
