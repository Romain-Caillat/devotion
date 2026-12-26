# `access/sign-in-without-password` · doing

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
