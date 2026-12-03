import { invoke } from '@tauri-apps/api/core';

export type Kind = 'note' | 'knowledge';
export type DocState = 'active' | 'archived' | 'deleted';
export type Priority = 'low' | 'normal' | 'high' | 'urgent';
export type ProjectStatus = 'planned' | 'active' | 'paused' | 'done';
export type TaskStatus = 'todo' | 'doing' | 'done';
export type Repeat = 'once' | 'daily' | 'weekly' | 'monthly' | 'interval';
export type Color = 'none' | 'red' | 'amber' | 'green' | 'blue' | 'violet';
export type Page = 'home' | 'notes' | 'knowledge' | 'reminders' | 'projects' | 'ideas' | 'archive' | 'settings' | 'backups' | 'sync';
export type Route = { page: Page; id?: number; task?: number; create?: boolean; query?: string; archived?: boolean };

export interface DocumentInput {
  title: string;
  body: string;
  category: string;
  tags: string;
  favorite: boolean;
  pinned: boolean;
  color: Color;
}
export interface Document extends DocumentInput {
  id: number;
  kind: Kind;
  state: DocState;
  revision: number;
  createdAt: number;
  updatedAt: number;
}
export interface History { id: number; changedAt: number; snapshot: Document }
export interface ProjectInput {
  number: string;
  parentId: number | null;
  title: string;
  body: string;
  status: ProjectStatus;
  priority: Priority;
  dueAt: number | null;
}
export interface Project extends ProjectInput {
  id: number;
  archived: boolean;
  createdAt: number;
  updatedAt: number;
  taskCount: number;
  doneCount: number;
}
export interface Stage { id: number; title: string }
export interface TaskInput {
  projectId: number;
  parentId: number | null;
  stageId: number | null;
  title: string;
  body: string;
  status: TaskStatus;
  priority: Priority;
  dueAt: number | null;
  dependencies: number[];
}
export interface Task extends TaskInput { id: number }
export interface Activity { id: number; entity: 'project' | 'note' | 'knowledge' | 'reminder' | 'idea'; entityId: number; title: string; action: string; at: number }
export interface ProjectDetail { project: Project; stages: Stage[]; tasks: Task[]; notes: Document[]; journal: Activity[] }
export interface IdeaInput { title: string; body: string; category: string; priority: Priority; projectId: number | null }
export interface Idea extends IdeaInput { id: number; convertedProjectId: number | null; archived: boolean; createdAt: number; updatedAt: number }
export interface ReminderInput {
  title: string;
  body: string;
  priority: Priority;
  anchorAt: number;
  repeat: Repeat;
  intervalMinutes: number | null;
  documentId: number | null;
  projectId: number | null;
}
export interface Reminder extends ReminderInput { id: number; nextAt: number | null; archived: boolean; createdAt: number }
export interface Alert { id: number; reminderId: number; title: string; body: string; priority: Priority; dueAt: number; notifyAt: number; sentAt: number | null }
export interface DueTask { id: number; projectId: number; projectTitle: string; title: string; dueAt: number }
export interface Dashboard {
  activeProjects: number;
  notes: number;
  upcomingCount: number;
  overdueCount: number;
  upcoming: Reminder[];
  overdue: DueTask[];
  activity: Activity[];
  newIdeas: Idea[];
}
export type Owner = { kind: 'document' | 'project'; id: number };
export interface Attachment { id: number; name: string; size: number; createdAt: number }
export interface Settings { dataDir: string; activeFolder: string; closeToTray: boolean; autostart: boolean; schemaVersion: number; mobile: boolean }
export interface LinkState { running: boolean; address: string | null; internet: boolean; localAddress: string | null; publicUrl: string | null; paired: boolean; lastSync: number | null }
export interface LocalNetwork { address: string; prefix: number; name: string }
export interface PairCode { code: string; qr: string }
export interface SyncConfirmation { fingerprint: string; choice: 'pc' | 'phone' }
export interface SyncConflictEntry { table: string; title: string; field: string; pc: string; phone: string }
export type SyncConflict = { status: 'conflict'; fingerprint: string; entries: SyncConflictEntry[] };
export type SyncResult = ({ status: 'done'; at: number } | SyncConflict) & { via: 'local' | 'internet' };

type Id = { id: number };
type Archived = { archived: boolean };
type NoArgs = Record<string, never>;
type Operations = {
  dashboard: [NoArgs, Dashboard];
  documents: [{ kind: Kind; state: DocState; query: string }, Document[]];
  document: [Id, Document];
  createDocument: [{ kind: Kind; fields: DocumentInput }, Document];
  saveDocument: [Id & { revision: number; fields: DocumentInput }, Document];
  documentState: [Id & { state: DocState }, void];
  history: [Id, History[]];
  restoreVersion: [Id & { version: number }, Document];
  projects: [Archived, Project[]];
  project: [Id, ProjectDetail];
  saveProject: [{ id: number | null; fields: ProjectInput }, Project];
  archiveProject: [Id & Archived, void];
  saveStage: [{ project: number; stage: number | null; title: string }, void];
  deleteStage: [{ project: number; stage: number }, void];
  saveTask: [{ id: number | null; fields: TaskInput }, number];
  deleteTask: [Id & { project: number }, void];
  linkNote: [{ project: number; document: number; linked: boolean }, void];
  ideas: [Archived, Idea[]];
  saveIdea: [{ id: number | null; fields: IdeaInput }, number];
  archiveIdea: [Id & Archived, void];
  convertIdea: [Id, number];
  reminders: [Archived, Reminder[]];
  saveReminder: [{ id: number | null; fields: ReminderInput }, number];
  archiveReminder: [Id & Archived, void];
  alerts: [NoArgs, Alert[]];
  resolveAlert: [Id & { snoozeMinutes: number | null }, void];
  attachments: [{ owner: Owner }, Attachment[]];
  addAttachment: [{ owner: Owner }, Attachment | null];
  saveAttachment: [Id, string | null];
  removeAttachment: [Id, void];
  imageData: [Id & { document: number }, string | null];
  exportDocument: [Id & { json: boolean }, string | null];
  importDocument: [{ kind: Kind }, Document | null];
  backup: [NoArgs, string | null];
  restore: [NoArgs, string | null];
  settings: [NoArgs, Settings];
  closeToTray: [{ enabled: boolean }, void];
  autostart: [{ enabled: boolean }, void];
  moveData: [NoArgs, string | null];
  revealData: [NoArgs, void];
  openLink: [{ url: string }, void];
  testNotification: [NoArgs, void];
  syncStatus: [NoArgs, LinkState];
  syncNetworks: [NoArgs, LocalNetwork[]];
  syncStart: [{ address: string }, void];
  syncInternetStart: [{ publicUrl: string | null; localAddress: string | null }, void];
  syncStop: [NoArgs, void];
  syncReset: [NoArgs, void];
  syncCode: [NoArgs, PairCode];
  syncPair: [{ code: string }, void];
  syncForget: [NoArgs, void];
  syncScan: [NoArgs, string | null];
  syncRun: [{ confirm: SyncConfirmation | null }, SyncResult];
  syncReady: [{ ready: boolean }, void];
  finishClose: [{ exit: boolean }, void];
};

export const api = <K extends keyof Operations>(operation: K, params: Operations[K][0]) =>
  invoke<Operations[K][1]>('workspace', { request: { operation, ...params } });
