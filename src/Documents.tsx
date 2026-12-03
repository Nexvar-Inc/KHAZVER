import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import {
  Archive, BookOpen, Check, Code2, Download, FileText, History as HistoryIcon, Link2,
  ListChecks, Pin, Plus, Search, Star, Trash2, Upload,
} from 'lucide-react';
import ReactMarkdown, { defaultUrlTransform } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { BRAND } from './brand';
import { api, type Color, type Document, type DocumentInput, type DocState, type Kind } from './api';
import { Attachments, Badge, Empty, Failure, Field, Form, Modal, OptionList, PageHead, Row, timeText, useData, useRun, useUI } from './ui';

const colorNames: Record<Color, string> = { none: 'Без метки', red: 'Красная', amber: 'Янтарная', green: 'Зелёная', blue: 'Синяя', violet: 'Фиолетовая' };
const initialFields = (title: string): DocumentInput => ({ title, body: '', category: '', tags: '', favorite: false, pinned: false, color: 'none' });

function ImageFromAttachment({ id, document, alt }: { id: number; document: number; alt: string }) {
  const { data, error } = useData(`${document}-${id}`, () => api('imageData',{ document,id }));
  return data ? <img src={data} alt={alt}/> :
    <span className="image-placeholder">{error || data === null ? `Изображение недоступно · ${alt}` : 'Загружаем изображение…'}</span>;
}

const taskLine = /^(\s*(?:[-+*]|\d+[.)])\s+\[)([xX ])(\].*)$/;

function Markdown({ document, body, toggle }: { document: number; body: string; toggle?: (line: number) => void }) {
  const { notice } = useUI();
  const lines = body.split('\n');
  return <ReactMarkdown skipHtml remarkPlugins={[remarkGfm]}
    urlTransform={(url,key) => key === 'src' && /^attachment:\d+$/.test(url) ? url : defaultUrlTransform(url)}
    components={{
      a: ({ href, children }) => href && /^https?:\/\//i.test(href)
        ? <a href={href} onClick={event => { event.preventDefault(); void api('openLink',{ url: href }).catch(error => notice(String(error),true)); }}>{children}</a>
        : <span>{children}</span>,
      img: ({ src, alt }) => typeof src === 'string' && /^attachment:\d+$/.test(src)
        ? <ImageFromAttachment document={document} id={Number(src.slice(11))} alt={alt ?? 'Вложение'}/>
        : <span className="image-placeholder">{alt || 'Изображение'} · прикрепите локальный файл</span>,
      input: () => null,
      li: ({ node, children, ...props }) => {
        const line = (node?.position?.start.line ?? 0) - 1;
        const match = lines[line]?.match(taskLine);
        const check = props.className?.includes('task-list-item');
        const content: ReactNode = check && match ? <>
          <input type="checkbox" aria-label="Отметка пункта" checked={match[2].toLowerCase() === 'x'} disabled={!toggle}
            onChange={() => toggle?.(line)}/>{children}
        </> : children;
        return <li {...props}>{content}</li>;
      },
    }}>{body}</ReactMarkdown>;
}

