import { useEffect, useState } from 'react';
import {
  AlarmClock, Archive, Bell, Check, Clock3, Copy, Database, Download, FileText, FolderKanban, HardDrive,
  Lightbulb, Link2, Plus, RotateCcw, Settings, ShieldCheck, Trash2, Upload,
} from 'lucide-react';
import { api, type Idea, type IdeaInput, type Reminder, type ReminderInput } from './api';
import { BRAND } from './brand';
import {
  Badge, Empty, Failure, Field, Form, LinkedChoice, Modal, OptionList, PageHead, PanelTitle, RevealFolder,
  Row, dateInput, priorityNames, readDate, repeatNames, timeText, useData, useRun, useUI,
} from './ui';

export function RemindersView() {
  const { route, navigate, revision, reminderRevision, changed, notice } = useUI();
  const { busy, run } = useRun();
  const list = useData(`${revision}-${reminderRevision}-${route.id ?? ''}`, async () => {
    const active = await api('reminders',{ archived:false });
    if (route.id && !active.some(item => item.id === route.id)) {
      const archived = (await api('reminders',{ archived:true })).find(item => item.id === route.id);
      if (archived) return [...active,archived];
    }
    return active;
  });
  const alerts = useData(`${revision}-${reminderRevision}`, () => api('alerts',{}));
  const selected = list.data?.find(item => item.id === route.id);
  const [editing, setEditing] = useState(false);
  const open = (item: Reminder) => { setEditing(false); void navigate({ page:'reminders', id:item.id }); };
  const closeForm = () => { setEditing(false); if (route.create) void navigate({ page:'reminders', id:route.id }); };
  const restore = async (item: Reminder) => {
    await api('archiveReminder',{ id:item.id, archived:!item.archived });
    changed(); notice(item.archived ? 'Напоминание восстановлено' : 'Напоминание архивировано');
  };
  return <>
    <PageHead title="Напоминания" subtitle="Сроки и повторяющиеся события">
      <button className="button primary" onClick={() => { setEditing(false); void navigate({ page:'reminders', id:route.id, create:true }); }}><Plus size={18}/>Новое напоминание</button>
    </PageHead>
    {alerts.error && <Failure message={alerts.error} retry={alerts.reload}/>}
    {alerts.data && alerts.data.length > 0 && <section className="panel section-panel alert-panel">
      <PanelTitle title="Ожидают обработки" icon={AlarmClock}/>
      {alerts.data.map(item => <div className="alert-row" key={item.id}>
        <div className="row-icon"><Bell size={16}/></div>
        <div className="row-copy"><strong>{item.title}</strong><small>{item.notifyAt > Date.now()
          ? `Отложено до ${timeText(item.notifyAt)}` : `Срок · ${timeText(item.dueAt)}`}</small></div>
        <select aria-label={`Отложить ${item.title}`} value="" disabled={busy || item.notifyAt > Date.now()} onChange={e => {
          const value = Number(e.target.value);
          if (value) void run(async () => { await api('resolveAlert',{ id:item.id, snoozeMinutes:value }); changed(); });
        }}><option value="">Отложить</option><option value="5">На 5 минут</option><option value="15">На 15 минут</option>
          <option value="60">На час</option><option value="1440">На сутки</option></select>
        <button className="button small" disabled={busy} onClick={() => void run(async () => {
          await api('resolveAlert',{ id:item.id,snoozeMinutes:null }); changed();
        })}><Check size={15}/>Готово</button>
      </div>)}
    </section>}
    <div className={`split-layout ${route.id ? 'detail-open' : ''}`}>
      <section className="panel list-panel">
        <PanelTitle title="Расписание" icon={Clock3}/>
        {list.error && <Failure message={list.error} retry={list.reload}/>}
        {list.data?.map(item => <button className={`list-item ${item.id === route.id ? 'selected' : ''}`} key={item.id} onClick={() => open(item)}>
          <div className="list-title"><strong>{item.title}</strong></div>
          <div className="list-meta"><span>{item.archived ? 'Архив' : timeText(item.nextAt)}</span><span>{repeatNames[item.repeat]}</span></div>
        </button>)}
        {list.data?.length === 0 && <Empty icon={Bell} title="Напоминаний пока нет"/>}
      </section>
      <section className="panel detail-panel">
        {selected ? <>
          <div className="entity-heading"><div className="heading-line"><h2>{selected.title}</h2></div>
            <div className="meta-line"><Badge tone={selected.priority}>{priorityNames[selected.priority]}</Badge>
              <Badge>{repeatNames[selected.repeat]}</Badge>{selected.archived && <Badge>Архив</Badge>}</div></div>
          <div className="detail-content">
            {selected.body && <p className="entity-description">{selected.body}</p>}
            <div className="info-grid">
              <div><span><AlarmClock size={15}/>Ближайший срок</span><strong>{timeText(selected.nextAt)}</strong></div>
              <div><span><Clock3 size={15}/>Начало</span><strong>{timeText(selected.anchorAt)}</strong></div>
              {selected.intervalMinutes && <div><span>Интервал</span><strong>{selected.intervalMinutes} мин</strong></div>}
            </div>
            <div className="actions">
              {selected.documentId && <DocumentLink id={selected.documentId}/>}
              {selected.projectId && <button className="button" onClick={() => void navigate({ page:'projects', id:selected.projectId! })}><Link2 size={15}/>Открыть проект</button>}
              {!selected.archived && <button className="button" onClick={() => setEditing(true)}>Редактировать</button>}
              <button className="button quiet" disabled={busy} onClick={() => void run(() => restore(selected))}><Archive size={16}/>
                {selected.archived ? 'Восстановить' : 'В архив'}</button>
            </div>
          </div>
        </> : <Empty icon={Bell} title="Выберите напоминание из списка"/>}
      </section>
    </div>
    {(route.create || (editing && selected && !selected.archived)) && <ReminderForm key={route.create ? 'new' : selected?.id}
      item={route.create ? undefined : selected} close={closeForm} saved={async id => {
        changed(); setEditing(false); await navigate({ page:'reminders', id }); notice('Напоминание сохранено');
      }}/>}
  </>;
}

