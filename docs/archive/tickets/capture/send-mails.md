# `capture/send-mails` · doing (livré, rangement iCloud à essayer sur l'iPhone)

**✅ Livré, 2 oct. 2026 — iCloud ne range pas la copie dans Envoyés**
(MESURÉ par le propriétaire sur l'iPhone). Devotion la range lui-même,
pour iCloud seulement : le mail exact qui est parti (pièces jointes et
Cci compris) est gardé jusqu'au rangement ; à chaque essai Devotion
vérifie d'abord qu'Envoyés ne le contient pas déjà (même identifiant),
sinon l'y ajoute, marqué lu ; nouvel essai toutes les 5 minutes,
abandon après 7 jours (la copie de Devotion reste dans tous les cas).
La session de lecture reste incapable d'écrire ; le rangement a sa
propre session, qui ne sait que vérifier et ajouter dans Envoyés.
Hypothèses : iCloud reconnu à son serveur (`imap.mail.me.com`) ; les
mails envoyés avant ce changement ne sont pas rangés après coup (seul
leur texte est gardé). **Fini quand** : contre la fausse boîte réglée
comme iCloud, un envoi apparaît une fois dans son Envoyés, la boîte n'a
reçu que cet ajout ; une réponse perdue après l'ajout ne donne pas de
second exemplaire ; Gmail inchangé ; puis l'essai sur l'iPhone.
MESURÉ contre la fausse boîte (test d'intégration) : le mail est rangé
une fois, lu, Cci compris ; une réponse perdue après l'ajout puis un
nouvel essai laissent un seul exemplaire ; la boîte n'a reçu que cet
ajout ; la copie suivante le fond avec celle de Devotion ; une boîte
type Gmail ne reçoit rien. 🔴 NON MESURÉ : sur le vrai iCloud.


**✅ Livré le 2026-10-02** — Répondre, Répondre à tous, Transférer
(pièces jointes d'origine comprises) et Nouveau message, en texte
simple, citation et « RE: »/« TR: » préparés, en-têtes de fil posés ;
pièces ajoutées depuis l'appareil (25 Mo) ; brouillon enregistré au fil
de la frappe, dans Devotion seulement ; « Annuler » pendant 10 s.
L'envoi passe en TLS direct (Gmail) ou en STARTTLS exigé (iCloud), refuse
un serveur qui ne chiffre pas, se teste dans Réglages › Mails › Envoi
avant d'être gardé. Le mail figure aussitôt dans Envoyés de Devotion,
puis se confond avec la copie du fournisseur. Échec lisible, brouillon
gardé ; si la réponse du serveur se perd après l'envoi du contenu,
Devotion dit que le mail est peut-être parti et ne renvoie jamais seul.
MESURÉ contre le faux serveur d'envoi (tests d'intégration et
navigateur) : une réponse annulée ne part pas, puis part une seule fois
dans son fil, Cci absent des en-têtes ; un transfert part avec sa pièce
jointe d'origine et une pièce ajoutée ; un serveur sans chiffrement est
refusé ; un mauvais mot de passe donne une erreur sans le mot de passe ;
Envoyés montre un seul mail une fois la copie du fournisseur arrivée ;
une autre personne et un appareil restreint obtiennent 404 ; la fausse
boîte de lecture n'a reçu aucune commande d'écriture.
🔴 NON MESURÉ : l'essai réel sur Gmail et iCloud, dont la conservation
de l'identifiant de message par le fournisseur (sinon Envoyés montre le
mail deux fois) et le rangement dans Envoyés sur le téléphone côté
iCloud ; les ports 465 et 587 sortants depuis le serveur de production.

**Pourquoi** — Répondre à un mail sans quitter Devotion : la facture qui
demande une confirmation, le notaire qui attend une pièce. Aujourd'hui il
faut repasser par la messagerie du téléphone.

**Ce que la personne voit**
```
┌ Répondre à : Marie Dupont ──────────────────────────┐
│ De     moi@gmail.com                       ▾        │
│ À      Marie Dupont <marie.dupont@notaire.fr>  ✕    │
│ Cc     + ajouter            Cci  + ajouter          │
│ Objet  RE: Compromis de vente                       │
│ ┌─────────────────────────────────────────────────┐ │
│ │ Bonjour Marie, c'est noté, je signe lundi.      │ │
│ │                                                 │ │
│ │ Le 1 oct. 2026, Marie Dupont a écrit :          │ │
│ │ > Vous trouverez ci-joint le projet…            │ │
│ └─────────────────────────────────────────────────┘ │
│ 📎 Joindre    compromis-signé.pdf ✕                 │
│ [Envoyer]               Brouillon enregistré        │
└─────────────────────────────────────────────────────┘
puis, 10 s : « Envoyé · Annuler »
```

**Périmètre**
- Depuis un mail : **Répondre**, **Répondre à tous**, **Transférer** (les
  pièces jointes d'origine suivent, lues dans la boîte). Depuis l'écran
  Mails : **Nouveau message**.
- **De** : la boîte du mail d'origine, ou au choix si la personne en a
  plusieurs ; son nom en expéditeur.
- **À / Cc / Cci** : adresses tapées, avec des suggestions tirées des
  mails déjà copiés de la personne (et d'elle seule).
- **Texte simple**. Une réponse cite le mail d'origine en dessous
  (« Le …, … a écrit : » puis le texte précédé de `>`) ; l'objet prend
  « RE: » ou « TR: » ; les en-têtes de fil (In-Reply-To, References)
  gardent la conversation groupée chez le destinataire.
- **Pièces jointes** ajoutées depuis l'appareil, 25 Mo au total (la
  limite courante des fournisseurs).
- **Brouillon** gardé dans Devotion seulement, jamais dans la boîte ;
  retrouvé en rouvrant la rédaction.
- **Envoi différé de 10 s** avec « Annuler » ; ensuite le serveur envoie
  par SMTP chez le fournisseur de la boîte, TLS et certificat vérifiés,
  serveur à adresse privée refusé comme pour la lecture, avec le mot de
  passe d'application déjà gardé chiffré ; serveur SMTP deviné pour
  Gmail, iCloud, Fastmail et OVH, sinon saisi dans Réglages › Mails.
  **Gmail et iCloud d'abord** : ce sont les boîtes que le propriétaire
  branchera (2 oct. 2026). Gmail envoie par `smtp.gmail.com` (465, TLS
  direct) ; iCloud par `smtp.mail.me.com` sur le seul port 587, en
  STARTTLS : l'envoi doit savoir passer en chiffré sur une connexion
  ouverte en clair, et refuser de continuer si le serveur ne le propose
  pas.
- **Après l'envoi** : le mail figure aussitôt dans « Envoyés » de
  Devotion (Devotion garde sa propre copie de ce qu'il envoie) ; quand
  le fournisseur en range une dans sa boîte, les deux se confondent (même
  identifiant de message), sans doublon.
- **Échec** : raison lisible (mot de passe refusé pour l'envoi,
  destinataire refusé, serveur injoignable), jamais le mot de passe ; le
  brouillon reste.
- **Qui** : la personne propriétaire de la boîte, depuis un appareil de
  confiance ; ni les appareils restreints, ni les liens invités, ni
  l'assistant. Plafond de 100 envois par jour et par personne. Le
  journal note « mail envoyé » (qui, quelle boîte), jamais les
  destinataires ni l'objet.

**Fini quand**
- Contre un faux serveur d'envoi de développement (comme la fausse boîte
  de lecture) : une réponse part avec sa citation et ses en-têtes de
  fil, un transfert avec la pièce jointe d'origine, un nouveau message
  avec une pièce ajoutée ; « Annuler » dans les 10 s n'envoie rien ; un
  mauvais mot de passe donne une erreur lisible sans le mot de passe ;
  le mail envoyé figure dans Envoyés de Devotion, une seule fois même
  quand le fournisseur le range aussi ; la fausse boîte de lecture n'a
  reçu aucune commande d'écriture.
- Une autre personne du foyer, un appareil restreint, un invité : 404.
- Essai réel : le propriétaire répond à un mail depuis Devotion ; la
  réponse arrive chez le destinataire, dans le même fil.

**Étapes** — 1. l'envoi côté serveur (SMTP en TLS direct et en
STARTTLS, envoi différé, copie gardée par Devotion, faux serveur
d'envoi) ; 2. la rédaction (répondre, répondre à tous, nouveau,
brouillon) ; 3. les pièces jointes (ajout, transfert) ; 4. Réglages ›
Mails (serveur d'envoi, test) et l'essai réel, **sur Gmail et sur
iCloud**, en regardant à chaque fois si le mail apparaît dans
« Envoyés » sur le téléphone.

**Hors périmètre** — Mise en forme riche (gras, liens, images dans le
texte) ; envoi programmé ; accusé de lecture ; signature ; envoi par
l'assistant (décision à part) ; et **jamais** supprimer, déplacer,
archiver ni marquer lu dans la vraie boîte.

**Risques**
- ⚠️ **Rangement dans « Envoyés » de la vraie boîte** (décision ci-dessous)
  : Gmail range lui-même tout mail parti par son SMTP ; Fastmail
  seulement si l'option « Sent Items on SMTP » est cochée dans ses
  réglages ; iCloud et OVH, d'après les retours d'utilisateurs, non
  (🔴 NON MESURÉ). Pour ces boîtes, un mail envoyé depuis Devotion
  n'apparaîtra pas dans Envoyés sur le téléphone ; il figure dans
  Devotion. **iCloud étant une boîte principale du propriétaire**, l'essai
  réel tranche : si iCloud ne range rien, le propriétaire décide s'il
  admet, pour iCloud seulement, que Devotion range lui-même la copie
  (une écriture IMAP, l'ajout d'un message, jamais une suppression).
- ⚠️ Envoyer est un geste sortant, sans retour après les 10 s.
- ⚠️ Une session volée pourrait écrire au nom de la personne : appareil
  de confiance seulement, plafond quotidien, journal.
- 🔴 NON MESURÉ : que le mot de passe d'application de lecture serve
  aussi à l'envoi. D'après les fournisseurs, oui pour Gmail, iCloud et
  OVH ; Fastmail demande un mot de passe d'application ouvert à l'envoi.
  Sinon, Réglages › Mails demande un second mot de passe.
- 🔴 NON MESURÉ : que le serveur de production joigne les serveurs
  d'envoi (ports 465 et 587 sortants).

**Décisions**
- 2 oct. 2026 — **Jamais de suppression** : ni suppression, ni
  déplacement, ni corbeille, ni effacement dans la vraie boîte, même une
  fois l'envoi là. Envoyer est la seule écriture admise.
- 2 oct. 2026 — Le rangement dans « Envoyés » est laissé au fournisseur :
  aucune écriture IMAP (pas d'APPEND), la session de lecture reste
  incapable d'écrire. Devotion garde sa propre copie de ce qu'il envoie.
- 2 oct. 2026, après l'essai réel — **Exception iCloud** : iCloud ne
  range rien ; Devotion y ajoute lui-même la copie dans Envoyés (une
  écriture IMAP, l'ajout d'un message, jamais une suppression ni un
  changement d'un mail existant). Gmail reste laissé au fournisseur.

**Origine** — Demande du propriétaire, 2 octobre 2026.
