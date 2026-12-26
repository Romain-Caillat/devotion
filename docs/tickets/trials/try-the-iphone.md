# trials/try-the-iphone · Try Devotion on a real iPhone

**State** : to do

**Implements** : [Calendars served to the phone](../../platform/calendar/phone-calendar.md), [Contacts served to the phone](../../platform/calendar/contacts.md), [Item menus](../../platform/web-app/item-menus.md)

**Goal** : What was only tested in a phone-sized browser works in the hand.

**Scope** :

- Calendar app: events show, with place and link, and the alarm rings 30 minutes before.
- Contacts app: add, edit and delete a person in both directions.
- Long press on every surface: agenda, timeline, blocks, lists. No stray tap or selection bubble.
- Mobile layout, linked views and widgets: nothing needs aiming or zooming.
- Debug mode: choose an element with a tap and send the report.

**Done when** : Each line works, or has its own ticket.

**Start** : Covers `calendar-server/*`, `platform/adapt-mobile-layout`, `platform/report-ui-feedback`, `databases/embed-linked-views`.