export function DocumentsView({ kind }: { kind: Kind }) {
  const { route, navigate, revision, notice, changed } = useUI();
  const { busy, run } = useRun();
  const knowledge = kind === 'knowledge';
  const page = knowledge ? 'knowledge' : 'notes';
  const [query, setQuery] = useState(route.query ?? '');
  const [search, setSearch] = useState(query);
  const [category, setCategory] = useState('');
  const [tag, setTag] = useState('');
  const [favorite, setFavorite] = useState(false);
  const [newTitle, setNewTitle] = useState('');
  useEffect(() => { if (route.query !== undefined) setQuery(route.query); }, [route.query]);
  useEffect(() => { const timer = window.setTimeout(() => setSearch(query), 160); return () => clearTimeout(timer); }, [query]);
  useEffect(() => { if (route.create) setNewTitle(''); }, [route.create]);
  const listing = useData(`${kind}-${search}-${revision}`, () => api('documents',{ kind, state: 'active', query: search }));
  const docs = listing.data ?? [];
  const tagsOf = (doc: Document) => doc.tags.split(',').map(s => s.trim()).filter(Boolean);
  const tagOptions = [...new Set(docs.flatMap(tagsOf))].sort((a,b) => a.localeCompare(b,'ru'));
  const categories = [...new Set(docs.map(doc => doc.category).filter(Boolean))].sort((a,b) => a.localeCompare(b,'ru'));
  const visible = docs.filter(doc => (!favorite || doc.favorite) && (!category || doc.category === category) && (!tag || tagsOf(doc).includes(tag)));
  const closeCreate = () => void navigate({ page, id: route.id });
  const created = async (doc: Document) => { changed(); await navigate({ page, id: doc.id }); };
  return <>
    <PageHead title={knowledge ? 'База знаний' : 'Заметки'} subtitle={knowledge ? 'Документация, исследования и инженерные записи' : undefined}>
      <button className="button" disabled={busy} onClick={() => void run(async () => {
        const doc = await api('importDocument',{ kind });
        if (doc) { if (await navigate({ page, id: doc.id })) changed(); notice('Документ импортирован'); }
      })}><Upload size={16}/>Импорт</button>
      <button className="button primary" onClick={() => void navigate({ page, id: route.id, create: true })}><Plus size={18}/>
        {knowledge ? 'Новая запись' : 'Новая заметка'}
      </button>
    </PageHead>
    <div className={`split-layout ${route.id ? 'detail-open' : ''}`}>
      <section className="panel list-panel">
        <label className="search-field"><Search size={16}/><input aria-label="Поиск документов"
          placeholder={knowledge ? 'Поиск по базе знаний' : 'Поиск заметок'} value={query} maxLength={200}
          onChange={e => setQuery(e.target.value)}/></label>
        <div className="list-filters">
          <select aria-label="Категория" value={category} onChange={e => setCategory(e.target.value)}>
            <option value="">Все категории</option>{categories.map(x => <option key={x}>{x}</option>)}
          </select>
          <select aria-label="Тег" value={tag} onChange={e => setTag(e.target.value)}>
            <option value="">Все теги</option>{tagOptions.map(x => <option key={x}>{x}</option>)}
          </select>
          <button className={`icon-button ${favorite ? 'selected' : ''}`} aria-label="Только избранное" title="Избранное"
            aria-pressed={favorite} onClick={() => setFavorite(!favorite)}><Star size={17}/></button>
        </div>
        {listing.error && <Failure message={listing.error} retry={listing.reload}/>}
        {visible.map(doc => <button className={`list-item ${route.id === doc.id ? 'selected' : ''}`} key={doc.id}
          onClick={() => void navigate({ page, id: doc.id })}>
          <div className="list-title">{doc.color !== 'none' && <i className={`label-dot ${doc.color}`}/>}
            <strong>{doc.title}</strong>{doc.pinned && <Pin size={13}/>}
            {doc.favorite && <Star size={13} className="amber-text"/>}</div>
          <div className="list-meta">{doc.category && <span>{doc.category}</span>}<span>{timeText(doc.updatedAt)}</span></div>
          {doc.body && <p>{doc.body}</p>}
        </button>)}
        {listing.data && visible.length === 0 && <Empty icon={knowledge ? BookOpen : FileText}
          title={query || favorite || tag || category ? 'Подходящих записей нет' : 'Записей пока нет'}/>}
      </section>
      {route.id ? <EditorLoader key={route.id} id={route.id} kind={kind} saveList={listing.reload}/>
        : <section className="panel empty-detail"><Empty icon={knowledge ? BookOpen : FileText}
          title={knowledge ? 'Выберите запись из списка' : 'Выберите заметку из списка'}>
          <button className="button" onClick={() => void navigate({ page, create: true })}><Plus size={16}/>Создать</button>
        </Empty></section>}
    </div>
    {route.create && <Modal title={knowledge ? 'Новая запись' : 'Новая заметка'} close={closeCreate}>
      <Form close={closeCreate} busy={busy} submit="Создать" onSubmit={() => void run(async () => {
        await created(await api('createDocument',{ kind,fields: initialFields(newTitle) }));
      })}><Field label="Название"><input autoFocus required maxLength={120} value={newTitle} onChange={e => setNewTitle(e.target.value)}/></Field></Form>
    </Modal>}
  </>;
}

function EditorLoader({ id, kind, saveList }: { id: number; kind: Kind; saveList: () => void }) {
  const doc = useData(id, () => api('document',{ id }));
  if (doc.error) return <Failure message={doc.error} retry={doc.reload}/>;
  if (!doc.data) return <section className="panel"><Empty title="Загрузка документа…"/></section>;
  if (doc.data.kind !== kind) return <Failure message="Документ находится в другом разделе."/>;
  return <Editor initial={doc.data} saveList={saveList}/>;
}

