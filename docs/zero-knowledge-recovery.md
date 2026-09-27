# Retrouver ses champs secrets quand on a tout perdu

**Statut** : mémo de conception, en attente du choix du propriétaire.
**Date** : 27 sept. 2026
**Ticket** : `access/enforce-encryption-tiers`, appliquer les niveaux de chiffrement

## Le problème en une phrase

Décision prise le 27 sept. 2026 : le niveau zéro-connaissance protège des
**champs marqués secrets**, par exemple un numéro de passeport, un IBAN, un
code ou une note médicale. Ils sont déchiffrés sur vos appareils après Face ID
ou YubiKey. Les titres et les dates restent lisibles par le serveur, pour que
l'agenda, les rappels et le tableau de bord continuent de marcher.

La question ouverte : **vous perdez tous vos appareils et votre YubiKey. Comment
relisez-vous vos champs secrets ?** Le serveur ne peut pas vous les rendre,
c'est le principe même. Il faut donc qu'une autre pièce existe quelque part,
et tout le travail consiste à choisir laquelle, et à qui la confier.

> ⚠️ Ce mémo s'écarte de `docs/security-model.md`. Ce document chiffre le
> **contenu** (corps de page, fichiers) et laisse **toutes** les valeurs de
> propriété lisibles. Or un champ secret est justement une valeur de
> propriété. Il faudra réaligner ce document une fois le choix arrêté. Le
> niveau Coffre (YubiKey seule, clé jamais stockée) reste **hors de ce
> mémo** : lui appliquer une récupération contredirait sa promesse.

## Contre quoi on se protège, en mots simples

| Situation | Ce qu'on veut |
|---|---|
| Quelqu'un vole le serveur, un disque ou une sauvegarde | Il voit les titres et les dates, jamais les champs secrets. |
| Quelqu'un prend la main sur le serveur allumé (administrateur piraté) | Voir la limite ci-dessous. |
| Quelqu'un vole un compte (session, téléphone déverrouillé d'un membre) | Il ne relit que ce que ce membre relit déjà, et ne peut pas lancer une récupération en silence. |
| Un proche de confiance devient malveillant, ou se fait voler son téléphone | Seul, il ne peut rien lire. |
| Vous perdez tout (incendie, vol du sac avec téléphone, ordinateur et YubiKey) | Vous récupérez vos champs secrets en quelques jours, sans mot de passe à retenir. |

🔴 **La limite qu'il faut connaître.** L'application web est servie par le
serveur lui-même. Un serveur piraté *pendant qu'il tourne* peut glisser du
code qui recopie la clé juste après votre Face ID. Le zéro-connaissance tient
donc contre le vol de disque, de sauvegarde ou une lecture passive. Face à un
serveur piraté et actif, il ne tient que dans **l'application installée**
(Tauri), dont l'interface est embarquée et ne vient pas du serveur (DÉDUIT de
l'architecture, pas vérifié). Conséquence pratique : les champs secrets
devraient ne se déverrouiller que dans l'application installée, ou au moins
le navigateur doit être présenté comme moins sûr.

🔴 **Le compte n'est pas la clé.** Aujourd'hui, celui qui fait tourner le
serveur peut fabriquer un lien de secours pour rentrer dans un compte
(`docs/passkeys.md`, paragraphe *Recovery link (last resort)*). C'est voulu et ça doit rester
vrai pour l'accès. Mais ce lien ne doit **jamais** suffire à relire les champs
secrets, sinon le zéro-connaissance n'existe pas. Entrer dans son compte et
retrouver sa clé sont deux choses séparées.

## Comment ça marche au quotidien (avant toute récupération)

- Vous avez une **clé personnelle** unique. Elle ne quitte jamais vos appareils
  en clair.
- Chaque appareil de confiance garde sa copie **verrouillée par Face ID, Touch
  ID ou Windows Hello** : dans la puce sécurisée du téléphone ou de l'ordinateur,
  ou via votre passkey quand le système sait l'utiliser pour chiffrer.
- La **YubiKey** sert de clé de secours physique : elle ouvre une copie de
  votre clé personnelle sur un ordinateur, et sur iPhone en NFC par
  l'application installée.
- **Nouvel appareil** : quand un appareil de confiance l'autorise (le parcours
  actuel où vous tapez le numéro à quatre chiffres), il lui transmet aussi
  votre clé, directement, chiffrée pour ce seul appareil. Le serveur fait
  passer le paquet sans pouvoir l'ouvrir. Rien de nouveau à apprendre.
