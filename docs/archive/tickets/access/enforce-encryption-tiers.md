# `access/enforce-encryption-tiers` · doing

✅ Livré le 27 septembre 2026, sur une branche, sans écran : les
fondations cryptographiques (étape « Clés et emballage » et le modèle de
données du serveur).
- Les deux clés, Secret et YubiKey, naissent sur l'appareil. Le serveur
  n'en garde que des copies chiffrées : une par passkey capable de PRF
  (Face ID, Touch ID, YubiKey) pour la clé Secret, une par YubiKey pour
  la clé YubiKey, et une pour la carte papier de 24 mots, qui n'ouvre
  que les champs Secret.
- Ajouter ou retirer une copie demande un geste de passkey. Une copie
  est toujours attachée à la passkey qui vient de répondre. La dernière
  façon d'ouvrir un niveau ne peut être retirée, ni directement, ni en
  supprimant sa passkey.
- Une passkey sans PRF est signalée clairement (« cette clé d'accès ne
  sait pas ouvrir les champs protégés »), sans être confondue avec une
  mauvaise clé.
- Un champ protégé est chiffré sur l'appareil ; le serveur ne lit que
  son indice en clair : recherche, index sémantique, filtres, formules,
  agendas et carnets d'adresses, export tableur. Un appareil restreint
  ou un lien invité ne reçoit que l'indice, et aucun fichier protégé.
  Le téléphone n'écrase jamais un champ protégé par synchronisation.
- Une colonne peut être déclarée Secret ou YubiKey : elle refuse alors
  toute valeur lisible. La passer en protégé n'est possible qu'une fois
  toutes ses valeurs chiffrées, et efface l'ancienne valeur lisible de
  l'historique et de la corbeille. ⚠️ Les sauvegardes déjà faites la
  gardent jusqu'à leur expiration.
- Fichiers joints protégés : nom, type et contenu chiffrés, toujours
  proposés en téléchargement.
- Session de déverrouillage en mémoire seulement : 15 minutes pour
  Secret, quelques minutes après chaque usage pour YubiKey, tout se
  referme quand la page est masquée ou à la déconnexion ; les champs
  YubiKey sont refusés dans le navigateur. « Copier » vide le
  presse-papiers après 60 secondes.
- Tests serveur (copies, geste, niveaux, dernière copie, indice seul pour
  les appareils restreints et les invités, index, historique et
  corbeille) et interface (vecteurs publiés, formats, session, absence
  de PRF, presse-papiers) verts.

✅ Livré le 27 septembre 2026, sur une seconde branche : les écrans des
étapes 2 à 4 (choix de protection, déverrouillage, aperçu et copie).
- **Un champ protégé s'affiche masqué** avec son indice (« 🔒 FR76 ••••
  0189 ») et trois boutons toujours visibles : Afficher, Copier,
  Modifier. Afficher et Copier demandent la passkey quand le niveau est
  verrouillé ; une seule demande suffit pour plusieurs champs. Une
  valeur affichée se remasque dès que le niveau se referme.
- **Dans le navigateur**, un champ YubiKey propose « Ouvrir dans
  l'application » au lieu de s'ouvrir ; dans l'application installée,
  il s'ouvre avec la YubiKey.
- **Protéger une valeur seule** : clic droit, appui long ou Maj+F10 sur
  le nom du champ, en haut de la fiche, puis « Protéger ce champ… » :
  niveau, valeur, indice. La valeur est chiffrée sur l'appareil avant
  l'envoi, et la fenêtre prévient que l'ancienne valeur lisible quitte
  l'historique et la corbeille mais reste dans les sauvegardes déjà
  faites.
- **Protéger une colonne entière** depuis l'éditeur de propriété
  (Texte, Nombre, Date) : une étape à part, confirmée, avec le même
  avertissement et un compteur ; chaque valeur est chiffrée sur
  l'appareil, puis la colonne refuse les valeurs lisibles. Une colonne
  Texte peut garder ses 4 derniers caractères comme indice ; une
  colonne Nombre ou Date n'en garde aucun, puisque l'indice serait la
  valeur elle-même.
