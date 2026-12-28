# Only chosen columns leave for the phone's calendar

**State** : settled · 2026-09-27

**Rule** : A calendar event carries its title alone unless the database names the columns that go with it.

**Diagram** :

```text
database -> title
         -> place, notes, alarm: if chosen
```

**Why** : Calendar apps copy events to other clouds.

**Impacts** : A protected value leaves as its hint.

**Resolved by** : [Calendars served to the phone](../../platform/calendar/phone-calendar.md), [Contacts served to the phone](../../platform/calendar/contacts.md)
