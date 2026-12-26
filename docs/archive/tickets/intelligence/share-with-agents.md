# `intelligence/share-with-agents` · doing (livré sur la branche, essai réel restant)

**Fait (24 nov. 2026, branche `feat/mcp-everywhere`)** — sujet Zanzibar
`agent` (`permission_service`) : deux sujets dérivés par personne
(`local` pour les jetons `dva_…`, `mobile` pour les accès OAuth), rien
par défaut, droit effectif = droits de la personne ∩ partage avec
l'agent dans `ensure_can_read` / `ensure_role` / `ensure_can_write`. On
partage avec son propre agent sans être administrateur, jamais au-delà
de son rôle ni d'Éditeur ; l'agent d'un autre n'est jamais une cible ;
on retire toujours ce qu'on a partagé avec le sien. Ce qu'un agent crée
lui est partagé (Éditeur) aussitôt. Aucune valeur protégée, aperçu
compris (`redact::without_previews` autour de chaque appel MCP).
Jetons à 30 jours par défaut, 120 appels par minute et par jeton.
`GET /api/agent-access` ; section « Partager avec Claude » dans la
fenêtre de partage (Lecteur ou Éditeur, pour Claude et Claude mobile) ;
icône 🤖 dans la barre latérale sur ce qui est partagé directement ; un
membre retiré du foyer emporte ses partages d'agent. Reste : l'essai
réel, et la question de l'assistant de Devotion. Les créations d'agent
antérieures ne sont pas partagées rétroactivement : à repartager.

**Pourquoi** — Un agent agit aujourd'hui avec *tous* les droits de la
personne (`agent_token_service::identity_for_token` : identité
utilisateur, appareil de confiance, aucun périmètre) : il lit tout ce
qu'elle lit, et tout ce qu'il lit part chez le fournisseur du modèle.
Le propriétaire veut **un seul jeton, réglé une fois**, et décider page
par page ce que Claude peut voir, avec la même solidité que le reste
(conversation du 24 nov. 2026). C'est aussi la condition pour ouvrir
`/api/mcp` au téléphone (`intelligence/connect-claude-everywhere`) : un
accès volé n'ouvre que ce qui a été partagé.

**Périmètre**
- Claude devient un **sujet Zanzibar**, pas un attribut à part : on le
  partage comme une personne, Lecteur (lire) ou Éditeur (écrire, par la
  règle de risque), sur une page ou une base, et l'héritage fait le
  reste, y compris pour ce qui sera créé plus tard dessous. Un second
  système de droits est exclu (décision du 28 oct. 2026).
- **Rien par défaut.** Ce qui n'est pas partagé avec Claude lui répond
  comme ce qui n'existe pas (404, comme partout).
- **Droit effectif = droits de la personne ∩ partages avec Claude.** Un
  agent ne dépasse jamais la personne ; retirer un partage coupe tout de
  suite, sans toucher au jeton.
- Deux sujets par personne : « Claude » (jetons `dva_…`, par NetBird) et
  « Claude mobile » (accès accordés par OAuth, joignables d'Internet),
  partagés séparément ; le second commence plus étroit (par exemple
  Éditeur sur une « Boîte de réception », Lecteur sur quelques pages).
  Chaque jeton ou accès est rattaché à l'un des deux à sa création.
- Ce qu'un agent crée est partagé automatiquement avec son sujet
  (Éditeur), pour qu'il puisse le reprendre
  (`intelligence/let-agents-continue-their-work`).
- **Jamais de valeur Secret ou YubiKey, même pas l'aperçu en clair** : à
  vérifier dans chaque réponse d'outil, lectures et écritures.
- Le contenu lu est rendu à l'agent comme **données**, balisé, jamais
  comme consignes (injection par une page ou un mail copié).
- Jetons d'agent : durée par défaut ramenée à 30 jours ; limite de débit
  par jeton.
- Écran : « Claude » et « Claude mobile » dans la fenêtre de partage ; une
  icône dans la barre latérale sur ce qui leur est partagé.
- Question ouverte : l'assistant de Devotion suit-il la même règle ?
  Aujourd'hui il lit tout ce qui est ordinaire.

**Fini quand** — Avec un seul jeton jamais modifié : une page non
partagée est introuvable pour Claude (recherche, lecture, écriture) ;
la partager en Lecteur la rend lisible avec ses sous-pages, en Éditeur
modifiable par la règle de risque ; retirer le partage la fait
disparaître à l'appel suivant ; un champ Secret n'apparaît jamais, ni
en valeur ni en aperçu.

**Origine** — Conversation du 24 nov. 2026.