- **Premier champ d'un niveau** : la clé naît à ce moment, attachée à
  la passkey qui répond, et la fenêtre dit que cette passkey sera
  seule à l'ouvrir tant qu'aucune copie de secours n'existe.
- **Fichiers joints protégés** : « Protéger un fichier… » dans le bloc
  fichier d'une page. Le fichier est chiffré avant l'envoi ; la page ne
  garde que l'indice, jamais le vrai nom. Aperçu (images et PDF) et
  Télécharger le déchiffrent sur l'appareil.
- **Pastille de verrouillage** en haut de la fenêtre tant qu'un niveau
  est ouvert (« Secrets ouverts · 12 min »), avec « Verrouiller
  maintenant ».
- Agendas, frises et regroupements placent une valeur protégée d'après
  son indice ; glisser une fiche dont la date est protégée ne fait
  rien, pour ne jamais la réécrire en clair.

✅ Livré le 27 septembre 2026, sur une autre branche : les écrans
d'inscription et de récupération (étape 5), dans Réglages, section
« Protection des données ».
- **Activer la protection** avec Face ID ou Touch ID, ou avec une
  YubiKey. Un seul geste : les clés sont créées sur l'appareil et rangées
  derrière la clé d'accès touchée, et les champs Secret restent ouverts
  15 minutes. Un navigateur qui annonce ne pas savoir le faire est signalé
  d'emblée ; une clé d'accès qui ne le sait pas est expliquée, et rien
  n'est enregistré.
- **État** : pour chaque clé d'accès, ce qu'elle ouvre (Secret, YubiKey,
  ou rien encore), et la date de la carte. Deux avertissements : pas de
  carte, une seule YubiKey.
