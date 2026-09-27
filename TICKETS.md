# TICKETS — Backlog actif

Tout ce qui reste à construire. Un ticket = une unité livrable qui a
un « fini quand » vérifiable.

**Ce qui appartient ici :** le travail à faire.
**Ce qui n'appartient pas ici :** les décisions durables (→ `MEMORY.md`),
le récit de ce qui a été livré (→ `archive/tickets/`).

## Conventions

- **Épics et tickets sont nommés, jamais numérotés.** Identifiant =
  `epic/verbe-objet`, kebab-case anglais. Un numéro ne dit rien ;
  un nom se cite de mémoire.
- **Statut** : `todo` · `doing` · `blocked` (avec la raison).
  Un ticket fini quitte ce fichier pour `archive/tickets/<epic>.md`.
- **Origine** : d'où vient l'exigence, pour pouvoir y revenir.
- Un ticket marqué **à spécifier** n'est pas implémentable en l'état :
  il faut d'abord écrire ses critères d'acceptation.

## Vue d'ensemble

| Épic | Tickets | Ce que ça apporte |
| --- | --- | --- |
| `databases` | 2 | Corrections sur l’existant : imbrication, vues, calculs |
| `editor` | 0 | Fiabilité de la saisie, historique, découverte |
| `dashboards` | 0 | Le tableau de bord devient l'écran d'accueil |
| `access` | 3 | Connexion sans mot de passe, foyer, niveaux de chiffrement |
| `global-query` | 0 | Chercher et voir à travers toutes les bases |
| `calendar-server` | 2 | Devotion vu comme un serveur d'agenda et de contacts |
| `capture` | 5 | Photo, voix, mail : la saisie sans saisie |
| `intelligence` | 5 | Questions en langue naturelle et automatisations |
| `alerts` | 5 | Notifications proactives et briefing quotidien |
| `platform` | 7 | Installation (fin), langue, mobile (fin), hors-ligne |
| `plugins` | 7 | Extension du produit par des modules métier |

---

## Épic `databases`

Corrections sur du déjà livré. Les vues et les bases existent, mais
s'écartent de ce qu'on attend d'un outil de cette famille.

### `databases/embed-linked-views` · todo · à spécifier

**Pourquoi** — Afficher dans une page une base qui vit ailleurs, avec
des filtres propres à cet endroit. C'est ce qui permet à une page de
projet de montrer « mes tâches à moi » d'une base de tâches commune,
sans dupliquer quoi que ce soit.

**Périmètre**
- Insérer dans une page une vue qui pointe vers une base existante.
- Les filtres et la présentation appartiennent à l'endroit où la vue
  est posée, pas à la base d'origine.

**Fini quand** — La même base apparaît dans deux pages avec deux
filtrages différents, et modifier une entrée depuis l'une se voit dans
l'autre.

**Origine** — Revue produit du 10 septembre 2026 · dépend de
`databases/nest-in-pages` et `databases/manage-named-views`

---

## Épic `editor`

---

## Épic `dashboards`

---

## Épic `access`

Prolonge le travail déjà livré sur l'authentification, les permissions
et le partage par lien.

### `access/sign-in-without-password` · doing

✅ Livré le 26 septembre 2026 : connexion par Face ID, Touch ID ou
YubiKey, premier démarrage sans mot de passe, autorisation d'un nouvel
appareil depuis un appareil de confiance, lien de secours donné par
une commande sur le serveur, plus aucun mot de passe de connexion.
**Reste** : taper le nombre de contrôle au lieu de le comparer (en
cours), et un premier essai avec une vraie clé sur le serveur
auto-hébergé.

**Pourquoi** — Un mot de passe se devine, se vole, s'oublie, et le
blocage anti-essais permet à quiconque connaît l'e-mail de bloquer le
propriétaire. Le modèle voulu est celui d'Apple : on entre avec ce
qu'on est (Face ID, Touch ID) ou ce qu'on a (une YubiKey), et un
appareil de confiance fait entrer les nouveaux.

**Périmètre**
- Clés d'accès (Face ID, Touch ID, YubiKey) : enregistrement,
  connexion, plusieurs clés par personne, retrait d'une clé.
- Premier démarrage : code d'installation, puis enregistrement d'une
  clé ; ce premier appareil est de confiance.
- Nouvel appareil : il envoie une demande et affiche un nombre de
  contrôle ; un appareil de confiance ouvert voit la demande avec le
  même nombre, l'autorise par Face ID ou YubiKey et choisit « de
  confiance » ou « restreint » ; le nouvel appareil entre seul.
  Un appareil restreint n'autorise jamais personne.