function DocumentLink({ id }: { id: number }) {
  const { navigate } = useUI();
  const doc = useData(id, () => api('document',{ id }));
  const item = doc.data;
  if (!item) return doc.error ? <span className="muted">Связанный документ недоступен</span> : null;
  return <button className="button" onClick={() => void navigate({ page:item.kind === 'note' ? 'notes' : 'knowledge', id })}><FileText size={15}/>{item.title}</button>;
}

function ReminderForm({ item, close, saved }: { item?: Reminder; close: () => void; saved: (id: number) => Promise<void> }) {
  const { revision } = useUI();
  const { busy, run } = useRun();
  const [fields, set] = useState<ReminderInput>(item ?? {
    title:'', body:'', priority:'normal', anchorAt: Date.now() + 60 * 60_000,
    repeat:'once', intervalMinutes:null, documentId:null, projectId:null,
  });
  const [when, setWhen] = useState(dateInput(fields.anchorAt));
  const patch = (value: Partial<ReminderInput>) => set(current => ({ ...current,...value }));
  const links = useData(revision, () => Promise.all([
    api('projects',{ archived:false }),
    api('documents',{ kind:'note', state:'active', query:'' }),
    api('documents',{ kind:'knowledge', state:'active', query:'' }),
  ]));
  return <Modal title={item ? 'Редактировать напоминание' : 'Новое напоминание'} close={close} wide>
    <Form close={close} busy={busy} onSubmit={() => void run(async () => {
      const anchorAt = readDate(when);
      if (anchorAt === null) throw Error('Укажите дату и время.');
      await saved(await api('saveReminder',{ id:item?.id ?? null, fields:{ ...fields,anchorAt } }));
    })}>
      <Field label="Название"><input required autoFocus maxLength={120} value={fields.title} onChange={e => patch({ title:e.target.value })}/></Field>
      <Field label="Описание"><textarea rows={3} value={fields.body} onChange={e => patch({ body:e.target.value })}/></Field>
      <div className="form-grid">
        <Field label="Дата и время"><input type="datetime-local" required value={when} onChange={e => setWhen(e.target.value)}/></Field>
        <Field label="Повтор"><OptionList value={fields.repeat} choices={repeatNames} onChange={repeat => patch({ repeat })}/></Field>
        <Field label="Приоритет"><OptionList value={fields.priority} choices={priorityNames} onChange={priority => patch({ priority })}/></Field>
        {fields.repeat === 'interval' && <Field label="Интервал в минутах"><input type="number" min={1} max={525600} required
          value={fields.intervalMinutes ?? ''} onChange={e => patch({ intervalMinutes:e.target.value ? Number(e.target.value) : null })}/></Field>}
        <Field label="Проект"><LinkedChoice value={fields.projectId} entries={links.data?.[0] ?? []}
          onChange={projectId => patch({ projectId, ...(projectId ? { documentId:null } : {}) })}/></Field>
        <Field label="Документ"><LinkedChoice value={fields.documentId} entries={[...(links.data?.[1] ?? []),...(links.data?.[2] ?? [])]}
          onChange={documentId => patch({ documentId, ...(documentId ? { projectId:null } : {}) })}/></Field>
      </div>
      {links.error && <Failure message={links.error} retry={links.reload}/>}
    </Form>
  </Modal>;
}