- **Base partagée** (passeports de la famille partagés avec votre conjoint) :
  chaque membre a sa propre copie de la clé de cette base. Si vous perdez
  tout, votre conjoint relit déjà ces champs. C'est une récupération gratuite
  pour les données partagées, pas pour vos données personnelles.
  À l'arrivée d'un membre, sa clé se vérifie une fois en face à face, sinon un
  serveur piraté pourrait se faire passer pour lui et recevoir la clé de la base.

Tant qu'il vous reste **un seul** appareil de confiance ou votre YubiKey, il
n'y a pas de récupération à faire : vous autorisez un nouvel appareil et c'est
fini. La suite ne concerne que la perte totale.

## Les systèmes existants, en bref

| Système | Principe | Ce qu'on en retient |
|---|---|---|
| Apple, contact de récupération | Votre clé est enfermée dans un paquet gardé par le proche, et Apple garde la clé du paquet. Le proche vous donne un code à six chiffres après vous avoir parlé. Apple ne sait pas qui sont vos contacts. | Deux moitiés inutiles seules : l'une chez un proche, l'autre chez l'opérateur. C'est exactement notre variante « serveur plus un proche ». |
| Apple, clé de récupération et Protection avancée | Un code de 28 caractères à imprimer. Pour activer la Protection avancée, Apple **impose** un contact ou une clé de récupération. | Obliger à mettre en place au moins une voie de secours avant d'activer les champs secrets. |
| Trousseau iCloud | Séquestre protégé par le code de l'appareil, dans des boîtiers matériels qui s'autodétruisent après quelques essais ratés (🔴 NON MESURÉ, de mémoire). | Pas reproductible chez soi : on n'a pas ces boîtiers. |
| WhatsApp, sauvegarde chiffrée | Clé de 64 chiffres, ou mot de passe vérifié par un boîtier matériel qui limite les essais. Passkey possible depuis peu. | Sans boîtier, un code court protégé par le serveur ne tient pas face à un serveur volé. |
| Signal, code PIN | Le PIN est vérifié dans des enclaves sécurisées chez trois clouds différents, avec un nombre d'essais limité. | Même leçon : c'est du matériel spécialisé qu'un serveur domestique n'a pas. |
| 1Password, kit d'urgence et organisateur de famille | Une feuille avec la clé secrète ; en famille, un organisateur peut remettre un membre en selle. | Le kit, c'est la clé papier. L'organisateur, c'est un proche qui répare *sans lire* les données. |
| Bitwarden et Proton, accès d'urgence | Un proche demande l'accès, vous avez jusqu'à 30 jours pour refuser (Proton permet aussi zéro attente), sinon il **lit votre coffre**. | C'est de l'**héritage**, pas de la récupération. À garder séparé : un contact de récupération ne doit jamais lire vos données. |
| Proton, phrase et fichier de récupération | Douze mots, ou un fichier gardé sur vos appareils de confiance. | Variante « papier » ; le fichier sur appareil ne sert à rien en cas de perte totale. |
| Argent (portefeuille), gardiens | La majorité de vos gardiens approuve, puis un délai de sécurité de 36 h pendant lequel vous pouvez annuler (🔴 NON MESURÉ, de mémoire). | Le délai avec annulation possible est la bonne protection contre des gardiens abusés. |
| Keybase, clé papier | La clé papier est traitée comme un appareil de plus (🔴 NON MESURÉ, de mémoire). | Idée simple et robuste. |
| Passkeys synchronisées (extension PRF) | La passkey sait produire un secret qui déchiffre votre clé ; elle se resynchronise si vous récupérez votre compte Apple ou Google. | Voie de secours gratuite, mais qui délègue la sécurité à Apple ou Google. |

## Les candidats

### A. Clé papier seule

**Pour vous** : à l'activation, Devotion affiche une phrase de 24 mots à
imprimer et à ranger (coffre, chez le notaire). Perte totale : vous tapez la
phrase sur un nouvel appareil, c'est fini, sans attente.
**Pour casser** : trouver la feuille. Rien d'autre.
**Si la feuille est perdue** : données perdues.
**Coût** : faible (quelques jours).
**Verdict** : vous n'en voulez pas seule, avec raison : une feuille qu'on ne
revoit jamais est souvent introuvable le jour venu, et elle suffit à elle seule
à tout ouvrir.