- Une YubiKey branchée sur un nouvel appareil suffit pour entrer.
- Dernier recours : une commande sur le serveur donne un lien d'entrée
  à usage unique.
- Plus aucun mot de passe de connexion. Les mots de passe
  d'application calendrier restent.
- Guide d'installation derrière NetBird (serveur joignable du seul
  réseau NetBird, nom stable).

**Fini quand** — Une installation neuve ne demande aucun mot de passe ;
un deuxième appareil n'entre qu'après autorisation par Face ID ou
YubiKey sur le premier ; une demande refusée, expirée ou venue d'un
appareil restreint ne donne rien.

**Risques** — Les clés sont liées à l'adresse du serveur (la changer
oblige à les réenregistrer). Dans l'application native iPhone, Face ID
demande une configuration Apple : elle entre alors par autorisation
d'un autre appareil. Sans notifications, la demande n'apparaît que sur
un appareil de confiance où Devotion est ouvert.

**Origine** — Décision du propriétaire, 26 sept. 2026, qui remplace la
limitation des essais de mot de passe comme défense principale.

### `access/manage-household` · en cours (serveur fait, écran restant)

**État** — Serveur livré et testé (27 sept. 2026) : ajout d'une
personne, entrée depuis son propre appareil avec sa clé d'accès,
autorisation par l'administrateur (numéro tapé puis Face ID / YubiKey),
retrait d'un membre qui coupe tout. **Reste l'écran « Foyer »** et les
libellés des nouvelles lignes du journal côté application.

**Pourquoi** — Seul l'administrateur peut ajouter ou retirer un membre
du foyer, et seulement en appelant le serveur à la main.

**Périmètre** — Un écran « Foyer » : l'administrateur ajoute une
personne (nom, e-mail), la personne fait sa demande d'entrée depuis
son appareil, et l'administrateur l'autorise par Face ID ou YubiKey
depuis un appareil de confiance. Retirer un membre coupe ses sessions
et ses appareils. Liste des membres visible des seuls membres.

**Fini quand** — Une personne ajoutée entre sans mot de passe après
autorisation de l'administrateur, et un membre retiré perd tout accès.

**Origine** — Décision du propriétaire, 26 sept. 2026 · dépend de
`access/sign-in-without-password`

**Règle de retrait** — Retirer un membre supprime son compte : sessions,
appareils (écrans muraux compris), clés d'accès et mots de passe d'appli
tombent avec lui, tout de suite. Ses pages et bases passent à
l'administrateur qui le retire ; les partages qu'il avait faits restent,
attribués à cet administrateur ; ses liens invités sont révoqués. On ne
se retire pas soi-même, donc il reste toujours un administrateur.

**API pour l'écran** (toutes les réponses sous `{ data }`, erreurs sous
`{ error: { code } }`) :

Côté personne invitée (sans connexion) :
- `POST /api/auth/join/options` `{ code }` → `{ name, email, ceremonyId,
  options }` : `options` va à `navigator.credentials.create`. Le code
  vient du lien `…/join?code=…`. Code inconnu, déjà servi, retiré ou
  expiré : 401 `INVALID_INVITATION` ; essais répétés : 429 +
  `Retry-After`.
- `POST /api/auth/join` `{ ceremonyId, credential }` → `{ secret,
  matchNumber, expiresAt }` : afficher `matchNumber` (quatre chiffres),
  garder `secret`. Valable 24 h.
- `POST /api/auth/join/collect` `{ secret }` → `{ status: "pending" }` |
  `{ status: "closed" }` | `{ status: "approved", kind: "trusted", user,
  access_token, refresh_token, access_expires_at }` + cookie de session
  (comme `/api/auth/device-requests/collect`). Une seule fois, dans
  l'heure qui suit l'autorisation ; ensuite la personne se connecte avec
  sa clé d'accès.