export function IdeasView() {
  const { route, navigate, revision, changed, notice } = useUI();
  const { busy, run } = useRun();
  const list = useData(`${revision}-${route.id ?? ''}`, async () => {
    const active = await api('ideas',{ archived:false });
    if (route.id && !active.some(item => item.id === route.id)) {
      const archived = (await api('ideas',{ archived:true })).find(item => item.id === route.id);
      if (archived) return [...active,archived];
    }
    return active;
  });
  const selected = list.data?.find(item => item.id === route.id);
  const [editing, setEditing] = useState(false);
  const closeForm = () => { setEditing(false); if (route.create) void navigate({ page:'ideas', id:route.id }); };
  return <>
    <PageHead title="Банк идей">
      <button className="button primary" onClick={() => { setEditing(false); void navigate({ page:'ideas', id:route.id, create:true }); }}><Plus size={18}/>Новая идея</button>
    </PageHead>
    <div className={`split-layout ${route.id ? 'detail-open' : ''}`}>
      <section className="panel list-panel">
        <PanelTitle title="Идеи" icon={Lightbulb}/>
        {list.error && <Failure message={list.error} retry={list.reload}/>}
        {list.data?.map(item => <button className={`list-item ${item.id === route.id ? 'selected' : ''}`} key={item.id}
          onClick={() => { setEditing(false); void navigate({ page:'ideas', id:item.id }); }}>
          <div className="list-title"><strong>{item.title}</strong></div>
          <div className="list-meta"><span>{item.category || timeText(item.createdAt)}</span><span>{priorityNames[item.priority]}</span></div>
        </button>)}
        {list.data?.length === 0 && <Empty icon={Lightbulb} title="Идей пока нет"/>}
      </section>
      <section className="panel detail-panel">
        {selected ? <>
          <div className="entity-heading"><h2>{selected.title}</h2>
            <div className="meta-line"><Badge tone={selected.priority}>{priorityNames[selected.priority]}</Badge>
              {selected.category && <Badge>{selected.category}</Badge>}{selected.archived && <Badge>Архив</Badge>}</div>
          </div>
          <div className="detail-content">
            {selected.body && <p className="entity-description">{selected.body}</p>}
            <div className="actions">
              {selected.projectId && <button className="button" onClick={() => void navigate({ page:'projects', id:selected.projectId! })}><Link2 size={16}/>Связанный проект</button>}
              {selected.convertedProjectId ? <button className="button" onClick={() => void navigate({ page:'projects', id:selected.convertedProjectId! })}><FolderKanban size={16}/>Созданный проект</button>
                : !selected.archived && <button className="button primary" disabled={busy} onClick={() => void run(async () => {
                  const id = await api('convertIdea',{ id:selected.id }); changed(); await navigate({ page:'projects',id }); notice('Из идеи создан проект');
                })}><FolderKanban size={16}/>Создать проект из идеи</button>}
              {!selected.archived && <button className="button" onClick={() => setEditing(true)}>Редактировать</button>}
              <button className="button quiet" disabled={busy} onClick={() => void run(async () => {
                await api('archiveIdea',{ id:selected.id, archived:!selected.archived }); changed();
                notice(selected.archived ? 'Идея восстановлена' : 'Идея архивирована');
              })}><Archive size={16}/>{selected.archived ? 'Восстановить' : 'В архив'}</button>
            </div>
          </div>
        </> : <Empty icon={Lightbulb} title="Выберите идею из списка"/>}
      </section>
    </div>
    {(route.create || (editing && selected && !selected.archived)) && <IdeaForm key={route.create ? 'new' : selected?.id}
      item={route.create ? undefined : selected} close={closeForm} saved={async id => {
        changed(); setEditing(false); await navigate({ page:'ideas',id }); notice('Идея сохранена');
      }}/>}
  </>;
}