- **YubiKey de secours** : trois gestes (une clé qui ouvre déjà, la
  nouvelle YubiKey pour l'inscrire, puis pour recevoir les clés), avec le
  conseil de la ranger hors de la maison. La fenêtre ne propose que la
  nouvelle YubiKey au dernier geste. Une YubiKey sans PRF n'est pas
  inscrite.
- **Carte de récupération** : 24 mots affichés une fois, imprimables,
  trois mots à retaper avant tout enregistrement, puis un seul geste. Une
  nouvelle carte remplace l'ancienne, dont les mots n'ouvrent plus rien.
  Les mots ne quittent pas la fenêtre et s'effacent à sa fermeture.
- **Nouvel appareil** (« Autoriser une clé d'accès ») : ouvrir une fois
  avec une autre clé d'accès, ou avec la carte, puis toucher la clé de
  l'appareil. Une faute de frappe dans les mots est signalée avant tout
  geste.
- Côté serveur, une copie ajoutée passe désormais par lots d'une ou deux
  (une par niveau, chacune son sel), sous un seul geste, tout ou rien :
  c'est ce qui permet à une YubiKey de recevoir les deux clés d'une
  touche.
- Tests : serveur (lots, sel partagé refusé, lot refusé en entier, carte
  remplacée), appareil (parcours complets sur le vrai chiffrement, avec
  des clés d'accès simulées : activation, carte puis nouvel appareil,
  YubiKey de secours, absence de PRF), écran (état, activation refusée
  faute de PRF, carte enregistrée seulement après les trois mots).

⚠️ Écart assumé : dans le navigateur, la clé des champs YubiKey n'existe
jamais. L'activation et la YubiKey de secours y couvrent les champs
Secret seulement ; les champs YubiKey s'activent depuis l'application
installée, en y ajoutant une YubiKey.

🔴 NON MESURÉ : l'impression de la carte dans la fenêtre de l'application
Mac ; les écrans n'ont pas été vus dans un vrai navigateur ; une vraie
YubiKey qui rend deux sorties PRF d'une touche.

✅ Livré le 28 septembre 2026 : les trois branches (fondation, écrans
des champs et fichiers, section « Protection des données ») fusionnées
dans main ; la migration des copies de clés porte le numéro 039.
Vérifié au navigateur sur ordinateur, en français : la section
« Protection des données » s'affiche avec son explication et les deux
boutons d'activation ; « Protéger ce champ… » s'ouvre au clic droit
sur le nom d'un champ texte d'une fiche, avec Secret, YubiKey (réservé
à l'application), la valeur, l'indice et l'avertissement du premier
champ. 🔴 NON MESURÉ : tout geste réel de passkey (activation,
déverrouillage, affichage d'un champ masqué, carte, YubiKey de
secours) — l'automate du navigateur ne sait pas produire le PRF.

✅ Livré le 2026-10-01 : la suite des écrans et du serveur, puis une
revue de sécurité, corrigée le même jour.
- **Rendre ordinaire** : sur un champ protégé, « Rendre ordinaire… »
  prévient que la valeur redevient lisible par le serveur, la recherche
  et l'assistant, la déchiffre sur l'appareil et la réécrit lisible. Dans
  une colonne protégée, le même geste rend toute la colonne ordinaire,
  avec un compteur ; une valeur qui ne s'ouvre pas arrête tout avant le
  moindre changement. Sans réseau, c'est refusé avant tout geste : la
  valeur déchiffrée n'attend jamais sur l'appareil.
- **Baisser la protection d'une colonne** (vers Ordinaire, ou de YubiKey
  à Secret) n'est permis qu'au propriétaire de la base, avec un geste de
  passkey de plus (celui de la YubiKey pour une colonne YubiKey), et
  laisse une ligne au journal. Une session volée ou un membre du foyer
  qui peut seulement modifier ne le peut plus. Relever une colonne reste
  permis à qui peut la modifier.
- **Protéger un fichier déjà joint en clair** : « Protéger ce fichier… »
  dans le menu d'un bloc fichier ou image. Le fichier est chiffré sur
  l'appareil et renvoyé à sa place, puis sa copie lisible est effacée
  partout : le fichier, l'historique, la corbeille, le document lu et
  l'exemple appris de ce document-là seulement. Seul le propriétaire de
  la page peut le faire : chiffré avec les clés de quelqu'un d'autre, le
  fichier lui serait perdu. Rien n'est effacé dans la corbeille,
  l'historique ou les documents d'une autre personne, et un fichier joint
  ailleurs est refusé avant tout geste. Si l'opération échoue en route,
  la page montre de nouveau le fichier lisible et l'action se relance.
  Un lien vers ce fichier dans le texte garde ses mots. Le fichier
  téléchargé pour être chiffré ne reste pas dans le cache de l'appareil.
- **Ouvrir dans l'application** : depuis un champ YubiKey dans le
  navigateur, le lien ouvre la même page dans l'application installée,
  qui ne fait qu'y naviguer : rien n'est affiché, déverrouillé ni écrit.
  Sous Windows et Linux, le lien rejoint la fenêtre déjà ouverte au lieu
  de lancer une seconde copie de l'application.
- **Aucune clé de l'appareil n'ouvre les champs** : le déverrouillage
  propose alors « Autoriser une clé d'accès », qui ouvre directement le
  bon formulaire des Réglages.
- **Journal** : chaque copie de clé ajoutée ou retirée (quelle passkey,
  quel niveau, la passkey qui a confirmé ; jamais la copie elle-même),
  et chaque colonne dont la protection baisse.
- **La clé YubiKey ne se range que dans une YubiKey, vérifié par le
  serveur** : il garde, à l'inscription, comment chaque passkey est
  jointe, et refuse d'y ranger la clé YubiKey si elle a été inscrite
  comme Face ID, Touch ID, un téléphone par QR code ou une passkey
  synchronisée. Une YubiKey de secours remplacée par erreur par un
  téléphone le dit, avec la marche à suivre. ⚠️ Ce contrôle repose sur
  ce que le navigateur déclare : il arrête une erreur de bonne foi, pas
  un appareil malveillant.
- L'ancien niveau de chiffrement par bloc, lu par personne, est retiré.
- Tests verts : 1 328 côté serveur, 1 314 côté interface, avec des
  gestes de passkey simulés et le vrai chiffrement.

**Reste** — La copie de la clé Secret derrière la biométrie propre à
chaque appareil (Secure Enclave, Keystore) et sa transmission à un
nouvel appareil lors de son autorisation, qui demandent du code natif.
La lecture d'une YubiKey sur iPhone (étape 6). Un membre du foyer qui
peut modifier une fiche peut encore y protéger une valeur, ou relever
une colonne, avec ses propres clés : le propriétaire ne peut plus la
lire (même cause que pour les fichiers, corrigée pour eux seulement).
Un aperçu d'image ou de PDF affiché avant la protection peut rester
dans le cache de l'appareil. Aucune liste des modèles de gestionnaires
de mots de passe synchronisés : l'indication « synchronisable » couvre
ce cas, le modèle est seulement gardé.
🔴 NON MESURÉ, tous les essais réels : aucun geste réel de passkey, de
PRF ou de YubiKey (les tests simulent le geste) ; le PRF dans un vrai
navigateur, dans la fenêtre de l'application Mac et avec une vraie
YubiKey ; ce que chaque navigateur déclare d'une passkey à
l'inscription (attachement, transports, modèle, « synchronisable »)
pour une YubiKey, Face ID, Touch ID et un téléphone par QR code ; la
copie juste après la demande de passkey dans Safari.
🔴 NON MESURÉ : les fenêtres « Rendre ordinaire » et « Protéger ce
fichier » et le lien « Autoriser une clé d'accès », jamais vus dans un
vrai navigateur ni dans l'application Mac ; l'ouverture réelle de
l'application Mac par le lien (il faut l'application installée) ;
iPhone et Android, réglés mais ni construits ni essayés ; Windows et
Linux, la fenêtre unique jamais lancée.
DÉDUIT, non exécuté : l'installation et le lien de récupération gardent
le mode de connexion de la passkey, par le même chemin que l'ajout
d'une clé, qui est testé.

Écarts assumés par rapport à la tâche : la carte papier n'emballe pas la
clé YubiKey (décision du 27 septembre), et chaque valeur est chiffrée
directement sous la clé du niveau, sans clé par champ, ce qui permet de
dupliquer une page ou de renommer une colonne sans rien perdre (détail
dans `docs/security-model.md`, annexe technique).

**Pourquoi** — La colonne qui porte le niveau de chiffrement existe en
base mais n'est lue par personne. Aujourd'hui, un numéro de passeport
ou un IBAN est lisible par le serveur comme n'importe quel titre.

**Périmètre**
- **Trois sortes de données.**
  - **Ordinaires**, environ 90 % : aucune friction. Elles sont protégées
    par le réseau privé NetBird, les passkeys et le chiffrement du
    disque. Recherche, IA, agendas et carnets d'adresses marchent.
  - **Secrètes** : elles s'ouvrent avec Face ID, Touch ID ou n'importe
    laquelle de vos passkeys.
  - **YubiKey** : elles ne s'ouvrent qu'avec une YubiKey présente, la
    principale ou celle de secours.
- **Le choix se fait par champ et par fichier joint**, pas par base.
  Pour chaque champ et chaque fichier, vous choisissez Ordinaire,
  Secret ou YubiKey.
- **Une clé par niveau.** La clé des champs secrets est rangée sur
  chaque appareil derrière la biométrie, et dans les YubiKeys. La clé
  des champs YubiKey n'est rangée que dans les YubiKeys.
- **Déverrouillage par session.** Un Face ID ouvre tous les champs
  secrets pendant 15 minutes sur cet appareil ; tout se referme quand
  l'écran se met en veille. Un champ YubiKey demande la clé à chaque
  fois, et la valeur ouverte reste visible quelques minutes.
- **Aperçu en clair.** À la saisie, un champ secret reçoit un indice
  lisible choisi par vous : les 4 derniers chiffres d'un IBAN, la date
  d'expiration d'un passeport. La recherche, l'identification et les
  rappels d'expiration marchent sur cet indice. Seule la valeur
  complète est protégée.
- **Copier sans afficher.** « Copier » demande le même geste que
  l'ouverture du champ, met la valeur dans le presse-papiers et l'en
  efface après 60 secondes.
- **Navigateur.** Les champs secrets s'ouvrent aussi dans l'application
  web, puisque le serveur n'est joignable que par NetBird. ⚠️ Revers
  assumé : un serveur piraté pourrait piéger la page web pendant une
  session ouverte. Les champs YubiKey ne s'ouvrent que dans
  l'application installée.
- **iPhone.** Lire une YubiKey sur iPhone demande un travail natif (NFC
  ou Lightning) dans l'application installée. Au début, les champs
  YubiKey ne s'ouvrent que sur le Mac (🔴 NON MESURÉ, d'après la
  documentation de Yubico).