Côté foyer (connecté ; un appareil restreint ne voit rien, un invité par
lien reçoit 401) :
- `GET /api/household/members` → `[{ id, name, email, isAdmin, joinedAt }]`
  (tout membre ; `name` peut être nul pour le propriétaire d'origine).
- `DELETE /api/household/members/{userId}` → 204. Administrateur seul ;
  soi-même : 403 `CANNOT_REMOVE_SELF` ; inconnu : 404.
- `GET /api/household/invitations` → `[{ id, name, email, state,
  createdAt, codeExpiresAt, description?, requestedAt?, requestExpiresAt? }]`,
  `state` ∈ `invited` | `code_expired` | `requested` | `request_expired`.
  Jamais le code ni le numéro.
- `POST /api/household/invitations` `{ name, email }` → 201 `{ invitation,
  joinUrl }` : `joinUrl` n'est montré qu'une fois (valable 7 jours, usage
  unique). E-mail déjà membre ou déjà invité : 400.
- `DELETE /api/household/invitations/{id}` → 204 (retire une invitation
  ouverte, servie ou non ; pour renvoyer un lien expiré : retirer puis
  réinviter).
- Autoriser : `POST /api/passkeys/step-up` `{ purpose: "approve_member",
  requestId: <id de l'invitation>, number: <numéro tapé> }` → `{ ceremonyId,
  options }` pour `navigator.credentials.get` ; mauvais numéro : 403
  `WRONG_APPROVAL_NUMBER`, troisième : 403 `APPROVAL_NUMBER_EXHAUSTED`
  (demande close). Puis `POST /api/household/invitations/{id}/approve`
  `{ stepUp: { ceremonyId, credential } }` → le nouveau membre `{ id, name,
  email, isAdmin, joinedAt }`. Demande inconnue, close ou expirée : 404 ;
  preuve pour un autre usage : 403 `STEP_UP_FAILED`.
- `POST /api/household/invitations/{id}/deny` → 204.

Réservé à l'administrateur, pour un membre sans ce droit : 403
`INSUFFICIENT_ROLE_TO_MANAGE_HOUSEHOLD`. Journal : `member_invited`,
`member_invitation_revoked`, `member_join_requested`, `member_approved`,
`member_join_denied`, `member_removed` (famille « permissions »).
La liste des membres de l'écran vient de `/api/household/members` (tous
les comptes), pas de l'ancien `/api/groups/household/members` (groupe
« foyer », qui n'inclut pas le propriétaire d'origine).

### `access/enforce-encryption-tiers` · todo

**Pourquoi** — La colonne qui porte le niveau de chiffrement existe en
base mais n'est lue par personne. Le modèle à quatre niveaux annoncé
n'existe pas encore.

**Périmètre** — Choisir un niveau à la création d'une base, hérité par
son contenu. Niveau normal : rien de particulier. Niveau audité :
cadenas visible et trace de chaque accès. Niveau zéro-connaissance :
seules les métadonnées sont lisibles côté serveur, le contenu est
déchiffré sur l'appareil après validation biométrique, et jamais servi
à un appareil restreint.

**Fini quand** — Une base en zéro-connaissance ne rend que du contenu
illisible côté serveur, et redevient lisible sur un appareil de
confiance après authentification biométrique.

Reprend le troisième filtre des appareils restreints (le niveau de
chiffrement), prévu mais pas appliqué par `access/enforce-device-scope`.

**Origine** — `epics.md` Story 4.7 · `MEMORY.md` (report « niveaux de chiffrement »)

**Décisions**
- 27 sept. 2026 — Le zéro-connaissance porte sur des **champs marqués
  secrets** (passeport, IBAN, codes, notes médicales), déchiffrés sur
  l'appareil après Face ID ou YubiKey. Titres et dates restent lisibles
  par le serveur.
- Récupération après perte de tous les appareils et de la YubiKey :
  voir `docs/zero-knowledge-recovery.md`, le mémo sur la récupération
  des champs secrets. Piste recommandée : moitié serveur plus un proche
  du foyer, 72 h d'attente avec alertes et annulation, clé papier
  facultative. **En attente du choix du propriétaire.**

---

## Épic `global-query`

Chercher à travers toutes les bases, et en tirer des vues unifiées.
C'est ici que se trouve la fonctionnalité la plus attendue du produit :
l'agenda global.

---

## Épic `calendar-server`

### `calendar-server/serve-caldav` · doing

✅ Livré le 25 septembre 2026 : chaque colonne date d'une base devient
un calendrier en lecture seule, avec des mots de passe d'application
révocables. **Reste** : qu'une vraie application calendrier (iPhone,
Mac, DAVx⁵) s'y connecte, ce qui n'a jamais été essayé ; l'adresse
affichée dans l'application native n'est sans doute pas la bonne.

**Pourquoi** — Voir son agenda Devotion dans l'application calendrier
native du téléphone, sans passer par le navigateur.

**Périmètre** — Un service d'agenda standard, avec des identifiants
dédiés par application ; toute base porteuse de dates y est exposée.
Fuseaux horaires gérés correctement.

**Fini quand** — L'agenda du système d'exploitation s'y connecte et
affiche les entrées, sans configuration exotique.

**Origine** — `epics.md` Story 6.1

### `calendar-server/serve-carddav` · doing