### B. Récupération par e-mail

**Pour vous** : « J'ai tout perdu », un lien arrive par e-mail, vous relisez
tout.
**Pour casser** : prendre le serveur **ou** votre boîte mail. Un serveur piraté
écrit lui-même ses e-mails.
**Verdict** : 🔴 l'e-mail n'est **pas** une pièce de récupération. Si l'e-mail
suffit, c'est que le serveur a la clé, et ce n'est plus du zéro-connaissance.
L'e-mail reste utile comme **canal d'alerte** (voir le candidat E).

### C. Passkey synchronisée (Apple ou Google fait le secours)

**Pour vous** : rien à faire. Vous perdez tout, vous récupérez votre compte
Apple (avec *votre* contact de récupération Apple), la passkey revient sur le
nouvel iPhone, Face ID, et vos champs secrets s'ouvrent.
**Pour casser** : prendre votre compte Apple ou Google, **et** avoir un
compte Devotion ouvert.
**Si ça rate** : supprimer la passkey dans les réglages du téléphone efface
cette copie de la clé sans prévenir. Changer d'écosystème (d'iPhone à
Android) la perd aussi.
**Coût** : moyen, compris dans le travail du quotidien.
**Verdict** : excellente voie **en plus**, jamais la seule. 🔴 NON MESURÉ :
que l'application Tauri (vue web d'iOS et d'Android) laisse bien passer cette
fonction des passkeys.

### D. Proches de confiance, « deux pièces sur trois » (sans le serveur)