function Editor({ initial, saveList }: { initial: Document; saveList: () => void }) {
  const { guard, notice, changed, navigate } = useUI();
  const [current, setCurrent] = useState(initial);
  const [fields, setFields] = useState<DocumentInput>(initial);
  const [view, setView] = useState<'edit' | 'preview' | 'split'>(initial.state === 'active' ? 'edit' : 'preview');
  const [mode, setMode] = useState<'history' | 'export'>();
  const [state, setState] = useState('Сохранено локально');
  const [saveError, setSaveError] = useState('');
  const phase = useRef<Promise<boolean> | null>(null);
  const pending = useRef<DocumentInput | null>(null);
  const rev = useRef(initial.revision);
  const timer = useRef<number | undefined>(undefined);
  const editor = useRef<HTMLTextAreaElement>(null);
  const { busy, run } = useRun();
  const readonly = current.state !== 'active';
  const listUpdate = useRef(saveList);
  listUpdate.current = saveList;

  const flush = useCallback((): Promise<boolean> => {
    window.clearTimeout(timer.current);
    if (!pending.current) return phase.current ?? Promise.resolve(true);
    if (phase.current) return phase.current;
    const write = async () => {
      while (pending.current) {
        const submitted = pending.current;
        setState('Сохраняем…');
        setSaveError('');
        try {
          const doc = await api('saveDocument',{ id: initial.id,revision: rev.current,fields: submitted });
          rev.current = doc.revision;
          setCurrent(doc);
          if (pending.current === submitted) pending.current = null;
        } catch (error) {
          setSaveError(String(error));
          setState('Изменения ожидают сохранения');
          return false;
        }
      }
      setState('Сохранено локально');
      listUpdate.current();
      return true;
    };
    phase.current = write().finally(() => { phase.current = null; });
    return phase.current;
  }, [initial.id]);

  useEffect(() => guard(flush), [flush,guard]);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const update = (patch: Partial<DocumentInput>) => {
    const next = { ...fields, ...patch };
    setFields(next);
    pending.current = next;
    setState('Есть изменения');
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => { if (next.title.trim()) void flush(); }, 450);
  };
  const changeState = (state: DocState) => void run(async () => {
    if (!await flush()) return;
    await api('documentState',{ id: initial.id,state });
    const updated = await api('document',{ id: initial.id });
    rev.current = updated.revision;
    setCurrent(updated);
    setFields(updated);
    if (state !== 'active') setView('preview'); else setView('edit');
    changed();
    notice(state === 'deleted' ? 'Документ перемещён в корзину' : state === 'archived' ? 'Документ архивирован' : 'Документ восстановлен');
  });
  const insert = (before: string, after = '') => {
    const text = editor.current;
    const start = text?.selectionStart ?? fields.body.length;
    const stop = text?.selectionEnd ?? start;
    update({ body: fields.body.slice(0,start) + before + fields.body.slice(start,stop) + after + fields.body.slice(stop) });
    if (view === 'preview') setView('edit');
    requestAnimationFrame(() => { editor.current?.focus(); editor.current?.setSelectionRange(start + before.length,stop + before.length); });
  };
  const toggle = (line: number) => {
    const body = fields.body.split('\n');
    body[line] = body[line].replace(taskLine, (_, prefix, check, suffix) => prefix + (check === ' ' ? 'x' : ' ') + suffix);
    update({ body: body.join('\n') });
  };
  return <article className="panel document">
    <div className="document-tools">
      <div className="editor-tabs" aria-label="Режим редактора">
        {([['edit','Редактор'],['preview','Просмотр'],['split','Рядом']] as const).map(([key,label]) =>
          <button className={view === key ? 'selected' : ''} key={key} disabled={readonly && key !== 'preview'} aria-pressed={view === key}
            onClick={() => setView(key)}>{label}</button>)}
      </div>
      <div className="actions">
        <button className={`icon-button ${fields.pinned ? 'selected' : ''}`} title="Закрепить" aria-label="Закрепить" aria-pressed={fields.pinned}
          disabled={readonly} onClick={() => update({ pinned: !fields.pinned })}><Pin size={17}/></button>
        <button className={`icon-button ${fields.favorite ? 'selected' : ''}`} title="Избранное" aria-label="Избранное" aria-pressed={fields.favorite}
          disabled={readonly} onClick={() => update({ favorite: !fields.favorite })}><Star size={17}/></button>
        <button className="icon-button" title="История версий" aria-label="История версий" onClick={() => void run(async () => {
          if (await flush()) setMode('history');
        })}><HistoryIcon size={17}/></button>
        <button className="icon-button" title="Экспорт" aria-label="Экспорт документа" onClick={() => void run(async () => {
          if (await flush()) setMode('export');
        })}><Download size={17}/></button>
      </div>
    </div>
    {readonly ? <div className="editor-banner"><Badge>{current.state === 'deleted' ? 'Корзина' : 'Архив'}</Badge>
      <button className="button small" disabled={busy} onClick={() => changeState('active')}>Восстановить</button></div> : null}
    <input className="doc-title" aria-label="Название документа" maxLength={120} placeholder="Название документа" readOnly={readonly} value={fields.title}
      onChange={e => update({ title: e.target.value })}/>
    <div className="editor-fields">
      <Field label="Категория"><input readOnly={readonly} value={fields.category} onChange={e => update({ category: e.target.value })} placeholder="Без категории" maxLength={80}/></Field>
      <Field label="Теги"><input readOnly={readonly} value={fields.tags} onChange={e => update({ tags: e.target.value })} placeholder="Через запятую" maxLength={350}/></Field>
      <Field label="Метка"><OptionList value={fields.color} choices={colorNames} onChange={color => { if (!readonly) update({ color }); }}/></Field>
    </div>
    {!readonly && <div className="markdown-toolbar">
      <button className="button quiet small" onClick={() => insert('\n- [ ] ')}><ListChecks size={16}/>Чек-лист</button>
      <button className="button quiet small" onClick={() => insert('\n```\n', '\n```\n')}><Code2 size={16}/>Код</button>
      <button className="button quiet small" onClick={() => insert('[', '](https://)')}><Link2 size={16}/>Ссылка</button>
    </div>}
    <div className={`markdown-layout ${view}`}>
      {view !== 'preview' && <textarea ref={editor} className="markdown-input" aria-label="Текст Markdown" placeholder="Начните писать в Markdown…"
        value={fields.body} spellCheck={false} onChange={event => update({ body: event.target.value })}/>}
      {view !== 'edit' && <div className="markdown-preview">
        {fields.body ? <Markdown document={initial.id} body={fields.body} toggle={readonly ? undefined : toggle}/> : <Empty title="Документ пока пуст"/>}
      </div>}
    </div>
    {saveError && <Failure message={saveError} retry={() => void flush()}/>}
    <Attachments owner={{ kind: 'document', id: initial.id }} editable={!readonly}
      embed={item => insert(`\n![${item.name.replace(/[[\]]/g,'') }](attachment:${item.id})\n`)}/>
    <div className="editor-footer">
      <span role="status">{readonly ? timeText(current.updatedAt) : <><Check size={14}/>{state}</>}</span>
      {!readonly && <div className="actions">
        <button className="button quiet small" disabled={busy} onClick={() => changeState('archived')}><Archive size={15}/>В архив</button>
        <button className="button quiet small danger" disabled={busy} onClick={() => changeState('deleted')}><Trash2 size={15}/>В корзину</button>
      </div>}
    </div>
    {mode === 'history' && <DocHistory id={initial.id} readonly={readonly} close={() => setMode(undefined)}
      restore={doc => { rev.current = doc.revision; setCurrent(doc); setFields(doc); setMode(undefined); changed(); }} />}
    {mode === 'export' && <Modal title="Экспорт документа" close={() => setMode(undefined)}>
      <Row title="Markdown" subtitle="Текст в файле .md" icon={FileText} onClick={() => void run(async () => {
        if (await api('exportDocument',{ id: initial.id,json: false })) { notice('Markdown сохранён'); setMode(undefined); }
      })}/>
      <Row title={`${BRAND.name} JSON`} subtitle="Текст, метаданные и вложения до 48 МБ" icon={Download} onClick={() => void run(async () => {
        if (await api('exportDocument',{ id: initial.id,json: true })) { notice('JSON сохранён'); setMode(undefined); }
      })}/>
    </Modal>}
    {readonly && <button className="button quiet small archive-back" onClick={() => void navigate({ page: 'archive' })}>Открыть архив</button>}
  </article>;
}

function DocHistory({ id, readonly, close, restore }: { id: number; readonly: boolean; close: () => void; restore: (doc: Document) => void }) {
  const history = useData(id, () => api('history',{ id }));
  const [version, setVersion] = useState<number>();
  const { busy, run } = useRun();
  const selected = history.data?.find(entry => entry.id === version);
  return <Modal title="История версий" close={close} wide>
    {history.error && <Failure message={history.error} retry={history.reload}/>}
    {history.data?.length === 0 && <Empty icon={HistoryIcon} title="Предыдущих версий пока нет"/>}
    {history.data?.map(entry => <Row key={entry.id} title={entry.snapshot.title} subtitle={timeText(entry.changedAt)}
      end={<Badge>v{entry.snapshot.revision}</Badge>} onClick={() => setVersion(entry.id)}/>)}
    {selected && <div className="history-preview">
      <div className="markdown-preview"><Markdown document={id} body={selected.snapshot.body}/></div>
      {!readonly && <button className="button primary" disabled={busy} onClick={() => void run(async () => {
        restore(await api('restoreVersion',{ id,version: selected.id }));
      })}>Восстановить версию</button>}
    </div>}
  </Modal>;
}
