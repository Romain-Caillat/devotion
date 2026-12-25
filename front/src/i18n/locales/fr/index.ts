// platform/translate-the-interface — every namespace of the French
// interface, bundled as one chunk loaded only when French is shown.
// French is the reference: its shape types every `t()` key.
// Adding a namespace: NAMESPACES in ../../config.ts, then here and in
// ../en/index.ts.
import common from './common.json'
import errors from './errors.json'
import auth from './auth.json'
import shell from './shell.json'
import sidebar from './sidebar.json'
import search from './search.json'
import trash from './trash.json'
import guest from './guest.json'
import database from './database.json'
import databaseLayouts from './databaseLayouts.json'
import globalCalendar from './globalCalendar.json'
import globalViews from './globalViews.json'
import editor from './editor.json'
import dashboard from './dashboard.json'
import settings from './settings.json'
import devices from './devices.json'
import backups from './backups.json'
import importNs from './import.json'
import exportNs from './export.json'
import semanticIndex from './semanticIndex.json'
import audit from './audit.json'
import permissions from './permissions.json'
import calendarApps from './calendarApps.json'
import household from './household.json'
import linkedViews from './linkedViews.json'
import debug from './debug.json'
import protection from './protection.json'
import assistant from './assistant.json'
import questions from './questions.json'
import documents from './documents.json'
import mail from './mail.json'
import tasks from './tasks.json'
import agents from './agents.json'
import plugins from './plugins.json'

export default {
  common,
  errors,
  auth,
  shell,
  sidebar,
  search,
  trash,
  guest,
  database,
  databaseLayouts,
  globalCalendar,
  globalViews,
  editor,
  dashboard,
  settings,
  devices,
  backups,
  import: importNs,
  export: exportNs,
  semanticIndex,
  audit,
  permissions,
  calendarApps,
  household,
  linkedViews,
  debug,
  protection,
  assistant,
  questions,
  documents,
  mail,
  tasks,
  agents,
  plugins,
}