**Pour vous** : vous désignez trois proches du foyer. Votre clé est coupée en
trois morceaux (partage de Shamir) : deux morceaux quelconques la
reconstituent, un seul ne dit rien. Perte totale : deux proches valident
depuis leur téléphone, après vous avoir vu ou appelé.
**Pour casser** : convaincre ou pirater **deux proches**. Le serveur n'y peut
rien, même volé.
**Si un proche est indisponible** : il en reste deux. Si deux le sont, il
faut la clé papier (qui peut compter comme un morceau).
**Faiblesse** : aucune attente possible et aucune alerte garantie. Deux proches
d'accord, ou deux téléphones volés, et c'est ouvert tout de suite, sans que
vous le sachiez.
**Coût** : moyen à élevé (voir l'estimation plus bas).

### E. Serveur plus un proche, avec délai et alertes (recommandé)

**Pour vous** : votre clé est coupée en deux moitiés. **Le serveur garde une
moitié. L'autre moitié est confiée, en copies séparées, à chacun de vos
proches de confiance (deux ou trois) et, si vous le voulez, à une clé papier.**
Perte totale :
1. Sur un nouvel appareil, vous rentrez dans votre compte (demande à un
   appareil de confiance d'un autre membre, ou lien de secours de
   l'administrateur).
2. Vous lancez « J'ai perdu tous mes appareils ». **Un compte à rebours de 72 h
   démarre.** Tous vos appareils, votre e-mail et les administrateurs du foyer
   sont alertés, et n'importe lequel de vos appareils peut **annuler d'un
   geste**.
3. Vous appelez ou voyez **un** proche. Il vérifie que c'est bien vous et
   touche « Aider » sur son téléphone (Face ID). Sa moitié part vers votre
   nouvel appareil, chiffrée pour lui seul.
4. À la fin des 72 h, le serveur libère sa moitié. Votre appareil recolle les
   deux et vos champs secrets s'ouvrent. Vous remettez ensuite en place de
   nouvelles moitiés.

Avec la clé papier, pas besoin de proche : papier plus serveur, après le même
délai.

**Pour casser** : il faut **à la fois** la moitié du serveur **et** une
moitié de proche ou le papier.
- Serveur volé seul : rien.
- Un proche seul, ou son téléphone volé : rien.
- Deux proches complices : rien, puisque la moitié du serveur est obligatoire.
- Compte volé plus un proche trompé : le vol est **retardé de 72 h et
  annoncé** partout. Vous annulez depuis n'importe quel appareil encore en
  votre possession.
- 🔴 Serveur piraté **et** un proche (ou le papier) : cassé, et le délai ne
  protège plus, puisque c'est le serveur qui le compte. C'est le reste du
  risque, et le proche qui vérifie votre voix est alors le vrai garde-fou.

**Si le proche est indisponible** : un autre proche fait l'affaire, ou la clé
papier. Tous indisponibles et pas de papier : les champs secrets sont perdus.
Les titres, les dates et les documents non secrets, eux, restent là.

**Coût** : moyen à élevé, mais c'est le seul qui donne à la fois l'attente, les
alertes et la résistance au vol du serveur.

### F. Mélange D + E : « deux pièces sur quatre », le serveur compte pour une

Le serveur, deux proches et le papier font chacun une pièce ; deux pièces
suffisent. C'est plus disponible que E (deux proches réparent même si la
moitié du serveur est perdue), mais on retrouve le défaut de D : deux proches
ouvrent sans attente ni alerte. Présenté pour être complet.

## Comparaison

| | Serveur volé | Un proche malveillant | Deux proches complices | Compte volé | Serveur piraté + 1 proche | Sans aucun proche | Délai + alertes |
|---|---|---|---|---|---|---|---|
| A. Papier seul | tient | — | — | tient | tient | oui, si papier | non |
| B. E-mail | 🔴 cassé | — | — | 🔴 cassé | 🔴 cassé | oui | oui |
| C. Passkey synchronisée | tient | — | — | tient* | tient | oui, via Apple ou Google | non |
| D. Deux sur trois | tient | tient | 🔴 cassé | tient | tient | papier | non |
| **E. Serveur + un proche** | **tient** | **tient** | **tient** | **retardé + annoncé** | 🔴 cassé | **papier + délai** | **oui** |
| F. Deux sur quatre | tient | tient | 🔴 cassé | retardé | 🔴 cassé | papier + délai | partiel |

\* tient tant que le compte Apple ou Google n'est pas volé lui aussi.

## Recommandation

**E, complété par C et par une clé papier facultative** :

1. **Au quotidien** : la clé sur chaque appareil derrière Face ID ou Windows
   Hello, la YubiKey comme copie physique, la passkey synchronisée comme copie
   de plus quand le système le permet (candidat C).
2. **Perte totale** : serveur plus **un** proche du foyer, **72 h** d'attente,
   alertes sur tous les appareils, par e-mail et aux administrateurs, annulation
   d'un geste.
3. **Clé papier facultative**, qui remplace un proche (toujours avec les 72 h).
4. **Activer les champs secrets exige au moins une voie de secours** (deux
   proches, ou un proche plus le papier), comme Apple l'impose pour sa
   Protection avancée.
5. **Désigner un proche se fait en face à face** : les deux téléphones côte à
   côte, un QR code ou quatre mots lus à voix haute. Sans ça, un serveur
   piraté pourrait se glisser à la place du proche et recevoir sa moitié.
6. **Le proche ne voit jamais vos données.** Il détient un morceau illisible
   et n'a qu'un bouton : « Aider ». L'héritage (qu'un proche puisse *lire*
   après un décès) est un autre sujet, pour un autre ticket.
7. **Retirer un proche** change votre clé en coulisse et redistribue de
   nouvelles moitiés, sinon l'ancienne moitié resterait valable. Opération
   rapide, invisible pour vous.

⚠️ **Revers à assumer**
- Un proche doit être joignable et vous reconnaître. Sans proche ni papier, les
  champs secrets sont perdus : c'est le prix du zéro-connaissance.
