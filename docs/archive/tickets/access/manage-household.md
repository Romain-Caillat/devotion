# `access/manage-household` · en cours (serveur et écran faits, journal restant)

**État** — Serveur livré et testé (27 sept. 2026) : ajout d'une
personne, entrée depuis son propre appareil avec sa clé d'accès,
autorisation par l'administrateur (numéro tapé puis Face ID / YubiKey),
retrait d'un membre qui coupe tout.

Écran livré (27 sept. 2026) : dans Réglages, section « Foyer » (sous
Compte). Tout membre y voit les membres (nom, e-mail, administrateur,
date d'arrivée). L'administrateur ajoute une personne et reçoit le
lien à lui envoyer (bouton copier, montré une seule fois), voit les
invitations en cours et les retire, laisse entrer une personne en
tapant le numéro affiché sur son appareil puis Face ID / YubiKey (la
liste se rafraîchit toute seule pendant qu'il attend), et retire un
membre après une confirmation qui dit ce qui tombe et ce qui lui
revient. Page publique `/join` : la personne crée sa clé d'accès, voit
son numéro, attend, puis arrive connectée ; recharger la page pendant
l'attente retrouve le numéro. Textes en français et en anglais.

✅ Livré le 27 septembre 2026 : écran fusionné dans main. Vérifié au
navigateur en français : section « Foyer » sous Compte, « Ajouter une
personne » crée l'invitation et affiche le lien avec « Copier »,
l'invitation apparaît dans « Invitations en cours ». Écran lisible en
largeur téléphone.

**Reste** :
- les libellés des six lignes `member_*` dans le journal d'audit (le
  journal, désormais traduit, n'a pas encore de phrase pour ces six
  événements) ;
- pas de QR code pour le lien : aucun composant QR dans le projet,
  et pas de dépendance ajoutée pour ça ;
- 🔴 NON MESURÉ de bout en bout dans un vrai navigateur avec deux
  appareils et de vraies clés d'accès (tests automatiques seulement).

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
