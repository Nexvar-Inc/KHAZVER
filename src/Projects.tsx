import { useState } from 'react';
import {
  Archive, CalendarDays, Check, ChevronRight, CircleDot, ClipboardList, FileText, Flag, FolderKanban,
  GitBranch, History, Layers, Link2, Pencil, Plus, Search, Trash2, type LucideIcon,
} from 'lucide-react';
import { api, type Project, type ProjectDetail, type ProjectInput, type Stage, type Task, type TaskInput } from './api';
import {
  Attachments, Badge, Empty, Failure, Field, Form, LinkedChoice, Modal, OptionList, PageHead, PanelTitle,
  Row, dateInput, dateText, priorityNames, projectStatus, readDate, taskStatus, timeText, useData, useRun, useUI,
} from './ui';

const projectDefaults: ProjectInput = { number: '', parentId: null, title: '', body: '', status: 'active', priority: 'normal', dueAt: null };

function treeRows<T extends { id: number; parentId: number | null }>(items: T[]) {
  const ids = new Set(items.map(item => item.id));
  const groups = new Map<number | null, T[]>();
  for (const item of items) {
    const parent = item.parentId !== null && ids.has(item.parentId) ? item.parentId : null;
    const group = groups.get(parent) ?? [];
    group.push(item);
    groups.set(parent,group);
  }
  const result: { item: T; depth: number }[] = [];
  const add = (parent: number | null, depth: number) => {
    for (const item of groups.get(parent) ?? []) {
      result.push({ item, depth });
      add(item.id,depth + 1);
    }
  };
  add(null,0);
  return result;
}

export function ProjectsView() {
  const { route, navigate, revision, changed } = useUI();
  const list = useData(revision, () => api('projects',{ archived: false }));
  const [query, setQuery] = useState('');
  const [status, setStatus] = useState('all');
  const [priority, setPriority] = useState('all');
  const [sort, setSort] = useState('recent');
  const projects = list.data ?? [];
  const q = query.toLocaleLowerCase('ru').trim();
  const visible = projects.filter(item => (!q || `${item.number} ${item.title} ${item.body}`.toLocaleLowerCase('ru').includes(q))
    && (status === 'all' || item.status === status) && (priority === 'all' || item.priority === priority));
  if (sort === 'title') visible.sort((a,b) => a.title.localeCompare(b.title,'ru'));
  if (sort === 'deadline') visible.sort((a,b) => (a.dueAt ?? Infinity) - (b.dueAt ?? Infinity));
  const tree = treeRows(visible);
  return <>
    <PageHead title="Проекты" subtitle="Этапы, задачи и сроки">
      <button className="button primary" onClick={() => void navigate({ page: 'projects', id: route.id, create: true })}><Plus size={18}/>Новый проект</button>
    </PageHead>
    <div className={`split-layout ${route.id ? 'detail-open' : ''}`}>
      <section className="panel list-panel">
        <label className="search-field"><Search size={16}/><input aria-label="Поиск проектов" placeholder="Название или номер" value={query} onChange={e => setQuery(e.target.value)}/></label>
        <div className="list-filters">
          <select aria-label="Статус проектов" value={status} onChange={e => setStatus(e.target.value)}>
            <option value="all">Все статусы</option>{Object.entries(projectStatus).map(([key,label]) => <option key={key} value={key}>{label}</option>)}
          </select>
          <select aria-label="Приоритет проектов" value={priority} onChange={e => setPriority(e.target.value)}>
            <option value="all">Все приоритеты</option>{Object.entries(priorityNames).map(([key,label]) => <option key={key} value={key}>{label}</option>)}
          </select>
        </div>
        <select className="sort-select" aria-label="Сортировка проектов" value={sort} onChange={e => setSort(e.target.value)}>
          <option value="recent">По обновлению</option><option value="title">По названию</option><option value="deadline">По дедлайну</option>
        </select>
        {list.error && <Failure message={list.error} retry={list.reload}/>}
        {tree.map(({ item,depth }) => <button key={item.id} className={`list-item project-item ${route.id === item.id ? 'selected' : ''}`}
          style={{ paddingLeft: 12 + 15 * Math.min(depth,5) }} onClick={() => void navigate({ page: 'projects', id: item.id })}>
          <div className="list-meta mono">{depth > 0 && <GitBranch size={12}/>} {item.number}</div>
          <div className="list-title"><strong>{item.title}</strong></div>
          <div className="list-meta"><span>{projectStatus[item.status]}</span><span>{item.taskCount ? `${item.doneCount}/${item.taskCount}` : ''}</span></div>
        </button>)}
        {list.data && tree.length === 0 && <Empty icon={FolderKanban} title={q || status !== 'all' || priority !== 'all' ? 'Подходящих проектов нет' : 'Проектов пока нет'}/>}
      </section>
      {route.id ? <ProjectLoader key={`${route.id}-${route.task ?? ''}`} id={route.id} task={route.task} projects={projects}/>
        : <section className="panel empty-detail"><Empty icon={FolderKanban} title="Выберите проект из списка">
          <button className="button" onClick={() => void navigate({ page:'projects', create:true })}><Plus size={16}/>Создать проект</button>
        </Empty></section>}
    </div>
    {route.create && <ProjectForm projects={projects} close={() => void navigate({ page:'projects', id: route.id })}
      saved={async item => { changed(); await navigate({ page:'projects', id: item.id }); }}/>}
  </>;
}

