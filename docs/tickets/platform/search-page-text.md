# platform/search-page-text · Find a page by what it says

**State** : to specify

**Implements** : [Text search and case](../../platform/server/text-search.md)

**Goal** : Typing a word that is only inside a page finds that page.

**Scope** :

- Search the body of pages and the text of entries, not only titles. Accents and case ignored, as in mails.
- Show the sentence where the word was found, and open the page on it.
- Titles come first. What the person cannot read is never counted, and a protected value is found by its hint only.

**Done when** : A word present once in the body of an old page finds it in `Cmd+K`, in under half a second on the owner's data.

**Start** : Today `db::blocks::search_titles` reads `properties->>'title'` alone. Mails already have an accent-free search to copy.