✅ Livré le 27 septembre 2026 : toute base qui a une colonne texte
nommée comme un e-mail ou un téléphone devient un carnet d'adresses
synchronisé dans les deux sens (ajout, modification, suppression
depuis le téléphone), avec les mêmes mots de passe d'application que
l'agenda et les mêmes droits que dans l'application. **Reste** :
qu'un vrai carnet d'adresses (iPhone, Mac, DAVx⁵) s'y connecte, ce qui
n'a jamais été essayé ; la photo et les champs non reconnus saisis sur
le téléphone sont perdus ; le panneau « Calendar apps » ne dit pas
encore que les contacts se synchronisent aussi (voir `docs/carddav.md`).

**Pourquoi** — Même logique pour le carnet d'adresses.

**Périmètre** — Les bases de personnes exposées comme des contacts
standard.

**Fini quand** — Le carnet d'adresses du système synchronise les
contacts.

**Origine** — `epics.md` Story 6.2

---

## Épic `capture`

La promesse « tu vis ta vie, l'outil suit ». Tout cet épic est **à
spécifier avant implémentation** : les critères d'acceptation
existants tiennent en une phrase.

### `capture/photograph-documents` · todo · à spécifier

**Pourquoi** — Saisir une facture à la main est exactement ce que le
produit promet de supprimer.

**Périmètre**
- Photo ou fichier, lecture automatique du texte, catégorisation, et
  écran de validation pré-rempli.
- Moins d'une minute entre la photo et l'entrée confirmée.
- Le document d'origine est conservé tel quel, sans modification
  possible.

**Fini quand** — Une facture photographiée devient une entrée correcte
en une confirmation.

**Origine** — `epics.md` Story 7.1

### `capture/dictate-entries` · todo · à spécifier

**Pourquoi** — Les mains occupées, la voiture, la cuisine.

**Périmètre**
- Dictée transcrite puis structurée en entrée pré-remplie.
- Retour visuel pendant l'enregistrement.

**Fini quand** — Une phrase dictée devient une entrée à confirmer.

**Origine** — `epics.md` Story 7.2

### `capture/score-confidence` · todo · à spécifier

**Pourquoi** — Valeur cardinale du projet : l'outil range tout seul
quand il est sûr, et demande quand il ne l'est pas. Jamais l'inverse.

**Périmètre**
- Seuil de confiance : au-dessus, création automatique ; en dessous,
  notification proposant de confirmer, recatégoriser ou ignorer.
- Les corrections nourrissent les décisions suivantes.

**Fini quand** — Un document ambigu déclenche une question, et une
correction rend le cas suivant plus sûr.

**Origine** — `epics.md` Story 7.3

### `capture/deduplicate-events` · todo · à spécifier

**Pourquoi** — La même facture arrive par photo, par mail et par
synchronisation bancaire. Elle doit rester un seul événement.

**Périmètre**
- Règles déterministes de rapprochement (émetteur, montant, plage de
  dates).
- Fusion automatique quand c'est net, confirmation demandée sinon.
- Une source fait autorité par propriété ; les entités liées deviennent
  des relations, pas des doublons.

**Fini quand** — Le même document capté deux fois donne un seul
événement portant ses deux sources.

**Origine** — `epics.md` Story 7.4

### `capture/import-from-email` · todo · à spécifier

**Pourquoi** — Le canal d'entrée le plus naturel pour tout ce qui
arrive déjà par écrit.

**Périmètre**
- Adresse de transfert : le message et ses pièces jointes entrent dans
  la chaîne de traitement.
- Import en masse avec avancement, où un fichier en échec n'arrête pas
  les autres.

**Fini quand** — Trois fichiers importés dont un corrompu produisent
deux entrées et une erreur lisible.

**Origine** — `epics.md` Story 7.5

---

## Épic `intelligence`

**À spécifier avant implémentation.** Dépend de l'index sémantique
(`global-query/maintain-semantic-index`).

### `intelligence/answer-questions-locally` · todo · à spécifier

**Pourquoi** — Poser une question à ses propres données sans les
envoyer nulle part.

**Périmètre**
- Modèle exécuté localement, réponses sourcées et cliquables.
- Hérite strictement des droits de la personne qui pose la question,
  et ne voit jamais le contenu chiffré de bout en bout.
- Réponse affichée au fil de l'eau : le premier mot doit arriver vite,
  même si la réponse complète prend plusieurs secondes.

**Fini quand** — Une question sur des factures en retard rend une
réponse avec des liens qui mènent aux bonnes pages.

**Origine** — `epics.md` Story 8.1

### `intelligence/correlate-across-databases` · todo · à spécifier

**Pourquoi** — La valeur n'est pas dans une base, elle est entre les
bases.

**Périmètre**
- Réponses qui croisent plusieurs domaines de vie, toujours filtrées
  par les droits.