function ProjectLoader({ id, task, projects }: { id: number; task?: number; projects: Project[] }) {
  const { revision } = useUI();
  const detail = useData(`${id}-${revision}`, () => api('project',{ id }));
  if (detail.error) return <Failure message={detail.error} retry={detail.reload}/>;
  if (!detail.data) return <section className="panel"><Empty title="Загрузка проекта…"/></section>;
  return <ProjectView detail={detail.data} autoTask={task} projects={projects}/>;
}

const projectTabs: { id: string; label: string; icon: LucideIcon }[] = [
  { id: 'overview', label: 'Обзор', icon: FolderKanban },
  { id: 'tasks', label: 'Этапы и задачи', icon: ClipboardList },
  { id: 'notes', label: 'Записи', icon: FileText },
  { id: 'files', label: 'Файлы', icon: Link2 },
  { id: 'journal', label: 'Журнал', icon: History },
];

function ProjectView({ detail, projects, autoTask }: { detail: ProjectDetail; projects: Project[]; autoTask?: number }) {
  const { changed, notice, navigate } = useUI();
  const { busy, run } = useRun();
  const { project, tasks, stages, journal, notes } = detail;
  const [tab, setTab] = useState(autoTask ? 'tasks' : 'overview');
  const [edit, setEdit] = useState(false);
  const progress = project.taskCount ? Math.round(100 * project.doneCount / project.taskCount) : 0;
  return <article className="panel detail-panel">
    <div className="entity-heading">
      <span className="eyebrow mono">{project.number}</span>
      <div className="heading-line"><h2>{project.title}</h2>
        {!project.archived && <button className="icon-button" title="Редактировать проект" aria-label="Редактировать проект" onClick={() => setEdit(true)}><Pencil size={17}/></button>}
      </div>
      <div className="meta-line"><Badge tone={project.status}>{projectStatus[project.status]}</Badge>
        <Badge tone={project.priority}><Flag size={12}/>{priorityNames[project.priority]}</Badge>
        {project.archived && <Badge>Архив</Badge>}</div>
    </div>
    <div className="detail-tabs">
      {projectTabs.map(({ id,label,icon: Icon }) => <button key={id} className={tab === id ? 'selected' : ''} onClick={() => setTab(id)}><Icon size={15}/>{label}</button>)}
    </div>
    {tab === 'overview' && <div className="detail-content">
      {project.body && <p className="entity-description">{project.body}</p>}
      <div className="info-grid">
        <div><span><CalendarDays size={14}/>Дедлайн</span><strong>{dateText(project.dueAt)}</strong></div>
        <div><span><CircleDot size={14}/>Создан</span><strong>{dateText(project.createdAt)}</strong></div>
        {project.parentId !== null && <div><span><GitBranch size={14}/>Родительский проект</span>
          <button className="button quiet small" onClick={() => void navigate({ page:'projects', id: project.parentId! })}>
            {projects.find(item => item.id === project.parentId)?.title ?? 'Открыть проект'}
          </button></div>}
      </div>
      <div className="progress-wrap">
        <div><strong>Прогресс</strong><span>{project.doneCount} из {project.taskCount} задач · {progress}%</span></div>
        <progress value={progress} max={100} aria-label="Прогресс проекта"/>
      </div>
      <button className="button" disabled={busy} onClick={() => void run(async () => {
        await api('archiveProject',{ id: project.id,archived: !project.archived });
        changed(); notice(project.archived ? 'Проект восстановлен' : 'Проект архивирован');
      })}><Archive size={16}/>{project.archived ? 'Восстановить' : 'В архив'}</button>
    </div>}
    {tab === 'tasks' && <ProjectTasks project={project} tasks={tasks} stages={stages} autoTask={autoTask}/>}
    {tab === 'notes' && <ProjectNotes project={project} notes={notes}/>}
    {tab === 'files' && <div className="detail-content"><Attachments owner={{ kind:'project', id: project.id }} editable={!project.archived}/></div>}
    {tab === 'journal' && <div className="detail-content">
      {journal.map(item => <div className="log-row" key={item.id}><History size={15}/><div><strong>{item.title}</strong><small>{item.action}</small></div>
        <time>{timeText(item.at)}</time></div>)}
    </div>}
    {edit && <ProjectForm project={project} projects={projects} close={() => setEdit(false)}
      saved={async () => { changed(); setEdit(false); }}/>}
  </article>;
}