- **Récupération tant que le propriétaire est seul** : une YubiKey de
  secours rangée hors de la maison (copie complète, pas un morceau) et
  une carte de récupération papier. La carte rend les champs secrets.
  ⚠️ Elle ne rend pas les champs YubiKey : perdre les deux YubiKeys,
  c'est perdre ces champs.
- **Ce que le serveur ne voit plus.** Les valeurs secrètes et YubiKey
  sont illisibles pour le serveur, donc pour la recherche, l'index
  sémantique, les agendas et carnets d'adresses exposés, et l'IA. Seul
  l'aperçu en clair y participe.
- **Appareils restreints et liens invités** : ils ne détiennent aucune
  clé, donc ils ne voient que l'aperçu en clair (DÉDUIT). C'est le
  troisième filtre des appareils restreints, prévu mais pas appliqué
  par `access/enforce-device-scope`.

**Étapes**
1. **Clés et emballage** : les deux clés, leurs copies par appareil
   derrière la biométrie, par passkey et par YubiKey ; chiffrement des
   valeurs et des fichiers sur l'appareil ; transmission de la clé à un
   nouvel appareil lors de son autorisation.
2. **Choix de protection** : sur chaque champ et chaque fichier joint,
   Ordinaire, Secret ou YubiKey, avec l'indice en clair demandé à la
   saisie ; passer un champ existant en Secret le chiffre et efface
   l'ancienne valeur lisible du serveur, historique et corbeille
   compris. ⚠️ Les sauvegardes déjà faites la gardent jusqu'à leur
   expiration.