**Fini quand** — Une question de recoupement cite les trois bases
concernées.

**Origine** — `epics.md` Story 8.2

### `intelligence/automate-workflows` · todo · à spécifier

**Pourquoi** — Ne plus jamais rater une échéance parce qu'on a oublié
d'aller la regarder.

**Périmètre**
- Automatisations déclaratives : déclencheur, condition, action.
- Créées par l'utilisateur, donc de confiance ; toute exécution est
  tracée.

**Fini quand** — Une automatisation « échéance dépassée → notification »
se déclenche seule.

**Origine** — `epics.md` Story 8.3

### `intelligence/validate-by-risk` · todo · à spécifier

**Pourquoi** — Une automatisation qui envoie un mail et une qui vire de
l'argent ne méritent pas la même confiance.

**Périmètre**
- Classement par risque, avec une validation dont la durée dépend du
  niveau : permanente, à renouveler, ou demandée à chaque exécution.
- Exécution à blanc, et révocation possible à tout moment.

**Fini quand** — Une automatisation critique redemande l'accord à
chaque exécution, et la révocation l'arrête net.

**Origine** — `epics.md` Story 8.4

### `intelligence/propose-workflows` · todo · à spécifier

**Pourquoi** — L'outil peut remarquer une routine avant son
utilisateur.

**Périmètre**
- Automatisations suggérées, inactives tant qu'elles ne sont pas
  acceptées.
- Ouverture ponctuelle et explicite d'une donnée protégée à un modèle
  distant, avec avertissement et trace.

**Fini quand** — Une suggestion acceptée devient active, et une
ouverture ponctuelle laisse une trace consultable.

**Origine** — `epics.md` Story 8.5

---

## Épic `alerts`

**À spécifier avant implémentation.**

### `alerts/send-push-notifications` · todo · à spécifier

**Pourquoi** — Une alerte qui n'arrive pas sur le téléphone n'existe
pas.

**Périmètre**
- Notifications natives vers les appareils de confiance, avec lien
  direct vers l'élément concerné.
- Filtrées par les droits de l'appareil destinataire.

**Fini quand** — Une échéance dépassée fait apparaître une notification
qui ouvre la bonne page.

**Origine** — `epics.md` Story 9.1

### `alerts/configure-preferences` · todo · à spécifier

**Pourquoi** — Une notification de trop et tout est désactivé pour
toujours.

**Périmètre**
- Réglage par base : immédiat, résumé quotidien, hebdomadaire, ou rien.
- Heures de silence, propres à chaque personne.

**Fini quand** — Une base réglée en résumé ne déclenche plus rien
d'immédiat, et son contenu apparaît bien dans le résumé.

**Origine** — `epics.md` Story 9.2

### `alerts/deliver-multi-channel` · todo · à spécifier

**Pourquoi** — Chacun a son canal.

**Périmètre**
- Notification, courriel, messagerie instantanée, et widget sur le
  tableau de bord.

**Fini quand** — Le même événement arrive sur les canaux choisis, et
seulement ceux-là.

**Origine** — `epics.md` Story 9.3

### `alerts/generate-daily-briefing` · todo · à spécifier

**Pourquoi** — Une seule lecture le matin qui remplace le tour de tous
les outils.

**Périmètre**
- Résumé automatique : agenda du jour, en attente, en retard.
- Distribué sur les canaux choisis et affiché sur le tableau de bord.

**Fini quand** — Le résumé du matin arrive et reflète bien la journée.

**Origine** — `epics.md` Story 9.4

### `alerts/ship-life-templates` · todo · à spécifier

**Pourquoi** — Une base vide ne donne pas envie. Des modèles prêts
raccourcissent le premier pas.

**Périmètre**
- Modèles prêts à l'emploi : carnet de relations, journal personnel
  (protégé par défaut), inventaire lié aux factures.

**Fini quand** — Une base créée depuis un modèle est immédiatement
utilisable, sans réglage.

**Origine** — `epics.md` Story 9.5

---

## Épic `platform`

### `platform/deploy-self-hosted` · doing

✅ Livré les 25 et 26 septembre 2026 : installation, HTTPS, mise en route
sans mot de passe, vérification de santé, serveur sans droits
d'administrateur, applications natives. Installé pour de vrai le 26
septembre sur le serveur Proxmox, joignable par NetBird seulement, avec
le certificat renouvelé par Traefik et copié chaque nuit
(`docs/install.md`, « Behind NetBird »). **Reste** : créer le compte
propriétaire avec Face ID sur cette installation, autoriser l'iPhone,
et vérifier que la limitation des essais voit la vraie adresse des
appareils NetBird.