- 72 h d'attente même quand c'est vraiment vous.
- **Sauvegardes** : la moitié du serveur doit se retrouver dans les sauvegardes,
  sinon une restauration casse toutes les récupérations. Mais alors une
  sauvegarde volée plus un proche ou le papier suffit. Deux choix, à trancher
  (voir *Open decisions* dans l'annexe) : la chiffrer avec la clé des
  sauvegardes actuelles (simple, risque ci-dessus), ou avec une clé serveur à
  part, rangée hors des sauvegardes (plus sûr, mais une restauration sans cette
  clé oblige chacun à refaire sa récupération).

## Ce qu'il reste à décider par vous

- E (serveur obligatoire) ou F (deux pièces quelconques sur quatre).
- Durée de l'attente : 72 h proposées (Argent 36 h, Bitwarden un jour minimum,
  Proton jusqu'à 30 jours).
- Déverrouillage des champs secrets dans le navigateur : autorisé avec
  avertissement, ou application installée seulement.
- Sauvegarde de la moitié du serveur : avec la clé des sauvegardes, ou avec une
  clé à part.

## Sources

- [Apple, contact de récupération](https://support.apple.com/en-us/102641) ·
  [sécurité du contact de récupération](https://support.apple.com/guide/security/account-recovery-contact-security-secafa525057/web) ·
  [clé de récupération](https://support.apple.com/en-us/109345) ·
  [Protection avancée](https://support.apple.com/en-us/108756)
- [Bitwarden, accès d'urgence](https://bitwarden.com/help/emergency-access/)
- [Proton, accès d'urgence](https://proton.me/support/emergency-access) ·
  [récupération des données](https://proton.me/blog/data-recovery-end-to-end-encryption) ·
  [phrase de récupération](https://proton.me/support/recovery-phrase)
- [1Password, récupération en famille](https://support.1password.com/recovery/)
- [WhatsApp, sauvegardes chiffrées](https://engineering.fb.com/2021/09/10/security/whatsapp-e2ee-backups/)
- [Signal SVR3, OSDI 2024](https://www.usenix.org/conference/osdi24/presentation/connell) ·
  [Signal, Secure Value Recovery](https://signal.org/blog/secure-value-recovery/)
- [Passkeys et PRF pour le chiffrement (Corbado, 2026)](https://www.corbado.com/blog/passkeys-prf-webauthn) ·
  [Yubico, guide du PRF](https://developers.yubico.com/WebAuthn/Concepts/PRF_Extension/Developers_Guide_to_PRF.html)

---

## Technical appendix (English)

### Key hierarchy

```
UMK (per-user master key, 256-bit random, never on server in clear)
 ├── wraps DEK_db   (one data key per zero-knowledge database, or per user space)
 │     └── encrypts each secret field value (XChaCha20-Poly1305 or AES-256-GCM,
 │         AAD = block_id || property_id || schema version)
 └── wrapped by:
       - each device's key     (Secure Enclave / Keychain biometryCurrentSet,
                                Android Keystore + BiometricPrompt, TPM/Windows Hello)
       - each passkey PRF      (HKDF(prf_output, "devotion/umk-wrap/v1"))
       - each YubiKey          (CTAP2 hmac-secret, same HKDF)
       - recovery material     (see below)
Shared database: DEK_db is additionally wrapped to each member's X25519 public key.
```

Two levels matter: rotating the UMK (contact removed, suspected leak) only
rewraps a handful of DEKs, it never re-encrypts every field. Old recovery
shares keep reconstructing an **unchanged** secret, so removing a contact
**must** rotate the UMK and reissue every share.

Each user also has an X25519 identity key pair (private half wrapped by the
UMK) so that devices, contacts and co-members can encrypt to them.

### Day-to-day unwrapping

| Platform | Primary wrap | Notes |
|---|---|---|
| iOS / macOS (Tauri) | Keychain item, `kSecAccessControlBiometryCurrentSet`, Secure Enclave key for ECIES | Native plugin needed. |
| Android (Tauri) | Keystore AES key, `setUserAuthenticationRequired` + BiometricPrompt | Native plugin needed. |
| Windows / Linux desktop | Windows Hello / TPM where available; YubiKey hmac-secret | |
| Any, via WebAuthn | PRF extension on the passkey | Apple Passwords and Google Password Manager report PRF success; Windows Hello PRF since Feb 2026 (Corbado). 🔴 NOT MEASURED inside Tauri's WKWebView / Android WebView. |
| iPhone + YubiKey | Native CTAP2 over NFC (YubiKit) | Safari/iOS WebAuthn does not forward PRF to roaming authenticators (Yubico guide). |

The server stores every wrapped UMK copy (ciphertext only) keyed by
`(user_id, wrapper_kind, wrapper_id)`. Revoking a device deletes its row; it
does not require rotation unless the device is believed compromised.

**New device enrolment** reuses the existing approval ceremony: the new
device generates an X25519 key pair and shows its public-key fingerprint
along with the request; the approver, after the four-digit step-up, sends
`seal(UMK, new_device_pub)`. The server relays an opaque box. The fingerprint
check is what stops a malicious server substituting its own key; the
four-digit code alone does not bind the key.

### Recovery, recommended variant E ("server + one")

```
UMK = S ⊕ R                       (2-of-2 XOR split; both 256-bit)
S   stored server-side, encrypted under K_srv (see Open decisions: backups)
R   sealed separately to each recovery contact's identity key
    and optionally encoded as a 24-word BIP39-style paper key
```

Any holder of R alone, or the server alone, learns nothing. Two contacts
together still hold only R. This is the same shape as Apple's Recovery
Contact Packet (contact holds the encrypted packet, Apple holds the AES key).

Flow:
1. User regains *account* access (trusted device of another member, or
   `devotion-server recover`). Account access grants nothing cryptographic.
2. The user starts recovery from a fresh device that holds an ephemeral X25519
   key pair `E`. The server creates `recovery_request(user, E_pub, not_before
   = now + 72h)`, pushes notifications to every device of the user and to
   admins, emails the user, and writes an audit line. Any device of the user
   can cancel; a cancel is final for that request.
3. A contact opens the request, verifies the person out of band (call or in
   person), compares a short fingerprint of `E_pub` read aloud by the user,
   then unseals R with their own device key and returns `seal(R, E_pub)`.
4. After `not_before`, and if the request has not been cancelled, the server
   returns `seal(S, E_pub)`. Rate limit: one open request per user.
5. The device computes UMK, rotates it (new UMK', rewrap DEKs, new S', new R'
   to every contact, new paper key if one was enabled), and enrols itself.

Paper key path: same as the contact path, with R typed in instead of released.

### Variant D/F ("any k of n", Shamir)

Shamir over GF(2^8) on the 32-byte UMK, one share per contact, per paper key,
and optionally one for the server. It keeps working without the server share,
but a threshold that excludes the server cannot be delayed or announced.
Offered only if the owner values availability over the delay.

### Contact enrolment (the hard part)

The owner's device must obtain the contact's identity public key **without
trusting the server**: device-to-device QR scan, or a 4-word fingerprint of
`contact_pub` read aloud and compared. The sealed R is then uploaded. Each
contact row keeps `contact_pub_fingerprint`, verified at enrolment.

The verified list itself must not be trusted from the server: a freshly
recovered device has nothing local and would seal the new R' (step 5) to
whatever keys the server hands it, while the server already holds S'.
So the list of verified contact and co-member public keys is stored
**authenticated under the UMK** (MAC or AEAD with a UMK-derived key). Any
device holding the UMK checks it before sealing R or wrapping a DEK_db.
Same rule for shared databases: adding a household member requires a
fingerprint check before their key enters that list; skipping it is a
residual risk (a compromised server could receive the DEK_db).

### Threat-model notes

- **Active server compromise + web client**: the server serves the SPA and can
  exfiltrate the UMK after unlock. Zero-knowledge against an active attacker
  holds only in the bundled Tauri frontend. Decide whether the browser may
  unlock secret fields.
- **Email** is a notification channel. It is never a factor: a compromised
  server sends its own mail.
- **The delay** is enforced by the server, so it defends against a stolen
  account or a deceived contact, not against a compromised server. Against
  that, the contact's out-of-band identity check is the only control.
- **Synced passkeys** make Apple or Google account recovery a de-facto UMK
  recovery path; deleting the passkey silently drops that wrap. Treat PRF
  wraps as convenience copies, never as the sole wrap.
- **Vault tier** ("key never stored") is out of scope and must not get a
  recovery path.

### Open decisions

- **Backups vs K_srv**. MEMORY.md, section *Backups outlive the database they protect*: every archive already
  carries `DEVOTION_TOKEN_HMAC_KEY`. If S is encrypted under a key that
  travels with archives, then *archive + R* recovers the UMK. Alternative:
  `DEVOTION_RECOVERY_KEY` kept out of archives (on the host or on a separate
  medium). A restore without it invalidates every S and forces each user
  to re-establish recovery from a surviving device.
- Delay length (72 h proposed), and whether the owner may shorten it per user.
- Browser unlock allowed or not.
- Variant E vs F.

### Build estimate (DÉDUIT, not measured)

| Piece | Size |
|---|---|
| Crypto core (UMK/DEK hierarchy, field encryption, shared-DB wraps) in the shared crate + WASM or JS for the web | large |
| Native biometric key storage plugins (iOS, Android, desktop) | large |
| PRF and YubiKey hmac-secret wraps | medium |
| Device-to-device UMK handover in the existing approval flow | small |
| Paper key (encode, verify at setup by re-typing 3 words) | small |
| Recovery contacts: in-person enrolment, sealed shares, request, 72 h timer, notifications, cancel, rotation | medium-large |
| Shamir variant on top of E | small |