function ProjectForm({ project, projects, close, saved }: {
  project?: Project; projects: Project[]; close: () => void; saved: (project: Project) => Promise<void>;
}) {
  const [fields, set] = useState<ProjectInput>(project ?? projectDefaults);
  const [due, setDue] = useState(dateInput(fields.dueAt));
  const { busy, run } = useRun();
  const patch = (value: Partial<ProjectInput>) => set(current => ({ ...current, ...value }));
  return <Modal title={project ? 'Редактировать проект' : 'Новый проект'} close={close} wide>
    <Form close={close} busy={busy} submit={project ? 'Сохранить' : 'Создать'} onSubmit={() => void run(async () =>
      saved(await api('saveProject',{ id: project?.id ?? null, fields: { ...fields, dueAt: readDate(due) } })))}>
      <div className="form-grid">
        <Field label="Название"><input required autoFocus maxLength={120} value={fields.title} onChange={e => patch({ title:e.target.value })}/></Field>
        <Field label="Номер"><input placeholder="Автоматически" maxLength={32} value={fields.number} onChange={e => patch({ number:e.target.value })}/></Field>
      </div>
      <Field label="Описание"><textarea rows={4} value={fields.body} onChange={e => patch({ body:e.target.value })}/></Field>
      <div className="form-grid">
        <Field label="Статус"><OptionList value={fields.status} choices={projectStatus} onChange={status => patch({ status })}/></Field>
        <Field label="Приоритет"><OptionList value={fields.priority} choices={priorityNames} onChange={priority => patch({ priority })}/></Field>
        <Field label="Дедлайн"><input type="datetime-local" value={due} onChange={e => setDue(e.target.value)}/></Field>
        <Field label="Родительский проект"><LinkedChoice value={fields.parentId} none="Верхний уровень" entries={projects.filter(entry => entry.id !== project?.id)}
          onChange={parentId => patch({ parentId })}/></Field>
      </div>
    </Form>
  </Modal>;
}