**Pourquoi** — Le produit s'installe aujourd'hui comme un projet de
développement, pas comme un logiciel qu'on héberge chez soi. Pas de
connexion sécurisée, pas de mise en route guidée, aucun mot de passe
imposé au premier démarrage, et le serveur ne sait pas dire s'il est
en bonne santé. « Si c'est compliqué, ça meurt » : c'est le premier
mur devant quiconque voudrait s'en servir, soi-même compris sur une
nouvelle machine.

**Périmètre**
- Une installation en une commande, avec connexion chiffrée et
  certificat automatique.
- Mise en route guidée au premier démarrage : création du compte
  administrateur, mot de passe imposé, aucun accès par défaut.
- Le serveur répond à une vérification de santé, et redémarre seul
  s'il tombe.
- Mise à jour vers une nouvelle version sans perte de données, avec
  retour arrière possible.
- Documentation d'installation destinée à quelqu'un qui n'a pas écrit
  le code.
- ⚠️ Aujourd'hui les identifiants de la base ont une valeur par défaut
  faible et le port de la base est exposé : à fermer.

**Fini quand** — Une machine neuve, une commande, et un produit
accessible en HTTPS avec un compte protégé.

**Origine** — Bilan du 10 septembre 2026

### `platform/translate-the-interface` · todo

**Pourquoi** — Toute l'interface est en anglais, alors que l'outil est
fait pour un usage personnel et familial francophone. Menus, corbeille,
noms de blocs, messages d'erreur : tout est à traduire mentalement, y
compris par les personnes du foyer avec qui les pages sont partagées.
« Si c'est compliqué, ça meurt » — la langue est la première marche.
MESURÉ : aucun dispositif de traduction dans le produit, les textes
sont écrits en dur.

**Périmètre**
- Interface en français, avec l'anglais conservé en second.
- Textes sortis du code, traduisibles sans y toucher.
- Dates, heures, nombres et monnaies au format local.
- La recherche dans les menus fonctionne dans la langue affichée.

**Fini quand** — Le produit s'utilise de bout en bout en français,
sans un mot d'anglais résiduel dans les écrans courants.

**Origine** — Revue de l'éditeur du 10 septembre 2026

### `platform/work-offline` · todo · à spécifier

**Pourquoi** — Le train, l'avion, la cave. Une application qui exige le
réseau n'est pas un outil de vie.

**Périmètre**
- Bandeau hors-ligne, consultation de ce qui est déjà chargé,
  modifications mises en file et envoyées au retour du réseau.
- Compteur de modifications en attente.
- Persistance locale du document collaboratif pour retrouver son
  travail après un redémarrage sans réseau.

**Fini quand** — Trois modifications faites hors-ligne se retrouvent
intactes après reconnexion.

**Origine** — `epics.md` Story 10.1

### `platform/resolve-conflicts` · todo · à spécifier

**Pourquoi** — Deux appareils modifient la même chose. Perdre l'un des
deux est inacceptable.

**Périmètre**
- Fusion automatique du texte au caractère près ; règles explicites
  pour les listes et les propriétés.
- Ce qui ne peut pas fusionner devient une version conservée, avec
  notification.

**Fini quand** — Des modifications concurrentes fusionnent sans perte,
et les cas non fusionnables sont signalés.

**Origine** — `epics.md` Story 10.2

### `platform/replicate-selectively` · todo · à spécifier

**Pourquoi** — Tout répliquer sur le téléphone est inutile et
dangereux.

**Périmètre**
- Trois politiques par base : toujours disponible hors-ligne, mise en
  cache à la visite, jamais stockée localement.
- Cache local chiffré.

**Fini quand** — Une base marquée « jamais stockée » est indisponible
hors-ligne, et une base « toujours disponible » l'est.

**Origine** — `epics.md` Story 10.3

### `platform/integrate-with-os` · todo · à spécifier

**Pourquoi** — Un outil quotidien doit être là au démarrage, pas à
chercher.

**Périmètre**
- Lancement automatique, icône dans la barre système avec les gestes
  courants, liens profonds qui ouvrent directement le bon écran.

**Fini quand** — L'application démarre avec la machine et un lien
profond ouvre la bonne page.

**Origine** — `epics.md` Story 10.4

### `platform/unify-item-menus` · doing

**Pourquoi** — Les actions d'un élément s'ouvrent de cinq façons
différentes selon l'écran : bouton « … », clic droit, survol seul,
appui long maison, ou rien du tout. Sur téléphone, beaucoup sont
inaccessibles. Plusieurs bandeaux débordent (barre de défilement
visible, onglets coupés).