function IdeaForm({ item, close, saved }: { item?: Idea; close: () => void; saved: (id: number) => Promise<void> }) {
  const { revision } = useUI();
  const { busy, run } = useRun();
  const [fields, set] = useState<IdeaInput>(item ?? { title:'',body:'',category:'',priority:'normal',projectId:null });
  const patch = (value: Partial<IdeaInput>) => set(current => ({ ...current,...value }));
  const projects = useData(revision, () => api('projects',{ archived:false }));
  return <Modal title={item ? 'Редактировать идею' : 'Новая идея'} close={close}>
    <Form close={close} busy={busy} onSubmit={() => void run(async () => saved(await api('saveIdea',{ id:item?.id ?? null,fields })))}>
      <Field label="Название"><input required autoFocus maxLength={120} value={fields.title} onChange={e => patch({ title:e.target.value })}/></Field>
      <Field label="Описание"><textarea rows={4} value={fields.body} onChange={e => patch({ body:e.target.value })}/></Field>
      <div className="form-grid">
        <Field label="Категория"><input maxLength={80} value={fields.category} onChange={e => patch({ category:e.target.value })}/></Field>
        <Field label="Приоритет"><OptionList value={fields.priority} choices={priorityNames} onChange={priority => patch({ priority })}/></Field>
      </div>
      <Field label="Связанный проект"><LinkedChoice value={fields.projectId} entries={projects.data ?? []} onChange={projectId => patch({ projectId })}/></Field>
    </Form>
  </Modal>;
}

export function ArchiveView() {
  const { revision, navigate, changed, notice } = useUI();
  const { busy, run } = useRun();
  const [bin, setBin] = useState(false);
  const content = useData(`${revision}-${bin}`, async () => {
    const state = bin ? 'deleted' : 'archived';
    const docs = Promise.all([api('documents',{ kind:'note', state, query:'' }),api('documents',{ kind:'knowledge',state,query:'' })]).then(v => v.flat());
    const [documents,projects,reminders,ideas] = await Promise.all([
      docs, bin ? [] : api('projects',{ archived:true }),
      bin ? [] : api('reminders',{ archived:true }), bin ? [] : api('ideas',{ archived:true }),
    ]);
    return [
      ...documents.map(item => ({ id:item.id,key:`doc-${item.id}`,title:item.title,
        label:item.kind === 'note' ? 'Заметка' : 'База знаний', icon:FileText,
        open:() => navigate({ page:item.kind === 'note' ? 'notes' : 'knowledge',id:item.id }),
        restore:() => api('documentState',{ id:item.id,state:'active' }) })),
      ...projects.map(item => ({ id:item.id,key:`project-${item.id}`,title:item.title,label:'Проект',icon:FolderKanban,
        open:() => navigate({ page:'projects',id:item.id }),restore:() => api('archiveProject',{ id:item.id,archived:false }) })),
      ...reminders.map(item => ({ id:item.id,key:`reminder-${item.id}`,title:item.title,label:'Напоминание',icon:Bell,
        open:() => navigate({ page:'reminders',id:item.id }),restore:() => api('archiveReminder',{ id:item.id,archived:false }) })),
      ...ideas.map(item => ({ id:item.id,key:`idea-${item.id}`,title:item.title,label:'Идея',icon:Lightbulb,
        open:() => navigate({ page:'ideas',id:item.id }),restore:() => api('archiveIdea',{ id:item.id,archived:false }) })),
    ];
  });
  return <>
    <PageHead title="Архив" subtitle="Архивированные записи и удалённые заметки"/>
    <div className="selector-tabs"><button className={!bin ? 'selected' : ''} onClick={() => setBin(false)}><Archive size={16}/>Архив</button>
      <button className={bin ? 'selected' : ''} onClick={() => setBin(true)}><Trash2 size={16}/>Корзина</button></div>
    <section className="panel section-panel">
      {content.error && <Failure message={content.error} retry={content.reload}/>}
      {content.data?.length === 0 && <Empty icon={bin ? Trash2 : Archive} title={bin ? 'Корзина пуста' : 'Архив пуст'}/>}
      {content.data?.map(item => <div className="linked-row" key={item.key}>
        <Row title={item.title} subtitle={item.label} icon={item.icon} onClick={() => void item.open()}/>
        <button className="button small" disabled={busy} onClick={() => void run(async () => {
          await item.restore(); changed(); notice('Запись восстановлена');
        })}><RotateCcw size={15}/>Восстановить</button>
      </div>)}
    </section>
  </>;
}