function ProjectTasks({ project, tasks, stages, autoTask }: { project: Project; tasks: Task[]; stages: Stage[]; autoTask?: number }) {
  const { changed } = useUI();
  const { busy, run } = useRun();
  const [stageEdit, setStageEdit] = useState<Stage | 'new'>();
  const [taskEdit, setTaskEdit] = useState<{ task?: Task; parent?: Task } | undefined>(() => {
    const item = tasks.find(node => node.id === autoTask);
    return !project.archived && item ? { task:item } : undefined;
  });
  const openStage = (stage: Stage | 'new') => setStageEdit(stage);
  const tree = treeRows(tasks);
  return <div className="detail-content">
    <PanelTitle title="Этапы" icon={Layers}>{!project.archived && <button className="button small" onClick={() => openStage('new')}><Plus size={15}/>Этап</button>}</PanelTitle>
    {stages.length === 0 && <p className="muted">Этапов пока нет.</p>}
    <div className="stage-list">{stages.map(stage => {
      const count = tasks.filter(task => task.stageId === stage.id);
      return <div className="stage" key={stage.id}><Layers size={16}/><strong>{stage.title}</strong>
        <small>{count.filter(task => task.status === 'done').length}/{count.length}</small>
        {!project.archived && <button className="icon-button" title="Редактировать этап" aria-label={`Редактировать этап ${stage.title}`}
          onClick={() => openStage(stage)}><Pencil size={15}/></button>}
      </div>;
    })}</div>
    <PanelTitle title="Задачи" icon={ClipboardList}>{!project.archived && <button className="button primary small" onClick={() => setTaskEdit({})}><Plus size={15}/>Задача</button>}</PanelTitle>
    {tasks.length === 0 && <Empty icon={ClipboardList} title="Задач пока нет"/>}
    {tree.map(({ item,depth }) => {
      const done = item.status === 'done';
      const stage = stages.find(stage => stage.id === item.stageId);
      return <div className="task-row" key={item.id} style={{ paddingLeft: 10 + 17 * Math.min(depth,7) }}>
        {depth > 0 && <ChevronRight size={12}/>}
        <button type="button" className={`task-check ${done ? 'done' : ''}`} aria-label={done ? 'Вернуть в работу' : 'Отметить выполненной'}
          title={done ? 'Вернуть в работу' : 'Отметить выполненной'} disabled={project.archived || busy}
          onClick={() => void run(async () => {
            await api('saveTask',{ id:item.id,fields:{ ...item,status:done ? 'todo' : 'done' } }); changed();
          })}>{done && <Check size={14}/>}</button>
        <button className="task-title" disabled={project.archived} onClick={() => setTaskEdit({ task:item })}>
          <strong>{item.title}</strong><small>{[stage?.title, item.dueAt ? timeText(item.dueAt) : '', item.dependencies.length ? `Зависимости · ${item.dependencies.length}` : ''].filter(Boolean).join(' · ')}</small>
        </button>
        <Badge tone={item.status}>{taskStatus[item.status]}</Badge>
        {!project.archived && <button className="icon-button" title="Добавить подзадачу" aria-label="Добавить подзадачу" onClick={() => setTaskEdit({ parent:item })}><Plus size={16}/></button>}
      </div>;
    })}
    {stageEdit && <StageForm project={project.id} stage={stageEdit === 'new' ? undefined : stageEdit}
      close={() => setStageEdit(undefined)} saved={() => { changed(); setStageEdit(undefined); }}/>}
    {taskEdit && <TaskForm project={project.id} task={taskEdit.task} parent={taskEdit.parent} stages={stages} tasks={tasks}
      close={() => setTaskEdit(undefined)} saved={() => { changed(); setTaskEdit(undefined); }}/>}
  </div>;
}

function StageForm({ project, stage, close, saved }: { project: number; stage?: Stage; close: () => void; saved: () => void }) {
  const { busy, run } = useRun();
  const [title, setTitle] = useState(stage?.title ?? '');
  return <Modal title={stage ? 'Редактировать этап' : 'Новый этап'} close={close}>
    <Form close={close} busy={busy} onSubmit={() => void run(async () => {
      await api('saveStage',{ project,stage:stage?.id ?? null,title }); saved();
    })}>
      <Field label="Название"><input required autoFocus maxLength={120} value={title} onChange={e => setTitle(e.target.value)}/></Field>
      {stage && <button type="button" className="button quiet danger" disabled={busy} onClick={() => {
        if (window.confirm('Удалить этап? Задачи будут перенесены в список без этапа.')) void run(async () => {
          await api('deleteStage',{ project,stage:stage.id }); saved();
        });
      }}><Trash2 size={16}/>Удалить этап</button>}
    </Form>
  </Modal>;
}