**Périmètre** — Une seule règle : clic droit sur ordinateur, appui long
sur téléphone, Maj+F10 ou touche Menu au clavier. Un menu d'entrée
partagé (Ouvrir, Dupliquer, Supprimer) sur les lignes, cartes,
événements, barres de frise, agenda. Menus sur les en-têtes de
colonne, favoris et récents, corbeille, widgets, commentaires, blocs
de l'éditeur, listes des réglages. Actions de survol visibles sur
écran tactile. Débordements : trait d'onglet dans le modèle commun,
barre d'outils de base mise en commun, bandeaux mobiles, fil d'Ariane,
en-têtes. Le « … » du haut de page reste (le titre est du texte
modifiable).

**Étapes** — Brique commune du menu et correction des onglets · quatre
familles en parallèle (menu d'entrée ; en-têtes, listes et widgets ;
éditeur ; débordements et survol) · intégration, tests, vérification
navigateur ordinateur et téléphone.

**Fini quand** — Aucun menu d'élément ne dépend d'un « … » ni du
survol, chaque menu s'ouvre au clic droit, à l'appui long et au
clavier, et aucun bandeau n'affiche de barre de défilement parasite.

**Risques** — Conflit entre appui long et glisser (Kanban,
arborescence, blocs) ; cellules modifiables ; menu natif du texte
perdu ; bulle iOS de sélection.

✅ Livré le 27 septembre 2026 : menu d'entrée partagé (Ouvrir,
Dupliquer, Supprimer) sur le titre des lignes de tableau, les cartes
téléphone, galerie et Kanban, les événements du calendrier, les barres
de frise et l'agenda mobile ; menus sur les favoris et récents, la
corbeille, les widgets (le bouton « … » disparaît), appareils et clés
d'accès, calendriers externes, en-têtes de colonne du tableau et du
Kanban ; éditeur : menu du bloc et des lignes de tableau par appui long
sur la poignée, menu des signets et des commentaires, actions des
suggestions et des commentaires visibles au toucher ; en-tête de base
commun où seuls les onglets défilent, bandeaux mobiles sans barre de
défilement, fil d'Ariane tronqué, « + » et « Calculer » visibles au
toucher. 870 tests verts ; vérifié au navigateur sur ordinateur et en
largeur téléphone.

**Reste** — Appui long sur un vrai téléphone iOS et Android, sur chaque
surface (tap parasite après l'appui sur l'agenda, glisser sous le menu
sur calendrier et frise, bulle iOS). Supprimer une propriété depuis
l'en-tête et masquer une colonne Kanban attendent le serveur. Pas de
menu dans la vue « + N de plus » du calendrier, le calendrier global et
le widget calendrier. Poignée de bloc à moitié hors de l'écran sur
téléphone. Décisions : les widgets n'ont plus d'indice visible pour
Configurer et Retirer ; Entrée sur un jour du calendrier qui a déjà des
entrées en crée une nouvelle.

---

### `platform/gather-settings` · doing

✅ Livré le 27 septembre 2026 : un seul écran « Settings » qui défile,
sommaire à gauche (bande horizontale en haut sur téléphone), un clic
descend à la rubrique et l'adresse garde la rubrique pour y revenir
directement. Le journal d'audit n'apparaît qu'aux administrateurs. La
barre latérale n'a plus qu'une entrée « Settings », plus l'état des
sauvegardes quand il y a un problème. Vérifié au navigateur, ordinateur
et téléphone. Reste : rien.

**Pourquoi** — Le bas de la barre latérale empile sept entrées
d'administration (sauvegardes, import, export, appareils, clés
d'accès, journal, index de recherche, applications agenda) au milieu
des pages. La barre latérale doit rester aux pages.

