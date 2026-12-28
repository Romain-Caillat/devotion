# `capture/mark-mails-read` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Non lus en gras avec un point ; ouvrir un
mail le marque lu ; « Marquer comme non lu » ; compteur des non lus à
côté de « Mails ». L'état de départ vient de la vraie boîte ; un mail lu
ailleurs passe lu à la copie suivante ; un mail remis non lu dans
Devotion le reste, même lu dans la boîte. Devotion n'écrit jamais l'état
lu dans la boîte (aucune commande d'écriture reçue par la fausse boîte,
MESURÉ). Les mails déjà copiés apparaissent non lus jusqu'à la première
copie qui lit leur état dans la boîte, puis ceux déjà lus passent lus.

**Pourquoi** — Voir d'un coup d'œil ce qui n'a pas encore été lu.

**Périmètre**
- Un mail non lu se distingue dans la liste ; l'ouvrir le marque lu ;
  « Marquer comme non lu » depuis le mail.
- L'état de départ vient de la vraie boîte (un mail déjà lu ailleurs
  arrive lu). Ensuite, un mail lu ailleurs passe lu dans Devotion à la
  copie suivante ; l'inverse jamais, et Devotion n'écrit jamais l'état
  lu dans la vraie boîte.
- Le nombre de non lus à côté de « Mails » dans la barre latérale.

**Fini quand** — Contre la fausse boîte : un mail marqué lu sur le
serveur arrive lu, un autre arrive non lu, l'ouvrir le marque lu, une
recopie ne remet pas un mail lu à non lu, et la fausse boîte n'a reçu
aucune commande d'écriture.

**Origine** — Demande du propriétaire, 2 octobre 2026.