function TaskForm({ project, task, parent, stages, tasks, close, saved }: {
  project: number; task?: Task; parent?: Task; stages: Stage[]; tasks: Task[]; close: () => void; saved: () => void;
}) {
  const { busy, run } = useRun();
  const [fields, set] = useState<TaskInput>(task ?? {
    projectId: project, parentId: parent?.id ?? null, stageId: parent?.stageId ?? null,
    title:'', body:'', status:'todo', priority:'normal', dueAt:null, dependencies:[],
  });
  const [due, setDue] = useState(dateInput(fields.dueAt));
  const patch = (value: Partial<TaskInput>) => set(current => ({ ...current, ...value }));
  const choices = tasks.filter(item => item.id !== task?.id);
  return <Modal title={task ? 'Редактировать задачу' : parent ? 'Новая подзадача' : 'Новая задача'} close={close} wide>
    <Form close={close} busy={busy} onSubmit={() => void run(async () => {
      await api('saveTask',{ id:task?.id ?? null,fields:{ ...fields,dueAt:readDate(due) } }); saved();
    })}>
      <Field label="Название"><input required autoFocus maxLength={120} value={fields.title} onChange={e => patch({ title:e.target.value })}/></Field>
      <Field label="Описание"><textarea rows={3} value={fields.body} onChange={e => patch({ body:e.target.value })}/></Field>
      <div className="form-grid">
        <Field label="Статус"><OptionList value={fields.status} choices={taskStatus} onChange={status => patch({ status })}/></Field>
        <Field label="Приоритет"><OptionList value={fields.priority} choices={priorityNames} onChange={priority => patch({ priority })}/></Field>
        <Field label="Дедлайн"><input type="datetime-local" value={due} onChange={e => setDue(e.target.value)}/></Field>
        <Field label="Этап"><LinkedChoice value={fields.stageId} entries={stages} none="Без этапа" onChange={stageId => patch({ stageId })}/></Field>
        <Field label="Родительская задача"><LinkedChoice value={fields.parentId} entries={choices} none="Верхний уровень" onChange={parentId => patch({ parentId })}/></Field>
      </div>
      {choices.length > 0 && <fieldset className="dependency-list"><legend>Сначала выполнить</legend>
        {choices.map(item => <label key={item.id}><input type="checkbox" checked={fields.dependencies.includes(item.id)} onChange={e => patch({
          dependencies: e.target.checked ? [...fields.dependencies,item.id] : fields.dependencies.filter(id => id !== item.id),
        })}/>{item.title}</label>)}
      </fieldset>}
      {task && <button type="button" className="button quiet danger" disabled={busy} onClick={() => {
        if (window.confirm(`Удалить задачу «${task.title}»?`)) void run(async () => { await api('deleteTask',{ project,id:task.id }); saved(); });
      }}><Trash2 size={16}/>Удалить задачу</button>}
    </Form>
  </Modal>;
}

function ProjectNotes({ project, notes }: Pick<ProjectDetail, 'project' | 'notes'>) {
  const { navigate, revision, changed } = useUI();
  const { busy, run } = useRun();
  const [selected, set] = useState<number | null>(null);
  const docs = useData(revision, async () => (await Promise.all([
    api('documents',{ kind:'note',state:'active',query:'' }),
    api('documents',{ kind:'knowledge',state:'active',query:'' }),
  ])).flat());
  const choices = (docs.data ?? []).filter(item => !notes.some(added => added.id === item.id));
  return <div className="detail-content">
    <PanelTitle title="Прикреплённые записи" icon={FileText}/>
    {docs.error && <Failure message={docs.error} retry={docs.reload}/>}
    {!project.archived && <div className="inline-form">
      <LinkedChoice value={selected} onChange={set} entries={choices} none="Выберите заметку или запись"/>
      <button className="button" disabled={busy || selected === null} onClick={() => void run(async () => {
        if (selected !== null) { await api('linkNote',{ project:project.id,document:selected,linked:true }); set(null); changed(); }
      })}><Link2 size={15}/>Прикрепить</button>
    </div>}
    {notes.length === 0 && <Empty title="Прикреплённых записей пока нет"/>}
    {notes.map(item => <div className="linked-row" key={item.id}>
      <Row title={item.title} subtitle={item.kind === 'note' ? 'Заметка' : 'База знаний'} icon={FileText}
        onClick={() => void navigate({ page:item.kind === 'note' ? 'notes' : 'knowledge', id:item.id })}/>
      {!project.archived && <button className="icon-button" disabled={busy} title="Убрать связь" aria-label={`Убрать связь с ${item.title}`}
        onClick={() => void run(async () => { await api('linkNote',{ project:project.id,document:item.id,linked:false }); changed(); })}><Trash2 size={15}/></button>}
    </div>)}
  </div>;
}