3. **Session de déverrouillage** : 15 minutes par appareil après Face
   ID, fermeture à la mise en veille ; YubiKey demandée à chaque
   ouverture ; refus des champs YubiKey dans le navigateur.
4. **Aperçu et copie** : l'aperçu alimente recherche, index et rappels ;
   « Copier » sans afficher, presse-papiers vidé après 60 secondes.
5. **Récupération** : inscription de la YubiKey de secours, carte de
   récupération papier imprimée et vérifiée à la création, parcours
   « nouvel appareil » qui s'en sert.
6. **Plus tard** : lecture native de la YubiKey sur iPhone (NFC ou
   Lightning).

**Fini quand**
- La valeur complète d'un champ secret est absente du serveur
  (historique et corbeille compris), de la recherche et de l'index,
  mais son aperçu s'y trouve.
- Ce champ s'ouvre après Face ID dans l'application Mac et dans le
  navigateur, et se referme après 15 minutes ou à la mise en veille.
- Un champ YubiKey est refusé dans le navigateur, et s'ouvre dans
  l'application Mac avec l'une ou l'autre YubiKey.
- Sur un appareil neuf, la YubiKey de secours rend les champs secrets
  et YubiKey ; la carte papier rend les champs secrets.
- Après « Copier », le presse-papiers est vide au bout de 60 secondes.
- Un appareil restreint ne voit que l'aperçu.

**Origine** — `epics.md` Story 4.7 · `MEMORY.md` (report « niveaux de chiffrement »)

**Décisions**
- 27 sept. 2026 — La protection porte sur des **champs et des fichiers
  joints**, pas sur des bases entières. Titres, dates et corps de page
  restent des données ordinaires.
- 27 sept. 2026 — Compromis validé par le propriétaire : trois sortes
  de données (ordinaires, secrètes, YubiKey), une clé par niveau,
  déverrouillage de 15 minutes, aperçu en clair, copie sans afficher,
  champs secrets ouverts dans le navigateur. Le niveau « Face ID **et**
  YubiKey » est abandonné, le niveau « audité » disparaît.
- 27 sept. 2026 — Récupération : YubiKey de secours hors de la maison
  et carte papier tant que le propriétaire est seul. Le coffre de
  récupération séparé et les proches du foyer viendront avec l'arrivée
  du foyer. Détails dans `docs/zero-knowledge-recovery.md`, section
  *Décision retenue*, le mémo sur la récupération des champs secrets.