**Périmètre** — Un seul écran « Settings », une page qui défile, avec
à gauche un sommaire : cliquer une entrée descend directement à sa
rubrique. Rubriques : Account (clés d'accès, appareils), Data
(sauvegardes, import, export, index de recherche), Calendars
(applications agenda), Security (journal d'audit, réservé aux
administrateurs). Le contenu des anciennes fenêtres s'affiche dans la
page, sans changer ce qu'il sait faire. La barre latérale garde une
seule entrée « Settings », plus l'état des sauvegardes seulement quand
il y a un problème. Sur téléphone, le sommaire passe en haut.

**Étapes** — Extraire le contenu de chaque fenêtre en bloc affichable
dans la page · écrire l'écran et son sommaire · alléger la barre
latérale · tests · vérification navigateur, ordinateur et téléphone.

**Fini quand** — La barre latérale n'a plus d'entrée d'administration
hormis « Settings », chaque rubrique est atteignable d'un clic dans le
sommaire, et une sauvegarde ratée reste visible depuis n'importe quel
écran.

**Risques** — Des tests visent les anciens boutons de la barre
latérale ; les fenêtres imbriquées (confirmation de suppression d'une
clé, appairage) doivent rester des fenêtres.

---

### `platform/adapt-mobile-layout` · doing

✅ Livré le 25 septembre 2026 : barre de navigation basse, bouton de
création flottant, panneaux qui remontent du bas, cibles tactiles,
appui long dans l'arborescence. Reste ci-dessous.

✅ Livré ensuite, le même jour : Kanban une colonne à la fois, calendrier
et frise en liste chronologique, panneaux fermés d'un glissement, zone
sûre de l'iPhone.

✅ Livré le 26 septembre 2026 : listes chargées par pages (arborescence,
corbeille, historique, journal), barre latérale affichée par morceaux,
et un gros import ne fait plus recharger l'arbre qu'une fois par
rafale.

**Reste** — Vérification sur un vrai téléphone.

**Pourquoi** — La moitié des usages de capture sont mobiles, et
l'interface est aujourd'hui pensée pour un grand écran.

**Périmètre** — Navigation basse, bouton de capture flottant,
présentation en cartes plutôt qu'en tableaux, barre d'outils d'édition
en bas, appui long pour déplacer, panneaux qui remontent du bas,
cibles tactiles confortables.

**Fini quand** — Sur un écran de téléphone, aucune action courante ne
demande de viser ni de zoomer.

**Origine** — `epics.md` Story 10.5 · `MEMORY.md` (report « pagination » et
barre latérale paresseuse à traiter en même temps)

---

## Épic `plugins`

Extension du produit par des modules métier (finances, administratif,
maison, santé…). **Épic entièrement à spécifier** : il n'existe
aujourd'hui qu'une liste d'intentions. À reconsidérer une fois les
épics précédents avancés — c'est un choix d'architecture lourd et
irréversible.

### `plugins/declare-capabilities` · todo · à spécifier

**Pourquoi** — Un module doit annoncer ce qu'il apporte et ce qu'il
exige, avant d'être installé.

**Périmètre** — Manifeste déclaratif : ce qu'il fournit, ce qu'il
consomme, les permissions demandées.

**Origine** — `epics.md` Épic 11 (FR70)

### `plugins/validate-permissions` · todo · à spécifier

**Pourquoi** — Personne n'active un module sans savoir ce qu'il va
lire.

**Périmètre** — Écran de validation des permissions avant activation.

**Origine** — `epics.md` Épic 11 (FR71)

### `plugins/sandbox-execution` · todo · à spécifier

**Pourquoi** — Un module qui plante ne doit pas emporter
l'application.

**Périmètre** — Exécution isolée, plantage contenu.

**Origine** — `epics.md` Épic 11 (FR72)

### `plugins/build-event-bus` · todo · à spécifier

**Pourquoi** — Des modules qui s'appellent directement finissent en
plat de nouilles.

**Périmètre** — Communication par événements et par bases partagées
uniquement ; aucun appel direct entre modules.

**Origine** — `epics.md` Épic 11 (FR73)

### `plugins/register-block-types` · todo · à spécifier

**Pourquoi** — Un module métier a besoin de ses propres briques de
contenu.

**Périmètre** — Des blocs apportés par un module apparaissent au même
niveau que les blocs natifs.

**Origine** — `epics.md` Épic 11 (FR5)

### `plugins/register-widget-types` · todo · à spécifier

**Pourquoi** — Même besoin côté tableau de bord.

**Périmètre** — Des widgets apportés par un module s'ajoutent au
choix existant.

**Origine** — `epics.md` Épic 11 (FR48)

### `plugins/detect-conflicts` · todo · à spécifier

**Pourquoi** — Deux modules qui revendiquent la même chose, ou un
module dont la dépendance manque, doivent être détectés à
l'installation, pas à l'usage.

**Périmètre** — Détection et signalement des conflits et des
dépendances cassées. Un module peut ajouter des étiquettes ; ajouter un
type de donnée reste une évolution du cœur.

**Origine** — `epics.md` Épic 11 (FR74, FR75)

---

## Dette et chantiers transverses

Les quelque trois cents reports hérités ont été triés le 25 septembre
2026 : `docs/deferred-triage.md` fait foi (déjà réglé, corrigé au
passage, ou reste à décider / à construire). Les deux anciennes listes
restent pour l'historique.

Les reports **assumés** (limitation de débit, pagination, journal
d'audit, niveaux de chiffrement, internationalisation, audit
d'accessibilité) sont documentés dans `MEMORY.md` avec leur raison —
ce ne sont pas des oublis.