export function SettingsView() {
  const { revision, changed, notice, guard, mobile, navigate } = useUI();
  const { busy, run } = useRun();
  useEffect(() => guard(async () => !busy), [busy,guard]);
  const settings = useData(revision, () => api('settings',{}));
  const data = settings.data;
  return <>
    <PageHead title="Настройки" subtitle={`${BRAND.name} v${BRAND.version}`}/>
    {settings.error && <Failure message={settings.error} retry={settings.reload}/>}
    <section className="panel section-panel settings-panel">
      <PanelTitle title="Хранилище" icon={Database}/>
      {!mobile && <div className="settings-row">
        <div><strong>Папка пользовательских данных</strong><code className="path-value">{data?.dataDir.replace(/^\\\\\?\\/,'') ?? 'Загрузка…'}</code></div>
        <div className="actions"><RevealFolder/><button className="button" disabled={busy || !data} onClick={() => void run(async () => {
          if (await api('moveData',{})) { changed(); notice('Данные скопированы в выбранную папку'); }
        })}>Изменить папку</button></div>
      </div>}
      <div className="settings-row"><div><strong>Формат базы</strong><p>SQLite · схема {data?.schemaVersion ?? '—'}</p></div><Badge tone="done"><ShieldCheck size={14}/>Локально</Badge></div>
    </section>
    <section className="panel section-panel settings-panel">
      <PanelTitle title={mobile ? 'Android' : 'Рабочий стол'} icon={Settings}/>
      {!mobile && <label className="settings-row"><div><strong>Сворачивать при закрытии</strong><p>Окно скрывается, напоминания продолжают работать.</p></div>
        <input className="switch" type="checkbox" checked={data?.closeToTray ?? false} disabled={busy || !data} onChange={e => {
          const enabled = e.target.checked; void run(async () => { await api('closeToTray',{ enabled }); changed(); });
        }}/></label>}
      {!mobile && <label className="settings-row"><div><strong>Запускать при входе в систему</strong><p>{BRAND.name} запускается сразу в области уведомлений.</p></div>
        <input className="switch" type="checkbox" checked={data?.autostart ?? false} disabled={busy || !data} onChange={e => {
          const enabled = e.target.checked; void run(async () => { await api('autostart',{ enabled }); changed(); });
        }}/></label>}
      <div className="settings-row"><div><strong>Системные уведомления</strong><p>{mobile ? 'Разрешение Android и проверка доставки.' : 'Отправьте тестовое системное уведомление.'}</p></div>
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          await api('testNotification',{}); notice('Тестовое уведомление отправлено');
        })}><Bell size={16}/>Проверить</button></div>
    </section>
    <section className="panel section-panel">
      <PanelTitle title="Синхронизация" icon={Link2}>
        <button className="button" onClick={() => void navigate({page:'sync'})}>Открыть</button>
      </PanelTitle>
    </section>
  </>;
}

export function BackupsView() {
  const { notice, changed, guard } = useUI();
  const { busy, run } = useRun();
  useEffect(() => guard(async () => !busy), [busy,guard]);
  const [confirm, setConfirm] = useState(false);
  const [previous, setPrevious] = useState<string>();
  return <>
    <PageHead title="Резервные копии" subtitle="Сохранение и восстановление рабочей базы вместе с вложениями"/>
    <div className="backup-grid">
      <section className="panel section-panel backup-card">
        <div className="backup-icon"><Download size={21}/></div><h2>Создать копию</h2>
        <p>ZIP содержит записи, задачи, расписание, историю и прикреплённые файлы.</p>
        <button className="button primary" disabled={busy} onClick={() => void run(async () => {
          const path = await api('backup',{}); if (path) { setPrevious(path); notice('Резервная копия сохранена'); }
        })}><HardDrive size={16}/>{busy ? 'Выполняется…' : 'Сохранить ZIP'}</button>
      </section>
      <section className="panel section-panel backup-card">
        <div className="backup-icon"><RotateCcw size={21}/></div><h2>Восстановить данные</h2>
        <p>Проверенная база из ZIP станет рабочей. Предыдущая рабочая папка сохранится на диске.</p>
        <button className="button" disabled={busy} onClick={() => setConfirm(true)}><Upload size={16}/>Восстановить из ZIP</button>
      </section>
    </div>
    {previous && <section className="panel section-panel"><PanelTitle title="Последняя копия в этом сеансе" icon={Copy}/><code className="path-value">{previous}</code></section>}
    {confirm && <Modal title="Восстановление из ZIP" close={() => { if (!busy) setConfirm(false); }}>
      <Form submit="Выбрать копию" busy={busy} close={() => setConfirm(false)} onSubmit={() => void run(async () => {
        const path = await api('restore',{});
        setConfirm(false);
        if (path) { changed(); notice('Рабочие данные восстановлены'); }
      })}><p>Выберите резервную копию {BRAND.name}. Записи из неё откроются после проверки архива.</p></Form>
    </Modal>}
  </>;
}
